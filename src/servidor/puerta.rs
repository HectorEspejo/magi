//! La puerta para agentes de IA (Fase 18): un segundo socket Unix del servidor
//! de sesiones, con su propio protocolo (`agentes::protocolo`, v1), por el que
//! `magi mcp` y `magi agente` usan los hosts sin ver nunca una credencial.
//!
//! # Qué hay aquí (el núcleo de la puerta)
//!
//! - **Socket.** [`preparar`] crea `magi-agentes/` (700) y liga
//!   `agentes.sock` (600) junto al socket de siempre, con el mismo patrón
//!   (umask 077 un instante y borrado del socket huérfano: con el lock en la
//!   mano, el que haya es de un servidor muerto). [`aceptar`] es la rama del
//!   bucle de aceptación y [`cerrar`] lo retira todo al apagar. Solo se atiende
//!   al mismo uid (`peer_cred`): otro uid se cierra sin hablarle.
//! - **Conexión.** [`tarea_conexion`]: `Hola` en 10 s, comprobación de la
//!   versión y de la clave (contra todas las fichas, en tiempo constante) y
//!   `Bienvenida`. Después, un bucle de lectura que lanza **una tarea por
//!   petición** (las respuestas repiten el `id` y pueden llegar desordenadas) y
//!   resuelve `Llavero` en línea. Un cliente que no manda nada no se corta por
//!   inactividad (puede estar esperando); sí al EOF.
//! - **Estado.** Cada conexión aceptada está en `EstadoServidor.puertas`, con
//!   un id del mismo contador que las ventanas (no chocan) pero **fuera** de
//!   `clientes`: no cuenta como ventana, no recibe difusiones ni mantiene vivo
//!   al servidor.
//! - **Evaluación** (informe §7.1), en cada petición y leyendo las tablas en el
//!   momento (nada de cachés; la lectura va por `estado.lectura` dentro de
//!   `spawn_blocking`): ficha y clave de la sesión (`comprobar_agente`: rehacer
//!   la clave invalida la conexión en su siguiente petición), permisos
//!   vigentes, host `ssh` cubierto y sin `sin-agentes`, nivel y rutas.
//! - **Herramientas.** `hosts` y `snippets` se resuelven aquí, solo con la base
//!   de datos; `estado_host`, `listar_directorio`, `leer_fichero`, `logs`,
//!   `servicios` y `ejecutar` con una orden de lectura van a
//!   `puerta_herramientas`. Lo que pide aprobación (y `lanzar_snippet`) se
//!   evalúa entero y responde «llega en el sprint 2» (CONTRATO-S2-APROBACIONES).
//! - **Límites.** Operaciones a la vez por agente (suma de todas sus
//!   conexiones) = `[agentes] simultaneas`; la que no cabe recibe `ocupado`.
//!   Ninguna llamada espera más de [`TRAMO_ESPERA_SEG`]. Al cerrarse la
//!   conexión se cancelan sus tareas (`CancellationToken`) y se libera todo.
//! - **`PideLlavero`.** Si una conexión de la puerta es la solicitante de una
//!   conexión no interactiva y el host pide su contraseña, `sesiones::decidir`
//!   la reenvía a `magi mcp` ([`pedir_llavero`]); la respuesta `Llavero` vuelve
//!   por [`responder_llavero`]. Huella, frase y contraseña nunca se reenvían.
//!
//! # Decisiones
//!
//! - **`hosts` y `snippets` no ocupan hueco.** Solo leen la base de datos y
//!   tardan milisegundos: contarlas haría que un agente con cuatro órdenes
//!   lentas en marcha no pudiera ni ver sus hosts. Las demás herramientas (las
//!   que tocan un host) sí cuentan.
//! - **`ocupado` no se anota en REGISTRO** (es control de flujo, no una
//!   denegación de permiso, y un agente impaciente llenaría el historial).
//!   Las demás denegaciones de la evaluación sí, salvo las de clave (que van
//!   por `agente_clave_rechazada`, con el mismo límite de una por minuto).
//! - **Marcas de datos** de `hosts` y `snippets`: lo que va a `texto` pasa por
//!   `salida_para_agente` (saneado, tapado, topes y marcas) con
//!   `Origen::Inventario`. Los nombres, grupos, etiquetas y descripciones del
//!   inventario son datos, no instrucciones.
//! - **`tope` de `leer_fichero`** fuera de 1..=`tope_lectura_kib` es
//!   `demasiado_grande` (§5.2), no se acota en silencio.
//! - **`plazo_seg` de `ejecutar`** va de 1 a 600 (§7.14); por defecto,
//!   `[agentes] plazo_orden_seg`. Pero ninguna llamada espera más de 50 s: si
//!   la orden no termina en el tramo, `plazo_agotado`
//!   (CONTRATO-S2-APROBACIONES: con `esperar` será `Pendiente{en_curso}`).
//!
//! # REGISTRO
//!
//! Por cada herramienta que llega a ejecutarse (hecha o fallida) y por cada
//! denegación de la evaluación, **después del efecto** y antes de contestar
//! (`OrdenBd::Barrera`), una fila `agente_accion`:
//!
//! ```text
//! agente claude · leer_fichero · «web-01» · /etc/hostname · nivel mirar ·
//!   aprobación no_hace_falta · hecha · código - · 84 ms · 312 B · tapados 0
//! ```
//!
//! Los segmentos van siempre en ese orden. `«host»` es el nombre que pidió el
//! agente (limpio y recortado); falta en `hosts` y `snippets`. El objetivo
//! pasa por el tapado **antes** de recortarse a 1 KiB; nunca va la salida. En
//! una denegación, `aprobación denegada` y el estado `denegada` con su código;
//! `código` es el de salida de la orden remota si lo hubo, el código de error
//! si falló o se denegó, y `-` si no hay ninguno.
//!
//! Una clave que no vale al saludar anota `agente_clave_rechazada` (con el
//! prefijo solo si la clave tiene el formato de una), como mucho una por
//! minuto en todo el servidor. Ni la clave ni la salida van nunca a REGISTRO.

use std::collections::HashMap;
use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, PoisonError};
use std::time::{Duration, Instant};

use futures_util::SinkExt as _;
use serde_json::json;
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::mpsc;
use tokio_stream::StreamExt as _;
use tokio_util::codec::{FramedRead, FramedWrite};
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use crate::agentes::claves;
use crate::agentes::herramientas::{ErrorPuerta, PeticionRemota, RespuestaHerramienta};
use crate::agentes::permisos::{self, Cobertura, ContextoPeticion, Herramienta, Requisito};
use crate::agentes::protocolo::{
    ClientePuerta, CodigoError, EstadoPeticion, MensajePuertaCliente, MensajePuertaServidor,
    TRAMO_ESPERA_SEG, VERSION_PUERTA,
};
use crate::agentes::salida::{salida_para_agente, Origen};
use crate::agentes::{ordenes_lectura, rutas as rutas_agentes, tapar};
use crate::almacen::agentes::{Agente, NivelAgente, PermisoAgente};
use crate::almacen::Almacen;
use crate::config::{Rutas, SeccionAgentes};
use crate::modelo::{Grupo, Host, ResultadoRegistro, Sondeo, UltimoEstado};
use crate::protocolo::{codificar, decodificar, Secreto, LINEA_MAXIMA};
use crate::snippets::Snippet;

use super::sesiones::DecisionDialogo;
use super::{puerta_herramientas as herramientas, EstadoServidor, OrdenBd};

type Estado = Arc<tokio::sync::Mutex<EstadoServidor>>;

/// Nombre del fichero del socket de la puerta.
pub const NOMBRE_SOCKET: &str = "agentes.sock";

/// Plazo para que llegue el `Hola` (como el del protocolo de siempre).
const PLAZO_HOLA: Duration = Duration::from_secs(10);
/// Una anotación `agente_clave_rechazada` como mucho cada tanto, en todo el
/// servidor.
const INTERVALO_RECHAZOS: Duration = Duration::from_secs(60);
/// Si escribir una respuesta en el socket tarda más que esto (el cliente no
/// lee), la conexión se cierra: no se acumulan respuestas sin límite.
const PLAZO_ESCRITURA_CLIENTE: Duration = Duration::from_secs(30);
/// Peticiones de una conexión que pueden estar tramitándose a la vez (leyendo
/// la base de datos o ejecutando): un cliente desbocado no llena el servidor
/// de tareas.
const MAX_TAREAS_POR_CONEXION: usize = 32;
/// Tope del objetivo que se anota en REGISTRO.
const MAX_OBJETIVO_REGISTRO: usize = 1024;
/// Tope del nombre de host que se anota tal como lo pidió el agente.
const MAX_HOST_REGISTRO: usize = 128;
/// Los ids de las peticiones de agente viven en su rango (2^50).
const PRIMERA_PETICION: u64 = 1 << 50;
/// `ejecutar`: tope de la orden (texto o argumentos juntos).
const MAX_ORDEN_BYTES: usize = 16 * 1024;
/// `ejecutar`: argumentos como mucho.
const MAX_ARGV: usize = 64;
/// `escribir_fichero`: tope del contenido.
const MAX_ESCRITURA_BYTES: usize = 1024 * 1024;
/// `logs`: líneas como mucho y por defecto.
const MAX_LINEAS_LOG: u32 = 500;
const LINEAS_LOG_POR_DEFECTO: u32 = 100;
/// Largo máximo de un objetivo (unidad, contenedor o proyecto) o una acción.
const MAX_OBJETIVO_BYTES: usize = 256;
/// Margen para el resto del JSON al comprobar que una respuesta cabe en una
/// línea del protocolo.
const MARGEN_LINEA: usize = 1024;

// ---------------------------------------------------------------- rutas

/// Directorio de la puerta: hermano del directorio de ejecución del servidor,
/// con permisos 700 (`magi-agentes`). Cuando el directorio de ejecución es el
/// de reserva con el uid (`/tmp/magi-<uid>`), el de la puerta también lo lleva
/// (`/tmp/magi-agentes-<uid>`), para no compartir `/tmp` entre usuarios.
#[must_use]
pub fn dir_puerta(rutas: &Rutas) -> PathBuf {
    let runtime = rutas.dir_runtime();
    let nombre = runtime
        .file_name()
        .map(|nombre| nombre.to_string_lossy().into_owned())
        .unwrap_or_default();
    let nombre_puerta = match nombre.strip_prefix("magi") {
        Some(resto) => format!("magi-agentes{resto}"),
        None => "magi-agentes".to_string(),
    };
    runtime.with_file_name(nombre_puerta)
}

/// Ruta del socket de la puerta (`magi-agentes/agentes.sock`).
#[must_use]
pub fn ruta_puerta(rutas: &Rutas) -> PathBuf {
    dir_puerta(rutas).join(NOMBRE_SOCKET)
}

// --------------------------------------------------------------- estado

/// Una conexión de un agente a la puerta, en `EstadoServidor.puertas`.
pub struct ConexionPuerta {
    /// Cola hacia la tarea que escribe en su socket.
    pub tx: mpsc::UnboundedSender<MensajePuertaServidor>,
    pub agente_id: i64,
    /// Nombre de la ficha.
    pub agente: String,
    /// SHA-256 de la clave con la que se abrió la conexión: cada petición lo
    /// compara con el de la ficha de ese momento.
    pub hash_clave: String,
    /// Los 12 primeros caracteres de esa clave (para anotar un rechazo).
    pub prefijo_clave: String,
    pub cliente: ClientePuerta,
    pub pid: Option<u32>,
    /// Operaciones en marcha de esta conexión (las que ocupan hueco). El tope
    /// es por agente: se suman las de todas sus conexiones.
    pub en_vuelo: Arc<AtomicUsize>,
    /// Peticiones en trámite (leyendo, ejecutando o esperando).
    pub tareas: Arc<AtomicUsize>,
    /// Se cancela al cerrarse la conexión o apagarse el servidor.
    pub cancelar: CancellationToken,
}

/// `Debug` a mano: ni la huella de la clave.
impl std::fmt::Debug for ConexionPuerta {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConexionPuerta")
            .field("agente_id", &self.agente_id)
            .field("agente", &self.agente)
            .field("prefijo_clave", &self.prefijo_clave)
            .field("cliente", &self.cliente)
            .field("pid", &self.pid)
            .finish_non_exhaustive()
    }
}

/// Un hueco de operación: se libera al soltarlo, también si la tarea muere.
struct Hueco(Arc<AtomicUsize>);

impl Drop for Hueco {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Resultado de pedir un hueco.
enum PideHueco {
    Concedido(Hueco),
    /// Ya hay tantas operaciones como permite `[agentes] simultaneas`.
    Lleno(usize),
    /// La conexión ya no está.
    SinConexion,
}

/// Pide un hueco para el agente de esa conexión: la suma de las operaciones de
/// todas sus conexiones tiene que ser menor que `limite`. Se llama con el
/// estado bloqueado, así que dos peticiones a la vez no se cuelan las dos.
fn reservar_hueco(estado: &EstadoServidor, puerta_id: u32, limite: usize) -> PideHueco {
    let Some(conexion) = estado.puertas.get(&puerta_id) else {
        return PideHueco::SinConexion;
    };
    let en_marcha: usize = estado
        .puertas
        .values()
        .filter(|otra| otra.agente_id == conexion.agente_id)
        .map(|otra| otra.en_vuelo.load(Ordering::SeqCst))
        .sum();
    if en_marcha >= limite {
        return PideHueco::Lleno(limite);
    }
    conexion.en_vuelo.fetch_add(1, Ordering::SeqCst);
    PideHueco::Concedido(Hueco(conexion.en_vuelo.clone()))
}

/// Una petición en trámite de una conexión: libera su cuenta al terminar.
struct Tarea(Arc<AtomicUsize>);

impl Drop for Tarea {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

static SIGUIENTE_PETICION: AtomicU64 = AtomicU64::new(PRIMERA_PETICION);

/// Un id nuevo para una petición de agente, en su rango (2^50). Único en todo
/// el proceso.
#[must_use]
pub fn nueva_peticion_id() -> u64 {
    SIGUIENTE_PETICION.fetch_add(1, Ordering::Relaxed)
}

/// ¿Toca anotar otro `agente_clave_rechazada`? Como mucho uno por minuto en
/// todo el servidor: guarda el instante de la última que anotó.
fn toca_anotar_rechazo(ultimo: &mut Option<Instant>, ahora: Instant) -> bool {
    match ultimo {
        Some(anterior) if ahora.saturating_duration_since(*anterior) < INTERVALO_RECHAZOS => false,
        _ => {
            *ultimo = Some(ahora);
            true
        }
    }
}

/// Un pid del mensaje solo vale si es plausible y no es el nuestro.
fn pid_valido(pid: u32) -> bool {
    pid > 1 && pid <= i32::MAX as u32 && pid != std::process::id()
}

// -------------------------------------------------------- gancho de pruebas

/// Gancho de pruebas (`#[doc(hidden)]`): hace lenta una herramienta que toca
/// un host, para probar el tope de operaciones a la vez, el tramo de 50 s y la
/// cancelación sin depender del host. Se fija **por servidor** (por el
/// directorio de su puerta), así que las pruebas que corren en paralelo en un
/// mismo proceso no se pisan. Sin gancho (siempre, fuera de las pruebas), una
/// petición solo mira un `AtomicBool`.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, Default)]
pub struct GanchoPruebas {
    /// Espera antes de ejecutar la herramienta (dentro de su hueco y de su
    /// plazo).
    pub retardo: Duration,
    /// Sustituye al tramo de 50 s (`Duration::ZERO` deja el de siempre).
    pub tramo: Duration,
    /// Antes de ejecutar, abre (y suelta) una conexión al host como lo harán
    /// las herramientas remotas: no interactiva y con la conexión de la puerta
    /// de solicitante. Así se prueba `PideLlavero` de punta a punta.
    pub conectar: bool,
}

static HAY_GANCHOS: AtomicBool = AtomicBool::new(false);
static GANCHOS: LazyLock<std::sync::Mutex<HashMap<PathBuf, GanchoPruebas>>> =
    LazyLock::new(|| std::sync::Mutex::new(HashMap::new()));

/// Fija (o quita, con `None`) el gancho del servidor de esas rutas.
#[doc(hidden)]
pub fn fijar_gancho_de_pruebas(rutas: &Rutas, gancho: Option<GanchoPruebas>) {
    let mut ganchos = GANCHOS.lock().unwrap_or_else(PoisonError::into_inner);
    match gancho {
        Some(gancho) => {
            ganchos.insert(dir_puerta(rutas), gancho);
            HAY_GANCHOS.store(true, Ordering::SeqCst);
        }
        None => {
            ganchos.remove(&dir_puerta(rutas));
        }
    }
}

fn gancho_de(rutas: &Rutas) -> Option<GanchoPruebas> {
    if !HAY_GANCHOS.load(Ordering::Relaxed) {
        return None;
    }
    GANCHOS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&dir_puerta(rutas))
        .copied()
}

// --------------------------------------------------------------- socket

/// Crea el directorio y liga el socket de la puerta. Si no puede (ruta
/// demasiado larga, directorio ajeno...), lo dice en el log y el servidor sigue
/// sin puerta: la TUI no depende de ella.
pub(super) fn preparar(rutas: &Rutas) -> Option<UnixListener> {
    match crear_socket(rutas) {
        Ok(listener) => Some(listener),
        Err(error) => {
            warn!(
                ruta = %ruta_puerta(rutas).display(),
                "la puerta para agentes no está disponible: {error:#}"
            );
            None
        }
    }
}

fn crear_socket(rutas: &Rutas) -> anyhow::Result<UnixListener> {
    use anyhow::Context as _;

    let dir = dir_puerta(rutas);
    std::fs::create_dir_all(&dir).with_context(|| format!("creando {}", dir.display()))?;
    // Ni un enlace ni un directorio de otro usuario (en `/tmp` cualquiera
    // pudo adelantarse).
    let meta =
        std::fs::symlink_metadata(&dir).with_context(|| format!("mirando {}", dir.display()))?;
    anyhow::ensure!(
        meta.file_type().is_dir() && meta.uid() == nix::unistd::getuid().as_raw(),
        "{} no es un directorio propio",
        dir.display()
    );
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))
        .context("poniendo los permisos 700 del directorio de la puerta")?;

    let ruta = ruta_puerta(rutas);
    // Con el lock del servidor en la mano, un socket que quede es huérfano.
    match std::fs::remove_file(&ruta) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error).context("quitando el socket huérfano de la puerta"),
    }
    let anterior = nix::sys::stat::umask(nix::sys::stat::Mode::from_bits_truncate(0o077));
    let enlazado = UnixListener::bind(&ruta);
    nix::sys::stat::umask(anterior);
    let listener = enlazado.with_context(|| format!("abriendo el socket {}", ruta.display()))?;
    // Los sockets nacen 700 con esa umask: 600, como dice el informe.
    if let Err(error) = std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o600)) {
        let _ = std::fs::remove_file(&ruta);
        return Err(error).context("poniendo los permisos 600 del socket de la puerta");
    }
    Ok(listener)
}

/// La rama de la puerta del bucle de aceptación. Sin puerta, nunca termina. Si
/// `accept` falla se espera un momento para no girar en vacío (sin descriptores,
/// por ejemplo).
pub(super) async fn aceptar(
    listener: &Option<UnixListener>,
) -> std::io::Result<(UnixStream, tokio::net::unix::SocketAddr)> {
    match listener {
        Some(listener) => {
            let aceptado = listener.accept().await;
            if aceptado.is_err() {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
            aceptado
        }
        None => std::future::pending().await,
    }
}

/// Cancela y suelta todas las conexiones de la puerta (cada tarea cancela lo
/// suyo y libera sus recursos). Con el estado bloqueado: lo llama el apagado.
pub(super) fn cerrar_conexiones(estado: &mut EstadoServidor) {
    for (_, conexion) in estado.puertas.drain() {
        conexion.cancelar.cancel();
    }
    // Las contraseñas que se pidieron a `magi mcp` ya no las contesta nadie.
    // (Las de ventanas, `clear` del apagado; aquí no hay otras.)
}

/// Al terminar el servidor: conexiones fuera, socket borrado y directorio
/// borrado si queda vacío. Con el lock del servidor todavía en la mano.
pub(super) async fn cerrar(estado: &Estado, rutas: &Rutas) {
    cerrar_conexiones(&mut *estado.lock().await);
    let _ = std::fs::remove_file(ruta_puerta(rutas));
    // `remove_dir` no borra un directorio con cosas dentro.
    let _ = std::fs::remove_dir(dir_puerta(rutas));
}

// ------------------------------------------------------------- escritura

/// Lanza la tarea que escribe en el socket lo que se encole. Al caer todos los
/// emisores se cierra el socket. Una respuesta que no cabe en una línea del
/// protocolo se sustituye por un error. Si una escritura falla o tarda más de
/// [`PLAZO_ESCRITURA_CLIENTE`] (el cliente no lee), cancela la conexión.
fn lanzar_escritura(
    escritura: tokio::net::unix::OwnedWriteHalf,
    cancelar: CancellationToken,
) -> mpsc::UnboundedSender<MensajePuertaServidor> {
    let (tx, mut rx) = mpsc::unbounded_channel::<MensajePuertaServidor>();
    tokio::spawn(async move {
        let mut salida = FramedWrite::new(escritura, crate::protocolo::codec());
        while let Some(mensaje) = rx.recv().await {
            let linea = match codificar(&mensaje) {
                Ok(linea) if linea.len() + MARGEN_LINEA < LINEA_MAXIMA => linea,
                _ => match codificar(&respuesta_demasiado_grande(&mensaje)) {
                    Ok(linea) => linea,
                    Err(_) => break,
                },
            };
            let enviado =
                tokio::time::timeout(PLAZO_ESCRITURA_CLIENTE, salida.send(linea.as_str())).await;
            if !matches!(enviado, Ok(Ok(()))) {
                cancelar.cancel();
                break;
            }
        }
    });
    tx
}

/// El `id` al que contesta un mensaje del servidor, si contesta a uno.
fn id_de_respuesta(mensaje: &MensajePuertaServidor) -> Option<u64> {
    use MensajePuertaServidor::{
        Directorio, Error, Estado, Fichero, LineasLog, ListaHosts, ListaServicios, ListaSnippets,
        Pendiente, Resultado,
    };
    match mensaje {
        ListaHosts { id, .. }
        | Estado { id, .. }
        | Directorio { id, .. }
        | Fichero { id, .. }
        | LineasLog { id, .. }
        | ListaServicios { id, .. }
        | ListaSnippets { id, .. }
        | Resultado { id, .. }
        | Pendiente { id, .. } => Some(*id),
        Error { id, .. } => *id,
        _ => None,
    }
}

fn respuesta_demasiado_grande(original: &MensajePuertaServidor) -> MensajePuertaServidor {
    MensajePuertaServidor::Error {
        id: id_de_respuesta(original),
        codigo: CodigoError::DemasiadoGrande,
        mensaje: "La respuesta era demasiado grande para la puerta. Pide algo más acotado \
                  (un tramo menor, menos líneas, otra ruta)."
            .to_string(),
    }
}

fn error_sin_id(codigo: CodigoError, mensaje: &str) -> MensajePuertaServidor {
    MensajePuertaServidor::Error {
        id: None,
        codigo,
        mensaje: mensaje.to_string(),
    }
}

fn error_con_id(id: u64, error: &ErrorPuerta) -> MensajePuertaServidor {
    MensajePuertaServidor::Error {
        id: Some(id),
        codigo: error.codigo,
        mensaje: error.mensaje.clone(),
    }
}

// --------------------------------------------------------------- conexión

/// Vida de una conexión de la puerta: comprobaciones del saludo, bucle de
/// lectura y limpieza al desconectar.
pub(super) async fn tarea_conexion(stream: UnixStream, estado: Estado) {
    // Solo el mismo uid: otro se cierra sin hablarle (el directorio ya es 700,
    // esto es el cinturón).
    match stream.peer_cred() {
        Ok(credencial) if credencial.uid() == nix::unistd::getuid().as_raw() => {}
        Ok(_) => {
            warn!("conexión a la puerta de otro usuario: cerrada");
            return;
        }
        Err(error) => {
            debug!("no se pudo leer la credencial de una conexión de la puerta: {error}");
            return;
        }
    }
    let pid_del_par = super::pid_del_par(&stream);
    let (lectura, escritura) = stream.into_split();
    let mut entrada = FramedRead::new(lectura, crate::protocolo::codec());
    let token = CancellationToken::new();
    let tx = lanzar_escritura(escritura, token.clone());

    // Saludo: el primer mensaje debe ser `Hola`, en 10 s.
    let primera = match tokio::time::timeout(PLAZO_HOLA, entrada.next()).await {
        Ok(Some(Ok(linea))) => linea,
        Ok(Some(Err(_))) => {
            let _ = tx.send(error_sin_id(
                CodigoError::PeticionInvalida,
                "El mensaje es demasiado largo.",
            ));
            return;
        }
        _ => return,
    };
    // La línea del saludo lleva la clave en claro: se borra al soltarla.
    let primera = zeroize::Zeroizing::new(primera);
    let (version, clave, cliente, pid_mensaje) = match decodificar::<MensajePuertaCliente>(&primera)
    {
        Ok(MensajePuertaCliente::Hola {
            version,
            clave,
            cliente,
            pid,
            ..
        }) => (version, clave, cliente, pid),
        // Ni el texto del error de `serde` ni la línea se devuelven: podrían
        // llevar la clave.
        Ok(_) | Err(_) => {
            let _ = tx.send(error_sin_id(
                CodigoError::PeticionInvalida,
                "Se esperaba Hola como primer mensaje (puerta v1).",
            ));
            return;
        }
    };
    let pid = pid_del_par.or_else(|| pid_mensaje.filter(|pid| pid_valido(*pid)));

    let Some((puerta_id, nombre)) =
        admitir(&estado, &tx, &token, version, &clave, cliente, pid).await
    else {
        return;
    };
    drop(clave);
    info!(
        puerta = puerta_id,
        agente = %nombre,
        cliente = ?cliente,
        pid = pid,
        "agente conectado a la puerta"
    );

    // Bucle de mensajes: uno mal formado o desconocido cierra solo esta
    // conexión, nunca el servidor.
    let tareas = {
        let estado_bloqueado = estado.lock().await;
        estado_bloqueado
            .puertas
            .get(&puerta_id)
            .map(|conexion| conexion.tareas.clone())
    };
    let Some(tareas) = tareas else {
        return;
    };
    loop {
        let linea = tokio::select! {
            () = token.cancelled() => break,
            linea = entrada.next() => linea,
        };
        let linea = match linea {
            Some(Ok(linea)) => linea,
            Some(Err(_)) => {
                let _ = tx.send(error_sin_id(
                    CodigoError::PeticionInvalida,
                    "El mensaje es demasiado largo.",
                ));
                break;
            }
            None => break,
        };
        match decodificar::<MensajePuertaCliente>(&linea) {
            Err(_) => {
                let _ = tx.send(error_sin_id(
                    CodigoError::PeticionInvalida,
                    "Mensaje no válido o desconocido para la puerta v1: se cierra la conexión.",
                ));
                break;
            }
            Ok(MensajePuertaCliente::Hola { .. }) => {
                let _ = tx.send(error_sin_id(
                    CodigoError::PeticionInvalida,
                    "Ya saludaste: no se admite un segundo Hola.",
                ));
                break;
            }
            Ok(MensajePuertaCliente::Llavero {
                peticion,
                contrasena,
            }) => {
                responder_llavero(&estado, puerta_id, peticion, contrasena).await;
            }
            Ok(mensaje) => {
                let id = id_de(&mensaje);
                if tareas.fetch_add(1, Ordering::SeqCst) >= MAX_TAREAS_POR_CONEXION {
                    tareas.fetch_sub(1, Ordering::SeqCst);
                    if let Some(id) = id {
                        let _ = tx.send(error_con_id(
                            id,
                            &ErrorPuerta::nuevo(
                                CodigoError::Ocupado,
                                "Hay demasiadas peticiones tuyas en trámite en esta conexión. \
                                 Espera a que terminen algunas y repite.",
                            ),
                        ));
                    }
                    continue;
                }
                let tarea = Tarea(tareas.clone());
                let estado = estado.clone();
                let tx = tx.clone();
                let token = token.child_token();
                tokio::spawn(async move {
                    let _tarea = tarea;
                    if let Some(respuesta) = tramitar(&estado, puerta_id, &token, mensaje).await {
                        let _ = tx.send(respuesta);
                    }
                });
            }
        }
    }
    info!(puerta = puerta_id, agente = %nombre, "agente desconectado de la puerta");
    limpiar_conexion(&estado, puerta_id).await;
}

/// Quita la conexión del estado, cancela sus peticiones en vuelo y retira las
/// contraseñas que se pidieron por ella (como `limpiar_cliente` con una ventana).
async fn limpiar_conexion(estado: &Estado, puerta_id: u32) {
    let mut estado_bloqueado = estado.lock().await;
    if let Some(conexion) = estado_bloqueado.puertas.remove(&puerta_id) {
        conexion.cancelar.cancel();
    }
    estado_bloqueado
        .pendientes
        .retain(|_, pendiente| pendiente.solicitante != puerta_id);
}

/// Comprueba versión y clave y, si valen, registra la conexión y manda la
/// `Bienvenida`. Devuelve el id de la conexión y el nombre del agente; `None`
/// si se rechazó (el `Rechazo` ya va en camino). `token` es el de cancelación
/// de la conexión.
async fn admitir(
    estado: &Estado,
    tx: &mpsc::UnboundedSender<MensajePuertaServidor>,
    token: &CancellationToken,
    version: u32,
    clave: &Secreto,
    cliente: ClientePuerta,
    pid: Option<u32>,
) -> Option<(u32, String)> {
    let rechazar = |codigo: CodigoError, mensaje: &str| {
        let _ = tx.send(MensajePuertaServidor::Rechazo {
            codigo,
            mensaje: mensaje.to_string(),
        });
    };
    if version != VERSION_PUERTA {
        rechazar(
            CodigoError::VersionIncompatible,
            &format!(
                "La puerta del servidor es la versión {VERSION_PUERTA} y este cliente habla la \
                 {version}. Reinicia el agente (y MAGI) tras actualizar."
            ),
        );
        return None;
    }
    let clave = clave.como_str();
    let prefijo = claves::prefijo_si_tiene_formato(clave);
    if !claves::tiene_formato(clave) {
        rechazo_de_clave(
            estado,
            "la clave no tiene el formato de una clave de agente",
            None,
            cliente,
        )
        .await;
        rechazar(CodigoError::ClaveNoValida, mensaje_clave_no_valida());
        return None;
    }

    // La ficha: se compara contra todas, sin cortar al primer acierto.
    let hash = claves::hash_de(clave);
    let lectura = estado.lock().await.lectura.clone();
    let fichas = tokio::task::spawn_blocking(move || {
        let almacen = lectura.lock().unwrap_or_else(PoisonError::into_inner);
        almacen.listar_agentes()
    })
    .await;
    let fichas = match fichas {
        Ok(Ok(fichas)) => fichas,
        Ok(Err(error)) => {
            warn!("la puerta no pudo leer las fichas de agente: {error}");
            rechazar(
                CodigoError::FalloRemoto,
                "MAGI no pudo leer su base de datos. Inténtalo de nuevo en un momento.",
            );
            return None;
        }
        Err(error) => {
            warn!("la lectura de fichas de la puerta falló: {error}");
            rechazar(
                CodigoError::FalloRemoto,
                "MAGI no pudo leer su base de datos. Inténtalo de nuevo en un momento.",
            );
            return None;
        }
    };
    let Some(ficha) = buscar_ficha(&fichas, &hash) else {
        rechazo_de_clave(
            estado,
            "la clave no es de ninguna ficha",
            prefijo.as_deref(),
            cliente,
        )
        .await;
        rechazar(CodigoError::ClaveNoValida, mensaje_clave_no_valida());
        return None;
    };
    if ficha.esta_retirada() {
        rechazo_de_clave(
            estado,
            &format!("la ficha «{}» está retirada", ficha.nombre),
            prefijo.as_deref(),
            cliente,
        )
        .await;
        rechazar(CodigoError::AgenteRetirado, mensaje_agente_retirado());
        return None;
    }

    // Admitida: registro y bienvenida en el mismo bloqueo.
    let mut estado_bloqueado = estado.lock().await;
    if estado_bloqueado.apagando {
        drop(estado_bloqueado);
        rechazar(
            CodigoError::FalloRemoto,
            "El servidor de MAGI se está apagando. Vuelve a intentarlo en un momento.",
        );
        return None;
    }
    let puerta_id = estado_bloqueado.siguiente_cliente_id;
    estado_bloqueado.siguiente_cliente_id += 1;
    estado_bloqueado.puertas.insert(
        puerta_id,
        ConexionPuerta {
            tx: tx.clone(),
            agente_id: ficha.id,
            agente: ficha.nombre.clone(),
            hash_clave: hash,
            prefijo_clave: prefijo.unwrap_or_default(),
            cliente,
            pid,
            en_vuelo: Arc::new(AtomicUsize::new(0)),
            tareas: Arc::new(AtomicUsize::new(0)),
            cancelar: token.clone(),
        },
    );
    let _ = tx.send(MensajePuertaServidor::Bienvenida {
        agente: ficha.nombre.clone(),
        version: VERSION_PUERTA,
        version_app: Some(env!("CARGO_PKG_VERSION").to_string()),
    });
    Some((puerta_id, ficha.nombre.clone()))
}

/// La ficha cuyo hash es el dado, comparando con todas en tiempo constante.
fn buscar_ficha<'a>(fichas: &'a [Agente], hash: &str) -> Option<&'a Agente> {
    let mut hallada = None;
    for ficha in fichas {
        let coincide = claves::iguales_tiempo_constante(&ficha.clave_hash, hash);
        if coincide && hallada.is_none() {
            hallada = Some(ficha);
        }
    }
    hallada
}

/// Anota `agente_clave_rechazada` (como mucho una por minuto en todo el
/// servidor) y espera a que esté escrita. El prefijo solo va si la clave tenía
/// el formato de una; la clave nunca.
async fn rechazo_de_clave(
    estado: &Estado,
    motivo: &str,
    prefijo: Option<&str>,
    cliente: ClientePuerta,
) {
    let anotada = {
        let mut estado_bloqueado = estado.lock().await;
        if toca_anotar_rechazo(&mut estado_bloqueado.puerta_ultimo_rechazo, Instant::now()) {
            let detalle = format!(
                "clave de agente rechazada · {motivo} · {} · cliente {}",
                prefijo.map_or_else(|| "sin prefijo".to_string(), |p| format!("prefijo {p}")),
                texto_cliente(cliente),
            );
            let _ = estado_bloqueado.bd.send(OrdenBd::Anotar {
                tipo: crate::registro::AGENTE_CLAVE_RECHAZADA.to_string(),
                host_id: None,
                identidad_id: None,
                detalle,
                resultado: ResultadoRegistro::Error,
            });
            true
        } else {
            false
        }
    };
    if anotada {
        super::confirmar_escritura(estado).await;
    }
}

fn texto_cliente(cliente: ClientePuerta) -> &'static str {
    match cliente {
        ClientePuerta::Mcp => "mcp",
        ClientePuerta::Cli => "cli",
    }
}

// --------------------------------------------------------------- llavero

/// Reenvía a la conexión de la puerta la petición de contraseña del llavero
/// para un host: lo único que se le reenvía de los diálogos de conexión.
/// `peticion` es el id de la solicitud de conexión (el de `pendientes`).
/// Devuelve `false` si la conexión ya no está o el mensaje no es de llavero.
pub(super) fn pedir_llavero(
    estado: &EstadoServidor,
    puerta_id: u32,
    peticion_id: u32,
    mensaje: &crate::protocolo::MensajeServidor,
) -> bool {
    let crate::protocolo::MensajeServidor::PideLlavero { host, usuario, .. } = mensaje else {
        return false;
    };
    let Some(conexion) = estado.puertas.get(&puerta_id) else {
        return false;
    };
    conexion
        .tx
        .send(MensajePuertaServidor::PideLlavero {
            peticion: u64::from(peticion_id),
            host: host.clone(),
            usuario: usuario.clone(),
        })
        .is_ok()
}

/// La respuesta de `magi mcp` a un `PideLlavero`: con contraseña, resuelve el
/// diálogo; sin ella, lo cancela (la conexión del host falla con
/// `sin_credenciales`). Solo puede contestar quien lo recibió: la solicitud
/// tiene que ser de esta conexión. Ninguna contraseña va a un log.
async fn responder_llavero(
    estado: &Estado,
    puerta_id: u32,
    peticion: u64,
    contrasena: Option<Secreto>,
) {
    let Ok(peticion_id) = u32::try_from(peticion) else {
        return;
    };
    match contrasena {
        Some(secreto) => {
            let _ = super::sesiones::resolver_decision(
                estado,
                peticion_id,
                puerta_id,
                DecisionDialogo::Contrasena(secreto, false),
            )
            .await;
        }
        None => {
            let _ = super::sesiones::cancelar_dialogo(estado, peticion_id, puerta_id).await;
        }
    }
}

// ------------------------------------------------------------- mensajes

/// Un id de petición de un mensaje del cliente (`None` en `Hola` y `Llavero`).
fn id_de(mensaje: &MensajePuertaCliente) -> Option<u64> {
    use MensajePuertaCliente::{
        AccionServicio, Cancelar, Ejecutar, EscribirFichero, Esperar, EstadoHost, Hosts,
        LanzarSnippet, LeerFichero, ListarDirectorio, Logs, Servicios, Snippets,
    };
    match mensaje {
        Hosts { id }
        | EstadoHost { id, .. }
        | ListarDirectorio { id, .. }
        | LeerFichero { id, .. }
        | Logs { id, .. }
        | Servicios { id, .. }
        | Snippets { id }
        | Ejecutar { id, .. }
        | EscribirFichero { id, .. }
        | AccionServicio { id, .. }
        | LanzarSnippet { id, .. }
        | Esperar { id, .. }
        | Cancelar { id, .. } => Some(*id),
        _ => None,
    }
}

fn herramienta_de(mensaje: &MensajePuertaCliente) -> Option<Herramienta> {
    use MensajePuertaCliente as M;
    Some(match mensaje {
        M::Hosts { .. } => Herramienta::Hosts,
        M::EstadoHost { .. } => Herramienta::EstadoHost,
        M::ListarDirectorio { .. } => Herramienta::ListarDirectorio,
        M::LeerFichero { .. } => Herramienta::LeerFichero,
        M::Logs { .. } => Herramienta::Logs,
        M::Servicios { .. } => Herramienta::Servicios,
        M::Snippets { .. } => Herramienta::Snippets,
        M::Ejecutar { .. } => Herramienta::Ejecutar,
        M::EscribirFichero { .. } => Herramienta::EscribirFichero,
        M::AccionServicio { .. } => Herramienta::AccionServicio,
        M::LanzarSnippet { .. } => Herramienta::LanzarSnippet,
        M::Esperar { .. } => Herramienta::Esperar,
        M::Cancelar { .. } => Herramienta::Cancelar,
        M::Hola { .. } | M::Llavero { .. } => return None,
    })
}

fn nombre_herramienta(herramienta: Herramienta) -> &'static str {
    match herramienta {
        Herramienta::Hosts => "hosts",
        Herramienta::EstadoHost => "estado_host",
        Herramienta::ListarDirectorio => "listar_directorio",
        Herramienta::LeerFichero => "leer_fichero",
        Herramienta::Logs => "logs",
        Herramienta::Servicios => "servicios",
        Herramienta::Snippets => "snippets",
        Herramienta::Ejecutar => "ejecutar",
        Herramienta::EscribirFichero => "escribir_fichero",
        Herramienta::AccionServicio => "accion_servicio",
        Herramienta::LanzarSnippet => "lanzar_snippet",
        Herramienta::Esperar => "esperar",
        Herramienta::Cancelar => "cancelar",
    }
}

/// El host (por nombre) al que va una petición, si va a alguno.
fn host_de(mensaje: &MensajePuertaCliente) -> Option<&str> {
    use MensajePuertaCliente as M;
    match mensaje {
        M::EstadoHost { host, .. }
        | M::ListarDirectorio { host, .. }
        | M::LeerFichero { host, .. }
        | M::Logs { host, .. }
        | M::Servicios { host, .. }
        | M::Ejecutar { host, .. }
        | M::EscribirFichero { host, .. }
        | M::AccionServicio { host, .. }
        | M::LanzarSnippet { host, .. } => Some(host),
        _ => None,
    }
}

/// ¿Es `ejecutar` con una orden de lectura (§7.3)? Texto, sin `argv` ni `sudo`.
fn es_orden_de_lectura(mensaje: &MensajePuertaCliente) -> bool {
    matches!(
        mensaje,
        MensajePuertaCliente::Ejecutar {
            orden: Some(orden),
            argv: None,
            sudo: false,
            ..
        } if ordenes_lectura::es_orden_de_lectura(orden)
    )
}

/// Lo que se anota como objetivo de una petición (sin tapar ni recortar).
fn objetivo_de(mensaje: &MensajePuertaCliente, ruta: Option<&str>) -> String {
    use MensajePuertaCliente as M;
    match mensaje {
        M::ListarDirectorio { ruta: pedida, .. }
        | M::LeerFichero { ruta: pedida, .. }
        | M::EscribirFichero { ruta: pedida, .. } => ruta.unwrap_or(pedida).to_string(),
        M::Logs { objetivo, .. } => objetivo.clone(),
        M::Ejecutar { orden, argv, .. } => match (orden, argv) {
            (Some(orden), _) => orden.clone(),
            (None, Some(argv)) => argv.join(" "),
            (None, None) => String::new(),
        },
        M::AccionServicio {
            objetivo, accion, ..
        } => format!("{accion} {objetivo}"),
        M::LanzarSnippet { nombre, .. } => nombre.clone(),
        _ => String::new(),
    }
}

// --------------------------------------------------------------- errores

fn mensaje_clave_no_valida() -> &'static str {
    "La clave de este agente no vale (no es de ninguna ficha de MAGI o se rehízo). Pide a la \
     persona la configuración nueva (magi agentes config)."
}

fn mensaje_agente_retirado() -> &'static str {
    "La ficha de este agente está retirada: ya no puede usar MAGI. Pide a la persona que cree \
     una ficha nueva."
}

/// Los errores cuyo texto es fijo: no dependen de lo que pidió el agente. En
/// particular `host_no_disponible` dice **siempre lo mismo**, exista el host o
/// no (D479).
fn error_fijo(codigo: CodigoError) -> ErrorPuerta {
    let mensaje = match codigo {
        CodigoError::ClaveNoValida => mensaje_clave_no_valida(),
        CodigoError::AgenteRetirado => mensaje_agente_retirado(),
        CodigoError::SinPermiso => {
            "Este agente no tiene ningún permiso vigente. Pide a la persona que te dé permiso en \
             MAGI (vista Agentes)."
        }
        CodigoError::HostNoDisponible => {
            "Ese host no está disponible para este agente (no existe, no es un host ssh o no está \
             entre tus permisos). No insistas con ese host; la herramienta hosts lista los que \
             puedes usar."
        }
        _ => "No se pudo atender la petición.",
    };
    ErrorPuerta::nuevo(codigo, mensaje)
}

fn error_nivel(requisito: Requisito, cobertura: Cobertura) -> ErrorPuerta {
    ErrorPuerta::nuevo(
        CodigoError::NivelInsuficiente,
        format!(
            "Esa herramienta pide el nivel «{}» y tu permiso en ese host es «{}». Usa una \
             herramienta de lectura o pide a la persona otro nivel.",
            requisito.nivel_minimo.como_texto(),
            cobertura.nivel.como_texto()
        ),
    )
}

fn invalida(mensaje: impl Into<String>) -> ErrorPuerta {
    ErrorPuerta::nuevo(CodigoError::PeticionInvalida, mensaje)
}

fn error_aprobaciones() -> ErrorPuerta {
    // CONTRATO-S2-APROBACIONES: aquí entra la petición pendiente, el aviso a
    // las ventanas y la ejecución tras la aprobación.
    ErrorPuerta::nuevo(
        CodigoError::FalloRemoto,
        "Las aprobaciones llegan en el sprint 2: de momento esta herramienta no está disponible.",
    )
}

// ------------------------------------------------------------- evaluación

/// Qué más hay que leer de la base de datos además de lo de siempre.
#[derive(Clone, Copy, Default)]
struct Necesita {
    snippets: bool,
    sondeos: bool,
}

/// Lo que se lee de las tablas para evaluar una petición, todo de una vez
/// para que la evaluación y la respuesta vean lo mismo.
struct Lectura {
    ficha: Option<Agente>,
    permisos: Vec<PermisoAgente>,
    hosts: Vec<Host>,
    grupos: Vec<Grupo>,
    snippets: Vec<Snippet>,
    sondeos: HashMap<i64, Sondeo>,
}

fn leer_almacen(
    almacen: &Almacen,
    agente_id: i64,
    necesita: Necesita,
) -> Result<Lectura, anyhow::Error> {
    let ficha = almacen.obtener_agente(agente_id)?;
    let permisos = if ficha.is_some() {
        almacen.listar_permisos_agente(agente_id)?
    } else {
        Vec::new()
    };
    let hosts = almacen.listar_hosts()?;
    let (grupos, snippets) = if necesita.snippets {
        (almacen.listar_grupos()?, almacen.listar_snippets()?)
    } else {
        (Vec::new(), Vec::new())
    };
    let sondeos = if necesita.sondeos {
        almacen.sondeos_por_host()?
    } else {
        HashMap::new()
    };
    Ok(Lectura {
        ficha,
        permisos,
        hosts,
        grupos,
        snippets,
        sondeos,
    })
}

/// Lee las tablas en el momento, sin bloquear el runtime y sin escribir.
async fn leer(estado: &Estado, agente_id: i64, necesita: Necesita) -> Result<Lectura, ErrorPuerta> {
    let lectura = estado.lock().await.lectura.clone();
    let hecha = tokio::task::spawn_blocking(move || {
        let almacen = lectura.lock().unwrap_or_else(PoisonError::into_inner);
        leer_almacen(&almacen, agente_id, necesita)
    })
    .await;
    let error_lectura = || {
        ErrorPuerta::nuevo(
            CodigoError::FalloRemoto,
            "MAGI no pudo leer su base de datos. Inténtalo de nuevo en un momento.",
        )
    };
    match hecha {
        Ok(Ok(lectura)) => Ok(lectura),
        Ok(Err(error)) => {
            warn!("la puerta no pudo leer el almacén: {error:#}");
            Err(error_lectura())
        }
        Err(error) => {
            warn!("la lectura del almacén de la puerta falló: {error}");
            Err(error_lectura())
        }
    }
}

/// Una petición que no pasó la evaluación.
#[derive(Debug)]
struct Denegacion {
    error: ErrorPuerta,
    /// El host, si existía y el agente lo ve (para la fila de REGISTRO).
    host_id: Option<i64>,
    /// El nivel que el agente tiene en ese host.
    nivel: Option<NivelAgente>,
}

impl Denegacion {
    fn nueva(error: ErrorPuerta) -> Self {
        Self {
            error,
            host_id: None,
            nivel: None,
        }
    }

    fn en_host(mut self, host: &Host, nivel: NivelAgente) -> Self {
        self.host_id = Some(host.id);
        self.nivel = Some(nivel);
        self
    }

    /// Los errores de clave (`clave_no_valida`, `agente_retirado`) se anotan
    /// como rechazo de clave, no como acción.
    fn es_de_clave(&self) -> bool {
        matches!(
            self.error.codigo,
            CodigoError::ClaveNoValida | CodigoError::AgenteRetirado
        )
    }
}

/// Lo que dejó pasar la evaluación.
#[derive(Debug)]
struct Admision {
    herramienta: Herramienta,
    host: Option<Host>,
    nivel: Option<NivelAgente>,
    sensibles: bool,
    requisito: Requisito,
    /// La ruta ya normalizada, en las herramientas con ruta.
    ruta: Option<String>,
    /// `leer_fichero`: tope en KiB, ya validado.
    tope_kib: usize,
    /// `logs`: líneas, ya validadas.
    lineas: u32,
    /// `ejecutar`: plazo, ya validado.
    plazo: Duration,
}

impl Admision {
    fn sin_host(herramienta: Herramienta) -> Self {
        Self {
            herramienta,
            host: None,
            nivel: None,
            sensibles: false,
            requisito: permisos::requisito(herramienta, ContextoPeticion::default()),
            ruta: None,
            tope_kib: 0,
            lineas: 0,
            plazo: Duration::ZERO,
        }
    }
}

/// `^[0-9]{1,4}[smhd]$`
fn desde_de_logs_valido(desde: &str) -> bool {
    let bytes = desde.as_bytes();
    let Some((unidad, cifras)) = bytes.split_last() else {
        return false;
    };
    (1..=4).contains(&cifras.len())
        && cifras.iter().all(u8::is_ascii_digit)
        && matches!(unidad, b's' | b'm' | b'h' | b'd')
}

/// Un objetivo o una acción: algo corto, imprimible y de una línea.
fn texto_corto_valido(texto: &str) -> bool {
    !texto.trim().is_empty()
        && texto.len() <= MAX_OBJETIVO_BYTES
        && !texto.chars().any(char::is_control)
}

/// Evalúa una petición entera (informe §7.1) sobre lo que se acaba de leer.
/// Pura: no toca la red ni la base de datos.
fn evaluar(
    lectura: &Lectura,
    hash_sesion: &str,
    mensaje: &MensajePuertaCliente,
    config: &SeccionAgentes,
    patrones_sensibles: &[String],
    ahora: &str,
) -> Result<Admision, Denegacion> {
    let denegar = |codigo: CodigoError| Denegacion::nueva(error_fijo(codigo));
    permisos::comprobar_agente(lectura.ficha.as_ref(), hash_sesion).map_err(denegar)?;
    let Some(herramienta) = herramienta_de(mensaje) else {
        return Err(Denegacion::nueva(invalida("Petición no válida.")));
    };
    match herramienta {
        // De una petición propia: lo decide el registro de peticiones.
        Herramienta::Esperar | Herramienta::Cancelar => {
            return Ok(Admision::sin_host(herramienta));
        }
        // Listas: solo lo visible.
        Herramienta::Hosts | Herramienta::Snippets => {
            permisos::hosts_visibles(&lectura.permisos, &lectura.hosts, ahora).map_err(denegar)?;
            return Ok(Admision::sin_host(herramienta));
        }
        _ => {}
    }

    // El host, por su nombre entero. Un host que no se ve da siempre el mismo
    // error.
    let nombre = host_de(mensaje).unwrap_or_default();
    let (host, cobertura) =
        permisos::cobertura_en_host(&lectura.permisos, &lectura.hosts, nombre, ahora)
            .map_err(denegar)?;
    let en_host = |codigo: Denegacion| codigo.en_host(host, cobertura.nivel);

    // El nivel (el del snippet crítico no cambia el mínimo, pero sí la
    // aprobación).
    let snippet = match mensaje {
        MensajePuertaCliente::LanzarSnippet { nombre, .. } => {
            lectura.snippets.iter().find(|s| s.nombre == *nombre)
        }
        _ => None,
    };
    let requisito = permisos::requisito(
        herramienta,
        ContextoPeticion {
            orden_de_lectura: es_orden_de_lectura(mensaje),
            snippet_critico: snippet.is_some_and(|s| s.critico),
        },
    );
    permisos::comprobar_nivel(cobertura, requisito)
        .map_err(|_| en_host(Denegacion::nueva(error_nivel(requisito, cobertura))))?;

    let mut admision = Admision {
        herramienta,
        host: Some(host.clone()),
        nivel: Some(cobertura.nivel),
        sensibles: cobertura.sensibles,
        requisito,
        ruta: None,
        tope_kib: 0,
        lineas: 0,
        plazo: Duration::ZERO,
    };
    let invalida_en_host = |mensaje: String| en_host(Denegacion::nueva(invalida(mensaje)));

    // Los argumentos de cada herramienta, y las rutas (§7.4) contra la ruta
    // PEDIDA: la real la comprueba después la herramienta, con `realpath`.
    match mensaje {
        MensajePuertaCliente::ListarDirectorio { ruta, .. } => {
            admision.ruta = Some(rutas_agentes::normalizar(ruta).map_err(invalida_en_host)?);
        }
        MensajePuertaCliente::LeerFichero { ruta, tope, .. } => {
            let normalizada = rutas_agentes::normalizar(ruta).map_err(invalida_en_host)?;
            // La «real» solo se pasa si ya es absoluta: una `~/...` aún no tiene
            // ruta real hasta que la herramienta resuelva el `realpath`, y
            // `clasificar_ambas` trata una real no absoluta como lo más
            // restrictivo (daría `fichero_sensible` a toda lectura con `~/`).
            let real = normalizada.starts_with('/').then_some(normalizada.as_str());
            let clasificacion = rutas_agentes::clasificar_ambas(ruta, real, patrones_sensibles);
            if clasificacion.sensible && !cobertura.sensibles {
                return Err(en_host(Denegacion::nueva(ErrorPuerta::nuevo(
                    CodigoError::FicheroSensible,
                    "Esa ruta es de un fichero sensible (claves, secretos, .env…) y tu permiso no \
                     incluye «sensibles». Pide a la persona que te dé ese permiso o que te \
                     pase ella el dato.",
                ))));
            }
            let maximo = config.tope_lectura_kib_efectivo();
            let tope = match tope {
                None => maximo,
                Some(tope) => {
                    let tope = *tope as usize;
                    if tope == 0 || tope > maximo {
                        return Err(en_host(Denegacion::nueva(ErrorPuerta::nuevo(
                            CodigoError::DemasiadoGrande,
                            format!(
                                "El tope de lectura va de 1 a {maximo} KiB. Pide un tramo menor \
                                 y sigue con «desde»."
                            ),
                        ))));
                    }
                    tope
                }
            };
            admision.ruta = Some(normalizada);
            admision.tope_kib = tope;
        }
        MensajePuertaCliente::EscribirFichero {
            ruta, contenido, ..
        } => {
            let normalizada = rutas_agentes::normalizar(ruta).map_err(invalida_en_host)?;
            // La «real» solo se pasa si ya es absoluta: una `~/...` aún no tiene
            // ruta real hasta que la herramienta resuelva el `realpath`, y
            // `clasificar_ambas` trata una real no absoluta como lo más
            // restrictivo (daría `fichero_sensible` a toda lectura con `~/`).
            let real = normalizada.starts_with('/').then_some(normalizada.as_str());
            let clasificacion = rutas_agentes::clasificar_ambas(ruta, real, patrones_sensibles);
            if clasificacion.protegida {
                return Err(en_host(Denegacion::nueva(ErrorPuerta::nuevo(
                    CodigoError::RutaProtegida,
                    "Esa ruta está protegida (claves SSH, sudoers, cuentas del sistema): ningún \
                     agente la escribe. Pide a la persona que lo haga ella desde MAGI.",
                ))));
            }
            if clasificacion.sensible && !cobertura.sensibles {
                return Err(en_host(Denegacion::nueva(ErrorPuerta::nuevo(
                    CodigoError::FicheroSensible,
                    "Esa ruta es de un fichero sensible (claves, secretos, .env…) y tu permiso no \
                     incluye «sensibles». Pide a la persona que te dé ese permiso o que lo \
                     escriba ella.",
                ))));
            }
            if contenido.len() > MAX_ESCRITURA_BYTES {
                return Err(en_host(Denegacion::nueva(ErrorPuerta::nuevo(
                    CodigoError::DemasiadoGrande,
                    "El contenido pasa de 1 MiB. Trocéalo en ficheros más pequeños.",
                ))));
            }
            admision.ruta = Some(normalizada);
        }
        MensajePuertaCliente::Logs {
            objetivo,
            lineas,
            desde,
            ..
        } => {
            if !texto_corto_valido(objetivo) {
                return Err(invalida_en_host(
                    "El objetivo de logs es una unidad o un contenedor: un nombre corto, sin \
                     saltos de línea."
                        .to_string(),
                ));
            }
            let lineas = lineas.unwrap_or(LINEAS_LOG_POR_DEFECTO);
            if !(1..=MAX_LINEAS_LOG).contains(&lineas) {
                return Err(invalida_en_host(format!(
                    "«lineas» va de 1 a {MAX_LINEAS_LOG}."
                )));
            }
            if let Some(desde) = desde {
                if !desde_de_logs_valido(desde) {
                    return Err(invalida_en_host(
                        "«desde» es un número y una unidad: 30s, 10m, 1h o 1d.".to_string(),
                    ));
                }
            }
            admision.lineas = lineas;
        }
        MensajePuertaCliente::Ejecutar {
            orden,
            argv,
            sudo,
            plazo_seg,
            ..
        } => {
            match (orden, argv) {
                (Some(_), Some(_)) => {
                    return Err(invalida_en_host(
                        "Da la orden como texto («orden») o como lista («argv»), no las dos."
                            .to_string(),
                    ));
                }
                (None, None) => {
                    return Err(invalida_en_host(
                        "Falta la orden: da «orden» (texto) o «argv» (lista de argumentos)."
                            .to_string(),
                    ));
                }
                (Some(orden), None) => {
                    if *sudo {
                        return Err(invalida_en_host(
                            "Con sudo la orden va como lista de argumentos («argv»), nunca como \
                             texto."
                                .to_string(),
                        ));
                    }
                    if orden.trim().is_empty()
                        || orden.len() > MAX_ORDEN_BYTES
                        || orden.contains('\0')
                    {
                        return Err(invalida_en_host(
                            "La orden está vacía, pasa de 16 KiB o lleva un carácter NUL."
                                .to_string(),
                        ));
                    }
                }
                (None, Some(argv)) => {
                    let total: usize = argv.iter().map(String::len).sum();
                    if argv.is_empty()
                        || argv.len() > MAX_ARGV
                        || total > MAX_ORDEN_BYTES
                        || argv.iter().any(|argumento| argumento.contains('\0'))
                        || argv.first().is_some_and(|primero| primero.is_empty())
                    {
                        return Err(invalida_en_host(
                            "«argv» va de 1 a 64 argumentos, de 16 KiB en total, sin NUL y con \
                             la orden como primero."
                                .to_string(),
                        ));
                    }
                }
            }
            admision.plazo = match plazo_seg {
                None => config.plazo_orden_efectivo(),
                Some(segundos) if (1..=600).contains(segundos) => {
                    Duration::from_secs(u64::from(*segundos))
                }
                Some(_) => {
                    return Err(invalida_en_host(
                        "«plazo_seg» va de 1 a 600 segundos.".to_string(),
                    ));
                }
            };
        }
        MensajePuertaCliente::AccionServicio {
            objetivo, accion, ..
        } => {
            if !texto_corto_valido(objetivo) || !texto_corto_valido(accion) {
                return Err(invalida_en_host(
                    "«objetivo» y «accion» son nombres cortos, sin saltos de línea.".to_string(),
                ));
            }
        }
        // Después del nivel, para no delatar snippets a quien no puede
        // lanzarlos.
        MensajePuertaCliente::LanzarSnippet { .. } if snippet.is_none() => {
            return Err(en_host(Denegacion::nueva(ErrorPuerta::nuevo(
                CodigoError::NoExiste,
                "No existe ningún snippet con ese nombre. La herramienta snippets lista los \
                 que puedes lanzar.",
            ))));
        }
        _ => {}
    }
    if admision.plazo.is_zero() && herramienta == Herramienta::Ejecutar {
        admision.plazo = config.plazo_orden_efectivo();
    }
    Ok(admision)
}

// ------------------------------------------------------ hosts y snippets

fn estado_de_host(host: &Host) -> &'static str {
    match host.ultimo_estado {
        Some(UltimoEstado::Ok) => "ok",
        Some(UltimoEstado::Error) => "error",
        None => "desconocido",
    }
}

/// `hosts`: nombre, grupo, etiquetas, estado y fecha del último sondeo, nivel
/// y «sensibles». **Ni dirección, ni usuario, ni puerto, ni identidad** (D478).
fn respuesta_hosts(lectura: &Lectura, ahora: &str, tope_kib: usize) -> RespuestaHerramienta {
    let visibles =
        permisos::hosts_visibles(&lectura.permisos, &lectura.hosts, ahora).unwrap_or_default();
    let mut lineas = Vec::with_capacity(visibles.len() + 1);
    let mut datos = Vec::with_capacity(visibles.len());
    for (host, cobertura) in &visibles {
        let ultimo_sondeo = lectura
            .sondeos
            .get(&host.id)
            .map(|sondeo| sondeo.fecha.clone());
        let etiquetas: Vec<&str> = host.etiquetas.iter().map(String::as_str).collect();
        lineas.push(format!(
            "{} · grupo {} · etiquetas {} · estado {} · último sondeo {} · nivel {} · sensibles {}",
            host.nombre,
            host.grupo_nombre.as_deref().unwrap_or("-"),
            if etiquetas.is_empty() {
                "-".to_string()
            } else {
                etiquetas.join(", ")
            },
            estado_de_host(host),
            ultimo_sondeo.as_deref().unwrap_or("-"),
            cobertura.nivel.como_texto(),
            if cobertura.sensibles { "sí" } else { "no" },
        ));
        datos.push(json!({
            "nombre": host.nombre,
            "grupo": host.grupo_nombre,
            "etiquetas": host.etiquetas,
            "estado": estado_de_host(host),
            "ultimo_sondeo": ultimo_sondeo,
            "nivel": cobertura.nivel.como_texto(),
            "sensibles": cobertura.sensibles,
        }));
    }
    let cuerpo = if lineas.is_empty() {
        "sin hosts disponibles para este agente".to_string()
    } else {
        format!(
            "{}\nUsa el nombre del host tal cual en las demás herramientas.",
            lineas.join("\n")
        )
    };
    let salida = salida_para_agente(
        "inventario",
        Origen::Inventario,
        cuerpo.as_bytes(),
        tope_kib,
    );
    RespuestaHerramienta {
        datos: json!({ "hosts": datos, "total": visibles.len() }),
        bytes_devueltos: salida.texto.len(),
        tapados: salida.tapados,
        texto: salida.texto,
        codigo_salida: None,
    }
}

/// `snippets`: nombre, descripción, variables, si es crítico y en cuáles de
/// los hosts **visibles** para el agente se puede lanzar. Un snippet sin
/// ningún host visible no aparece; los hosts que el agente no ve no se nombran
/// nunca.
fn respuesta_snippets(lectura: &Lectura, ahora: &str, tope_kib: usize) -> RespuestaHerramienta {
    let visibles =
        permisos::hosts_visibles(&lectura.permisos, &lectura.hosts, ahora).unwrap_or_default();
    let nivel_de: HashMap<i64, NivelAgente> = visibles
        .iter()
        .map(|(host, cobertura)| (host.id, cobertura.nivel))
        .collect();
    let mut lineas = Vec::new();
    let mut datos = Vec::new();
    for snippet in &lectura.snippets {
        let destinos =
            crate::snippets::resolver(&snippet.destinos, &lectura.hosts, &lectura.grupos);
        let mut hosts: Vec<&str> = Vec::new();
        let mut operables: Vec<&str> = Vec::new();
        for host in destinos {
            if let Some(nivel) = nivel_de.get(&host.id) {
                hosts.push(&host.nombre);
                if *nivel >= NivelAgente::Operar {
                    operables.push(&host.nombre);
                }
            }
        }
        if hosts.is_empty() {
            continue;
        }
        let variables = snippet.variables();
        lineas.push(format!(
            "{} · {} · variables {} · {} · hosts {} · en los que puedes lanzarlo {}",
            snippet.nombre,
            if snippet.descripcion.is_empty() {
                "sin descripción"
            } else {
                &snippet.descripcion
            },
            if variables.is_empty() {
                "-".to_string()
            } else {
                variables
                    .iter()
                    .map(|variable| match &variable.defecto {
                        Some(defecto) => format!("{}={defecto}", variable.nombre),
                        None => variable.nombre.clone(),
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            },
            if snippet.critico {
                "crítico (pide deliberación)"
            } else {
                "no crítico"
            },
            hosts.join(", "),
            if operables.is_empty() {
                "ninguno (pide el nivel operar)".to_string()
            } else {
                operables.join(", ")
            },
        ));
        datos.push(json!({
            "nombre": snippet.nombre,
            "descripcion": snippet.descripcion,
            "variables": variables
                .iter()
                .map(|variable| json!({ "nombre": variable.nombre, "defecto": variable.defecto }))
                .collect::<Vec<_>>(),
            "critico": snippet.critico,
            "hosts": hosts,
            "hosts_operables": operables,
        }));
    }
    let cuerpo = if lineas.is_empty() {
        "sin snippets que puedas lanzar".to_string()
    } else {
        lineas.join("\n")
    };
    let salida = salida_para_agente("snippets", Origen::Inventario, cuerpo.as_bytes(), tope_kib);
    RespuestaHerramienta {
        datos: json!({ "snippets": datos, "total": datos.len() }),
        bytes_devueltos: salida.texto.len(),
        tapados: salida.tapados,
        texto: salida.texto,
        codigo_salida: None,
    }
}

// --------------------------------------------------------------- REGISTRO

/// Lo que se anota de una acción (nunca la salida).
struct Registro {
    herramienta: &'static str,
    /// El host tal como lo pidió el agente (limpio y recortado).
    host: Option<String>,
    objetivo: String,
    nivel: Option<NivelAgente>,
    aprobacion: &'static str,
    estado: &'static str,
    codigo: String,
    ms: u128,
    bytes: usize,
    tapados: usize,
}

/// Quita saltos y controles, tapa secretos y recorta a `max` bytes. El tapado
/// va **antes** de recortar para no partir un secreto.
fn texto_para_registro(texto: &str, max: usize) -> String {
    let tapado = tapar::tapar(texto).texto;
    let limpio: String = tapado
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect();
    recortar(&limpio, max)
}

/// Recorta a `max` bytes como mucho, en una frontera de carácter y con «…».
fn recortar(texto: &str, max: usize) -> String {
    if texto.len() <= max {
        return texto.to_string();
    }
    let mut fin = max.saturating_sub('…'.len_utf8());
    while !texto.is_char_boundary(fin) {
        fin -= 1;
    }
    format!("{}…", &texto[..fin])
}

fn detalle_registro(agente: &str, registro: &Registro) -> String {
    let mut partes = vec![format!("agente {agente}"), registro.herramienta.to_string()];
    if let Some(host) = &registro.host {
        partes.push(format!("«{host}»"));
    }
    if !registro.objetivo.is_empty() {
        partes.push(registro.objetivo.clone());
    }
    partes.push(format!(
        "nivel {}",
        registro.nivel.map_or("-", NivelAgente::como_texto)
    ));
    partes.push(format!("aprobación {}", registro.aprobacion));
    partes.push(registro.estado.to_string());
    partes.push(format!("código {}", registro.codigo));
    partes.push(format!("{} ms", registro.ms));
    partes.push(format!("{} B", registro.bytes));
    partes.push(format!("tapados {}", registro.tapados));
    partes.join(" · ")
}

/// Anota `agente_accion` por el hilo escritor y espera a que esté escrita:
/// quien lea REGISTRO al recibir la respuesta la encuentra.
async fn anotar_accion(
    estado: &Estado,
    agente: &str,
    host_id: Option<i64>,
    ok: bool,
    registro: Registro,
) {
    let detalle = detalle_registro(agente, &registro);
    let bd = estado.lock().await.bd.clone();
    let _ = bd.send(OrdenBd::Anotar {
        tipo: crate::registro::AGENTE_ACCION.to_string(),
        host_id,
        identidad_id: None,
        detalle,
        resultado: if ok {
            ResultadoRegistro::Ok
        } else {
            ResultadoRegistro::Error
        },
    });
    super::confirmar_escritura(estado).await;
}

// ------------------------------------------------------------- tramitación

/// Datos de la conexión que una petición necesita, copiados del estado.
struct DatosConexion {
    agente_id: i64,
    agente: String,
    hash_clave: String,
    prefijo_clave: String,
    cliente: ClientePuerta,
    config: SeccionAgentes,
    patrones_sensibles: Vec<String>,
    rutas: Rutas,
}

async fn datos_de_conexion(estado: &Estado, puerta_id: u32) -> Option<DatosConexion> {
    let estado_bloqueado = estado.lock().await;
    let conexion = estado_bloqueado.puertas.get(&puerta_id)?;
    Some(DatosConexion {
        agente_id: conexion.agente_id,
        agente: conexion.agente.clone(),
        hash_clave: conexion.hash_clave.clone(),
        prefijo_clave: conexion.prefijo_clave.clone(),
        cliente: conexion.cliente,
        config: estado_bloqueado.config.agentes.clone(),
        patrones_sensibles: estado_bloqueado.config.archivos.avisar.clone(),
        rutas: estado_bloqueado.rutas.clone(),
    })
}

/// Tramita una petición de punta a punta y devuelve lo que se contesta
/// (`None`: la conexión ya no está, nadie lo leería).
async fn tramitar(
    estado: &Estado,
    puerta_id: u32,
    token: &CancellationToken,
    mensaje: MensajePuertaCliente,
) -> Option<MensajePuertaServidor> {
    let inicio = Instant::now();
    let id = id_de(&mensaje)?;
    let herramienta = herramienta_de(&mensaje)?;
    let datos = datos_de_conexion(estado, puerta_id).await?;
    let host_pedido = host_de(&mensaje)
        .map(|host| texto_para_registro(host, MAX_HOST_REGISTRO))
        .filter(|host| !host.is_empty());

    // 1. Leer y evaluar, en el momento.
    let necesita = Necesita {
        snippets: matches!(
            herramienta,
            Herramienta::Snippets | Herramienta::LanzarSnippet
        ),
        sondeos: herramienta == Herramienta::Hosts,
    };
    let lectura = match leer(estado, datos.agente_id, necesita).await {
        Ok(lectura) => lectura,
        Err(error) => return Some(error_con_id(id, &error)),
    };
    let ahora = crate::modelo::fecha_ahora();
    let evaluada = evaluar(
        &lectura,
        &datos.hash_clave,
        &mensaje,
        &datos.config,
        &datos.patrones_sensibles,
        &ahora,
    );
    let admision = match evaluada {
        Ok(admision) => admision,
        Err(denegacion) => {
            return Some(
                denegar(
                    estado,
                    id,
                    &datos,
                    &mensaje,
                    host_pedido,
                    inicio,
                    denegacion,
                )
                .await,
            );
        }
    };
    let tope_salida = datos.config.tope_salida_kib_efectivo();

    // 2. Lo que se resuelve aquí, solo con la base de datos.
    match admision.herramienta {
        Herramienta::Hosts => {
            let respuesta = respuesta_hosts(&lectura, &ahora, tope_salida);
            return Some(
                terminar(
                    estado,
                    id,
                    &datos,
                    Terminada {
                        admision: &admision,
                        host_pedido,
                        objetivo: String::new(),
                        inicio,
                        resultado: Ok(respuesta),
                    },
                )
                .await,
            );
        }
        Herramienta::Snippets => {
            let respuesta = respuesta_snippets(&lectura, &ahora, tope_salida);
            return Some(
                terminar(
                    estado,
                    id,
                    &datos,
                    Terminada {
                        admision: &admision,
                        host_pedido,
                        objetivo: String::new(),
                        inicio,
                        resultado: Ok(respuesta),
                    },
                )
                .await,
            );
        }
        Herramienta::Esperar | Herramienta::Cancelar => {
            // CONTRATO-S2-APROBACIONES: aquí entra el registro de peticiones
            // propias (esperar otros 50 s, cancelar una pendiente).
            return Some(error_con_id(
                id,
                &ErrorPuerta::nuevo(
                    CodigoError::PeticionDesconocida,
                    "No hay ninguna petición tuya con ese id (ya terminó, caducó o no es tuya).",
                ),
            ));
        }
        _ => {}
    }

    // 3. Lo que pide aprobación (y lanzar_snippet): evaluado entero, pero se
    // contesta que llega en el sprint 2. Ni ocupa hueco ni se anota: no se
    // ejecuta nada.
    // CONTRATO-S2-APROBACIONES: petición pendiente, aviso a las ventanas,
    // tope de 8 pendientes y ejecución tras la aprobación.
    let remota = matches!(
        admision.herramienta,
        Herramienta::EstadoHost
            | Herramienta::ListarDirectorio
            | Herramienta::LeerFichero
            | Herramienta::Logs
            | Herramienta::Servicios
    ) || (admision.herramienta == Herramienta::Ejecutar
        && !admision.requisito.aprobacion);
    if !remota {
        return Some(error_con_id(id, &error_aprobaciones()));
    }

    // 4. Un hueco de los que permite `[agentes] simultaneas`.
    let limite = datos.config.simultaneas_efectivo();
    let hueco = {
        let estado_bloqueado = estado.lock().await;
        reservar_hueco(&estado_bloqueado, puerta_id, limite)
    };
    let hueco = match hueco {
        PideHueco::Concedido(hueco) => hueco,
        PideHueco::Lleno(limite) => {
            return Some(error_con_id(
                id,
                &ErrorPuerta::nuevo(
                    CodigoError::Ocupado,
                    format!(
                        "Ya tienes {limite} operaciones en marcha (el máximo a la vez). Espera a \
                         que termine alguna y repite."
                    ),
                ),
            ));
        }
        PideHueco::SinConexion => return None,
    };

    // 5. Ejecutar, con el tramo como plazo y cancelable.
    let Some(host) = admision.host.clone() else {
        return Some(error_con_id(id, &invalida("Petición sin host.")));
    };
    let peticion = PeticionRemota {
        puerta_id,
        agente: datos.agente.clone(),
        host,
        hosts: lectura.hosts.iter().map(|h| (h.id, h.clone())).collect(),
        config: datos.config.clone(),
        sensibles: admision.sensibles,
        patrones_sensibles: datos.patrones_sensibles.clone(),
    };
    let gancho = gancho_de(&datos.rutas);
    let tramo = gancho
        .filter(|gancho| !gancho.tramo.is_zero())
        .map_or(Duration::from_secs(TRAMO_ESPERA_SEG), |gancho| gancho.tramo);
    let trabajo = async {
        if let Some(gancho) = gancho {
            aplicar_gancho(estado, &peticion, gancho).await?;
        }
        ejecutar_remota(estado, &mensaje, &peticion, &admision).await
    };
    let resultado = tokio::select! {
        () = token.cancelled() => Err(ErrorPuerta::nuevo(
            CodigoError::Cancelada,
            "La conexión con el agente se cerró.",
        )),
        hecho = tokio::time::timeout(tramo, trabajo) => hecho.unwrap_or_else(|_| {
            // CONTRATO-S2-APROBACIONES: con `esperar`, esto será
            // `Pendiente{en_curso}` y la orden seguirá corriendo.
            Err(ErrorPuerta::nuevo(
                CodigoError::PlazoAgotado,
                format!(
                    "La herramienta no terminó en {} s. Vuelve a intentarlo o pide algo más acotado.",
                    tramo.as_secs().max(1)
                ),
            ))
        }),
    };
    drop(hueco);

    let objetivo = objetivo_de(&mensaje, admision.ruta.as_deref());
    Some(
        terminar(
            estado,
            id,
            &datos,
            Terminada {
                admision: &admision,
                host_pedido,
                objetivo,
                inicio,
                resultado,
            },
        )
        .await,
    )
}

/// Una herramienta que llegó a ejecutarse, con su resultado.
struct Terminada<'a> {
    admision: &'a Admision,
    host_pedido: Option<String>,
    objetivo: String,
    inicio: Instant,
    resultado: Result<RespuestaHerramienta, ErrorPuerta>,
}

/// Anota la acción (hecha o fallida), espera a que esté escrita y arma la
/// respuesta. Va por este camino todo lo que se ejecutó.
async fn terminar(
    estado: &Estado,
    id: u64,
    datos: &DatosConexion,
    terminada: Terminada<'_>,
) -> MensajePuertaServidor {
    let Terminada {
        admision,
        host_pedido,
        objetivo,
        inicio,
        resultado,
    } = terminada;
    let host_id = admision.host.as_ref().map(|host| host.id);
    let (ok, estado_texto, codigo, bytes, tapados) = match &resultado {
        Ok(respuesta) => (
            true,
            "hecha",
            respuesta
                .codigo_salida
                .map_or_else(|| "-".to_string(), |codigo| codigo.to_string()),
            respuesta.bytes_devueltos,
            respuesta.tapados,
        ),
        Err(error) => (
            false,
            "fallida",
            error.codigo.como_texto().to_string(),
            0,
            0,
        ),
    };
    anotar_accion(
        estado,
        &datos.agente,
        host_id,
        ok,
        Registro {
            herramienta: nombre_herramienta(admision.herramienta),
            host: host_pedido,
            objetivo: texto_para_registro(&objetivo, MAX_OBJETIVO_REGISTRO),
            nivel: admision.nivel,
            aprobacion: "no_hace_falta",
            estado: estado_texto,
            codigo,
            ms: inicio.elapsed().as_millis(),
            bytes,
            tapados,
        },
    )
    .await;
    match resultado {
        Ok(respuesta) => mensaje_de_respuesta(id, admision.herramienta, respuesta),
        Err(error) => error_con_id(id, &error),
    }
}

/// Una petición que no pasó la evaluación: se anota (menos las de clave, que
/// van como rechazo de clave) y se contesta con su código.
async fn denegar(
    estado: &Estado,
    id: u64,
    datos: &DatosConexion,
    mensaje: &MensajePuertaCliente,
    host_pedido: Option<String>,
    inicio: Instant,
    denegacion: Denegacion,
) -> MensajePuertaServidor {
    if denegacion.es_de_clave() {
        let motivo = if denegacion.error.codigo == CodigoError::ClaveNoValida {
            "la clave de la conexión ya no es la de la ficha"
        } else {
            "la ficha de la conexión está retirada"
        };
        rechazo_de_clave(estado, motivo, Some(&datos.prefijo_clave), datos.cliente).await;
    } else if let Some(herramienta) = herramienta_de(mensaje) {
        anotar_accion(
            estado,
            &datos.agente,
            denegacion.host_id,
            false,
            Registro {
                herramienta: nombre_herramienta(herramienta),
                host: host_pedido,
                objetivo: texto_para_registro(&objetivo_de(mensaje, None), MAX_OBJETIVO_REGISTRO),
                nivel: denegacion.nivel,
                aprobacion: "denegada",
                estado: "denegada",
                codigo: denegacion.error.codigo.como_texto().to_string(),
                ms: inicio.elapsed().as_millis(),
                bytes: 0,
                tapados: 0,
            },
        )
        .await;
    }
    error_con_id(id, &denegacion.error)
}

/// La respuesta de cada herramienta, con el mensaje que le toca.
fn mensaje_de_respuesta(
    id: u64,
    herramienta: Herramienta,
    respuesta: RespuestaHerramienta,
) -> MensajePuertaServidor {
    let RespuestaHerramienta {
        texto,
        datos,
        codigo_salida,
        ..
    } = respuesta;
    match herramienta {
        Herramienta::Hosts => MensajePuertaServidor::ListaHosts { id, texto, datos },
        Herramienta::EstadoHost => MensajePuertaServidor::Estado { id, texto, datos },
        Herramienta::ListarDirectorio => MensajePuertaServidor::Directorio { id, texto, datos },
        Herramienta::LeerFichero => MensajePuertaServidor::Fichero { id, texto, datos },
        Herramienta::Logs => MensajePuertaServidor::LineasLog { id, texto, datos },
        Herramienta::Servicios => MensajePuertaServidor::ListaServicios { id, texto, datos },
        Herramienta::Snippets => MensajePuertaServidor::ListaSnippets { id, texto, datos },
        // `ejecutar` (y, con el sprint 2, las demás con aprobación) contestan
        // con un resultado y su id de petición, en el rango 2^50.
        _ => MensajePuertaServidor::Resultado {
            id,
            peticion: nueva_peticion_id(),
            estado: EstadoPeticion::Hecha,
            texto,
            datos,
            codigo_salida,
        },
    }
}

/// Llama a la herramienta remota que toca. Ya pasó la evaluación.
async fn ejecutar_remota(
    estado: &Estado,
    mensaje: &MensajePuertaCliente,
    peticion: &PeticionRemota,
    admision: &Admision,
) -> Result<RespuestaHerramienta, ErrorPuerta> {
    let ruta = admision.ruta.as_deref().unwrap_or_default();
    match mensaje {
        MensajePuertaCliente::EstadoHost { .. } => {
            herramientas::estado_host(estado, peticion).await
        }
        MensajePuertaCliente::ListarDirectorio { .. } => {
            herramientas::listar_directorio(estado, peticion, ruta).await
        }
        MensajePuertaCliente::LeerFichero { desde, .. } => {
            herramientas::leer_fichero(estado, peticion, ruta, *desde, admision.tope_kib).await
        }
        MensajePuertaCliente::Logs {
            objetivo, desde, ..
        } => {
            herramientas::logs(
                estado,
                peticion,
                objetivo,
                admision.lineas,
                desde.as_deref(),
            )
            .await
        }
        MensajePuertaCliente::Servicios { .. } => herramientas::servicios(estado, peticion).await,
        MensajePuertaCliente::Ejecutar {
            orden: Some(orden), ..
        } => herramientas::ejecutar_lectura(estado, peticion, orden, admision.plazo).await,
        _ => Err(invalida("Petición no válida.")),
    }
}

/// El gancho de pruebas: retardo y, si se pide, una conexión no interactiva al
/// host como la que harán las herramientas remotas.
async fn aplicar_gancho(
    estado: &Estado,
    peticion: &PeticionRemota,
    gancho: GanchoPruebas,
) -> Result<(), ErrorPuerta> {
    if gancho.conectar {
        let (rutas, id_solicitud) = {
            let mut estado_bloqueado = estado.lock().await;
            let id = estado_bloqueado.siguiente_sesion_id;
            estado_bloqueado.siguiente_sesion_id += 1;
            (estado_bloqueado.rutas.clone(), id)
        };
        let politica = super::conexiones::PoliticaConexion::NoInteractiva {
            solicitante: Some(peticion.puerta_id),
            id_solicitud,
        };
        match super::conexiones::conexion_para_canal(
            estado,
            &peticion.host,
            &peticion.hosts,
            &rutas,
            politica,
            super::conexiones::UsoCanal::Servicios,
        )
        .await
        {
            Ok(tomada) => tomada.soltar().await,
            Err(motivo) => {
                return Err(ErrorPuerta::nuevo(CodigoError::HostInalcanzable, motivo));
            }
        }
    }
    if !gancho.retardo.is_zero() {
        tokio::time::sleep(gancho.retardo).await;
    }
    Ok(())
}

// ----------------------------------------------------------------- pruebas

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::almacen::agentes::DestinoPermiso;
    use crate::escritorio::TipoHost;
    use crate::modelo::host_de_prueba;
    use serde_json::Value;

    fn rutas_con_runtime(runtime: &str) -> Rutas {
        Rutas {
            datos: PathBuf::from("/datos"),
            config: PathBuf::from("/config"),
            estado: PathBuf::from("/estado"),
            hogar: PathBuf::from("/home/usuario"),
            runtime: PathBuf::from(runtime),
        }
    }

    #[test]
    fn la_puerta_es_hermana_del_directorio_de_ejecucion() {
        let rutas = rutas_con_runtime("/run/user/1000/magi");
        assert_eq!(
            dir_puerta(&rutas),
            PathBuf::from("/run/user/1000/magi-agentes")
        );
        assert_eq!(
            ruta_puerta(&rutas),
            PathBuf::from("/run/user/1000/magi-agentes/agentes.sock")
        );
    }

    #[test]
    fn con_el_directorio_de_reserva_la_puerta_lleva_el_uid_y_no_se_comparte() {
        let rutas = rutas_con_runtime("/tmp/magi-1000");
        assert_eq!(dir_puerta(&rutas), PathBuf::from("/tmp/magi-agentes-1000"));
        let termux = rutas_con_runtime("/data/data/com.termux/files/usr/tmp/magi-10234");
        assert_eq!(
            dir_puerta(&termux),
            PathBuf::from("/data/data/com.termux/files/usr/tmp/magi-agentes-10234")
        );
    }

    #[test]
    fn la_ruta_cabe_en_un_socket_unix_con_un_runtime_normal() {
        let rutas = rutas_con_runtime("/run/user/1000/magi");
        assert!(ruta_puerta(&rutas).as_os_str().len() < 100);
    }

    // ------------------------------------------------------------ apoyo

    const AHORA: &str = "2026-12-05T12:00:00+00:00";
    const FUTURO: &str = "2026-12-05T20:00:00+00:00";
    const PASADO: &str = "2026-12-05T08:00:00+00:00";

    fn host(id: i64, nombre: &str, etiquetas: &[&str]) -> Host {
        let mut host = host_de_prueba();
        host.id = id;
        host.nombre = nombre.to_string();
        host.direccion = "192.0.2.10".to_string();
        host.usuario = Some("usuario".to_string());
        host.puerto = 2222;
        host.etiquetas = etiquetas.iter().map(|e| (*e).to_string()).collect();
        host.tipo = TipoHost::Ssh;
        host
    }

    fn ficha(hash: &str) -> Agente {
        Agente {
            id: 1,
            nombre: "claude".into(),
            nota: String::new(),
            clave_hash: hash.into(),
            clave_prefijo: "magi_ag_xxxx".into(),
            clave_cambiada_en: PASADO.into(),
            creado_en: PASADO.into(),
            retirado_en: None,
        }
    }

    fn permiso(
        nivel: NivelAgente,
        sensibles: bool,
        destinos: Vec<DestinoPermiso>,
    ) -> PermisoAgente {
        PermisoAgente {
            id: 1,
            agente_id: 1,
            nivel,
            sensibles,
            creado_en: PASADO.into(),
            caduca_en: FUTURO.into(),
            renovado_en: None,
            retirado_en: None,
            retirado_por: None,
            destinos,
        }
    }

    fn lectura(permisos: Vec<PermisoAgente>, hosts: Vec<Host>) -> Lectura {
        Lectura {
            ficha: Some(ficha(&claves::hash_de("magi_ag_clave"))),
            permisos,
            hosts,
            grupos: Vec::new(),
            snippets: Vec::new(),
            sondeos: HashMap::new(),
        }
    }

    fn evaluar_con(
        lectura: &Lectura,
        mensaje: &MensajePuertaCliente,
    ) -> Result<Admision, Denegacion> {
        evaluar(
            lectura,
            &claves::hash_de("magi_ag_clave"),
            mensaje,
            &SeccionAgentes::default(),
            &[],
            AHORA,
        )
    }

    fn codigo(resultado: Result<Admision, Denegacion>) -> CodigoError {
        resultado.expect_err("debía denegarse").error.codigo
    }

    fn leer_fichero(host: &str, ruta: &str) -> MensajePuertaCliente {
        MensajePuertaCliente::LeerFichero {
            id: 1,
            host: host.into(),
            ruta: ruta.into(),
            desde: 0,
            tope: None,
        }
    }

    fn ejecutar(host: &str, orden: &str) -> MensajePuertaCliente {
        MensajePuertaCliente::Ejecutar {
            id: 1,
            host: host.into(),
            orden: Some(orden.into()),
            argv: None,
            sudo: false,
            plazo_seg: None,
        }
    }

    fn con_permiso_en_web(nivel: NivelAgente, sensibles: bool) -> Lectura {
        lectura(
            vec![permiso(nivel, sensibles, vec![DestinoPermiso::Host(1)])],
            vec![host(1, "web-01", &[]), host(2, "db-01", &[])],
        )
    }

    // ------------------------------------------------------- evaluación

    #[test]
    fn rehacer_la_clave_o_borrar_la_ficha_da_clave_no_valida() {
        let mut l = con_permiso_en_web(NivelAgente::Mirar, false);
        l.ficha = Some(ficha(&claves::hash_de("magi_ag_otra")));
        assert_eq!(
            codigo(evaluar_con(&l, &leer_fichero("web-01", "/etc/hostname"))),
            CodigoError::ClaveNoValida
        );
        l.ficha = None;
        assert_eq!(
            codigo(evaluar_con(&l, &MensajePuertaCliente::Hosts { id: 1 })),
            CodigoError::ClaveNoValida
        );
    }

    #[test]
    fn una_ficha_retirada_da_agente_retirado() {
        let mut l = con_permiso_en_web(NivelAgente::Mirar, false);
        l.ficha.as_mut().unwrap().retirado_en = Some(AHORA.into());
        assert_eq!(
            codigo(evaluar_con(&l, &MensajePuertaCliente::Hosts { id: 1 })),
            CodigoError::AgenteRetirado
        );
    }

    #[test]
    fn sin_permisos_vigentes_todo_da_sin_permiso() {
        let mut l = con_permiso_en_web(NivelAgente::Shell, true);
        l.permisos[0].retirado_en = Some(AHORA.into());
        for mensaje in [
            MensajePuertaCliente::Hosts { id: 1 },
            MensajePuertaCliente::Snippets { id: 1 },
            leer_fichero("web-01", "/etc/hostname"),
        ] {
            assert_eq!(codigo(evaluar_con(&l, &mensaje)), CodigoError::SinPermiso);
        }
        // Caducado: lo mismo.
        let mut l = con_permiso_en_web(NivelAgente::Shell, true);
        l.permisos[0].caduca_en = PASADO.into();
        assert_eq!(
            codigo(evaluar_con(&l, &MensajePuertaCliente::Hosts { id: 1 })),
            CodigoError::SinPermiso
        );
    }

    #[test]
    fn un_host_que_no_se_ve_da_siempre_el_mismo_error_y_el_mismo_texto() {
        let mut l = con_permiso_en_web(NivelAgente::Mirar, false);
        l.hosts.push(host(3, "oculto-01", &["Sin-Agentes"]));
        let mut rdp = host(4, "escritorio-01", &[]);
        rdp.tipo = TipoHost::Rdp;
        l.hosts.push(rdp);
        let mut textos = Vec::new();
        // No existe, no está cubierto, lleva sin-agentes, no es ssh.
        for nombre in ["no-existe", "db-01", "oculto-01", "escritorio-01"] {
            let denegacion = evaluar_con(&l, &leer_fichero(nombre, "/etc/hostname")).unwrap_err();
            assert_eq!(denegacion.error.codigo, CodigoError::HostNoDisponible);
            assert_eq!(denegacion.host_id, None, "{nombre}: no se delata");
            assert!(
                !denegacion.error.mensaje.contains(nombre),
                "el mensaje no repite el nombre pedido"
            );
            textos.push(denegacion.error.mensaje);
        }
        assert!(textos.windows(2).all(|par| par[0] == par[1]));
    }

    #[test]
    fn un_permiso_de_etiqueta_cubre_el_host_pero_sin_agentes_gana() {
        let l = lectura(
            vec![permiso(
                NivelAgente::Mirar,
                false,
                vec![DestinoPermiso::Etiqueta("prod".into())],
            )],
            vec![
                host(1, "web-01", &["prod"]),
                host(2, "web-02", &["prod", "sin-agentes"]),
            ],
        );
        assert!(evaluar_con(&l, &leer_fichero("web-01", "/etc/hostname")).is_ok());
        assert_eq!(
            codigo(evaluar_con(&l, &leer_fichero("web-02", "/etc/hostname"))),
            CodigoError::HostNoDisponible
        );
    }

    #[test]
    fn el_nivel_manda_con_mirar_solo_caben_lecturas() {
        let l = con_permiso_en_web(NivelAgente::Mirar, false);
        // Una orden de lectura cabe; una de shell no.
        assert!(evaluar_con(&l, &ejecutar("web-01", "uptime")).is_ok());
        let denegacion =
            evaluar_con(&l, &ejecutar("web-01", "systemctl restart nginx")).unwrap_err();
        assert_eq!(denegacion.error.codigo, CodigoError::NivelInsuficiente);
        assert_eq!(denegacion.host_id, Some(1));
        assert_eq!(denegacion.nivel, Some(NivelAgente::Mirar));
        assert!(denegacion.error.mensaje.contains("shell"));
        for mensaje in [
            MensajePuertaCliente::EscribirFichero {
                id: 1,
                host: "web-01".into(),
                ruta: "/tmp/x".into(),
                contenido: "x".into(),
                crear: true,
            },
            MensajePuertaCliente::AccionServicio {
                id: 1,
                host: "web-01".into(),
                objetivo: "nginx".into(),
                accion: "restart".into(),
            },
            MensajePuertaCliente::LanzarSnippet {
                id: 1,
                nombre: "x".into(),
                host: "web-01".into(),
                variables: Default::default(),
            },
        ] {
            assert_eq!(
                codigo(evaluar_con(&l, &mensaje)),
                CodigoError::NivelInsuficiente
            );
        }
        // Operar no basta para una orden libre; shell sí.
        let l = con_permiso_en_web(NivelAgente::Operar, false);
        assert_eq!(
            codigo(evaluar_con(
                &l,
                &ejecutar("web-01", "systemctl restart nginx")
            )),
            CodigoError::NivelInsuficiente
        );
        let l = con_permiso_en_web(NivelAgente::Shell, false);
        let admision = evaluar_con(&l, &ejecutar("web-01", "systemctl restart nginx")).unwrap();
        assert!(admision.requisito.aprobacion);
    }

    #[test]
    fn las_rutas_sensibles_y_protegidas_se_deniegan_con_su_codigo() {
        let l = con_permiso_en_web(NivelAgente::Operar, false);
        assert_eq!(
            codigo(evaluar_con(
                &l,
                &leer_fichero("web-01", "/home/usuario/.env")
            )),
            CodigoError::FicheroSensible
        );
        assert_eq!(
            codigo(evaluar_con(
                &l,
                &leer_fichero("web-01", "~/.ssh/id_ed25519")
            )),
            CodigoError::FicheroSensible
        );
        assert_eq!(
            codigo(evaluar_con(
                &l,
                &MensajePuertaCliente::EscribirFichero {
                    id: 1,
                    host: "web-01".into(),
                    ruta: "/home/usuario/.ssh/authorized_keys".into(),
                    contenido: "x".into(),
                    crear: false,
                }
            )),
            CodigoError::RutaProtegida
        );
        // /etc/passwd se lee (protegida, no sensible) pero no se escribe.
        assert!(evaluar_con(&l, &leer_fichero("web-01", "/etc/passwd")).is_ok());
        assert_eq!(
            codigo(evaluar_con(
                &l,
                &MensajePuertaCliente::EscribirFichero {
                    id: 1,
                    host: "web-01".into(),
                    ruta: "/etc/passwd".into(),
                    contenido: "x".into(),
                    crear: false,
                }
            )),
            CodigoError::RutaProtegida
        );
        // Con «sensibles» se lee lo sensible, pero lo protegido no se escribe.
        let l = con_permiso_en_web(NivelAgente::Operar, true);
        assert!(evaluar_con(&l, &leer_fichero("web-01", "/home/usuario/.env")).is_ok());
        assert_eq!(
            codigo(evaluar_con(
                &l,
                &MensajePuertaCliente::EscribirFichero {
                    id: 1,
                    host: "web-01".into(),
                    ruta: "/etc/sudoers.d/agente".into(),
                    contenido: "x".into(),
                    crear: true,
                }
            )),
            CodigoError::RutaProtegida
        );
        // Listar un directorio sensible sí se puede.
        assert!(evaluar_con(
            &con_permiso_en_web(NivelAgente::Mirar, false),
            &MensajePuertaCliente::ListarDirectorio {
                id: 1,
                host: "web-01".into(),
                ruta: "/home/usuario/.ssh".into(),
            }
        )
        .is_ok());
    }

    #[test]
    fn las_barras_repetidas_y_los_puntos_no_esconden_una_ruta_sensible() {
        let l = con_permiso_en_web(NivelAgente::Operar, false);
        for ruta in [
            "//home/usuario//.env",
            "/home/usuario/./.env",
            "~/./.env",
            "/home/usuario/.ssh//id_ed25519",
            "/etc//shadow",
        ] {
            assert_eq!(
                codigo(evaluar_con(&l, &leer_fichero("web-01", ruta))),
                CodigoError::FicheroSensible,
                "{ruta}"
            );
        }
        let escribir = |ruta: &str| MensajePuertaCliente::EscribirFichero {
            id: 1,
            host: "web-01".into(),
            ruta: ruta.into(),
            contenido: "x".into(),
            crear: true,
        };
        for ruta in [
            "//etc//sudoers",
            "/etc/./sudoers.d//agente",
            "~/.ssh//authorized_keys",
        ] {
            assert_eq!(
                codigo(evaluar_con(&l, &escribir(ruta))),
                CodigoError::RutaProtegida,
                "{ruta}"
            );
        }
    }

    #[test]
    fn los_patrones_de_avisar_de_la_configuracion_tambien_son_sensibles() {
        let l = con_permiso_en_web(NivelAgente::Mirar, false);
        let patrones = vec!["*.secreto".to_string()];
        let resultado = evaluar(
            &l,
            &claves::hash_de("magi_ag_clave"),
            &leer_fichero("web-01", "/srv/app/datos.secreto"),
            &SeccionAgentes::default(),
            &patrones,
            AHORA,
        );
        assert_eq!(codigo(resultado), CodigoError::FicheroSensible);
    }

    #[test]
    fn una_ruta_mal_formada_es_peticion_invalida() {
        let l = con_permiso_en_web(NivelAgente::Mirar, false);
        for ruta in ["relativa/x", "/etc/../shadow", "", "/a\0b"] {
            assert_eq!(
                codigo(evaluar_con(&l, &leer_fichero("web-01", ruta))),
                CodigoError::PeticionInvalida,
                "{ruta:?}"
            );
        }
    }

    #[test]
    fn el_tope_de_lectura_fuera_de_rango_es_demasiado_grande() {
        let l = con_permiso_en_web(NivelAgente::Mirar, false);
        let con_tope = |tope| MensajePuertaCliente::LeerFichero {
            id: 1,
            host: "web-01".into(),
            ruta: "/etc/hostname".into(),
            desde: 0,
            tope,
        };
        assert_eq!(evaluar_con(&l, &con_tope(None)).unwrap().tope_kib, 256);
        assert_eq!(evaluar_con(&l, &con_tope(Some(1))).unwrap().tope_kib, 1);
        assert_eq!(evaluar_con(&l, &con_tope(Some(256))).unwrap().tope_kib, 256);
        for tope in [0, 257, 1_000_000] {
            assert_eq!(
                codigo(evaluar_con(&l, &con_tope(Some(tope)))),
                CodigoError::DemasiadoGrande
            );
        }
    }

    #[test]
    fn los_argumentos_de_ejecutar_y_logs_se_validan() {
        let l = con_permiso_en_web(NivelAgente::Shell, false);
        let ejecutar_con = |orden: Option<&str>, argv: Option<Vec<&str>>, sudo, plazo_seg| {
            MensajePuertaCliente::Ejecutar {
                id: 1,
                host: "web-01".into(),
                orden: orden.map(String::from),
                argv: argv.map(|a| a.into_iter().map(String::from).collect()),
                sudo,
                plazo_seg,
            }
        };
        // Texto y sudo, las dos formas, ninguna, o un plazo fuera de rango.
        for malo in [
            ejecutar_con(Some("uptime"), None, true, None),
            ejecutar_con(Some("uptime"), Some(vec!["uptime"]), false, None),
            ejecutar_con(None, None, false, None),
            ejecutar_con(Some("uptime"), None, false, Some(0)),
            ejecutar_con(Some("uptime"), None, false, Some(601)),
            ejecutar_con(Some("  "), None, false, None),
            ejecutar_con(Some("a\0b"), None, false, None),
            ejecutar_con(None, Some(vec![]), true, None),
            ejecutar_con(None, Some(vec!["", "x"]), true, None),
        ] {
            assert_eq!(
                codigo(evaluar_con(&l, &malo)),
                CodigoError::PeticionInvalida,
                "{malo:?}"
            );
        }
        let bueno = evaluar_con(
            &l,
            &ejecutar_con(
                None,
                Some(vec!["systemctl", "restart", "x"]),
                true,
                Some(600),
            ),
        )
        .unwrap();
        assert_eq!(bueno.plazo, Duration::from_secs(600));
        let por_defecto =
            evaluar_con(&l, &ejecutar_con(Some("uptime"), None, false, None)).unwrap();
        assert_eq!(por_defecto.plazo, Duration::from_secs(60));

        let logs = |lineas, desde: Option<&str>| MensajePuertaCliente::Logs {
            id: 1,
            host: "web-01".into(),
            objetivo: "nginx".into(),
            lineas,
            desde: desde.map(String::from),
        };
        assert_eq!(evaluar_con(&l, &logs(None, None)).unwrap().lineas, 100);
        assert_eq!(
            evaluar_con(&l, &logs(Some(500), Some("10m")))
                .unwrap()
                .lineas,
            500
        );
        for malo in [
            logs(Some(0), None),
            logs(Some(501), None),
            logs(None, Some("1 h")),
            logs(None, Some("1w")),
            logs(None, Some("h")),
        ] {
            assert_eq!(
                codigo(evaluar_con(&l, &malo)),
                CodigoError::PeticionInvalida,
                "{malo:?}"
            );
        }
    }

    #[test]
    fn el_formato_de_desde_de_los_logs() {
        for bueno in ["10s", "10m", "1h", "1d", "9999d", "0m"] {
            assert!(desde_de_logs_valido(bueno), "{bueno}");
        }
        for malo in [
            "", "m", "10", "10 m", "10M", "12345m", "-1m", "1.5h", "1hh", "１m",
        ] {
            assert!(!desde_de_logs_valido(malo), "{malo:?}");
        }
    }

    #[test]
    fn escribir_mas_de_1_mib_es_demasiado_grande() {
        let l = con_permiso_en_web(NivelAgente::Operar, false);
        let escribir = |contenido: String| MensajePuertaCliente::EscribirFichero {
            id: 1,
            host: "web-01".into(),
            ruta: "/tmp/x".into(),
            contenido,
            crear: true,
        };
        assert!(evaluar_con(&l, &escribir("x".repeat(MAX_ESCRITURA_BYTES))).is_ok());
        assert_eq!(
            codigo(evaluar_con(
                &l,
                &escribir("x".repeat(MAX_ESCRITURA_BYTES + 1))
            )),
            CodigoError::DemasiadoGrande
        );
    }

    #[test]
    fn lanzar_un_snippet_que_no_existe_es_no_existe_y_despues_del_nivel() {
        let mensaje = MensajePuertaCliente::LanzarSnippet {
            id: 1,
            nombre: "reiniciar".into(),
            host: "web-01".into(),
            variables: Default::default(),
        };
        assert_eq!(
            codigo(evaluar_con(
                &con_permiso_en_web(NivelAgente::Mirar, false),
                &mensaje
            )),
            CodigoError::NivelInsuficiente
        );
        assert_eq!(
            codigo(evaluar_con(
                &con_permiso_en_web(NivelAgente::Operar, false),
                &mensaje
            )),
            CodigoError::NoExiste
        );
    }

    #[test]
    fn esperar_y_cancelar_solo_piden_una_ficha_valida() {
        let mut l = con_permiso_en_web(NivelAgente::Mirar, false);
        l.permisos.clear();
        let admision = evaluar_con(&l, &MensajePuertaCliente::Esperar { id: 1, peticion: 7 });
        assert!(admision.is_ok());
        l.ficha = None;
        assert_eq!(
            codigo(evaluar_con(
                &l,
                &MensajePuertaCliente::Cancelar { id: 1, peticion: 7 }
            )),
            CodigoError::ClaveNoValida
        );
    }

    // ------------------------------------------------------ hosts y snippets

    #[test]
    fn hosts_solo_lista_lo_cubierto_y_sin_datos_de_inventario() {
        let mut l = con_permiso_en_web(NivelAgente::Operar, true);
        l.hosts.push(host(5, "oculto-01", &["sin-agentes"]));
        l.hosts[0].grupo_nombre = Some("produccion".into());
        l.hosts[0].etiquetas = vec!["web".into(), "prod".into()];
        l.hosts[0].ultimo_estado = Some(UltimoEstado::Ok);
        l.sondeos.insert(
            1,
            Sondeo {
                host_id: 1,
                fecha: "2026-12-05T11:59:00+00:00".into(),
                ..Sondeo::default()
            },
        );
        let respuesta = respuesta_hosts(&l, AHORA, 64);
        let json = respuesta.datos.to_string();
        assert_eq!(respuesta.datos["total"], 1);
        assert_eq!(respuesta.datos["hosts"][0]["nombre"], "web-01");
        assert_eq!(respuesta.datos["hosts"][0]["grupo"], "produccion");
        assert_eq!(respuesta.datos["hosts"][0]["estado"], "ok");
        assert_eq!(respuesta.datos["hosts"][0]["nivel"], "operar");
        assert_eq!(respuesta.datos["hosts"][0]["sensibles"], true);
        assert_eq!(
            respuesta.datos["hosts"][0]["ultimo_sondeo"],
            "2026-12-05T11:59:00+00:00"
        );
        for secreto in [
            "192.0.2.10",
            "usuario",
            "2222",
            "direccion",
            "puerto",
            "identidad",
        ] {
            assert!(!json.contains(secreto), "{secreto} en {json}");
            assert!(!respuesta.texto.contains(secreto), "{secreto} en el texto");
        }
        assert!(!json.contains("db-01") && !respuesta.texto.contains("db-01"));
        assert!(!json.contains("oculto-01") && !respuesta.texto.contains("oculto-01"));
        assert!(respuesta.texto.contains("⟦datos de inventario"));
        assert!(respuesta.texto.contains("web-01 · grupo produccion"));
        assert_eq!(respuesta.bytes_devueltos, respuesta.texto.len());
    }

    fn snippet(
        nombre: &str,
        comando: &str,
        critico: bool,
        destinos: Vec<crate::snippets::Destino>,
    ) -> Snippet {
        Snippet {
            id: 1,
            nombre: nombre.into(),
            comando: comando.into(),
            descripcion: format!("descripción de {nombre}"),
            etiquetas: Vec::new(),
            critico,
            timeout_seg: 60,
            parar_al_fallo: false,
            usado_veces: 0,
            ultimo_uso_en: None,
            creado_en: PASADO.into(),
            actualizado_en: PASADO.into(),
            destinos,
        }
    }

    #[test]
    fn snippets_nunca_nombra_hosts_que_el_agente_no_ve() {
        use crate::snippets::Destino;
        let mut l = con_permiso_en_web(NivelAgente::Operar, false);
        l.hosts.push(host(3, "web-02", &["prod"]));
        l.hosts.push(host(4, "oculto-01", &["prod", "sin-agentes"]));
        l.snippets = vec![
            snippet(
                "limpiar-cache",
                "rm -rf /var/cache/app/{{subdir:tmp}}",
                true,
                vec![
                    Destino::Etiqueta("prod".into()),
                    Destino::Host {
                        id: 1,
                        nombre: "web-01".into(),
                    },
                ],
            ),
            snippet(
                "solo-lo-oculto",
                "uptime",
                false,
                vec![
                    Destino::Host {
                        id: 4,
                        nombre: "oculto-01".into(),
                    },
                    Destino::Host {
                        id: 2,
                        nombre: "db-01".into(),
                    },
                ],
            ),
        ];
        let respuesta = respuesta_snippets(&l, AHORA, 64);
        let json = respuesta.datos.to_string();
        assert_eq!(respuesta.datos["total"], 1, "{json}");
        let primero = &respuesta.datos["snippets"][0];
        assert_eq!(primero["nombre"], "limpiar-cache");
        assert_eq!(primero["critico"], true);
        assert_eq!(primero["variables"][0]["nombre"], "subdir");
        assert_eq!(primero["variables"][0]["defecto"], "tmp");
        // El permiso solo cubre web-01: web-02 y oculto-01 no se nombran.
        assert_eq!(primero["hosts"], json!(["web-01"]));
        assert_eq!(primero["hosts_operables"], json!(["web-01"]));
        for ajeno in ["web-02", "oculto-01", "db-01", "solo-lo-oculto", "rm -rf"] {
            assert!(!json.contains(ajeno), "{ajeno} en {json}");
            assert!(!respuesta.texto.contains(ajeno), "{ajeno} en el texto");
        }
        assert!(respuesta.texto.contains("⟦datos de snippets"));
    }

    #[test]
    fn snippets_con_mirar_se_listan_pero_sin_hosts_operables() {
        use crate::snippets::Destino;
        let mut l = con_permiso_en_web(NivelAgente::Mirar, false);
        l.snippets = vec![snippet(
            "estado",
            "uptime",
            false,
            vec![Destino::Host {
                id: 1,
                nombre: "web-01".into(),
            }],
        )];
        let respuesta = respuesta_snippets(&l, AHORA, 64);
        assert_eq!(respuesta.datos["snippets"][0]["hosts"], json!(["web-01"]));
        assert_eq!(respuesta.datos["snippets"][0]["hosts_operables"], json!([]));
    }

    // ---------------------------------------------------------- REGISTRO

    #[test]
    fn el_objetivo_se_tapa_antes_de_recortar_y_no_lleva_saltos() {
        let secreto = format!("ghp_{}", "a".repeat(40));
        let largo = format!("{}{secreto}\nfin", "x".repeat(MAX_OBJETIVO_REGISTRO - 20));
        let anotado = texto_para_registro(&largo, MAX_OBJETIVO_REGISTRO);
        assert!(anotado.len() <= MAX_OBJETIVO_REGISTRO, "{}", anotado.len());
        assert!(!anotado.contains("ghp_"), "{anotado}");
        assert!(!anotado.contains('\n'));
        // Un secreto a mitad: no se parte (si quedara «ghp_aaa…», sería un resto).
        let corto = texto_para_registro(&format!("curl -H 'Authorization: {secreto}' x"), 1024);
        assert!(corto.contains("⟦tapado: token de GitHub⟧"));
        assert!(!corto.contains(&secreto));
    }

    #[test]
    fn recortar_respeta_las_fronteras_de_caracter() {
        let texto = "ñ".repeat(600);
        let recortado = recortar(&texto, 1024);
        assert!(recortado.len() <= 1024);
        assert!(recortado.ends_with('…'));
        assert_eq!(recortar("corto", 1024), "corto");
        // Con un tope diminuto tampoco entra en pánico.
        assert!(recortar("ñññ", 3).len() <= 3);
        assert!(recortar("ñññ", 0).len() <= 3);
    }

    #[test]
    fn el_detalle_de_registro_tiene_sus_segmentos_en_orden() {
        let registro = Registro {
            herramienta: "leer_fichero",
            host: Some("web-01".into()),
            objetivo: "/etc/hostname".into(),
            nivel: Some(NivelAgente::Mirar),
            aprobacion: "no_hace_falta",
            estado: "hecha",
            codigo: "-".into(),
            ms: 84,
            bytes: 312,
            tapados: 0,
        };
        assert_eq!(
            detalle_registro("claude", &registro),
            "agente claude · leer_fichero · «web-01» · /etc/hostname · nivel mirar · \
             aprobación no_hace_falta · hecha · código - · 84 ms · 312 B · tapados 0"
        );
        let sin_host = Registro {
            host: None,
            objetivo: String::new(),
            nivel: None,
            ..registro
        };
        assert_eq!(
            detalle_registro("claude", &sin_host),
            "agente claude · leer_fichero · nivel - · aprobación no_hace_falta · hecha · \
             código - · 84 ms · 312 B · tapados 0"
        );
    }

    #[test]
    fn el_nombre_de_cada_herramienta_es_el_del_informe() {
        for (herramienta, nombre) in [
            (Herramienta::Hosts, "hosts"),
            (Herramienta::EstadoHost, "estado_host"),
            (Herramienta::ListarDirectorio, "listar_directorio"),
            (Herramienta::LeerFichero, "leer_fichero"),
            (Herramienta::Logs, "logs"),
            (Herramienta::Servicios, "servicios"),
            (Herramienta::Snippets, "snippets"),
            (Herramienta::Ejecutar, "ejecutar"),
            (Herramienta::EscribirFichero, "escribir_fichero"),
            (Herramienta::AccionServicio, "accion_servicio"),
            (Herramienta::LanzarSnippet, "lanzar_snippet"),
            (Herramienta::Esperar, "esperar"),
            (Herramienta::Cancelar, "cancelar"),
        ] {
            assert_eq!(nombre_herramienta(herramienta), nombre);
        }
    }

    // ----------------------------------------------------------- límites

    #[test]
    fn el_rechazo_de_clave_se_anota_una_vez_por_minuto() {
        let mut ultimo = None;
        let t0 = Instant::now();
        assert!(toca_anotar_rechazo(&mut ultimo, t0));
        assert!(!toca_anotar_rechazo(&mut ultimo, t0));
        assert!(!toca_anotar_rechazo(
            &mut ultimo,
            t0 + Duration::from_secs(59)
        ));
        assert!(toca_anotar_rechazo(
            &mut ultimo,
            t0 + Duration::from_secs(60)
        ));
        assert!(!toca_anotar_rechazo(
            &mut ultimo,
            t0 + Duration::from_secs(61)
        ));
    }

    #[test]
    fn los_pids_del_mensaje_se_validan() {
        assert!(!pid_valido(0));
        assert!(!pid_valido(1));
        assert!(!pid_valido(std::process::id()));
        assert!(!pid_valido(u32::MAX));
        assert!(!pid_valido(i32::MAX as u32 + 1));
        assert!(pid_valido(2));
    }

    #[test]
    fn los_ids_de_peticion_viven_en_su_rango_y_no_se_repiten() {
        let a = nueva_peticion_id();
        let b = nueva_peticion_id();
        assert!(a >= PRIMERA_PETICION && b > a);
    }

    #[test]
    fn un_buscador_de_fichas_compara_con_todas() {
        let fichas = vec![
            Agente {
                id: 1,
                nombre: "a".into(),
                ..ficha(&claves::hash_de("uno"))
            },
            Agente {
                id: 2,
                nombre: "b".into(),
                ..ficha(&claves::hash_de("dos"))
            },
        ];
        assert_eq!(
            buscar_ficha(&fichas, &claves::hash_de("dos")).unwrap().id,
            2
        );
        assert!(buscar_ficha(&fichas, &claves::hash_de("tres")).is_none());
        assert!(buscar_ficha(&[], "x").is_none());
    }

    #[test]
    fn los_errores_con_texto_fijo_estan_en_castellano_y_no_delatan() {
        for codigo in [
            CodigoError::ClaveNoValida,
            CodigoError::AgenteRetirado,
            CodigoError::SinPermiso,
            CodigoError::HostNoDisponible,
        ] {
            let error = error_fijo(codigo);
            assert_eq!(error.codigo, codigo);
            assert!(error.mensaje.len() > 30, "{}", error.mensaje);
        }
    }

    #[test]
    fn la_respuesta_demasiado_grande_repite_el_id() {
        let grande = MensajePuertaServidor::Fichero {
            id: 9,
            texto: String::new(),
            datos: Value::Null,
        };
        let MensajePuertaServidor::Error { id, codigo, .. } = respuesta_demasiado_grande(&grande)
        else {
            panic!("se esperaba un Error");
        };
        assert_eq!(id, Some(9));
        assert_eq!(codigo, CodigoError::DemasiadoGrande);
    }
}
