//! FIN DE LA VÍA LIBRE (informe de la Fase 18b, §4.6, §6.5 y §7.8): el resumen,
//! host a host, de una vía libre que acaba. Lo arma el servidor
//! (`ResumenLibre`) y aquí se sanea, se acota y se enseña.
//!
//! - **Cuándo sale.** Fuera de la Sesión, sobre la vista, en cuanto no hay
//!   nada abierto encima (un diálogo, quizá a medio escribir, la paleta, la
//!   ayuda, una deliberación, una pregunta de Archivos) ni se escribe en un
//!   campo de la vista (un filtro en línea, la ficha: `App::escribiendo_texto`):
//!   nunca tapa lo que se está usando ni le quita teclas, y mientras espera lo
//!   dice la barra. De uno en uno: el siguiente, al cerrar este. En la Sesión
//!   no se abre solo (T164): espera, la barra lo dice («vía libre acabada en
//!   web-01 · ⚠ 2 cambios · ^] k» para el host del panel de agentes de la
//!   pestaña, que lo enseña, y «^] a» para los demás) y sale en cuanto la
//!   ventana deja la Sesión; si ya estaba abierto y la ventana pasa a la Sesión
//!   por cualquier camino (una pestaña que llega sola, `F3`, la paleta), vuelve
//!   a la espera, el primero. Lo visto en el panel de agentes de la pestaña
//!   cuenta como visto (`vistos_en_panel`, al cerrarlo), pero solo el resumen
//!   cuyas filas de ese host se pintaron todas en el panel (aunque fuera
//!   bajando por ellas): la barra deja de decir esos hosts y un resumen con
//!   todos vistos se olvida (sigue en REGISTRO) y ya no sale fuera de la
//!   Sesión; si llega otra vez lo de un host visto (la respuesta de un `r`),
//!   vuelve a contar como no visto. Como llega
//!   sin que nadie lo pida, durante [`GUARDA_AL_SALIR`]
//!   desde que se ve no hace caso de `↵`, `r`, `Esc` ni `q`: lo que se
//!   tecleaba para otra cosa (un `↵`, el `Esc` que cerraba un diálogo, la `q`
//!   de un filtro) no abre Archivos ni lo cierra sin verlo. Las flechas
//!   siempre valen.
//! - **Las filas.** Cada host es una cabecera (lo que hizo y lo que se
//!   comprobó) seguida de sus rutas escritas, acciones, snippets, cambios de la
//!   foto, procesos que siguen y notas. El cursor recorre todas las filas.
//! - **`↵`** sobre una ruta (escrita o cambiada) abre Archivos (`F4`) en su
//!   carpeta (`App::abrir_archivos_en`) y el resumen vuelve, donde estaba, al
//!   salir de Archivos. **`r`** vuelve a comprobar un host «sin comprobar»
//!   (`ReintentarComprobacion`): la respuesta es otro `ResumenLibre` del mismo
//!   modo, que se une al que se ve host a host; un `Error` se dice en la barra.
//! - **Lo que llega del servidor es entrada no fiable:** textos saneados con la
//!   lista única de marcas (`limpiar`) y listas acotadas, aunque el servidor ya
//!   los acote. Un resumen ya visto (mismo modo y misma hora de armado) no se
//!   repite. Nada de esto va a disco ni a REGISTRO desde la ventana: el
//!   servidor ya anotó `agente_libre_cerrado`.

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::agentes::foto::{CambioFoto, Grupo, ProcesoVivo};
use crate::agentes::peticiones::{Comprobacion, ResumenHostLibre, ResumenLibre};
use crate::protocolo::MensajeCliente;
use crate::ui::Vista;

use super::{texto_de_fuera, DialogoAgentes, PedidoLibre};
use crate::app::{App, Dialogo};

/// Cuánto no hace caso de `↵`, `r`, `Esc` ni `q` el resumen desde que se ve
/// (también al salir de debajo de otro diálogo): lo que una tecla tecleada
/// para otra cosa tarda en dejar de ser «justo antes» (como la fila de teclas
/// de Termux).
pub const GUARDA_AL_SALIR: Duration = Duration::from_millis(500);

/// Lo que se espera la respuesta de un `r` (el servidor la da con su foto de
/// 15 s y la conexión): pasado, el host deja de estar «comprobando otra vez» y
/// se puede pedir de nuevo. Así una respuesta perdida no lo deja colgado.
pub const PLAZO_REINTENTO: Duration = Duration::from_secs(120);

/// Resúmenes que esperan a que la ventana deje la Sesión: por encima, se
/// olvidan los más viejos (siguen en REGISTRO).
pub const TOPE_PENDIENTES: usize = 16;
/// Resúmenes ya vistos que se recuerdan para no repetirlos.
const TOPE_VISTOS: usize = 64;
/// Topes de lo que se guarda de un resumen, por encima de los del servidor
/// (32 hosts, 20 rutas, acciones, snippets y procesos, 50 cambios).
const TOPE_HOSTS: usize = 64;
const TOPE_LISTA: usize = 32;
const TOPE_CAMBIOS: usize = 64;
const TOPE_AGENTES: usize = 16;

/// Lo que se pinta en una fila del resumen y sobre lo que actúan `↵` y `r`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fila {
    /// La cabecera del host: su nombre, lo que hizo y lo que se comprobó.
    Host,
    /// Una ruta que escribió el agente (la primera lleva «escribió»).
    Escrita {
        ruta: String,
        primera: bool,
    },
    /// La lista de rutas escritas llegó llena: hubo `total` escrituras.
    EscritasMas {
        total: u32,
    },
    Accion(String),
    Snippet(String),
    /// Una entrada de la foto nueva, cambiada o borrada.
    Cambio(CambioFoto),
    /// Cambios que no caben en la lista.
    CambiosMas(u32),
    /// Un proceso del usuario que empezó dentro de la ventana y sigue vivo.
    Proceso(ProcesoVivo),
    ProcesosMas(u32),
    /// No se pudo ver qué procesos siguen (el host no da su hora de inicio).
    SinProcesos,
    /// El host no tiene `sha256sum` ni `shasum`: solo tamaño y fecha.
    SinHash,
    /// Entradas que no se miraron (más de las que caben, o ilegibles).
    SinMirar(u32),
    /// Grupos de la foto que no se pudieron comprobar.
    GruposSinComprobar(Vec<Grupo>),
}

/// Una fila y el host al que pertenece (su índice en `resumen.hosts`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilaFin {
    pub host: usize,
    pub fila: Fila,
}

impl FilaFin {
    /// La ruta de la fila, si es una ruta de fichero (`/…` o `~/…`): las de la
    /// foto que no son ficheros (`@crontab`…) no se abren.
    #[must_use]
    pub fn ruta(&self) -> Option<&str> {
        let ruta = match &self.fila {
            Fila::Escrita { ruta, .. } => ruta.as_str(),
            Fila::Cambio(cambio) => cambio.ruta.as_str(),
            _ => return None,
        };
        carpeta_de(ruta).map(|_| ruta)
    }
}

/// La carpeta donde está una ruta, para abrirla en Archivos: «/etc/nginx» de
/// «/etc/nginx/nginx.conf», «~» de «~/.bashrc». `None` si no es una ruta de
/// fichero (ni absoluta ni bajo `~`) o lleva `..`.
#[must_use]
pub fn carpeta_de(ruta: &str) -> Option<String> {
    if ruta == "/" {
        return Some(ruta.to_string());
    }
    let ruta = ruta.trim_end_matches('/');
    let absoluta = ruta.starts_with('/');
    let en_casa = ruta == "~" || ruta.starts_with("~/");
    if !(absoluta || en_casa) || ruta.split('/').any(|parte| parte == "..") {
        return None;
    }
    if ruta == "~" {
        return Some(ruta.to_string());
    }
    let (padre, _) = ruta.rsplit_once('/')?;
    Some(if padre.is_empty() {
        "/".to_string()
    } else {
        padre.to_string()
    })
}

/// La carpeta de un resumen en el host: `~` es su directorio de inicio
/// (`inicio`, el que dio la apertura de SFTP).
#[must_use]
pub fn ruta_en_el_host(carpeta: &str, inicio: &str) -> String {
    if carpeta == "~" {
        return inicio.to_string();
    }
    match carpeta.strip_prefix("~/") {
        Some(resto) => format!("{}/{resto}", inicio.trim_end_matches('/')),
        None => carpeta.to_string(),
    }
}

/// Las filas de un resumen, host a host, en el orden en que se pintan.
#[must_use]
pub fn filas_de(resumen: &ResumenLibre) -> Vec<FilaFin> {
    let mut filas = Vec::new();
    for (indice, host) in resumen.hosts.iter().enumerate() {
        let fila = |fila| FilaFin { host: indice, fila };
        filas.push(fila(Fila::Host));
        for (posicion, ruta) in host.rutas_escritas.iter().enumerate() {
            filas.push(fila(Fila::Escrita {
                ruta: ruta.clone(),
                primera: posicion == 0,
            }));
        }
        // La lista llega con 20 como mucho y sin «más»: si está llena y hubo
        // más escrituras, se dice cuántas hubo.
        let escritas = u32::try_from(host.rutas_escritas.len()).unwrap_or(u32::MAX);
        if escritas >= 20 && host.recuentos.escrituras > escritas {
            filas.push(fila(Fila::EscritasMas {
                total: host.recuentos.escrituras,
            }));
        }
        filas.extend(host.acciones.iter().cloned().map(Fila::Accion).map(fila));
        filas.extend(host.snippets.iter().cloned().map(Fila::Snippet).map(fila));
        filas.extend(host.cambios.iter().cloned().map(Fila::Cambio).map(fila));
        if host.cambios_mas > 0 {
            filas.push(fila(Fila::CambiosMas(host.cambios_mas)));
        }
        filas.extend(host.procesos.iter().cloned().map(Fila::Proceso).map(fila));
        if host.procesos_mas > 0 {
            filas.push(fila(Fila::ProcesosMas(host.procesos_mas)));
        }
        let con_foto_de_despues = matches!(
            host.comprobacion,
            Comprobacion::SinCambios | Comprobacion::ConCambios | Comprobacion::SinFotoDeAntes
        );
        if con_foto_de_despues && !host.procesos_disponibles && host.procesos.is_empty() {
            filas.push(fila(Fila::SinProcesos));
        }
        if host.sin_hash {
            filas.push(fila(Fila::SinHash));
        }
        if host.sin_mirar > 0 {
            filas.push(fila(Fila::SinMirar(host.sin_mirar)));
        }
        if !host.grupos_sin_comprobar.is_empty() {
            filas.push(fila(Fila::GruposSinComprobar(
                host.grupos_sin_comprobar.clone(),
            )));
        }
    }
    filas
}

/// ¿Va en rojo este host? Algo cambió o sigue vivo (además de lo que diga el
/// servidor).
#[must_use]
pub fn en_rojo(host: &ResumenHostLibre) -> bool {
    host.en_rojo
        || !host.cambios.is_empty()
        || host.cambios_mas > 0
        || !host.procesos.is_empty()
        || host.procesos_mas > 0
}

/// Cuántos cambios de la foto tiene el host (los de la lista y los que no
/// caben).
#[must_use]
pub fn cambios_de(host: &ResumenHostLibre) -> u64 {
    host.cambios.len() as u64 + u64::from(host.cambios_mas)
}

/// Cuántos procesos siguen vivos en el host.
#[must_use]
pub fn procesos_de(host: &ResumenHostLibre) -> u64 {
    host.procesos.len() as u64 + u64::from(host.procesos_mas)
}

/// Un texto acotado y saneado de una lista del servidor.
fn lista_de_fuera(textos: &[String], tope: usize) -> Vec<String> {
    textos
        .iter()
        .take(tope)
        .map(|texto| texto_de_fuera(texto))
        .collect()
}

fn host_de_fuera(host: &ResumenHostLibre) -> ResumenHostLibre {
    let mut grupos: Vec<Grupo> = Vec::new();
    for grupo in host
        .grupos_sin_comprobar
        .iter()
        .take(Grupo::TODOS.len() * 2)
    {
        if !grupos.contains(grupo) {
            grupos.push(*grupo);
        }
    }
    let mut limpio = ResumenHostLibre {
        host: texto_de_fuera(&host.host),
        rutas_escritas: lista_de_fuera(&host.rutas_escritas, TOPE_LISTA),
        acciones: lista_de_fuera(&host.acciones, TOPE_LISTA),
        snippets: lista_de_fuera(&host.snippets, TOPE_LISTA),
        comprobacion: match &host.comprobacion {
            Comprobacion::SinComprobar { motivo } => Comprobacion::SinComprobar {
                motivo: texto_de_fuera(motivo),
            },
            otra => otra.clone(),
        },
        cambios: host
            .cambios
            .iter()
            .take(TOPE_CAMBIOS)
            .map(|cambio| CambioFoto {
                ruta: texto_de_fuera(&cambio.ruta),
                ..cambio.clone()
            })
            .collect(),
        procesos: host
            .procesos
            .iter()
            .take(TOPE_LISTA)
            .map(|proceso| ProcesoVivo {
                argumentos: texto_de_fuera(&proceso.argumentos),
                ..proceso.clone()
            })
            .collect(),
        grupos_sin_comprobar: grupos,
        ..host.clone()
    };
    // Lo que no cabe en las listas se suma a su «más», para no perder la cuenta.
    let sobran = |total: usize, tope: usize| u32::try_from(total.saturating_sub(tope)).unwrap_or(0);
    limpio.cambios_mas = limpio
        .cambios_mas
        .saturating_add(sobran(host.cambios.len(), TOPE_CAMBIOS));
    limpio.procesos_mas = limpio
        .procesos_mas
        .saturating_add(sobran(host.procesos.len(), TOPE_LISTA));
    limpio.en_rojo = en_rojo(&limpio);
    limpio
}

/// Un `ResumenLibre` del servidor, saneado y acotado.
#[must_use]
pub fn resumen_de_fuera(resumen: &ResumenLibre) -> ResumenLibre {
    ResumenLibre {
        agentes: lista_de_fuera(&resumen.agentes, TOPE_AGENTES),
        hosts: resumen
            .hosts
            .iter()
            .take(TOPE_HOSTS)
            .map(host_de_fuera)
            .collect(),
        ..resumen.clone()
    }
}

/// Qué pide una tecla del resumen.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccionFin {
    Nada,
    Cerrar,
    /// `↵` sobre una ruta: Archivos en su carpeta.
    Abrir {
        host_id: i64,
        host: String,
        carpeta: String,
    },
    /// `r` sobre un host «sin comprobar».
    Reintentar {
        host_id: i64,
        host: String,
    },
    /// La tecla no vale en esa fila: se dice por qué en la barra.
    Explicar(&'static str),
}

/// FIN DE LA VÍA LIBRE: el resumen (saneado), sus filas y el cursor. Lleva
/// fijado el resumen que se ve (T33): `r` pide la comprobación de ese modo y
/// ese host, y lo que vuelve se une aquí.
#[derive(Debug, Clone)]
pub struct VistaFin {
    pub resumen: ResumenLibre,
    pub filas: Vec<FilaFin>,
    pub cursor: usize,
    /// Hosts con una comprobación pedida con `r` y sin respuesta todavía, con
    /// cuándo se pidió (vale [`PLAZO_REINTENTO`]).
    pub reintentando: HashMap<i64, Instant>,
    /// Hasta cuándo no se hace caso de `↵`, `r`, `Esc` ni `q` (salió solo).
    pub ignorar_hasta: Option<Instant>,
    /// Los hosts que ya se vieron en el panel de agentes mientras esperaba
    /// (`ResumenPendiente::vistos_en_panel`), guardados mientras se enseña
    /// como diálogo: si vuelve a la espera (la ventana pasa a la Sesión, o se
    /// va a Archivos desde él), los conserva.
    vistos_en_panel: HashSet<i64>,
}

impl VistaFin {
    /// Un resumen ya saneado (`resumen_de_fuera`).
    #[must_use]
    pub fn nueva(resumen: ResumenLibre) -> Self {
        let filas = filas_de(&resumen);
        Self {
            resumen,
            filas,
            cursor: 0,
            reintentando: HashMap::new(),
            ignorar_hasta: None,
            vistos_en_panel: HashSet::new(),
        }
    }

    /// Vuelve a la espera, con lo que ya se vio de él en el panel.
    fn a_la_espera(mut self, fuera_de: Option<Vista>) -> ResumenPendiente {
        let vistos_en_panel = std::mem::take(&mut self.vistos_en_panel);
        ResumenPendiente {
            vista: self,
            fuera_de,
            vistos_en_panel,
        }
    }

    /// Se acaba de ver (o vuelve a verse): desde `ahora`, un rato sin `↵`,
    /// `r`, `Esc` ni `q`.
    pub fn visto_en(&mut self, ahora: Instant) {
        self.ignorar_hasta = Some(ahora + GUARDA_AL_SALIR);
    }

    /// La fila elegida.
    #[must_use]
    pub fn actual(&self) -> Option<&FilaFin> {
        self.filas.get(self.cursor)
    }

    /// El host de la fila elegida.
    #[must_use]
    pub fn host_actual(&self) -> Option<&ResumenHostLibre> {
        self.actual()
            .and_then(|fila| self.resumen.hosts.get(fila.host))
    }

    /// ¿Algún host va en rojo?
    #[must_use]
    pub fn en_rojo(&self) -> bool {
        self.resumen.hosts.iter().any(en_rojo)
    }

    /// ¿Se está comprobando otra vez el host en `ahora`? (Pedido con `r`, sin
    /// respuesta y dentro de su plazo.)
    #[must_use]
    pub fn comprobando_otra_vez(&self, host_id: i64, ahora: Instant) -> bool {
        self.reintentando
            .get(&host_id)
            .is_some_and(|desde| ahora < *desde + PLAZO_REINTENTO)
    }

    /// ¿Se puede volver a comprobar el host elegido? Solo uno «sin comprobar»
    /// y sin otra comprobación pedida.
    #[must_use]
    pub fn se_puede_reintentar(&self) -> bool {
        self.host_actual().is_some_and(|host| {
            matches!(host.comprobacion, Comprobacion::SinComprobar { .. })
                && !self.comprobando_otra_vez(host.host_id, Instant::now())
        })
    }

    /// Une otro resumen del mismo modo (el de un `r`, o uno que llega tarde):
    /// cada host suyo sustituye al que había con el mismo id, y los nuevos se
    /// añaden detrás. El cursor sigue en el mismo host.
    pub fn unir(&mut self, otro: ResumenLibre) {
        let anclado = self.host_actual().map(|host| host.host_id);
        for host in otro.hosts {
            self.reintentando.remove(&host.host_id);
            // Lo que llega de un host es nuevo: no está visto en el panel.
            self.vistos_en_panel.remove(&host.host_id);
            match self
                .resumen
                .hosts
                .iter()
                .position(|previo| previo.host_id == host.host_id)
            {
                Some(posicion) => self.resumen.hosts[posicion] = host,
                None if self.resumen.hosts.len() < TOPE_HOSTS => self.resumen.hosts.push(host),
                None => {}
            }
        }
        for agente in otro.agentes {
            if self.resumen.agentes.len() < TOPE_AGENTES && !self.resumen.agentes.contains(&agente)
            {
                self.resumen.agentes.push(agente);
            }
        }
        // Las horas cubren las dos (un host que dejó de estar cubierto antes
        // de que caducara el resto llega en otro resumen del mismo modo).
        self.resumen.generado_epoca = self.resumen.generado_epoca.max(otro.generado_epoca);
        self.resumen.desde_epoca = self.resumen.desde_epoca.min(otro.desde_epoca);
        self.resumen.hasta_epoca = self.resumen.hasta_epoca.max(otro.hasta_epoca);
        self.filas = filas_de(&self.resumen);
        self.cursor = anclado
            .and_then(|host_id| {
                let indice = self
                    .resumen
                    .hosts
                    .iter()
                    .position(|host| host.host_id == host_id)?;
                self.filas.iter().position(|fila| fila.host == indice)
            })
            .unwrap_or(0)
            .min(self.filas.len().saturating_sub(1));
    }

    /// Procesa una tecla. `pagina` son las filas que se ven a la vez (para
    /// `PgUp` y `PgDn`).
    pub fn manejar(&mut self, tecla: &KeyEvent, ahora: Instant, pagina: usize) -> AccionFin {
        let control = tecla.modifiers.contains(KeyModifiers::CONTROL);
        let ultima = self.filas.len().saturating_sub(1);
        let ignorando = self.ignorar_hasta.is_some_and(|hasta| ahora < hasta);
        match tecla.code {
            // Recién salido, cerrar tampoco vale: el `Esc` o la `q` eran para
            // lo que había debajo y el resumen se iría sin verlo.
            KeyCode::Esc if ignorando => AccionFin::Nada,
            KeyCode::Char('q') if !control && ignorando => AccionFin::Nada,
            KeyCode::Esc => AccionFin::Cerrar,
            KeyCode::Char('q') if !control => AccionFin::Cerrar,
            KeyCode::Up | KeyCode::Char('k') if !control => {
                self.cursor = self.cursor.saturating_sub(1);
                AccionFin::Nada
            }
            KeyCode::Down | KeyCode::Char('j') if !control => {
                self.cursor = (self.cursor + 1).min(ultima);
                AccionFin::Nada
            }
            KeyCode::PageUp => {
                self.cursor = self.cursor.saturating_sub(pagina.max(1));
                AccionFin::Nada
            }
            KeyCode::PageDown => {
                self.cursor = (self.cursor + pagina.max(1)).min(ultima);
                AccionFin::Nada
            }
            KeyCode::Home => {
                self.cursor = 0;
                AccionFin::Nada
            }
            KeyCode::End => {
                self.cursor = ultima;
                AccionFin::Nada
            }
            KeyCode::Enter if ignorando => AccionFin::Nada,
            KeyCode::Enter => {
                let Some(fila) = self.actual() else {
                    return AccionFin::Nada;
                };
                let Some(host) = self.resumen.hosts.get(fila.host) else {
                    return AccionFin::Nada;
                };
                match fila.ruta().and_then(carpeta_de) {
                    Some(carpeta) => AccionFin::Abrir {
                        host_id: host.host_id,
                        host: host.host.clone(),
                        carpeta,
                    },
                    None => AccionFin::Explicar(
                        "↵ abre en Archivos la carpeta de una ruta: elige una (↑↓)",
                    ),
                }
            }
            KeyCode::Char('r') if !control && ignorando => AccionFin::Nada,
            KeyCode::Char('r') if !control => {
                let Some(host) = self.host_actual() else {
                    return AccionFin::Nada;
                };
                if self.comprobando_otra_vez(host.host_id, ahora) {
                    return AccionFin::Explicar("ya se está comprobando otra vez");
                }
                if !matches!(host.comprobacion, Comprobacion::SinComprobar { .. }) {
                    return AccionFin::Explicar(
                        "r vuelve a comprobar un host «sin comprobar»; este ya lo está",
                    );
                }
                AccionFin::Reintentar {
                    host_id: host.host_id,
                    host: host.host.clone(),
                }
            }
            _ => AccionFin::Nada,
        }
    }
}

/// Un resumen que espera a salir: a que la ventana deje la Sesión o, si se
/// fue a mirar una ruta desde él, Archivos.
#[derive(Debug, Clone)]
pub struct ResumenPendiente {
    pub vista: VistaFin,
    /// La vista en la que no sale (además de la Sesión).
    pub fuera_de: Option<Vista>,
    /// Los hosts del resumen que ya se vieron en el panel de agentes de la
    /// pestaña (§6.5: «el panel del host lo enseña»), al cerrarlo.
    pub vistos_en_panel: HashSet<i64>,
}

impl ResumenPendiente {
    /// Los hosts del resumen que no se han visto en el panel de agentes.
    pub fn hosts_sin_ver(&self) -> impl Iterator<Item = &ResumenHostLibre> {
        self.vista
            .resumen
            .hosts
            .iter()
            .filter(|host| !self.vistos_en_panel.contains(&host.host_id))
    }

    /// ¿Se vieron ya en el panel todos sus hosts? Entonces no se dice ni sale:
    /// se olvida (sigue en REGISTRO, como al cerrarlo). Uno sin hosts no
    /// cuenta como visto.
    #[must_use]
    pub fn visto_entero_en_panel(&self) -> bool {
        !self.vistos_en_panel.is_empty() && self.hosts_sin_ver().next().is_none()
    }
}

/// Lo que la ventana guarda de los resúmenes: los que esperan a salir y los ya
/// vistos.
#[derive(Debug, Default)]
pub struct ResumenesLibres {
    pub pendientes: VecDeque<ResumenPendiente>,
    vistos: VecDeque<(i64, i64)>,
}

impl ResumenesLibres {
    /// Apunta como vista en el panel de agentes de la pestaña la parte de ese
    /// host de todos los resúmenes que esperan (la barra de la Sesión deja de
    /// decirla), y olvida los que quedan con todos sus hosts vistos (siguen en
    /// REGISTRO): no vuelven a salir fuera de la Sesión. El panel no la usa:
    /// solo da por visto lo que pintó entero (`marcar_vistos_en_panel_si`).
    pub fn marcar_vistos_en_panel(&mut self, host_id: i64) {
        self.marcar_vistos_en_panel_si(host_id, |_, _| true);
    }

    /// Al cerrar el panel de agentes de la pestaña: los resúmenes que esperan
    /// apuntan que su parte de ese host ya se vio allí, pero solo aquellos para
    /// los que `visto(modo_id, generado_epoca)` dice que el panel la pintó
    /// entera (C-3 de la revisión de cierre de la 18b: el que no llegó a
    /// pintarse, por el modo estrecho o por falta de alto, o el que llegó
    /// después del último pintado, sigue esperando). Los que quedan con todos
    /// sus hosts vistos se olvidan (siguen en REGISTRO).
    pub fn marcar_vistos_en_panel_si(&mut self, host_id: i64, visto: impl Fn(i64, i64) -> bool) {
        for pendiente in &mut self.pendientes {
            let resumen = &pendiente.vista.resumen;
            if resumen.hosts.iter().any(|host| host.host_id == host_id)
                && visto(resumen.modo_id, resumen.generado_epoca)
            {
                pendiente.vistos_en_panel.insert(host_id);
            }
        }
        self.olvidar_vistos_en_panel();
    }

    /// Olvida los que esperan con todos sus hosts vistos en el panel.
    fn olvidar_vistos_en_panel(&mut self) {
        self.pendientes
            .retain(|pendiente| !pendiente.visto_entero_en_panel());
    }

    /// Lo que llega otra vez de unos hosts de un modo (la respuesta de un `r`,
    /// o un resumen que llega tarde) es nuevo: deja de contar como visto en el
    /// panel.
    fn olvidar_lo_visto_de(&mut self, modo_id: i64, hosts: &HashSet<i64>) {
        for pendiente in &mut self.pendientes {
            if pendiente.vista.resumen.modo_id == modo_id {
                pendiente
                    .vistos_en_panel
                    .retain(|host_id| !hosts.contains(host_id));
            }
        }
    }

    /// ¿Se vio ya este resumen (mismo modo y misma hora de armado)? Si no, lo
    /// apunta.
    fn ya_visto(&mut self, modo_id: i64, generado_epoca: i64) -> bool {
        if self.vistos.contains(&(modo_id, generado_epoca)) {
            return true;
        }
        if self.vistos.len() >= TOPE_VISTOS {
            self.vistos.pop_front();
        }
        self.vistos.push_back((modo_id, generado_epoca));
        false
    }

    /// Guarda uno que espera, sin pasar del tope (se olvida el más viejo).
    fn guardar(&mut self, pendiente: ResumenPendiente, delante: bool) {
        if self.pendientes.len() >= TOPE_PENDIENTES {
            self.pendientes.pop_front();
        }
        if delante {
            self.pendientes.push_front(pendiente);
        } else {
            self.pendientes.push_back(pendiente);
        }
    }
}

impl App {
    /// Todos los resúmenes de esta ventana: el diálogo de arriba, los
    /// apilados y los que esperan.
    fn vistas_fin_mut(&mut self) -> Vec<&mut VistaFin> {
        let arriba = self.dialogo.iter_mut().chain(self.pila_dialogos.iter_mut());
        let mut vistas: Vec<&mut VistaFin> = arriba
            .filter_map(|dialogo| match dialogo {
                Dialogo::Agentes(agentes) => match agentes.as_mut() {
                    DialogoAgentes::Fin(vista) => Some(vista),
                    _ => None,
                },
                _ => None,
            })
            .collect();
        vistas.extend(
            self.agentes
                .resumenes
                .pendientes
                .iter_mut()
                .map(|pendiente| &mut pendiente.vista),
        );
        vistas
    }

    /// Llega `ResumenLibre`: si ya se enseña (o espera) uno de ese modo, se le
    /// une; si no, espera y sale cuando se pueda (fuera de la Sesión y sin nada
    /// abierto encima, enseguida).
    pub(crate) fn resumen_libre_recibido(&mut self, resumen: &ResumenLibre) {
        if self
            .agentes
            .resumenes
            .ya_visto(resumen.modo_id, resumen.generado_epoca)
        {
            return;
        }
        let resumen = resumen_de_fuera(resumen);
        // Lo pedido con `r` de esos hosts ya tiene respuesta.
        let hosts: HashSet<i64> = resumen.hosts.iter().map(|host| host.host_id).collect();
        self.agentes.retirar_reintentos(&hosts);
        let modo_id = resumen.modo_id;
        // Lo nuevo de esos hosts no se ha visto en el panel (en uno abierto
        // como diálogo, lo hace `VistaFin::unir`), ni cuenta lo que el panel
        // abierto pintó de ese modo antes de que llegara.
        self.agentes.resumenes.olvidar_lo_visto_de(modo_id, &hosts);
        if let Some(panel) = self.panel_agentes_mut() {
            panel.olvidar_fin_de(modo_id);
        }
        if let Some(vista) = self
            .vistas_fin_mut()
            .into_iter()
            .find(|vista| vista.resumen.modo_id == modo_id)
        {
            vista.unir(resumen);
        } else {
            self.agentes.resumenes.guardar(
                ResumenPendiente {
                    vista: VistaFin::nueva(resumen),
                    fuera_de: None,
                    vistos_en_panel: HashSet::new(),
                },
                false,
            );
        }
        self.sucio = true;
        self.mostrar_resumenes_pendientes();
    }

    /// ¿Hay algo abierto encima de la vista que un resumen taparía (y cuyas
    /// teclas se llevaría)? También un campo de la vista en el que se escribe
    /// y la pregunta de Archivos que espera un sí o un no.
    fn algo_abierto_encima(&self) -> bool {
        self.dialogo.is_some()
            || self.paleta.is_some()
            || self.ayuda
            || self.deliberacion.is_some()
            || self.servicios.dialogo.is_some()
            || self.escribiendo_texto()
            || (self.vista == Vista::Archivos
                && self
                    .archivos
                    .as_ref()
                    .is_some_and(|estado| estado.aviso.is_some()))
    }

    /// Saca el primer resumen que espera, si se puede: nunca en la Sesión
    /// (T164; allí lo dice la barra), ni en la vista de la que espera salir,
    /// ni encima de algo abierto. Los demás, al cerrar este. En la Sesión,
    /// además, los que estaban abiertos vuelven a la espera. Los que se vieron
    /// enteros en el panel de agentes se olvidan: no salen.
    pub(crate) fn mostrar_resumenes_pendientes(&mut self) {
        if self.vista == Vista::Sesion {
            self.devolver_fin_a_la_espera();
            self.agentes.resumenes.olvidar_vistos_en_panel();
            return;
        }
        self.agentes.resumenes.olvidar_vistos_en_panel();
        if self.agentes.resumenes.pendientes.is_empty() || self.algo_abierto_encima() {
            return;
        }
        let vista_actual = self.vista;
        let Some(posicion) = self
            .agentes
            .resumenes
            .pendientes
            .iter()
            .position(|pendiente| pendiente.fuera_de != Some(vista_actual))
        else {
            return;
        };
        let Some(pendiente) = self.agentes.resumenes.pendientes.remove(posicion) else {
            return;
        };
        let mut vista = pendiente.vista;
        // Se enseña entero; lo visto en el panel se guarda por si vuelve a la
        // espera.
        vista.vistos_en_panel = pendiente.vistos_en_panel;
        vista.visto_en(Instant::now());
        self.dialogo = Some(Dialogo::Agentes(Box::new(DialogoAgentes::Fin(vista))));
        self.desplazamiento_modal = 0;
        self.sucio = true;
    }

    /// La ventana pasó a la Sesión con un resumen abierto (arriba o debajo de
    /// otro diálogo): no se queda pintado sobre el terminal ni se lleva sus
    /// teclas (T164). Vuelve a la espera, el primero y en el orden en que se
    /// veían, con lo que ya se vio de él en el panel, y la barra lo dice con
    /// la tecla que lo enseña («^] k» para el host de la pestaña, «^] a» para
    /// los demás).
    fn devolver_fin_a_la_espera(&mut self) {
        let es_fin = |dialogo: &Dialogo| matches!(dialogo, Dialogo::Agentes(agentes) if matches!(**agentes, DialogoAgentes::Fin(_)));
        let arriba = self.dialogo.as_ref().is_some_and(es_fin);
        if !arriba && !self.pila_dialogos.iter().any(es_fin) {
            return;
        }
        // El de arriba primero; después los apilados, del más cercano al más
        // hondo.
        let mut devueltos: Vec<VistaFin> = Vec::new();
        let sacar = |dialogo: Dialogo| match dialogo {
            Dialogo::Agentes(agentes) => match *agentes {
                DialogoAgentes::Fin(vista) => Some(vista),
                _ => None,
            },
            _ => None,
        };
        if arriba {
            devueltos.extend(self.dialogo.take().and_then(sacar));
        }
        let mut quedan = Vec::with_capacity(self.pila_dialogos.len());
        let mut apilados = Vec::new();
        for dialogo in std::mem::take(&mut self.pila_dialogos) {
            if es_fin(&dialogo) {
                apilados.extend(sacar(dialogo));
            } else {
                quedan.push(dialogo);
            }
        }
        self.pila_dialogos = quedan;
        devueltos.extend(apilados.into_iter().rev());
        for vista in devueltos.into_iter().rev() {
            self.agentes
                .resumenes
                .guardar(vista.a_la_espera(None), true);
        }
        if arriba {
            // Vuelve lo que hubiera debajo (una pregunta de la propia sesión).
            self.restaurar_dialogo_apilado();
        }
        self.sucio = true;
    }

    /// Un resumen que sale de debajo de otro diálogo vuelve a verse: un rato
    /// sin `↵`, `r`, `Esc` ni `q`.
    pub(crate) fn fin_libre_visto_de_nuevo(&mut self) {
        if let Some(Dialogo::Agentes(agentes)) = self.dialogo.as_mut() {
            if let DialogoAgentes::Fin(vista) = agentes.as_mut() {
                vista.visto_en(Instant::now());
            }
        }
    }

    /// El `r` de un host no tuvo respuesta (un `Error`): deja de estar
    /// «comprobando otra vez».
    pub(crate) fn reintento_sin_respuesta(&mut self, host_id: i64) {
        for vista in self.vistas_fin_mut() {
            vista.reintentando.remove(&host_id);
        }
        self.sucio = true;
    }

    /// El servidor cayó o es otro: lo que se pidió con `r` ya no tendrá
    /// respuesta. Los resúmenes se quedan (son de la ventana).
    pub(crate) fn olvidar_reintentos_de_fin(&mut self) {
        for vista in self.vistas_fin_mut() {
            vista.reintentando.clear();
        }
    }

    /// Una tecla del resumen. Llega sacado de `self.dialogo`: si sigue
    /// abierto, se vuelve a dejar ahí.
    pub(crate) fn tecla_fin_libre(&mut self, mut vista: VistaFin, tecla: KeyEvent) {
        let pagina = self
            .disposicion
            .filas(crate::ui::disposicion::Lista::Modal)
            .max(1);
        match vista.manejar(&tecla, Instant::now(), pagina) {
            AccionFin::Nada => self.reabrir_fin(vista),
            AccionFin::Cerrar => {}
            AccionFin::Explicar(texto) => {
                self.mensaje(texto, true);
                self.reabrir_fin(vista);
            }
            AccionFin::Abrir {
                host_id,
                host,
                carpeta,
            } => {
                if !self.hosts.iter().any(|fila| fila.id == host_id) {
                    self.mensaje(format!("{host} ya no está en el inventario"), true);
                    self.reabrir_fin(vista);
                    return;
                }
                self.abrir_archivos_en(host_id, carpeta);
                let abierto = self.vista == Vista::Archivos
                    && self
                        .archivos
                        .as_ref()
                        .is_some_and(|archivos| archivos.host_id == host_id);
                if abierto {
                    // Vuelve, donde estaba, al salir de Archivos.
                    self.agentes
                        .resumenes
                        .guardar(vista.a_la_espera(Some(Vista::Archivos)), true);
                } else {
                    // No se pudo abrir (la barra dice por qué): sigue a la vista.
                    self.reabrir_fin(vista);
                }
            }
            AccionFin::Reintentar { host_id, host } => {
                if !self.servidor_de_agentes_vivo() {
                    self.mensaje(
                        "sin conexión con el servidor: no se puede volver a comprobar",
                        true,
                    );
                    self.reabrir_fin(vista);
                    return;
                }
                let peticion_id = self.agentes.pedir_libre(PedidoLibre::Reintentar {
                    host_id,
                    host: host.clone(),
                });
                self.servidor
                    .enviar(MensajeCliente::ReintentarComprobacion {
                        peticion_id,
                        modo_id: vista.resumen.modo_id,
                        host_id,
                    });
                vista.reintentando.insert(host_id, Instant::now());
                self.mensaje(format!("comprobando otra vez {host}…"), false);
                self.reabrir_fin(vista);
            }
        }
    }

    fn reabrir_fin(&mut self, vista: VistaFin) {
        self.dialogo = Some(Dialogo::Agentes(Box::new(DialogoAgentes::Fin(vista))));
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::agentes::foto::{Aspectos, ClaseCambio};
    use crate::agentes::peticiones::{MotivoFin, RecuentosLibre};

    fn tecla(codigo: KeyCode) -> KeyEvent {
        KeyEvent::new(codigo, KeyModifiers::NONE)
    }

    fn host(host_id: i64, nombre: &str, comprobacion: Comprobacion) -> ResumenHostLibre {
        ResumenHostLibre {
            host_id,
            host: nombre.to_string(),
            recuentos: RecuentosLibre::default(),
            sudo_ventana: false,
            rutas_escritas: Vec::new(),
            acciones: Vec::new(),
            snippets: Vec::new(),
            comprobacion,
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

    fn resumen(hosts: Vec<ResumenHostLibre>, generado: i64) -> ResumenLibre {
        ResumenLibre {
            modo_id: 7,
            desde_epoca: 1_796_550_000,
            hasta_epoca: 1_796_553_600,
            motivo: MotivoFin::Caducado,
            agentes: vec!["claude".into()],
            hosts,
            generado_epoca: generado,
        }
    }

    fn cambio(clase: ClaseCambio, ruta: &str) -> CambioFoto {
        CambioFoto {
            clase,
            grupo: Grupo::B,
            ruta: ruta.to_string(),
            aspectos: Aspectos::default(),
        }
    }

    #[test]
    fn la_carpeta_de_una_ruta_es_su_padre_y_solo_de_rutas_de_fichero() {
        assert_eq!(
            carpeta_de("/etc/nginx/nginx.conf").as_deref(),
            Some("/etc/nginx")
        );
        assert_eq!(carpeta_de("/etc/").as_deref(), Some("/"));
        assert_eq!(carpeta_de("/passwd").as_deref(), Some("/"));
        assert_eq!(carpeta_de("~/.bashrc").as_deref(), Some("~"));
        assert_eq!(
            carpeta_de("~/.local/bin/x").as_deref(),
            Some("~/.local/bin")
        );
        assert_eq!(carpeta_de("~").as_deref(), Some("~"));
        assert_eq!(carpeta_de("/").as_deref(), Some("/"));
        for no in [
            "@crontab",
            "relativa/x",
            "",
            "~otro/x",
            "/etc/../root/x",
            "~/../x",
        ] {
            assert_eq!(carpeta_de(no), None, "{no}");
        }
        assert_eq!(ruta_en_el_host("~", "/home/usuario"), "/home/usuario");
        assert_eq!(
            ruta_en_el_host("~/.local/bin", "/home/usuario/"),
            "/home/usuario/.local/bin"
        );
        assert_eq!(ruta_en_el_host("/etc/nginx", "/home/usuario"), "/etc/nginx");
    }

    #[test]
    fn las_filas_van_host_a_host_con_sus_notas() {
        let mut web = host(1, "web-01", Comprobacion::ConCambios);
        web.rutas_escritas = vec!["/etc/a.conf".into(), "/etc/b.conf".into()];
        web.acciones = vec!["nginx reiniciar".into()];
        web.cambios = vec![cambio(ClaseCambio::Cambiado, "~/.bashrc")];
        web.cambios_mas = 3;
        web.procesos_disponibles = false;
        web.sin_hash = true;
        web.sin_mirar = 2;
        web.grupos_sin_comprobar = vec![Grupo::E];
        let db = host(2, "db-01", Comprobacion::SoloLectura);
        let filas = filas_de(&resumen(vec![web, db], 1));
        let tipos: Vec<&Fila> = filas.iter().map(|fila| &fila.fila).collect();
        assert!(matches!(tipos[0], Fila::Host));
        assert!(matches!(tipos[1], Fila::Escrita { primera: true, .. }));
        assert!(matches!(tipos[2], Fila::Escrita { primera: false, .. }));
        assert!(matches!(tipos[3], Fila::Accion(_)));
        assert!(matches!(tipos[4], Fila::Cambio(_)));
        assert!(matches!(tipos[5], Fila::CambiosMas(3)));
        assert!(matches!(tipos[6], Fila::SinProcesos));
        assert!(matches!(tipos[7], Fila::SinHash));
        assert!(matches!(tipos[8], Fila::SinMirar(2)));
        assert!(matches!(tipos[9], Fila::GruposSinComprobar(_)));
        assert_eq!(
            filas[10],
            FilaFin {
                host: 1,
                fila: Fila::Host
            }
        );
        assert_eq!(filas.len(), 11);
        assert_eq!(filas[1].ruta(), Some("/etc/a.conf"));
        assert_eq!(filas[4].ruta(), Some("~/.bashrc"));
        assert_eq!(filas[0].ruta(), None);
    }

    #[test]
    fn lo_que_llega_se_sanea_se_acota_y_se_pone_en_rojo() {
        let mut web = host(1, "web\u{1b}[2J-01", Comprobacion::SinCambios);
        web.cambios = (0..100)
            .map(|n| cambio(ClaseCambio::Nuevo, &format!("~/\u{202E}x{n}")))
            .collect();
        web.procesos = (0..40)
            .map(|pid| ProcesoVivo {
                pid,
                inicio_epoca: None,
                argumentos: "sleep\u{7} 999".into(),
            })
            .collect();
        web.comprobacion = Comprobacion::SinComprobar {
            motivo: "plazo\u{1b}]52;c;AAAA\u{7}".into(),
        };
        let mut llegado = resumen(vec![web], 1);
        llegado.agentes = (0..50).map(|n| format!("a{n}")).collect();
        let limpio = resumen_de_fuera(&llegado);
        let host = &limpio.hosts[0];
        assert!(!host.host.contains('\u{1b}'), "{:?}", host.host);
        assert_eq!(host.cambios.len(), TOPE_CAMBIOS);
        assert_eq!(host.cambios_mas, 100 - TOPE_CAMBIOS as u32);
        assert!(host.cambios.iter().all(|c| !c.ruta.contains('\u{202E}')));
        assert_eq!(host.procesos.len(), TOPE_LISTA);
        assert_eq!(host.procesos_mas, 40 - TOPE_LISTA as u32);
        assert!(!host.procesos[0].argumentos.contains('\u{7}'));
        assert!(
            host.en_rojo,
            "con cambios va en rojo aunque el servidor no lo diga"
        );
        match &host.comprobacion {
            Comprobacion::SinComprobar { motivo } => assert!(!motivo.contains('\u{1b}')),
            otra => panic!("{otra:?}"),
        }
        assert_eq!(limpio.agentes.len(), TOPE_AGENTES);
    }

    #[test]
    fn intro_abre_la_carpeta_de_una_ruta_y_r_solo_reintenta_lo_sin_comprobar() {
        let mut web = host(1, "web-01", Comprobacion::ConCambios);
        web.cambios = vec![cambio(ClaseCambio::Nuevo, "~/.local/bin/copia.sh")];
        let db = host(
            2,
            "db-01",
            Comprobacion::SinComprobar {
                motivo: "sin respuesta".into(),
            },
        );
        let mut vista = VistaFin::nueva(resumen(vec![web, db], 1));
        let ahora = Instant::now();
        // En la cabecera, ↵ no tiene ruta.
        assert!(matches!(
            vista.manejar(&tecla(KeyCode::Enter), ahora, 5),
            AccionFin::Explicar(_)
        ));
        assert!(matches!(
            vista.manejar(&tecla(KeyCode::Char('r')), ahora, 5),
            AccionFin::Explicar(_)
        ));
        vista.manejar(&tecla(KeyCode::Down), ahora, 5);
        assert_eq!(
            vista.manejar(&tecla(KeyCode::Enter), ahora, 5),
            AccionFin::Abrir {
                host_id: 1,
                host: "web-01".into(),
                carpeta: "~/.local/bin".into(),
            }
        );
        vista.manejar(&tecla(KeyCode::End), ahora, 5);
        assert_eq!(
            vista.manejar(&tecla(KeyCode::Char('r')), ahora, 5),
            AccionFin::Reintentar {
                host_id: 2,
                host: "db-01".into(),
            }
        );
        vista.reintentando.insert(2, ahora);
        assert!(!vista.se_puede_reintentar());
        assert_eq!(
            vista.manejar(&tecla(KeyCode::Char('r')), ahora, 5),
            AccionFin::Explicar("ya se está comprobando otra vez")
        );
        // Una respuesta que no llega no lo deja colgado: pasado el plazo, `r`
        // vale otra vez.
        assert!(!vista.comprobando_otra_vez(2, ahora + PLAZO_REINTENTO));
        assert!(matches!(
            vista.manejar(&tecla(KeyCode::Char('r')), ahora + PLAZO_REINTENTO, 5),
            AccionFin::Reintentar { host_id: 2, .. }
        ));
        assert_eq!(
            vista.manejar(&tecla(KeyCode::Esc), ahora, 5),
            AccionFin::Cerrar
        );
    }

    /// Recién salido no hace caso de `↵`, `r`, `Esc` ni `q` (regresión del
    /// hallazgo 26 de la revisión del Sprint 2: un `Esc` o una `q` tecleados
    /// para otra cosa lo cerraban sin verlo); las flechas sí valen.
    #[test]
    fn recien_salido_no_hace_caso_de_intro_r_esc_ni_q_pero_si_de_las_flechas() {
        let mut web = host(
            1,
            "web-01",
            Comprobacion::SinComprobar { motivo: "x".into() },
        );
        web.rutas_escritas = vec!["/etc/x".into()];
        let mut vista = VistaFin::nueva(resumen(vec![web], 1));
        let ahora = Instant::now();
        vista.visto_en(ahora);
        for codigo in [KeyCode::Char('r'), KeyCode::Esc, KeyCode::Char('q')] {
            assert_eq!(
                vista.manejar(&tecla(codigo), ahora, 5),
                AccionFin::Nada,
                "{codigo:?}"
            );
        }
        vista.manejar(&tecla(KeyCode::Down), ahora, 5);
        assert_eq!(vista.cursor, 1, "las flechas valen");
        assert_eq!(
            vista.manejar(&tecla(KeyCode::Enter), ahora, 5),
            AccionFin::Nada
        );
        let despues = ahora + GUARDA_AL_SALIR;
        assert!(matches!(
            vista.manejar(&tecla(KeyCode::Enter), despues, 5),
            AccionFin::Abrir { .. }
        ));
        for codigo in [KeyCode::Esc, KeyCode::Char('q')] {
            assert_eq!(
                vista.manejar(&tecla(codigo), despues, 5),
                AccionFin::Cerrar,
                "{codigo:?}"
            );
        }
    }

    #[test]
    fn unir_sustituye_el_host_que_vuelve_y_el_cursor_lo_sigue() {
        let web = host(1, "web-01", Comprobacion::SinCambios);
        let db = host(
            2,
            "db-01",
            Comprobacion::SinComprobar { motivo: "x".into() },
        );
        let mut vista = VistaFin::nueva(resumen(vec![web, db], 1));
        vista.cursor = 1;
        vista.reintentando.insert(2, Instant::now());
        let mut comprobado = host(2, "db-01", Comprobacion::ConCambios);
        comprobado.cambios = vec![cambio(ClaseCambio::Borrado, "/etc/cron.d/x")];
        let mut otro = resumen(vec![comprobado], 9);
        otro.agentes = vec!["cli".into()];
        otro.hasta_epoca += 600;
        let (desde, hasta) = (otro.desde_epoca, otro.hasta_epoca);
        vista.unir(otro);
        assert_eq!(
            (vista.resumen.desde_epoca, vista.resumen.hasta_epoca),
            (desde, hasta),
            "las horas cubren los dos"
        );
        assert_eq!(vista.resumen.hosts.len(), 2);
        assert_eq!(
            vista.resumen.hosts[1].comprobacion,
            Comprobacion::ConCambios
        );
        assert!(vista.reintentando.is_empty());
        assert_eq!(vista.resumen.generado_epoca, 9);
        assert_eq!(vista.resumen.agentes, ["claude", "cli"]);
        assert_eq!(vista.host_actual().map(|host| host.host_id), Some(2));
        assert!(vista.en_rojo());
    }

    fn pendiente(modo_id: i64, hosts: &[(i64, &str)]) -> ResumenPendiente {
        let hosts = hosts
            .iter()
            .map(|(host_id, nombre)| host(*host_id, nombre, Comprobacion::SinCambios))
            .collect();
        let mut resumen = resumen(hosts, modo_id);
        resumen.modo_id = modo_id;
        ResumenPendiente {
            vista: VistaFin::nueva(resumen),
            fuera_de: None,
            vistos_en_panel: HashSet::new(),
        }
    }

    fn sin_ver(pendiente: &ResumenPendiente) -> Vec<i64> {
        pendiente.hosts_sin_ver().map(|host| host.host_id).collect()
    }

    /// Decisión 2 del orquestador (Sprint 3): lo visto en el panel de agentes
    /// de la pestaña cuenta como visto; uno con todos sus hosts vistos se
    /// olvida (sigue en REGISTRO) y no vuelve a salir.
    #[test]
    fn lo_visto_en_el_panel_se_apunta_y_un_resumen_visto_entero_se_olvida() {
        let mut resumenes = ResumenesLibres::default();
        resumenes.guardar(pendiente(7, &[(1, "web-01"), (2, "db-01")]), false);
        resumenes.guardar(pendiente(8, &[(1, "web-01")]), false);
        resumenes.guardar(pendiente(9, &[(3, "app-01")]), false);
        assert!(!resumenes.pendientes[0].visto_entero_en_panel());
        resumenes.marcar_vistos_en_panel(1);
        // El 8 solo tenía web-01: se olvida. El 7 sigue, con db-01 sin ver; el
        // 9 no lleva web-01 y no apunta nada.
        let modos: Vec<i64> = resumenes
            .pendientes
            .iter()
            .map(|pendiente| pendiente.vista.resumen.modo_id)
            .collect();
        assert_eq!(modos, vec![7, 9]);
        assert_eq!(sin_ver(&resumenes.pendientes[0]), vec![2]);
        assert!(resumenes.pendientes[1].vistos_en_panel.is_empty());
        // Lo que vuelve a llegar de web-01 es nuevo: deja de estar visto.
        resumenes.olvidar_lo_visto_de(7, &HashSet::from([1]));
        assert_eq!(sin_ver(&resumenes.pendientes[0]), vec![1, 2]);
        resumenes.marcar_vistos_en_panel(1);
        resumenes.marcar_vistos_en_panel(2);
        assert_eq!(resumenes.pendientes.len(), 1);
        assert_eq!(resumenes.pendientes[0].vista.resumen.modo_id, 9);
        // Uno sin hosts no cuenta como visto entero.
        let vacio = pendiente(10, &[]);
        assert!(!vacio.visto_entero_en_panel());
    }

    /// C-3 de la revisión de cierre de la 18b: al cerrar el panel solo se
    /// apunta como visto el host en los resúmenes que el panel pintó enteros
    /// (por modo y hora de armado); los demás siguen esperando con ese host
    /// sin ver.
    #[test]
    fn al_cerrar_el_panel_solo_cuenta_lo_que_se_pinto_entero() {
        let mut resumenes = ResumenesLibres::default();
        resumenes.guardar(pendiente(7, &[(1, "web-01")]), false);
        resumenes.guardar(pendiente(8, &[(1, "web-01"), (2, "db-01")]), false);
        let generado_8 = resumenes.pendientes[1].vista.resumen.generado_epoca;
        // Nada pintado: nada visto, nada se olvida.
        resumenes.marcar_vistos_en_panel_si(1, |_, _| false);
        assert_eq!(resumenes.pendientes.len(), 2);
        assert!(resumenes
            .pendientes
            .iter()
            .all(|pendiente| pendiente.vistos_en_panel.is_empty()));
        // Solo el 8, y con su hora de armado: el 7 sigue entero sin ver.
        resumenes
            .marcar_vistos_en_panel_si(1, |modo, generado| modo == 8 && generado == generado_8);
        let modos: Vec<i64> = resumenes
            .pendientes
            .iter()
            .map(|pendiente| pendiente.vista.resumen.modo_id)
            .collect();
        assert_eq!(modos, vec![7, 8]);
        assert!(resumenes.pendientes[0].vistos_en_panel.is_empty());
        assert_eq!(sin_ver(&resumenes.pendientes[1]), vec![2]);
        // Otra hora de armado (se le unió otro resumen) no cuenta.
        resumenes
            .marcar_vistos_en_panel_si(2, |modo, generado| modo == 8 && generado == generado_8 + 1);
        assert_eq!(sin_ver(&resumenes.pendientes[1]), vec![2]);
    }

    /// Lo visto en el panel viaja con el resumen mientras se enseña como
    /// diálogo: si vuelve a la espera lo conserva, y lo que llega de nuevo de
    /// un host (`unir`) deja de estar visto.
    #[test]
    fn lo_visto_en_el_panel_se_conserva_al_volver_a_la_espera() {
        let mut espera = pendiente(7, &[(1, "web-01"), (2, "db-01")]);
        espera.vistos_en_panel.insert(1);
        let mut vista = espera.vista;
        vista.vistos_en_panel = espera.vistos_en_panel;
        let vuelta = vista.clone().a_la_espera(Some(Vista::Archivos));
        assert_eq!(vuelta.fuera_de, Some(Vista::Archivos));
        assert_eq!(sin_ver(&vuelta), vec![2]);
        let mut otro = resumen(vec![host(1, "web-01", Comprobacion::ConCambios)], 99);
        otro.modo_id = 7;
        vista.unir(otro);
        let vuelta = vista.a_la_espera(None);
        assert_eq!(sin_ver(&vuelta), vec![1, 2]);
    }

    #[test]
    fn un_resumen_ya_visto_no_se_repite_y_los_que_esperan_tienen_tope() {
        let mut resumenes = ResumenesLibres::default();
        assert!(!resumenes.ya_visto(1, 10));
        assert!(resumenes.ya_visto(1, 10));
        assert!(!resumenes.ya_visto(1, 11));
        for n in 0..(TOPE_VISTOS as i64 + 5) {
            resumenes.ya_visto(2, n);
        }
        assert!(resumenes.vistos.len() <= TOPE_VISTOS);
        for n in 0..(TOPE_PENDIENTES + 3) {
            resumenes.guardar(
                ResumenPendiente {
                    vista: VistaFin::nueva(resumen(Vec::new(), n as i64)),
                    fuera_de: None,
                    vistos_en_panel: HashSet::new(),
                },
                false,
            );
        }
        assert_eq!(resumenes.pendientes.len(), TOPE_PENDIENTES);
        // Se olvidaron los más viejos.
        assert_eq!(resumenes.pendientes[0].vista.resumen.generado_epoca, 3);
    }
}
