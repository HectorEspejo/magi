//! El panel de agentes de la pestaña (informe de la Fase 18b, §4.4, §4.7,
//! §6.2 y §6.5): `prefijo k` en la Sesión abre, encima del terminal, el panel
//! del host del panel enfocado (o el del aviso de la barra). Arriba, el modo del
//! host y lo que le queda, y el sudo de su vía libre; en medio, sus peticiones
//! pendientes, con la elegida **entera** (la misma `DialogoAprobacion` de la
//! vista Agentes, incrustada); después, el resumen FIN DE LA VÍA LIBRE de ese
//! host si espera; abajo, lo último que hizo el agente en él.
//!
//! Reglas que sigue este módulo (las de toda aprobación, T164 y T33):
//!
//! - El panel es un `Dialogo::PanelAgentes`: coge todas las teclas y el pegado
//!   antes que el remoto y se pinta encima. **Nunca se abre solo** (solo con
//!   `prefijo k` o la paleta) y **nunca se cierra solo**: lo cierran `Esc`,
//!   `q` o `prefijo k`, y ni lo escrito ni la tecla de cierre llegan al
//!   terminal.
//! - Lleva fijado el host (id y nombre al abrir). La petición elegida es una
//!   `DialogoAprobacion` con su id y sus datos fijados: `Ctrl+K` solo aprueba
//!   lo pintado entero (medido por columnas, como en la vista), y si deja de
//!   estar pendiente con la contraseña o el motivo a medias queda «YA NO
//!   PENDIENTE» en rojo sin poder aprobar ni rechazar.
//! - Si la elegida desaparece sin que la persona lo pida (otra ventana la
//!   resolvió, el agente la canceló, caducó), el panel no carga la siguiente
//!   solo y arma su guarda de teclas: lo que se tecleaba para la que se fue no
//!   cae en `t`, `m`, `q`…
//! - Lo mismo cuando la elegida no tiene dónde escribir lo que se teclea
//!   (revisión de cierre de la 18b, C-1 y C-2): mientras carga, lo de escribir
//!   es suyo y no hace nada (salvo `Esc`, que cierra); si llega una petición de
//!   sudo sin campo (la contraseña en memoria, o bloqueada tras tres
//!   rechazos), o lo tecleado al cargar no tiene dónde ir, se arma la guarda, y
//!   cada tecla de escribir que no hace nada la vuelve a armar: la contraseña
//!   tecleada de corrido, como la pide la barra, no cae en `q` (y de ahí al
//!   terminal), `t`, `m` ni `x` (su motivo llegaría al agente). `Esc` y
//!   `prefijo k` siguen cerrando.
//! - El resumen FIN del host cuenta como visto al cerrar el panel solo si se
//!   pintó entero (todas sus filas, aunque fuera bajando por ellas), por
//!   resumen (C-3): el que no cupo, el que tapaba el modo estrecho o el que
//!   llegó después del último pintado sigue esperando.
//! - Las peticiones del panel y las de la vista Agentes son la misma cola (la
//!   lista del servidor): lo resuelto en un sitio desaparece del otro.
//! - Lo que delibera abre la deliberación MAGI **encima** del panel. Como los
//!   diálogos se pintan sobre la deliberación y se quedan sus teclas, el panel
//!   no puede seguir arriba ni en la pila mientras tanto: se aparca
//!   (`EstadoAgentes::panel_aparcado`) y vuelve al terminar la deliberación
//!   (con la petición «aprobando…» como elegida, si se aprobó). Aparcado
//!   tampoco deja pasar al remoto el ratón ni el pegado.
//!
//! `↑` `↓` eligen la fila (petición, FIN o ÚLTIMO) y `PgUp` `PgDn` desplazan la
//! orden, el diff o el comando de la elegida: por eso aquí «baja hasta el
//! final» dice `PgDn`.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::agentes::modos;
use crate::agentes::peticiones::{
    Comprobacion, EstadoLibre, InfoActividadAgente, InfoLibreHost, InfoPeticionAgente,
    InfoRetencionSudo, NecesidadSudo, ResumenHostLibre, SudoLibre,
};
use crate::agentes::protocolo::EstadoPeticion;
use crate::almacen::agentes::{DestinoModo, ModoAgente, ModoDado};
use crate::app::agentes::fin_libre::{carpeta_de, FilaFin};
use crate::app::agentes::{
    limpiar, minutos_que_quedan, texto_de_destinos, texto_de_via_libre_quitada, Cursor,
    DestinoFijo, DialogoAgentes, FormularioModo, GuardaDeTeclas, PedidoLibre, QuitadosPropios,
};
use crate::app::agentes_aprobacion::{
    es_de_escribir, escribe_o_obsoleta, por_que_no_se_escribe, tiene_texto_a_medias,
    DialogoAprobacion, FaseAprobacion, Siguiente,
};
use crate::protocolo::MensajeCliente;
use crate::ui::disposicion::{FinPintado, Lista};

use super::{App, Dialogo};

/// Filas de ÚLTIMO: lo último que hizo el agente en el host.
pub const FILAS_ULTIMO: usize = 5;

// ------------------------------------------------------------ las filas

/// La identidad de una fila del panel, para que el cursor no salte cuando el
/// servidor manda las listas otra vez (`Cursor<ClaveFila>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClaveFila {
    /// Una petición pendiente del host (su id, rango 2^50).
    Peticion(u64),
    /// Una fila del resumen FIN DE LA VÍA LIBRE del host que espera: el modo
    /// de la vía y la posición de la fila entre las de ese host.
    Fin { modo_id: i64, indice: usize },
    /// Una fila de ÚLTIMO (el id de la petición de la actividad).
    Ultimo(u64),
}

/// Una fila del panel, con lo que hace falta para pintarla y actuar sobre ella.
/// El cursor (`↑` `↓`) recorre, en este orden, las peticiones pendientes del
/// host, las filas de su resumen FIN y las de ÚLTIMO.
#[derive(Debug, Clone)]
pub enum FilaPanel {
    Peticion(InfoPeticionAgente),
    Fin {
        modo_id: i64,
        indice: usize,
        /// La fila del resumen (su `host` es el índice en `resumen.hosts` del
        /// pendiente del que sale).
        fila: FilaFin,
        /// El host del resumen al que pertenece la fila (saneado).
        host: ResumenHostLibre,
    },
    Ultimo(InfoActividadAgente),
}

impl FilaPanel {
    /// La identidad de la fila.
    #[must_use]
    pub fn clave(&self) -> ClaveFila {
        match self {
            FilaPanel::Peticion(info) => ClaveFila::Peticion(info.id),
            FilaPanel::Fin {
                modo_id, indice, ..
            } => ClaveFila::Fin {
                modo_id: *modo_id,
                indice: *indice,
            },
            FilaPanel::Ultimo(fila) => ClaveFila::Ultimo(fila.id),
        }
    }

    /// El bloque al que pertenece la fila.
    #[must_use]
    pub fn bloque(&self) -> BloquePanel {
        match self {
            FilaPanel::Peticion(_) => BloquePanel::Peticiones,
            FilaPanel::Fin { .. } => BloquePanel::Fin,
            FilaPanel::Ultimo(_) => BloquePanel::Ultimo,
        }
    }
}

/// Los bloques del panel. Por debajo de `ESTRECHO_PANEL_AGENTES` columnas se
/// ve uno cada vez: el de la fila del cursor (T45).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BloquePanel {
    /// PENDIENTE, con la petición elegida entera debajo.
    #[default]
    Peticiones,
    /// FIN DE LA VÍA LIBRE de ese host (si su resumen espera).
    Fin,
    /// ÚLTIMO: lo último que hizo el agente en el host.
    Ultimo,
}

// ------------------------------------------------------------ cabecera

/// La cabecera del panel: el modo del host y lo que queda, por qué destino lo
/// tiene, y su vía libre con su sudo. Se calcula en cada pintado de lo que la
/// ventana sabe (los modos del almacén y la última `LibreAgentes`).
#[derive(Debug, Clone, Default)]
pub struct CabeceraPanel {
    /// El host existe todavía en el inventario.
    pub existe: bool,
    /// El modo efectivo (el mayor de los que lo cubren); `None`: sin modo (los
    /// agentes no lo ven).
    pub modo: Option<ModoAgente>,
    /// Por qué destinos le llega («host web-01», «grupo produccion»…).
    pub por: Vec<String>,
    /// Minutos que le quedan al modo efectivo.
    pub quedan_min: Option<i64>,
    /// La vía libre del host, si la tiene (abierta, suspendida o cerrándose).
    pub libre: Option<InfoLibreHost>,
    /// La contraseña de sudo retenida en el host (Fase 18c), si la hay.
    pub retenida: Option<InfoRetencionSudo>,
    /// Los modos que son solo de este host (`m` los cambia; los demás, en la
    /// vista).
    pub propios: Vec<i64>,
    /// Los demás destinos que lo cubren (grupos, etiquetas, «todos» o modos de
    /// varios destinos): se cambian en la vista Agentes.
    pub tambien: Vec<String>,
    /// El host lleva `sin-agentes` o no es `ssh`: `m` no da modos.
    pub sin_agentes: bool,
}

// ------------------------------------------------------------ el panel

/// El panel de agentes de la pestaña (va dentro de `Dialogo::PanelAgentes`).
#[derive(Debug)]
pub struct PanelAgentes {
    /// El host del panel, fijado al abrir (T33).
    pub host_id: i64,
    /// Su nombre al abrir (si el host se borra, el panel lo sigue diciendo).
    pub host: String,
    /// La fila elegida, por identidad.
    pub cursor: Cursor<ClaveFila>,
    /// La petición elegida, entera: la misma `DialogoAprobacion` de la vista,
    /// con su contraseña, sus dos opciones y su «YA NO PENDIENTE». `None` si
    /// el cursor no está en una petición, o tras un cierre que no pidió la
    /// persona (hasta que mueva el cursor o pulse `↵`).
    pub elegida: Option<Box<DialogoAprobacion>>,
    /// Al llegar el cursor a una petición se pide su detalle. `false` tras un
    /// cierre que no pidió la persona: la siguiente no se carga sola.
    pub cargar_al_elegir: bool,
    /// La guarda de teclas tras un cierre de la elegida que no pidió la
    /// persona, o al llegar una elegida sin campo donde escribir lo que se
    /// teclea (las de escribir no llegan a `t`, `m`, `q`, `x`…).
    pub guarda: GuardaDeTeclas,
    /// Se pulsó el prefijo dentro del panel: `k` lo cierra; cualquier otra
    /// tecla se traga (nada llega al remoto).
    pub prefijo: bool,
    /// Cuándo se abrió.
    pub abierto_en: Instant,
    /// Las filas del resumen FIN DE LA VÍA LIBRE de este host que llegaron a
    /// pintarse en el panel (su posición entre las del host), por resumen: el
    /// modo y la hora de armado (`generado_epoca`, que sube si se le une otro).
    /// Las apunta el pintado (`Disposicion::fin_pintado`) y se juntan entre
    /// pintados (el FIN largo se ve bajando): al cerrar el panel, solo cuenta
    /// como visto el resumen con todas sus filas pintadas (C-3). Lo que llega
    /// de nuevo de un modo lo olvida.
    pub fin_visto: HashMap<(i64, i64), HashSet<usize>>,
}

impl PanelAgentes {
    /// Un panel recién abierto para un host, sin petición elegida.
    #[must_use]
    pub fn nuevo(host_id: i64, host: impl Into<String>) -> Self {
        Self {
            host_id,
            host: host.into(),
            cursor: Cursor::default(),
            elegida: None,
            cargar_al_elegir: true,
            guarda: GuardaDeTeclas::default(),
            prefijo: false,
            abierto_en: Instant::now(),
            fin_visto: HashMap::new(),
        }
    }

    /// Apunta las filas de FIN que se pintaron en el último pintado.
    pub fn apuntar_fin_pintado(&mut self, pintado: &[FinPintado]) {
        for resumen in pintado {
            self.fin_visto
                .entry((resumen.modo_id, resumen.generado))
                .or_default()
                .extend(resumen.filas.iter().copied());
        }
    }

    /// ¿Se pintaron en el panel las `filas` filas que tiene este host en el
    /// resumen de ese modo y esa hora de armado? Sin filas, no.
    #[must_use]
    pub fn fin_visto_entero(&self, modo_id: i64, generado: i64, filas: usize) -> bool {
        filas > 0
            && self
                .fin_visto
                .get(&(modo_id, generado))
                .is_some_and(|vistas| (0..filas).all(|indice| vistas.contains(&indice)))
    }

    /// Lo que llega otra vez de un modo es nuevo: sus filas pintadas ya no
    /// cuentan.
    pub fn olvidar_fin_de(&mut self, modo_id: i64) {
        self.fin_visto.retain(|(modo, _), _| *modo != modo_id);
    }

    /// Pega texto en el campo de la elegida con el foco (la contraseña de sudo
    /// o el motivo del rechazo). `false` si no hay campo: el pegado se
    /// descarta (nunca va al terminal).
    pub fn pegar_texto(&mut self, texto: &str) -> bool {
        // Tras un cierre que no pidió la persona, el pegado de quien seguía
        // escribiendo se traga con la misma guarda que las teclas.
        if self.guarda.traga_pegado(Instant::now()) {
            return true;
        }
        // Un pegado rompe la secuencia del prefijo.
        self.prefijo = false;
        match self.elegida.as_mut() {
            Some(elegida) => elegida.pegar_texto(texto),
            None => false,
        }
    }

    /// ¿Lo que se pegue ahora va a la contraseña de sudo de la elegida? (El
    /// pegado se borra de la memoria al copiarla.)
    #[must_use]
    pub fn pega_secreto(&self) -> bool {
        self.elegida
            .as_deref()
            .is_some_and(DialogoAprobacion::pega_secreto)
    }

    /// El bloque que se ve en estrecho: el de la fila del cursor.
    #[must_use]
    pub fn bloque_actual(&self, filas: &[FilaPanel]) -> BloquePanel {
        let claves: Vec<ClaveFila> = filas.iter().map(FilaPanel::clave).collect();
        filas
            .get(self.cursor.posicion(&claves))
            .map_or(BloquePanel::Peticiones, FilaPanel::bloque)
    }
}

// ------------------------------------------------------------ la pestaña

/// El host de un panel de la Sesión al que se refiere el panel de agentes (el
/// de `prefijo k` y el del aviso de la barra).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostDelPanel {
    pub host_id: i64,
    pub host: String,
    /// El panel de la Sesión donde está su pestaña.
    pub panel: usize,
    /// Es el panel enfocado.
    pub enfocado: bool,
}

/// La clase de una petición, lo único que dicen de ella la barra y el panel
/// cerrado (T140): nunca la orden ni la ruta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClasePeticion {
    Sudo,
    Escribir,
    Orden,
    Accion,
    Snippet,
    LeerSensible,
}

impl ClasePeticion {
    /// Lo que pide, para «claude pide sudo en web-01».
    #[must_use]
    pub fn texto(self) -> &'static str {
        match self {
            ClasePeticion::Sudo => "sudo",
            ClasePeticion::Escribir => "escribir",
            ClasePeticion::Orden => "una orden",
            ClasePeticion::Accion => "una acción",
            ClasePeticion::Snippet => "un snippet",
            ClasePeticion::LeerSensible => "leer un sensible",
        }
    }
}

/// La clase de una petición: sudo si pide sudo (también el permiso de sudo de
/// una vía libre); si no, la de su herramienta.
#[must_use]
pub fn clase_de_peticion(info: &InfoPeticionAgente) -> ClasePeticion {
    if info.sudo_libre || info.sudo != NecesidadSudo::No {
        return ClasePeticion::Sudo;
    }
    match info.herramienta.as_str() {
        "escribir_fichero" => ClasePeticion::Escribir,
        "accion_servicio" => ClasePeticion::Accion,
        "lanzar_snippet" => ClasePeticion::Snippet,
        "leer_fichero" => ClasePeticion::LeerSensible,
        _ => ClasePeticion::Orden,
    }
}

impl App {
    /// El panel de agentes abierto (arriba, en la pila o aparcado bajo una
    /// deliberación MAGI que salió de él), si lo hay. Para las pruebas y la
    /// barra.
    #[doc(hidden)]
    #[must_use]
    pub fn panel_agentes(&self) -> Option<&PanelAgentes> {
        self.dialogo
            .iter()
            .chain(self.pila_dialogos.iter())
            .find_map(|dialogo| match dialogo {
                Dialogo::PanelAgentes(panel) => Some(&**panel),
                _ => None,
            })
            .or(self.agentes.panel_aparcado.as_deref())
    }

    /// La primera petición pendiente de un host que se ve en la Sesión: la del
    /// panel enfocado antes que la de otro panel visible. Es la que dice la
    /// barra con `^] k` y la que abre `prefijo k` si el panel enfocado no tiene
    /// ninguna. `None` fuera de la Sesión o sin peticiones de esos hosts.
    #[must_use]
    pub fn peticion_de_la_pestana(&self) -> Option<(&InfoPeticionAgente, HostDelPanel)> {
        if self.vista != crate::ui::Vista::Sesion {
            return None;
        }
        let enfocado = self.paneles.enfocado();
        let mut visibles: Vec<HostDelPanel> = self
            .paneles_visibles()
            .into_iter()
            .filter_map(|(panel, indice)| {
                let pestana = self.pestanas.get(indice)?;
                // Los escritorios no tienen agentes.
                if pestana.escritorio_id.is_some() {
                    return None;
                }
                Some(HostDelPanel {
                    host_id: pestana.host_id,
                    host: pestana.host_nombre.clone(),
                    panel,
                    enfocado: panel == enfocado,
                })
            })
            .collect();
        // El enfocado primero; los demás, en su orden.
        visibles.sort_by_key(|host| !host.enfocado);
        let pendientes = self.agentes.pendientes();
        visibles.into_iter().find_map(|host| {
            pendientes
                .iter()
                .find(|info| info.host_id == host.host_id)
                .map(|info| (*info, host))
        })
    }

    /// Las filas del panel de un host: sus peticiones pendientes, las filas de
    /// su resumen FIN que espera y lo último de su actividad (hasta
    /// [`FILAS_ULTIMO`]), saneadas y acotadas. Se recalculan en cada tecla y en
    /// cada pintado (no se guardan, T45).
    #[must_use]
    pub fn filas_del_panel(&self, host_id: i64) -> Vec<FilaPanel> {
        // PENDIENTE: las del host, en el orden del servidor (ya saneadas al
        // llegar).
        let mut filas: Vec<FilaPanel> = self
            .agentes
            .pendientes()
            .into_iter()
            .filter(|info| info.host_id == host_id)
            .map(|info| FilaPanel::Peticion(info.clone()))
            .collect();
        // FIN DE LA VÍA LIBRE: las filas de ese host de los resúmenes que
        // esperan (el panel no se apropia del resumen: solo lo enseña).
        for pendiente in &self.agentes.resumenes.pendientes {
            let vista = &pendiente.vista;
            for (posicion, host) in vista.resumen.hosts.iter().enumerate() {
                if host.host_id != host_id {
                    continue;
                }
                let suyas = vista.filas.iter().filter(|fila| fila.host == posicion);
                for (indice, fila) in suyas.enumerate() {
                    filas.push(FilaPanel::Fin {
                        modo_id: vista.resumen.modo_id,
                        indice,
                        fila: fila.clone(),
                        host: host.clone(),
                    });
                }
            }
        }
        // ÚLTIMO: la actividad no lleva el id del host, va por su nombre (como
        // en la vista); lo pendiente ya está arriba.
        if let Some(nombre) = self.nombre_del_host_del_panel(host_id) {
            let suyas: Vec<&InfoActividadAgente> = self
                .agentes
                .actividad
                .iter()
                .filter(|fila| fila.host == nombre && fila.estado != EstadoPeticion::Pendiente)
                .collect();
            let desde = suyas.len().saturating_sub(FILAS_ULTIMO);
            filas.extend(
                suyas[desde..]
                    .iter()
                    .map(|fila| FilaPanel::Ultimo((*fila).clone())),
            );
        }
        filas
    }

    /// El nombre del host de un panel, saneado como los de la actividad: el del
    /// inventario o, si se borró, el de su pestaña o el que fijó el panel.
    fn nombre_del_host_del_panel(&self, host_id: i64) -> Option<String> {
        let nombre = self
            .hosts
            .iter()
            .find(|host| host.id == host_id)
            .map(|host| host.nombre.clone())
            .or_else(|| {
                self.pestanas
                    .iter()
                    .find(|pestana| pestana.host_id == host_id && pestana.escritorio_id.is_none())
                    .map(|pestana| pestana.host_nombre.clone())
            })
            .or_else(|| {
                self.panel_agentes()
                    .filter(|panel| panel.host_id == host_id)
                    .map(|panel| panel.host.clone())
            })?;
        Some(limpiar(&nombre))
    }

    /// La vía libre de un host que dice el servidor (`LibreAgentes`): la
    /// abierta antes que la suspendida y esta antes que la que se cierra.
    fn libre_del_host(&self, host_id: i64) -> Option<&InfoLibreHost> {
        self.agentes
            .libres
            .iter()
            .filter(|libre| libre.host_id == host_id)
            .min_by_key(|libre| match libre.estado {
                EstadoLibre::Abierta => 0,
                EstadoLibre::Suspendida => 1,
                EstadoLibre::Cerrando => 2,
            })
    }

    /// La cabecera del panel de un host: el modo efectivo (el mayor de los
    /// vigentes que lo cubren, con *libre* como *con aprobación* si tiene
    /// verificaciones o su vía está suspendida), lo que le queda, por qué
    /// destinos, los modos propios y los demás, y su vía libre. De lo que la
    /// ventana sabe: los modos del almacén y la última `LibreAgentes`.
    #[must_use]
    pub fn cabecera_panel_agentes(&self, host_id: i64) -> CabeceraPanel {
        let libre = self.libre_del_host(host_id).cloned();
        let Some(host) = self.hosts.iter().find(|host| host.id == host_id) else {
            return CabeceraPanel {
                existe: false,
                libre,
                ..CabeceraPanel::default()
            };
        };
        let ahora = crate::modelo::fecha_ahora();
        let vigentes = modos::vigentes(&self.agentes.modos, &ahora);
        let cubren: Vec<&ModoDado> = vigentes
            .iter()
            .copied()
            .filter(|modo| modos::cubre(modo, host))
            .collect();
        let solo_este = [DestinoModo::Host(host_id)];
        let propios: Vec<i64> = cubren
            .iter()
            .filter(|modo| modo.destinos == solo_este)
            .map(|modo| modo.id)
            .collect();
        // Los demás, uno por modo: un modo de varios destinos no se recorta a
        // medias (se cambia entero en la vista).
        let mut tambien: Vec<String> = Vec::new();
        for modo in cubren.iter().filter(|modo| !propios.contains(&modo.id)) {
            let texto = texto_de_destinos(&modo.destinos, &self.hosts, &self.grupos);
            if !tambien.contains(&texto) {
                tambien.push(texto);
            }
        }
        let condiciones = modos::CondicionesHost {
            con_verificaciones: self.agentes.hosts_con_verificaciones.contains(&host_id),
            libre_suspendido: libre
                .as_ref()
                .is_some_and(|libre| libre.estado != EstadoLibre::Abierta),
        };
        let cobertura = modos::cobertura(&vigentes, host, condiciones);
        let nominal = cobertura.as_ref().map(|cobertura| cobertura.nominal);
        let del_modo: Vec<&ModoDado> = cubren
            .iter()
            .copied()
            .filter(|modo| Some(modo.modo) == nominal)
            .collect();
        let quedan_min = del_modo
            .iter()
            .filter_map(|modo| minutos_que_quedan(&modo.caduca_en, &ahora))
            .max();
        let mut por: Vec<String> = Vec::new();
        for modo in &del_modo {
            for destino in modos::destinos_que_cubren(modo, host) {
                let texto = match destino {
                    DestinoModo::Host(_) => format!("host {}", limpiar(&host.nombre)),
                    otro => {
                        texto_de_destinos(std::slice::from_ref(otro), &self.hosts, &self.grupos)
                    }
                };
                if !por.contains(&texto) {
                    por.push(texto);
                }
            }
        }
        CabeceraPanel {
            existe: true,
            retenida: self.agentes.retencion(host_id).cloned(),
            modo: cobertura.map(|cobertura| cobertura.efectivo),
            por,
            quedan_min,
            libre,
            propios,
            tambien,
            sin_agentes: !modos::es_visible(host),
        }
    }

    // ------------------------------------------------- abrir y cerrar

    /// `prefijo k` en la Sesión (y la paleta): abre el panel del host del
    /// panel enfocado o, si ese no tiene peticiones y otro panel visible sí,
    /// el de ese (el que dice la barra). En una pestaña de escritorio dice que
    /// los escritorios no tienen agentes; sin pestaña, que no hay host. Nunca
    /// lo abre un evento del servidor (T164).
    pub(crate) fn abrir_panel_agentes(&mut self) {
        if self.panel_agentes().is_some() {
            self.mensaje("el panel de agentes ya está abierto", false);
            return;
        }
        if self.vista != crate::ui::Vista::Sesion {
            self.mensaje(
                "el panel de agentes es del host de una pestaña: ábrelo en la Sesión (F3)",
                true,
            );
            return;
        }
        let pestana = self.pestana_enfocada().or_else(|| {
            self.pestana_activa
                .and_then(|indice| self.pestanas.get(indice))
        });
        let Some(pestana) = pestana else {
            self.mensaje(
                "no hay pestaña: el panel de agentes es del host de una pestaña (F11 o ^] a para \
                 la vista)",
                true,
            );
            return;
        };
        if pestana.escritorio_id.is_some() {
            self.mensaje("los escritorios no tienen agentes", true);
            return;
        }
        let (mut host_id, mut host) = (pestana.host_id, pestana.host_nombre.clone());
        let tiene_peticiones = self
            .agentes
            .pendientes()
            .iter()
            .any(|info| info.host_id == host_id);
        if !tiene_peticiones {
            if let Some((_, del_aviso)) = self.peticion_de_la_pestana() {
                host_id = del_aviso.host_id;
                host = del_aviso.host;
            }
        }
        // Los modos solo se releen solos en la vista Agentes: la cabecera los
        // necesita al día.
        self.recargar_agentes();
        let mut panel = Box::new(PanelAgentes::nuevo(host_id, host));
        let filas = self.filas_del_panel(host_id);
        let claves: Vec<ClaveFila> = filas.iter().map(FilaPanel::clave).collect();
        let primera = filas
            .iter()
            .position(|fila| matches!(fila, FilaPanel::Peticion(_)))
            .unwrap_or(0);
        if let Some(clave) = claves.get(primera) {
            panel.cursor.elegir(*clave, &claves);
        }
        if let Some(FilaPanel::Peticion(info)) = filas.get(primera) {
            panel.elegida = self.pedir_detalle_en_panel(info.id);
        }
        // No hay nada abierto (las teclas serían suyas); por si acaso, lo que
        // hubiera queda debajo.
        self.mostrar_dialogo_servidor(Dialogo::PanelAgentes(panel));
        self.sucio = true;
    }

    /// `Esc`, `q` o `prefijo k`: cierra el panel, salvo con la elegida en
    /// vuelo (la resolución ya salió), hasta su plazo. La elegida se suelta
    /// (sus `Zeroizing` se ponen a cero), lo de FIN del host que se pintó
    /// entero cuenta como visto (por resumen: el que no se vio, o llegó
    /// después del último pintado, sigue esperando y la barra lo dice) y nada
    /// vuelve al terminal: la tecla la consume el panel. Devuelve el panel si
    /// sigue abierto.
    fn cerrar_panel(&mut self, panel: Box<PanelAgentes>) -> Option<Box<PanelAgentes>> {
        if let Some(elegida) = panel.elegida.as_deref() {
            if matches!(
                elegida.fase,
                FaseAprobacion::Aprobando | FaseAprobacion::Rechazando
            ) && !elegida.espera_vencida()
            {
                self.mensaje(
                    "esperando la respuesta del servidor…: el panel se cierra cuando llegue",
                    false,
                );
                return Some(panel);
            }
        }
        // Las filas de cada resumen de este host, tal como están ahora.
        let filas = self.filas_del_panel(panel.host_id);
        self.agentes
            .resumenes
            .marcar_vistos_en_panel_si(panel.host_id, |modo_id, generado| {
                let es_suya = |fila: &&FilaPanel| {
                    matches!(fila, FilaPanel::Fin { modo_id: modo, .. } if *modo == modo_id)
                };
                let suyas = filas.iter().filter(es_suya).count();
                panel.fin_visto_entero(modo_id, generado, suyas)
            });
        drop(panel);
        self.sucio = true;
        None
    }

    /// Deja el panel abierto: arriba si no hay nada; si no, debajo de lo que
    /// se haya abierto encima (vuelve al cerrarlo).
    fn reponer_panel(&mut self, panel: Box<PanelAgentes>) {
        if self.dialogo.is_none() {
            self.dialogo = Some(Dialogo::PanelAgentes(panel));
        } else {
            self.pila_dialogos.push(Dialogo::PanelAgentes(panel));
        }
        self.sucio = true;
    }

    /// El panel abierto (arriba, en la pila o aparcado), para cambiarlo.
    pub(crate) fn panel_agentes_mut(&mut self) -> Option<&mut PanelAgentes> {
        let arriba = self
            .dialogo
            .iter_mut()
            .chain(self.pila_dialogos.iter_mut())
            .find_map(|dialogo| match dialogo {
                Dialogo::PanelAgentes(panel) => Some(panel),
                _ => None,
            });
        match arriba {
            Some(panel) => Some(&mut **panel),
            None => self.agentes.panel_aparcado.as_deref_mut(),
        }
    }

    // ------------------------------------- la deliberación encima del panel

    /// Con una deliberación MAGI abierta (la de lo que delibera, que salió del
    /// panel), el panel no puede estar arriba ni en la pila: se pintaría
    /// encima de ella y se llevaría sus teclas, o volvería al cerrarse un
    /// diálogo de encima (el `v` de la deliberación). Se aparca sin elegida
    /// (la petición va en la deliberación) hasta que termine.
    pub(crate) fn aparcar_panel_si_delibera(&mut self) {
        if self.deliberacion.is_none() || self.agentes.panel_aparcado.is_some() {
            return;
        }
        let panel = if matches!(self.dialogo, Some(Dialogo::PanelAgentes(_))) {
            match self.dialogo.take() {
                Some(Dialogo::PanelAgentes(panel)) => Some(panel),
                otro => {
                    self.dialogo = otro;
                    None
                }
            }
        } else {
            self.pila_dialogos
                .iter()
                .position(|dialogo| matches!(dialogo, Dialogo::PanelAgentes(_)))
                .and_then(|indice| match self.pila_dialogos.remove(indice) {
                    Dialogo::PanelAgentes(panel) => Some(panel),
                    _ => None,
                })
        };
        if let Some(mut panel) = panel {
            panel.elegida = None;
            panel.cargar_al_elegir = false;
            panel.prefijo = false;
            self.agentes.panel_aparcado = Some(panel);
            self.sucio = true;
        }
    }

    /// La deliberación terminó: el panel aparcado vuelve (arriba si no hay
    /// nada; si no, debajo de lo que haya). Devuelve si volvió.
    pub(crate) fn desaparcar_panel_agentes(&mut self) -> bool {
        if self.deliberacion.is_some() {
            return false;
        }
        let Some(panel) = self.agentes.panel_aparcado.take() else {
            return false;
        };
        self.reponer_panel(panel);
        true
    }

    /// La aprobación deliberada de una petición de `host_id` salió: si el
    /// panel de ese host estaba aparcado, vuelve con ella como elegida
    /// («aprobando…», hasta la respuesta). Si no, devuelve el diálogo para que
    /// se apile como siempre.
    pub(crate) fn desaparcar_panel_con(
        &mut self,
        host_id: i64,
        elegida: Box<DialogoAprobacion>,
    ) -> Option<Box<DialogoAprobacion>> {
        if self.deliberacion.is_some() {
            return Some(elegida);
        }
        let Some(mut panel) = self.agentes.panel_aparcado.take() else {
            return Some(elegida);
        };
        if panel.host_id != host_id {
            self.reponer_panel(panel);
            return Some(elegida);
        }
        let claves: Vec<ClaveFila> = self
            .filas_del_panel(host_id)
            .iter()
            .map(FilaPanel::clave)
            .collect();
        panel
            .cursor
            .elegir(ClaveFila::Peticion(elegida.peticion), &claves);
        panel.elegida = Some(elegida);
        panel.cargar_al_elegir = true;
        self.reponer_panel(panel);
        None
    }

    /// Llegó otra lista del servidor (peticiones o actividad): el cursor del
    /// panel sigue a su fila por identidad (o cae en una vecina). Si cae en
    /// una petición y el panel carga solo (no tras un cierre que no pidió la
    /// persona), se pide su detalle.
    pub(crate) fn reanclar_panel_agentes(&mut self) {
        let Some(host_id) = self.panel_agentes().map(|panel| panel.host_id) else {
            return;
        };
        let filas = self.filas_del_panel(host_id);
        let claves: Vec<ClaveFila> = filas.iter().map(FilaPanel::clave).collect();
        let aparcado = self.agentes.panel_aparcado.is_some();
        let Some(panel) = self.panel_agentes_mut() else {
            return;
        };
        panel.cursor.reanclar(&claves);
        let cargar = !aparcado && panel.cargar_al_elegir && panel.elegida.is_none();
        let posicion = panel.cursor.posicion(&claves);
        if !cargar {
            return;
        }
        if let Some(FilaPanel::Peticion(info)) = filas.get(posicion) {
            let elegida = self.pedir_detalle_en_panel(info.id);
            if let Some(panel) = self.panel_agentes_mut() {
                panel.elegida = elegida;
            }
        }
    }

    // ------------------------------------------------------------ teclas

    /// Una tecla en el panel. Llega sacado de `self.dialogo`: si sigue
    /// abierto, se vuelve a dejar ahí (o debajo de lo que haya abierto encima).
    /// Ninguna tecla llega al terminal.
    pub(crate) fn tecla_panel_agentes(&mut self, panel: Box<PanelAgentes>, tecla: KeyEvent) {
        self.sucio = true;
        if let Some(panel) = self.manejar_tecla_panel(panel, tecla) {
            self.reponer_panel(panel);
        }
        // La deliberación MAGI de lo que delibera (`↵` con la contraseña) se
        // abre encima del panel: el panel se aparca hasta que termine.
        self.aparcar_panel_si_delibera();
    }

    fn manejar_tecla_panel(
        &mut self,
        mut panel: Box<PanelAgentes>,
        tecla: KeyEvent,
    ) -> Option<Box<PanelAgentes>> {
        let ahora = Instant::now();
        let control = tecla.modifiers.contains(KeyModifiers::CONTROL);
        // `prefijo k` cierra, también con la guarda armada (nadie teclea
        // `Ctrl+]` dentro de una contraseña); cualquier otra cosa detrás del
        // prefijo (también el prefijo otra vez) se traga: nada llega al remoto.
        if panel.prefijo {
            panel.prefijo = false;
            if !control && tecla.code == KeyCode::Char('k') {
                return self.cerrar_panel(panel);
            }
            // Si la guarda está activa, la renueva.
            panel.guarda.traga(&tecla, ahora);
            return Some(panel);
        }
        if crate::teclas::es_prefijo(&tecla, self.prefijo) {
            panel.prefijo = true;
            return Some(panel);
        }
        // 0. La guarda: tras un cierre que la persona no pidió, o con una
        // petición de sudo sin campo (la contraseña en memoria o bloqueada),
        // lo que siga escribiendo no cae en los atajos (`t`, `q`, `m`, `x`…).
        // Con la petición de sudo a la vista, `Esc` sí la cierra: nadie lo
        // teclea dentro de una contraseña y es la salida que tiene la persona.
        let sin_campo = panel
            .elegida
            .as_deref()
            .is_some_and(DialogoAprobacion::sudo_sin_campo);
        let esc_que_cierra = sin_campo && tecla.code == KeyCode::Esc;
        if !esc_que_cierra && panel.guarda.traga(&tecla, ahora) {
            if let Some(elegida) = panel.elegida.as_deref().filter(|_| sin_campo) {
                self.mensaje(por_que_no_se_escribe(elegida), false);
            }
            return Some(panel);
        }
        // `↑` `↓` eligen fila, también con un campo de texto (con sus rechazos).
        match tecla.code {
            KeyCode::Up if !control => {
                self.mover_cursor_panel(&mut panel, -1);
                return Some(panel);
            }
            KeyCode::Down if !control => {
                self.mover_cursor_panel(&mut panel, 1);
                return Some(panel);
            }
            _ => {}
        }
        // 1. La elegida todavía carga (el detalle no ha llegado y no se sabe si
        // tendrá campo): lo de escribir es suyo y no hace nada, salvo `Esc`,
        // que cierra el panel. Si lo que llega no tiene dónde escribirlo, se
        // arma la guarda (`DialogoAprobacion::armar_guarda_al_llegar`).
        if es_de_escribir(&tecla)
            && panel
                .elegida
                .as_deref()
                .is_some_and(|elegida| elegida.fase == FaseAprobacion::Cargando)
        {
            return self.tecla_a_la_elegida(panel, tecla);
        }
        // 2. Se escribe en la elegida (la contraseña, el motivo) o está
        // obsoleta: la tecla es suya, salvo `Esc` en la obsoleta, que cierra el
        // panel sin más efecto.
        if panel.elegida.as_deref().is_some_and(escribe_o_obsoleta) {
            let obsoleta = panel
                .elegida
                .as_deref()
                .is_some_and(|elegida| elegida.obsoleta.is_some());
            if obsoleta && tecla.code == KeyCode::Esc {
                return self.cerrar_panel(panel);
            }
            return self.tecla_a_la_elegida(panel, tecla);
        }
        // 3. Los atajos del panel.
        let filas = self.filas_del_panel(panel.host_id);
        let claves: Vec<ClaveFila> = filas.iter().map(FilaPanel::clave).collect();
        let actual = filas.get(panel.cursor.posicion(&claves)).cloned();
        let en_su_fila = matches!(
            (&actual, panel.elegida.as_deref()),
            (Some(FilaPanel::Peticion(info)), Some(elegida)) if info.id == elegida.peticion
        );
        match tecla.code {
            KeyCode::Char('k' | 'K') if control => {
                if en_su_fila {
                    if panel
                        .elegida
                        .as_deref()
                        .is_some_and(|elegida| elegida.fase == FaseAprobacion::Cargando)
                    {
                        self.mensaje("todavía se está cargando la petición", false);
                        return Some(panel);
                    }
                    return self.tecla_a_la_elegida(panel, tecla);
                }
                if matches!(actual, Some(FilaPanel::Peticion(_))) {
                    self.mensaje(
                        "↵ abre la petición: Ctrl+K aprueba solo lo que se ve entero",
                        true,
                    );
                } else {
                    self.mensaje("elige una petición (↑↓)", true);
                }
            }
            KeyCode::Esc => return self.cerrar_panel(panel),
            KeyCode::Char('q') if !control => return self.cerrar_panel(panel),
            KeyCode::PageUp | KeyCode::PageDown | KeyCode::Home | KeyCode::End => {
                match panel.elegida.as_deref_mut() {
                    // La orden, el diff o el comando de la elegida.
                    Some(elegida) => {
                        self.desplazar_aprobacion(elegida, &tecla, false);
                    }
                    // Sin elegida, el cursor por páginas (FIN puede ser largo).
                    None => {
                        let pagina = self.disposicion.filas(Lista::PanelAgentes) as isize;
                        let delta = match tecla.code {
                            KeyCode::PageUp => -pagina,
                            KeyCode::PageDown => pagina,
                            KeyCode::Home => isize::MIN / 2,
                            _ => isize::MAX / 2,
                        };
                        self.mover_cursor_panel(&mut panel, delta);
                    }
                }
            }
            KeyCode::Char('x') if !control => {
                if en_su_fila {
                    return self.tecla_a_la_elegida(panel, tecla);
                }
                if matches!(actual, Some(FilaPanel::Peticion(_))) {
                    self.mensaje("↵ abre la petición; x la rechaza cuando la ves", true);
                } else {
                    self.mensaje("x rechaza una petición", true);
                }
            }
            // El foco de la contraseña y «solo esta orden» / «hasta que acabe
            // la ventana».
            KeyCode::Tab
            | KeyCode::BackTab
            | KeyCode::Left
            | KeyCode::Right
            | KeyCode::Char(' ')
                if !control && en_su_fila =>
            {
                return self.tecla_a_la_elegida(panel, tecla);
            }
            KeyCode::Enter => match actual {
                Some(FilaPanel::Peticion(info)) => {
                    if en_su_fila {
                        // Lo de la aprobación: `↵` no aprueba.
                        return self.tecla_a_la_elegida(panel, tecla);
                    }
                    // La que espera la respuesta del servidor no se suelta.
                    if panel.elegida.as_deref().is_some_and(|elegida| {
                        matches!(
                            elegida.fase,
                            FaseAprobacion::Aprobando | FaseAprobacion::Rechazando
                        ) && !elegida.espera_vencida()
                    }) {
                        self.mensaje("esperando la respuesta del servidor…", false);
                        return Some(panel);
                    }
                    // Sin elegida (tras un cierre que no pidió la persona): la
                    // carga, porque ahora sí lo pide.
                    panel.cargar_al_elegir = true;
                    panel.elegida = self.pedir_detalle_en_panel(info.id);
                }
                Some(FilaPanel::Ultimo(fila)) => self.pedir_salida_de(&fila),
                Some(FilaPanel::Fin {
                    modo_id,
                    fila,
                    host,
                    ..
                }) => {
                    return self.abrir_ruta_de_fin(panel, modo_id, &fila, &host);
                }
                None => {}
            },
            KeyCode::Char('l') if !control => {
                if self.agentes.retencion(panel.host_id).is_some() {
                    let host_id = panel.host_id;
                    self.pila_dialogos.push(Dialogo::PanelAgentes(panel));
                    self.abrir_retencion(
                        host_id,
                        crate::app::agentes_retencion::OrigenRetencion::Panel,
                    );
                    return None;
                }
                self.mensaje("este host no tiene sudo retenido", false);
                return Some(panel);
            }
            KeyCode::Char('r') if !control => match actual {
                Some(FilaPanel::Fin { modo_id, host, .. }) => {
                    self.reintentar_fin_desde_panel(modo_id, &host);
                }
                _ if sin_campo => self.rearmar_guarda_sin_campo(&mut panel, ahora),
                _ => self.mensaje(
                    "r vuelve a comprobar un host «sin comprobar» del resumen FIN DE LA VÍA LIBRE",
                    true,
                ),
            },
            KeyCode::Char('m') if !control => return self.abrir_modo_desde_panel(panel),
            KeyCode::Char('t') if !control => self.terminar_via_libre_del_host(&panel),
            KeyCode::Char('s') if !control => self.olvidar_sudo_del_host(&panel),
            KeyCode::Char('a') if !control => return self.aceptar_desde_panel(panel),
            // Lo demás se traga. En una petición de sudo sin campo, lo de
            // escribir que no hace nada (la contraseña tecleada por costumbre)
            // vuelve a armar la guarda: la `x`, la `q` o la `t` que vengan
            // detrás no son atajos.
            _ if sin_campo && es_de_escribir(&tecla) => {
                self.rearmar_guarda_sin_campo(&mut panel, ahora);
            }
            _ => {}
        }
        Some(panel)
    }

    /// Una tecla de escribir no hizo nada con una petición de sudo sin campo
    /// elegida: arma la guarda del panel (la anterior ya venció: si no, la
    /// habría tragado) y dice por qué no se escribe.
    fn rearmar_guarda_sin_campo(&mut self, panel: &mut PanelAgentes, ahora: Instant) {
        panel.guarda.armar(ahora);
        if let Some(elegida) = panel.elegida.as_deref() {
            self.mensaje(por_que_no_se_escribe(elegida), false);
        }
    }

    /// Una tecla a la petición elegida (la de la aprobación). `Cerrar` no
    /// cierra el panel salvo con `Esc` (la persona lo pidió): con `↵` en el
    /// paso de la contraseña de lo que delibera, la petición se va a la
    /// deliberación; con `↵` o `Ctrl+K` en una obsoleta, se suelta. En los
    /// dos casos el panel sigue sin elegida y no carga otra sola.
    fn tecla_a_la_elegida(
        &mut self,
        mut panel: Box<PanelAgentes>,
        tecla: KeyEvent,
    ) -> Option<Box<PanelAgentes>> {
        let Some(mut elegida) = panel.elegida.take() else {
            return Some(panel);
        };
        match self.manejar_tecla_aprobacion(&mut elegida, tecla, &mut panel.guarda, true) {
            Siguiente::Seguir => panel.elegida = Some(elegida),
            Siguiente::Cerrar if tecla.code == KeyCode::Esc => {
                drop(elegida);
                return self.cerrar_panel(panel);
            }
            // Se suelta la elegida obsoleta (↵ o Ctrl+K sobre «YA NO
            // PENDIENTE»): ese cierre no lo pidió la persona, que tecleaba la
            // contraseña o el motivo; la guarda se traga lo que siga.
            Siguiente::Cerrar => {
                panel.cargar_al_elegir = false;
                panel.guarda.armar(Instant::now());
            }
        }
        Some(panel)
    }

    /// Mueve el cursor del panel `delta` filas. Al llegar a una petición la
    /// carga (lo pidió la persona); en FIN o ÚLTIMO no hay elegida. No se
    /// mueve si la elegida tiene algo escrito o espera la respuesta del
    /// servidor: lo dice.
    fn mover_cursor_panel(&mut self, panel: &mut PanelAgentes, delta: isize) {
        if let Some(elegida) = panel.elegida.as_deref() {
            if matches!(
                elegida.fase,
                FaseAprobacion::Aprobando | FaseAprobacion::Rechazando
            ) && !elegida.espera_vencida()
            {
                self.mensaje("esperando la respuesta del servidor…", false);
                return;
            }
            if let Some(motivo) = tiene_texto_a_medias(elegida) {
                self.mensaje(motivo, true);
                return;
            }
        }
        let filas = self.filas_del_panel(panel.host_id);
        let claves: Vec<ClaveFila> = filas.iter().map(FilaPanel::clave).collect();
        let antes = claves.get(panel.cursor.posicion(&claves)).copied();
        panel.cursor.mover(&claves, delta);
        let posicion = panel.cursor.posicion(&claves);
        if claves.get(posicion).copied() == antes && panel.elegida.is_some() {
            return;
        }
        // La que se deja se suelta (sus `Zeroizing` se ponen a cero).
        panel.elegida = None;
        panel.cargar_al_elegir = true;
        if let Some(FilaPanel::Peticion(info)) = filas.get(posicion) {
            panel.elegida = self.pedir_detalle_en_panel(info.id);
        }
    }

    /// `↵` sobre una ruta de FIN: Archivos en su carpeta. Lo pidió la persona:
    /// el panel se cierra antes, y el resumen vuelve al salir de Archivos si le
    /// quedan hosts sin ver (como desde el diálogo del resumen).
    fn abrir_ruta_de_fin(
        &mut self,
        panel: Box<PanelAgentes>,
        modo_id: i64,
        fila: &FilaFin,
        host: &ResumenHostLibre,
    ) -> Option<Box<PanelAgentes>> {
        let Some(carpeta) = fila.ruta().and_then(carpeta_de) else {
            self.mensaje(
                "↵ abre en Archivos la carpeta de una ruta: elige una (↑↓)",
                true,
            );
            return Some(panel);
        };
        if !self.hosts.iter().any(|ficha| ficha.id == host.host_id) {
            self.mensaje(format!("{} ya no está en el inventario", host.host), true);
            return Some(panel);
        }
        if let Some(panel) = self.cerrar_panel(panel) {
            return Some(panel);
        }
        let host_id = host.host_id;
        self.salir_de_sesion_si_hace_falta();
        self.abrir_archivos_en(host_id, carpeta);
        let abierto = self.vista == crate::ui::Vista::Archivos
            && self
                .archivos
                .as_ref()
                .is_some_and(|archivos| archivos.host_id == host_id);
        if abierto {
            // El resumen, si sigue esperando (le quedan hosts sin ver), no
            // sale encima de Archivos: vuelve al salir de allí.
            if let Some(pendiente) = self
                .agentes
                .resumenes
                .pendientes
                .iter_mut()
                .find(|pendiente| pendiente.vista.resumen.modo_id == modo_id)
            {
                pendiente.fuera_de = Some(crate::ui::Vista::Archivos);
            }
        }
        None
    }

    /// `r` sobre una fila de FIN de un host «sin comprobar»: vuelve a
    /// comprobarlo (`ReintentarComprobacion`), como `r` en el resumen.
    fn reintentar_fin_desde_panel(&mut self, modo_id: i64, host: &ResumenHostLibre) {
        let ahora = Instant::now();
        let Some(vista) = self
            .agentes
            .resumenes
            .pendientes
            .iter()
            .find(|pendiente| pendiente.vista.resumen.modo_id == modo_id)
            .map(|pendiente| &pendiente.vista)
        else {
            return;
        };
        let Some(actual) = vista
            .resumen
            .hosts
            .iter()
            .find(|otro| otro.host_id == host.host_id)
        else {
            return;
        };
        if vista.comprobando_otra_vez(actual.host_id, ahora) {
            self.mensaje("ya se está comprobando otra vez", true);
            return;
        }
        if !matches!(actual.comprobacion, Comprobacion::SinComprobar { .. }) {
            self.mensaje(
                "r vuelve a comprobar un host «sin comprobar»; este ya lo está",
                true,
            );
            return;
        }
        if !self.servidor_de_agentes_vivo() {
            self.mensaje(
                "sin conexión con el servidor: no se puede volver a comprobar",
                true,
            );
            return;
        }
        let (host_id, nombre) = (actual.host_id, actual.host.clone());
        let peticion_id = self.agentes.pedir_libre(PedidoLibre::Reintentar {
            host_id,
            host: nombre.clone(),
        });
        self.servidor
            .enviar(MensajeCliente::ReintentarComprobacion {
                peticion_id,
                modo_id,
                host_id,
            });
        if let Some(pendiente) = self
            .agentes
            .resumenes
            .pendientes
            .iter_mut()
            .find(|pendiente| pendiente.vista.resumen.modo_id == modo_id)
        {
            pendiente.vista.reintentando.insert(host_id, ahora);
        }
        self.mensaje(format!("comprobando otra vez {nombre}…"), false);
    }

    /// El nombre del host del panel para la barra (saneado).
    fn nombre_para_barra(&self, panel: &PanelAgentes) -> String {
        self.nombre_del_host_del_panel(panel.host_id)
            .unwrap_or_else(|| limpiar(&panel.host))
    }

    /// `m`: MODO PARA AGENTES con el destino fijo de este host, apilado sobre el
    /// panel (vuelve al cerrarlo). Un host que no es `ssh` o lleva
    /// `sin-agentes` no admite modos.
    fn abrir_modo_desde_panel(&mut self, panel: Box<PanelAgentes>) -> Option<Box<PanelAgentes>> {
        let nombre = self.nombre_para_barra(&panel);
        let cabecera = self.cabecera_panel_agentes(panel.host_id);
        if !cabecera.existe || cabecera.sin_agentes {
            self.mensaje(
                format!("{nombre} no admite agentes: no es un host ssh o lleva sin-agentes"),
                true,
            );
            return Some(panel);
        }
        let fijo = DestinoFijo {
            host_id: panel.host_id,
            host: nombre,
            propios: cabecera.propios,
            tambien: cabecera.tambien,
        };
        let formulario = FormularioModo::para_host(
            &self.hosts,
            &self.grupos,
            &self.etiquetas,
            self.config.agentes.modo_horas_efectivo(),
            self.config.agentes.libre_min_efectivo(),
            fijo,
        );
        self.reponer_panel(panel);
        self.desplazamiento_modal = 0;
        self.mostrar_dialogo_servidor(Dialogo::Agentes(Box::new(DialogoAgentes::Modo(Box::new(
            formulario,
        )))));
        None
    }

    /// `t`: termina la vía libre del host, sin confirmar (solo quita acceso):
    /// quita todos los modos libres vigentes que lo cubren y dice a qué hosts
    /// afecta (si era de un grupo o una etiqueta, a más) y que lo que corre
    /// termina en su plazo (§4.6).
    fn terminar_via_libre_del_host(&mut self, panel: &PanelAgentes) {
        self.recargar_agentes();
        let nombre = self.nombre_para_barra(panel);
        let ahora = crate::modelo::fecha_ahora();
        let host = self.hosts.iter().find(|host| host.id == panel.host_id);
        let libres: Vec<ModoDado> = self
            .agentes
            .modos
            .iter()
            .filter(|modo| modo.modo == ModoAgente::Libre && modo.vigente(&ahora))
            .filter(|modo| {
                host.is_some_and(|host| modos::es_visible(host) && modos::cubre(modo, host))
                    || self
                        .agentes
                        .libres
                        .iter()
                        .any(|libre| libre.host_id == panel.host_id && libre.modo_id == modo.id)
            })
            .cloned()
            .collect();
        if libres.is_empty() {
            self.mensaje(format!("{nombre} no tiene vía libre"), false);
            return;
        }
        let mut destinos: Vec<String> = Vec::new();
        let mut afectados: Vec<String> = Vec::new();
        let mut errores: Vec<String> = Vec::new();
        for modo in &libres {
            // Los hosts, antes de que el servidor la cierre y deje de decirlos.
            let hosts = self.hosts_de_la_via_libre(modo);
            match self.quitar_y_anotar(modo) {
                Ok(true) => {
                    destinos.push(texto_de_destinos(&modo.destinos, &self.hosts, &self.grupos));
                    for host in hosts {
                        if !afectados.contains(&host) {
                            afectados.push(host);
                        }
                    }
                }
                Ok(false) => {}
                Err(error) => errores.push(limpiar(&error.to_string())),
            }
        }
        if !destinos.is_empty() {
            self.modos_cambiados();
        }
        self.recargar_agentes();
        if !errores.is_empty() {
            self.mensaje(
                format!(
                    "no se pudo terminar la vía libre de {nombre}: {}",
                    errores.join("; ")
                ),
                true,
            );
            return;
        }
        if destinos.is_empty() {
            self.mensaje(format!("la vía libre de {nombre} ya estaba quitada"), true);
            return;
        }
        self.mensaje(
            texto_de_via_libre_quitada(&destinos.join(", "), &afectados),
            false,
        );
    }

    /// `s`: olvida el sudo «hasta que acabe la ventana» del host
    /// (`OlvidarSudoLibre`), sin confirmar.
    fn olvidar_sudo_del_host(&mut self, panel: &PanelAgentes) {
        let modo_id = self
            .agentes
            .libres
            .iter()
            .find(|libre| libre.host_id == panel.host_id && libre.sudo == SudoLibre::Permitido)
            .map(|libre| libre.modo_id);
        match modo_id {
            Some(modo_id) => self.olvidar_sudo_libre_de(modo_id, Some(panel.host_id)),
            None => {
                let nombre = self.nombre_para_barra(panel);
                self.mensaje(
                    format!(
                        "{nombre} no tiene sudo «hasta que acabe la ventana»: nada que olvidar"
                    ),
                    false,
                );
            }
        }
    }

    /// `a` con el host suspendido: ACEPTAR LA VÍA LIBRE de ese host (D-42),
    /// apilado sobre el panel; `Ctrl+K` allí manda `AceptarLibre`.
    fn aceptar_desde_panel(&mut self, panel: Box<PanelAgentes>) -> Option<Box<PanelAgentes>> {
        let suspendida = self
            .agentes
            .libres
            .iter()
            .find(|libre| libre.host_id == panel.host_id && libre.estado == EstadoLibre::Suspendida)
            .map(|libre| libre.modo_id);
        let Some(modo_id) = suspendida else {
            let nombre = self.nombre_para_barra(&panel);
            self.mensaje(format!("{nombre} no está suspendido"), false);
            return Some(panel);
        };
        let host_id = panel.host_id;
        self.reponer_panel(panel);
        self.abrir_aceptar_libre_de(modo_id, Some(host_id));
        None
    }

    /// Paleta, «terminar la vía libre · …»: quita ese modo libre, sin
    /// confirmar (solo quita acceso), y dice a qué hosts afecta. La fila se
    /// relee: si ya no es una vía libre vigente, lo dice.
    pub(crate) fn terminar_via_libre_de_modo(&mut self, modo_id: i64) {
        let ahora = crate::modelo::fecha_ahora();
        match self.almacen.obtener_modo_agentes(modo_id) {
            Ok(Some(modo)) if modo.modo == ModoAgente::Libre && modo.vigente(&ahora) => {
                self.quitar_modo(&modo);
            }
            Ok(_) => {
                self.recargar_agentes();
                self.mensaje("esa vía libre ya no está abierta", true);
            }
            Err(error) => self.mensaje(limpiar(&error.to_string()), true),
        }
    }

    /// `x` en MODO PARA AGENTES con el destino fijo del panel («o quitar el
    /// suyo»): quita, sin confirmar, los modos propios del host (los de un
    /// único destino, ese host) con `modo_agentes_quitado` y un solo
    /// `ModosCambiados`. El formulario se cierra y vuelve el panel (estaba en
    /// la pila); si algo no se pudo quitar, el formulario sigue con el error.
    pub(crate) fn quitar_modo_propio_desde(
        &mut self,
        mut formulario: Box<crate::app::agentes::FormularioModo>,
    ) {
        let Some(fijo) = formulario.fijo.clone() else {
            self.reabrir_dialogo_agentes(DialogoAgentes::Modo(formulario));
            return;
        };
        let quitados = self.quitar_propios(&fijo.propios);
        if !quitados.modos.is_empty() {
            self.modos_cambiados();
        }
        self.recargar_agentes();
        if !quitados.errores.is_empty() {
            formulario.error = Some(format!(
                "no se pudo quitar su modo: {}",
                quitados.errores.join("; ")
            ));
            self.reabrir_dialogo_agentes(DialogoAgentes::Modo(formulario));
            return;
        }
        if quitados.modos.is_empty() {
            formulario.error = Some(format!(
                "{} ya no tiene modo propio: lo que le llega por un grupo o una etiqueta se \
                 cambia en la vista Agentes (^] a)",
                fijo.host
            ));
            self.reabrir_dialogo_agentes(DialogoAgentes::Modo(formulario));
            return;
        }
        let texto = texto_de_propios_quitados(&fijo.host, &quitados);
        self.mensaje(texto, false);
    }
}

/// Lo que dice la barra al quitar con `x` los modos propios de un host: si
/// había una vía libre, a qué hosts afecta y que lo que corre termina en su
/// plazo; si no, que no valen desde la siguiente petición.
fn texto_de_propios_quitados(host: &str, quitados: &QuitadosPropios) -> String {
    if quitados.hubo_libre() {
        return texto_de_via_libre_quitada(host, &quitados.hosts_libres);
    }
    if quitados.modos.len() == 1 {
        format!(
            "modo {} quitado en {host}: no vale desde la siguiente petición",
            quitados.nombres()
        )
    } else {
        format!(
            "modos {} quitados en {host}: no valen desde la siguiente petición",
            quitados.nombres()
        )
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn peticion(herramienta: &str, sudo: NecesidadSudo, sudo_libre: bool) -> InfoPeticionAgente {
        InfoPeticionAgente {
            id: crate::protocolo::RANGO_AGENTES + 1,
            agente: "claude".to_string(),
            host_id: 1,
            host: "web-01".to_string(),
            herramienta: herramienta.to_string(),
            modo: "con_aprobacion".to_string(),
            resumen: "apt install -y fail2ban".to_string(),
            creada_epoca: 0,
            caduca_epoca: 0,
            delibera: false,
            sudo,
            estado: EstadoPeticion::Pendiente,
            libre: false,
            sudo_libre,
            aviso_arranque: None,
        }
    }

    #[test]
    fn la_clase_de_una_peticion_es_sudo_antes_que_su_herramienta() {
        use ClasePeticion as C;
        use NecesidadSudo as S;
        let casos = [
            ("ejecutar", S::ConClave, false, C::Sudo),
            ("ejecutar", S::No, true, C::Sudo),
            ("escribir_fichero", S::SinClave, false, C::Sudo),
            ("ejecutar", S::No, false, C::Orden),
            ("escribir_fichero", S::No, false, C::Escribir),
            ("accion_servicio", S::No, false, C::Accion),
            ("lanzar_snippet", S::No, false, C::Snippet),
            ("leer_fichero", S::No, false, C::LeerSensible),
        ];
        for (herramienta, sudo, sudo_libre, esperada) in casos {
            assert_eq!(
                clase_de_peticion(&peticion(herramienta, sudo, sudo_libre)),
                esperada,
                "{herramienta} {sudo:?} {sudo_libre}"
            );
        }
        assert_eq!(ClasePeticion::LeerSensible.texto(), "leer un sensible");
    }

    /// C-3 de la revisión de cierre de la 18b: lo pintado de un resumen FIN se
    /// junta entre pintados (se ve bajando) y solo cuenta entero con todas sus
    /// filas, para ese modo y esa hora de armado; lo que llega de nuevo de un
    /// modo lo olvida.
    #[test]
    fn lo_pintado_del_fin_se_junta_y_solo_cuenta_entero() {
        let mut panel = PanelAgentes::nuevo(1, "web-01");
        let pintado = |modo_id, generado, filas: &[usize]| FinPintado {
            modo_id,
            generado,
            filas: filas.to_vec(),
        };
        assert!(!panel.fin_visto_entero(7, 100, 3));
        panel.apuntar_fin_pintado(&[pintado(7, 100, &[0, 1])]);
        assert!(!panel.fin_visto_entero(7, 100, 3), "falta la tercera");
        panel.apuntar_fin_pintado(&[pintado(7, 100, &[1, 2]), pintado(8, 5, &[0])]);
        assert!(panel.fin_visto_entero(7, 100, 3));
        assert!(!panel.fin_visto_entero(7, 101, 3), "otra hora de armado");
        assert!(!panel.fin_visto_entero(7, 100, 4), "ahora tiene más filas");
        assert!(!panel.fin_visto_entero(7, 100, 0), "sin filas no cuenta");
        assert!(panel.fin_visto_entero(8, 5, 1));
        panel.olvidar_fin_de(7);
        assert!(!panel.fin_visto_entero(7, 100, 3));
        assert!(panel.fin_visto_entero(8, 5, 1));
    }

    // ---------------------------------------------------------------- arnés
    //
    // Una ventana de prueba (`App::de_prueba`, sin hilos, red ni servidor) con
    // web-01 y db-01 en el grupo produccion y app-01 suelto, y la Sesión con
    // las pestañas que diga cada prueba. Las pestañas se arman a mano: lo que
    // importa aquí es a dónde van las teclas, no el terminal.

    use std::collections::HashSet;
    use std::time::Duration;

    use crossterm::event::{MouseButton, MouseEvent, MouseEventKind};
    use ratatui::layout::Rect;
    use tokio::sync::mpsc::UnboundedReceiver;

    use crate::agentes::peticiones::{
        DecisionAgente, DetallePeticionAgente, MotivoFin, PlanDeliberacionAgente, RecuentosLibre,
        ResolucionAgente, ResumenLibre,
    };
    use crate::app::agentes::fin_libre::{ResumenPendiente, VistaFin};
    use crate::app::paneles::DisposicionPaneles;
    use crate::app::{Evento, PestanaUI};
    use crate::modelo::{DatosHost, Origen};
    use crate::protocolo::{MensajeServidor, RANGO_AGENTES};
    use crate::ui::disposicion::VentanaLista;
    use crate::ui::Vista;

    struct Ventana {
        app: App,
        enviados: UnboundedReceiver<MensajeCliente>,
        _temporal: tempfile::TempDir,
    }

    /// La hora de las peticiones de prueba: la lista y el detalle llevan la
    /// misma fecha de creación (el diálogo la compara).
    fn ahora() -> i64 {
        static AHORA: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
        *AHORA.get_or_init(|| chrono::Utc::now().timestamp())
    }

    fn agente(n: u64) -> u64 {
        RANGO_AGENTES + n
    }

    impl Ventana {
        fn nueva() -> Self {
            let temporal = tempfile::Builder::new()
                .prefix("magipan")
                .tempdir()
                .expect("directorio temporal");
            let raiz = temporal.path().to_path_buf();
            let rutas = crate::config::Rutas {
                datos: raiz.join("datos"),
                config: raiz.join("config"),
                estado: raiz.join("estado"),
                hogar: raiz.join("hogar"),
                runtime: raiz.join("runtime"),
            };
            std::fs::create_dir_all(&rutas.datos).expect("datos");
            let almacen = crate::almacen::abrir(&rutas.base_datos()).expect("almacén");
            let produccion = almacen.crear_grupo("produccion").expect("grupo");
            for (nombre, grupo) in [
                ("web-01", Some(produccion)),
                ("db-01", Some(produccion)),
                ("app-01", None),
            ] {
                almacen
                    .crear_host(
                        &DatosHost {
                            nombre: nombre.to_string(),
                            direccion: "192.0.2.10".to_string(),
                            grupo_id: grupo,
                            ..DatosHost::default()
                        },
                        Origen::Manual,
                    )
                    .expect("host de prueba");
            }
            let (app, enviados) = App::de_prueba(
                rutas,
                crate::config::Config::default(),
                crate::tema::Tema::respaldo(),
                almacen,
            )
            .expect("app de prueba");
            Self {
                app,
                enviados,
                _temporal: temporal,
            }
        }

        fn host_id(&self, nombre: &str) -> i64 {
            self.app
                .hosts
                .iter()
                .find(|host| host.nombre == nombre)
                .map(|host| host.id)
                .unwrap_or_else(|| panic!("host {nombre} no sembrado"))
        }

        /// La Sesión con una pestaña por host (de terminal; con `Some`, de
        /// escritorio), en ese orden, y la primera enfocada.
        fn en_sesion(&mut self, pestanas: &[(&str, Option<u32>)]) {
            for (posicion, (nombre, escritorio)) in pestanas.iter().enumerate() {
                let sesion_id = u32::try_from(posicion).unwrap() + 1;
                let mut pestana = PestanaUI::de_prueba(sesion_id);
                pestana.host_id = self.host_id(nombre);
                pestana.host_nombre = (*nombre).to_string();
                pestana.escritorio_id = *escritorio;
                self.app.pestanas.push(pestana);
            }
            self.app.vista = Vista::Sesion;
            self.app.pestana_activa = Some(0);
            if pestanas.len() > 1 {
                self.app.paneles.disposicion = DisposicionPaneles::LadoALado;
            }
            self.app.sincronizar_paneles();
        }

        fn tecla(&mut self, codigo: KeyCode) {
            self.tecla_con(codigo, KeyModifiers::NONE);
        }

        fn tecla_con(&mut self, codigo: KeyCode, modificadores: KeyModifiers) {
            self.app
                .procesar(Evento::Tecla(KeyEvent::new(codigo, modificadores)));
        }

        fn ctrl_k(&mut self) {
            self.tecla_con(KeyCode::Char('k'), KeyModifiers::CONTROL);
        }

        /// `prefijo` y una tecla (el prefijo de siempre, `Ctrl+]`).
        fn prefijo(&mut self, codigo: KeyCode) {
            self.tecla_con(KeyCode::Char(']'), KeyModifiers::CONTROL);
            self.tecla(codigo);
        }

        fn escribir(&mut self, texto: &str) {
            for caracter in texto.chars() {
                self.tecla(KeyCode::Char(caracter));
            }
        }

        fn servidor(&mut self, mensaje: MensajeServidor) {
            self.app.procesar(Evento::Servidor(mensaje));
        }

        fn drenar(&mut self) -> Vec<MensajeCliente> {
            let mut mensajes = Vec::new();
            while let Ok(mensaje) = self.enviados.try_recv() {
                mensajes.push(mensaje);
            }
            mensajes
        }

        /// Las teclas que fueron al remoto entre lo enviado.
        fn teclas_al_remoto(mensajes: &[MensajeCliente]) -> usize {
            mensajes
                .iter()
                .filter(|mensaje| matches!(mensaje, MensajeCliente::Teclas { .. }))
                .count()
        }

        /// El panel de arriba (falla si no lo es).
        fn panel(&self) -> &PanelAgentes {
            match &self.app.dialogo {
                Some(Dialogo::PanelAgentes(panel)) => panel,
                otro => panic!("arriba no está el panel (¿hay diálogo? {})", otro.is_some()),
            }
        }

        fn elegida(&self) -> Option<&DialogoAprobacion> {
            self.panel().elegida.as_deref()
        }

        fn mensaje(&self) -> String {
            self.app
                .mensaje
                .as_ref()
                .map(|mensaje| mensaje.texto.clone())
                .unwrap_or_default()
        }

        /// Llega la lista de peticiones pendientes.
        fn peticiones(&mut self, lista: Vec<InfoPeticionAgente>) {
            self.servidor(MensajeServidor::PeticionesAgente { lista });
        }

        /// El `peticion_id` con el que la ventana pidió el detalle de `peticion`.
        fn detalle_pedido(mensajes: &[MensajeCliente], peticion: u64) -> Option<u64> {
            mensajes.iter().find_map(|mensaje| match mensaje {
                MensajeCliente::PedirDetallePeticion {
                    peticion_id,
                    peticion: pedida,
                } if *pedida == peticion => Some(*peticion_id),
                _ => None,
            })
        }

        /// Contesta el detalle que se acaba de pedir.
        fn contestar_detalle(&mut self, detalle: DetallePeticionAgente) {
            let enviados = self.drenar();
            let peticion_id =
                Self::detalle_pedido(&enviados, detalle.peticion).expect("se pidió el detalle");
            self.servidor(MensajeServidor::DetallePeticion {
                peticion_id,
                detalle: Some(detalle),
            });
        }

        /// Lo que pintaría el panel: la región de la elegida entera a la vista
        /// (la mide el pintado, que es de otra pista; aquí se registra a mano).
        fn region_vista_entera(&mut self) {
            self.app.disposicion.registrar(
                Lista::Modal,
                VentanaLista {
                    inicio: 0,
                    filas: 3,
                    total: 3,
                },
            );
            if let Some(Dialogo::PanelAgentes(panel)) = self.app.dialogo.as_mut() {
                if let Some(elegida) = panel.elegida.as_mut() {
                    elegida.final_visto = true;
                }
            }
        }
    }

    fn info(id: u64, host_id: i64, host: &str, sudo: NecesidadSudo) -> InfoPeticionAgente {
        InfoPeticionAgente {
            id,
            agente: "claude".to_string(),
            host_id,
            host: host.to_string(),
            herramienta: "ejecutar".to_string(),
            modo: "con_aprobacion".to_string(),
            resumen: "systemctl restart nginx".to_string(),
            creada_epoca: ahora() - 100,
            caduca_epoca: ahora() + 500,
            delibera: false,
            sudo,
            estado: EstadoPeticion::Pendiente,
            libre: false,
            sudo_libre: false,
            aviso_arranque: None,
        }
    }

    fn detalle(peticion: u64, host_id: i64, sudo: NecesidadSudo) -> DetallePeticionAgente {
        DetallePeticionAgente {
            peticion,
            agente: "claude".to_string(),
            host_id,
            host: "web-01".to_string(),
            herramienta: "ejecutar".to_string(),
            modo: "con_aprobacion".to_string(),
            creada_epoca: ahora() - 100,
            caduca_epoca: ahora() + 500,
            sudo,
            libre: false,
            sudo_libre: false,
            aviso_arranque: None,
            orden: Some("systemctl restart nginx".to_string()),
            plazo_seg: Some(60),
            ruta: None,
            ruta_real: None,
            cabecera: None,
            diff: None,
            bytes_antes: None,
            bytes_despues: None,
            sha256_actual: None,
            objetivo: None,
            accion: None,
            snippet: None,
            comando: None,
            plan: None,
        }
    }

    fn actividad(id: u64, host: &str, estado: EstadoPeticion) -> InfoActividadAgente {
        InfoActividadAgente {
            id,
            epoca: ahora() - 1000 + i64::try_from(id % 1000).unwrap(),
            agente: "claude".to_string(),
            host: host.to_string(),
            herramienta: "ejecutar".to_string(),
            objetivo: format!("orden {id}"),
            estado,
            duracion_ms: Some(10),
            resumen: "0".to_string(),
            libre: false,
        }
    }

    fn host_del_resumen(host_id: i64, host: &str) -> ResumenHostLibre {
        ResumenHostLibre {
            host_id,
            host: host.to_string(),
            recuentos: RecuentosLibre::default(),
            sudo_ventana: false,
            rutas_escritas: vec!["/etc/nginx/nginx.conf".to_string()],
            acciones: Vec::new(),
            snippets: Vec::new(),
            comprobacion: Comprobacion::SinComprobar {
                motivo: "sin respuesta".to_string(),
            },
            cambios: Vec::new(),
            cambios_mas: 0,
            procesos: Vec::new(),
            procesos_mas: 0,
            procesos_disponibles: true,
            sin_hash: false,
            sin_mirar: 0,
            grupos_sin_comprobar: Vec::new(),
            en_rojo: false,
            retenida: false,
            ptrace: crate::agentes::peticiones::Ptrace::Cerrado,
        }
    }

    /// Un resumen FIN que espera, con web-01 y db-01.
    fn resumen_que_espera(ventana: &mut Ventana, modo_id: i64) {
        let web = ventana.host_id("web-01");
        let db = ventana.host_id("db-01");
        let resumen = ResumenLibre {
            modo_id,
            desde_epoca: ahora() - 3600,
            hasta_epoca: ahora(),
            motivo: MotivoFin::Caducado,
            agentes: vec!["claude".to_string()],
            hosts: vec![
                host_del_resumen(web, "web-01"),
                host_del_resumen(db, "db-01"),
            ],
            generado_epoca: ahora(),
        };
        ventana
            .app
            .agentes
            .resumenes
            .pendientes
            .push_back(ResumenPendiente {
                vista: VistaFin::nueva(resumen),
                fuera_de: None,
                vistos_en_panel: HashSet::new(),
            });
    }

    /// Abre el panel con una petición de web-01 y su detalle ya llegado.
    fn panel_con_peticion(ventana: &mut Ventana, id: u64, sudo: NecesidadSudo) {
        let web = ventana.host_id("web-01");
        ventana.en_sesion(&[("web-01", None)]);
        ventana.peticiones(vec![info(id, web, "web-01", sudo)]);
        ventana.prefijo(KeyCode::Char('k'));
        ventana.contestar_detalle(detalle(id, web, sudo));
        assert_eq!(
            ventana.elegida().map(|elegida| elegida.fase),
            Some(FaseAprobacion::Revisando)
        );
    }

    fn resoluciones(mensajes: &[MensajeCliente]) -> Vec<(DecisionAgente, Option<String>)> {
        mensajes
            .iter()
            .filter_map(|mensaje| match mensaje {
                MensajeCliente::ResolverPeticionAgente {
                    decision, motivo, ..
                } => Some((*decision, motivo.clone())),
                _ => None,
            })
            .collect()
    }

    // ------------------------------------------------------------- filas

    /// Las filas van en su orden (PENDIENTE del host, FIN de ese host, ÚLTIMO
    /// del host sin lo pendiente y solo las cinco últimas), y nada de otro
    /// host.
    #[test]
    fn las_filas_son_las_del_host_en_su_orden() {
        let mut ventana = Ventana::nueva();
        let web = ventana.host_id("web-01");
        let db = ventana.host_id("db-01");
        // En la Sesión el resumen espera (fuera saldría como diálogo).
        ventana.en_sesion(&[("web-01", None)]);
        ventana.peticiones(vec![
            info(agente(1), web, "web-01", NecesidadSudo::No),
            info(agente(2), db, "db-01", NecesidadSudo::No),
            info(agente(3), web, "web-01", NecesidadSudo::ConClave),
        ]);
        resumen_que_espera(&mut ventana, 7);
        let mut lista: Vec<InfoActividadAgente> = (10..17)
            .map(|id| actividad(agente(id), "web-01", EstadoPeticion::Hecha))
            .collect();
        lista.push(actividad(agente(30), "db-01", EstadoPeticion::Hecha));
        lista.push(actividad(agente(31), "web-01", EstadoPeticion::Pendiente));
        ventana.servidor(MensajeServidor::ActividadAgentes { lista });

        let filas = ventana.app.filas_del_panel(web);
        let claves: Vec<ClaveFila> = filas.iter().map(FilaPanel::clave).collect();
        // Las dos peticiones de web-01, en el orden del servidor.
        assert_eq!(
            claves[..2],
            [
                ClaveFila::Peticion(agente(1)),
                ClaveFila::Peticion(agente(3))
            ]
        );
        // Las filas de FIN de web-01 (su cabecera y su ruta), no las de db-01.
        let fin: Vec<&FilaPanel> = filas
            .iter()
            .filter(|fila| fila.bloque() == BloquePanel::Fin)
            .collect();
        assert_eq!(fin.len(), 2, "{fin:?}");
        assert!(fin.iter().all(|fila| matches!(
            fila,
            FilaPanel::Fin { host, modo_id: 7, .. } if host.host_id == web
        )));
        assert_eq!(
            claves[2..4],
            [
                ClaveFila::Fin {
                    modo_id: 7,
                    indice: 0
                },
                ClaveFila::Fin {
                    modo_id: 7,
                    indice: 1
                }
            ]
        );
        // ÚLTIMO: las cinco últimas de web-01, de la más vieja a la más nueva,
        // sin la pendiente ni la de db-01.
        let ultimo: Vec<ClaveFila> = claves[4..].to_vec();
        assert_eq!(
            ultimo,
            (12..17)
                .map(|id| ClaveFila::Ultimo(agente(id)))
                .collect::<Vec<_>>()
        );
        // Los bloques, en el orden en que los recorre el cursor.
        let bloques: Vec<BloquePanel> = filas.iter().map(FilaPanel::bloque).collect();
        let mut vistos = bloques.clone();
        vistos.dedup();
        assert_eq!(
            vistos,
            vec![
                BloquePanel::Peticiones,
                BloquePanel::Fin,
                BloquePanel::Ultimo
            ]
        );
    }

    /// El bloque que se ve en estrecho es el de la fila del cursor, y el
    /// cursor sigue a su fila por identidad cuando llega otra lista.
    #[test]
    fn el_cursor_no_salta_y_el_bloque_es_el_de_su_fila() {
        let mut ventana = Ventana::nueva();
        let web = ventana.host_id("web-01");
        ventana.en_sesion(&[("web-01", None)]);
        ventana.peticiones(vec![info(agente(1), web, "web-01", NecesidadSudo::No)]);
        ventana.servidor(MensajeServidor::ActividadAgentes {
            lista: vec![actividad(agente(20), "web-01", EstadoPeticion::Hecha)],
        });
        ventana.prefijo(KeyCode::Char('k'));
        let filas = ventana.app.filas_del_panel(web);
        assert_eq!(
            ventana.panel().bloque_actual(&filas),
            BloquePanel::Peticiones
        );
        // ↓ al ÚLTIMO: sin elegida.
        ventana.tecla(KeyCode::Down);
        assert!(ventana.elegida().is_none());
        let filas = ventana.app.filas_del_panel(web);
        assert_eq!(ventana.panel().bloque_actual(&filas), BloquePanel::Ultimo);
        // Llega otra petición delante: el cursor sigue en su fila de ÚLTIMO y
        // no carga ninguna petición sola.
        ventana.drenar();
        ventana.peticiones(vec![
            info(agente(5), web, "web-01", NecesidadSudo::No),
            info(agente(1), web, "web-01", NecesidadSudo::No),
        ]);
        assert_eq!(
            ventana.panel().cursor.id,
            Some(ClaveFila::Ultimo(agente(20)))
        );
        assert!(ventana.elegida().is_none());
        assert!(Ventana::detalle_pedido(&ventana.drenar(), agente(5)).is_none());
        // ↑ vuelve a una petición y la carga (lo pidió la persona).
        ventana.tecla(KeyCode::Up);
        assert_eq!(
            ventana.panel().cursor.id,
            Some(ClaveFila::Peticion(agente(1)))
        );
        assert!(Ventana::detalle_pedido(&ventana.drenar(), agente(1)).is_some());
    }

    // ------------------------------------------------ abrir, cerrar, teclas

    /// AC del ítem 73: con una petición que llega mientras se escribe, todas
    /// las teclas siguen yendo al host hasta `prefijo k`; nada se abre solo. Y
    /// con el panel abierto ninguna tecla llega al remoto: ni las letras, ni
    /// `↵`, ni el prefijo seguido de otra tecla o de sí mismo, ni la tecla que
    /// lo cierra.
    #[test]
    fn hasta_prefijo_k_todo_va_al_host_y_con_el_panel_nada() {
        let mut ventana = Ventana::nueva();
        let web = ventana.host_id("web-01");
        ventana.en_sesion(&[("web-01", None)]);
        ventana.escribir("ls");
        ventana.peticiones(vec![info(agente(1), web, "web-01", NecesidadSudo::No)]);
        ventana.escribir(" -la");
        ventana.tecla(KeyCode::Enter);
        assert!(ventana.app.dialogo.is_none(), "nada se abre solo (T164)");
        assert_eq!(Ventana::teclas_al_remoto(&ventana.drenar()), 7);

        ventana.prefijo(KeyCode::Char('k'));
        assert_eq!(ventana.panel().host_id, web);
        // Lo que se teclea con el panel abierto no llega a la pestaña.
        ventana.escribir("zw");
        ventana.tecla(KeyCode::Enter);
        ventana.tecla(KeyCode::Tab);
        ventana.prefijo(KeyCode::Char('x'));
        ventana.tecla_con(KeyCode::Char(']'), KeyModifiers::CONTROL);
        ventana.tecla_con(KeyCode::Char(']'), KeyModifiers::CONTROL);
        ventana.tecla(KeyCode::Char('y'));
        assert!(matches!(
            ventana.app.dialogo,
            Some(Dialogo::PanelAgentes(_))
        ));
        // `prefijo k` lo cierra, y tampoco llega.
        ventana.prefijo(KeyCode::Char('k'));
        assert!(ventana.app.panel_agentes().is_none());
        let enviados = ventana.drenar();
        assert_eq!(Ventana::teclas_al_remoto(&enviados), 0, "{enviados:?}");
        // Cerrado, lo siguiente vuelve a ir al host.
        ventana.tecla(KeyCode::Char('w'));
        assert_eq!(Ventana::teclas_al_remoto(&ventana.drenar()), 1);
    }

    /// `prefijo` y otra tecla, o el prefijo dos veces, se tragan sin cerrar.
    #[test]
    fn el_prefijo_dentro_del_panel_solo_cierra_con_k() {
        let mut ventana = Ventana::nueva();
        ventana.en_sesion(&[("web-01", None)]);
        ventana.prefijo(KeyCode::Char('k'));
        ventana.prefijo(KeyCode::Char('q'));
        assert!(matches!(
            ventana.app.dialogo,
            Some(Dialogo::PanelAgentes(_))
        ));
        ventana.tecla_con(KeyCode::Char(']'), KeyModifiers::CONTROL);
        ventana.tecla_con(KeyCode::Char(']'), KeyModifiers::CONTROL);
        assert!(!ventana.panel().prefijo, "el segundo prefijo se traga");
        ventana.tecla(KeyCode::Char('k'));
        assert!(
            matches!(ventana.app.dialogo, Some(Dialogo::PanelAgentes(_))),
            "una k suelta no cierra"
        );
        ventana.tecla(KeyCode::Esc);
        assert!(ventana.app.panel_agentes().is_none());
        assert_eq!(Ventana::teclas_al_remoto(&ventana.drenar()), 0);
    }

    /// En una pestaña de escritorio, `prefijo k` dice que los escritorios no
    /// tienen agentes y no abre nada; fuera de la Sesión, tampoco.
    #[test]
    fn en_un_escritorio_dice_que_no_tienen_agentes() {
        let mut ventana = Ventana::nueva();
        ventana.en_sesion(&[("web-01", Some(9))]);
        ventana.prefijo(KeyCode::Char('k'));
        assert!(ventana.app.dialogo.is_none());
        assert_eq!(ventana.mensaje(), "los escritorios no tienen agentes");
        assert_eq!(Ventana::teclas_al_remoto(&ventana.drenar()), 0);
        // Sin la Sesión (la paleta), no hay pestaña de la que sea.
        let mut fuera = Ventana::nueva();
        fuera.app.abrir_panel_agentes();
        assert!(fuera.app.dialogo.is_none());
        assert!(fuera.mensaje().contains("Sesión"), "{}", fuera.mensaje());
    }

    /// La petición «de la pestaña» es la del panel enfocado antes que la de
    /// otro visible, nunca la de un escritorio; `prefijo k` abre la del aviso
    /// si el panel enfocado no tiene ninguna.
    #[test]
    fn la_peticion_de_la_pestana_prefiere_el_enfocado_y_abre_la_del_aviso() {
        let mut ventana = Ventana::nueva();
        let web = ventana.host_id("web-01");
        let db = ventana.host_id("db-01");
        ventana.en_sesion(&[("web-01", None), ("db-01", None)]);
        ventana.peticiones(vec![info(agente(1), db, "db-01", NecesidadSudo::No)]);
        let (peticion, del_panel) = ventana.app.peticion_de_la_pestana().expect("la de db-01");
        assert_eq!(peticion.id, agente(1));
        assert_eq!(del_panel.host_id, db);
        assert!(!del_panel.enfocado, "es la de otro panel visible");
        // La del enfocado gana.
        ventana.peticiones(vec![
            info(agente(1), db, "db-01", NecesidadSudo::No),
            info(agente(2), web, "web-01", NecesidadSudo::No),
        ]);
        let (peticion, del_panel) = ventana.app.peticion_de_la_pestana().expect("la de web-01");
        assert_eq!(peticion.id, agente(2));
        assert!(del_panel.enfocado);
        // Sin peticiones en el enfocado, `prefijo k` abre la del aviso.
        ventana.peticiones(vec![info(agente(1), db, "db-01", NecesidadSudo::No)]);
        ventana.prefijo(KeyCode::Char('k'));
        assert_eq!(ventana.panel().host_id, db);
        assert!(Ventana::detalle_pedido(&ventana.drenar(), agente(1)).is_some());
        // Un escritorio visible no cuenta aunque su host tenga peticiones.
        let mut otra = Ventana::nueva();
        let db = otra.host_id("db-01");
        otra.en_sesion(&[("web-01", None), ("db-01", Some(3))]);
        otra.peticiones(vec![info(agente(1), db, "db-01", NecesidadSudo::No)]);
        assert!(otra.app.peticion_de_la_pestana().is_none());
    }

    // ------------------------------------------------- aprobar y rechazar

    /// `Ctrl+K` solo aprueba lo pintado entero, y una sola vez.
    #[test]
    fn ctrl_k_aprueba_lo_visto_entero_una_sola_vez() {
        let mut ventana = Ventana::nueva();
        panel_con_peticion(&mut ventana, agente(1), NecesidadSudo::No);
        // Sin la región pintada, no aprueba.
        ventana.ctrl_k();
        assert!(resoluciones(&ventana.drenar()).is_empty());
        assert!(
            ventana.mensaje().contains("no se ve"),
            "{}",
            ventana.mensaje()
        );
        ventana.region_vista_entera();
        ventana.ctrl_k();
        ventana.ctrl_k();
        let resueltas = resoluciones(&ventana.drenar());
        assert_eq!(resueltas, vec![(DecisionAgente::Aprobar, None)]);
        assert_eq!(
            ventana.elegida().map(|elegida| elegida.fase),
            Some(FaseAprobacion::Aprobando)
        );
        // En vuelo, el panel no se cierra (la resolución ya salió).
        ventana.tecla(KeyCode::Esc);
        assert!(matches!(
            ventana.app.dialogo,
            Some(Dialogo::PanelAgentes(_))
        ));
        assert!(
            ventana.mensaje().contains("esperando"),
            "{}",
            ventana.mensaje()
        );
    }

    /// Lo que exige verse entero (la lectura de un sensible) pide bajar con
    /// `PgDn`, no con `↓` (en el panel `↓` elige petición).
    #[test]
    fn lo_que_hay_que_ver_entero_pide_pgdn_en_el_panel() {
        let mut ventana = Ventana::nueva();
        let web = ventana.host_id("web-01");
        ventana.en_sesion(&[("web-01", None)]);
        let mut lista = info(agente(1), web, "web-01", NecesidadSudo::No);
        lista.herramienta = "leer_fichero".to_string();
        ventana.peticiones(vec![lista]);
        ventana.prefijo(KeyCode::Char('k'));
        let mut sensible = detalle(agente(1), web, NecesidadSudo::No);
        sensible.herramienta = "leer_fichero".to_string();
        sensible.orden = None;
        sensible.ruta = Some("/home/usuario/.ssh/config".to_string());
        ventana.contestar_detalle(sensible);
        ventana.app.disposicion.registrar(
            Lista::Modal,
            VentanaLista {
                inicio: 0,
                filas: 1,
                total: 3,
            },
        );
        ventana.ctrl_k();
        assert!(resoluciones(&ventana.drenar()).is_empty());
        assert!(
            ventana.mensaje().contains("(PgDn)"),
            "{}",
            ventana.mensaje()
        );
    }

    /// `x` pasa al motivo y `↵` rechaza con él; las letras del motivo no son
    /// atajos (`t`, `q`, `m`).
    #[test]
    fn x_rechaza_con_motivo_y_sus_letras_no_son_atajos() {
        let mut ventana = Ventana::nueva();
        panel_con_peticion(&mut ventana, agente(1), NecesidadSudo::No);
        ventana.tecla(KeyCode::Char('x'));
        assert_eq!(
            ventana.elegida().map(|elegida| elegida.fase),
            Some(FaseAprobacion::Motivo)
        );
        ventana.escribir("usa reload, no restart: tqm");
        ventana.tecla(KeyCode::Enter);
        let enviados = ventana.drenar();
        assert_eq!(
            resoluciones(&enviados),
            vec![(
                DecisionAgente::Rechazar,
                Some("usa reload, no restart: tqm".to_string())
            )]
        );
        assert!(!enviados
            .iter()
            .any(|mensaje| matches!(mensaje, MensajeCliente::ModosCambiados)));
        assert_eq!(Ventana::teclas_al_remoto(&enviados), 0);
    }

    /// La resuelta llega: la elegida se va, el panel sigue y no carga otra
    /// sola; la misma cola que la vista.
    #[test]
    fn resuelta_la_elegida_se_va_y_no_carga_la_siguiente_sola() {
        let mut ventana = Ventana::nueva();
        let web = ventana.host_id("web-01");
        panel_con_peticion(&mut ventana, agente(1), NecesidadSudo::No);
        ventana.region_vista_entera();
        ventana.ctrl_k();
        let enviados = ventana.drenar();
        let peticion_id = enviados
            .iter()
            .find_map(|mensaje| match mensaje {
                MensajeCliente::ResolverPeticionAgente { peticion_id, .. } => Some(*peticion_id),
                _ => None,
            })
            .expect("aprobada");
        ventana.peticiones(vec![info(agente(2), web, "web-01", NecesidadSudo::No)]);
        ventana.servidor(MensajeServidor::PeticionAgenteResuelta {
            peticion_id,
            peticion: agente(1),
            resolucion: ResolucionAgente {
                estado: EstadoPeticion::EnCurso,
                codigo: None,
                mensaje: None,
            },
        });
        assert!(ventana.elegida().is_none());
        assert!(Ventana::detalle_pedido(&ventana.drenar(), agente(2)).is_none());
        assert!(
            ventana.mensaje().contains("aprobada"),
            "{}",
            ventana.mensaje()
        );
        // `↵` la carga.
        ventana.tecla(KeyCode::Enter);
        assert!(Ventana::detalle_pedido(&ventana.drenar(), agente(2)).is_some());
    }

    // ---------------------------------------------- YA NO PENDIENTE y guarda

    /// AC del ítem 80: con la contraseña a medias, el agente cancela: el panel
    /// sigue abierto con la elegida «YA NO PENDIENTE» (lo escrito a cero) y,
    /// tras `Esc`, la pestaña no ha recibido ningún carácter.
    #[test]
    fn la_contrasena_a_medias_deja_el_panel_abierto_y_nada_llega_al_terminal() {
        let mut ventana = Ventana::nueva();
        panel_con_peticion(&mut ventana, agente(1), NecesidadSudo::ConClave);
        assert!(ventana.elegida().is_some_and(DialogoAprobacion::pide_texto));
        ventana.escribir("hunter");
        // El agente la cancela.
        ventana.peticiones(Vec::new());
        let elegida = ventana.elegida().expect("sigue la elegida");
        assert!(elegida.obsoleta.is_some(), "YA NO PENDIENTE");
        assert!(elegida.sudo.campo.esta_vacio(), "lo escrito, a cero");
        // Sigue tecleando: ni atajos ni terminal.
        ventana.escribir("2qtm");
        ventana.tecla(KeyCode::Enter);
        assert!(matches!(
            ventana.app.dialogo,
            Some(Dialogo::PanelAgentes(_))
        ));
        // `↵` soltó la elegida obsoleta: un cierre que la persona no pidió,
        // así que la guarda se traga también el `Esc` que llega enseguida.
        assert!(ventana.panel().guarda.hasta.is_some(), "guarda armada");
        ventana.tecla(KeyCode::Esc);
        assert!(
            ventana.app.panel_agentes().is_some(),
            "la guarda se lo traga"
        );
        if let Some(Dialogo::PanelAgentes(panel)) = ventana.app.dialogo.as_mut() {
            panel.guarda.hasta = Some(Instant::now() - Duration::from_millis(1));
        }
        ventana.tecla(KeyCode::Esc);
        assert!(ventana.app.panel_agentes().is_none());
        let enviados = ventana.drenar();
        assert_eq!(Ventana::teclas_al_remoto(&enviados), 0, "{enviados:?}");
        assert!(resoluciones(&enviados).is_empty());
        assert!(!enviados
            .iter()
            .any(|mensaje| matches!(mensaje, MensajeCliente::ModosCambiados)));
    }

    /// Sin nada escrito, la elegida que deja de estar pendiente se quita, el
    /// panel sigue abierto, no carga la siguiente sola y su guarda se traga lo
    /// que se seguía tecleando (la `q` no lo cierra, el pegado no entra); al
    /// vencer, vuelve a valer.
    #[test]
    fn sin_nada_escrito_se_quita_la_elegida_y_la_guarda_se_traga_las_teclas() {
        let mut ventana = Ventana::nueva();
        let web = ventana.host_id("web-01");
        panel_con_peticion(&mut ventana, agente(1), NecesidadSudo::No);
        ventana.peticiones(vec![info(agente(2), web, "web-01", NecesidadSudo::No)]);
        assert!(ventana.elegida().is_none());
        assert!(ventana.panel().guarda.hasta.is_some(), "guarda armada");
        assert!(Ventana::detalle_pedido(&ventana.drenar(), agente(2)).is_none());
        ventana.tecla(KeyCode::Char('q'));
        ventana.tecla(KeyCode::Esc);
        ventana.tecla(KeyCode::Enter);
        assert!(
            matches!(ventana.app.dialogo, Some(Dialogo::PanelAgentes(_))),
            "la guarda se traga q, Esc y ↵"
        );
        assert!(
            Ventana::detalle_pedido(&ventana.drenar(), agente(2)).is_none(),
            "↵ tragado: no carga"
        );
        ventana
            .app
            .procesar(Evento::Pegado("rm -rf /\n".to_string()));
        assert_eq!(Ventana::teclas_al_remoto(&ventana.drenar()), 0);
        // Vencida la guarda, `q` cierra.
        if let Some(Dialogo::PanelAgentes(panel)) = ventana.app.dialogo.as_mut() {
            panel.guarda.hasta = Some(Instant::now() - Duration::from_millis(1));
        }
        ventana.tecla(KeyCode::Char('q'));
        assert!(ventana.app.panel_agentes().is_none());
        assert_eq!(Ventana::teclas_al_remoto(&ventana.drenar()), 0);
    }

    /// Con la contraseña a medias, `↑` `↓` no cambian de petición (se perdería
    /// lo escrito): lo dicen.
    #[test]
    fn con_la_contrasena_a_medias_no_se_cambia_de_peticion() {
        let mut ventana = Ventana::nueva();
        let web = ventana.host_id("web-01");
        ventana.en_sesion(&[("web-01", None)]);
        ventana.peticiones(vec![
            info(agente(1), web, "web-01", NecesidadSudo::ConClave),
            info(agente(2), web, "web-01", NecesidadSudo::No),
        ]);
        ventana.prefijo(KeyCode::Char('k'));
        ventana.contestar_detalle(detalle(agente(1), web, NecesidadSudo::ConClave));
        ventana.escribir("abc");
        ventana.tecla(KeyCode::Down);
        assert_eq!(
            ventana.panel().cursor.id,
            Some(ClaveFila::Peticion(agente(1)))
        );
        assert!(
            ventana.mensaje().contains("a medias"),
            "{}",
            ventana.mensaje()
        );
        assert_eq!(
            ventana
                .elegida()
                .map(|elegida| elegida.sudo.campo.longitud()),
            Some(3)
        );
    }

    // ------------------------------------------------------- ratón y pegado

    /// El ratón con el panel (o cualquier diálogo) abierto no llega al remoto,
    /// no enfoca otro panel y la rueda no abre el historial.
    #[test]
    fn el_raton_con_el_panel_abierto_no_hace_nada() {
        let mut ventana = Ventana::nueva();
        ventana.app.config.terminal.raton = true;
        ventana.en_sesion(&[("web-01", None), ("db-01", None)]);
        ventana.app.disposicion.panes =
            vec![(0, Rect::new(0, 1, 40, 20)), (1, Rect::new(41, 1, 39, 20))];
        let clic = |columna| MouseEvent {
            kind: MouseEventKind::Down(MouseButton::Left),
            column: columna,
            row: 5,
            modifiers: KeyModifiers::NONE,
        };
        ventana.prefijo(KeyCode::Char('k'));
        ventana.app.procesar(Evento::Raton(clic(50)));
        assert_eq!(ventana.app.paneles.enfocado(), 0, "no enfoca otro panel");
        ventana.app.procesar(Evento::Raton(MouseEvent {
            kind: MouseEventKind::ScrollUp,
            column: 10,
            row: 5,
            modifiers: KeyModifiers::NONE,
        }));
        assert!(
            ventana.app.historial.is_none(),
            "la rueda no abre el historial"
        );
        assert_eq!(Ventana::teclas_al_remoto(&ventana.drenar()), 0);
        // Cerrado el panel, el clic sí enfoca el otro (la regresión no es por
        // el arnés).
        ventana.tecla(KeyCode::Esc);
        ventana.app.procesar(Evento::Raton(clic(50)));
        assert_eq!(ventana.app.paneles.enfocado(), 1);
    }

    /// El pegado con el panel abierto va a la contraseña si tiene el foco y,
    /// si no, se descarta: nunca al remoto.
    #[test]
    fn el_pegado_va_a_la_contrasena_o_se_descarta() {
        let mut ventana = Ventana::nueva();
        panel_con_peticion(&mut ventana, agente(1), NecesidadSudo::ConClave);
        ventana.app.procesar(Evento::Pegado("clave\n".to_string()));
        assert_eq!(
            ventana
                .elegida()
                .map(|elegida| elegida.sudo.campo.longitud()),
            Some(5)
        );
        // Sin el foco en la contraseña, se descarta.
        ventana.tecla(KeyCode::Tab);
        ventana.app.procesar(Evento::Pegado("ls\n".to_string()));
        assert_eq!(
            ventana
                .elegida()
                .map(|elegida| elegida.sudo.campo.longitud()),
            Some(5)
        );
        assert_eq!(Ventana::teclas_al_remoto(&ventana.drenar()), 0);
    }

    // ------------------------------------------- deliberación encima del panel

    /// Lo que delibera abre la deliberación MAGI encima del panel: el panel se
    /// aparca (no se pinta encima ni se lleva sus teclas) y vuelve al
    /// cancelarla, con la tecla siguiente para él y no para el remoto.
    #[test]
    fn la_deliberacion_se_abre_encima_y_el_panel_vuelve_al_acabar() {
        let mut ventana = Ventana::nueva();
        let web = ventana.host_id("web-01");
        ventana.en_sesion(&[("web-01", None)]);
        ventana.peticiones(vec![info(agente(1), web, "web-01", NecesidadSudo::No)]);
        ventana.prefijo(KeyCode::Char('k'));
        let mut delibera = detalle(agente(1), web, NecesidadSudo::No);
        delibera.herramienta = "accion_servicio".to_string();
        delibera.orden = None;
        delibera.objetivo = Some("unidad nginx.service".to_string());
        delibera.accion = Some("reiniciar".to_string());
        delibera.plan = Some(PlanDeliberacionAgente {
            accion: "reiniciar nginx.service → web-01".to_string(),
            hosts: vec![(web, "web-01".to_string())],
            snippet_id: None,
        });
        let mut lista = info(agente(1), web, "web-01", NecesidadSudo::No);
        lista.herramienta = "accion_servicio".to_string();
        ventana.peticiones(vec![lista]);
        ventana.contestar_detalle(delibera);
        assert!(ventana.app.deliberacion.is_some(), "deliberación abierta");
        assert!(ventana.app.dialogo.is_none(), "el panel no está encima");
        assert!(
            !ventana
                .app
                .pila_dialogos
                .iter()
                .any(|dialogo| matches!(dialogo, Dialogo::PanelAgentes(_))),
            "ni en la pila (volvería al cerrar un diálogo de encima)"
        );
        assert!(
            ventana.app.panel_agentes().is_some(),
            "sigue abierto, aparcado"
        );
        // El pegado no llega al remoto mientras tanto.
        ventana.app.procesar(Evento::Pegado("ls\n".to_string()));
        // Esc cancela la deliberación; la tecla siguiente es del panel.
        ventana.tecla(KeyCode::Esc);
        assert!(ventana.app.deliberacion.is_none());
        ventana.tecla(KeyCode::Char('w'));
        assert!(matches!(
            ventana.app.dialogo,
            Some(Dialogo::PanelAgentes(_))
        ));
        assert_eq!(Ventana::teclas_al_remoto(&ventana.drenar()), 0);
    }

    // ----------------------------------------------- m, t, s, a, ↵ y FIN

    /// `t` termina, sin confirmar, la vía libre del host (la de su grupo), lo
    /// anota y dice a qué hosts afecta; deja el modo que no es libre.
    #[test]
    fn t_termina_la_via_libre_del_host_y_dice_a_que_hosts_afecta() {
        let mut ventana = Ventana::nueva();
        let web = ventana.host_id("web-01");
        let grupo = ventana
            .app
            .hosts
            .iter()
            .find(|host| host.id == web)
            .and_then(|host| host.grupo_id)
            .expect("grupo");
        let libre = ventana
            .app
            .almacen
            .dar_modo_agentes(ModoAgente::Libre, &[DestinoModo::Grupo(grupo)], 60)
            .expect("libre");
        let mirar = ventana
            .app
            .almacen
            .dar_modo_agentes(ModoAgente::Mirar, &[DestinoModo::Host(web)], 60)
            .expect("mirar");
        ventana.en_sesion(&[("web-01", None)]);
        ventana.prefijo(KeyCode::Char('k'));
        ventana.drenar();
        ventana.tecla(KeyCode::Char('t'));
        let quitado = |id| {
            ventana
                .app
                .almacen
                .obtener_modo_agentes(id)
                .unwrap()
                .unwrap()
                .esta_quitado()
        };
        assert!(quitado(libre));
        assert!(!quitado(mirar));
        assert!(ventana
            .drenar()
            .iter()
            .any(|mensaje| matches!(mensaje, MensajeCliente::ModosCambiados)));
        let mensaje = ventana.mensaje();
        assert!(mensaje.contains("web-01"), "{mensaje}");
        assert!(mensaje.contains("db-01"), "{mensaje}");
        assert!(mensaje.contains("termina en su plazo"), "{mensaje}");
        assert!(matches!(
            ventana.app.dialogo,
            Some(Dialogo::PanelAgentes(_))
        ));
        // Otra vez: ya no tiene.
        ventana.tecla(KeyCode::Char('t'));
        assert_eq!(ventana.mensaje(), "web-01 no tiene vía libre");
    }

    /// `m` abre MODO PARA AGENTES con el destino fijo encima del panel; dar
    /// otro modo quita el suyo (primero se da), con un solo aviso al servidor,
    /// y el panel vuelve.
    #[test]
    fn m_cambia_el_modo_del_host_y_quita_el_suyo() {
        let mut ventana = Ventana::nueva();
        let web = ventana.host_id("web-01");
        let suyo = ventana
            .app
            .almacen
            .dar_modo_agentes(ModoAgente::Mirar, &[DestinoModo::Host(web)], 60)
            .expect("mirar");
        ventana.en_sesion(&[("web-01", None)]);
        ventana.prefijo(KeyCode::Char('k'));
        ventana.tecla(KeyCode::Char('m'));
        let Some(Dialogo::Agentes(dialogo)) = &ventana.app.dialogo else {
            panic!("MODO PARA AGENTES arriba");
        };
        let DialogoAgentes::Modo(formulario) = dialogo.as_ref() else {
            panic!("MODO PARA AGENTES");
        };
        let fijo = formulario.fijo.clone().expect("destino fijo");
        assert_eq!(fijo.propios, vec![suyo]);
        assert_eq!(formulario.marcados(), vec![DestinoModo::Host(web)]);
        assert!(matches!(
            ventana.app.pila_dialogos.last(),
            Some(Dialogo::PanelAgentes(_))
        ));
        // Con aprobación (→ en el modo) y ↵.
        ventana.drenar();
        ventana.tecla(KeyCode::Right);
        ventana.tecla(KeyCode::Enter);
        assert!(matches!(
            ventana.app.dialogo,
            Some(Dialogo::PanelAgentes(_))
        ));
        let cambios = ventana
            .drenar()
            .iter()
            .filter(|mensaje| matches!(mensaje, MensajeCliente::ModosCambiados))
            .count();
        assert_eq!(cambios, 1);
        let modos = ventana.app.almacen.listar_modos_agentes().unwrap();
        let vigentes: Vec<&ModoDado> = modos.iter().filter(|modo| !modo.esta_quitado()).collect();
        assert_eq!(vigentes.len(), 1);
        assert_eq!(vigentes[0].modo, ModoAgente::ConAprobacion);
        assert_eq!(vigentes[0].destinos, vec![DestinoModo::Host(web)]);
        let cabecera = ventana.app.cabecera_panel_agentes(web);
        assert_eq!(cabecera.modo, Some(ModoAgente::ConAprobacion));
        assert_eq!(cabecera.propios, vec![vigentes[0].id]);
    }

    /// `m` con *libre* sobre la vía libre propia del host la renueva (no la
    /// cierra ni la prepara otra vez): decisión 3 del orquestador.
    #[test]
    fn m_con_libre_sobre_la_suya_la_renueva() {
        let mut ventana = Ventana::nueva();
        let web = ventana.host_id("web-01");
        let libre = ventana
            .app
            .almacen
            .dar_modo_agentes(ModoAgente::Libre, &[DestinoModo::Host(web)], 15)
            .expect("libre");
        ventana.en_sesion(&[("web-01", None)]);
        ventana.prefijo(KeyCode::Char('k'));
        ventana.tecla(KeyCode::Char('m'));
        // Mirar → (←) libre; la duración por defecto de la vía libre es 1 h.
        ventana.tecla(KeyCode::Left);
        ventana.drenar();
        ventana.tecla(KeyCode::Enter);
        let enviados = ventana.drenar();
        assert!(!enviados
            .iter()
            .any(|mensaje| matches!(mensaje, MensajeCliente::PrepararLibre { .. })));
        assert!(enviados
            .iter()
            .any(|mensaje| matches!(mensaje, MensajeCliente::ModosCambiados)));
        let modo = ventana
            .app
            .almacen
            .obtener_modo_agentes(libre)
            .unwrap()
            .unwrap();
        assert!(!modo.esta_quitado(), "la misma vía libre, renovada");
        assert!(modo.renovado_en.is_some());
        assert_eq!(
            ventana
                .app
                .almacen
                .listar_modos_agentes()
                .unwrap()
                .iter()
                .filter(|modo| !modo.esta_quitado())
                .count(),
            1
        );
        assert!(
            ventana.mensaje().contains("renovada"),
            "{}",
            ventana.mensaje()
        );
        assert!(matches!(
            ventana.app.dialogo,
            Some(Dialogo::PanelAgentes(_))
        ));
    }

    /// `x` en MODO PARA AGENTES con el destino fijo quita el suyo, sin
    /// confirmar, y deja lo que le llega por su grupo.
    #[test]
    fn x_en_el_modo_fijo_quita_el_suyo_y_deja_el_del_grupo() {
        let mut ventana = Ventana::nueva();
        let web = ventana.host_id("web-01");
        let grupo = ventana
            .app
            .hosts
            .iter()
            .find(|host| host.id == web)
            .and_then(|host| host.grupo_id)
            .expect("grupo");
        let suyo = ventana
            .app
            .almacen
            .dar_modo_agentes(ModoAgente::ConAprobacion, &[DestinoModo::Host(web)], 60)
            .expect("suyo");
        let del_grupo = ventana
            .app
            .almacen
            .dar_modo_agentes(ModoAgente::Mirar, &[DestinoModo::Grupo(grupo)], 60)
            .expect("grupo");
        ventana.en_sesion(&[("web-01", None)]);
        ventana.prefijo(KeyCode::Char('k'));
        let cabecera = ventana.app.cabecera_panel_agentes(web);
        assert_eq!(cabecera.propios, vec![suyo]);
        assert_eq!(cabecera.tambien, vec!["grupo produccion".to_string()]);
        assert_eq!(cabecera.modo, Some(ModoAgente::ConAprobacion));
        ventana.tecla(KeyCode::Char('m'));
        ventana.drenar();
        ventana.tecla(KeyCode::Char('x'));
        assert!(matches!(
            ventana.app.dialogo,
            Some(Dialogo::PanelAgentes(_))
        ));
        let quitado = |id| {
            ventana
                .app
                .almacen
                .obtener_modo_agentes(id)
                .unwrap()
                .unwrap()
                .esta_quitado()
        };
        assert!(quitado(suyo));
        assert!(!quitado(del_grupo));
        assert!(
            ventana.mensaje().contains("quitado en web-01"),
            "{}",
            ventana.mensaje()
        );
        let cabecera = ventana.app.cabecera_panel_agentes(web);
        assert_eq!(cabecera.modo, Some(ModoAgente::Mirar));
        assert_eq!(cabecera.por, vec!["grupo produccion".to_string()]);
    }

    /// `s` olvida el sudo «hasta que acabe la ventana» del host y `a` abre
    /// ACEPTAR LA VÍA LIBRE de ese host encima del panel.
    #[test]
    fn s_olvida_el_sudo_y_a_acepta_el_host_suspendido() {
        let mut ventana = Ventana::nueva();
        let web = ventana.host_id("web-01");
        let libre = ventana
            .app
            .almacen
            .dar_modo_agentes(ModoAgente::Libre, &[DestinoModo::Host(web)], 60)
            .expect("libre");
        ventana.en_sesion(&[("web-01", None)]);
        let fila = |estado, sudo| InfoLibreHost {
            modo_id: libre,
            host_id: web,
            host: "web-01".to_string(),
            hasta_epoca: ahora() + 3600,
            estado,
            preparado: true,
            aviso_fin: false,
            bloqueo: None,
            sudo,
            avisos: vec!["grupo docker: con vía libre puede ser root".to_string()],
            recuentos: RecuentosLibre::default(),
            agentes: Vec::new(),
            ptrace: false,
        };
        ventana.servidor(MensajeServidor::LibreAgentes {
            lista: vec![fila(EstadoLibre::Abierta, SudoLibre::Permitido)],
        });
        ventana.prefijo(KeyCode::Char('k'));
        ventana.drenar();
        ventana.tecla(KeyCode::Char('s'));
        assert!(ventana.drenar().iter().any(|mensaje| matches!(
            mensaje,
            MensajeCliente::OlvidarSudoLibre { host_id, .. } if *host_id == web
        )));
        ventana.tecla(KeyCode::Char('a'));
        assert_eq!(ventana.mensaje(), "web-01 no está suspendido");
        ventana.servidor(MensajeServidor::LibreAgentes {
            lista: vec![fila(EstadoLibre::Suspendida, SudoLibre::PidePermiso)],
        });
        ventana.tecla(KeyCode::Char('s'));
        assert!(
            ventana.mensaje().contains("nada que olvidar"),
            "{}",
            ventana.mensaje()
        );
        ventana.tecla(KeyCode::Char('a'));
        let Some(Dialogo::Agentes(dialogo)) = &ventana.app.dialogo else {
            panic!("ACEPTAR LA VÍA LIBRE arriba");
        };
        let DialogoAgentes::Aceptar(vista) = dialogo.as_ref() else {
            panic!("ACEPTAR LA VÍA LIBRE");
        };
        assert_eq!(vista.hosts.len(), 1);
        assert_eq!(vista.hosts[0].host_id, web);
        assert!(matches!(
            ventana.app.pila_dialogos.last(),
            Some(Dialogo::PanelAgentes(_))
        ));
    }

    /// `↵` en ÚLTIMO pide lo que vio el agente; si llega con el panel cerrado
    /// en la Sesión, no se abre encima del terminal (T164).
    #[test]
    fn intro_en_ultimo_pide_lo_que_vio_y_sin_panel_no_se_abre_en_la_sesion() {
        let mut ventana = Ventana::nueva();
        ventana.en_sesion(&[("web-01", None)]);
        ventana.servidor(MensajeServidor::ActividadAgentes {
            lista: vec![actividad(agente(20), "web-01", EstadoPeticion::Hecha)],
        });
        ventana.prefijo(KeyCode::Char('k'));
        ventana.drenar();
        ventana.tecla(KeyCode::Enter);
        let peticion_id = ventana
            .drenar()
            .iter()
            .find_map(|mensaje| match mensaje {
                MensajeCliente::PedirSalidaAgente {
                    peticion_id,
                    peticion,
                } if *peticion == agente(20) => Some(*peticion_id),
                _ => None,
            })
            .expect("pide lo que vio");
        let salida = |peticion_id| MensajeServidor::SalidaAgente {
            peticion_id,
            peticion: agente(20),
            texto: Some("active (running)".to_string()),
            truncado: false,
            tapados: 0,
        };
        // Con el panel abierto, se apila encima.
        ventana.servidor(salida(peticion_id));
        assert!(matches!(ventana.app.dialogo, Some(Dialogo::Agentes(_))));
        ventana.tecla(KeyCode::Esc);
        assert!(matches!(
            ventana.app.dialogo,
            Some(Dialogo::PanelAgentes(_))
        ));
        // Otra vez, pero el panel se cierra antes de que llegue.
        ventana.tecla(KeyCode::Enter);
        let peticion_id = ventana
            .drenar()
            .iter()
            .find_map(|mensaje| match mensaje {
                MensajeCliente::PedirSalidaAgente { peticion_id, .. } => Some(*peticion_id),
                _ => None,
            })
            .expect("pide lo que vio");
        ventana.tecla(KeyCode::Esc);
        ventana.servidor(salida(peticion_id));
        assert!(ventana.app.dialogo.is_none(), "nada encima del terminal");
        assert!(
            ventana.mensaje().contains("no se abre"),
            "{}",
            ventana.mensaje()
        );
    }

    /// `r` en FIN de un host «sin comprobar» lo pide otra vez una sola vez;
    /// `↵` en una ruta de FIN abre Archivos y cierra el panel.
    #[test]
    fn r_y_intro_en_fin() {
        let mut ventana = Ventana::nueva();
        ventana.en_sesion(&[("web-01", None)]);
        resumen_que_espera(&mut ventana, 7);
        ventana.prefijo(KeyCode::Char('k'));
        assert!(matches!(
            ventana.panel().cursor.id,
            Some(ClaveFila::Fin { modo_id: 7, .. })
        ));
        ventana.drenar();
        ventana.tecla(KeyCode::Char('r'));
        ventana.tecla(KeyCode::Char('r'));
        let pedidos = ventana
            .drenar()
            .iter()
            .filter(|mensaje| matches!(mensaje, MensajeCliente::ReintentarComprobacion { .. }))
            .count();
        assert_eq!(pedidos, 1, "la segunda dice que ya se está comprobando");
        // ↓ a la ruta y ↵: el panel se cierra (lo pidió la persona) y se va a
        // Archivos.
        ventana.tecla(KeyCode::Down);
        ventana.tecla(KeyCode::Enter);
        assert!(ventana.app.panel_agentes().is_none());
        assert_eq!(ventana.app.vista, Vista::Archivos);
    }
}
