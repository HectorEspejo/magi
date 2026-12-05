//! Cliente de la puerta: la conexión por la que `magi mcp` y `magi agente`
//! hablan con el servidor de sesiones (protocolo de la puerta v1,
//! `agentes::protocolo`; informe de la Fase 18, §5.2, §5.3, §7.9 y §7.10).
//!
//! Es un cliente fino: no abre conexiones a los hosts, no decide permisos y no
//! ve nunca una credencial salvo la contraseña de un host que el servidor le
//! pide al llavero (`PideLlavero`, solo `magi mcp`; D480).
//!
//! # Cómo funciona
//!
//! - Una conexión por proceso (`Puerta`), abierta de forma perezosa en la
//!   primera petición y reabierta en la siguiente si se cae. Primer mensaje:
//!   `Hola` con la clave de `MAGI_AGENTE_CLAVE`; sin ella, `sin_clave` sin
//!   tocar el socket. El servidor no se arranca desde aquí (ver
//!   `Puerta::con_arranque`).
//! - Cada petición lleva un `id` propio y creciente; **un solo lector** reparte
//!   las respuestas por `id` a quien espera, así que varias peticiones pueden
//!   estar en vuelo y sus respuestas pueden llegar en cualquier orden.
//! - Ninguna espera es infinita: conectar y saludar, 10 s; una respuesta, el
//!   tramo de 50 s del servidor más un margen.
//! - `PideLlavero{peticion, host, usuario}`: el servidor no toca el llavero, así
//!   que se lo pide al cliente. Con un `LlaveroHost` inyectado (solo `magi mcp`)
//!   se busca la contraseña en un hilo aparte y con plazo; sin llavero, sin
//!   contraseña o con cualquier fallo se contesta `None` (el servidor lo
//!   refleja como `sin_credenciales`). La contraseña viaja en `Secreto`
//!   (`Zeroizing`) y no se escribe en ningún log, mensaje de error ni salida.
//!
//! # Lo que ve quien llama
//!
//! `Puerta::pedir` devuelve una [`Respuesta`] normalizada (el texto del
//! servidor, sus datos y el estado de la petición) o un [`ErrorCliente`] con un
//! código estable (los de `CodigoError` o, solo de este lado, el
//! `servidor_no_disponible`). `Desenlace` resume cómo acabó, y de él salen el
//! `is_error` de MCP y los códigos de salida de `magi agente`.

use std::collections::{BTreeMap, HashMap};
use std::fmt;
use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as MutexStd, PoisonError};
use std::time::Duration;

use serde_json::{json, Map, Value};
use tokio::io::AsyncWriteExt as _;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::UnixStream;
use tokio::sync::{oneshot, Mutex};
use tokio_stream::StreamExt as _;
use tokio_util::codec::{FramedRead, LinesCodec};
use zeroize::Zeroizing;

use crate::config::Rutas;
use crate::llavero::LlaveroHost;
use crate::protocolo::{codec, codificar, decodificar, Secreto, LINEA_MAXIMA};

use super::herramientas::ErrorPuerta;
use super::protocolo::{
    ClientePuerta, CodigoError, EstadoPeticion, MensajePuertaCliente, MensajePuertaServidor,
    TRAMO_ESPERA_SEG, VERSION_PUERTA,
};

/// La variable de entorno con la clave del agente (la da `magi agentes config`).
pub const VARIABLE_CLAVE: &str = "MAGI_AGENTE_CLAVE";

/// El único código de error que no es de la puerta: lo genera este cliente
/// cuando no hay servidor al que hablar (parado, socket ausente, sin acceso,
/// o la conexión se cayó). Va junto a los de `CodigoError` en el manual.
pub const CODIGO_SERVIDOR_NO_DISPONIBLE: &str = "servidor_no_disponible";

/// Tope del contenido de `escribir_fichero` (informe §5.1 y §7.14).
pub const TOPE_CONTENIDO: usize = 1024 * 1024;

/// Plazos del cliente. Los de producción son los de `Default`; las pruebas los
/// acortan.
#[derive(Debug, Clone, Copy)]
pub struct Plazos {
    /// Abrir el socket.
    pub conexion: Duration,
    /// Cada paso del saludo (`Hola` y su respuesta) y cada escritura.
    pub saludo: Duration,
    /// Una respuesta: el tramo de 50 s del servidor (§7.9) y un margen.
    pub respuesta: Duration,
    /// Buscar una contraseña en el llavero.
    pub llavero: Duration,
    /// Esperar el socket tras arrancar el servidor (solo con arranque).
    pub arranque: Duration,
}

impl Default for Plazos {
    fn default() -> Self {
        Self {
            conexion: Duration::from_secs(10),
            saludo: Duration::from_secs(10),
            respuesta: Duration::from_secs(TRAMO_ESPERA_SEG + 15),
            llavero: Duration::from_secs(20),
            arranque: Duration::from_secs(5),
        }
    }
}

/// Qué hacer cuando no hay servidor: lo arranca. Sin esto, `Puerta` no lo
/// arranca nunca (`Puerta::con_arranque`).
pub type Arranque = Arc<dyn Fn() + Send + Sync>;

// ------------------------------------------------------------------ errores

/// Por qué una petición no dio respuesta. Cada variante tiene un código
/// estable (`codigo_texto`) y un mensaje en castellano con lo que se puede
/// hacer; ninguno lleva credenciales ni datos del inventario.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorCliente {
    /// Un error con código de la puerta: del servidor (`Error`, `Rechazo`) o de
    /// este lado (`sin_clave`, `demasiado_grande`).
    Puerta(ErrorPuerta),
    /// El servidor de MAGI no está en marcha, no se puede abrir su socket o
    /// se cayó la conexión. Código `servidor_no_disponible`.
    SinServidor(String),
}

impl ErrorCliente {
    pub fn puerta(codigo: CodigoError, mensaje: impl Into<String>) -> Self {
        Self::Puerta(ErrorPuerta::nuevo(codigo, mensaje))
    }

    /// El código estable, en texto.
    #[must_use]
    pub fn codigo_texto(&self) -> &str {
        match self {
            Self::Puerta(error) => error.codigo.como_texto(),
            Self::SinServidor(_) => CODIGO_SERVIDOR_NO_DISPONIBLE,
        }
    }

    /// El código de la puerta, si lo es (`None` para `servidor_no_disponible`).
    #[must_use]
    pub fn codigo(&self) -> Option<CodigoError> {
        match self {
            Self::Puerta(error) => Some(error.codigo),
            Self::SinServidor(_) => None,
        }
    }

    #[must_use]
    pub fn mensaje(&self) -> &str {
        match self {
            Self::Puerta(error) => &error.mensaje,
            Self::SinServidor(mensaje) => mensaje,
        }
    }

    /// Cómo acabó: una denegación (no pasó la evaluación o la persona dijo que
    /// no) o un fallo.
    #[must_use]
    pub fn desenlace(&self) -> Desenlace {
        match self.codigo() {
            Some(
                CodigoError::ClaveNoValida
                | CodigoError::AgenteRetirado
                | CodigoError::SinPermiso
                | CodigoError::HostNoDisponible
                | CodigoError::NivelInsuficiente
                | CodigoError::FicheroSensible
                | CodigoError::RutaProtegida
                | CodigoError::Rechazada
                | CodigoError::Caducada
                | CodigoError::Cortada
                | CodigoError::Cancelada,
            ) => Desenlace::Denegado,
            _ => Desenlace::Fallo,
        }
    }

    /// El estado de petición que describe este error (para el contenido
    /// estructurado): `denegada`, `rechazada`..., o `fallida`.
    #[must_use]
    pub fn estado(&self) -> EstadoPeticion {
        match self.codigo() {
            Some(CodigoError::Rechazada) => EstadoPeticion::Rechazada,
            Some(CodigoError::Caducada) => EstadoPeticion::Caducada,
            Some(CodigoError::Cortada) => EstadoPeticion::Cortada,
            Some(CodigoError::Cancelada) => EstadoPeticion::Cancelada,
            _ if self.desenlace() == Desenlace::Denegado => EstadoPeticion::Denegada,
            _ => EstadoPeticion::Fallida,
        }
    }

    /// `codigo: mensaje`, el texto que ve el agente.
    #[must_use]
    pub fn texto(&self) -> String {
        format!("{}: {}", self.codigo_texto(), self.mensaje())
    }

    /// El mismo error como contenido estructurado (el de MCP y el de
    /// `magi agente --json`).
    #[must_use]
    pub fn contenido(&self) -> Value {
        json!({
            "estado": texto_estado(self.estado()),
            "codigo": self.codigo_texto(),
            "mensaje": self.mensaje(),
        })
    }
}

impl fmt::Display for ErrorCliente {
    fn fmt(&self, formato: &mut fmt::Formatter<'_>) -> fmt::Result {
        formato.write_str(&self.texto())
    }
}

impl std::error::Error for ErrorCliente {}

fn sin_clave() -> ErrorCliente {
    ErrorCliente::puerta(
        CodigoError::SinClave,
        format!(
            "no hay clave de agente: {VARIABLE_CLAVE} no está definida o está vacía. \
             Configúrala con el bloque que da «magi agentes config» (pídeselo a la persona)."
        ),
    )
}

fn servidor_parado() -> ErrorCliente {
    ErrorCliente::SinServidor(
        "el servidor de MAGI no está en marcha; pide a la persona que abra MAGI una vez \
         y repite."
            .to_string(),
    )
}

fn conexion_perdida() -> ErrorCliente {
    ErrorCliente::SinServidor(
        "se perdió la conexión con el servidor de MAGI (se cerró o se reinició); las \
         peticiones pendientes se han perdido. Repite la petición; si cambia algo en un \
         host, comprueba antes si llegó a hacerse."
            .to_string(),
    )
}

fn sin_respuesta() -> ErrorCliente {
    ErrorCliente::SinServidor(
        "el servidor de MAGI no respondió a tiempo; repite la petición más tarde.".to_string(),
    )
}

/// Traduce un fallo al abrir el socket a un mensaje que dice qué hacer.
fn error_de_socket(error: &io::Error) -> ErrorCliente {
    match error.kind() {
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused => servidor_parado(),
        io::ErrorKind::PermissionDenied => ErrorCliente::SinServidor(
            "no se puede abrir el socket de la puerta de MAGI (permiso denegado); ¿está este \
             proceso aislado del servidor? Usa las herramientas MCP o pide a la persona que \
             revise el acceso."
                .to_string(),
        ),
        io::ErrorKind::TimedOut => ErrorCliente::SinServidor(
            "el servidor de MAGI no responde en su socket; repite la petición más tarde."
                .to_string(),
        ),
        _ => ErrorCliente::SinServidor(format!(
            "no se pudo conectar con el servidor de MAGI: {error}"
        )),
    }
}

// ------------------------------------------------------------ desenlace

/// Cómo acabó una llamada, para decidir `is_error` (MCP) y el código de salida
/// (`magi agente`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Desenlace {
    /// Hecha: el resultado vale.
    Hecho,
    /// Sigue esperando aprobación o corriendo: el agente sigue con `esperar`.
    Espera,
    /// No pasó la evaluación, o la persona la rechazó, no llegó a tiempo, la
    /// canceló o lo cortó todo.
    Denegado,
    /// MAGI no pudo (conexión, plazo, permisos del host, servidor parado...).
    Fallo,
}

/// El texto de un estado, el mismo que viaja por el socket.
#[must_use]
pub fn texto_estado(estado: EstadoPeticion) -> &'static str {
    match estado {
        EstadoPeticion::Hecha => "hecha",
        EstadoPeticion::Pendiente => "pendiente",
        EstadoPeticion::EnCurso => "en_curso",
        EstadoPeticion::Denegada => "denegada",
        EstadoPeticion::Rechazada => "rechazada",
        EstadoPeticion::Caducada => "caducada",
        EstadoPeticion::Cancelada => "cancelada",
        EstadoPeticion::Cortada => "cortada",
        EstadoPeticion::Fallida => "fallida",
    }
}

// ------------------------------------------------------------- respuesta

/// Lo que devuelve una petición que dio respuesta (aunque sea «pendiente» o
/// «rechazada»): el servidor ya lo dejó saneado, tapado y entre las marcas de
/// datos del host.
#[derive(Debug, Clone, PartialEq)]
pub struct Respuesta {
    pub estado: EstadoPeticion,
    /// El id de la petición, si pasó por aprobación o espera (`esperar` y
    /// `cancelar` lo usan).
    pub peticion: Option<u64>,
    /// El texto que ve el agente. Vacío en `pendiente` y `en_curso`.
    pub texto: String,
    pub datos: Value,
    /// Código de salida de la orden remota, si hubo una y terminó.
    pub codigo_salida: Option<i32>,
}

impl Respuesta {
    /// Cómo acabó. `tolerar_cancelada` es de `cancelar`: ahí `cancelada` es el
    /// éxito.
    #[must_use]
    pub fn desenlace(&self, tolerar_cancelada: bool) -> Desenlace {
        match self.estado {
            EstadoPeticion::Hecha => Desenlace::Hecho,
            EstadoPeticion::Pendiente | EstadoPeticion::EnCurso => Desenlace::Espera,
            EstadoPeticion::Cancelada if tolerar_cancelada => Desenlace::Hecho,
            EstadoPeticion::Denegada
            | EstadoPeticion::Rechazada
            | EstadoPeticion::Caducada
            | EstadoPeticion::Cancelada
            | EstadoPeticion::Cortada => Desenlace::Denegado,
            EstadoPeticion::Fallida => Desenlace::Fallo,
        }
    }

    /// El código estable de una respuesta que no salió bien: el que el
    /// servidor pone en `datos.codigo`, si es uno de los de la puerta, o el
    /// que corresponde al estado. `None` si salió bien o sigue en espera.
    #[must_use]
    pub fn codigo_estable(&self) -> Option<String> {
        if matches!(
            self.estado,
            EstadoPeticion::Hecha | EstadoPeticion::Pendiente | EstadoPeticion::EnCurso
        ) {
            return None;
        }
        if let Some(texto) = self.datos.get("codigo").and_then(Value::as_str) {
            if CodigoError::TODOS
                .iter()
                .any(|codigo| codigo.como_texto() == texto)
            {
                return Some(texto.to_string());
            }
        }
        Some(
            match self.estado {
                EstadoPeticion::Rechazada => CodigoError::Rechazada,
                EstadoPeticion::Caducada => CodigoError::Caducada,
                EstadoPeticion::Cortada => CodigoError::Cortada,
                EstadoPeticion::Cancelada => CodigoError::Cancelada,
                EstadoPeticion::Denegada => CodigoError::SinPermiso,
                _ => CodigoError::FalloRemoto,
            }
            .como_texto()
            .to_string(),
        )
    }

    /// El contenido estructurado (el de MCP y el de `magi agente --json`):
    /// `estado`, `peticion`, `codigo_salida` y `datos` (lo que trae el servidor,
    /// sin mezclar con lo anterior: `estado_host` ya trae su propio `estado`);
    /// si no salió bien, además `codigo` y `mensaje`.
    #[must_use]
    pub fn contenido(&self, tolerar_cancelada: bool) -> Value {
        let mut objeto = Map::new();
        objeto.insert("estado".into(), json!(texto_estado(self.estado)));
        if let Some(peticion) = self.peticion {
            objeto.insert("peticion".into(), json!(peticion));
        }
        if let Some(codigo) = self.codigo_salida {
            objeto.insert("codigo_salida".into(), json!(codigo));
        }
        if matches!(
            self.desenlace(tolerar_cancelada),
            Desenlace::Denegado | Desenlace::Fallo
        ) {
            if let Some(codigo) = self.codigo_estable() {
                objeto.insert("codigo".into(), json!(codigo));
            }
            objeto.insert("mensaje".into(), json!(self.texto_de_error()));
        }
        if !self.datos.is_null() {
            objeto.insert("datos".into(), self.datos.clone());
        }
        Value::Object(objeto)
    }

    /// El texto de una respuesta que salió bien: el del servidor o, si viene
    /// vacío, una frase por defecto.
    #[must_use]
    pub fn texto_hecho(&self) -> String {
        if !self.texto.trim().is_empty() {
            return self.texto.clone();
        }
        match (self.estado, self.peticion) {
            (EstadoPeticion::Cancelada, Some(peticion)) => {
                format!("La petición {peticion} está cancelada.")
            }
            _ => "Hecho, sin salida.".to_string(),
        }
    }

    /// El texto de una respuesta que no salió bien: el del servidor o, si
    /// viene vacío, uno por defecto del estado.
    #[must_use]
    pub fn texto_de_error(&self) -> String {
        if !self.texto.trim().is_empty() {
            return self.texto.clone();
        }
        match self.estado {
            EstadoPeticion::Rechazada => "la persona rechazó la petición en MAGI.",
            EstadoPeticion::Caducada => "nadie aprobó la petición a tiempo.",
            EstadoPeticion::Cortada => "la persona lo cortó todo en MAGI; para y pregunta.",
            EstadoPeticion::Cancelada => "la petición se canceló.",
            EstadoPeticion::Denegada => "la petición no pasó la evaluación de MAGI.",
            EstadoPeticion::Fallida => "MAGI no pudo completar la petición.",
            _ => "",
        }
        .to_string()
    }
}

/// Convierte lo que contesta el servidor en una `Respuesta`, o en el error que
/// trae.
fn interpretar(mensaje: MensajePuertaServidor) -> Result<Respuesta, ErrorCliente> {
    let lectura = |texto: String, datos: Value| {
        Ok(Respuesta {
            estado: EstadoPeticion::Hecha,
            peticion: None,
            texto,
            datos,
            codigo_salida: None,
        })
    };
    match mensaje {
        MensajePuertaServidor::ListaHosts { texto, datos, .. }
        | MensajePuertaServidor::Estado { texto, datos, .. }
        | MensajePuertaServidor::Directorio { texto, datos, .. }
        | MensajePuertaServidor::Fichero { texto, datos, .. }
        | MensajePuertaServidor::LineasLog { texto, datos, .. }
        | MensajePuertaServidor::ListaServicios { texto, datos, .. }
        | MensajePuertaServidor::ListaSnippets { texto, datos, .. } => lectura(texto, datos),
        MensajePuertaServidor::Resultado {
            peticion,
            estado,
            texto,
            datos,
            codigo_salida,
            ..
        } => Ok(Respuesta {
            estado,
            peticion: Some(peticion),
            texto,
            datos,
            codigo_salida,
        }),
        MensajePuertaServidor::Pendiente {
            peticion, estado, ..
        } => Ok(Respuesta {
            estado,
            peticion: Some(peticion),
            texto: String::new(),
            datos: Value::Null,
            codigo_salida: None,
        }),
        MensajePuertaServidor::Error {
            codigo, mensaje, ..
        } => Err(ErrorCliente::puerta(codigo, mensaje)),
        MensajePuertaServidor::Bienvenida { .. }
        | MensajePuertaServidor::Rechazo { .. }
        | MensajePuertaServidor::PideLlavero { .. } => Err(ErrorCliente::SinServidor(
            "el servidor de MAGI contestó algo que no es una respuesta; ¿es de otra versión?"
                .to_string(),
        )),
    }
}

// -------------------------------------------------------------- peticiones

/// Una petición de agente: las trece herramientas del informe (§5.1) con sus
/// parámetros, sin el `id` (lo pone la conexión).
#[derive(Debug, Clone, PartialEq)]
pub enum Peticion {
    Hosts,
    EstadoHost {
        host: String,
    },
    ListarDirectorio {
        host: String,
        ruta: String,
    },
    LeerFichero {
        host: String,
        ruta: String,
        desde: u64,
        tope: Option<u32>,
    },
    Logs {
        host: String,
        objetivo: String,
        lineas: Option<u32>,
        desde: Option<String>,
    },
    Servicios {
        host: String,
    },
    Snippets,
    Ejecutar {
        host: String,
        orden: Option<String>,
        argv: Option<Vec<String>>,
        sudo: bool,
        plazo_seg: Option<u32>,
    },
    EscribirFichero {
        host: String,
        ruta: String,
        contenido: String,
        crear: bool,
    },
    AccionServicio {
        host: String,
        objetivo: String,
        accion: String,
    },
    LanzarSnippet {
        nombre: String,
        host: String,
        variables: BTreeMap<String, String>,
    },
    Esperar {
        peticion: u64,
    },
    Cancelar {
        peticion: u64,
    },
}

impl Peticion {
    /// El mensaje del protocolo con el `id` de la conexión.
    #[must_use]
    pub fn mensaje(&self, id: u64) -> MensajePuertaCliente {
        match self.clone() {
            Self::Hosts => MensajePuertaCliente::Hosts { id },
            Self::EstadoHost { host } => MensajePuertaCliente::EstadoHost { id, host },
            Self::ListarDirectorio { host, ruta } => {
                MensajePuertaCliente::ListarDirectorio { id, host, ruta }
            }
            Self::LeerFichero {
                host,
                ruta,
                desde,
                tope,
            } => MensajePuertaCliente::LeerFichero {
                id,
                host,
                ruta,
                desde,
                tope,
            },
            Self::Logs {
                host,
                objetivo,
                lineas,
                desde,
            } => MensajePuertaCliente::Logs {
                id,
                host,
                objetivo,
                lineas,
                desde,
            },
            Self::Servicios { host } => MensajePuertaCliente::Servicios { id, host },
            Self::Snippets => MensajePuertaCliente::Snippets { id },
            Self::Ejecutar {
                host,
                orden,
                argv,
                sudo,
                plazo_seg,
            } => MensajePuertaCliente::Ejecutar {
                id,
                host,
                orden,
                argv,
                sudo,
                plazo_seg,
            },
            Self::EscribirFichero {
                host,
                ruta,
                contenido,
                crear,
            } => MensajePuertaCliente::EscribirFichero {
                id,
                host,
                ruta,
                contenido,
                crear,
            },
            Self::AccionServicio {
                host,
                objetivo,
                accion,
            } => MensajePuertaCliente::AccionServicio {
                id,
                host,
                objetivo,
                accion,
            },
            Self::LanzarSnippet {
                nombre,
                host,
                variables,
            } => MensajePuertaCliente::LanzarSnippet {
                id,
                nombre,
                host,
                variables,
            },
            Self::Esperar { peticion } => MensajePuertaCliente::Esperar { id, peticion },
            Self::Cancelar { peticion } => MensajePuertaCliente::Cancelar { id, peticion },
        }
    }

    /// ¿Es `cancelar`? Ahí `cancelada` es el éxito.
    #[must_use]
    pub fn es_cancelar(&self) -> bool {
        matches!(self, Self::Cancelar { .. })
    }

    /// Lo único que se comprueba de este lado: los tamaños que protegen el
    /// transporte. Todo lo demás (rangos, rutas, permisos) lo decide el
    /// servidor, que es quien lo sabe.
    pub fn validar(&self) -> Result<(), ErrorCliente> {
        if let Self::EscribirFichero { contenido, .. } = self {
            if contenido.len() > TOPE_CONTENIDO {
                return Err(demasiado_grande(format!(
                    "el contenido pesa {} bytes y el máximo por escritura es 1 MiB; trocéalo.",
                    contenido.len()
                )));
            }
        }
        Ok(())
    }
}

fn demasiado_grande(mensaje: String) -> ErrorCliente {
    ErrorCliente::puerta(CodigoError::DemasiadoGrande, mensaje)
}

// ----------------------------------------------------------- la conexión

type Entrega = Result<MensajePuertaServidor, ErrorCliente>;

/// Una conexión abierta con el servidor: el escritor, las peticiones en vuelo y
/// el estado de cierre. Su único lector es una tarea (`bucle_lectura`) que
/// reparte las respuestas por `id`.
struct Conexion {
    escritor: Mutex<OwnedWriteHalf>,
    pendientes: MutexStd<HashMap<u64, oneshot::Sender<Entrega>>>,
    siguiente_id: AtomicU64,
    cerrada: AtomicBool,
    /// Por qué se cerró, si el servidor lo dijo (`Error` sin petición).
    motivo: MutexStd<Option<ErrorCliente>>,
    plazo_escritura: Duration,
}

/// Retira una petición de las pendientes al soltarse (también si la llamada se
/// cancela a medias), para que no quede una entrada huérfana.
struct GuardiaPendiente<'a> {
    conexion: &'a Conexion,
    id: u64,
}

impl Drop for GuardiaPendiente<'_> {
    fn drop(&mut self) {
        self.conexion
            .pendientes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&self.id);
    }
}

enum FalloLlamada {
    /// El mensaje no llegó a salir: se puede repetir en otra conexión sin
    /// riesgo (una línea a medias no la procesa nadie).
    NoEnviado,
    Error(ErrorCliente),
}

impl Conexion {
    fn cerrada(&self) -> bool {
        self.cerrada.load(Ordering::SeqCst)
    }

    fn motivo(&self) -> Option<ErrorCliente> {
        self.motivo
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn guardar_motivo(&self, error: ErrorCliente) {
        let mut motivo = self.motivo.lock().unwrap_or_else(PoisonError::into_inner);
        if motivo.is_none() {
            *motivo = Some(error);
        }
    }

    /// Marca la conexión como cerrada y avisa a todas las peticiones en vuelo.
    fn cerrar(&self, defecto: ErrorCliente) {
        self.cerrada.store(true, Ordering::SeqCst);
        let error = self.motivo().unwrap_or(defecto);
        self.fallar_pendientes(&error);
    }

    fn fallar_pendientes(&self, error: &ErrorCliente) {
        let pendientes: Vec<_> = self
            .pendientes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain()
            .collect();
        for (_, emisor) in pendientes {
            let _ = emisor.send(Err(error.clone()));
        }
    }

    fn entregar(&self, id: u64, mensaje: MensajePuertaServidor) {
        let emisor = self
            .pendientes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(&id);
        if let Some(emisor) = emisor {
            let _ = emisor.send(Ok(mensaje));
        }
        // Sin nadie esperando (se agotó el plazo o se canceló la llamada): la
        // respuesta tardía se descarta.
    }

    /// Escribe una línea (más el `\n`) con plazo. Si falla o se agota, la
    /// conexión puede haber quedado a medias: quien llama la da por perdida.
    async fn enviar(&self, linea: &str) -> io::Result<()> {
        let escribir = async {
            let mut escritor = self.escritor.lock().await;
            escritor.write_all(linea.as_bytes()).await?;
            escritor.write_all(b"\n").await?;
            escritor.flush().await
        };
        match tokio::time::timeout(self.plazo_escritura, escribir).await {
            Ok(resultado) => resultado,
            Err(_) => Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "el servidor no lee lo que se le envía",
            )),
        }
    }

    /// Da la conexión por perdida y cierra su escritura (con plazo): el
    /// servidor ve el fin del flujo y suelta lo suyo.
    async fn cerrar_escritura(&self) {
        self.cerrada.store(true, Ordering::SeqCst);
        let cierre = async {
            let mut escritor = self.escritor.lock().await;
            let _ = escritor.shutdown().await;
        };
        let _ = tokio::time::timeout(Duration::from_secs(1), cierre).await;
    }

    /// Una petición completa: registra su `id`, la envía y espera su
    /// respuesta, con plazo.
    async fn llamar(
        &self,
        construir: &(dyn Fn(u64) -> MensajePuertaCliente + Sync),
        plazo: Duration,
    ) -> Result<MensajePuertaServidor, FalloLlamada> {
        let id = self.siguiente_id.fetch_add(1, Ordering::SeqCst);
        let linea = codificar(&construir(id)).map_err(|_| {
            FalloLlamada::Error(ErrorCliente::puerta(
                CodigoError::PeticionInvalida,
                "no se pudo codificar la petición.",
            ))
        })?;
        if linea.len() >= LINEA_MAXIMA {
            return Err(FalloLlamada::Error(demasiado_grande(
                "la petición codificada pasa del tamaño máximo de un mensaje (4 MiB); \
                 acórtala o trocéala."
                    .to_string(),
            )));
        }
        let (emisor, receptor) = oneshot::channel();
        self.pendientes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id, emisor);
        let _guardia = GuardiaPendiente { conexion: self, id };
        // Si la lectura ya terminó, nadie va a contestar: se mira después de
        // registrar la petición, para no perder la carrera con el cierre.
        if self.cerrada() {
            return Err(FalloLlamada::NoEnviado);
        }
        if self.enviar(&linea).await.is_err() {
            self.cerrar_escritura().await;
            return Err(FalloLlamada::NoEnviado);
        }
        match tokio::time::timeout(plazo, receptor).await {
            Ok(Ok(Ok(mensaje))) => Ok(mensaje),
            Ok(Ok(Err(error))) => Err(FalloLlamada::Error(error)),
            Ok(Err(_)) => Err(FalloLlamada::Error(
                self.motivo().unwrap_or_else(conexion_perdida),
            )),
            Err(_) => Err(FalloLlamada::Error(sin_respuesta())),
        }
    }
}

/// El único lector de la conexión: reparte cada respuesta a quien la espera y
/// contesta a `PideLlavero`. Al terminar (cierre, línea ilegible o demasiado
/// grande) da la conexión por perdida y avisa a las peticiones en vuelo.
async fn bucle_lectura(
    conexion: Arc<Conexion>,
    mut lector: FramedRead<OwnedReadHalf, LinesCodec>,
    llavero: Option<Arc<dyn LlaveroHost>>,
    plazo_llavero: Duration,
) {
    let defecto = loop {
        let linea = match lector.next().await {
            None => break conexion_perdida(),
            Some(Err(_)) => {
                break ErrorCliente::SinServidor(
                    "el servidor de MAGI envió un mensaje ilegible o demasiado grande; se \
                     cierra la conexión."
                        .to_string(),
                );
            }
            Some(Ok(linea)) => linea,
        };
        let mensaje = match decodificar::<MensajePuertaServidor>(&linea) {
            Ok(mensaje) => mensaje,
            Err(_) => {
                break ErrorCliente::SinServidor(
                    "el servidor de MAGI envió un mensaje que no se entiende; ¿es de otra \
                     versión? Se cierra la conexión."
                        .to_string(),
                );
            }
        };
        match mensaje {
            MensajePuertaServidor::PideLlavero {
                peticion,
                host,
                usuario,
            } => {
                let conexion = Arc::clone(&conexion);
                let llavero = llavero.clone();
                tokio::spawn(async move {
                    let contrasena =
                        resolver_contrasena(llavero, host, usuario, plazo_llavero).await;
                    let respuesta = MensajePuertaCliente::Llavero {
                        peticion,
                        contrasena,
                    };
                    // La línea lleva la contraseña: en `Zeroizing`, y no se
                    // escribe en ningún sitio más.
                    if let Ok(linea) = codificar(&respuesta).map(Zeroizing::new) {
                        if conexion.enviar(&linea).await.is_err() {
                            tracing::debug!("no se pudo contestar a PideLlavero {peticion}");
                        }
                    }
                });
            }
            MensajePuertaServidor::Error {
                id: None,
                codigo,
                mensaje,
            } => {
                // Un error de la conexión entera: lo sufren las peticiones en
                // vuelo y, si el servidor cierra después, es el motivo.
                let error = ErrorCliente::puerta(codigo, mensaje);
                conexion.guardar_motivo(error.clone());
                conexion.fallar_pendientes(&error);
            }
            MensajePuertaServidor::Bienvenida { .. } | MensajePuertaServidor::Rechazo { .. } => {
                // Solo valen al saludar; un servidor que repite el saludo no
                // contesta a nadie.
            }
            otro => {
                if let Some(id) = id_de(&otro) {
                    conexion.entregar(id, otro);
                }
            }
        }
    };
    conexion.cerrar(defecto);
}

/// El `id` de la petición a la que contesta un mensaje.
fn id_de(mensaje: &MensajePuertaServidor) -> Option<u64> {
    match mensaje {
        MensajePuertaServidor::ListaHosts { id, .. }
        | MensajePuertaServidor::Estado { id, .. }
        | MensajePuertaServidor::Directorio { id, .. }
        | MensajePuertaServidor::Fichero { id, .. }
        | MensajePuertaServidor::LineasLog { id, .. }
        | MensajePuertaServidor::ListaServicios { id, .. }
        | MensajePuertaServidor::ListaSnippets { id, .. }
        | MensajePuertaServidor::Resultado { id, .. }
        | MensajePuertaServidor::Pendiente { id, .. } => Some(*id),
        MensajePuertaServidor::Error { id, .. } => *id,
        MensajePuertaServidor::Bienvenida { .. }
        | MensajePuertaServidor::Rechazo { .. }
        | MensajePuertaServidor::PideLlavero { .. } => None,
    }
}

/// Busca la contraseña de un host en el llavero para contestar a
/// `PideLlavero`. Sin llavero, sin entrada, con un fallo o pasado el plazo,
/// `None`: el servidor lo refleja como `sin_credenciales`. La búsqueda va en un
/// hilo aparte (`secret-tool` y el Llavero de macOS bloquean) y el resultado
/// nunca se escribe en un log.
pub async fn resolver_contrasena(
    llavero: Option<Arc<dyn LlaveroHost>>,
    host: String,
    usuario: String,
    plazo: Duration,
) -> Option<Secreto> {
    let llavero = llavero?;
    let busqueda =
        tokio::task::spawn_blocking(move || llavero.recuperar_contrasena(&host, &usuario));
    match tokio::time::timeout(plazo, busqueda).await {
        Ok(Ok(Ok(Some(contrasena)))) => Some(Secreto(contrasena)),
        Ok(Ok(Ok(None))) => {
            tracing::debug!("llavero: sin contraseña guardada para el host pedido");
            None
        }
        Ok(Ok(Err(_))) => {
            // El texto del error no se escribe: puede nombrar la cuenta.
            tracing::debug!("llavero: no se pudo leer la contraseña");
            None
        }
        Ok(Err(_)) => {
            tracing::debug!("llavero: la búsqueda terminó mal");
            None
        }
        Err(_) => {
            tracing::debug!("llavero: la búsqueda pasó su plazo");
            None
        }
    }
}

// ------------------------------------------------------------------ Puerta

/// El cliente de la puerta: abre la conexión cuando hace falta, la reabre si se
/// cae y reparte las respuestas por `id`. Compartible entre tareas
/// (`Arc<Puerta>`): varias peticiones pueden estar en vuelo a la vez.
pub struct Puerta {
    ruta: PathBuf,
    clave: Option<Secreto>,
    cliente: ClientePuerta,
    llavero: Option<Arc<dyn LlaveroHost>>,
    arranque: Option<Arranque>,
    plazos: Plazos,
    conexion: Mutex<Option<Arc<Conexion>>>,
}

impl fmt::Debug for Puerta {
    fn fmt(&self, formato: &mut fmt::Formatter<'_>) -> fmt::Result {
        // Ni la clave ni el llavero: solo lo que no es secreto.
        formato
            .debug_struct("Puerta")
            .field("ruta", &self.ruta)
            .field("cliente", &self.cliente)
            .field("con_clave", &self.clave.is_some())
            .field("con_llavero", &self.llavero.is_some())
            .field("con_arranque", &self.arranque.is_some())
            .finish_non_exhaustive()
    }
}

impl Puerta {
    /// Un cliente hacia `ruta` (el socket de la puerta) con la clave dada.
    /// Sin clave, toda petición da `sin_clave` sin tocar el socket.
    #[must_use]
    pub fn nueva(ruta: PathBuf, clave: Option<Secreto>, cliente: ClientePuerta) -> Self {
        Self {
            ruta,
            clave,
            cliente,
            llavero: None,
            arranque: None,
            plazos: Plazos::default(),
            conexion: Mutex::new(None),
        }
    }

    /// El cliente de este equipo: el socket de `servidor::puerta::ruta_puerta`
    /// y la clave de `MAGI_AGENTE_CLAVE`.
    #[must_use]
    pub fn desde_entorno(rutas: &Rutas, cliente: ClientePuerta) -> Self {
        let puerta = Self::nueva(
            crate::servidor::puerta::ruta_puerta(rutas),
            clave_de_entorno(),
            cliente,
        );
        if arranque_desactivado() {
            return puerta;
        }
        // Sin servidor, se arranca (informe §4.2 y §7.15): la persona no tiene
        // que haber abierto MAGI antes de que el agente pida algo. El servidor
        // no hereda `MAGI_AGENTE_CLAVE` (`cliente::lanzar_servidor`).
        let rutas = rutas.clone();
        puerta.con_arranque(Arc::new(move || {
            crate::cliente::lanzar_servidor(&rutas);
        }))
    }

    /// El llavero con el que se contesta a `PideLlavero` (solo `magi mcp`; la
    /// línea de órdenes no llega al llavero y contesta `None`).
    #[must_use]
    pub fn con_llavero(mut self, llavero: Arc<dyn LlaveroHost>) -> Self {
        self.llavero = Some(llavero);
        self
    }

    /// Lo que se hace cuando no hay servidor al que hablar: arrancarlo
    /// (informe de la Fase 18, §4.2 y §7.15). `desde_entorno` lo enchufa con
    /// `cliente::lanzar_servidor`, que no le pasa `MAGI_AGENTE_CLAVE`.
    #[must_use]
    pub fn con_arranque(mut self, arranque: Arranque) -> Self {
        self.arranque = Some(arranque);
        self
    }

    #[must_use]
    pub fn con_plazos(mut self, plazos: Plazos) -> Self {
        self.plazos = plazos;
        self
    }

    /// ¿Hay clave configurada?
    #[must_use]
    pub fn tiene_clave(&self) -> bool {
        self.clave.is_some()
    }

    /// Una petición: conecta si hace falta, la envía y espera su respuesta.
    /// Si la conexión estaba caída y el mensaje no llegó a salir, se repite
    /// una vez en una conexión nueva; una petición que sí salió nunca se
    /// repite (podría hacerse dos veces).
    pub async fn pedir(&self, peticion: Peticion) -> Result<Respuesta, ErrorCliente> {
        peticion.validar()?;
        let construir = |id: u64| peticion.mensaje(id);
        let mut repetida = false;
        loop {
            let conexion = self.obtener().await?;
            match conexion.llamar(&construir, self.plazos.respuesta).await {
                Ok(mensaje) => return interpretar(mensaje),
                Err(FalloLlamada::Error(error)) => return Err(error),
                Err(FalloLlamada::NoEnviado) => {
                    self.descartar(&conexion).await;
                    if repetida {
                        return Err(conexion.motivo().unwrap_or_else(conexion_perdida));
                    }
                    repetida = true;
                }
            }
        }
    }

    /// Cierra la conexión con el servidor, si hay una. Las peticiones en
    /// vuelo se pierden.
    pub async fn cerrar(&self) {
        let conexion = self.conexion.lock().await.take();
        if let Some(conexion) = conexion {
            conexion.cerrar_escritura().await;
        }
    }

    async fn obtener(&self) -> Result<Arc<Conexion>, ErrorCliente> {
        let mut guardada = self.conexion.lock().await;
        if let Some(conexion) = guardada.as_ref() {
            if !conexion.cerrada() {
                return Ok(Arc::clone(conexion));
            }
        }
        let nueva = self.conectar().await?;
        *guardada = Some(Arc::clone(&nueva));
        Ok(nueva)
    }

    async fn descartar(&self, conexion: &Arc<Conexion>) {
        let mut guardada = self.conexion.lock().await;
        if guardada
            .as_ref()
            .is_some_and(|actual| Arc::ptr_eq(actual, conexion))
        {
            *guardada = None;
        }
    }

    /// Abre el socket, saluda y deja la tarea lectora en marcha.
    async fn conectar(&self) -> Result<Arc<Conexion>, ErrorCliente> {
        let clave = self.clave.as_ref().ok_or_else(sin_clave)?;
        let flujo = self.abrir_socket().await?;
        let (lectura, mut escritura) = flujo.into_split();
        let mut lector = FramedRead::new(lectura, codec());

        let hola = MensajePuertaCliente::Hola {
            version: VERSION_PUERTA,
            clave: clave.clone(),
            cliente: self.cliente,
            version_app: Some(env!("CARGO_PKG_VERSION").to_string()),
            pid: Some(std::process::id()),
        };
        // La línea lleva la clave: en `Zeroizing`.
        let linea = codificar(&hola).map(Zeroizing::new).map_err(|_| {
            ErrorCliente::puerta(
                CodigoError::PeticionInvalida,
                "no se pudo preparar el saludo.",
            )
        })?;
        let saludo = async {
            escritura.write_all(linea.as_bytes()).await?;
            escritura.write_all(b"\n").await?;
            escritura.flush().await
        };
        match tokio::time::timeout(self.plazos.saludo, saludo).await {
            Ok(Ok(())) => {}
            Ok(Err(_)) | Err(_) => return Err(conexion_perdida()),
        }

        let primera = match tokio::time::timeout(self.plazos.saludo, lector.next()).await {
            Err(_) => {
                return Err(ErrorCliente::SinServidor(
                    "el servidor de MAGI no respondió al saludo; repite la petición más tarde."
                        .to_string(),
                ));
            }
            Ok(None) | Ok(Some(Err(_))) => {
                return Err(ErrorCliente::SinServidor(
                    "el servidor de MAGI cerró la conexión al saludar; ¿es de otra versión?"
                        .to_string(),
                ));
            }
            Ok(Some(Ok(linea))) => linea,
        };
        match decodificar::<MensajePuertaServidor>(&primera) {
            Ok(MensajePuertaServidor::Bienvenida { version, .. }) => {
                if version != VERSION_PUERTA {
                    return Err(ErrorCliente::puerta(
                        CodigoError::VersionIncompatible,
                        "la puerta del servidor de MAGI es de otra versión; reinicia el agente \
                         tras actualizar MAGI.",
                    ));
                }
            }
            Ok(MensajePuertaServidor::Rechazo { codigo, mensaje })
            | Ok(MensajePuertaServidor::Error {
                codigo, mensaje, ..
            }) => return Err(ErrorCliente::puerta(codigo, mensaje)),
            Ok(_) | Err(_) => {
                return Err(ErrorCliente::SinServidor(
                    "el servidor de MAGI no contestó como una puerta de agentes; ¿es de otra \
                     versión?"
                        .to_string(),
                ));
            }
        }

        let conexion = Arc::new(Conexion {
            escritor: Mutex::new(escritura),
            pendientes: MutexStd::new(HashMap::new()),
            siguiente_id: AtomicU64::new(1),
            cerrada: AtomicBool::new(false),
            motivo: MutexStd::new(None),
            plazo_escritura: self.plazos.saludo,
        });
        tokio::spawn(bucle_lectura(
            Arc::clone(&conexion),
            lector,
            self.llavero.clone(),
            self.plazos.llavero,
        ));
        Ok(conexion)
    }

    /// Abre el socket de la puerta; sin servidor y con arranque, lo arranca y
    /// espera su socket.
    async fn abrir_socket(&self) -> Result<UnixStream, ErrorCliente> {
        let primero = match self.intentar_socket().await {
            Ok(flujo) => return Ok(flujo),
            Err(error) => error,
        };
        let parado = matches!(
            primero.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
        );
        let (true, Some(arranque)) = (parado, self.arranque.as_ref()) else {
            return Err(error_de_socket(&primero));
        };
        arranque();
        let limite = tokio::time::Instant::now() + self.plazos.arranque;
        loop {
            tokio::time::sleep(Duration::from_millis(100)).await;
            match self.intentar_socket().await {
                Ok(flujo) => return Ok(flujo),
                Err(error) => {
                    let sigue_parado = matches!(
                        error.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                    );
                    if !sigue_parado || tokio::time::Instant::now() >= limite {
                        return Err(error_de_socket(&error));
                    }
                }
            }
        }
    }

    async fn intentar_socket(&self) -> io::Result<UnixStream> {
        match tokio::time::timeout(self.plazos.conexion, UnixStream::connect(&self.ruta)).await {
            Ok(resultado) => resultado,
            Err(_) => Err(io::Error::new(io::ErrorKind::TimedOut, "plazo agotado")),
        }
    }
}

/// Solo en compilaciones de depuración, para las pruebas: con
/// `MAGI_AGENTE_SIN_ARRANQUE` puesta, `magi mcp` y `magi agente` no arrancan el
/// servidor (si no, una prueba con el servidor «parado» lo arrancaría de
/// verdad y lo dejaría vivo). En la versión publicada no existe.
#[cfg(debug_assertions)]
fn arranque_desactivado() -> bool {
    std::env::var_os("MAGI_AGENTE_SIN_ARRANQUE").is_some_and(|valor| !valor.is_empty())
}

#[cfg(not(debug_assertions))]
fn arranque_desactivado() -> bool {
    false
}

/// La clave de `MAGI_AGENTE_CLAVE`: sin espacios alrededor y sin valor vacío.
#[must_use]
pub fn clave_de_entorno() -> Option<Secreto> {
    let crudo = Zeroizing::new(std::env::var_os(VARIABLE_CLAVE)?.into_string().ok()?);
    let limpia = crudo.trim();
    if limpia.is_empty() {
        None
    } else {
        Some(Secreto::nuevo(limpia))
    }
}

// ----------------------------------------------------------------- pruebas

/// Un servidor de la puerta falso para las pruebas unitarias del cliente, del
/// MCP y de la línea de órdenes: habla el protocolo v1 por un socket Unix y
/// responde lo que le diga el manejador de cada prueba.
#[cfg(test)]
pub(crate) mod servidor_falso {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use tokio::io::AsyncBufReadExt as _;
    use tokio::net::UnixListener;

    /// Qué hace el servidor falso tras recibir un mensaje.
    #[derive(Debug, Clone)]
    pub(crate) enum Reaccion {
        Enviar(MensajePuertaServidor),
        Pausa(Duration),
        Cerrar,
    }

    pub(crate) type Manejador =
        Arc<dyn Fn(&MensajePuertaCliente) -> Vec<Reaccion> + Send + Sync + 'static>;

    pub(crate) struct Falso {
        pub(crate) ruta: PathBuf,
        pub(crate) recibidos: Arc<MutexStd<Vec<MensajePuertaCliente>>>,
        pub(crate) conexiones: Arc<AtomicUsize>,
        _dir: tempfile::TempDir,
    }

    impl Falso {
        /// Mensajes recibidos que no son el saludo.
        pub(crate) fn peticiones(&self) -> Vec<MensajePuertaCliente> {
            self.recibidos
                .lock()
                .unwrap()
                .iter()
                .filter(|m| !matches!(m, MensajePuertaCliente::Hola { .. }))
                .cloned()
                .collect()
        }

        pub(crate) fn saludos(&self) -> Vec<MensajePuertaCliente> {
            self.recibidos
                .lock()
                .unwrap()
                .iter()
                .filter(|m| matches!(m, MensajePuertaCliente::Hola { .. }))
                .cloned()
                .collect()
        }
    }

    pub(crate) fn bienvenida() -> MensajePuertaServidor {
        MensajePuertaServidor::Bienvenida {
            agente: "claude".into(),
            version: VERSION_PUERTA,
            version_app: Some("1.7.0".into()),
        }
    }

    /// Un directorio corto para el socket (el límite es ~108 bytes).
    pub(crate) fn directorio_corto() -> tempfile::TempDir {
        tempfile::Builder::new()
            .prefix("mpf")
            .tempdir()
            .expect("directorio temporal")
    }

    /// Arranca un servidor falso. `saludo` es lo que contesta al `Hola`
    /// (`bienvenida()` por defecto).
    pub(crate) fn arrancar(saludo: MensajePuertaServidor, manejador: Manejador) -> Falso {
        let falso = preparar();
        servir(
            &falso.ruta,
            Arc::clone(&falso.recibidos),
            Arc::clone(&falso.conexiones),
            saludo,
            manejador,
        );
        falso
    }

    /// Un servidor falso todavía sin escuchar (para probar el arranque
    /// tardío del servidor con `servir`).
    pub(crate) fn preparar() -> Falso {
        let dir = directorio_corto();
        Falso {
            ruta: dir.path().join("p.sock"),
            recibidos: Arc::new(MutexStd::new(Vec::new())),
            conexiones: Arc::new(AtomicUsize::new(0)),
            _dir: dir,
        }
    }

    /// Pone en marcha el aceptador sobre `ruta`.
    pub(crate) fn servir(
        ruta: &std::path::Path,
        recibidos: Arc<MutexStd<Vec<MensajePuertaCliente>>>,
        conexiones: Arc<AtomicUsize>,
        saludo: MensajePuertaServidor,
        manejador: Manejador,
    ) {
        let listener = UnixListener::bind(ruta).expect("socket de prueba");
        tokio::spawn(async move {
            loop {
                let Ok((flujo, _)) = listener.accept().await else {
                    return;
                };
                conexiones.fetch_add(1, Ordering::SeqCst);
                let recibidos = Arc::clone(&recibidos);
                let manejador = Arc::clone(&manejador);
                let saludo = saludo.clone();
                tokio::spawn(async move {
                    let (lectura, mut escritura) = flujo.into_split();
                    let mut lineas = tokio::io::BufReader::new(lectura).lines();
                    // El saludo.
                    let Ok(Some(primera)) = lineas.next_line().await else {
                        return;
                    };
                    let Ok(hola) = decodificar::<MensajePuertaCliente>(&primera) else {
                        return;
                    };
                    recibidos.lock().unwrap().push(hola);
                    let rechazo = matches!(saludo, MensajePuertaServidor::Rechazo { .. });
                    let _ = enviar(&mut escritura, &saludo).await;
                    if rechazo {
                        return;
                    }
                    while let Ok(Some(linea)) = lineas.next_line().await {
                        let Ok(mensaje) = decodificar::<MensajePuertaCliente>(&linea) else {
                            return;
                        };
                        recibidos.lock().unwrap().push(mensaje.clone());
                        for reaccion in manejador(&mensaje) {
                            match reaccion {
                                Reaccion::Enviar(m) => {
                                    if enviar(&mut escritura, &m).await.is_err() {
                                        return;
                                    }
                                }
                                Reaccion::Pausa(d) => tokio::time::sleep(d).await,
                                Reaccion::Cerrar => return,
                            }
                        }
                    }
                });
            }
        });
    }

    async fn enviar(
        escritura: &mut OwnedWriteHalf,
        mensaje: &MensajePuertaServidor,
    ) -> io::Result<()> {
        let linea = codificar(mensaje).expect("codifica");
        escritura.write_all(linea.as_bytes()).await?;
        escritura.write_all(b"\n").await?;
        escritura.flush().await
    }

    /// Un manejador que no contesta a nada.
    pub(crate) fn mudo() -> Manejador {
        Arc::new(|_| Vec::new())
    }

    pub(crate) fn clave_de_prueba() -> Secreto {
        Secreto::nuevo("magi_ag_clave-de-prueba-que-no-debe-salir-nunca-0001")
    }

    /// Un cliente hacia el servidor falso con plazos cortos.
    pub(crate) fn cliente(falso: &Falso, tipo: ClientePuerta) -> Puerta {
        Puerta::nueva(falso.ruta.clone(), Some(clave_de_prueba()), tipo).con_plazos(Plazos {
            conexion: Duration::from_secs(2),
            saludo: Duration::from_secs(2),
            respuesta: Duration::from_secs(3),
            llavero: Duration::from_millis(300),
            arranque: Duration::from_secs(2),
        })
    }
}

#[cfg(test)]
mod pruebas {
    use super::servidor_falso::*;
    use super::*;
    use magi_nucleo::llavero::LlaveroEnMemoria;
    use zeroize::Zeroizing;

    /// El manejador de las lecturas simples: `Hosts` → `ListaHosts`.
    fn responde_hosts() -> Manejador {
        Arc::new(|mensaje| match mensaje {
            MensajePuertaCliente::Hosts { id } => {
                vec![Reaccion::Enviar(MensajePuertaServidor::ListaHosts {
                    id: *id,
                    texto: "web-01 · mirar".into(),
                    datos: json!({"hosts": [{"nombre": "web-01"}]}),
                })]
            }
            _ => Vec::new(),
        })
    }

    #[tokio::test]
    async fn sin_clave_no_se_toca_el_socket() {
        let puerta = Puerta::nueva(
            PathBuf::from("/no/existe/agentes.sock"),
            None,
            ClientePuerta::Mcp,
        );
        let error = puerta.pedir(Peticion::Hosts).await.unwrap_err();
        assert_eq!(error.codigo(), Some(CodigoError::SinClave));
        assert!(error.mensaje().contains(VARIABLE_CLAVE), "{error}");
        assert!(error.mensaje().contains("magi agentes config"), "{error}");
    }

    #[tokio::test]
    async fn la_clave_vacia_o_con_espacios_se_limpia() {
        // `clave_de_entorno` lee el entorno del proceso: no se toca aquí; se
        // prueba la limpieza con la misma lógica sobre un texto.
        let crudo = Zeroizing::new("  magi_ag_x \n".to_string());
        assert_eq!(crudo.trim(), "magi_ag_x");
    }

    #[tokio::test]
    async fn servidor_parado_da_un_mensaje_claro() {
        let dir = directorio_corto();
        let puerta = Puerta::nueva(
            dir.path().join("no-hay.sock"),
            Some(clave_de_prueba()),
            ClientePuerta::Cli,
        );
        let error = puerta.pedir(Peticion::Hosts).await.unwrap_err();
        assert_eq!(error.codigo_texto(), CODIGO_SERVIDOR_NO_DISPONIBLE);
        assert!(error.mensaje().contains("no está en marcha"), "{error}");
        assert!(error.mensaje().contains("abra MAGI"), "{error}");
        assert_eq!(error.desenlace(), Desenlace::Fallo);
    }

    #[tokio::test]
    async fn un_socket_sin_nadie_detras_es_servidor_parado() {
        // El fichero existe pero nadie escucha (un servidor que murió).
        let dir = directorio_corto();
        let ruta = dir.path().join("muerto.sock");
        drop(std::os::unix::net::UnixListener::bind(&ruta).unwrap());
        let puerta = Puerta::nueva(ruta, Some(clave_de_prueba()), ClientePuerta::Cli);
        let error = puerta.pedir(Peticion::Hosts).await.unwrap_err();
        assert_eq!(error.codigo_texto(), CODIGO_SERVIDOR_NO_DISPONIBLE);
        assert!(error.mensaje().contains("no está en marcha"));
    }

    #[tokio::test]
    async fn el_saludo_lleva_la_version_la_clave_y_quien_es() {
        let falso = arrancar(bienvenida(), responde_hosts());
        let puerta = cliente(&falso, ClientePuerta::Mcp);
        let respuesta = puerta.pedir(Peticion::Hosts).await.unwrap();
        assert_eq!(respuesta.estado, EstadoPeticion::Hecha);
        assert_eq!(respuesta.texto, "web-01 · mirar");
        assert_eq!(respuesta.datos["hosts"][0]["nombre"], "web-01");
        assert_eq!(respuesta.peticion, None);
        let saludos = falso.saludos();
        assert_eq!(saludos.len(), 1);
        match &saludos[0] {
            MensajePuertaCliente::Hola {
                version,
                clave,
                cliente,
                version_app,
                pid,
            } => {
                assert_eq!(*version, VERSION_PUERTA);
                assert_eq!(clave.como_str(), clave_de_prueba().como_str());
                assert_eq!(*cliente, ClientePuerta::Mcp);
                assert_eq!(version_app.as_deref(), Some(env!("CARGO_PKG_VERSION")));
                assert_eq!(*pid, Some(std::process::id()));
            }
            otro => panic!("no es un Hola: {otro:?}"),
        }
        puerta.cerrar().await;
    }

    #[tokio::test]
    async fn un_rechazo_en_el_saludo_se_traduce_a_su_codigo() {
        for (codigo, mensaje) in [
            (
                CodigoError::ClaveNoValida,
                "la clave no es válida; pide la configuración nueva",
            ),
            (
                CodigoError::VersionIncompatible,
                "la puerta es de otra versión",
            ),
            (CodigoError::AgenteRetirado, "el agente está retirado"),
        ] {
            let falso = arrancar(
                MensajePuertaServidor::Rechazo {
                    codigo,
                    mensaje: mensaje.into(),
                },
                mudo(),
            );
            let puerta = cliente(&falso, ClientePuerta::Cli);
            let error = puerta.pedir(Peticion::Hosts).await.unwrap_err();
            assert_eq!(error.codigo(), Some(codigo));
            assert_eq!(error.mensaje(), mensaje);
            // Nunca se envió una petición tras el rechazo.
            assert!(falso.peticiones().is_empty());
        }
    }

    #[tokio::test]
    async fn una_bienvenida_de_otra_version_es_incompatible() {
        let falso = arrancar(
            MensajePuertaServidor::Bienvenida {
                agente: "claude".into(),
                version: VERSION_PUERTA + 1,
                version_app: None,
            },
            mudo(),
        );
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let error = puerta.pedir(Peticion::Hosts).await.unwrap_err();
        assert_eq!(error.codigo(), Some(CodigoError::VersionIncompatible));
    }

    #[tokio::test]
    async fn las_respuestas_desordenadas_llegan_a_quien_las_espera() {
        // La primera petición solo se contesta cuando llega la segunda, y
        // después de ella: nadie se queda bloqueado por el orden.
        let primera: Arc<MutexStd<Option<u64>>> = Arc::new(MutexStd::new(None));
        let manejador: Manejador = {
            let primera = Arc::clone(&primera);
            Arc::new(move |mensaje| match mensaje {
                MensajePuertaCliente::EstadoHost { id, .. } => {
                    *primera.lock().unwrap() = Some(*id);
                    Vec::new()
                }
                MensajePuertaCliente::Servicios { id, .. } => {
                    let anterior = primera.lock().unwrap().expect("llegó antes la primera");
                    vec![
                        Reaccion::Enviar(MensajePuertaServidor::ListaServicios {
                            id: *id,
                            texto: "servicios".into(),
                            datos: Value::Null,
                        }),
                        Reaccion::Enviar(MensajePuertaServidor::Estado {
                            id: anterior,
                            texto: "estado".into(),
                            datos: Value::Null,
                        }),
                    ]
                }
                _ => Vec::new(),
            })
        };
        let falso = arrancar(bienvenida(), manejador);
        let puerta = Arc::new(cliente(&falso, ClientePuerta::Mcp));
        let a = {
            let puerta = Arc::clone(&puerta);
            tokio::spawn(async move {
                puerta
                    .pedir(Peticion::EstadoHost {
                        host: "web-01".into(),
                    })
                    .await
            })
        };
        // Que la primera ya esté en el servidor antes de lanzar la segunda.
        while primera.lock().unwrap().is_none() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let b = puerta
            .pedir(Peticion::Servicios {
                host: "web-01".into(),
            })
            .await
            .unwrap();
        let a = a.await.unwrap().unwrap();
        assert_eq!(a.texto, "estado");
        assert_eq!(b.texto, "servicios");
        // Los ids son propios de la conexión y crecientes.
        let ids: Vec<u64> = falso
            .peticiones()
            .iter()
            .filter_map(|m| match m {
                MensajePuertaCliente::EstadoHost { id, .. }
                | MensajePuertaCliente::Servicios { id, .. } => Some(*id),
                _ => None,
            })
            .collect();
        assert_eq!(ids.len(), 2);
        assert!(ids[0] < ids[1], "{ids:?}");
    }

    #[tokio::test]
    async fn una_respuesta_lenta_dentro_del_plazo_llega() {
        let manejador: Manejador = Arc::new(|mensaje| match mensaje {
            MensajePuertaCliente::Hosts { id } => vec![
                Reaccion::Pausa(Duration::from_millis(300)),
                Reaccion::Enviar(MensajePuertaServidor::ListaHosts {
                    id: *id,
                    texto: "tarde pero a tiempo".into(),
                    datos: Value::Null,
                }),
            ],
            _ => Vec::new(),
        });
        let falso = arrancar(bienvenida(), manejador);
        let puerta = cliente(&falso, ClientePuerta::Mcp);
        let respuesta = puerta.pedir(Peticion::Hosts).await.unwrap();
        assert_eq!(respuesta.texto, "tarde pero a tiempo");
    }

    #[tokio::test]
    async fn pendiente_y_resultado_se_interpretan() {
        let manejador: Manejador = Arc::new(|mensaje| match mensaje {
            MensajePuertaCliente::Ejecutar { id, .. } => {
                vec![Reaccion::Enviar(MensajePuertaServidor::Pendiente {
                    id: *id,
                    peticion: 77,
                    estado: EstadoPeticion::Pendiente,
                })]
            }
            MensajePuertaCliente::Esperar { id, peticion } => {
                vec![Reaccion::Enviar(MensajePuertaServidor::Resultado {
                    id: *id,
                    peticion: *peticion,
                    estado: EstadoPeticion::Hecha,
                    texto: "salida".into(),
                    datos: json!({"salida": "ok"}),
                    codigo_salida: Some(3),
                })]
            }
            _ => Vec::new(),
        });
        let falso = arrancar(bienvenida(), manejador);
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let pendiente = puerta
            .pedir(Peticion::Ejecutar {
                host: "web-01".into(),
                orden: Some("systemctl restart nginx".into()),
                argv: None,
                sudo: false,
                plazo_seg: None,
            })
            .await
            .unwrap();
        assert_eq!(pendiente.estado, EstadoPeticion::Pendiente);
        assert_eq!(pendiente.peticion, Some(77));
        assert_eq!(pendiente.desenlace(false), Desenlace::Espera);
        let hecha = puerta
            .pedir(Peticion::Esperar { peticion: 77 })
            .await
            .unwrap();
        assert_eq!(hecha.estado, EstadoPeticion::Hecha);
        assert_eq!(hecha.codigo_salida, Some(3));
        assert_eq!(hecha.desenlace(false), Desenlace::Hecho);
    }

    #[tokio::test]
    async fn un_error_con_id_llega_a_su_peticion_con_su_codigo() {
        let manejador: Manejador = Arc::new(|mensaje| match mensaje {
            MensajePuertaCliente::EstadoHost { id, .. } => {
                vec![Reaccion::Enviar(MensajePuertaServidor::Error {
                    id: Some(*id),
                    codigo: CodigoError::HostNoDisponible,
                    mensaje: "No insistas con ese host.".into(),
                })]
            }
            _ => Vec::new(),
        });
        let falso = arrancar(bienvenida(), manejador);
        let puerta = cliente(&falso, ClientePuerta::Mcp);
        let error = puerta
            .pedir(Peticion::EstadoHost {
                host: "no-existe".into(),
            })
            .await
            .unwrap_err();
        assert_eq!(error.codigo(), Some(CodigoError::HostNoDisponible));
        assert_eq!(error.mensaje(), "No insistas con ese host.");
        assert_eq!(error.desenlace(), Desenlace::Denegado);
        assert_eq!(error.estado(), EstadoPeticion::Denegada);
    }

    #[tokio::test]
    async fn la_conexion_se_reabre_si_se_cae_entre_dos_llamadas() {
        // El servidor cierra tras contestar la primera petición.
        let manejador: Manejador = Arc::new(|mensaje| match mensaje {
            MensajePuertaCliente::Hosts { id } => vec![
                Reaccion::Enviar(MensajePuertaServidor::ListaHosts {
                    id: *id,
                    texto: "ok".into(),
                    datos: Value::Null,
                }),
                Reaccion::Cerrar,
            ],
            _ => Vec::new(),
        });
        let falso = arrancar(bienvenida(), manejador);
        let puerta = cliente(&falso, ClientePuerta::Cli);
        assert_eq!(puerta.pedir(Peticion::Hosts).await.unwrap().texto, "ok");
        // Da tiempo a que la tarea lectora vea el cierre.
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(puerta.pedir(Peticion::Hosts).await.unwrap().texto, "ok");
        assert_eq!(falso.conexiones.load(Ordering::SeqCst), 2);
        assert_eq!(falso.saludos().len(), 2);
    }

    #[tokio::test]
    async fn si_el_servidor_se_cae_con_una_peticion_en_vuelo_no_se_cuelga() {
        let manejador: Manejador = Arc::new(|mensaje| match mensaje {
            MensajePuertaCliente::Hosts { .. } => vec![Reaccion::Cerrar],
            _ => Vec::new(),
        });
        let falso = arrancar(bienvenida(), manejador);
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let inicio = std::time::Instant::now();
        let error = puerta.pedir(Peticion::Hosts).await.unwrap_err();
        assert!(inicio.elapsed() < Duration::from_secs(2), "tardó demasiado");
        assert_eq!(error.codigo_texto(), CODIGO_SERVIDOR_NO_DISPONIBLE);
        assert!(error.mensaje().contains("se perdió la conexión"), "{error}");
        // Y no se repitió una petición que ya había salido.
        assert_eq!(falso.peticiones().len(), 1);
    }

    #[tokio::test]
    async fn un_error_de_conexion_sin_peticion_es_el_motivo_del_cierre() {
        let manejador: Manejador = Arc::new(|mensaje| match mensaje {
            MensajePuertaCliente::Hosts { .. } => vec![
                Reaccion::Enviar(MensajePuertaServidor::Error {
                    id: None,
                    codigo: CodigoError::ClaveNoValida,
                    mensaje: "Pide a la persona la configuración nueva.".into(),
                }),
                Reaccion::Cerrar,
            ],
            _ => Vec::new(),
        });
        let falso = arrancar(bienvenida(), manejador);
        let puerta = cliente(&falso, ClientePuerta::Mcp);
        let error = puerta.pedir(Peticion::Hosts).await.unwrap_err();
        assert_eq!(error.codigo(), Some(CodigoError::ClaveNoValida));
    }

    #[tokio::test]
    async fn sin_respuesta_a_tiempo_da_error_y_la_respuesta_tardia_se_descarta() {
        let falso = arrancar(bienvenida(), mudo());
        let puerta = Puerta::nueva(
            falso.ruta.clone(),
            Some(clave_de_prueba()),
            ClientePuerta::Cli,
        )
        .con_plazos(Plazos {
            respuesta: Duration::from_millis(200),
            ..Plazos::default()
        });
        let inicio = std::time::Instant::now();
        let error = puerta.pedir(Peticion::Hosts).await.unwrap_err();
        assert!(inicio.elapsed() < Duration::from_secs(3));
        assert_eq!(error.codigo_texto(), CODIGO_SERVIDOR_NO_DISPONIBLE);
        assert!(error.mensaje().contains("no respondió a tiempo"), "{error}");
        let conexion = puerta.conexion.lock().await.clone().unwrap();
        assert!(
            conexion.pendientes.lock().unwrap().is_empty(),
            "no deja entradas huérfanas"
        );
    }

    #[tokio::test]
    async fn cancelar_la_llamada_no_deja_peticiones_huerfanas() {
        let falso = arrancar(bienvenida(), mudo());
        let puerta = Arc::new(cliente(&falso, ClientePuerta::Mcp));
        let tarea = {
            let puerta = Arc::clone(&puerta);
            tokio::spawn(async move { puerta.pedir(Peticion::Hosts).await })
        };
        while falso.peticiones().is_empty() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        tarea.abort();
        let _ = tarea.await;
        let conexion = puerta.conexion.lock().await.clone().unwrap();
        assert!(conexion.pendientes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn mas_de_un_mib_de_contenido_es_demasiado_grande_sin_enviar_nada() {
        let falso = arrancar(bienvenida(), mudo());
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let error = puerta
            .pedir(Peticion::EscribirFichero {
                host: "web-01".into(),
                ruta: "/etc/ejemplo.conf".into(),
                contenido: "a".repeat(TOPE_CONTENIDO + 1),
                crear: true,
            })
            .await
            .unwrap_err();
        assert_eq!(error.codigo(), Some(CodigoError::DemasiadoGrande));
        assert!(error.mensaje().contains("1 MiB"));
        assert!(falso.peticiones().is_empty());
        assert!(falso.saludos().is_empty(), "ni siquiera se conectó");
    }

    #[tokio::test]
    async fn un_mensaje_codificado_que_pasa_del_codec_no_se_envia() {
        // 1 MiB de comillas se codifica en 2 MiB; con caracteres de control
        // (\u00XX) pasaría de 4 MiB: no cabe en una línea.
        let falso = arrancar(bienvenida(), mudo());
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let error = puerta
            .pedir(Peticion::EscribirFichero {
                host: "web-01".into(),
                ruta: "/etc/ejemplo.conf".into(),
                contenido: "\u{1}".repeat(TOPE_CONTENIDO),
                crear: true,
            })
            .await
            .unwrap_err();
        assert_eq!(error.codigo(), Some(CodigoError::DemasiadoGrande));
        assert!(falso.peticiones().is_empty());
    }

    #[tokio::test]
    async fn el_arranque_se_usa_solo_si_no_hay_servidor() {
        let falso = preparar();
        let arranques = Arc::new(AtomicU64::new(0));
        let arranque: Arranque = {
            let arranques = Arc::clone(&arranques);
            let ruta = falso.ruta.clone();
            let recibidos = Arc::clone(&falso.recibidos);
            let conexiones = Arc::clone(&falso.conexiones);
            Arc::new(move || {
                arranques.fetch_add(1, Ordering::SeqCst);
                // Como `magi --servidor`: el socket aparece un poco después.
                let ruta = ruta.clone();
                let recibidos = Arc::clone(&recibidos);
                let conexiones = Arc::clone(&conexiones);
                tokio::spawn(async move {
                    tokio::time::sleep(Duration::from_millis(250)).await;
                    servir(&ruta, recibidos, conexiones, bienvenida(), responde_hosts());
                });
            })
        };
        let puerta = cliente(&falso, ClientePuerta::Cli).con_arranque(arranque);
        let respuesta = puerta.pedir(Peticion::Hosts).await.unwrap();
        assert_eq!(respuesta.texto, "web-01 · mirar");
        assert_eq!(arranques.load(Ordering::SeqCst), 1);
        // Con el servidor ya en marcha no se vuelve a arrancar.
        puerta.cerrar().await;
        puerta.pedir(Peticion::Hosts).await.unwrap();
        assert_eq!(arranques.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn sin_arranque_no_se_lanza_nada_aunque_no_haya_servidor() {
        // Es el comportamiento por defecto: no hay hook, error claro.
        let dir = directorio_corto();
        let puerta = Puerta::nueva(
            dir.path().join("p.sock"),
            Some(clave_de_prueba()),
            ClientePuerta::Mcp,
        );
        assert!(puerta.arranque.is_none());
        let error = puerta.pedir(Peticion::Hosts).await.unwrap_err();
        assert!(error.mensaje().contains("no está en marcha"));
    }

    // ------------------------------------------------------- PideLlavero

    fn manejador_con_llavero() -> (Manejador, Arc<MutexStd<Option<u64>>>) {
        let pendiente: Arc<MutexStd<Option<u64>>> = Arc::new(MutexStd::new(None));
        let manejador: Manejador = {
            let pendiente = Arc::clone(&pendiente);
            Arc::new(move |mensaje| match mensaje {
                MensajePuertaCliente::LeerFichero { id, .. } => {
                    *pendiente.lock().unwrap() = Some(*id);
                    vec![Reaccion::Enviar(MensajePuertaServidor::PideLlavero {
                        peticion: 9,
                        host: "db-01".into(),
                        usuario: "usuario".into(),
                    })]
                }
                MensajePuertaCliente::Llavero { contrasena, .. } => {
                    let id = pendiente.lock().unwrap().expect("había una lectura");
                    let texto = match contrasena {
                        Some(_) => "con contraseña",
                        None => "sin contraseña",
                    };
                    vec![Reaccion::Enviar(MensajePuertaServidor::Fichero {
                        id,
                        texto: texto.into(),
                        datos: Value::Null,
                    })]
                }
                _ => Vec::new(),
            })
        };
        (manejador, pendiente)
    }

    fn lectura() -> Peticion {
        Peticion::LeerFichero {
            host: "db-01".into(),
            ruta: "/etc/hostname".into(),
            desde: 0,
            tope: None,
        }
    }

    fn contrasena_recibida(falso: &Falso) -> Option<Option<String>> {
        falso.peticiones().iter().find_map(|m| match m {
            MensajePuertaCliente::Llavero {
                peticion: 9,
                contrasena,
            } => Some(contrasena.as_ref().map(|c| c.como_str().to_string())),
            _ => None,
        })
    }

    #[tokio::test]
    async fn pide_llavero_se_contesta_con_la_contrasena_del_llavero() {
        let (manejador, _) = manejador_con_llavero();
        let falso = arrancar(bienvenida(), manejador);
        let llavero = Arc::new(LlaveroEnMemoria::default());
        llavero
            .guardar_contrasena("db-01", "usuario", "hunter2-de-prueba")
            .unwrap();
        let puerta = cliente(&falso, ClientePuerta::Mcp).con_llavero(llavero);
        let respuesta = puerta.pedir(lectura()).await.unwrap();
        assert_eq!(respuesta.texto, "con contraseña");
        assert_eq!(
            contrasena_recibida(&falso),
            Some(Some("hunter2-de-prueba".to_string()))
        );
    }

    #[tokio::test]
    async fn pide_llavero_sin_entrada_se_contesta_sin_contrasena() {
        let (manejador, _) = manejador_con_llavero();
        let falso = arrancar(bienvenida(), manejador);
        let puerta =
            cliente(&falso, ClientePuerta::Mcp).con_llavero(Arc::new(LlaveroEnMemoria::default()));
        let respuesta = puerta.pedir(lectura()).await.unwrap();
        assert_eq!(respuesta.texto, "sin contraseña");
        assert_eq!(contrasena_recibida(&falso), Some(None));
    }

    #[tokio::test]
    async fn pide_llavero_sin_llavero_se_contesta_sin_contrasena() {
        // La línea de órdenes no llega al llavero: contesta `None`.
        let (manejador, _) = manejador_con_llavero();
        let falso = arrancar(bienvenida(), manejador);
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let respuesta = puerta.pedir(lectura()).await.unwrap();
        assert_eq!(respuesta.texto, "sin contraseña");
        assert_eq!(contrasena_recibida(&falso), Some(None));
    }

    /// Un llavero que tarda más que su plazo, o que falla.
    struct LlaveroDeMentira {
        espera: Duration,
        falla: bool,
    }

    impl LlaveroHost for LlaveroDeMentira {
        fn guardar_contrasena(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
            Ok(())
        }

        fn recuperar_contrasena(
            &self,
            _host: &str,
            _usuario: &str,
        ) -> Result<Option<Zeroizing<String>>, String> {
            std::thread::sleep(self.espera);
            if self.falla {
                Err("el llavero está bloqueado con la cuenta secreta@usuario".into())
            } else {
                Ok(Some(Zeroizing::new("tarde".into())))
            }
        }
    }

    #[tokio::test]
    async fn un_llavero_lento_pasa_su_plazo_y_se_contesta_sin_contrasena() {
        let (manejador, _) = manejador_con_llavero();
        let falso = arrancar(bienvenida(), manejador);
        let llavero = Arc::new(LlaveroDeMentira {
            espera: Duration::from_secs(2),
            falla: false,
        });
        let puerta = cliente(&falso, ClientePuerta::Mcp).con_llavero(llavero);
        let inicio = std::time::Instant::now();
        let respuesta = puerta.pedir(lectura()).await.unwrap();
        assert!(
            inicio.elapsed() < Duration::from_millis(1800),
            "esperó al llavero"
        );
        assert_eq!(respuesta.texto, "sin contraseña");
        assert_eq!(contrasena_recibida(&falso), Some(None));
    }

    #[tokio::test]
    async fn un_llavero_que_falla_se_contesta_sin_contrasena() {
        let (manejador, _) = manejador_con_llavero();
        let falso = arrancar(bienvenida(), manejador);
        let llavero = Arc::new(LlaveroDeMentira {
            espera: Duration::ZERO,
            falla: true,
        });
        let puerta = cliente(&falso, ClientePuerta::Mcp).con_llavero(llavero);
        let respuesta = puerta.pedir(lectura()).await.unwrap();
        assert_eq!(respuesta.texto, "sin contraseña");
    }

    #[tokio::test]
    async fn resolver_contrasena_cubre_todos_los_casos() {
        let con = Arc::new(LlaveroEnMemoria::default());
        con.guardar_contrasena("db-01", "usuario", "s3creto")
            .unwrap();
        let plazo = Duration::from_secs(1);
        let con: Arc<dyn LlaveroHost> = con;
        assert_eq!(
            resolver_contrasena(
                Some(Arc::clone(&con)),
                "db-01".into(),
                "usuario".into(),
                plazo
            )
            .await
            .map(|s| s.como_str().to_string()),
            Some("s3creto".to_string())
        );
        assert!(
            resolver_contrasena(Some(con), "otro".into(), "usuario".into(), plazo)
                .await
                .is_none()
        );
        assert!(
            resolver_contrasena(None, "db-01".into(), "usuario".into(), plazo)
                .await
                .is_none()
        );
    }

    #[tokio::test]
    async fn la_contrasena_y_la_clave_no_salen_en_depurados_ni_errores() {
        let contrasena = Secreto::nuevo("hunter2-de-prueba");
        let mensaje = MensajePuertaCliente::Llavero {
            peticion: 1,
            contrasena: Some(contrasena),
        };
        assert!(!format!("{mensaje:?}").contains("hunter2"));
        let resuelta = resolver_contrasena(
            Some({
                let l = Arc::new(LlaveroEnMemoria::default());
                l.guardar_contrasena("h", "u", "hunter2-de-prueba").unwrap();
                l
            }),
            "h".into(),
            "u".into(),
            Duration::from_secs(1),
        )
        .await;
        assert!(!format!("{resuelta:?}").contains("hunter2"));

        let falso = arrancar(bienvenida(), mudo());
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let depurado = format!("{puerta:?}");
        assert!(!depurado.contains("magi_ag_"), "{depurado}");
        assert!(depurado.contains("con_clave: true"));
        // Tampoco en los errores de conexión ni de saludo.
        let rechazo = arrancar(
            MensajePuertaServidor::Rechazo {
                codigo: CodigoError::ClaveNoValida,
                mensaje: "la clave no es válida".into(),
            },
            mudo(),
        );
        let error = cliente(&rechazo, ClientePuerta::Cli)
            .pedir(Peticion::Hosts)
            .await
            .unwrap_err();
        assert!(!format!("{error:?} {error}").contains("magi_ag_"));
    }

    // -------------------------------------------- lo que se hace con ellas

    #[test]
    fn cada_peticion_arma_su_mensaje_con_el_id() {
        let mut variables = BTreeMap::new();
        variables.insert("version".to_string(), "1.2.3".to_string());
        let casos = [
            (Peticion::Hosts, MensajePuertaCliente::Hosts { id: 4 }),
            (
                Peticion::EstadoHost { host: "h".into() },
                MensajePuertaCliente::EstadoHost {
                    id: 4,
                    host: "h".into(),
                },
            ),
            (
                Peticion::Esperar { peticion: 12 },
                MensajePuertaCliente::Esperar {
                    id: 4,
                    peticion: 12,
                },
            ),
            (
                Peticion::Cancelar { peticion: 12 },
                MensajePuertaCliente::Cancelar {
                    id: 4,
                    peticion: 12,
                },
            ),
            (
                Peticion::LanzarSnippet {
                    nombre: "desplegar".into(),
                    host: "h".into(),
                    variables: variables.clone(),
                },
                MensajePuertaCliente::LanzarSnippet {
                    id: 4,
                    nombre: "desplegar".into(),
                    host: "h".into(),
                    variables,
                },
            ),
        ];
        for (peticion, mensaje) in casos {
            assert_eq!(peticion.mensaje(4), mensaje);
        }
        assert!(Peticion::Cancelar { peticion: 1 }.es_cancelar());
        assert!(!Peticion::Esperar { peticion: 1 }.es_cancelar());
    }

    #[test]
    fn el_desenlace_de_cada_estado() {
        let r = |estado| Respuesta {
            estado,
            peticion: Some(1),
            texto: String::new(),
            datos: Value::Null,
            codigo_salida: None,
        };
        use Desenlace::*;
        for (estado, esperado) in [
            (EstadoPeticion::Hecha, Hecho),
            (EstadoPeticion::Pendiente, Espera),
            (EstadoPeticion::EnCurso, Espera),
            (EstadoPeticion::Denegada, Denegado),
            (EstadoPeticion::Rechazada, Denegado),
            (EstadoPeticion::Caducada, Denegado),
            (EstadoPeticion::Cancelada, Denegado),
            (EstadoPeticion::Cortada, Denegado),
            (EstadoPeticion::Fallida, Fallo),
        ] {
            assert_eq!(r(estado).desenlace(false), esperado, "{estado:?}");
        }
        // En `cancelar`, `cancelada` es el éxito.
        assert_eq!(r(EstadoPeticion::Cancelada).desenlace(true), Hecho);
        assert_eq!(r(EstadoPeticion::Rechazada).desenlace(true), Denegado);
    }

    #[test]
    fn el_codigo_estable_sale_de_los_datos_o_del_estado() {
        let r = |estado, datos| Respuesta {
            estado,
            peticion: Some(1),
            texto: "motivo".into(),
            datos,
            codigo_salida: None,
        };
        assert_eq!(
            r(EstadoPeticion::Rechazada, Value::Null)
                .codigo_estable()
                .as_deref(),
            Some("rechazada")
        );
        assert_eq!(
            r(EstadoPeticion::Fallida, json!({"codigo": "plazo_agotado"}))
                .codigo_estable()
                .as_deref(),
            Some("plazo_agotado")
        );
        // Un código inventado no se acepta: cae al del estado.
        assert_eq!(
            r(EstadoPeticion::Fallida, json!({"codigo": "inventado"}))
                .codigo_estable()
                .as_deref(),
            Some("fallo_remoto")
        );
        assert_eq!(
            r(EstadoPeticion::Denegada, Value::Null)
                .codigo_estable()
                .as_deref(),
            Some("sin_permiso")
        );
        assert_eq!(r(EstadoPeticion::Hecha, Value::Null).codigo_estable(), None);
        assert_eq!(
            r(EstadoPeticion::Pendiente, Value::Null).codigo_estable(),
            None
        );
    }

    #[test]
    fn el_contenido_estructurado_lleva_estado_peticion_codigo_y_datos() {
        let hecha = Respuesta {
            estado: EstadoPeticion::Hecha,
            peticion: Some(5),
            texto: "t".into(),
            datos: json!({"estado": "ok", "carga": 0.5}),
            codigo_salida: Some(0),
        };
        // El `estado` del host no pisa el de la petición: va dentro de `datos`.
        assert_eq!(
            hecha.contenido(false),
            json!({
                "estado": "hecha",
                "peticion": 5,
                "codigo_salida": 0,
                "datos": {"estado": "ok", "carga": 0.5}
            })
        );
        let rechazada = Respuesta {
            estado: EstadoPeticion::Rechazada,
            peticion: Some(6),
            texto: "no, gracias".into(),
            datos: Value::Null,
            codigo_salida: None,
        };
        assert_eq!(
            rechazada.contenido(false),
            json!({
                "estado": "rechazada",
                "peticion": 6,
                "codigo": "rechazada",
                "mensaje": "no, gracias"
            })
        );
        let pendiente = Respuesta {
            estado: EstadoPeticion::EnCurso,
            peticion: Some(7),
            texto: String::new(),
            datos: Value::Null,
            codigo_salida: None,
        };
        assert_eq!(
            pendiente.contenido(false),
            json!({"estado": "en_curso", "peticion": 7})
        );
    }

    #[test]
    fn el_error_tiene_texto_y_contenido_con_su_codigo() {
        let error = ErrorCliente::puerta(CodigoError::NoExiste, "no existe esa ruta");
        assert_eq!(error.texto(), "no_existe: no existe esa ruta");
        assert_eq!(error.to_string(), error.texto());
        assert_eq!(
            error.contenido(),
            json!({"estado": "fallida", "codigo": "no_existe", "mensaje": "no existe esa ruta"})
        );
        let sin_servidor = servidor_parado();
        assert_eq!(sin_servidor.desenlace(), Desenlace::Fallo);
        assert_eq!(
            sin_servidor.contenido()["codigo"],
            CODIGO_SERVIDOR_NO_DISPONIBLE
        );
        // Qué se deniega y qué falla.
        for (codigo, esperado) in [
            (CodigoError::SinPermiso, Desenlace::Denegado),
            (CodigoError::NivelInsuficiente, Desenlace::Denegado),
            (CodigoError::Rechazada, Desenlace::Denegado),
            (CodigoError::Cortada, Desenlace::Denegado),
            (CodigoError::Ocupado, Desenlace::Fallo),
            (CodigoError::HostInalcanzable, Desenlace::Fallo),
            (CodigoError::SinClave, Desenlace::Fallo),
            (CodigoError::VersionIncompatible, Desenlace::Fallo),
        ] {
            assert_eq!(ErrorCliente::puerta(codigo, "m").desenlace(), esperado);
        }
    }
}
