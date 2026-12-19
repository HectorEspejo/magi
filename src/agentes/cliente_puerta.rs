//! Cliente de la puerta: la conexión por la que `magi mcp` y `magi agente`
//! hablan con el servidor de sesiones (protocolo de la puerta v2,
//! `agentes::protocolo`; informe de la Fase 18, §5.2, §5.3, §7.9 y §7.10, y
//! de la 18b, §5.3 y §7.9).
//!
//! Es un cliente fino: no abre conexiones a los hosts, no decide permisos y no
//! ve nunca una credencial salvo la contraseña de un host que el servidor le
//! pide al llavero (`PideLlavero`, solo `magi mcp`; D480).
//!
//! # Cómo funciona
//!
//! - Una conexión por proceso (`Puerta`), abierta de forma perezosa en la
//!   primera petición y reabierta en la siguiente si se cae. Primer mensaje:
//!   `Hola` con la clave y el nombre declarado del agente; sin clave,
//!   `sin_clave` (con el motivo) sin tocar el socket. El servidor no se
//!   arranca desde aquí (ver `Puerta::con_arranque`).
//! - **La clave** (18b, §7.9) sale de `MAGI_AGENTE_CLAVE` o, si no está, de
//!   `agentes.clave`, leído con `clave::leer` (`lstat`, del usuario, normal,
//!   sin enlaces y sin permisos de grupo ni otros). Si salió del fichero y el
//!   servidor dice `clave_no_valida` (en el saludo o al evaluar una petición:
//!   en los dos casos no se ejecutó nada), se relee el fichero **una vez por
//!   llamada** y, si trae otra clave, se deja de usar la conexión vieja (sin
//!   cerrar las llamadas que siguen en vuelo en ella: se cierra cuando acaban),
//!   se repite el `Hola` con la nueva y se repite la llamada. Así un agente
//!   sigue tras rehacer la clave (`R`) sin reconfigurarlo. Las llamadas que
//!   fallan a la vez se ordenan con una generación: solo la primera relee.
//!   Una clave de `MAGI_AGENTE_CLAVE` no se relee nunca, salvo en `magi mcp`:
//!   en macOS el bloque la pone en el `env` de los ajustes de Claude Code, que
//!   heredan también los servidores MCP, y tras rehacerla `magi mcp` no
//!   tendría arreglo sin tocar la configuración. Por eso, si la puerta la
//!   rechaza con `clave_no_valida`, `magi mcp` prueba `agentes.clave` una vez
//!   por llamada, con las mismas comprobaciones, y si trae otra clave pasa a
//!   leerla de ahí desde ese momento (y la relee como siempre). `magi agente`
//!   no lo hace. Lo pedido con la
//!   clave anterior queda en otra clave: tras rehacerla, `esperar` y
//!   `cancelar` de esas peticiones dan `peticion_desconocida`.
//! - **El nombre** (18b, §7.9) es el que declara el agente:
//!   `MAGI_AGENTE_NOMBRE`, el del cliente MCP (`fijar_nombre_si_falta`, desde
//!   `initialize`) o `--nombre` en `magi agente`. Va en el `Hola`, que sale en
//!   la primera petición, cuando ya se sabe; sin él, el servidor pone el de
//!   cada cliente (`agente` o `cli`). Sirve para leer, no da permisos.
//! - **Antes de hablar, se comprueba que el socket es de quien dice serlo**: ni
//!   la carpeta de la puerta ni el socket son enlaces simbólicos, ambos son del
//!   uid efectivo y sin permisos para grupo ni otros (700 y 600), y tras
//!   conectar, el uid del otro extremo (`peer_cred`) es el nuestro. Si algo
//!   falla no se manda el `Hola` (lleva la clave) ni se contesta nada: sin eso,
//!   cualquiera que escuche en la ruta recibiría la clave y podría pedir al
//!   llavero la contraseña de cualquier host.
//! - Cada petición lleva un `id` propio y creciente; **un solo lector** reparte
//!   las respuestas por `id` a quien espera, así que varias peticiones pueden
//!   estar en vuelo y sus respuestas pueden llegar en cualquier orden.
//! - Ninguna espera es infinita: conectar y saludar, 10 s; una respuesta, el
//!   tramo de 50 s del servidor más un margen.
//! - El servidor acusa cada petición que registra (`Aceptada{id, peticion}`)
//!   antes de contestarla. Una llamada que se suelta sin terminar (el anfitrión
//!   MCP la cancela) manda `Cancelar` por esa petición, para que no quede viva
//!   y aprobable en MAGI sin que el agente sepa su número (D503); también un
//!   `esperar(N)` soltado a medias cancela la `N` que seguía, porque pasado el
//!   primer tramo toda espera va por ahí. Una llamada que terminó, aunque sea
//!   `pendiente`, no cancela nada (D502), y tampoco una cuya respuesta final
//!   (un resultado o un error) ya llegó aunque nadie la leyera.
//! - Un error después del acuse (el plazo del cliente, la conexión cortada)
//!   lleva el número de la petición y cómo seguirla: pudo quedar pendiente en
//!   el servidor, y repetirla la haría dos veces.
//! - `PideLlavero{peticion, host, usuario}`: el servidor no toca el llavero, así
//!   que se lo pide al cliente. Con un `LlaveroHost` inyectado (solo `magi mcp`)
//!   se busca la contraseña en un hilo aparte y con plazo; sin llavero, sin
//!   contraseña o con cualquier fallo se contesta `None` (el servidor lo
//!   refleja como `sin_credenciales`). Si la pide sin que haya una llamada
//!   propia en vuelo, se contesta `None` con `aplazar`: el servidor la vuelve a
//!   pedir en la siguiente llamada (D503). La contraseña viaja en `Secreto`
//!   (`Zeroizing`) y no se escribe en ningún log, mensaje de error ni salida.
//!
//! # Lo que ve quien llama
//!
//! `Puerta::pedir` devuelve una [`Respuesta`] normalizada (el texto del
//! servidor, sus datos y el estado de la petición) o un [`ErrorCliente`] con un
//! código estable (los de `CodigoError` o, solo de este lado, el
//! `servidor_no_disponible`). `Desenlace` resume cómo acabó, y de él salen el
//! `is_error` de MCP y los códigos de salida de `magi agente`.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt;
use std::io;
use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex as MutexStd, PoisonError};
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use tokio::io::AsyncWriteExt as _;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::UnixStream;
use tokio::sync::{oneshot, Mutex, OwnedSemaphorePermit, Semaphore};
use tokio_stream::StreamExt as _;
use tokio_util::codec::{FramedRead, LinesCodec};
use zeroize::Zeroizing;

use crate::config::Rutas;
use crate::llavero::LlaveroHost;
use crate::protocolo::{codec, codificar, decodificar, Secreto, LINEA_MAXIMA};

use super::clave::MotivoSinClave;
use super::herramientas::ErrorPuerta;
use super::protocolo::{
    ClientePuerta, CodigoError, EstadoPeticion, MensajePuertaCliente, MensajePuertaServidor,
    TRAMO_ESPERA_SEG, VERSION_PUERTA,
};

/// La variable de entorno con la clave del agente. Desde la 18b es opcional: sin
/// ella, la clave sale de `agentes.clave` (solo el bloque de macOS la pone, en
/// el `env` del sandbox, para `magi agente`).
pub const VARIABLE_CLAVE: &str = "MAGI_AGENTE_CLAVE";

/// El único código de error que no es de la puerta: lo genera este cliente
/// cuando no hay servidor al que hablar (parado, socket ausente, sin acceso,
/// o la conexión se cayó). Va junto a los de `CodigoError` en el manual.
pub const CODIGO_SERVIDOR_NO_DISPONIBLE: &str = "servidor_no_disponible";

/// Tope del contenido de `escribir_fichero` (informe §5.1 y §7.14).
pub const TOPE_CONTENIDO: usize = 1024 * 1024;

/// Cuántas búsquedas en el llavero puede haber a la vez (un proceso hijo de
/// `secret-tool` o `security` por cada una). Lo que pasa de ahí se contesta
/// «sin contraseña».
pub const LLAVERO_CONCURRENTES: usize = 2;

/// Cuántas peticiones de llavero se atienden como mucho por minuto y por
/// proceso: una puerta que insiste no puede usar el llavero como oráculo.
pub const LLAVERO_POR_MINUTO: usize = 30;

/// Largo máximo (en bytes) del host y del usuario de una petición de llavero.
const MAX_CAMPO_LLAVERO: usize = 255;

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
    /// Esperar el socket de la puerta cuando el servidor ya está en marcha
    /// (tiene el lock) pero todavía no la ha abierto: pasado el plazo, se dice
    /// que es un servidor sin puerta y no se lanza otro.
    pub servidor_ocupado: Duration,
}

impl Default for Plazos {
    fn default() -> Self {
        Self {
            conexion: Duration::from_secs(10),
            saludo: Duration::from_secs(10),
            respuesta: Duration::from_secs(TRAMO_ESPERA_SEG + 15),
            llavero: Duration::from_secs(20),
            arranque: Duration::from_secs(5),
            servidor_ocupado: Duration::from_secs(1),
        }
    }
}

/// Qué hacer cuando no hay servidor: lo arranca. Sin esto, `Puerta` no lo
/// arranca nunca (`Puerta::con_arranque`).
pub type Arranque = Arc<dyn Fn() + Send + Sync>;

/// ¿Hay ya un servidor de MAGI en marcha (con el lock tomado)? Con él, `Puerta`
/// no arranca otro aunque no encuentre el socket de la puerta
/// (`Puerta::con_servidor_vivo`).
pub type ServidorVivo = Arc<dyn Fn() -> bool + Send + Sync>;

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

/// Por qué no hay clave, en palabras: el motivo de `agentes.clave` o, sin él
/// (una puerta sin fichero), que falta la variable.
#[must_use]
pub fn motivo_sin_clave(motivo: Option<MotivoSinClave>) -> String {
    match motivo {
        Some(MotivoSinClave::NoExiste) => {
            format!("{VARIABLE_CLAVE} no está definida y no existe agentes.clave")
        }
        Some(motivo) => motivo.texto().to_string(),
        None => format!("{VARIABLE_CLAVE} no está definida o está vacía"),
    }
}

/// `sin_clave` (informe de la 18b, §5.2): lo dan solo los clientes, con el
/// motivo. Nunca lleva nada del contenido del fichero.
fn sin_clave(motivo: Option<MotivoSinClave>) -> ErrorCliente {
    ErrorCliente::puerta(
        CodigoError::SinClave,
        format!(
            "MAGI no tiene clave de agentes, o su fichero no es seguro ({}): pide a la persona \
             que configure el agente en MAGI (vista Agentes, tecla c, o «magi agentes config»).",
            motivo_sin_clave(motivo)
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

/// La conexión se perdió antes de que saliera la petición (al saludar, o dos
/// veces seguidas sin enviar nada): repetirla es seguro.
fn conexion_perdida() -> ErrorCliente {
    ErrorCliente::SinServidor(
        "se perdió la conexión con el servidor de MAGI (se cerró o se reinició) antes de \
         enviar la petición. Repítela."
            .to_string(),
    )
}

/// La conexión se cortó con la petición ya enviada. No se dice que se perdió:
/// las pendientes de la línea de órdenes sobreviven a su conexión (D502), y
/// repetirla la haría dos veces. Con el número de la petición, `con_numero`
/// añade cómo seguirla.
fn conexion_cortada() -> ErrorCliente {
    ErrorCliente::SinServidor(
        "se perdió la conexión con el servidor de MAGI (se cerró o se reinició) con la \
         petición ya enviada: pudo llegar a hacerse o quedar pendiente; comprueba el host \
         antes de repetirla."
            .to_string(),
    )
}

/// Cómo se sigue una petición cuyo número ya se conoce, en las palabras de
/// cada cliente.
fn como_seguir(cliente: ClientePuerta, numero: u64) -> String {
    match cliente {
        ClientePuerta::Mcp => format!(
            "La petición {numero} pudo quedar pendiente: síguela con esperar(peticion={numero})."
        ),
        ClientePuerta::Cli => format!(
            "La petición {numero} pudo quedar pendiente: síguela con «magi agente esperar \
             {numero}»."
        ),
    }
}

/// Un error de este lado (`servidor_no_disponible`) que llega con la petición
/// ya registrada en el servidor (su número llegó con el acuse, o lo seguía
/// `esperar`): lleva su número y cómo seguirla. Los errores del servidor van
/// tal cual: son sus palabras.
fn con_numero(error: ErrorCliente, numero: Option<u64>, cliente: ClientePuerta) -> ErrorCliente {
    match (error, numero) {
        (ErrorCliente::SinServidor(mensaje), Some(numero)) => {
            ErrorCliente::SinServidor(format!("{mensaje} {}", como_seguir(cliente, numero)))
        }
        (error, _) => error,
    }
}

fn sin_respuesta() -> ErrorCliente {
    // La petición ya salió: el servidor puede estar ejecutándola o esperando
    // la aprobación de la persona. Decir «repite» llevaría a hacerla dos veces.
    ErrorCliente::SinServidor(
        "el servidor de MAGI no respondió a tiempo; la petición pudo llegar a ejecutarse: \
         comprueba el host antes de repetirla."
            .to_string(),
    )
}

/// El socket (o su carpeta) no es del usuario que corre este proceso, o lo
/// puede tocar otro: no se le manda ni la clave.
fn socket_no_confiable() -> ErrorCliente {
    ErrorCliente::SinServidor(
        "el socket de la puerta no es de confianza (propietario o permisos); no se envió la \
         clave ni nada más. Pide a la persona que revise la carpeta de la puerta de MAGI y \
         reinicie el servidor."
            .to_string(),
    )
}

/// Hay un servidor en marcha (tiene el lock) que no ofrece la puerta de
/// agentes: de otra versión, o la puerta no pudo abrirse.
fn servidor_sin_puerta() -> ErrorCliente {
    ErrorCliente::SinServidor(
        "hay un servidor de MAGI sin puerta para agentes (¿de otra versión?): ábrelo y \
         actualízalo."
            .to_string(),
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

    /// ¿Tiene la forma de lo que devuelve una orden remota (`ejecutar`, un
    /// snippet)? El servidor las responde con `salida`, `codigo` y
    /// `duracion_ms` en los datos, también cuando no hubo código de salida.
    fn parece_de_orden(&self) -> bool {
        self.datos.as_object().is_some_and(|datos| {
            ["salida", "codigo", "duracion_ms"]
                .iter()
                .all(|clave| datos.contains_key(*clave))
        })
    }

    /// Una orden remota que MAGI da por «hecha» pero sin código de salida: la
    /// salida pasó de lo que MAGI lee y cortó el canal, así que no se sabe
    /// cómo acabó ni si sigue corriendo en el host. No es un éxito: la
    /// respuesta pasa a `fallida` (código `fallo_remoto`, con el texto del
    /// servidor). `de_orden` dice que la petición era `ejecutar` o
    /// `lanzar_snippet`; en `esperar` (que ya no sabe de qué era la petición)
    /// se reconoce por la forma de los datos.
    fn marcar_si_orden_cortada(&mut self, de_orden: bool) {
        if self.estado == EstadoPeticion::Hecha
            && self.codigo_salida.is_none()
            && (de_orden || self.parece_de_orden())
        {
            self.estado = EstadoPeticion::Fallida;
        }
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
        | MensajePuertaServidor::Aceptada { .. }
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

    /// ¿Lanza una orden remota (`ejecutar` o un snippet)? Su respuesta «hecha»
    /// siempre trae el código de salida: sin él, no terminó bien.
    #[must_use]
    pub fn lanza_orden(&self) -> bool {
        matches!(self, Self::Ejecutar { .. } | Self::LanzarSnippet { .. })
    }

    /// Lo único que se comprueba de este lado: los tamaños que protegen el
    /// transporte y que `ejecutar` lleve la orden como texto o como lista,
    /// una sola. Todo lo demás (rangos, rutas, permisos) lo decide el
    /// servidor, que es quien lo sabe.
    pub fn validar(&self) -> Result<(), ErrorCliente> {
        match self {
            Self::EscribirFichero { contenido, .. } if contenido.len() > TOPE_CONTENIDO => {
                return Err(demasiado_grande(format!(
                    "el contenido pesa {} bytes y el máximo por escritura es 1 MiB; trocéalo.",
                    contenido.len()
                )));
            }
            Self::Ejecutar { orden, argv, .. } if orden.is_some() == argv.is_some() => {
                return Err(ErrorCliente::puerta(
                    CodigoError::PeticionInvalida,
                    "«ejecutar» lleva la orden como texto (`orden`) o como lista de argumentos \
                     (`argv`): una de las dos, no las dos ni ninguna.",
                ));
            }
            _ => {}
        }
        Ok(())
    }
}

fn demasiado_grande(mensaje: String) -> ErrorCliente {
    ErrorCliente::puerta(CodigoError::DemasiadoGrande, mensaje)
}

// ----------------------------------------------------------- la conexión

type Entrega = Result<MensajePuertaServidor, ErrorCliente>;

/// Cuántas llamadas abandonadas antes de su acuse se recuerdan como mucho por
/// conexión, a la espera de su número para cancelarlas. Cada una se olvida al
/// llegar su respuesta; el tope es para un servidor que no contesta.
const TOPE_ABANDONADAS: usize = 64;

/// Una llamada de esta conexión: quien espera su respuesta y, para cancelarla
/// si se abandona, el número de su petición en el servidor.
struct EnVuelo {
    /// Quien espera la respuesta; `None` cuando ya se entregó o se abandonó.
    emisor: Option<oneshot::Sender<Entrega>>,
    /// El número de la petición en el servidor: el que sigue `esperar` desde
    /// el principio o, si la llamada la crea, el de su acuse (`Aceptada`).
    peticion: Option<u64>,
    /// ¿Se cancela su petición si la llamada se abandona? Las que pueden
    /// quedar esperando la aprobación de la persona y `esperar`
    /// (`puede_quedar_pendiente` y `peticion_seguida`).
    cancelable: bool,
    /// Se abandonó antes del acuse: se cancela en cuanto se sepa su número.
    abandonada: bool,
    /// Ya llegó su respuesta final (un resultado o un error, no un
    /// `Pendiente`): aunque la llamada se suelte antes de leerla, la petición
    /// terminó y no hay nada que cancelar.
    respuesta_final: bool,
}

/// Una conexión abierta con el servidor: el escritor, las peticiones en vuelo y
/// el estado de cierre. Su único lector es una tarea (`bucle_lectura`) que
/// reparte las respuestas por `id`.
struct Conexion {
    escritor: Mutex<OwnedWriteHalf>,
    pendientes: MutexStd<HashMap<u64, EnVuelo>>,
    siguiente_id: AtomicU64,
    cerrada: AtomicBool,
    /// Por qué se cerró, si el servidor lo dijo (`Error` sin petición).
    motivo: MutexStd<Option<ErrorCliente>>,
    plazo_escritura: Duration,
    /// Quién habla (`magi mcp` o `magi agente`): decide cómo se dice al
    /// agente que siga una petición (`con_numero`).
    cliente: ClientePuerta,
    /// La generación de la clave con la que saludó (`ClaveActual`): si el
    /// servidor dice que no vale, se relee el fichero solo si nadie lo hizo ya.
    generacion: u64,
    /// Su clave dejó de valer y hay otra: no se usa para llamadas nuevas y se
    /// cierra en cuanto no le queda ninguna en vuelo (`cerrar_si_sobra`).
    retirada: AtomicBool,
}

/// ¿Puede la petición quedar esperando la aprobación de la persona? Las que
/// cambian algo, sí; las lecturas no esperan a nadie, `cancelar` ya es la
/// cancelación y `esperar` sigue una petición que ya existe (su número va en
/// el mensaje: `peticion_seguida`).
fn puede_quedar_pendiente(mensaje: &MensajePuertaCliente) -> bool {
    matches!(
        mensaje,
        MensajePuertaCliente::Ejecutar { .. }
            | MensajePuertaCliente::EscribirFichero { .. }
            | MensajePuertaCliente::AccionServicio { .. }
            | MensajePuertaCliente::LanzarSnippet { .. }
    )
}

/// La petición que sigue `esperar(N)`: la `N`, que se conoce desde el
/// principio. Pasado el primer tramo de 50 s, toda espera de una aprobación va
/// por `esperar`, así que soltarlo a medias (el anfitrión MCP cancela la
/// llamada) cancela esa petición como soltar la llamada que la creó (D503).
/// Las lecturas y `cancelar` no siguen ninguna.
fn peticion_seguida(mensaje: &MensajePuertaCliente) -> Option<u64> {
    match mensaje {
        MensajePuertaCliente::Esperar { peticion, .. } => Some(*peticion),
        _ => None,
    }
}

/// Retira una llamada de las pendientes al soltarse, para que no quede una
/// entrada huérfana, y cancela su petición si la llamada no terminó (D503).
///
/// Una llamada que se suelta sin terminar (el anfitrión MCP la canceló y se
/// tiró su futuro) dejaría en el servidor una petición viva y aprobable en MAGI
/// que el agente no puede seguir, porque nunca recibió su número. Con el acuse
/// (`Aceptada`) ya se sabe, y se manda `Cancelar` por él; si el acuse aún no
/// llegó, la llamada queda apuntada como abandonada y se cancela en cuanto
/// llegue. `esperar(N)` cancela la `N`. Una llamada que terminó (con su
/// respuesta, aunque sea `pendiente` tras el tramo de 50 s, con un error o
/// pasado su plazo) no cancela nada: `magi agente` sale con 75 y la petición
/// sigue (D502). Tampoco una cuya respuesta final ya llegó, aunque se suelte
/// antes de leerla: la petición terminó, y el `Cancelar` iría por una petición
/// que ya no está viva.
struct GuardiaPendiente {
    conexion: Arc<Conexion>,
    id: u64,
    /// La llamada terminó: soltarla ya no cancela nada.
    terminada: bool,
}

impl Drop for GuardiaPendiente {
    fn drop(&mut self) {
        let mut pendientes = self
            .conexion
            .pendientes
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(mut en_vuelo) = pendientes.remove(&self.id) else {
            return;
        };
        if self.terminada || !en_vuelo.cancelable || en_vuelo.respuesta_final {
            drop(pendientes);
            self.conexion.cerrar_si_sobra();
            return;
        }
        match en_vuelo.peticion {
            Some(peticion) => {
                drop(pendientes);
                // Si la conexión está retirada, se cierra tras mandar el
                // `Cancelar` (lo hace la tarea de `cancelar_aparte`).
                self.conexion.cancelar_aparte(peticion);
            }
            // Sin acuse todavía (y sin respuesta): se cancela cuando llegue.
            None if en_vuelo.emisor.is_some() => {
                let abandonadas = pendientes.values().filter(|otra| otra.abandonada).count();
                if abandonadas < TOPE_ABANDONADAS {
                    en_vuelo.emisor = None;
                    en_vuelo.abandonada = true;
                    pendientes.insert(self.id, en_vuelo);
                } else {
                    drop(pendientes);
                    self.conexion.cerrar_si_sobra();
                }
            }
            // Sin emisor y sin número: no hay nada que cancelar (un
            // `Pendiente` habría traído el número, y una respuesta final ya
            // salió arriba).
            None => {
                drop(pendientes);
                self.conexion.cerrar_si_sobra();
            }
        }
    }
}

enum FalloLlamada {
    /// Ni un solo byte del mensaje salió hacia el servidor: se puede repetir en
    /// otra conexión sin riesgo.
    ///
    /// Una línea escrita a medias **no** es lo mismo: el servidor lee con
    /// `LinesCodec`, que al llegar el fin del flujo da por buena la última
    /// línea aunque le falte el salto, así que ese mensaje pudo ejecutarse y no
    /// se repite nunca.
    NoEnviado,
    Error(ErrorCliente),
}

/// Cómo falló el envío de una línea.
enum FalloEnvio {
    /// No salió ni un byte (o la conexión ya estaba cerrada antes de escribir).
    NoSalio,
    /// Pudo salir algo: la línea puede haber llegado entera o a medias.
    PudoSalir,
}

/// La línea y su salto de línea juntos, para escribirlos de una vez. En
/// `Zeroizing`: puede llevar la clave del agente o una contraseña del llavero.
fn con_salto(linea: &str) -> Zeroizing<Vec<u8>> {
    let mut cuerpo = Zeroizing::new(Vec::with_capacity(linea.len() + 1));
    cuerpo.extend_from_slice(linea.as_bytes());
    cuerpo.push(b'\n');
    cuerpo
}

/// Como `write_all` y `flush`, pero contando cuántos bytes han salido, para
/// saber después si la línea llegó a empezar a salir (`escritos` vive fuera:
/// no se pierde si el plazo corta la escritura).
async fn escribir_todo(
    escritor: &mut OwnedWriteHalf,
    cuerpo: &[u8],
    escritos: &mut usize,
) -> io::Result<()> {
    while *escritos < cuerpo.len() {
        let salieron = escritor.write(&cuerpo[*escritos..]).await?;
        if salieron == 0 {
            return Err(io::Error::from(io::ErrorKind::WriteZero));
        }
        *escritos += salieron;
    }
    escritor.flush().await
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

    /// Falla todas las llamadas en vuelo con `error`; las que ya tienen su
    /// petición registrada en el servidor, con su número y cómo seguirla.
    fn fallar_pendientes(&self, error: &ErrorCliente) {
        let emisores: Vec<_> = self
            .pendientes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain()
            .filter_map(|(_, en_vuelo)| en_vuelo.emisor.map(|emisor| (emisor, en_vuelo.peticion)))
            .collect();
        for (emisor, peticion) in emisores {
            let _ = emisor.send(Err(con_numero(error.clone(), peticion, self.cliente)));
        }
    }

    /// El número de la petición de una llamada, si ya se conoce.
    fn numero_de(&self, id: u64) -> Option<u64> {
        self.pendientes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&id)
            .and_then(|en_vuelo| en_vuelo.peticion)
    }

    /// ¿Hay alguna petición propia esperando respuesta? Las abandonadas no
    /// cuentan: ya no hay nadie esperándolas.
    fn hay_peticiones_en_vuelo(&self) -> bool {
        self.pendientes
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .values()
            .any(|en_vuelo| en_vuelo.emisor.is_some())
    }

    fn entregar(self: &Arc<Self>, id: u64, mensaje: MensajePuertaServidor) {
        let mut pendientes = self
            .pendientes
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // Sin nadie esperando (se agotó el plazo o la llamada ya terminó): la
        // respuesta tardía se descarta.
        let Some(en_vuelo) = pendientes.get_mut(&id) else {
            return;
        };
        if en_vuelo.abandonada {
            // Una llamada abandonada sin acuse: de un servidor que no lo
            // manda, `Pendiente` es lo primero que trae su número.
            pendientes.remove(&id);
            drop(pendientes);
            if let MensajePuertaServidor::Pendiente {
                peticion,
                estado: EstadoPeticion::Pendiente,
                ..
            } = mensaje
            {
                self.cancelar_aparte(peticion);
            } else {
                self.cerrar_si_sobra();
            }
            return;
        }
        // La entrada se queda hasta que la llamada la retire (su guarda):
        // así sigue sabiendo el número de su petición y si la respuesta era
        // final. Si se suelta antes de leerla, un `Pendiente` deja la petición
        // viva y se cancela; un resultado o un error, no (ya terminó).
        match &mensaje {
            MensajePuertaServidor::Pendiente { peticion, .. } => {
                // De un servidor sin acuse, el `Pendiente` trae el número.
                if en_vuelo.cancelable && en_vuelo.peticion.is_none() {
                    en_vuelo.peticion = Some(*peticion);
                }
            }
            _ => en_vuelo.respuesta_final = true,
        }
        if let Some(emisor) = en_vuelo.emisor.take() {
            drop(pendientes);
            let _ = emisor.send(Ok(mensaje));
        }
    }

    /// El acuse de una llamada propia (`Aceptada`): se apunta el número de su
    /// petición para poder cancelarla. Si la llamada ya se abandonó, se cancela
    /// ahora. No es una respuesta: la llamada sigue esperando la suya.
    fn aceptada(self: &Arc<Self>, id: u64, peticion: u64) {
        let cancelar = {
            let mut pendientes = self
                .pendientes
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            match pendientes.get_mut(&id) {
                Some(en_vuelo) if en_vuelo.abandonada => {
                    pendientes.remove(&id);
                    true
                }
                Some(en_vuelo) if en_vuelo.cancelable && en_vuelo.peticion.is_none() => {
                    en_vuelo.peticion = Some(peticion);
                    false
                }
                // Una lectura, `cancelar`, `esperar` (ya sabe qué petición
                // sigue: un acuse no la cambia) o un id que no es de ninguna
                // llamada en vuelo: nada que apuntar.
                _ => false,
            }
        };
        if cancelar {
            self.cancelar_aparte(peticion);
        }
    }

    /// Manda `Cancelar` por una petición propia en una tarea aparte (quien lo
    /// pide puede ser un `Drop`, que no espera). Su respuesta no la espera
    /// nadie: llega con un id sin llamada y se descarta. Sin runtime (el
    /// proceso ya se está cerrando), no se manda: el servidor cancela las
    /// pendientes de `magi mcp` al cerrarse su conexión.
    fn cancelar_aparte(self: &Arc<Self>, peticion: u64) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let conexion = Arc::clone(self);
        runtime.spawn(async move {
            if conexion.cerrada() {
                return;
            }
            let id = conexion.siguiente_id.fetch_add(1, Ordering::SeqCst);
            if let Ok(linea) = codificar(&MensajePuertaCliente::Cancelar { id, peticion }) {
                if conexion.enviar(&linea).await.is_err() {
                    tracing::debug!("no se pudo cancelar la petición abandonada {peticion}");
                }
            }
            // Una conexión retirada se cierra cuando ya no le queda nada: el
            // `Cancelar` ya salió.
            conexion.cerrar_si_sobra();
        });
    }

    /// Deja de usar la conexión porque su clave ya no vale y hay otra: ninguna
    /// llamada nueva la toma (ya no está en `Puerta.conexion`), y se cierra en
    /// cuanto no le queda ninguna en vuelo. Las que siguen (un `esperar`) no se
    /// cortan: cerrar una conexión de `magi mcp` haría que el servidor cancelara
    /// sus pendientes.
    fn retirar(self: &Arc<Self>) {
        self.retirada.store(true, Ordering::SeqCst);
        self.cerrar_si_sobra();
    }

    /// Cierra una conexión retirada que ya no tiene llamadas en vuelo. La marca
    /// de cerrada se pone con las pendientes bloqueadas: una llamada que se
    /// registra después la ve y se repite en otra conexión (`NoEnviado`).
    fn cerrar_si_sobra(self: &Arc<Self>) {
        if !self.retirada.load(Ordering::SeqCst) || self.cerrada() {
            return;
        }
        {
            let pendientes = self
                .pendientes
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if !pendientes.is_empty() {
                return;
            }
            self.cerrada.store(true, Ordering::SeqCst);
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let conexion = Arc::clone(self);
        runtime.spawn(async move { conexion.cerrar_escritura().await });
    }

    /// Escribe una línea y su salto en una sola escritura, con plazo, bajo el
    /// cerrojo del escritor (dos líneas nunca se mezclan).
    ///
    /// Si falla o se agota el plazo, la conexión queda cerrada de inmediato y
    /// sin soltar el cerrojo: nadie escribe detrás de una línea a medias. El
    /// fallo dice si no salió ni un byte (`NoSalio`: repetir en otra conexión
    /// es seguro) o si pudo salir algo (`PudoSalir`: nunca se repite).
    async fn enviar(&self, linea: &str) -> Result<(), FalloEnvio> {
        let cuerpo = con_salto(linea);
        let mut escritor = self.escritor.lock().await;
        if self.cerrada() {
            return Err(FalloEnvio::NoSalio);
        }
        let mut escritos = 0usize;
        let resultado = tokio::time::timeout(
            self.plazo_escritura,
            escribir_todo(&mut escritor, &cuerpo, &mut escritos),
        )
        .await;
        if matches!(resultado, Ok(Ok(()))) {
            return Ok(());
        }
        self.cerrada.store(true, Ordering::SeqCst);
        let _ = tokio::time::timeout(Duration::from_secs(1), escritor.shutdown()).await;
        Err(if escritos == 0 {
            FalloEnvio::NoSalio
        } else {
            FalloEnvio::PudoSalir
        })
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
    /// respuesta, con plazo. Si se suelta a medias, su guarda la cancela
    /// (`GuardiaPendiente`).
    async fn llamar(
        self: &Arc<Self>,
        construir: &(dyn Fn(u64) -> MensajePuertaCliente + Sync),
        plazo: Duration,
    ) -> Result<MensajePuertaServidor, FalloLlamada> {
        let id = self.siguiente_id.fetch_add(1, Ordering::SeqCst);
        let mensaje = construir(id);
        let seguida = peticion_seguida(&mensaje);
        let cancelable = puede_quedar_pendiente(&mensaje) || seguida.is_some();
        let linea = codificar(&mensaje).map_err(|_| {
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
            .insert(
                id,
                EnVuelo {
                    emisor: Some(emisor),
                    peticion: seguida,
                    cancelable,
                    abandonada: false,
                    respuesta_final: false,
                },
            );
        let mut guardia = GuardiaPendiente {
            conexion: Arc::clone(self),
            id,
            terminada: false,
        };
        // Si la lectura ya terminó, nadie va a contestar: se mira después de
        // registrar la petición, para no perder la carrera con el cierre.
        if self.cerrada() {
            guardia.terminada = true;
            return Err(FalloLlamada::NoEnviado);
        }
        // La línea sale en una tarea aparte: si la llamada se suelta a mitad
        // de la escritura, la línea termina de salir entera y nadie escribe
        // detrás de un trozo.
        let envio = tokio::spawn({
            let conexion = Arc::clone(self);
            async move { conexion.enviar(&linea).await }
        });
        match envio.await {
            Ok(Ok(())) => {}
            Ok(Err(FalloEnvio::NoSalio)) => {
                guardia.terminada = true;
                return Err(FalloLlamada::NoEnviado);
            }
            // Puede haber salido entera o a medias: el servidor pudo
            // ejecutarla, así que no se repite.
            Ok(Err(FalloEnvio::PudoSalir)) | Err(_) => {
                guardia.terminada = true;
                return Err(FalloLlamada::Error(self.error_tras_enviar(
                    self.motivo().unwrap_or_else(conexion_cortada),
                    id,
                )));
            }
        }
        let respuesta = tokio::time::timeout(plazo, receptor).await;
        guardia.terminada = true;
        match respuesta {
            Ok(Ok(Ok(mensaje))) => Ok(mensaje),
            // Ya con su número, si lo tenía (`fallar_pendientes`).
            Ok(Ok(Err(error))) => Err(FalloLlamada::Error(error)),
            Ok(Err(_)) => Err(FalloLlamada::Error(
                self.error_tras_enviar(self.motivo().unwrap_or_else(conexion_cortada), id),
            )),
            Err(_) => Err(FalloLlamada::Error(
                self.error_tras_enviar(sin_respuesta(), id),
            )),
        }
    }

    /// Un error de una llamada que ya salió: con el número de su petición, si
    /// ya se conoce (la entrada sigue ahí hasta que la suelte su guarda).
    fn error_tras_enviar(&self, error: ErrorCliente, id: u64) -> ErrorCliente {
        con_numero(error, self.numero_de(id), self.cliente)
    }
}

// ----------------------------------------------------------------- llavero

/// Lo que limita las búsquedas en el llavero de este proceso, compartido por
/// todas sus conexiones: cuántas pueden estar vivas a la vez (cada una es un
/// proceso hijo, y un servidor que insiste no puede agotar procesos ni hilos)
/// y cuántas se atienden por minuto (ni puede usar el llavero de oráculo).
struct ControlLlavero {
    simultaneas: Arc<Semaphore>,
    ventana: MutexStd<VecDeque<Instant>>,
    por_minuto: usize,
}

impl ControlLlavero {
    fn nuevo(simultaneas: usize, por_minuto: usize) -> Self {
        Self {
            simultaneas: Arc::new(Semaphore::new(simultaneas)),
            ventana: MutexStd::new(VecDeque::new()),
            por_minuto,
        }
    }

    /// ¿Se atiende ahora una petición de llavero? Con permiso (que se suelta
    /// al acabar la búsqueda, no al vencer su plazo) o sin él, si ya hay
    /// demasiadas.
    fn admitir(&self) -> Option<OwnedSemaphorePermit> {
        let ahora = Instant::now();
        let mut ventana = self.ventana.lock().unwrap_or_else(PoisonError::into_inner);
        while ventana
            .front()
            .is_some_and(|antes| ahora.duration_since(*antes) >= Duration::from_secs(60))
        {
            ventana.pop_front();
        }
        if ventana.len() >= self.por_minuto {
            return None;
        }
        let permiso = Arc::clone(&self.simultaneas).try_acquire_owned().ok()?;
        ventana.push_back(ahora);
        Some(permiso)
    }
}

/// ¿Son el host y el usuario de una petición de llavero algo que se pueda
/// buscar? Acotados y sin caracteres de control: van como argumentos de
/// `secret-tool` o `security`, y los manda un servidor al que solo se le ha
/// comprobado el socket. Tampoco pueden empezar por `-` (los tomaría por una
/// opción).
fn campos_de_llavero_validos(host: &str, usuario: &str) -> bool {
    [host, usuario].iter().all(|campo| {
        !campo.is_empty()
            && campo.len() <= MAX_CAMPO_LLAVERO
            && !campo.starts_with('-')
            && !campo.chars().any(char::is_control)
    })
}

/// El único lector de la conexión: reparte cada respuesta a quien la espera y
/// contesta a `PideLlavero`. Al terminar (cierre, línea ilegible o demasiado
/// grande) da la conexión por perdida y avisa a las peticiones en vuelo.
///
/// `PideLlavero` solo se atiende si hay una petición propia en vuelo, con host
/// y usuario válidos y dentro de los topes de `ControlLlavero`; si no, se
/// contesta «sin contraseña» (el servidor lo refleja como `sin_credenciales`).
/// Sin una petición propia en vuelo, y solo eso (con llavero y campos
/// válidos), la respuesta lleva además `aplazar`: no es que la contraseña no
/// esté, es que ahora no se busca, y el servidor la pide otra vez en la
/// siguiente llamada (D503).
async fn bucle_lectura(
    conexion: Arc<Conexion>,
    mut lector: FramedRead<OwnedReadHalf, LinesCodec>,
    llavero: Option<Arc<dyn LlaveroHost>>,
    control: Arc<ControlLlavero>,
    plazo_llavero: Duration,
) {
    let defecto = loop {
        let linea = match lector.next().await {
            // Lo que siga en vuelo ya salió hacia el servidor.
            None => break conexion_cortada(),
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
                // Solo con llavero (no la línea de órdenes), con una petición
                // propia en vuelo y con campos que se puedan buscar; después,
                // los topes. Todo lo demás se contesta «sin contraseña», y lo
                // que solo falla por no tener una llamada en vuelo, aplazado:
                // la línea de órdenes, unos campos que no valen o los topes no
                // cambian en la siguiente llamada, y ahí no se aplaza.
                let buscable = llavero.is_some() && campos_de_llavero_validos(&host, &usuario);
                let en_vuelo = conexion.hay_peticiones_en_vuelo();
                let aplazar = buscable && !en_vuelo;
                let permiso = if buscable && en_vuelo {
                    control.admitir()
                } else {
                    None
                };
                let conexion = Arc::clone(&conexion);
                let llavero = llavero.clone();
                tokio::spawn(async move {
                    let contrasena = match permiso {
                        Some(permiso) => {
                            buscar_en_llavero(llavero, host, usuario, plazo_llavero, Some(permiso))
                                .await
                        }
                        None => None,
                    };
                    let respuesta = MensajePuertaCliente::Llavero {
                        peticion,
                        contrasena,
                        aplazar,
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
            MensajePuertaServidor::Aceptada { id, peticion } => {
                // El acuse no es la respuesta: la llamada sigue esperando la
                // suya, pero ya se sabe qué cancelar si se abandona (D503).
                conexion.aceptada(id, peticion);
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
        // El acuse no contesta a ninguna llamada: lo atiende `bucle_lectura`
        // aparte (`Conexion::aceptada`).
        MensajePuertaServidor::Bienvenida { .. }
        | MensajePuertaServidor::Rechazo { .. }
        | MensajePuertaServidor::Aceptada { .. }
        | MensajePuertaServidor::PideLlavero { .. } => None,
    }
}

/// Busca la contraseña de un host en el llavero para contestar a
/// `PideLlavero`. Sin llavero, con host o usuario que no se puedan buscar, sin
/// entrada, con un fallo o pasado el plazo, `None`: el servidor lo refleja como
/// `sin_credenciales`. La búsqueda va en un hilo aparte (`secret-tool` y el
/// Llavero de macOS bloquean) y el resultado nunca se escribe en un log.
///
/// Esta función no aplica los topes de `ControlLlavero` (a la vez y por
/// minuto): son de la conexión, y los aplica quien lee el socket.
pub async fn resolver_contrasena(
    llavero: Option<Arc<dyn LlaveroHost>>,
    host: String,
    usuario: String,
    plazo: Duration,
) -> Option<Secreto> {
    if !campos_de_llavero_validos(&host, &usuario) {
        tracing::debug!("llavero: host o usuario que no se pueden buscar");
        return None;
    }
    buscar_en_llavero(llavero, host, usuario, plazo, None).await
}

/// La búsqueda en sí. El `permiso` (si lo hay) se suelta cuando termina el
/// hilo de la búsqueda, no cuando vence el plazo: un llavero colgado sigue
/// contando como búsqueda viva y no deja que se acumulen otras.
async fn buscar_en_llavero(
    llavero: Option<Arc<dyn LlaveroHost>>,
    host: String,
    usuario: String,
    plazo: Duration,
    permiso: Option<OwnedSemaphorePermit>,
) -> Option<Secreto> {
    let llavero = llavero?;
    let busqueda = tokio::task::spawn_blocking(move || {
        let resultado = llavero.recuperar_contrasena(&host, &usuario);
        drop(permiso);
        resultado
    });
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

/// De dónde sale la clave de la puerta (informe de la 18b, §7.9).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FuenteClave {
    /// `MAGI_AGENTE_CLAVE` (o una clave dada a mano): no se relee nunca. Con
    /// un fichero de respaldo (`magi mcp`), un `clave_no_valida` prueba ese
    /// fichero y, si trae otra clave, la fuente pasa a ser `Fichero`.
    Entorno,
    /// `agentes.clave`: se relee una vez por llamada ante `clave_no_valida`.
    Fichero(PathBuf),
}

/// Cómo se lee `agentes.clave`: `clave::leer` (las pruebas lo cambian).
pub type LectorClave = Arc<dyn Fn(&Path) -> Result<Secreto, MotivoSinClave> + Send + Sync>;

/// La clave que usa la puerta ahora. La generación sube cada vez que una
/// relectura trae otra: una conexión sabe con cuál saludó, y una llamada que
/// recibe `clave_no_valida` con una generación ya superada no relee (ya lo hizo
/// otra) y se repite con la nueva.
struct ClaveActual {
    clave: Option<Secreto>,
    /// Por qué no hay clave (el fichero falta o no es seguro), para
    /// `sin_clave`. Solo con `clave` en `None`.
    motivo: Option<MotivoSinClave>,
    generacion: u64,
    /// De dónde sale: cambia de `Entorno` a `Fichero` si la del entorno deja
    /// de valer y el fichero de respaldo trae otra.
    fuente: FuenteClave,
}

/// Lo que dejó una relectura de `agentes.clave`.
enum Relectura {
    /// Hay otra clave (esta llamada la leyó, u otra lo hizo antes): se repite
    /// la llamada con ella.
    Nueva,
    /// El fichero trae la misma clave: sigue sin valer.
    Igual,
    /// El fichero ya no se puede usar: `sin_clave` con el motivo.
    SinClave(MotivoSinClave),
}

/// Un fallo al abrir la conexión, con la generación de la clave que se probó.
#[derive(Debug)]
struct FalloConexion {
    error: ErrorCliente,
    generacion: u64,
}

/// El cliente de la puerta: abre la conexión cuando hace falta, la reabre si se
/// cae y reparte las respuestas por `id`. Compartible entre tareas
/// (`Arc<Puerta>`): varias peticiones pueden estar en vuelo a la vez.
pub struct Puerta {
    ruta: PathBuf,
    clave: MutexStd<ClaveActual>,
    /// `agentes.clave`, para probarlo si la puerta rechaza la clave del
    /// entorno (solo `magi mcp`).
    respaldo: Option<PathBuf>,
    lector: LectorClave,
    /// El nombre que declara el agente, sin normalizar (lo normaliza el
    /// servidor): `MAGI_AGENTE_NOMBRE`, `--nombre` o el del cliente MCP.
    nombre: MutexStd<Option<String>>,
    cliente: ClientePuerta,
    llavero: Option<Arc<dyn LlaveroHost>>,
    control_llavero: Arc<ControlLlavero>,
    arranque: Option<Arranque>,
    servidor_vivo: Option<ServidorVivo>,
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
            .field("fuente", &self.fuente())
            .field("con_clave", &self.tiene_clave())
            .field("con_llavero", &self.llavero.is_some())
            .field("con_arranque", &self.arranque.is_some())
            .finish_non_exhaustive()
    }
}

/// Por qué no se pudo abrir el socket de la puerta.
enum ErrorSocket {
    /// El sistema lo dijo (no existe, rechaza la conexión, sin permiso...).
    Io(io::Error),
    /// El socket, su carpeta o quien lo escucha no son de este usuario: no se
    /// ha hablado con él.
    NoConfiable,
}

/// ¿Es la carpeta de la puerta de confianza? Una carpeta de verdad (no un
/// enlace: se mira sin seguirlos), de este usuario y sin permisos para grupo ni
/// otros.
fn carpeta_de_confianza(meta: &std::fs::Metadata, euid: u32) -> bool {
    meta.file_type().is_dir() && meta.uid() == euid && meta.mode() & 0o077 == 0
}

/// ¿Es el socket de confianza? Un socket de verdad (no un enlace ni otro tipo
/// de fichero), de este usuario y sin permisos para grupo ni otros.
fn socket_de_confianza(meta: &std::fs::Metadata, euid: u32) -> bool {
    meta.file_type().is_socket() && meta.uid() == euid && meta.mode() & 0o077 == 0
}

/// Lo que se ve del socket de la puerta antes de hablar con él. Es la única
/// comprobación de confianza: la usan este cliente y `magi agente comprobar`
/// (T121).
pub(crate) enum PreviaSocket {
    Confiable,
    /// No se pudo mirar: no existe o no se deja ver (un servidor parado, no un
    /// fallo de confianza).
    Falta(io::Error),
    /// El socket o su carpeta no son de este usuario, son enlaces o tienen
    /// permisos para grupo u otros: no se habla con él.
    NoConfiable,
}

/// Propietario, permisos y que no haya enlaces simbólicos en la carpeta ni en
/// el socket, mirados sin seguirlos.
pub(crate) fn mirar_socket_de_puerta(ruta: &Path, euid: u32) -> PreviaSocket {
    let Some(carpeta) = ruta.parent() else {
        return PreviaSocket::NoConfiable;
    };
    let meta_carpeta = match std::fs::symlink_metadata(carpeta) {
        Ok(meta) => meta,
        Err(error) => return PreviaSocket::Falta(error),
    };
    if !carpeta_de_confianza(&meta_carpeta, euid) {
        return PreviaSocket::NoConfiable;
    }
    match std::fs::symlink_metadata(ruta) {
        Ok(meta) if socket_de_confianza(&meta, euid) => PreviaSocket::Confiable,
        Ok(_) => PreviaSocket::NoConfiable,
        Err(error) => PreviaSocket::Falta(error),
    }
}

/// Lo que se comprueba antes de conectar. Lo que no existe no es un fallo de
/// confianza, es un servidor parado (`Io`).
fn comprobar_propiedad_previa(ruta: &Path, euid: u32) -> Result<(), ErrorSocket> {
    match mirar_socket_de_puerta(ruta, euid) {
        PreviaSocket::Confiable => Ok(()),
        PreviaSocket::Falta(error) => Err(ErrorSocket::Io(error)),
        PreviaSocket::NoConfiable => Err(ErrorSocket::NoConfiable),
    }
}

impl Puerta {
    /// Un cliente hacia `ruta` (el socket de la puerta) con la clave dada, que
    /// no se relee (`FuenteClave::Entorno`). Sin clave, toda petición da
    /// `sin_clave` sin tocar el socket.
    #[must_use]
    pub fn nueva(ruta: PathBuf, clave: Option<Secreto>, cliente: ClientePuerta) -> Self {
        Self {
            ruta,
            clave: MutexStd::new(ClaveActual {
                clave,
                motivo: None,
                generacion: 0,
                fuente: FuenteClave::Entorno,
            }),
            respaldo: None,
            lector: Arc::new(|ruta: &Path| super::clave::leer(ruta)),
            nombre: MutexStd::new(None),
            cliente,
            llavero: None,
            control_llavero: Arc::new(ControlLlavero::nuevo(
                LLAVERO_CONCURRENTES,
                LLAVERO_POR_MINUTO,
            )),
            arranque: None,
            servidor_vivo: None,
            plazos: Plazos::default(),
            conexion: Mutex::new(None),
        }
    }

    /// El cliente de este equipo: el socket de `servidor::puerta::ruta_puerta`,
    /// la clave de `MAGI_AGENTE_CLAVE` o, si no está, la de `agentes.clave`
    /// (que se relee ante `clave_no_valida`), y el nombre de
    /// `MAGI_AGENTE_NOMBRE`. En `magi mcp`, `agentes.clave` es además el
    /// respaldo de la clave del entorno ([`Self::con_respaldo_de_clave`]).
    ///
    /// **Toma** la clave del entorno: la lee y la quita del entorno del
    /// proceso, para que ningún proceso hijo (el llavero, el servidor que se
    /// arranca) la herede. Llámala una sola vez y antes de crear hilos
    /// (`remove_var` no es seguro con otros hilos leyendo el entorno).
    #[must_use]
    pub fn desde_entorno(rutas: &Rutas, cliente: ClientePuerta) -> Self {
        let socket = crate::servidor::puerta::ruta_puerta(rutas);
        let puerta = match tomar_clave_del_entorno() {
            Some(clave) if cliente == ClientePuerta::Mcp => {
                Self::nueva(socket, Some(clave), cliente)
                    .con_respaldo_de_clave(super::clave::ruta(rutas))
            }
            Some(clave) => Self::nueva(socket, Some(clave), cliente),
            None => {
                Self::nueva(socket, None, cliente).con_fichero_de_clave(super::clave::ruta(rutas))
            }
        }
        .con_nombre(super::nombre::de_entorno());
        if arranque_desactivado() {
            return puerta;
        }
        // Sin servidor, se arranca (informe §4.2 y §7.15): la persona no tiene
        // que haber abierto MAGI antes de que el agente pida algo. El servidor
        // no hereda la clave ni el entorno del agente
        // (`cliente::lanzar_servidor_para_agente`) y, si ya hay uno en marcha
        // (tiene el lock), nunca se lanza otro.
        let rutas_arranque = rutas.clone();
        let ruta_lock = crate::servidor::ruta_lock(rutas);
        puerta
            .con_arranque(Arc::new(move || {
                crate::cliente::lanzar_servidor_para_agente(&rutas_arranque);
            }))
            .con_servidor_vivo(Arc::new(move || !crate::cliente::lock_libre(&ruta_lock)))
    }

    /// El llavero con el que se contesta a `PideLlavero` (solo `magi mcp`; la
    /// línea de órdenes no llega al llavero y contesta `None`).
    #[must_use]
    pub fn con_llavero(mut self, llavero: Arc<dyn LlaveroHost>) -> Self {
        self.llavero = Some(llavero);
        self
    }

    /// Cambia los topes de las búsquedas en el llavero (a la vez y por
    /// minuto). Solo para las pruebas.
    #[doc(hidden)]
    #[must_use]
    pub fn con_topes_de_llavero(mut self, simultaneas: usize, por_minuto: usize) -> Self {
        self.control_llavero = Arc::new(ControlLlavero::nuevo(simultaneas, por_minuto));
        self
    }

    /// Lo que se hace cuando no hay servidor al que hablar: arrancarlo
    /// (informe de la Fase 18, §4.2 y §7.15). `desde_entorno` lo enchufa con
    /// `cliente::lanzar_servidor_para_agente`, que no le pasa
    /// `MAGI_AGENTE_CLAVE` ni el entorno del agente.
    #[must_use]
    pub fn con_arranque(mut self, arranque: Arranque) -> Self {
        self.arranque = Some(arranque);
        self
    }

    /// Cómo saber si ya hay un servidor en marcha (su lock tomado). Con
    /// arranque y servidor vivo, un socket de puerta que falta no lanza otro
    /// servidor: dice que es un servidor sin puerta.
    #[must_use]
    pub fn con_servidor_vivo(mut self, servidor_vivo: ServidorVivo) -> Self {
        self.servidor_vivo = Some(servidor_vivo);
        self
    }

    #[must_use]
    pub fn con_plazos(mut self, plazos: Plazos) -> Self {
        self.plazos = plazos;
        self
    }

    /// Cómo se lee `agentes.clave` (las pruebas no tocan el sistema de
    /// ficheros). Ponlo antes de [`Self::con_fichero_de_clave`].
    #[doc(hidden)]
    #[must_use]
    pub fn con_lector_clave(mut self, lector: LectorClave) -> Self {
        self.lector = lector;
        self
    }

    /// La clave sale de `agentes.clave` en `ruta` (`FuenteClave::Fichero`): se
    /// lee ahora y se relee una vez por llamada ante `clave_no_valida`. Si no
    /// se puede usar, las peticiones dan `sin_clave` con el motivo.
    #[must_use]
    pub fn con_fichero_de_clave(mut self, ruta: PathBuf) -> Self {
        let leida = (self.lector)(&ruta);
        let actual = self.clave.get_mut().unwrap_or_else(PoisonError::into_inner);
        match leida {
            Ok(clave) => {
                actual.clave = Some(clave);
                actual.motivo = None;
            }
            Err(motivo) => {
                actual.clave = None;
                actual.motivo = Some(motivo);
            }
        }
        actual.fuente = FuenteClave::Fichero(ruta);
        self
    }

    /// Con la clave del entorno, `agentes.clave` en `ruta` es su respaldo
    /// (solo `magi mcp`): si la puerta dice `clave_no_valida`, se lee una vez
    /// por llamada (con las comprobaciones de `clave::leer`) y, si trae otra
    /// clave, se repite la llamada con ella y la fuente pasa a ser
    /// `FuenteClave::Fichero` desde ese momento. Si no se puede usar o trae la
    /// misma, la llamada da el `clave_no_valida` de siempre. Con la clave del
    /// fichero no cambia nada.
    #[must_use]
    pub fn con_respaldo_de_clave(mut self, ruta: PathBuf) -> Self {
        self.respaldo = Some(ruta);
        self
    }

    /// El nombre que declara el agente (`MAGI_AGENTE_NOMBRE` o `--nombre`);
    /// `None` o vacío no cambia nada. Se recorta a lo que mira el servidor.
    #[must_use]
    pub fn con_nombre(self, nombre: Option<String>) -> Self {
        if let Some(nombre) = nombre.as_deref().and_then(nombre_declarado) {
            *self.nombre.lock().unwrap_or_else(PoisonError::into_inner) = Some(nombre);
        }
        self
    }

    /// Fija el nombre si nadie lo declaró antes (el del cliente MCP, desde
    /// `initialize`: `MAGI_AGENTE_NOMBRE` manda sobre él). Antes del primer
    /// `Hola`; una conexión ya abierta conserva el suyo.
    pub fn fijar_nombre_si_falta(&self, nombre: &str) {
        let mut actual = self.nombre.lock().unwrap_or_else(PoisonError::into_inner);
        if actual.is_none() {
            *actual = nombre_declarado(nombre);
        }
    }

    /// El nombre que irá en el `Hola` (sin normalizar).
    #[must_use]
    pub fn nombre(&self) -> Option<String> {
        self.nombre
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// De dónde sale la clave ahora.
    #[must_use]
    pub fn fuente(&self) -> FuenteClave {
        self.clave
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .fuente
            .clone()
    }

    /// ¿Hay clave configurada?
    #[must_use]
    pub fn tiene_clave(&self) -> bool {
        self.clave
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clave
            .is_some()
    }

    /// Por qué no hay clave (con `agentes.clave` que falta o no es seguro), si
    /// no la hay.
    #[must_use]
    pub fn motivo_sin_clave(&self) -> Option<MotivoSinClave> {
        let actual = self.clave.lock().unwrap_or_else(PoisonError::into_inner);
        if actual.clave.is_some() {
            None
        } else {
            actual.motivo
        }
    }

    /// Una petición: conecta si hace falta, la envía y espera su respuesta.
    /// Si la conexión estaba caída y **no salió ni un byte** del mensaje, se
    /// repite una vez en una conexión nueva; una petición que salió, aunque
    /// fuera a medias, nunca se repite (podría hacerse dos veces).
    ///
    /// Con la clave de `agentes.clave`, un `clave_no_valida` (en el saludo o al
    /// evaluar la petición: en ninguno de los dos se ejecutó nada) relee el
    /// fichero una vez y, si trae otra clave, repite el saludo y la llamada en
    /// una conexión nueva (informe de la 18b, §7.9). Con la del entorno y un
    /// respaldo (`magi mcp`), lo mismo con el respaldo.
    pub async fn pedir(&self, peticion: Peticion) -> Result<Respuesta, ErrorCliente> {
        peticion.validar()?;
        let construir = |id: u64| peticion.mensaje(id);
        let mut repetida = false;
        let mut releida = false;
        loop {
            let conexion = match self.obtener().await {
                Ok(conexion) => conexion,
                Err(FalloConexion { error, generacion }) => {
                    if es_de_clave(&error) && !releida {
                        releida = true;
                        if self.releer_clave(generacion)? {
                            continue;
                        }
                    }
                    return Err(error);
                }
            };
            match conexion.llamar(&construir, self.plazos.respuesta).await {
                Ok(mensaje) => match interpretar(mensaje) {
                    Ok(mut respuesta) => {
                        respuesta.marcar_si_orden_cortada(peticion.lanza_orden());
                        return Ok(respuesta);
                    }
                    Err(error) if es_de_clave(&error) && !releida => {
                        releida = true;
                        if self.releer_clave(conexion.generacion)? {
                            // La conexión vieja no vuelve a usarse; lo que siga
                            // en vuelo en ella termina antes de cerrarla.
                            self.descartar(&conexion).await;
                            conexion.retirar();
                            continue;
                        }
                        return Err(error);
                    }
                    Err(error) => return Err(error),
                },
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

    async fn obtener(&self) -> Result<Arc<Conexion>, FalloConexion> {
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

    /// Relee `agentes.clave` tras un `clave_no_valida` con la clave de la
    /// generación `usada`. `Ok(true)`: hay otra clave y se puede repetir;
    /// `Ok(false)`: no se relee (la clave no salió del fichero ni tiene
    /// respaldo) o trae la misma; `Err`: el fichero ya no se puede usar
    /// (`sin_clave` con el motivo). Si otra llamada ya releyó (la generación
    /// subió), no se toca el fichero. Con la clave del entorno y un respaldo,
    /// se prueba el respaldo: si trae otra clave, la fuente pasa a ser ese
    /// fichero; si no se puede usar, es como si trajera la misma (el error es
    /// el `clave_no_valida` de la clave del entorno).
    fn releer_clave(&self, usada: u64) -> Result<bool, ErrorCliente> {
        let mut actual = self.clave.lock().unwrap_or_else(PoisonError::into_inner);
        let (ruta, de_respaldo) = match (&actual.fuente, &self.respaldo) {
            (FuenteClave::Fichero(ruta), _) => (ruta.clone(), false),
            (FuenteClave::Entorno, Some(respaldo)) => (respaldo.clone(), true),
            (FuenteClave::Entorno, None) => return Ok(false),
        };
        let relectura = if actual.generacion != usada {
            Relectura::Nueva
        } else {
            match (self.lector)(&ruta) {
                Ok(leida) => {
                    let igual = actual
                        .clave
                        .as_ref()
                        .is_some_and(|vieja| vieja.como_str() == leida.como_str());
                    if igual {
                        Relectura::Igual
                    } else {
                        actual.clave = Some(leida);
                        actual.motivo = None;
                        actual.generacion += 1;
                        actual.fuente = FuenteClave::Fichero(ruta);
                        Relectura::Nueva
                    }
                }
                Err(_) if de_respaldo => Relectura::Igual,
                Err(motivo) => Relectura::SinClave(motivo),
            }
        };
        drop(actual);
        match relectura {
            Relectura::Nueva => Ok(true),
            Relectura::Igual => Ok(false),
            Relectura::SinClave(motivo) => Err(sin_clave(Some(motivo))),
        }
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

    /// Abre el socket, saluda y deja la tarea lectora en marcha. Un fallo lleva
    /// la generación de la clave con la que se probó.
    async fn conectar(&self) -> Result<Arc<Conexion>, FalloConexion> {
        let (clave, generacion) = {
            let actual = self.clave.lock().unwrap_or_else(PoisonError::into_inner);
            (actual.clave.clone(), actual.generacion)
        };
        let fallo = |error: ErrorCliente| FalloConexion { error, generacion };
        let Some(clave) = clave else {
            return Err(fallo(sin_clave(self.motivo_sin_clave())));
        };
        self.saludar(clave, generacion).await.map_err(fallo)
    }

    /// El cuerpo de [`Self::conectar`], con la clave ya elegida.
    async fn saludar(
        &self,
        clave: Secreto,
        generacion: u64,
    ) -> Result<Arc<Conexion>, ErrorCliente> {
        // Comprobado el socket y su otro extremo: solo entonces sale el `Hola`.
        let flujo = self.abrir_socket().await?;
        let (lectura, mut escritura) = flujo.into_split();
        let mut lector = FramedRead::new(lectura, codec());

        let hola = MensajePuertaCliente::Hola {
            version: VERSION_PUERTA,
            clave,
            cliente: self.cliente,
            version_app: Some(env!("CARGO_PKG_VERSION").to_string()),
            pid: Some(std::process::id()),
            nombre: self.nombre(),
        };
        // La línea lleva la clave: en `Zeroizing`.
        let linea = codificar(&hola).map(Zeroizing::new).map_err(|_| {
            ErrorCliente::puerta(
                CodigoError::PeticionInvalida,
                "no se pudo preparar el saludo.",
            )
        })?;
        let cuerpo = con_salto(&linea);
        let mut escritos = 0usize;
        let saludo = escribir_todo(&mut escritura, &cuerpo, &mut escritos);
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
            cliente: self.cliente,
            generacion,
            retirada: AtomicBool::new(false),
        });
        tokio::spawn(bucle_lectura(
            Arc::clone(&conexion),
            lector,
            self.llavero.clone(),
            Arc::clone(&self.control_llavero),
            self.plazos.llavero,
        ));
        Ok(conexion)
    }

    /// Abre el socket de la puerta; sin servidor y con arranque, lo arranca y
    /// espera su socket. Con un servidor ya en marcha (su lock tomado) que no
    /// ofrece la puerta, no lanza otro: espera un momento por si está
    /// arrancando y, si no aparece, lo dice.
    async fn abrir_socket(&self) -> Result<UnixStream, ErrorCliente> {
        let primero = match self.intentar_socket().await {
            Ok(flujo) => return Ok(flujo),
            Err(ErrorSocket::NoConfiable) => return Err(socket_no_confiable()),
            Err(ErrorSocket::Io(error)) => error,
        };
        let parado = matches!(
            primero.kind(),
            io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
        );
        let (true, Some(arranque)) = (parado, self.arranque.as_ref()) else {
            return Err(error_de_socket(&primero));
        };
        let hay_servidor = self
            .servidor_vivo
            .as_ref()
            .is_some_and(|servidor_vivo| servidor_vivo());
        if hay_servidor {
            // Un servidor vivo: no se lanza otro (perdería el lock y saldría,
            // dejando un proceso y 5 s de espera por llamada).
            return self
                .esperar_socket(self.plazos.servidor_ocupado, servidor_sin_puerta)
                .await;
        }
        arranque();
        self.esperar_socket(self.plazos.arranque, || error_de_socket(&primero))
            .await
    }

    /// Sondea el socket cada 100 ms hasta el plazo. Un fallo que no sea «no
    /// está» corta la espera; pasado el plazo, el error es el de `agotado`.
    async fn esperar_socket(
        &self,
        plazo: Duration,
        agotado: impl FnOnce() -> ErrorCliente,
    ) -> Result<UnixStream, ErrorCliente> {
        let limite = tokio::time::Instant::now() + plazo;
        loop {
            tokio::time::sleep(Duration::from_millis(100)).await;
            match self.intentar_socket().await {
                Ok(flujo) => return Ok(flujo),
                Err(ErrorSocket::NoConfiable) => return Err(socket_no_confiable()),
                Err(ErrorSocket::Io(error)) => {
                    let sigue_parado = matches!(
                        error.kind(),
                        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                    );
                    if !sigue_parado {
                        return Err(error_de_socket(&error));
                    }
                    if tokio::time::Instant::now() >= limite {
                        return Err(agotado());
                    }
                }
            }
        }
    }

    /// Un intento de abrir el socket, con las comprobaciones de propiedad
    /// antes de conectar y del uid del otro extremo después.
    async fn intentar_socket(&self) -> Result<UnixStream, ErrorSocket> {
        let euid = nix::unistd::geteuid().as_raw();
        comprobar_propiedad_previa(&self.ruta, euid)?;
        let flujo =
            match tokio::time::timeout(self.plazos.conexion, UnixStream::connect(&self.ruta)).await
            {
                Ok(Ok(flujo)) => flujo,
                Ok(Err(error)) => return Err(ErrorSocket::Io(error)),
                Err(_) => {
                    return Err(ErrorSocket::Io(io::Error::new(
                        io::ErrorKind::TimedOut,
                        "plazo agotado",
                    )))
                }
            };
        // Lo comprobado antes podía cambiar entre medias (el socket se
        // sustituye): quien está al otro lado tiene que ser este usuario.
        match flujo.peer_cred() {
            Ok(credenciales) if credenciales.uid() == euid => Ok(flujo),
            _ => Err(ErrorSocket::NoConfiable),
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

/// ¿Dice el servidor que la clave no vale? Solo entonces se relee el fichero.
fn es_de_clave(error: &ErrorCliente) -> bool {
    error.codigo() == Some(CodigoError::ClaveNoValida)
}

/// Un nombre declarado que se puede mandar: no vacío y recortado a lo que mira
/// el servidor (`nombre::MIRADO_CARACTERES`), que lo normaliza.
fn nombre_declarado(nombre: &str) -> Option<String> {
    let recortado: String = nombre
        .chars()
        .take(super::nombre::MIRADO_CARACTERES)
        .collect();
    (!recortado.trim().is_empty()).then_some(recortado)
}

/// La clave de `MAGI_AGENTE_CLAVE`: sin espacios alrededor y sin valor vacío.
/// Solo la lee; ver `tomar_clave_del_entorno` para quitarla del entorno.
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

/// Lee la clave y la quita del entorno del proceso: ningún proceso hijo (la
/// búsqueda en el llavero, el servidor que se arranca) la hereda, tenga el
/// entorno que tenga. Antes de crear hilos.
fn tomar_clave_del_entorno() -> Option<Secreto> {
    let clave = clave_de_entorno();
    std::env::remove_var(VARIABLE_CLAVE);
    clave
}

// ----------------------------------------------------------------- pruebas

/// Un servidor de la puerta falso para las pruebas unitarias del cliente, del
/// MCP y de la línea de órdenes: habla el protocolo de la puerta v2 por un
/// socket Unix y responde lo que le diga el manejador de cada prueba (que puede
/// depender del `Hola` de la conexión: `arrancar_con_hola`).
#[cfg(test)]
pub(crate) mod servidor_falso {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;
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

    /// Lo que contesta al `Hola` de cada conexión, según el `Hola`.
    pub(crate) type Saludador =
        Arc<dyn Fn(&MensajePuertaCliente) -> MensajePuertaServidor + Send + Sync + 'static>;

    /// Un manejador que ve también el `Hola` de su conexión (la clave y el
    /// nombre con que saludó).
    pub(crate) type ManejadorConHola = Arc<
        dyn Fn(&MensajePuertaCliente, &MensajePuertaCliente) -> Vec<Reaccion>
            + Send
            + Sync
            + 'static,
    >;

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
        let dir = tempfile::Builder::new()
            .prefix("mpf")
            .tempdir()
            .expect("directorio temporal");
        // Como la carpeta de la puerta de verdad: 700 (el cliente no habla con
        // un socket en una carpeta que otros pueden tocar).
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o700))
            .expect("permisos de la carpeta de prueba");
        dir
    }

    /// Arranca un servidor falso. `saludo` es lo que contesta al `Hola`
    /// (`bienvenida()` por defecto).
    pub(crate) fn arrancar(saludo: MensajePuertaServidor, manejador: Manejador) -> Falso {
        arrancar_con_hola(
            Arc::new(move |_| saludo.clone()),
            Arc::new(move |_, mensaje| manejador(mensaje)),
        )
    }

    /// Arranca un servidor falso cuyo saludo y cuyas respuestas dependen del
    /// `Hola` de cada conexión (la clave con que entró, su nombre).
    pub(crate) fn arrancar_con_hola(saludador: Saludador, manejador: ManejadorConHola) -> Falso {
        let falso = preparar();
        servir_con_hola(
            &falso.ruta,
            Arc::clone(&falso.recibidos),
            Arc::clone(&falso.conexiones),
            saludador,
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
        servir_con_hola(
            ruta,
            recibidos,
            conexiones,
            Arc::new(move |_| saludo.clone()),
            Arc::new(move |_, mensaje| manejador(mensaje)),
        );
    }

    /// Como [`servir`], con el saludo y las respuestas según el `Hola`.
    pub(crate) fn servir_con_hola(
        ruta: &std::path::Path,
        recibidos: Arc<MutexStd<Vec<MensajePuertaCliente>>>,
        conexiones: Arc<AtomicUsize>,
        saludador: Saludador,
        manejador: ManejadorConHola,
    ) {
        let listener = UnixListener::bind(ruta).expect("socket de prueba");
        // Como el de la puerta de verdad: 600 (el cliente no habla con un
        // socket que otros pueden tocar).
        std::fs::set_permissions(ruta, std::fs::Permissions::from_mode(0o600))
            .expect("permisos del socket de prueba");
        tokio::spawn(async move {
            loop {
                let Ok((flujo, _)) = listener.accept().await else {
                    return;
                };
                conexiones.fetch_add(1, Ordering::SeqCst);
                let recibidos = Arc::clone(&recibidos);
                let manejador = Arc::clone(&manejador);
                let saludador = Arc::clone(&saludador);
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
                    recibidos.lock().unwrap().push(hola.clone());
                    let saludo = saludador(&hola);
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
                        for reaccion in manejador(&hola, &mensaje) {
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
            servidor_ocupado: Duration::from_millis(300),
        })
    }
}

#[cfg(test)]
mod pruebas {
    use super::servidor_falso::*;
    use super::*;
    use magi_nucleo::llavero::LlaveroEnMemoria;
    use std::os::unix::fs::PermissionsExt as _;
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
        std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o600)).unwrap();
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
                nombre,
            } => {
                assert_eq!(*version, VERSION_PUERTA);
                // Sin nombre declarado, el servidor pone el de cada cliente.
                assert_eq!(*nombre, None);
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
            (CodigoError::SinClave, "MAGI no tiene clave de agentes"),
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
        // Ya había salido: no se dice que se perdió ni se invita a repetirla.
        assert!(!error.mensaje().contains("se han perdido"), "{error}");
        assert!(!error.mensaje().contains("Repite"), "{error}");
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
        // La petición ya salió: no se invita a repetirla sin mirar antes.
        assert!(
            error.mensaje().contains(
                "la petición pudo llegar a ejecutarse: comprueba el host antes de repetirla"
            ),
            "{error}"
        );
        assert!(!error.mensaje().contains("repite la petición"), "{error}");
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

    // ------------------------------------------- acuse y cancelación (D503)

    /// Una orden que puede quedar pendiente de aprobación.
    fn ejecutar_reinicio() -> Peticion {
        Peticion::Ejecutar {
            host: "web-01".into(),
            orden: Some("systemctl restart nginx".into()),
            argv: None,
            sudo: false,
            plazo_seg: None,
        }
    }

    /// Las peticiones `Cancelar` que ha recibido el servidor falso, por número.
    fn cancelaciones(falso: &Falso) -> Vec<u64> {
        falso
            .peticiones()
            .iter()
            .filter_map(|mensaje| match mensaje {
                MensajePuertaCliente::Cancelar { peticion, .. } => Some(*peticion),
                _ => None,
            })
            .collect()
    }

    /// Espera (con plazo) a que el servidor falso reciba un `Cancelar`.
    async fn esperar_cancelacion(falso: &Falso) -> Vec<u64> {
        let limite = std::time::Instant::now() + Duration::from_secs(3);
        while cancelaciones(falso).is_empty() && std::time::Instant::now() < limite {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        cancelaciones(falso)
    }

    /// ¿Sabe ya la conexión el número de la petición de alguna llamada?
    fn acuse_apuntado(puerta: &Puerta, peticion: u64) -> bool {
        let Ok(guardada) = puerta.conexion.try_lock() else {
            return false;
        };
        guardada.as_ref().is_some_and(|conexion| {
            conexion
                .pendientes
                .lock()
                .unwrap()
                .values()
                .any(|en_vuelo| en_vuelo.peticion == Some(peticion))
        })
    }

    /// Lanza la petición en una tarea, espera a que se cumpla `listo` y la
    /// suelta a medias (como rmcp con una llamada cancelada).
    async fn soltar_a_medias(puerta: &Arc<Puerta>, peticion: Peticion, listo: impl Fn() -> bool) {
        let tarea = {
            let puerta = Arc::clone(puerta);
            tokio::spawn(async move { puerta.pedir(peticion).await })
        };
        let limite = std::time::Instant::now() + Duration::from_secs(3);
        while !listo() {
            assert!(std::time::Instant::now() < limite, "no llegó a estar listo");
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert!(!tarea.is_finished(), "la llamada no debía terminar todavía");
        tarea.abort();
        let _ = tarea.await;
    }

    #[tokio::test]
    async fn un_acuse_no_es_la_respuesta_y_la_llamada_sigue_esperando_la_suya() {
        // Si el acuse llegara a la llamada como respuesta, daría «no es una
        // respuesta; ¿es de otra versión?» en vez de esperar la suya.
        let manejador: Manejador = Arc::new(|mensaje| match mensaje {
            MensajePuertaCliente::Ejecutar { id, .. } => vec![
                Reaccion::Enviar(MensajePuertaServidor::Aceptada {
                    id: *id,
                    peticion: 77,
                }),
                Reaccion::Pausa(Duration::from_millis(150)),
                Reaccion::Enviar(MensajePuertaServidor::Pendiente {
                    id: *id,
                    peticion: 77,
                    estado: EstadoPeticion::Pendiente,
                }),
            ],
            _ => Vec::new(),
        });
        let falso = arrancar(bienvenida(), manejador);
        let puerta = cliente(&falso, ClientePuerta::Mcp);
        let respuesta = puerta.pedir(ejecutar_reinicio()).await.unwrap();
        assert_eq!(respuesta.estado, EstadoPeticion::Pendiente);
        assert_eq!(respuesta.peticion, Some(77));
        // Un acuse de un id que no es de nadie no hace nada.
        let conexion = puerta.conexion.lock().await.clone().unwrap();
        conexion.aceptada(999, 5);
        assert!(conexion.pendientes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn soltar_la_llamada_tras_el_acuse_manda_cancelar_por_su_peticion() {
        let manejador: Manejador = Arc::new(|mensaje| match mensaje {
            MensajePuertaCliente::Ejecutar { id, .. } => {
                vec![Reaccion::Enviar(MensajePuertaServidor::Aceptada {
                    id: *id,
                    peticion: 77,
                })]
            }
            _ => Vec::new(),
        });
        let falso = arrancar(bienvenida(), manejador);
        let puerta = Arc::new(cliente(&falso, ClientePuerta::Mcp));
        soltar_a_medias(&puerta, ejecutar_reinicio(), || acuse_apuntado(&puerta, 77)).await;
        assert_eq!(esperar_cancelacion(&falso).await, vec![77]);
        // Ni una entrada huérfana, y la conexión sigue sirviendo.
        let conexion = puerta.conexion.lock().await.clone().unwrap();
        assert!(conexion.pendientes.lock().unwrap().is_empty());
        assert!(!conexion.cerrada());
    }

    #[tokio::test]
    async fn soltar_la_llamada_antes_del_acuse_la_cancela_cuando_llega() {
        // El servidor tarda en registrarla: la llamada se suelta antes de
        // saber su número, y se cancela en cuanto llega el acuse.
        let manejador: Manejador = Arc::new(|mensaje| match mensaje {
            MensajePuertaCliente::Ejecutar { id, .. } => vec![
                Reaccion::Pausa(Duration::from_millis(300)),
                Reaccion::Enviar(MensajePuertaServidor::Aceptada {
                    id: *id,
                    peticion: 78,
                }),
            ],
            _ => Vec::new(),
        });
        let falso = arrancar(bienvenida(), manejador);
        let puerta = Arc::new(cliente(&falso, ClientePuerta::Mcp));
        soltar_a_medias(&puerta, ejecutar_reinicio(), || {
            !falso.peticiones().is_empty()
        })
        .await;
        assert!(
            cancelaciones(&falso).is_empty(),
            "aún no sabía qué cancelar"
        );
        assert_eq!(esperar_cancelacion(&falso).await, vec![78]);
        let conexion = puerta.conexion.lock().await.clone().unwrap();
        assert!(conexion.pendientes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn sin_acuse_una_llamada_soltada_se_cancela_con_su_pendiente() {
        // Un servidor que no manda el acuse: el número llega con `Pendiente`.
        let manejador: Manejador = Arc::new(|mensaje| match mensaje {
            MensajePuertaCliente::Ejecutar { id, .. } => vec![
                Reaccion::Pausa(Duration::from_millis(300)),
                Reaccion::Enviar(MensajePuertaServidor::Pendiente {
                    id: *id,
                    peticion: 79,
                    estado: EstadoPeticion::Pendiente,
                }),
            ],
            _ => Vec::new(),
        });
        let falso = arrancar(bienvenida(), manejador);
        let puerta = Arc::new(cliente(&falso, ClientePuerta::Mcp));
        soltar_a_medias(&puerta, ejecutar_reinicio(), || {
            !falso.peticiones().is_empty()
        })
        .await;
        assert_eq!(esperar_cancelacion(&falso).await, vec![79]);
    }

    #[tokio::test]
    async fn una_llamada_que_termina_no_cancela_nada() {
        // Ni con su resultado, ni `pendiente` tras el tramo (`magi agente`
        // sale con 75 y la petición sigue: D502), ni pasado su plazo.
        let manejador: Manejador = Arc::new(|mensaje| match mensaje {
            MensajePuertaCliente::Ejecutar { id, orden, .. } => {
                let mut reacciones = vec![Reaccion::Enviar(MensajePuertaServidor::Aceptada {
                    id: *id,
                    peticion: *id + 100,
                })];
                match orden.as_deref() {
                    Some("hecha") => {
                        reacciones.push(Reaccion::Enviar(MensajePuertaServidor::Resultado {
                            id: *id,
                            peticion: *id + 100,
                            estado: EstadoPeticion::Hecha,
                            texto: "ok".into(),
                            datos: Value::Null,
                            codigo_salida: Some(0),
                        }))
                    }
                    Some("pendiente") => {
                        reacciones.push(Reaccion::Enviar(MensajePuertaServidor::Pendiente {
                            id: *id,
                            peticion: *id + 100,
                            estado: EstadoPeticion::Pendiente,
                        }))
                    }
                    // Sin respuesta: pasa el plazo del cliente.
                    _ => {}
                }
                reacciones
            }
            _ => Vec::new(),
        });
        let falso = arrancar(bienvenida(), manejador);
        let puerta = Puerta::nueva(
            falso.ruta.clone(),
            Some(clave_de_prueba()),
            ClientePuerta::Cli,
        )
        .con_plazos(Plazos {
            respuesta: Duration::from_millis(300),
            ..Plazos::default()
        });
        let orden = |texto: &str| Peticion::Ejecutar {
            host: "web-01".into(),
            orden: Some(texto.into()),
            argv: None,
            sudo: false,
            plazo_seg: None,
        };
        let hecha = puerta.pedir(orden("hecha")).await.unwrap();
        assert_eq!(hecha.estado, EstadoPeticion::Hecha);
        let pendiente = puerta.pedir(orden("pendiente")).await.unwrap();
        assert_eq!(pendiente.estado, EstadoPeticion::Pendiente);
        assert!(puerta.pedir(orden("sin respuesta")).await.is_err());
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(cancelaciones(&falso).is_empty(), "{:?}", falso.peticiones());
        let conexion = puerta.conexion.lock().await.clone().unwrap();
        assert!(conexion.pendientes.lock().unwrap().is_empty());
    }

    #[tokio::test]
    async fn soltar_una_lectura_o_un_cancelar_no_cancela_nada() {
        // Una lectura no espera a nadie y `cancelar` ya es la cancelación:
        // soltarlas no manda nada, aunque el servidor acuse con un número.
        let manejador: Manejador = Arc::new(|mensaje| match mensaje {
            MensajePuertaCliente::LeerFichero { id, .. } => {
                vec![Reaccion::Enviar(MensajePuertaServidor::Aceptada {
                    id: *id,
                    peticion: 81,
                })]
            }
            MensajePuertaCliente::Cancelar { id, peticion } => vec![
                Reaccion::Enviar(MensajePuertaServidor::Aceptada {
                    id: *id,
                    peticion: *peticion,
                }),
                Reaccion::Pausa(Duration::from_millis(300)),
            ],
            _ => Vec::new(),
        });
        let falso = arrancar(bienvenida(), manejador);
        let puerta = Arc::new(cliente(&falso, ClientePuerta::Mcp));
        soltar_a_medias(&puerta, lectura(), || !falso.peticiones().is_empty()).await;
        soltar_a_medias(&puerta, Peticion::Cancelar { peticion: 82 }, || {
            falso.peticiones().len() == 2
        })
        .await;
        tokio::time::sleep(Duration::from_millis(500)).await;
        // Solo el `Cancelar` que se pidió, ninguno de más.
        assert_eq!(cancelaciones(&falso), vec![82], "{:?}", falso.peticiones());
        let conexion = puerta.conexion.lock().await.clone().unwrap();
        assert!(conexion.pendientes.lock().unwrap().is_empty());
    }

    /// Regresión (revisión del Sprint 0, D503): pasado el primer tramo de 50 s
    /// toda espera de una aprobación va por `esperar(N)`, y soltarlo a medias no
    /// cancelaba nada: la petición seguía viva y aprobable en MAGI aunque el
    /// anfitrión hubiera cancelado la llamada. Ahora se manda `Cancelar{N}` con
    /// el número que trae el propio mensaje (no hace falta acuse), y un acuse
    /// con otro número no lo cambia.
    #[tokio::test]
    async fn soltar_un_esperar_a_medias_cancela_la_peticion_que_sigue() {
        let manejador: Manejador = Arc::new(|mensaje| match mensaje {
            // Un acuse con otro número (un servidor raro): no cambia qué se
            // cancela.
            MensajePuertaCliente::Esperar { id, .. } => {
                vec![Reaccion::Enviar(MensajePuertaServidor::Aceptada {
                    id: *id,
                    peticion: 999,
                })]
            }
            _ => Vec::new(),
        });
        let falso = arrancar(bienvenida(), manejador);
        let puerta = Arc::new(cliente(&falso, ClientePuerta::Mcp));
        soltar_a_medias(&puerta, Peticion::Esperar { peticion: 80 }, || {
            !falso.peticiones().is_empty()
        })
        .await;
        assert_eq!(esperar_cancelacion(&falso).await, vec![80]);
        let conexion = puerta.conexion.lock().await.clone().unwrap();
        assert!(conexion.pendientes.lock().unwrap().is_empty());
        assert!(!conexion.cerrada());
    }

    /// Un `esperar` que termina (con su resultado, `pendiente` tras el tramo o
    /// un error) no cancela nada: el agente sigue con otro `esperar`.
    #[tokio::test]
    async fn un_esperar_que_termina_no_cancela_nada() {
        let manejador: Manejador = Arc::new(|mensaje| match mensaje {
            MensajePuertaCliente::Esperar { id, peticion } => {
                vec![Reaccion::Enviar(match peticion {
                    90 => MensajePuertaServidor::Resultado {
                        id: *id,
                        peticion: 90,
                        estado: EstadoPeticion::Hecha,
                        texto: "ok".into(),
                        datos: Value::Null,
                        codigo_salida: None,
                    },
                    91 => MensajePuertaServidor::Pendiente {
                        id: *id,
                        peticion: 91,
                        estado: EstadoPeticion::Pendiente,
                    },
                    _ => MensajePuertaServidor::Error {
                        id: Some(*id),
                        codigo: CodigoError::PeticionDesconocida,
                        mensaje: "No hay ninguna petición tuya con ese id.".into(),
                    },
                })]
            }
            _ => Vec::new(),
        });
        let falso = arrancar(bienvenida(), manejador);
        let puerta = cliente(&falso, ClientePuerta::Mcp);
        assert_eq!(
            puerta
                .pedir(Peticion::Esperar { peticion: 90 })
                .await
                .unwrap()
                .estado,
            EstadoPeticion::Hecha
        );
        assert_eq!(
            puerta
                .pedir(Peticion::Esperar { peticion: 91 })
                .await
                .unwrap()
                .estado,
            EstadoPeticion::Pendiente
        );
        assert!(puerta
            .pedir(Peticion::Esperar { peticion: 92 })
            .await
            .is_err());
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(cancelaciones(&falso).is_empty(), "{:?}", falso.peticiones());
    }

    /// Prepara a mano una llamada en vuelo de `conexion` con su número ya
    /// conocido (como tras el acuse) y devuelve su guarda: para probar qué
    /// hace la guarda según lo que haya llegado antes de soltarla.
    fn llamada_en_vuelo(
        conexion: &Arc<Conexion>,
        peticion: u64,
    ) -> (GuardiaPendiente, oneshot::Receiver<Entrega>, u64) {
        let id = conexion.siguiente_id.fetch_add(1, Ordering::SeqCst);
        let (emisor, receptor) = oneshot::channel();
        conexion.pendientes.lock().unwrap().insert(
            id,
            EnVuelo {
                emisor: Some(emisor),
                peticion: Some(peticion),
                cancelable: true,
                abandonada: false,
                respuesta_final: false,
            },
        );
        let guardia = GuardiaPendiente {
            conexion: Arc::clone(conexion),
            id,
            terminada: false,
        };
        (guardia, receptor, id)
    }

    /// Regresión (revisión del Sprint 0): la llamada se soltaba entre la
    /// llegada de su resultado y el siguiente sondeo de su futuro, y la guarda
    /// mandaba `Cancelar` por una petición que ya había terminado. Ahora
    /// `entregar` apunta si la respuesta era final: con un resultado o un error
    /// no se cancela nada; con un `Pendiente` (la petición sigue viva y nadie
    /// leyó su número), sí.
    #[tokio::test]
    async fn soltar_la_llamada_con_su_respuesta_final_ya_entregada_no_cancela() {
        let falso = arrancar(bienvenida(), mudo());
        let puerta = cliente(&falso, ClientePuerta::Mcp);
        let conexion = puerta.obtener().await.unwrap();

        // Un resultado y un error con id, entregados y sin leer.
        let (guardia, receptor, id) = llamada_en_vuelo(&conexion, 70);
        conexion.entregar(
            id,
            MensajePuertaServidor::Resultado {
                id,
                peticion: 70,
                estado: EstadoPeticion::Hecha,
                texto: "ok".into(),
                datos: Value::Null,
                codigo_salida: Some(0),
            },
        );
        drop(guardia);
        drop(receptor);
        let (guardia, receptor, id) = llamada_en_vuelo(&conexion, 71);
        conexion.entregar(
            id,
            MensajePuertaServidor::Error {
                id: Some(id),
                codigo: CodigoError::Rechazada,
                mensaje: "Hoy no.".into(),
            },
        );
        drop(guardia);
        drop(receptor);
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert!(cancelaciones(&falso).is_empty(), "{:?}", falso.peticiones());

        // Un `Pendiente` entregado y sin leer: la petición sigue viva.
        let (guardia, receptor, id) = llamada_en_vuelo(&conexion, 72);
        conexion.entregar(
            id,
            MensajePuertaServidor::Pendiente {
                id,
                peticion: 72,
                estado: EstadoPeticion::Pendiente,
            },
        );
        drop(guardia);
        drop(receptor);
        assert_eq!(esperar_cancelacion(&falso).await, vec![72]);
        assert!(conexion.pendientes.lock().unwrap().is_empty());
    }

    // --------------------------------- errores después del acuse (Sprint 0)

    #[test]
    fn un_error_de_este_lado_con_el_numero_dice_como_seguir_la_peticion() {
        let cortada = conexion_cortada();
        // Con D502 la petición no se pierde: el texto no lo afirma ni invita a
        // repetirla.
        assert!(!cortada.mensaje().contains("se han perdido"), "{cortada}");
        assert!(!cortada.mensaje().contains("Repite"), "{cortada}");
        assert!(
            cortada
                .mensaje()
                .contains("comprueba el host antes de repetirla"),
            "{cortada}"
        );

        let mcp = con_numero(cortada.clone(), Some(77), ClientePuerta::Mcp);
        assert_eq!(mcp.codigo_texto(), CODIGO_SERVIDOR_NO_DISPONIBLE);
        assert!(
            mcp.mensaje().ends_with(
                "La petición 77 pudo quedar pendiente: síguela con esperar(peticion=77)."
            ),
            "{mcp}"
        );
        let cli = con_numero(sin_respuesta(), Some(78), ClientePuerta::Cli);
        assert!(cli.mensaje().contains("no respondió a tiempo"), "{cli}");
        assert!(
            cli.mensaje().ends_with(
                "La petición 78 pudo quedar pendiente: síguela con «magi agente esperar 78»."
            ),
            "{cli}"
        );
        // Sin número, tal cual; y los errores del servidor son sus palabras.
        assert_eq!(
            con_numero(cortada.clone(), None, ClientePuerta::Mcp),
            cortada
        );
        let del_servidor = ErrorCliente::puerta(CodigoError::ClaveNoValida, "Otra clave.");
        assert_eq!(
            con_numero(del_servidor.clone(), Some(77), ClientePuerta::Cli),
            del_servidor
        );
    }

    /// Un servidor que acusa `ejecutar` con ese número y no la contesta; con
    /// `cerrar`, corta la conexión justo después.
    fn acusa_y_luego(numero: u64, cerrar: bool) -> Manejador {
        Arc::new(move |mensaje| match mensaje {
            MensajePuertaCliente::Ejecutar { id, .. } => {
                let mut reacciones = vec![Reaccion::Enviar(MensajePuertaServidor::Aceptada {
                    id: *id,
                    peticion: numero,
                })];
                if cerrar {
                    reacciones.push(Reaccion::Pausa(Duration::from_millis(50)));
                    reacciones.push(Reaccion::Cerrar);
                }
                reacciones
            }
            _ => Vec::new(),
        })
    }

    /// Regresión (revisión del Sprint 0): con la conexión cortada tras el
    /// acuse, el error decía «las peticiones pendientes se han perdido. Repite
    /// la petición», que con D502 es falso y lleva a hacerla dos veces, y no
    /// daba el número que el cliente ya sabía.
    #[tokio::test]
    async fn la_conexion_cortada_tras_el_acuse_da_el_numero_y_no_dice_que_se_perdio() {
        for (tipo, seguir) in [
            (ClientePuerta::Mcp, "síguela con esperar(peticion=73)"),
            (ClientePuerta::Cli, "síguela con «magi agente esperar 73»"),
        ] {
            let falso = arrancar(bienvenida(), acusa_y_luego(73, true));
            let error = cliente(&falso, tipo)
                .pedir(ejecutar_reinicio())
                .await
                .unwrap_err();
            assert_eq!(error.codigo_texto(), CODIGO_SERVIDOR_NO_DISPONIBLE);
            let mensaje = error.mensaje();
            assert!(mensaje.contains("se perdió la conexión"), "{mensaje}");
            assert!(
                mensaje.contains("La petición 73 pudo quedar pendiente"),
                "{mensaje}"
            );
            assert!(mensaje.contains(seguir), "{mensaje}");
            assert!(!mensaje.contains("se han perdido"), "{mensaje}");
            assert!(!mensaje.contains("Repite"), "{mensaje}");
            // No se repitió en otra conexión.
            assert_eq!(falso.peticiones().len(), 1);
        }
    }

    /// Regresión (revisión del Sprint 0): pasado el plazo del cliente tras el
    /// acuse, el error no daba el número de la petición.
    #[tokio::test]
    async fn el_plazo_del_cliente_tras_el_acuse_da_el_numero() {
        let falso = arrancar(bienvenida(), acusa_y_luego(74, false));
        let puerta = Puerta::nueva(
            falso.ruta.clone(),
            Some(clave_de_prueba()),
            ClientePuerta::Cli,
        )
        .con_plazos(Plazos {
            respuesta: Duration::from_millis(300),
            ..Plazos::default()
        });
        let error = puerta.pedir(ejecutar_reinicio()).await.unwrap_err();
        let mensaje = error.mensaje();
        assert!(mensaje.contains("no respondió a tiempo"), "{mensaje}");
        assert!(
            mensaje.contains(
                "La petición 74 pudo quedar pendiente: síguela con «magi agente esperar 74»."
            ),
            "{mensaje}"
        );
        // Pasado el plazo la llamada terminó: no se cancela (D502).
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert!(cancelaciones(&falso).is_empty(), "{:?}", falso.peticiones());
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
                ..
            } => Some(contrasena.as_ref().map(|c| c.como_str().to_string())),
            _ => None,
        })
    }

    /// ¿Llegó la respuesta al llavero de la petición 9 con `aplazar`?
    fn aplazada(falso: &Falso) -> Option<bool> {
        falso.peticiones().iter().find_map(|m| match m {
            MensajePuertaCliente::Llavero {
                peticion: 9,
                aplazar,
                ..
            } => Some(*aplazar),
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
        assert_eq!(aplazada(&falso), Some(false));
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
        // Se buscó y no está: no se aplaza (el servidor da sin_credenciales).
        assert_eq!(aplazada(&falso), Some(false));
    }

    #[tokio::test]
    async fn pide_llavero_sin_llavero_se_contesta_sin_contrasena() {
        // La línea de órdenes no llega al llavero: contesta `None`, sin
        // aplazar (tampoco lo tendrá en la siguiente llamada).
        let (manejador, _) = manejador_con_llavero();
        let falso = arrancar(bienvenida(), manejador);
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let respuesta = puerta.pedir(lectura()).await.unwrap();
        assert_eq!(respuesta.texto, "sin contraseña");
        assert_eq!(contrasena_recibida(&falso), Some(None));
        assert_eq!(aplazada(&falso), Some(false));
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
            aplazar: false,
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

    // ------------------------------------------- el socket es de quien dice

    /// Un cliente que cuenta cuántas veces intenta arrancar el servidor, hacia
    /// `ruta`, con la clave de las pruebas.
    fn cliente_hacia(ruta: PathBuf) -> (Puerta, Arc<AtomicU64>) {
        let arranques = Arc::new(AtomicU64::new(0));
        let contador = Arc::clone(&arranques);
        let puerta = Puerta::nueva(ruta, Some(clave_de_prueba()), ClientePuerta::Mcp)
            .con_plazos(Plazos {
                conexion: Duration::from_secs(2),
                saludo: Duration::from_secs(2),
                respuesta: Duration::from_secs(3),
                llavero: Duration::from_millis(300),
                arranque: Duration::from_millis(300),
                servidor_ocupado: Duration::from_millis(300),
            })
            .con_arranque(Arc::new(move || {
                contador.fetch_add(1, Ordering::SeqCst);
            }));
        (puerta, arranques)
    }

    /// Lo que debe pasar con un socket en el que no se confía: error claro, ni
    /// una conexión, ni el `Hola` (que lleva la clave), ni un arranque.
    async fn debe_rechazarse(puerta: &Puerta, arranques: &AtomicU64, falso: &Falso) {
        let error = puerta.pedir(Peticion::Hosts).await.unwrap_err();
        assert_eq!(error.codigo_texto(), CODIGO_SERVIDOR_NO_DISPONIBLE);
        assert!(
            error
                .mensaje()
                .contains("el socket de la puerta no es de confianza (propietario o permisos)"),
            "{error}"
        );
        assert!(falso.saludos().is_empty(), "se mandó el Hola con la clave");
        assert!(falso.peticiones().is_empty());
        assert_eq!(falso.conexiones.load(Ordering::SeqCst), 0, "ni se conectó");
        assert_eq!(arranques.load(Ordering::SeqCst), 0, "no se arranca nada");
    }

    #[tokio::test]
    async fn un_socket_en_una_carpeta_abierta_no_recibe_ni_la_clave() {
        let falso = arrancar(bienvenida(), responde_hosts());
        let carpeta = falso.ruta.parent().unwrap().to_path_buf();
        std::fs::set_permissions(&carpeta, std::fs::Permissions::from_mode(0o777)).unwrap();
        let (puerta, arranques) = cliente_hacia(falso.ruta.clone());
        debe_rechazarse(&puerta, &arranques, &falso).await;
        // Con 750 tampoco (el grupo): solo el dueño.
        std::fs::set_permissions(&carpeta, std::fs::Permissions::from_mode(0o750)).unwrap();
        debe_rechazarse(&puerta, &arranques, &falso).await;
        // Y con 700 sí: la misma puerta ya vale.
        std::fs::set_permissions(&carpeta, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(
            puerta.pedir(Peticion::Hosts).await.unwrap().texto,
            "web-01 · mirar"
        );
    }

    #[tokio::test]
    async fn un_socket_con_permisos_para_otros_no_recibe_ni_la_clave() {
        let falso = arrancar(bienvenida(), responde_hosts());
        let (puerta, arranques) = cliente_hacia(falso.ruta.clone());
        for modo in [0o666, 0o660, 0o606] {
            std::fs::set_permissions(&falso.ruta, std::fs::Permissions::from_mode(modo)).unwrap();
            debe_rechazarse(&puerta, &arranques, &falso).await;
        }
    }

    #[tokio::test]
    async fn una_carpeta_que_es_un_enlace_simbolico_no_recibe_ni_la_clave() {
        // El socket de verdad está en una carpeta 777 y la de la puerta es un
        // enlace a ella: el último componente es un enlace.
        let falso = arrancar(bienvenida(), responde_hosts());
        let real = falso.ruta.parent().unwrap().to_path_buf();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o777)).unwrap();
        let fuera = directorio_corto();
        let enlace = fuera.path().join("magi-agentes");
        std::os::unix::fs::symlink(&real, &enlace).unwrap();
        let (puerta, arranques) = cliente_hacia(enlace.join("p.sock"));
        debe_rechazarse(&puerta, &arranques, &falso).await;
        // Aunque la carpeta de verdad fuera 700: un enlace es un enlace.
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o700)).unwrap();
        debe_rechazarse(&puerta, &arranques, &falso).await;
    }

    #[tokio::test]
    async fn un_socket_que_es_un_enlace_simbolico_no_recibe_ni_la_clave() {
        let falso = arrancar(bienvenida(), responde_hosts());
        let fuera = directorio_corto();
        let enlace = fuera.path().join("agentes.sock");
        std::os::unix::fs::symlink(&falso.ruta, &enlace).unwrap();
        let (puerta, arranques) = cliente_hacia(enlace);
        debe_rechazarse(&puerta, &arranques, &falso).await;
    }

    #[tokio::test]
    async fn un_fichero_que_no_es_un_socket_no_se_toma_por_la_puerta() {
        let dir = directorio_corto();
        let ruta = dir.path().join("p.sock");
        std::fs::write(&ruta, b"no soy un socket").unwrap();
        std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o600)).unwrap();
        let (puerta, arranques) = cliente_hacia(ruta);
        let error = puerta.pedir(Peticion::Hosts).await.unwrap_err();
        assert!(error.mensaje().contains("no es de confianza"), "{error}");
        assert_eq!(arranques.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn la_comprobacion_de_propiedad_distingue_ausencia_de_desconfianza() {
        // Lo que no existe es un servidor parado (puede arrancarse), no un
        // socket en el que no se confía.
        let dir = directorio_corto();
        assert!(matches!(
            comprobar_propiedad_previa(&dir.path().join("no-hay.sock"), nix::unistd::geteuid().as_raw()),
            Err(ErrorSocket::Io(e)) if e.kind() == io::ErrorKind::NotFound
        ));
        assert!(matches!(
            comprobar_propiedad_previa(
                &dir.path().join("no/hay/nada.sock"),
                nix::unistd::geteuid().as_raw()
            ),
            Err(ErrorSocket::Io(_))
        ));
        // Un dueño distinto del nuestro no vale, aunque los permisos sean 700 y 600.
        let falso = arrancar(bienvenida(), mudo());
        let otro = nix::unistd::geteuid().as_raw().wrapping_add(1);
        assert!(matches!(
            comprobar_propiedad_previa(&falso.ruta, otro),
            Err(ErrorSocket::NoConfiable)
        ));
        assert!(comprobar_propiedad_previa(&falso.ruta, nix::unistd::geteuid().as_raw()).is_ok());
    }

    // ------------------------------------- no se lanza otro servidor vivo

    #[tokio::test]
    async fn con_un_servidor_vivo_y_sin_puerta_no_se_lanza_otro() {
        let dir = directorio_corto();
        let (puerta, arranques) = cliente_hacia(dir.path().join("p.sock"));
        let puerta = puerta.con_servidor_vivo(Arc::new(|| true));
        let inicio = std::time::Instant::now();
        let error = puerta.pedir(Peticion::Hosts).await.unwrap_err();
        assert!(inicio.elapsed() < Duration::from_secs(2), "tardó demasiado");
        assert_eq!(error.codigo_texto(), CODIGO_SERVIDOR_NO_DISPONIBLE);
        assert!(
            error.mensaje().contains(
                "hay un servidor de MAGI sin puerta para agentes (¿de otra versión?): ábrelo y actualízalo"
            ),
            "{error}"
        );
        assert!(!error.mensaje().contains("no está en marcha"), "{error}");
        assert_eq!(
            arranques.load(Ordering::SeqCst),
            0,
            "no lanza otro servidor"
        );
        // Y cada llamada igual: sin procesos ni esperas de 5 s.
        puerta.pedir(Peticion::Hosts).await.unwrap_err();
        assert_eq!(arranques.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn un_servidor_vivo_que_abre_la_puerta_enseguida_se_encuentra_sin_lanzar_otro() {
        // Arrancando: tiene el lock pero la puerta aparece unos instantes después.
        let falso = preparar();
        let (puerta, arranques) = cliente_hacia(falso.ruta.clone());
        let puerta = puerta.con_servidor_vivo(Arc::new(|| true));
        {
            let ruta = falso.ruta.clone();
            let recibidos = Arc::clone(&falso.recibidos);
            let conexiones = Arc::clone(&falso.conexiones);
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_millis(150)).await;
                servir(&ruta, recibidos, conexiones, bienvenida(), responde_hosts());
            });
        }
        assert_eq!(
            puerta.pedir(Peticion::Hosts).await.unwrap().texto,
            "web-01 · mirar"
        );
        assert_eq!(arranques.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn sin_servidor_vivo_se_arranca_como_siempre() {
        let dir = directorio_corto();
        let (puerta, arranques) = cliente_hacia(dir.path().join("p.sock"));
        let puerta = puerta.con_servidor_vivo(Arc::new(|| false));
        let error = puerta.pedir(Peticion::Hosts).await.unwrap_err();
        assert!(error.mensaje().contains("no está en marcha"), "{error}");
        assert_eq!(arranques.load(Ordering::SeqCst), 1);
    }

    #[tokio::test]
    async fn el_lock_del_servidor_decide_si_hay_servidor_vivo() {
        // La misma comprobación que usa `desde_entorno` (`lock_libre`).
        let dir = directorio_corto();
        let ruta_lock = dir.path().join("servidor.lock");
        let vivo = {
            let ruta_lock = ruta_lock.clone();
            move || !crate::cliente::lock_libre(&ruta_lock)
        };
        assert!(!vivo(), "sin fichero de lock, nadie lo tiene");
        let fichero = std::fs::File::create(&ruta_lock).unwrap();
        let guardia = nix::fcntl::Flock::lock(fichero, nix::fcntl::FlockArg::LockExclusiveNonblock)
            .unwrap_or_else(|(_, error)| panic!("lock de prueba: {error}"));
        assert!(vivo(), "con el lock tomado hay un servidor");
        drop(guardia);
        assert!(!vivo(), "soltado, ya no");
    }

    // ------------------------------------ una orden cortada no es un éxito

    fn responde_resultado(
        estado: EstadoPeticion,
        texto: &str,
        datos: Value,
        codigo: Option<i32>,
    ) -> Manejador {
        let texto = texto.to_string();
        Arc::new(move |mensaje| match mensaje {
            MensajePuertaCliente::Ejecutar { id, .. }
            | MensajePuertaCliente::LanzarSnippet { id, .. }
            | MensajePuertaCliente::Esperar { id, .. }
            | MensajePuertaCliente::EscribirFichero { id, .. } => {
                vec![Reaccion::Enviar(MensajePuertaServidor::Resultado {
                    id: *id,
                    peticion: 5,
                    estado,
                    texto: texto.clone(),
                    datos: datos.clone(),
                    codigo_salida: codigo,
                })]
            }
            _ => Vec::new(),
        })
    }

    fn ejecutar_ls() -> Peticion {
        Peticion::Ejecutar {
            host: "web-01".into(),
            orden: Some("ls".into()),
            argv: None,
            sudo: false,
            plazo_seg: None,
        }
    }

    #[tokio::test]
    async fn una_orden_hecha_sin_codigo_de_salida_es_un_fallo() {
        let texto = "MAGI cortó la lectura de la orden a los 900 ms";
        let falso = arrancar(
            bienvenida(),
            responde_resultado(EstadoPeticion::Hecha, texto, Value::Null, None),
        );
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let ejecutar = puerta.pedir(ejecutar_ls()).await.unwrap();
        assert_eq!(ejecutar.estado, EstadoPeticion::Fallida);
        assert_eq!(ejecutar.desenlace(false), Desenlace::Fallo);
        assert_eq!(ejecutar.codigo_estable().as_deref(), Some("fallo_remoto"));
        assert_eq!(ejecutar.texto_de_error(), texto);
        let snippet = puerta
            .pedir(Peticion::LanzarSnippet {
                nombre: "desplegar".into(),
                host: "web-01".into(),
                variables: BTreeMap::new(),
            })
            .await
            .unwrap();
        assert_eq!(snippet.desenlace(false), Desenlace::Fallo);
        // Lo que no es una orden sigue siendo un éxito sin código.
        let escritura = puerta
            .pedir(Peticion::EscribirFichero {
                host: "web-01".into(),
                ruta: "/etc/x".into(),
                contenido: "a".into(),
                crear: true,
            })
            .await
            .unwrap();
        assert_eq!(escritura.desenlace(false), Desenlace::Hecho);
        // Y `esperar`, que ya no sabe qué era la petición, la reconoce por la
        // forma de lo que devuelve una orden.
        let sin_forma = puerta
            .pedir(Peticion::Esperar { peticion: 5 })
            .await
            .unwrap();
        assert_eq!(sin_forma.desenlace(false), Desenlace::Hecho);
    }

    #[tokio::test]
    async fn esperar_una_orden_cortada_tambien_es_un_fallo() {
        let datos = json!({
            "salida": "…", "salida_error": "", "codigo": null, "duracion_ms": 900,
            "truncado": true, "tapados": 0, "neutralizados": 0
        });
        let falso = arrancar(
            bienvenida(),
            responde_resultado(EstadoPeticion::Hecha, "MAGI cortó la lectura", datos, None),
        );
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let respuesta = puerta
            .pedir(Peticion::Esperar { peticion: 5 })
            .await
            .unwrap();
        assert_eq!(respuesta.desenlace(false), Desenlace::Fallo);
        let contenido = respuesta.contenido(false);
        assert_eq!(contenido["estado"], "fallida");
        assert_eq!(contenido["codigo"], "fallo_remoto");
    }

    #[tokio::test]
    async fn una_orden_hecha_con_codigo_de_salida_sigue_siendo_un_exito() {
        let falso = arrancar(
            bienvenida(),
            responde_resultado(EstadoPeticion::Hecha, "listo", Value::Null, Some(2)),
        );
        let puerta = cliente(&falso, ClientePuerta::Cli);
        let respuesta = puerta.pedir(ejecutar_ls()).await.unwrap();
        assert_eq!(respuesta.desenlace(false), Desenlace::Hecho);
        assert_eq!(respuesta.codigo_salida, Some(2));
    }

    #[tokio::test]
    async fn ejecutar_lleva_la_orden_como_texto_o_como_lista_no_las_dos_ni_ninguna() {
        let falso = arrancar(bienvenida(), mudo());
        let puerta = cliente(&falso, ClientePuerta::Mcp);
        for (orden, argv) in [
            (Some("ls".to_string()), Some(vec!["ls".to_string()])),
            (None, None),
        ] {
            let error = puerta
                .pedir(Peticion::Ejecutar {
                    host: "web-01".into(),
                    orden,
                    argv,
                    sudo: false,
                    plazo_seg: None,
                })
                .await
                .unwrap_err();
            assert_eq!(error.codigo(), Some(CodigoError::PeticionInvalida));
            assert!(error.mensaje().contains("`orden`"), "{error}");
            assert!(error.mensaje().contains("`argv`"), "{error}");
        }
        assert!(falso.saludos().is_empty(), "ni se conectó");
    }

    // --------------------------------- una línea a medias no se repite

    #[tokio::test]
    async fn una_peticion_que_llego_a_medias_no_se_repite_en_otra_conexion() {
        // El servidor lee un trozo de la línea y cierra: el cliente no puede
        // saber si lo que quedó en el servidor se procesará (`LinesCodec` da
        // por buena al final del flujo la última línea aunque le falte el
        // salto). Nunca se repite: una sola conexión, y el error lo dice.
        let dir = directorio_corto();
        let ruta = dir.path().join("p.sock");
        let escuchador = tokio::net::UnixListener::bind(&ruta).unwrap();
        std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o600)).unwrap();
        let conexiones = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        {
            let conexiones = Arc::clone(&conexiones);
            tokio::spawn(async move {
                use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
                while let Ok((mut flujo, _)) = escuchador.accept().await {
                    conexiones.fetch_add(1, Ordering::SeqCst);
                    let mut linea_hola = Vec::new();
                    let mut byte = [0u8; 1];
                    while flujo.read_exact(&mut byte).await.is_ok() {
                        if byte[0] == b'\n' {
                            break;
                        }
                        linea_hola.push(byte[0]);
                    }
                    let bienvenida = codificar(&bienvenida()).unwrap();
                    let _ = flujo.write_all(format!("{bienvenida}\n").as_bytes()).await;
                    // Un trozo de la línea siguiente y fuera.
                    let mut trozo = vec![0u8; 64 * 1024];
                    let _ = flujo.read_exact(&mut trozo).await;
                    drop(flujo);
                }
            });
        }
        let puerta =
            Puerta::nueva(ruta, Some(clave_de_prueba()), ClientePuerta::Cli).con_plazos(Plazos {
                conexion: Duration::from_secs(2),
                saludo: Duration::from_secs(2),
                respuesta: Duration::from_secs(3),
                ..Plazos::default()
            });
        let error = puerta
            .pedir(Peticion::EscribirFichero {
                host: "web-01".into(),
                ruta: "/etc/ejemplo.conf".into(),
                contenido: "a".repeat(900 * 1024),
                crear: true,
            })
            .await
            .unwrap_err();
        assert_eq!(error.codigo_texto(), CODIGO_SERVIDOR_NO_DISPONIBLE);
        assert!(
            error
                .mensaje()
                .contains("comprueba el host antes de repetirla"),
            "{error}"
        );
        assert!(!error.mensaje().contains("Repite"), "{error}");
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(
            conexiones.load(Ordering::SeqCst),
            1,
            "se repitió una petición que ya había empezado a salir"
        );
    }

    // ----------------------------------------- PideLlavero acotado

    /// Un llavero que cuenta cuántas búsquedas hay, cuántas a la vez como
    /// máximo y cuántas en total, y que tarda `espera` en cada una.
    #[derive(Default)]
    struct LlaveroContador {
        espera: Duration,
        ahora: std::sync::atomic::AtomicUsize,
        maximo: std::sync::atomic::AtomicUsize,
        total: std::sync::atomic::AtomicUsize,
    }

    impl LlaveroHost for LlaveroContador {
        fn guardar_contrasena(&self, _: &str, _: &str, _: &str) -> Result<(), String> {
            Ok(())
        }

        fn recuperar_contrasena(
            &self,
            _host: &str,
            _usuario: &str,
        ) -> Result<Option<Zeroizing<String>>, String> {
            self.total.fetch_add(1, Ordering::SeqCst);
            let ahora = self.ahora.fetch_add(1, Ordering::SeqCst) + 1;
            self.maximo.fetch_max(ahora, Ordering::SeqCst);
            std::thread::sleep(self.espera);
            self.ahora.fetch_sub(1, Ordering::SeqCst);
            Ok(Some(Zeroizing::new("contrasena-de-prueba".into())))
        }
    }

    /// Un servidor que, al recibir una lectura, pide al llavero cada una de
    /// `peticiones` (id, host, usuario) y, cuando el cliente las ha contestado
    /// todas, responde a la lectura.
    fn pide_llavero_varias(peticiones: Vec<(u64, String, String)>) -> Manejador {
        let pendiente: Arc<MutexStd<Option<u64>>> = Arc::new(MutexStd::new(None));
        let contestadas = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let total = peticiones.len();
        Arc::new(move |mensaje| match mensaje {
            MensajePuertaCliente::LeerFichero { id, .. } => {
                *pendiente.lock().unwrap() = Some(*id);
                peticiones
                    .iter()
                    .map(|(peticion, host, usuario)| {
                        Reaccion::Enviar(MensajePuertaServidor::PideLlavero {
                            peticion: *peticion,
                            host: host.clone(),
                            usuario: usuario.clone(),
                        })
                    })
                    .collect()
            }
            MensajePuertaCliente::Llavero { .. } => {
                if contestadas.fetch_add(1, Ordering::SeqCst) + 1 == total {
                    let id = pendiente.lock().unwrap().expect("había una lectura");
                    vec![Reaccion::Enviar(MensajePuertaServidor::Fichero {
                        id,
                        texto: "contestadas todas".into(),
                        datos: Value::Null,
                    })]
                } else {
                    Vec::new()
                }
            }
            _ => Vec::new(),
        })
    }

    fn contrasenas_entregadas(falso: &Falso) -> usize {
        falso
            .peticiones()
            .iter()
            .filter(|m| {
                matches!(
                    m,
                    MensajePuertaCliente::Llavero {
                        contrasena: Some(_),
                        ..
                    }
                )
            })
            .count()
    }

    #[tokio::test]
    async fn tres_mil_peticiones_de_llavero_no_pasan_de_dos_busquedas_a_la_vez() {
        let peticiones: Vec<(u64, String, String)> = (0..3000)
            .map(|i| (i, format!("host-{i}"), "usuario".to_string()))
            .collect();
        let falso = arrancar(bienvenida(), pide_llavero_varias(peticiones));
        let llavero = Arc::new(LlaveroContador {
            espera: Duration::from_millis(40),
            ..LlaveroContador::default()
        });
        let puerta = cliente(&falso, ClientePuerta::Mcp)
            .con_llavero(Arc::clone(&llavero) as Arc<dyn LlaveroHost>);
        // Responde a la lectura cuando le han contestado las 3000, sin colgarse.
        let respuesta = puerta.pedir(lectura()).await.unwrap();
        assert_eq!(respuesta.texto, "contestadas todas");
        tokio::time::sleep(Duration::from_millis(200)).await;
        let maximo = llavero.maximo.load(Ordering::SeqCst);
        let total = llavero.total.load(Ordering::SeqCst);
        assert!(
            maximo <= LLAVERO_CONCURRENTES,
            "hubo {maximo} búsquedas a la vez"
        );
        assert!(total >= 1, "ni una búsqueda");
        assert!(total <= LLAVERO_POR_MINUTO, "se atendieron {total}");
        // Lo demás se contestó «sin contraseña», una por petición.
        assert_eq!(contrasenas_entregadas(&falso), total);
    }

    #[tokio::test]
    async fn solo_se_atiende_el_llavero_con_una_peticion_propia_en_vuelo() {
        // El servidor contesta a la lectura y, ya sin nada en vuelo, pide una
        // contraseña: un servidor que la pide sin que se le haya pedido nada.
        let manejador: Manejador = Arc::new(|mensaje| match mensaje {
            MensajePuertaCliente::LeerFichero { id, .. } => vec![
                Reaccion::Enviar(MensajePuertaServidor::Fichero {
                    id: *id,
                    texto: "hecho".into(),
                    datos: Value::Null,
                }),
                Reaccion::Enviar(MensajePuertaServidor::PideLlavero {
                    peticion: 9,
                    host: "db-01".into(),
                    usuario: "usuario".into(),
                }),
            ],
            _ => Vec::new(),
        });
        let falso = arrancar(bienvenida(), manejador);
        let llavero = Arc::new(LlaveroContador::default());
        let puerta = cliente(&falso, ClientePuerta::Mcp)
            .con_llavero(Arc::clone(&llavero) as Arc<dyn LlaveroHost>);
        puerta.pedir(lectura()).await.unwrap();
        let limite = std::time::Instant::now() + Duration::from_secs(3);
        while contrasena_recibida(&falso).is_none() {
            assert!(
                std::time::Instant::now() < limite,
                "no se contestó al llavero"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        assert_eq!(
            contrasena_recibida(&falso),
            Some(None),
            "se entregó una contraseña sin petición"
        );
        assert_eq!(
            llavero.total.load(Ordering::SeqCst),
            0,
            "ni se tocó el llavero"
        );
        // Regresión (revisión del Sprint 0, D503): sin llamada en vuelo el
        // «sin contraseña» iba sin más, y el servidor lo tomaba por «no está
        // en el llavero» (sin_credenciales). Va aplazado: que la pida otra vez
        // en la siguiente llamada.
        assert_eq!(aplazada(&falso), Some(true), "{:?}", falso.peticiones());
    }

    /// Sin llamada en vuelo, la línea de órdenes (sin llavero) y unos campos
    /// que no se pueden buscar no aplazan: tampoco se resolverían en la
    /// siguiente llamada.
    #[tokio::test]
    async fn sin_llamada_en_vuelo_solo_aplaza_lo_que_se_podria_buscar() {
        let pide_tras_contestar = |host: &'static str| -> Manejador {
            Arc::new(move |mensaje| match mensaje {
                MensajePuertaCliente::LeerFichero { id, .. } => vec![
                    Reaccion::Enviar(MensajePuertaServidor::Fichero {
                        id: *id,
                        texto: "hecho".into(),
                        datos: Value::Null,
                    }),
                    Reaccion::Enviar(MensajePuertaServidor::PideLlavero {
                        peticion: 9,
                        host: host.into(),
                        usuario: "usuario".into(),
                    }),
                ],
                _ => Vec::new(),
            })
        };
        let casos: [(ClientePuerta, &'static str); 2] = [
            (ClientePuerta::Cli, "db-01"),
            (ClientePuerta::Mcp, "--help"),
        ];
        for (tipo, host) in casos {
            let falso = arrancar(bienvenida(), pide_tras_contestar(host));
            let mut puerta = cliente(&falso, tipo);
            if tipo == ClientePuerta::Mcp {
                puerta = puerta.con_llavero(Arc::new(LlaveroContador::default()));
            }
            puerta.pedir(lectura()).await.unwrap();
            let limite = std::time::Instant::now() + Duration::from_secs(3);
            while aplazada(&falso).is_none() {
                assert!(std::time::Instant::now() < limite, "no se contestó");
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            assert_eq!(aplazada(&falso), Some(false), "{tipo:?} {host}");
            assert_eq!(contrasena_recibida(&falso), Some(None));
        }
    }

    #[tokio::test]
    async fn un_host_o_un_usuario_que_no_se_pueden_buscar_no_llegan_al_llavero() {
        let malos: Vec<(u64, String, String)> = vec![
            (1, String::new(), "usuario".into()),
            (2, "db-01".into(), String::new()),
            (3, "x".repeat(256), "usuario".into()),
            (4, "db-01".into(), "u".repeat(256)),
            (5, "db\n01".into(), "usuario".into()),
            (6, "db-01".into(), "usu\u{0}ario".into()),
            (7, "--help".into(), "usuario".into()),
            (8, "db-01".into(), "-x".into()),
            // Los dos límites que sí valen: 255 bytes.
            (9, "x".repeat(255), "u".repeat(255)),
        ];
        let falso = arrancar(bienvenida(), pide_llavero_varias(malos));
        let llavero = Arc::new(LlaveroContador::default());
        let puerta = cliente(&falso, ClientePuerta::Mcp)
            .con_llavero(Arc::clone(&llavero) as Arc<dyn LlaveroHost>);
        puerta.pedir(lectura()).await.unwrap();
        assert_eq!(
            llavero.total.load(Ordering::SeqCst),
            1,
            "solo la de 255 bytes"
        );
        assert_eq!(contrasenas_entregadas(&falso), 1);
        assert!(falso.peticiones().iter().any(|m| matches!(
            m,
            MensajePuertaCliente::Llavero {
                peticion: 9,
                contrasena: Some(_),
                ..
            }
        )));
    }

    #[tokio::test]
    async fn un_llavero_colgado_sigue_contando_como_busqueda_viva() {
        // El plazo abandona la espera pero no el hilo: mientras el llavero siga
        // bloqueado, no se abre otra búsqueda encima.
        let peticiones: Vec<(u64, String, String)> = (0..5)
            .map(|i| (i, format!("host-{i}"), "usuario".to_string()))
            .collect();
        let falso = arrancar(bienvenida(), pide_llavero_varias(peticiones));
        let llavero = Arc::new(LlaveroContador {
            espera: Duration::from_millis(800),
            ..LlaveroContador::default()
        });
        let puerta = cliente(&falso, ClientePuerta::Mcp)
            .con_topes_de_llavero(1, 30)
            .con_llavero(Arc::clone(&llavero) as Arc<dyn LlaveroHost>);
        puerta.pedir(lectura()).await.unwrap();
        assert_eq!(llavero.total.load(Ordering::SeqCst), 1);
        assert_eq!(llavero.maximo.load(Ordering::SeqCst), 1);
        // La del plazo (300 ms) se contestó sin contraseña aunque el hilo siga.
        assert_eq!(contrasenas_entregadas(&falso), 0);
    }

    #[tokio::test]
    async fn el_llavero_tiene_un_tope_por_minuto() {
        let peticiones: Vec<(u64, String, String)> = (0..10)
            .map(|i| (i, format!("host-{i}"), "usuario".to_string()))
            .collect();
        let falso = arrancar(bienvenida(), pide_llavero_varias(peticiones));
        let llavero = Arc::new(LlaveroContador::default());
        let puerta = cliente(&falso, ClientePuerta::Mcp)
            .con_topes_de_llavero(100, 3)
            .con_llavero(Arc::clone(&llavero) as Arc<dyn LlaveroHost>);
        puerta.pedir(lectura()).await.unwrap();
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(llavero.total.load(Ordering::SeqCst), 3);
        assert_eq!(contrasenas_entregadas(&falso), 3);
    }

    #[tokio::test]
    async fn la_linea_de_ordenes_no_toca_el_llavero_ni_gasta_sus_topes() {
        let peticiones: Vec<(u64, String, String)> = (0..40)
            .map(|i| (i, format!("host-{i}"), "usuario".to_string()))
            .collect();
        let falso = arrancar(bienvenida(), pide_llavero_varias(peticiones));
        let puerta = cliente(&falso, ClientePuerta::Cli);
        puerta.pedir(lectura()).await.unwrap();
        assert_eq!(contrasenas_entregadas(&falso), 0);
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

    // ------------------------------------------- la clave del fichero y el nombre

    fn clave_k(numero: u8) -> String {
        format!(
            "magi_ag_{}",
            char::from(b'A' + numero).to_string().repeat(43)
        )
    }

    /// Un servidor falso con una clave vigente que se puede cambiar (como al
    /// rehacerla): saluda solo a esa clave y, a una conexión que entró con
    /// otra, le contesta `clave_no_valida` a cada petición (lo que hace la
    /// puerta al recomparar el hash).
    fn servidor_con_clave(vigente: Arc<MutexStd<String>>, pausa: Duration) -> Falso {
        let de_hola = |hola: &MensajePuertaCliente| match hola {
            MensajePuertaCliente::Hola { clave, .. } => clave.como_str().to_string(),
            _ => String::new(),
        };
        let para_saludo = Arc::clone(&vigente);
        arrancar_con_hola(
            Arc::new(move |hola| {
                if de_hola(hola) == *para_saludo.lock().unwrap() {
                    bienvenida()
                } else {
                    MensajePuertaServidor::Rechazo {
                        codigo: CodigoError::ClaveNoValida,
                        mensaje: "La clave de agentes cambió".into(),
                    }
                }
            }),
            Arc::new(move |hola, mensaje| {
                let MensajePuertaCliente::Hosts { id } = mensaje else {
                    return Vec::new();
                };
                if de_hola(hola) != *vigente.lock().unwrap() {
                    return vec![Reaccion::Enviar(MensajePuertaServidor::Error {
                        id: Some(*id),
                        codigo: CodigoError::ClaveNoValida,
                        mensaje: "La clave de agentes cambió".into(),
                    })];
                }
                vec![
                    Reaccion::Pausa(pausa),
                    Reaccion::Enviar(MensajePuertaServidor::ListaHosts {
                        id: *id,
                        texto: "web-01 · mirar".into(),
                        datos: json!({"hosts": []}),
                    }),
                ]
            }),
        )
    }

    /// Una puerta cuya clave sale de un «fichero» en memoria; cuenta las
    /// lecturas.
    fn puerta_con_fichero(
        falso: &Falso,
        fichero: Arc<MutexStd<Result<String, MotivoSinClave>>>,
        lecturas: Arc<AtomicU64>,
    ) -> Puerta {
        let lector: LectorClave = Arc::new(move |ruta: &Path| {
            assert_eq!(ruta, Path::new("/datos/agentes.clave"));
            lecturas.fetch_add(1, Ordering::SeqCst);
            fichero.lock().unwrap().clone().map(Secreto::nuevo)
        });
        Puerta::nueva(falso.ruta.clone(), None, ClientePuerta::Mcp)
            .con_plazos(cliente(falso, ClientePuerta::Mcp).plazos)
            .con_lector_clave(lector)
            .con_fichero_de_clave(PathBuf::from("/datos/agentes.clave"))
    }

    fn claves_saludadas(falso: &Falso) -> Vec<String> {
        falso
            .saludos()
            .iter()
            .map(|hola| match hola {
                MensajePuertaCliente::Hola { clave, .. } => clave.como_str().to_string(),
                _ => unreachable!(),
            })
            .collect()
    }

    #[tokio::test]
    async fn la_clave_del_fichero_se_relee_una_vez_y_la_llamada_sigue_tras_rehacerla() {
        let vigente = Arc::new(MutexStd::new(clave_k(1)));
        let falso = servidor_con_clave(Arc::clone(&vigente), Duration::ZERO);
        let fichero = Arc::new(MutexStd::new(Ok(clave_k(1))));
        let lecturas = Arc::new(AtomicU64::new(0));
        let puerta = puerta_con_fichero(&falso, Arc::clone(&fichero), Arc::clone(&lecturas));
        assert_eq!(
            puerta.fuente(),
            FuenteClave::Fichero("/datos/agentes.clave".into())
        );
        puerta.pedir(Peticion::Hosts).await.unwrap();
        assert_eq!(lecturas.load(Ordering::SeqCst), 1, "solo al crearla");

        // Se rehace la clave: la conexión abierta recibe `clave_no_valida` al
        // evaluar la petición, se relee el fichero y se repite todo.
        *vigente.lock().unwrap() = clave_k(2);
        *fichero.lock().unwrap() = Ok(clave_k(2));
        let respuesta = puerta.pedir(Peticion::Hosts).await.unwrap();
        assert_eq!(respuesta.texto, "web-01 · mirar");
        assert_eq!(lecturas.load(Ordering::SeqCst), 2, "una relectura");
        assert_eq!(claves_saludadas(&falso), [clave_k(1), clave_k(2)]);
        let peticiones = falso
            .peticiones()
            .iter()
            .filter(|m| matches!(m, MensajePuertaCliente::Hosts { .. }))
            .count();
        assert_eq!(peticiones, 3, "la petición rechazada se repitió una vez");
        // Las siguientes ya van por la conexión nueva, sin releer.
        puerta.pedir(Peticion::Hosts).await.unwrap();
        assert_eq!(lecturas.load(Ordering::SeqCst), 2);
        assert_eq!(falso.saludos().len(), 2);
        puerta.cerrar().await;
    }

    #[tokio::test]
    async fn un_rechazo_en_el_saludo_tambien_relee_el_fichero() {
        // La clave se rehízo antes de la primera petición.
        let vigente = Arc::new(MutexStd::new(clave_k(2)));
        let falso = servidor_con_clave(Arc::clone(&vigente), Duration::ZERO);
        let fichero = Arc::new(MutexStd::new(Ok(clave_k(1))));
        let lecturas = Arc::new(AtomicU64::new(0));
        let puerta = puerta_con_fichero(&falso, Arc::clone(&fichero), Arc::clone(&lecturas));
        *fichero.lock().unwrap() = Ok(clave_k(2));
        puerta.pedir(Peticion::Hosts).await.unwrap();
        assert_eq!(claves_saludadas(&falso), [clave_k(1), clave_k(2)]);
        assert_eq!(lecturas.load(Ordering::SeqCst), 2);
    }

    #[tokio::test]
    async fn con_la_misma_clave_en_el_fichero_no_se_repite_y_da_clave_no_valida() {
        let vigente = Arc::new(MutexStd::new(clave_k(2)));
        let falso = servidor_con_clave(Arc::clone(&vigente), Duration::ZERO);
        let fichero = Arc::new(MutexStd::new(Ok(clave_k(1))));
        let lecturas = Arc::new(AtomicU64::new(0));
        let puerta = puerta_con_fichero(&falso, fichero, Arc::clone(&lecturas));
        let error = puerta.pedir(Peticion::Hosts).await.unwrap_err();
        assert_eq!(error.codigo(), Some(CodigoError::ClaveNoValida));
        assert_eq!(lecturas.load(Ordering::SeqCst), 2);
        assert_eq!(falso.saludos().len(), 1, "no se repite con la misma clave");
        // En la siguiente llamada, otra relectura (una por llamada).
        let _ = puerta.pedir(Peticion::Hosts).await.unwrap_err();
        assert_eq!(lecturas.load(Ordering::SeqCst), 3);
    }

    #[tokio::test]
    async fn solo_se_relee_una_vez_por_llamada() {
        // El fichero trae otra clave, pero tampoco vale: no se relee otra vez
        // en la misma llamada.
        let vigente = Arc::new(MutexStd::new(clave_k(3)));
        let falso = servidor_con_clave(Arc::clone(&vigente), Duration::ZERO);
        let fichero = Arc::new(MutexStd::new(Ok(clave_k(1))));
        let lecturas = Arc::new(AtomicU64::new(0));
        let puerta = puerta_con_fichero(&falso, Arc::clone(&fichero), Arc::clone(&lecturas));
        *fichero.lock().unwrap() = Ok(clave_k(2));
        let error = puerta.pedir(Peticion::Hosts).await.unwrap_err();
        assert_eq!(error.codigo(), Some(CodigoError::ClaveNoValida));
        assert_eq!(lecturas.load(Ordering::SeqCst), 2);
        assert_eq!(claves_saludadas(&falso), [clave_k(1), clave_k(2)]);
    }

    #[tokio::test]
    async fn un_fichero_que_deja_de_ser_seguro_da_sin_clave_con_el_motivo() {
        let vigente = Arc::new(MutexStd::new(clave_k(2)));
        let falso = servidor_con_clave(Arc::clone(&vigente), Duration::ZERO);
        let fichero = Arc::new(MutexStd::new(Ok(clave_k(1))));
        let lecturas = Arc::new(AtomicU64::new(0));
        let puerta = puerta_con_fichero(&falso, Arc::clone(&fichero), lecturas);
        *fichero.lock().unwrap() = Err(MotivoSinClave::PermisosAbiertos);
        let error = puerta.pedir(Peticion::Hosts).await.unwrap_err();
        assert_eq!(error.codigo(), Some(CodigoError::SinClave));
        assert!(error.mensaje().contains("debe ser 600"), "{error}");
        assert!(!error.mensaje().contains(&clave_k(1)), "{error}");
    }

    #[tokio::test]
    async fn la_clave_del_entorno_no_se_relee_nunca() {
        let vigente = Arc::new(MutexStd::new(clave_k(2)));
        let falso = servidor_con_clave(Arc::clone(&vigente), Duration::ZERO);
        let lecturas = Arc::new(AtomicU64::new(0));
        let contador = Arc::clone(&lecturas);
        let puerta = Puerta::nueva(
            falso.ruta.clone(),
            Some(Secreto::nuevo(clave_k(1))),
            ClientePuerta::Mcp,
        )
        .con_plazos(cliente(&falso, ClientePuerta::Mcp).plazos)
        .con_lector_clave(Arc::new(move |_| {
            contador.fetch_add(1, Ordering::SeqCst);
            Ok(Secreto::nuevo(clave_k(2)))
        }));
        assert_eq!(puerta.fuente(), FuenteClave::Entorno);
        let error = puerta.pedir(Peticion::Hosts).await.unwrap_err();
        assert_eq!(error.codigo(), Some(CodigoError::ClaveNoValida));
        assert_eq!(lecturas.load(Ordering::SeqCst), 0);
        assert_eq!(falso.saludos().len(), 1);
    }

    /// Una puerta con la clave del entorno y `agentes.clave` de respaldo (lo
    /// que hace `desde_entorno` en `magi mcp`), con el «fichero» en memoria.
    fn puerta_con_respaldo(
        falso: &Falso,
        del_entorno: &str,
        fichero: Arc<MutexStd<Result<String, MotivoSinClave>>>,
        lecturas: Arc<AtomicU64>,
    ) -> Puerta {
        let lector: LectorClave = Arc::new(move |ruta: &Path| {
            assert_eq!(ruta, Path::new("/datos/agentes.clave"));
            lecturas.fetch_add(1, Ordering::SeqCst);
            fichero.lock().unwrap().clone().map(Secreto::nuevo)
        });
        Puerta::nueva(
            falso.ruta.clone(),
            Some(Secreto::nuevo(del_entorno)),
            ClientePuerta::Mcp,
        )
        .con_plazos(cliente(falso, ClientePuerta::Mcp).plazos)
        .con_lector_clave(lector)
        .con_respaldo_de_clave(PathBuf::from("/datos/agentes.clave"))
    }

    #[tokio::test]
    async fn la_clave_del_entorno_rechazada_pasa_al_fichero_de_respaldo_si_trae_otra() {
        // macOS: la clave del `env` de los ajustes, y se rehízo.
        let vigente = Arc::new(MutexStd::new(clave_k(2)));
        let falso = servidor_con_clave(Arc::clone(&vigente), Duration::ZERO);
        let fichero = Arc::new(MutexStd::new(Ok(clave_k(2))));
        let lecturas = Arc::new(AtomicU64::new(0));
        let puerta = puerta_con_respaldo(
            &falso,
            &clave_k(1),
            Arc::clone(&fichero),
            Arc::clone(&lecturas),
        );
        assert_eq!(puerta.fuente(), FuenteClave::Entorno);
        assert_eq!(lecturas.load(Ordering::SeqCst), 0, "no se lee al crearla");

        let respuesta = puerta.pedir(Peticion::Hosts).await.unwrap();
        assert_eq!(respuesta.texto, "web-01 · mirar");
        assert_eq!(
            lecturas.load(Ordering::SeqCst),
            1,
            "una lectura del respaldo"
        );
        assert_eq!(claves_saludadas(&falso), [clave_k(1), clave_k(2)]);
        assert_eq!(
            puerta.fuente(),
            FuenteClave::Fichero("/datos/agentes.clave".into()),
            "desde ahora, del fichero"
        );

        // Se rehace otra vez: ya se relee como cualquier clave del fichero.
        *vigente.lock().unwrap() = clave_k(3);
        *fichero.lock().unwrap() = Ok(clave_k(3));
        puerta.pedir(Peticion::Hosts).await.unwrap();
        assert_eq!(lecturas.load(Ordering::SeqCst), 2);
        assert_eq!(
            claves_saludadas(&falso),
            [clave_k(1), clave_k(2), clave_k(3)]
        );
        puerta.cerrar().await;
    }

    #[tokio::test]
    async fn la_clave_del_entorno_con_un_respaldo_que_no_sirve_da_clave_no_valida() {
        let vigente = Arc::new(MutexStd::new(clave_k(3)));
        let falso = servidor_con_clave(Arc::clone(&vigente), Duration::ZERO);
        // El fichero trae la misma clave que el entorno, o no se puede usar:
        // `clave_no_valida`, nunca `sin_clave`, y sin repetir la llamada.
        for en_el_fichero in [
            Ok(clave_k(1)),
            Err(MotivoSinClave::PermisosAbiertos),
            Err(MotivoSinClave::NoExiste),
        ] {
            let fichero = Arc::new(MutexStd::new(en_el_fichero.clone()));
            let lecturas = Arc::new(AtomicU64::new(0));
            let puerta = puerta_con_respaldo(&falso, &clave_k(1), fichero, Arc::clone(&lecturas));
            let antes = falso.saludos().len();
            let error = puerta.pedir(Peticion::Hosts).await.unwrap_err();
            assert_eq!(
                error.codigo(),
                Some(CodigoError::ClaveNoValida),
                "{en_el_fichero:?}"
            );
            assert_eq!(lecturas.load(Ordering::SeqCst), 1, "una por llamada");
            assert_eq!(puerta.fuente(), FuenteClave::Entorno, "{en_el_fichero:?}");
            assert_eq!(falso.saludos().len(), antes + 1, "no se repite");
            // En la siguiente llamada se vuelve a probar (una vez).
            let _ = puerta.pedir(Peticion::Hosts).await.unwrap_err();
            assert_eq!(lecturas.load(Ordering::SeqCst), 2);
        }
    }

    #[tokio::test]
    async fn con_otra_clave_en_el_respaldo_que_tampoco_vale_no_se_prueba_otra_vez() {
        let vigente = Arc::new(MutexStd::new(clave_k(3)));
        let falso = servidor_con_clave(Arc::clone(&vigente), Duration::ZERO);
        let fichero = Arc::new(MutexStd::new(Ok(clave_k(2))));
        let lecturas = Arc::new(AtomicU64::new(0));
        let puerta = puerta_con_respaldo(&falso, &clave_k(1), fichero, Arc::clone(&lecturas));
        let error = puerta.pedir(Peticion::Hosts).await.unwrap_err();
        assert_eq!(error.codigo(), Some(CodigoError::ClaveNoValida));
        assert_eq!(lecturas.load(Ordering::SeqCst), 1, "una vez por llamada");
        assert_eq!(claves_saludadas(&falso), [clave_k(1), clave_k(2)]);
    }

    #[tokio::test]
    async fn las_llamadas_que_fallan_a_la_vez_releen_una_sola_vez() {
        let vigente = Arc::new(MutexStd::new(clave_k(1)));
        let falso = servidor_con_clave(Arc::clone(&vigente), Duration::ZERO);
        let fichero = Arc::new(MutexStd::new(Ok(clave_k(1))));
        let lecturas = Arc::new(AtomicU64::new(0));
        let puerta = Arc::new(puerta_con_fichero(
            &falso,
            Arc::clone(&fichero),
            Arc::clone(&lecturas),
        ));
        puerta.pedir(Peticion::Hosts).await.unwrap();
        *vigente.lock().unwrap() = clave_k(2);
        *fichero.lock().unwrap() = Ok(clave_k(2));
        let llamadas: Vec<_> = (0..8)
            .map(|_| {
                let puerta = Arc::clone(&puerta);
                tokio::spawn(async move { puerta.pedir(Peticion::Hosts).await })
            })
            .collect();
        for llamada in llamadas {
            llamada
                .await
                .unwrap()
                .expect("todas siguen con la clave nueva");
        }
        assert_eq!(lecturas.load(Ordering::SeqCst), 2, "una sola relectura");
        assert_eq!(
            claves_saludadas(&falso)
                .iter()
                .filter(|c| **c == clave_k(2))
                .count(),
            1,
            "una sola conexión nueva"
        );
    }

    #[tokio::test]
    async fn la_conexion_vieja_no_corta_lo_que_sigue_en_vuelo_y_se_cierra_despues() {
        let vigente = Arc::new(MutexStd::new(clave_k(1)));
        let falso = servidor_con_clave(Arc::clone(&vigente), Duration::ZERO);
        let fichero = Arc::new(MutexStd::new(Ok(clave_k(1))));
        let lecturas = Arc::new(AtomicU64::new(0));
        let puerta = puerta_con_fichero(&falso, Arc::clone(&fichero), lecturas);
        let vieja = puerta.obtener().await.unwrap();
        // Un `esperar` en vuelo por la conexión vieja (pasó su evaluación con
        // la clave de entonces).
        let (mut guardia, receptor, id) = llamada_en_vuelo(&vieja, 70);
        // Se rehace la clave; otra llamada lo descubre y cambia de conexión.
        *vigente.lock().unwrap() = clave_k(2);
        *fichero.lock().unwrap() = Ok(clave_k(2));
        puerta
            .pedir(Peticion::Hosts)
            .await
            .expect("va con la clave nueva");
        assert!(
            vieja.retirada.load(Ordering::SeqCst),
            "la vieja ya no se usa"
        );
        assert!(
            !vieja.cerrada(),
            "pero no se cierra con una llamada en vuelo"
        );
        let actual = puerta.obtener().await.unwrap();
        assert!(!Arc::ptr_eq(&actual, &vieja));
        assert_eq!(actual.generacion, 1);
        // La que seguía en vuelo recibe su respuesta.
        vieja.entregar(
            id,
            MensajePuertaServidor::Resultado {
                id,
                peticion: 70,
                estado: EstadoPeticion::Hecha,
                texto: "hecho".into(),
                datos: Value::Null,
                codigo_salida: Some(0),
            },
        );
        assert!(matches!(receptor.await, Ok(Ok(_))));
        guardia.terminada = true;
        drop(guardia);
        // Sin nada en vuelo, la vieja se cierra sola.
        let limite = Instant::now() + Duration::from_secs(2);
        while !vieja.cerrada() && Instant::now() < limite {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        assert!(
            vieja.cerrada(),
            "la conexión vieja se cierra al quedarse sin llamadas"
        );
        // Y la nueva sigue sirviendo.
        puerta.pedir(Peticion::Hosts).await.unwrap();
    }

    #[tokio::test]
    async fn sin_fichero_de_clave_se_dice_el_motivo_sin_tocar_el_socket() {
        for (motivo, texto) in [
            (MotivoSinClave::NoExiste, "no existe agentes.clave"),
            (MotivoSinClave::PermisosAbiertos, "debe ser 600"),
            (MotivoSinClave::EsEnlace, "enlace simbólico"),
        ] {
            let puerta = Puerta::nueva(
                PathBuf::from("/no/existe/agentes.sock"),
                None,
                ClientePuerta::Mcp,
            )
            .con_lector_clave(Arc::new(move |_| Err(motivo)))
            .con_fichero_de_clave(PathBuf::from("/datos/agentes.clave"));
            assert!(!puerta.tiene_clave());
            assert_eq!(puerta.motivo_sin_clave(), Some(motivo));
            let error = puerta.pedir(Peticion::Hosts).await.unwrap_err();
            assert_eq!(error.codigo(), Some(CodigoError::SinClave));
            assert!(error.mensaje().contains(texto), "{error}");
            assert!(
                error.mensaje().contains("vista Agentes, tecla c"),
                "{error}"
            );
        }
    }

    #[tokio::test]
    async fn el_nombre_declarado_va_en_el_hola_y_el_del_cliente_mcp_no_lo_pisa() {
        let falso = arrancar(bienvenida(), responde_hosts());
        let nombre_del_hola = |falso: &Falso, indice: usize| match &falso.saludos()[indice] {
            MensajePuertaCliente::Hola { nombre, .. } => nombre.clone(),
            _ => unreachable!(),
        };
        // `MAGI_AGENTE_NOMBRE` (o `--nombre`) manda sobre el del cliente MCP.
        let puerta = cliente(&falso, ClientePuerta::Mcp).con_nombre(Some("Mi Agente".into()));
        puerta.fijar_nombre_si_falta("claude-code");
        puerta.pedir(Peticion::Hosts).await.unwrap();
        assert_eq!(nombre_del_hola(&falso, 0).as_deref(), Some("Mi Agente"));
        puerta.cerrar().await;
        // Sin él, el del cliente MCP; uno vacío no cuenta.
        let puerta = cliente(&falso, ClientePuerta::Mcp).con_nombre(Some("  ".into()));
        assert_eq!(puerta.nombre(), None);
        puerta.fijar_nombre_si_falta("");
        assert_eq!(puerta.nombre(), None);
        puerta.fijar_nombre_si_falta("Claude Code");
        puerta.pedir(Peticion::Hosts).await.unwrap();
        assert_eq!(nombre_del_hola(&falso, 1).as_deref(), Some("Claude Code"));
        puerta.cerrar().await;
        // Un nombre enorme se recorta a lo que mira el servidor.
        let puerta = cliente(&falso, ClientePuerta::Cli).con_nombre(Some("x".repeat(10_000)));
        puerta.pedir(Peticion::Hosts).await.unwrap();
        assert_eq!(
            nombre_del_hola(&falso, 2).map(|nombre| nombre.chars().count()),
            Some(super::super::nombre::MIRADO_CARACTERES)
        );
        puerta.cerrar().await;
    }
}
