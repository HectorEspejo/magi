//! Diálogo de deliberación MAGI (Fase 6): las comprobaciones de cada host en
//! paralelo con plazo duro, el consenso por unanimidad, `Ctrl+K` como única
//! tecla que ejecuta y `f` para forzar con un motivo que queda registrado.
//!
//! La deliberación vive en `App.deliberacion` (no en el hueco de diálogos):
//! una pregunta del servidor puede taparla un momento sin perderla. Lleva
//! fijado el plan desde que se abre (T33); los resultados de otra
//! deliberación (otro `token`) se descartan. El plan es un snippet (F6) o una
//! sincronización de directorio (F8, `snippet_id` NULL en `DELIBERACIONES`).

use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use magi_nucleo::deliberacion::salud::{self, DecisionSalud};
use magi_nucleo::deliberacion::{
    lanzar, Comprobacion, ComprobacionesHost, Limites, NuevaDeliberacion, ResultadoComprobacion,
    ResultadoDeliberacion, Trabajo, Veredicto,
};

use crate::agentes::peticiones::DetallePeticionAgente;
use crate::deliberacion::estado::{consenso, AccionMaquina, Consenso, Fase, MaquinaDeliberacion};
use crate::deliberacion::{self, LimitesDeConfig, ProveedoresEscritorio};
use crate::modelo::{Host, ResultadoRegistro};
use crate::protocolo::{DeliberacionLanzada, Objetivo, Secreto, TipoObjetivo};
use crate::snippets::MotivoDeliberacion;
use crate::ui::disposicion::Lista;

use super::lanzar::{ModoLanzamiento, PlanEjecucion};
use super::sincronizar::PlanSincronizacion;
use super::{App, Evento};

/// Largo máximo del dato de una celda al guardarlo (viene del remoto o de un
/// comando local: se sanea y se acota antes de pintarlo o guardarlo).
const LARGO_DETALLE: usize = 120;

/// Identificador de cada deliberación abierta en esta ventana.
static SIGUIENTE_TOKEN: AtomicU64 = AtomicU64::new(1);

/// Las comprobaciones en marcha: se abortan al cerrar la deliberación (el
/// proceso de CASPER-3 muere con su guardia).
struct TareasComprobacion(Vec<tokio::task::AbortHandle>);

impl Drop for TareasComprobacion {
    fn drop(&mut self) {
        for tarea in &self.0 {
            tarea.abort();
        }
    }
}

/// Un plan de acción sobre un servicio, timer, contenedor o proyecto
/// (Fase 13). El texto de la acción es el contrato con el servidor:
/// «<acción> <objetivo> → <host>».
#[derive(Debug, Clone, PartialEq)]
pub struct PlanServicio {
    pub host_id: i64,
    pub host_nombre: String,
    pub objetivo: magi_nucleo::servicios::Objetivo,
    pub accion: magi_nucleo::servicios::Accion,
    /// Comprobación de configuración que se aplicará antes, para la línea
    /// «Antes de reiniciar: nginx -t» del diálogo (§6.5).
    pub comprobacion: Option<String>,
}

impl PlanServicio {
    /// El texto que se guarda en DELIBERACIONES.accion y valida el servidor:
    /// siempre con la flecha Unicode, aunque la terminal sea ASCII (el texto
    /// de la fila no depende del modo de pintado).
    pub fn texto_accion(&self) -> String {
        format!(
            "{} {} → {}",
            self.accion.texto(),
            self.objetivo.nombre,
            self.host_nombre
        )
    }
}

/// Una petición de agente que ya deliberaba (Fase 18): snippet crítico, acción de
/// servicio que deja algo parado o host con verificaciones. Lleva lo que la
/// deliberación MAGI necesita y lo que hará falta al aprobarla, fijado al abrir
/// (T33).
#[derive(Debug, Clone, PartialEq)]
pub struct PlanAgente {
    /// El id de la petición de agente (rango 2^50).
    pub peticion: u64,
    pub agente: String,
    /// El texto exacto que el servidor espera en `DELIBERACIONES.accion`.
    pub accion: String,
    pub hosts: Vec<(i64, String)>,
    pub snippet_id: Option<i64>,
    /// La contraseña de sudo ya comprobada, si la petición la necesita. En el
    /// depurado sale como `***` y nunca llega al agente.
    pub sudo: Option<Secreto>,
    /// En una acción de servicio, su objetivo: MELCHIOR-1 no cuenta su estado y
    /// el diálogo avisa de las unidades críticas.
    pub objetivo: Option<Objetivo>,
    /// Lo que enseñó el servidor de la petición: la orden entera, el diff o el
    /// comando para `v`, y el diálogo «aprobando…».
    pub detalle: Box<DetallePeticionAgente>,
}

impl PlanAgente {
    /// El plan de una petición cuyo detalle trae `plan`; `None` si no lo trae.
    pub fn desde_detalle(detalle: DetallePeticionAgente, sudo: Option<Secreto>) -> Option<Self> {
        let plan = detalle.plan.clone()?;
        let hosts = if plan.hosts.is_empty() {
            vec![(detalle.host_id, detalle.host.clone())]
        } else {
            plan.hosts
        };
        Some(Self {
            peticion: detalle.peticion,
            agente: detalle.agente.clone(),
            accion: plan.accion,
            hosts,
            snippet_id: plan.snippet_id,
            sudo,
            objetivo: detalle.objetivo.as_deref().and_then(objetivo_de_detalle),
            detalle: Box::new(detalle),
        })
    }

    /// Lo que `v` enseña en la deliberación, si la acción en una línea no lo
    /// dice todo: la orden entera, el diff o el comando.
    pub fn pista_detalle(&self) -> Option<&'static str> {
        if self.detalle.orden.is_some() {
            Some("la orden entera")
        } else if crate::ui::agentes_aprobacion::hay_que_verla_entera(&self.detalle) {
            // La lectura de un sensible: cuenta como vista al llegar al final.
            Some("la ruta hasta el final (el fichero al que apunta)")
        } else if self.detalle.diff.is_some() || self.detalle.ruta.is_some() {
            Some("el diff")
        } else if self.detalle.comando.is_some() {
            Some("el comando")
        } else {
            None
        }
    }
}

/// El objetivo de una acción de servicio tal como lo escribe el servidor en el
/// detalle: «<tipo> <nombre>» (`unidad nginx.service`, `contenedor web`...).
/// Cualquier otra forma no es un objetivo conocido.
fn objetivo_de_detalle(texto: &str) -> Option<Objetivo> {
    let (tipo, nombre) = texto.trim().split_once(' ')?;
    let tipo = TipoObjetivo::desde_texto(tipo)?;
    let nombre = nombre.trim();
    if nombre.is_empty()
        || nombre.len() > 255
        || nombre
            .chars()
            .any(|caracter| caracter.is_control() || caracter.is_whitespace())
    {
        return None;
    }
    Some(Objetivo {
        tipo,
        nombre: nombre.to_string(),
    })
}

/// Los servicios que MELCHIOR-1 no cuenta al deliberar una acción sobre un
/// objetivo: él mismo y, si es un timer, el servicio que lanza.
fn excluir_de_salud(objetivo: &Objetivo) -> Vec<String> {
    let mut nombres = vec![objetivo.nombre.clone()];
    if objetivo.tipo == magi_nucleo::servicios::TipoObjetivo::Timer {
        if let Some(base) = objetivo.nombre.strip_suffix(".timer") {
            nombres.push(format!("{base}.service"));
        }
    }
    nombres
}

/// Lo que se delibera: la ejecución de un snippet (F6), una sincronización de
/// directorio (F8), una acción sobre un servicio o contenedor (Fase 13), la
/// escritura en varios paneles (F15) o una petición de agente (F18). Fijado al
/// abrir la deliberación (T33).
#[derive(Debug, Clone, PartialEq)]
pub enum PlanDeliberado {
    Snippet(PlanEjecucion),
    Sincronizacion(Box<PlanSincronizacion>),
    Servicio(PlanServicio),
    /// Escritura en varios paneles (Fase 15): las sesiones que la piden y sus
    /// hosts. No ejecuta nada en el host al aprobar: entrega la deliberación
    /// al flujo de `IniciarEscrituraVarios`.
    EscrituraVarios {
        sesiones: Vec<u32>,
        hosts: Vec<(i64, String)>,
    },
    /// Una petición de agente que ya deliberaba (Fase 18). Al aprobar, entrega
    /// la deliberación a `ResolverPeticionAgente`. Solo en el escritorio (R135):
    /// el plan del núcleo, el del móvil, no la lleva.
    Agente(PlanAgente),
}

impl From<PlanAgente> for PlanDeliberado {
    fn from(plan: PlanAgente) -> Self {
        PlanDeliberado::Agente(plan)
    }
}

impl From<PlanServicio> for PlanDeliberado {
    fn from(plan: PlanServicio) -> Self {
        PlanDeliberado::Servicio(plan)
    }
}

impl From<PlanEjecucion> for PlanDeliberado {
    fn from(plan: PlanEjecucion) -> Self {
        PlanDeliberado::Snippet(plan)
    }
}

impl From<PlanSincronizacion> for PlanDeliberado {
    fn from(plan: PlanSincronizacion) -> Self {
        PlanDeliberado::Sincronizacion(Box::new(plan))
    }
}

impl PlanDeliberado {
    /// La acción que queda en `DELIBERACIONES`: «reiniciar nginx →
    /// hetzner-01, hetzner-02» o «sync web-prod → hetzner-01: 15 ficheros, 2
    /// borrados».
    pub fn accion(&self) -> String {
        match self {
            PlanDeliberado::Snippet(plan) => plan.accion(),
            PlanDeliberado::Sincronizacion(plan) => plan.accion(false),
            PlanDeliberado::Servicio(plan) => plan.texto_accion(),
            PlanDeliberado::EscrituraVarios { hosts, .. } => {
                format!("escritura en varios: {}", nombres_unicos(hosts).join(" · "))
            }
            PlanDeliberado::Agente(plan) => plan.accion.clone(),
        }
    }

    /// Hosts que se comprueban, en el orden del plan.
    pub fn hosts(&self) -> Vec<(i64, String)> {
        match self {
            PlanDeliberado::Snippet(plan) => plan.hosts.clone(),
            PlanDeliberado::Sincronizacion(plan) => vec![plan.host()],
            PlanDeliberado::Servicio(plan) => {
                vec![(plan.host_id, plan.host_nombre.clone())]
            }
            // El servidor valida `hosts_json` como el conjunto de hosts de las
            // pestañas, sin repetir y ordenado por id.
            PlanDeliberado::EscrituraVarios { hosts, .. } => hosts_por_id(hosts),
            PlanDeliberado::Agente(plan) => plan.hosts.clone(),
        }
    }

    /// El snippet que se ejecuta; ninguno en una sincronización.
    pub fn snippet_id(&self) -> Option<i64> {
        match self {
            PlanDeliberado::Snippet(plan) => Some(plan.snippet_id),
            PlanDeliberado::Agente(plan) => plan.snippet_id,
            PlanDeliberado::Sincronizacion(_)
            | PlanDeliberado::Servicio(_)
            | PlanDeliberado::EscrituraVarios { .. } => None,
        }
    }

    /// La acción del diálogo: «reiniciar nginx → 3 hosts (en pestaña)» o la
    /// de la sincronización entera.
    pub fn accion_visible(&self, ascii: bool) -> String {
        match self {
            PlanDeliberado::Snippet(plan) => {
                let destino = match plan.hosts.as_slice() {
                    [(_, host)] => host.clone(),
                    hosts => format!("{} hosts", hosts.len()),
                };
                let pestana = if plan.modo == ModoLanzamiento::Pestanas {
                    " (en pestaña)"
                } else {
                    ""
                };
                format!(
                    "{} {} {destino}{pestana}",
                    plan.nombre,
                    if ascii { "->" } else { "→" }
                )
            }
            PlanDeliberado::Sincronizacion(plan) => plan.accion(ascii),
            PlanDeliberado::Servicio(plan) => format!(
                "{} {} {} {}",
                plan.accion.texto(),
                plan.objetivo.nombre,
                if ascii { "->" } else { "→" },
                plan.host_nombre
            ),
            PlanDeliberado::EscrituraVarios { sesiones, hosts } => format!(
                "escribir en {} paneles {} {}",
                sesiones.len(),
                if ascii { "->" } else { "→" },
                nombres_unicos(hosts).join(" · ")
            ),
            PlanDeliberado::Agente(plan) => format!(
                "{} pide: {}",
                plan.agente,
                crate::ui::disposicion::adaptar(&plan.accion, ascii)
            ),
        }
    }

    /// La acción del título compacto: «reiniciar nginx → 3» o «sync web-prod
    /// → hetzner-01».
    pub fn accion_compacta(&self, ascii: bool) -> String {
        match self {
            PlanDeliberado::Snippet(plan) => {
                let destino = match plan.hosts.as_slice() {
                    [(_, host)] => host.clone(),
                    hosts => hosts.len().to_string(),
                };
                format!(
                    "{} {} {destino}",
                    plan.nombre,
                    if ascii { "->" } else { "→" }
                )
            }
            PlanDeliberado::Sincronizacion(plan) => plan.accion_corta(ascii),
            PlanDeliberado::Servicio(plan) => format!(
                "{} {} {} {}",
                plan.accion.texto(),
                plan.objetivo.nombre,
                if ascii { "->" } else { "→" },
                plan.host_nombre
            ),
            PlanDeliberado::EscrituraVarios { sesiones, .. } => format!(
                "escribir {} {} paneles",
                if ascii { "->" } else { "→" },
                sesiones.len()
            ),
            PlanDeliberado::Agente(plan) => format!(
                "{}: {}",
                plan.agente,
                crate::ui::disposicion::adaptar(&plan.accion, ascii)
            ),
        }
    }

    /// El objetivo del plan, si es una acción de servicio.
    pub fn objetivo_servicio(&self) -> Option<&magi_nucleo::servicios::Objetivo> {
        match self {
            PlanDeliberado::Servicio(plan) => Some(&plan.objetivo),
            PlanDeliberado::Agente(plan) => plan.objetivo.as_ref(),
            _ => None,
        }
    }
}

/// Hosts sin repetir y ordenados por nombre, para el texto del plan.
fn nombres_unicos(hosts: &[(i64, String)]) -> Vec<String> {
    let mut nombres: Vec<String> = Vec::new();
    for (_, nombre) in hosts {
        if !nombres.contains(nombre) {
            nombres.push(nombre.clone());
        }
    }
    nombres.sort();
    nombres
}

/// Hosts del plan sin repetir y ordenados por id (lo que valida el servidor
/// para la escritura en varios).
fn hosts_por_id(hosts: &[(i64, String)]) -> Vec<(i64, String)> {
    let mut unicos: Vec<(i64, String)> = Vec::new();
    for (id, nombre) in hosts {
        if !unicos.iter().any(|(otro, _)| otro == id) {
            unicos.push((*id, nombre.clone()));
        }
    }
    unicos.sort_by_key(|(id, _)| *id);
    unicos
}

/// Una deliberación abierta.
pub struct DeliberacionAbierta {
    pub token: u64,
    pub plan: PlanDeliberado,
    /// Por qué hay que deliberar («crítico», «3 hosts»…).
    pub motivos: Vec<String>,
    /// Una fila por host, en el orden del plan.
    pub filas: Vec<ComprobacionesHost>,
    pub maquina: MaquinaDeliberacion,
    /// Fila seleccionada (`↑` `↓` recorren los hosts si no caben).
    pub seleccion: usize,
    /// Primera fila de hosts visible en el último pintado (el diálogo la
    /// recalcula en cada pintado a partir de esta y de la selección).
    pub desplazamiento: usize,
    pub backup_horas: u64,
    pub inicio: Instant,
    /// Aviso de unidad crítica, si el plan es una acción sobre una de ellas
    /// (Fase 13): se pinta en rojo sobre la deliberación.
    pub critica: Option<String>,
    /// Una petición de agente: la persona ya abrió con `v` la orden, el diff o
    /// el comando enteros y el detalle llegó a pintarse (Fase 18). Mientras no,
    /// `Ctrl+K` no aprueba: la acción en una línea no dice todo lo que se
    /// aprueba. Sin sentido en las demás deliberaciones.
    pub detalle_visto: bool,
    _tareas: TareasComprobacion,
}

impl DeliberacionAbierta {
    pub fn consenso(&self) -> Consenso {
        consenso(self.filas.iter().flat_map(|fila| {
            Comprobacion::TODAS
                .iter()
                .map(move |comprobacion| fila.veredicto(*comprobacion))
        }))
    }

    fn celda(&mut self, host_id: i64, comprobacion: Comprobacion) -> Option<&mut Veredicto> {
        let fila = self.filas.iter_mut().find(|fila| fila.host_id == host_id)?;
        Some(match comprobacion {
            Comprobacion::Salud => &mut fila.salud,
            Comprobacion::Backup => &mut fila.backup,
            Comprobacion::Tests => &mut fila.tests,
        })
    }

    /// Con todas las celdas resueltas pasa a aprobada o bloqueada.
    fn resolver(&mut self) {
        let consenso = self.consenso();
        self.maquina.resolver(&consenso);
    }

    /// La fila que se inserta en `DELIBERACIONES` al resolver.
    fn nueva(
        &self,
        snippet_id: Option<i64>,
        resultado: ResultadoDeliberacion,
        motivo: Option<String>,
    ) -> NuevaDeliberacion {
        NuevaDeliberacion {
            snippet_id,
            accion: self.plan.accion(),
            hosts: self.plan.hosts(),
            comprobaciones: self.filas.clone(),
            resultado,
            bloqueada: self.consenso().rechazos > 0,
            motivo,
            usuario: deliberacion::usuario_del_sistema(),
        }
    }
}

/// Qué hace falta para una celda: ya decidida, o un trabajo que lanzar.
enum Celda {
    Decidida(Veredicto),
    Trabajo(Trabajo),
}

/// Veredicto con el dato saneado (texto de un remoto o de un comando local).
fn saneado(veredicto: Veredicto) -> Veredicto {
    let limpiar = |detalle: String| crate::snippets::salida::sanear_linea(&detalle, LARGO_DETALLE);
    match veredicto {
        Veredicto::Aprueba { detalle, ms } => Veredicto::Aprueba {
            detalle: limpiar(detalle),
            ms,
        },
        Veredicto::Rechaza { detalle, ms } => Veredicto::Rechaza {
            detalle: limpiar(detalle),
            ms,
        },
        otro => otro,
    }
}

/// Mueve la fila seleccionada `paso` filas, sin salirse de la tabla.
fn mover_seleccion(abierta: &mut DeliberacionAbierta, paso: i64) {
    let ultima = abierta.filas.len().saturating_sub(1) as i64;
    abierta.seleccion = (abierta.seleccion as i64 + paso).clamp(0, ultima) as usize;
}

fn rechazo(detalle: &str) -> Celda {
    Celda::Decidida(Veredicto::Rechaza {
        detalle: detalle.to_string(),
        ms: 0,
    })
}

impl App {
    /// El plan necesita deliberación (crítico, más de un host, hosts con
    /// verificaciones o una sincronización que borra): abre el diálogo MAGI y
    /// lanza las comprobaciones.
    pub(super) fn abrir_deliberacion(
        &mut self,
        plan: impl Into<PlanDeliberado>,
        motivos: Vec<MotivoDeliberacion>,
    ) {
        let plan = plan.into();
        if self.deliberacion.is_some() {
            self.mensaje("ya hay una deliberación MAGI abierta", true);
            return;
        }
        // En una acción de servicio (también la de un agente), MELCHIOR-1 no
        // cuenta el estado del propio objetivo (§7.2): ni el sondeo viejo ni el
        // nuevo que se haga ahora.
        let excluir: Vec<String> = match &plan {
            PlanDeliberado::Servicio(plan) => excluir_de_salud(&plan.objetivo),
            PlanDeliberado::Agente(plan) => plan
                .objetivo
                .as_ref()
                .map(excluir_de_salud)
                .unwrap_or_default(),
            _ => Vec::new(),
        };
        // Aviso de unidad crítica para la línea roja del diálogo (Fase 13).
        let critica = match &plan {
            PlanDeliberado::Servicio(plan) => self.servicios_critica(plan.host_id, &plan.objetivo),
            PlanDeliberado::Agente(plan) => plan
                .objetivo
                .as_ref()
                .and_then(|objetivo| self.servicios_critica(plan.detalle.host_id, objetivo)),
            _ => None,
        };
        let verificaciones = match self.almacen.verificaciones_por_host() {
            Ok(verificaciones) => verificaciones,
            Err(error) => {
                self.mensaje(
                    format!("no se pudieron leer las verificaciones previas: {error}"),
                    true,
                );
                return;
            }
        };
        let limites = Limites::desde_config(&self.config.deliberacion);
        let umbrales = self.config.flota.umbrales.clone();
        let todos: HashMap<i64, Host> = self
            .hosts
            .iter()
            .cloned()
            .map(|host| (host.id, host))
            .collect();
        let mut filas = Vec::new();
        let mut trabajos = Vec::new();
        // Una petición de sondeo por host, fijada aquí para MELCHIOR-1: el
        // proveedor no vuelve a leer el inventario al confirmar (T33).
        let mut peticiones = HashMap::new();
        for (host_id, nombre) in &plan.hosts() {
            let verificacion = verificaciones.get(host_id).cloned().unwrap_or_default();
            let mut celdas = Vec::new();
            for comprobacion in Comprobacion::TODAS {
                let celda = if !verificacion.activa(comprobacion) {
                    Celda::Decidida(Veredicto::NoActiva)
                } else {
                    match comprobacion {
                        Comprobacion::Salud => {
                            let ajustado;
                            let sondeo = match self.sondeos.get(host_id) {
                                Some(sondeo) if !excluir.is_empty() => {
                                    let mut copia = sondeo.clone();
                                    copia
                                        .servicios
                                        .retain(|nombre, _| !excluir.contains(nombre));
                                    ajustado = copia;
                                    Some(&ajustado)
                                }
                                otro => otro,
                            };
                            match salud::con_ultimo(sondeo, limites.salud_max, &umbrales) {
                                DecisionSalud::Aprueba(detalle) => {
                                    Celda::Decidida(Veredicto::Aprueba { detalle, ms: 0 })
                                }
                                DecisionSalud::Rechaza(detalle) => {
                                    Celda::Decidida(Veredicto::Rechaza { detalle, ms: 0 })
                                }
                                DecisionSalud::Sondear => match todos.get(host_id) {
                                    Some(host) => {
                                        peticiones.insert(
                                            *host_id,
                                            self.peticion_de_sondeo(host.clone(), &todos),
                                        );
                                        Celda::Trabajo(Trabajo::Salud {
                                            excluir: excluir.clone(),
                                        })
                                    }
                                    None => rechazo("el host ya no existe"),
                                },
                            }
                        }
                        Comprobacion::Backup => match verificacion.backup_ruta.clone() {
                            Some(ruta) => Celda::Trabajo(Trabajo::Backup {
                                ruta,
                                patron: verificacion.backup_patron.clone(),
                            }),
                            None => rechazo("sin ruta de backup configurada"),
                        },
                        Comprobacion::Tests => match verificacion.tests_comando.clone() {
                            Some(comando) => Celda::Trabajo(Trabajo::Tests { comando }),
                            None => rechazo("sin comando de tests configurado"),
                        },
                    }
                };
                celdas.push(match celda {
                    Celda::Decidida(veredicto) => saneado(veredicto),
                    Celda::Trabajo(trabajo) => {
                        trabajos.push((*host_id, comprobacion, trabajo));
                        Veredicto::Pendiente
                    }
                });
            }
            let mut celdas = celdas.into_iter();
            filas.push(ComprobacionesHost {
                host_id: *host_id,
                host: nombre.clone(),
                salud: celdas.next().unwrap_or(Veredicto::NoActiva),
                backup: celdas.next().unwrap_or(Veredicto::NoActiva),
                tests: celdas.next().unwrap_or(Veredicto::NoActiva),
            });
        }
        let token = SIGUIENTE_TOKEN.fetch_add(1, Ordering::Relaxed);
        let eventos = self.eventos_tx.clone();
        let enviar: Arc<dyn Fn(ResultadoComprobacion) + Send + Sync> = Arc::new(move |resultado| {
            let _ = eventos.send(Evento::Deliberacion(resultado));
        });
        let limite = tokio::time::Instant::now() + limites.limite;
        let proveedores: Arc<dyn magi_nucleo::deliberacion::Proveedores> =
            Arc::new(ProveedoresEscritorio::nuevo(
                self.servidor.clone(),
                peticiones,
                self.rutas.hogar.clone(),
                limite,
            ));
        let tareas = lanzar(
            self.runtime.handle(),
            token,
            trabajos,
            proveedores,
            limites,
            umbrales,
            limite,
            enviar,
        );
        let mut abierta = DeliberacionAbierta {
            token,
            plan,
            motivos: motivos.iter().map(MotivoDeliberacion::texto).collect(),
            filas,
            maquina: MaquinaDeliberacion::nueva(limites.motivo_min),
            seleccion: 0,
            desplazamiento: 0,
            backup_horas: limites.backup_horas,
            inicio: Instant::now(),
            critica,
            detalle_visto: false,
            _tareas: TareasComprobacion(tareas),
        };
        // Sin nada que esperar (todo decidido o nada activo) ya se resuelve.
        abierta.resolver();
        self.deliberacion = Some(abierta);
    }

    /// Resultado de una comprobación. El sondeo nuevo se guarda como
    /// cualquier otro (aunque la deliberación ya se haya cerrado).
    pub(super) fn resultado_deliberacion(&mut self, resultado: ResultadoComprobacion) {
        if let Some(sondeo) = resultado.sondeo {
            self.registrar_sondeo(sondeo);
        }
        let Some(abierta) = self.deliberacion.as_mut() else {
            return;
        };
        if abierta.token != resultado.token {
            return;
        }
        if let Some(celda) = abierta.celda(resultado.host_id, resultado.comprobacion) {
            if *celda == Veredicto::Pendiente {
                *celda = saneado(resultado.veredicto);
            }
        }
        abierta.resolver();
    }

    /// Teclas con la deliberación abierta: solo `Ctrl+K` ejecuta. `↑` `↓`
    /// recorren los hosts y `PgUp` `PgDn` los pasan de página en página
    /// (las filas que se ven en el último pintado).
    pub(super) fn tecla_deliberacion(&mut self, tecla: KeyEvent) {
        // Fase 18: `v` enseña la orden entera, el diff o el comando de lo que se
        // delibera (la acción en una línea no lo dice todo), salvo mientras se
        // escribe el motivo de un forzado.
        if tecla.code == KeyCode::Char('v') && !tecla.modifiers.contains(KeyModifiers::CONTROL) {
            let detalle = self
                .deliberacion
                .as_ref()
                .and_then(|abierta| match &abierta.plan {
                    PlanDeliberado::Agente(plan)
                        if abierta.maquina.fase != Fase::Motivo
                            && plan.pista_detalle().is_some() =>
                    {
                        Some((*plan.detalle).clone())
                    }
                    _ => None,
                });
            if let Some(detalle) = detalle {
                self.ver_detalle_agente(detalle);
                return;
            }
        }
        let ventana = self.disposicion.lista(Lista::DeliberacionHosts);
        let pagina = self.disposicion.filas(Lista::DeliberacionHosts) as i64;
        let Some(abierta) = self.deliberacion.as_mut() else {
            return;
        };
        // Las teclas parten de lo que se ve: el pintado pudo mover la ventana
        // (otro tamaño de terminal).
        if let Some(ventana) = ventana {
            abierta.desplazamiento = ventana.inicio;
        }
        let pagina = match tecla.code {
            KeyCode::PageUp => Some(-pagina),
            KeyCode::PageDown => Some(pagina),
            _ => None,
        };
        if let Some(paso) = pagina {
            mover_seleccion(abierta, paso);
            return;
        }
        match abierta.maquina.pulsar(&tecla) {
            AccionMaquina::Nada => {}
            AccionMaquina::Ayuda => self.ayuda = true,
            AccionMaquina::Mover(paso) => mover_seleccion(abierta, i64::from(paso)),
            AccionMaquina::Cancelar => self.cancelar_deliberacion(),
            AccionMaquina::Ejecutar { forzada, motivo } => {
                // Una petición de agente no se aprueba sin haber visto lo que
                // se aprueba: la acción en una línea (80 bytes) y el diálogo
                // compacto no dicen la orden, el diff ni el comando enteros.
                if let Some(aviso) = self.detalle_sin_ver() {
                    self.mensaje(aviso, true);
                    return;
                }
                self.confirmar_deliberacion(forzada, motivo)
            }
        }
    }

    /// Si la deliberación abierta es de una petición de agente con una orden, un
    /// diff o un comando que la persona aún no ha abierto con `v` (o que no
    /// llegó a pintarse), el aviso que se le da en lugar de aprobar.
    fn detalle_sin_ver(&self) -> Option<String> {
        let abierta = self.deliberacion.as_ref()?;
        let PlanDeliberado::Agente(plan) = &abierta.plan else {
            return None;
        };
        let pista = plan.pista_detalle()?;
        if abierta.detalle_visto {
            return None;
        }
        // Escribiendo el motivo de un forzado, `v` es una letra del campo.
        let como = if abierta.maquina.fase == Fase::Motivo {
            "sal del motivo con Esc y pulsa v"
        } else {
            "pulsa v"
        };
        Some(format!(
            "mira antes lo que vas a aprobar: {como} para ver {pista}"
        ))
    }

    /// El snippet del plan si aún existe: si se borró con el diálogo abierto,
    /// la fila de `DELIBERACIONES` conserva la acción en texto (7.9).
    fn snippet_vigente(&self, snippet_id: i64) -> Option<i64> {
        self.almacen
            .obtener_snippet(snippet_id)
            .ok()
            .map(|snippet| snippet.id)
    }

    /// El snippet del plan si aún existe (ninguno en una sincronización).
    fn snippet_del_plan(&self, plan: &PlanDeliberado) -> Option<i64> {
        plan.snippet_id()
            .and_then(|snippet_id| self.snippet_vigente(snippet_id))
    }

    /// `Ctrl+K` con consenso o forzada: inserta la fila y lanza el plan con
    /// la deliberación que lo autoriza.
    fn confirmar_deliberacion(&mut self, forzada: bool, motivo: Option<String>) {
        let Some(abierta) = self.deliberacion.take() else {
            return;
        };
        let resultado = if forzada {
            ResultadoDeliberacion::Forzada
        } else {
            ResultadoDeliberacion::Aprobada
        };
        let snippet_id = self.snippet_del_plan(&abierta.plan);
        let nueva = abierta.nueva(snippet_id, resultado, motivo.clone());
        match self.almacen.crear_deliberacion(&nueva) {
            Ok(id) => {
                let plan = abierta.plan.clone();
                drop(abierta);
                let deliberacion = Some(DeliberacionLanzada {
                    id,
                    forzada,
                    motivo,
                });
                match plan {
                    PlanDeliberado::Snippet(plan) => self.lanzar_plan(plan, deliberacion),
                    PlanDeliberado::Sincronizacion(plan) => {
                        self.lanzar_sincronizacion(*plan, deliberacion)
                    }
                    PlanDeliberado::Servicio(plan) => {
                        let pendiente = crate::app::servicios::AccionPendiente {
                            host_id: plan.host_id,
                            host_nombre: plan.host_nombre,
                            objetivo: plan.objetivo,
                            accion: plan.accion,
                        };
                        self.ejecutar_accion_servicio(pendiente, deliberacion);
                    }
                    PlanDeliberado::EscrituraVarios { sesiones, .. } => {
                        self.iniciar_escritura_varios_desde_sesiones(
                            sesiones,
                            deliberacion.map(|deliberacion| deliberacion.id),
                        );
                    }
                    // Fase 18: la aprobación de la petición de agente lleva la
                    // deliberación; el servidor la recomprueba.
                    PlanDeliberado::Agente(plan) => {
                        self.resolver_agente_deliberado(plan, deliberacion);
                    }
                }
            }
            Err(error) => {
                // Sin fila el servidor rechazaría la ejecución: no se lanza.
                self.mensaje(
                    format!(
                        "no se pudo registrar la deliberación: {error}; no se ha ejecutado nada"
                    ),
                    true,
                );
            }
        }
    }

    /// `Esc`: fila con resultado «cancelada» y `deliberacion_cancelada` en el
    /// registro. No se ejecuta nada.
    fn cancelar_deliberacion(&mut self) {
        let Some(abierta) = self.deliberacion.take() else {
            return;
        };
        let snippet_id = self.snippet_del_plan(&abierta.plan);
        let nueva = abierta.nueva(snippet_id, ResultadoDeliberacion::Cancelada, None);
        drop(abierta);
        match self.almacen.crear_deliberacion(&nueva) {
            Ok(id) => {
                let detalle = match self.almacen.obtener_deliberacion(id) {
                    Ok(fila) => deliberacion::detalle_registro(&fila, None),
                    Err(_) => format!("deliberación #{id} · {}", nueva.accion),
                };
                self.anotar(
                    crate::registro::DELIBERACION_CANCELADA,
                    None,
                    None,
                    &detalle,
                    ResultadoRegistro::Ok,
                );
                self.mensaje("deliberación cancelada: no se ha ejecutado nada", false);
            }
            Err(error) => self.mensaje(
                format!("deliberación cancelada, pero no se pudo registrar: {error}"),
                true,
            ),
        }
    }
}

impl DeliberacionAbierta {
    /// Una deliberación sin tareas, para probar el diálogo (también desde
    /// las pruebas de `tests/`).
    #[doc(hidden)]
    pub fn de_prueba(
        plan: impl Into<PlanDeliberado>,
        filas: Vec<ComprobacionesHost>,
        motivo_min: usize,
    ) -> Self {
        let mut abierta = Self {
            token: 0,
            plan: plan.into(),
            motivos: vec!["crítico".to_string()],
            filas,
            maquina: MaquinaDeliberacion::nueva(motivo_min),
            seleccion: 0,
            desplazamiento: 0,
            backup_horas: 24,
            inicio: Instant::now(),
            critica: None,
            detalle_visto: false,
            _tareas: TareasComprobacion(Vec::new()),
        };
        abierta.resolver();
        abierta
    }
}

impl App {
    /// Abre la deliberación MAGI para una acción de servicio (Fase 13): un
    /// solo host y la acción en la cabecera; MELCHIOR-1 no cuenta el estado
    /// del propio objetivo.
    pub(super) fn abrir_deliberacion_servicio(
        &mut self,
        pendiente: crate::app::servicios::AccionPendiente,
    ) {
        let comprobacion = if magi_nucleo::servicios::acciones::comprueba_configuracion(
            &pendiente.objetivo,
            pendiente.accion,
        ) {
            self.servicios_comprobacion_texto(pendiente.host_id, &pendiente.objetivo)
        } else {
            None
        };
        let plan = PlanServicio {
            host_id: pendiente.host_id,
            host_nombre: pendiente.host_nombre.clone(),
            objetivo: pendiente.objetivo.clone(),
            accion: pendiente.accion,
            comprobacion,
        };
        let mut motivos = Vec::new();
        if self
            .servicios_critica(pendiente.host_id, &pendiente.objetivo)
            .is_some()
        {
            motivos.push(MotivoDeliberacion::Critico);
        }
        self.abrir_deliberacion(plan, motivos);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::agentes::peticiones::{NecesidadSudo, PlanDeliberacionAgente};

    fn detalle(
        objetivo: Option<&str>,
        plan: Option<PlanDeliberacionAgente>,
    ) -> DetallePeticionAgente {
        DetallePeticionAgente {
            ruta_real: None,
            peticion: 1 << 50,
            agente: "claude".to_string(),
            host_id: 7,
            host: "web-01".to_string(),
            herramienta: "accion_servicio".to_string(),
            modo: "operar".to_string(),
            creada_epoca: 1,
            caduca_epoca: 601,
            sudo: NecesidadSudo::No,
            orden: None,
            plazo_seg: None,
            ruta: None,
            cabecera: None,
            diff: None,
            bytes_antes: None,
            bytes_despues: None,
            sha256_actual: None,
            objetivo: objetivo.map(str::to_string),
            accion: None,
            snippet: None,
            comando: None,
            plan,
            libre: false,
            sudo_libre: false,
            aviso_arranque: None,
        }
    }

    fn plan_de(accion: &str, hosts: Vec<(i64, String)>) -> PlanDeliberacionAgente {
        PlanDeliberacionAgente {
            accion: accion.to_string(),
            hosts,
            snippet_id: Some(3),
        }
    }

    #[test]
    fn el_objetivo_del_detalle_es_tipo_y_nombre_o_nada() {
        let unidad = objetivo_de_detalle("unidad nginx.service").expect("unidad");
        assert_eq!(unidad.nombre, "nginx.service");
        assert_eq!(unidad.tipo, TipoObjetivo::Unidad);
        assert_eq!(
            objetivo_de_detalle("  contenedor web  ").map(|o| o.tipo),
            Some(TipoObjetivo::Contenedor)
        );
        for malo in [
            "",
            "nginx.service",
            "cosa nginx",
            "unidad",
            "unidad ",
            "unidad a b",
            "unidad ng\u{1b}inx",
            "unidad a\tb",
        ] {
            assert!(objetivo_de_detalle(malo).is_none(), "{malo:?}");
        }
        assert!(objetivo_de_detalle(&format!("unidad {}", "x".repeat(256))).is_none());
    }

    #[test]
    fn un_timer_excluye_tambien_el_servicio_que_lanza() {
        let timer = Objetivo {
            tipo: TipoObjetivo::Timer,
            nombre: "backup.timer".to_string(),
        };
        assert_eq!(
            excluir_de_salud(&timer),
            vec!["backup.timer", "backup.service"]
        );
        assert_eq!(
            excluir_de_salud(&Objetivo::unidad("nginx.service")),
            vec!["nginx.service"]
        );
    }

    #[test]
    fn el_plan_de_un_agente_sale_del_detalle_y_solo_si_trae_plan() {
        assert!(PlanAgente::desde_detalle(detalle(None, None), None).is_none());
        let plan = PlanAgente::desde_detalle(
            detalle(
                Some("unidad nginx.service"),
                Some(plan_de(
                    "reiniciar nginx.service → web-01",
                    vec![(7, "web-01".to_string())],
                )),
            ),
            Some(Secreto::nuevo("no-sale")),
        )
        .expect("plan");
        assert_eq!(plan.peticion, 1 << 50);
        assert_eq!(plan.snippet_id, Some(3));
        assert_eq!(
            plan.objetivo.as_ref().map(|o| o.nombre.as_str()),
            Some("nginx.service")
        );
        // Los hosts vacíos caen al host de la petición.
        let sin_hosts =
            PlanAgente::desde_detalle(detalle(None, Some(plan_de("ejecutar", Vec::new()))), None)
                .expect("plan");
        assert_eq!(sin_hosts.hosts, vec![(7, "web-01".to_string())]);
        // El depurado no enseña la contraseña de sudo.
        let depurado = format!("{:?}", PlanDeliberado::Agente(plan));
        assert!(!depurado.contains("no-sale"), "{depurado}");
    }

    #[test]
    fn el_plan_de_un_agente_dice_su_accion_sus_hosts_y_su_snippet() {
        let plan = PlanDeliberado::from(
            PlanAgente::desde_detalle(
                detalle(
                    None,
                    Some(plan_de(
                        "reiniciar nginx.service → web-01",
                        vec![(7, "web-01".to_string())],
                    )),
                ),
                None,
            )
            .expect("plan"),
        );
        // Lo que va a DELIBERACIONES es el texto del servidor, tal cual.
        assert_eq!(plan.accion(), "reiniciar nginx.service → web-01");
        assert_eq!(plan.hosts(), vec![(7, "web-01".to_string())]);
        assert_eq!(plan.snippet_id(), Some(3));
        assert_eq!(
            plan.accion_visible(false),
            "claude pide: reiniciar nginx.service → web-01"
        );
        // En ASCII, sin glifos Unicode (la flecha del texto del servidor también).
        assert!(plan.accion_visible(true).is_ascii());
        assert!(plan.accion_compacta(true).is_ascii());
        assert_eq!(
            plan.accion_compacta(false),
            "claude: reiniciar nginx.service → web-01"
        );
        assert!(plan.objetivo_servicio().is_none());
    }
}
