//! `magi agentes`: la gestión de los agentes de IA por línea de órdenes, para
//! la persona (informe de la Fase 18, §4.5 y D482, y de la 18b, §5.5). `magi
//! agente` (sin «s»), que es lo que usa el agente, vive en `cli.rs`.
//!
//! - **`magi agentes [--json]`**: la clave de agentes del equipo (su prefijo,
//!   nunca la clave ni su huella; la ruta de `agentes.clave` y si está bien),
//!   los modos vigentes con sus destinos y lo que les falta para caducar, las
//!   vías libres con su sudo, los agentes conectados y las peticiones que
//!   esperan aprobación o corren ahora. La clave y los modos salen de
//!   `magi.db`; lo demás, del servidor de sesiones (tras la `Bienvenida`, que
//!   trae las peticiones, llega `AgentesConectados`). Sin servidor arrancado no
//!   se arranca ninguno y se dice «el servidor no está arrancado: sin
//!   peticiones que mostrar»: no es un error.
//! - **`magi agentes cortar`**: lo mismo que `X` en la vista Agentes, sin
//!   confirmación (D482): quita todos los modos vigentes, también los libres
//!   (`quitado_por = corte`), manda `CortarAgentes` al servidor si lo hay (con
//!   5 s de plazo) y, tras su respuesta, `ModosCambiados`; anota en REGISTRO,
//!   cuando el efecto ya se produjo, un `modo_agentes_quitado` por cada modo
//!   quitado (con sus destinos y «corte») y `agentes_cortados`. Sin servidor,
//!   o sin respuesta, los modos se quitan igual y lo dice.
//! - **`magi agentes config claude|generica [--nombre N] [--rehacer] [--si]`**:
//!   crea la clave si el equipo no tiene ninguna (`clave_agentes_creada`) y
//!   escribe en la salida estándar el bloque de configuración del agente
//!   (`config_claude.rs`). No rehace la clave salvo con `--rehacer` (D524), que
//!   pregunta en el terminal (`--si` no pregunta) y anota
//!   `clave_agentes_cambiada`: la anterior deja de valer en la siguiente
//!   petición de cualquier agente, y `magi mcp` relee el fichero solo. La clave
//!   vive en `agentes.clave` (600, en la carpeta de datos) y solo sale en el
//!   bloque de macOS (en el `env` del sandbox); nunca por la salida de errores,
//!   ni al log, ni a REGISTRO, que anota su prefijo. No habla con el servidor ni
//!   con la puerta, y tampoco lee `MAGI_AGENTE_CLAVE`.
//!
//! `magi agentes` y `cortar` hablan con el servidor por el socket de siempre
//! (`servidor.sock`, protocolo de las ventanas) y **nunca por la puerta de los
//! agentes ni con la clave de agentes**: aunque `MAGI_AGENTE_CLAVE` esté en el
//! entorno, ni se lee. Nada de lo que llega del servidor o de la base se pinta
//! sin sanear (caracteres de control y marcas que reordenan el texto) ni sin
//! tope.
//!
//! # Códigos de salida
//!
//! | Orden | Código | Cuándo |
//! |---|---|---|
//! | `magi agentes` | 0 | Se leyó `magi.db`; sin servidor arrancado también es 0 |
//! | `magi agentes` | 1 | No se pudo leer `magi.db`, o hay servidor y no se le pudo preguntar (otra versión, sin respuesta en 5 s) |
//! | `magi agentes cortar` | 0 | Se quitaron los modos (también si no había ninguno; si el servidor no respondió, lo dice en la salida de error) |
//! | `magi agentes cortar` | 1 | No se pudieron quitar los modos |
//! | `magi agentes config …` | 0 | Se escribió el bloque (y, si hacía falta, se creó o se rehízo la clave) |
//! | `magi agentes config …` | 1 | Cualquier otra cosa: `--rehacer` sin terminal y sin `--si`, una respuesta que no es «s», la base de datos no disponible, `agentes.clave` ilegible cuando el bloque la necesita (macOS) o no se pudo escribir el bloque (si la clave se creó o se rehízo, lo dice) |
//!
//! # Salida JSON de `magi agentes --json`
//!
//! Un objeto con seis campos, en este orden. Los campos de cada objeto, y su
//! orden, son estables: solo se añaden campos al final. Todas las horas son
//! segundos Unix (como `magi sesiones --json`) o `null` si no se entienden.
//! Nunca sale la clave, su huella ni nada del inventario que no sea el nombre
//! de un host o de un grupo.
//!
//! **`clave`**, la clave de agentes del equipo:
//!
//! | Campo | Tipo | Significado |
//! |---|---|---|
//! | `prefijo` | texto o `null` | Los 12 primeros caracteres de la clave (`magi_ag_…`), para reconocerla; `null` si el equipo no tiene clave |
//! | `ruta` | texto | Dónde está `agentes.clave` |
//! | `fichero` | texto | `bien` (es la clave de MAGI y es seguro), `falta`, `no_seguro` (enlace, de otro usuario, permisos abiertos, ilegible o sin formato) o `no_coincide` (es otra clave) |
//! | `motivo` | texto o `null` | Por qué no es seguro (solo con `no_seguro`) |
//! | `creada_en` | entero o `null` | Cuándo se creó la primera |
//! | `cambiada_en` | entero o `null` | Cuándo se hizo la vigente |
//!
//! **`modos`**, los vigentes (ni quitados ni caducados), del más antiguo al más
//! nuevo:
//!
//! | Campo | Tipo | Significado |
//! |---|---|---|
//! | `id` | entero | Id del modo |
//! | `modo` | texto | `mirar`, `con_aprobacion` o `libre` |
//! | `destinos` | lista | Cada destino es `{"tipo": "host"\|"grupo"\|"etiqueta"\|"todos", "nombre": …}` (con `todos`, el nombre es `null`); vacía si el host o el grupo se borraron (el modo no cubre nada) |
//! | `caduca_en` | entero o `null` | Cuándo caduca |
//! | `falta_seg` | entero | Segundos que le quedan (siempre mayor que 0) |
//!
//! **`libres`**, las vías libres abiertas, por host, o `null` si no se pudo
//! preguntar al servidor:
//!
//! | Campo | Tipo | Significado |
//! |---|---|---|
//! | `modo_id` | entero | El modo libre que la abrió |
//! | `host` | texto | Nombre del host |
//! | `hasta` | entero | Cuándo acaba |
//! | `estado` | texto | `abierta`, `suspendida` o `cerrando` |
//! | `sudo` | texto | `pide_permiso` o `permitido` (hasta que acabe la ventana) |
//!
//! **`retenciones`**, los hosts con la contraseña de sudo retenida (Fase
//! 18c), por nombre de host, o `null` si no se pudo preguntar al servidor:
//!
//! | Campo | Tipo | Significado |
//! |---|---|---|
//! | `host` | texto | Nombre del host en el inventario |
//! | `motivo` | texto | `procesos_vivos`, `cambios`, `sin_comprobar`, `sin_foto`, `otra_conexion`, `fuera_del_inventario`, `ptrace` o `recuperada` |
//! | `desde` | entero | Cuándo empezó la retención |
//! | `ptrace` | booleano | El host tenía ptrace abierto al preparar la vía |
//!
//! **`conectados`**, las conexiones de la puerta, o `null` si no se pudo
//! preguntar al servidor:
//!
//! | Campo | Tipo | Significado |
//! |---|---|---|
//! | `nombre` | texto | El nombre que declara el agente (sirve para leer, no da permisos) |
//! | `cliente` | texto | `mcp` o `cli` |
//! | `pid` | entero o `null` | El proceso del cliente |
//! | `desde` | entero | Desde cuándo está conectado |
//! | `ultima_llamada` | entero o `null` | Su última petición |
//! | `peticiones_vivas` | entero | Peticiones suyas pendientes o en curso |
//!
//! **`peticiones`**, las que esperan aprobación o corren ahora, de la más
//! antigua a la más nueva, o `null` si no se pudo preguntar al servidor (no
//! hay servidor arrancado o no contestó; nunca una lista vacía en su lugar):
//!
//! | Campo | Tipo | Significado |
//! |---|---|---|
//! | `id` | entero | Id de la petición (el que el agente usa con `esperar`) |
//! | `agente` | texto | Quién la pide (su nombre declarado) |
//! | `host` | texto | Nombre del host en el inventario |
//! | `herramienta` | texto | `ejecutar`, `escribir_fichero`, `accion_servicio`, `lanzar_snippet` o `leer_fichero` |
//! | `modo` | texto | Modo efectivo en ese host |
//! | `estado` | texto | `pendiente` o `en_curso` |
//! | `resumen` | texto | El objetivo en una línea, ya saneado y tapado por el servidor |
//! | `creada_en` | entero | Cuándo se pidió |
//! | `caduca_en` | entero | Cuándo caduca la espera de la aprobación |
//! | `delibera` | booleano | Pasa por la deliberación de MAGI |
//! | `sudo` | texto | `no`, `sin_clave` o `con_clave` |
//! | `libre` | booleano | Va por la vía libre |
//! | `sudo_libre` | booleano | Pide el permiso de sudo del host con vía libre |

use std::collections::HashMap;
use std::io::Write as _;
use std::time::Duration;

use clap::{Args, Subcommand};
use serde::Serialize;
use tokio::io::AsyncWriteExt as _;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::UnixStream;
use tokio::time::Instant;
use tokio_stream::StreamExt as _;
use tokio_util::codec::FramedRead;

use crate::agentes::clave::{self, ClaveEscrita, EstadoFichero, Generador, MotivoSinClave};
use crate::agentes::claves;
use crate::agentes::config_claude::{self, ClienteBloque, EntornoConfig, CONSEJO_GENERICO};
use crate::agentes::peticiones::{
    EstadoLibre, InfoAgenteConectado, InfoLibreHost, InfoPeticionAgente, InfoRetencionSudo,
    NecesidadSudo, SudoLibre,
};
use crate::agentes::protocolo::{ClientePuerta, EstadoPeticion};
use crate::almacen::agentes::{ClaveAgentes, CorteModos, DestinoModo, ModoAgente, ModoDado};
use crate::app::agentes::es_marca_peligrosa;
use crate::config::Rutas;
use crate::llavero_cli::{Consola, ConsolaTerminal, ErrorEntrada};
use crate::modelo::{Grupo, Host, ResultadoRegistro};
use crate::protocolo::{
    self, LinesCodec, MensajeCliente, MensajeServidor, Secreto, RANGO_AGENTES, VERSION_PROTOCOLO,
};
use crate::registro;

/// Cuánto espera esta orden al servidor de sesiones, de la conexión a la
/// respuesta. Lo que no llegue en ese plazo se dice, nunca se espera.
pub const PLAZO_SERVIDOR: Duration = Duration::from_secs(5);

/// El `peticion_id` de `CortarAgentes`: en el rango de los agentes (2^50), por
/// encima de los que reparte la vista Agentes (que empieza en `2^50 + 2^44`).
const PETICION_CORTE: u64 = RANGO_AGENTES + (1 << 46);

/// Lo máximo que se lee de un texto de fuera antes de sanearlo y pintarlo.
const TOPE_TEXTO: usize = 1000;

/// Cuántas filas de cada lista del servidor se enseñan como mucho (el servidor
/// ya acota las suyas; esto es un tope de lo que se acepta de fuera).
const TOPE_FILAS: usize = 1000;

/// Ancho del resumen de una petición en la tabla de texto.
const ANCHO_RESUMEN: usize = 80;

/// La frase de «sin servidor» de las peticiones. Es una constante porque la
/// prueban los tests y la citan el manual y `--help`.
pub const SIN_SERVIDOR: &str = "el servidor no está arrancado: sin peticiones que mostrar";

/// Las subórdenes de `magi agentes`. Sin subórden, lista.
#[derive(Debug, Clone, Subcommand, PartialEq, Eq)]
pub enum OrdenAgentes {
    /// Corta todo: quita los modos vigentes (también los libres) y corta lo
    /// pendiente y lo que corre, sin pedir confirmación.
    ///
    /// Es el freno de emergencia, lo mismo que X en la vista Agentes (F11).
    /// Solo quita acceso: no toca la clave ni nada de lo tuyo. Lo que estaba
    /// en marcha en un host se corta como si se cayera la red. Sin servidor de
    /// sesiones (o si no responde en 5 s), los modos se quitan igual y lo dice.
    /// Anota «agentes_cortados» en el registro y dice, por ejemplo, «Cortado: 2
    /// modos (1 vía libre), 1 pendiente, 1 en curso». Código de salida 0 si
    /// quitó los modos (aunque no hubiera ninguno), 1 si no pudo.
    Cortar,
    /// Escribe el bloque de configuración para conectar un agente; crea la
    /// clave de agentes si no hay ninguna.
    ///
    /// Es lo que da la vista Agentes (F11) con c, desde la línea de órdenes.
    /// «claude» escribe la orden «claude mcp add» y los ajustes del sandbox
    /// para ~/.claude/settings.json; «generica» escribe el bloque «mcpServers»
    /// que entienden casi todos los clientes MCP. MAGI no escribe la
    /// configuración de ninguna otra aplicación: tú aplicas el bloque.
    ///
    /// Hay una sola clave para todos tus agentes, en agentes.clave (600, en la
    /// carpeta de datos de MAGI), y «magi mcp» la lee de ahí: el bloque de
    /// Linux y el genérico no la llevan, y el de macOS solo en el «env» del
    /// sandbox. Si el equipo no tiene clave, se crea y se anota
    /// «clave_agentes_creada» con su prefijo.
    ///
    /// No rehace la clave salvo con --rehacer: la anterior deja de valer en la
    /// siguiente petición de todos los agentes («magi mcp» relee el fichero y
    /// sigue solo). Por eso pregunta antes en el terminal («¿Seguir? [s/N]»);
    /// con --si no pregunta, y sin terminal y sin --si no hace nada y sale con
    /// 1. Anota «clave_agentes_cambiada» con el prefijo nuevo, nunca la clave.
    ///
    /// Códigos de salida: 0 si escribió el bloque; 1 en cualquier otro caso
    /// (--rehacer sin terminal y sin --si, una respuesta que no es «s», la base
    /// de datos no disponible, agentes.clave ilegible cuando el bloque la
    /// necesita o no se pudo escribir en la salida estándar; si la clave se
    /// creó o se rehízo, lo dice).
    Config {
        #[command(subcommand)]
        para: ParaConfig,
    },
}

/// Para qué aplicación es el bloque de `magi agentes config`.
#[derive(Debug, Clone, Subcommand, PartialEq, Eq)]
pub enum ParaConfig {
    /// Bloque para Claude Code: la orden «claude mcp add» (con ámbito de
    /// usuario) y los ajustes del sandbox para ~/.claude/settings.json.
    ///
    /// La orden lleva primero los «--env» (MAGI_AGENTE_NOMBRE y, en Linux,
    /// XDG_RUNTIME_DIR) y después «--scope user --transport stdio», el nombre
    /// «magi» y «-- magi mcp»; nunca la clave. Los ajustes activan el sandbox
    /// sin arrancar sin él ni reintentar fuera, y le niegan ~/.ssh, las
    /// carpetas de MAGI (con agentes.clave), el bus de sesión, las carpetas de
    /// control del llavero que existan y el agente SSH. En Linux no se abre
    /// ningún socket Unix: el agente usa MCP; y el bloque recomienda instalar
    /// el filtro seccomp del sandbox (@anthropic-ai/sandbox-runtime), que es el
    /// que bloquea los sockets Unix. En macOS se añade la puerta de los agentes
    /// a «allowUnixSockets» y la clave a «env», para que «magi agente» funcione
    /// dentro. Después de aplicarlo, reinicia Claude Code y pide al agente que
    /// ejecute «magi agente comprobar».
    Claude(ArgumentosConfig),
    /// Bloque «mcpServers» genérico para otros clientes MCP.
    ///
    /// Por la salida estándar sale solo el JSON (redirigible a un fichero), con
    /// el nombre del agente y sin la clave; los tres consejos de aislamiento
    /// (que el agente no lea ~/.ssh ni las carpetas de MAGI ni llegue al socket
    /// de siempre, y que lo compruebe con «magi agente comprobar») salen por la
    /// salida de errores.
    Generica(ArgumentosConfig),
}

/// Los argumentos de `magi agentes config claude|generica`.
#[derive(Debug, Clone, Args, PartialEq, Eq)]
pub struct ArgumentosConfig {
    /// Nombre del agente, para leer la barra y el registro (no da permisos):
    /// «claude» por defecto para Claude Code y «agente» para otro cliente. Se
    /// normaliza: minúsculas, cifras y guiones, 32 caracteres como mucho.
    #[arg(long, value_name = "NOMBRE")]
    pub nombre: Option<String>,
    /// Rehace la clave de agentes: la anterior deja de valer para todos los
    /// agentes. Pregunta antes, salvo con --si.
    #[arg(long)]
    pub rehacer: bool,
    /// No preguntar: con --rehacer, rehace la clave sin pedir confirmación.
    ///
    /// Sin esta opción la orden pregunta en el terminal; sin terminal no hace
    /// nada.
    #[arg(long, requires = "rehacer")]
    pub si: bool,
}

// ------------------------------------------------------------------ el modelo

/// La clave de agentes en `magi agentes`: su prefijo y cómo está su fichero.
/// Nunca lleva la clave ni su huella.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FilaClave {
    pub prefijo: Option<String>,
    pub ruta: String,
    /// `bien`, `falta`, `no_seguro` o `no_coincide`.
    pub fichero: &'static str,
    pub motivo: Option<String>,
    pub creada_en: Option<i64>,
    pub cambiada_en: Option<i64>,
}

/// Un destino de un modo, tal como se escribe en la vista (el texto) y como lo
/// lee un script (el tipo y el nombre por separado).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FilaDestino {
    /// `host`, `grupo`, `etiqueta` o `todos`.
    pub tipo: &'static str,
    /// `None` con `todos`.
    pub nombre: Option<String>,
}

/// Un modo vigente en `magi agentes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FilaModo {
    pub id: i64,
    pub modo: &'static str,
    pub destinos: Vec<FilaDestino>,
    pub caduca_en: Option<i64>,
    pub falta_seg: i64,
    /// `Some("no vale: empieza en el futuro")` si `creado_en` está más de un
    /// minuto en el futuro (Fase 18c); no se serializa si es `None`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub no_vale: Option<&'static str>,
}

/// Una vía libre abierta en `magi agentes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FilaLibre {
    pub modo_id: i64,
    pub host: String,
    pub hasta: i64,
    /// `abierta`, `suspendida` o `cerrando`.
    pub estado: &'static str,
    /// `pide_permiso` o `permitido`.
    pub sudo: &'static str,
}

/// Un agente conectado a la puerta en `magi agentes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FilaConectado {
    pub nombre: String,
    /// `mcp` o `cli`.
    pub cliente: &'static str,
    pub pid: Option<u32>,
    pub desde: i64,
    pub ultima_llamada: Option<i64>,
    pub peticiones_vivas: u32,
}

/// Una petición de agente en `magi agentes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FilaPeticion {
    pub id: u64,
    pub agente: String,
    pub host: String,
    pub herramienta: String,
    pub modo: String,
    /// `pendiente` o `en_curso`.
    pub estado: &'static str,
    pub resumen: String,
    pub creada_en: i64,
    pub caduca_en: i64,
    pub delibera: bool,
    /// `no`, `sin_clave` o `con_clave`.
    pub sudo: &'static str,
    pub libre: bool,
    pub sudo_libre: bool,
}

/// Un host con la contraseña de sudo retenida (Fase 18c).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FilaRetencion {
    pub host: String,
    pub motivo: String,
    pub desde: i64,
    pub ptrace: bool,
}

/// Todo lo que enseña `magi agentes`. Es también el objeto de `--json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Vista {
    pub clave: FilaClave,
    pub modos: Vec<FilaModo>,
    /// `None` si no se pudo preguntar al servidor (sale `null`).
    pub libres: Option<Vec<FilaLibre>>,
    /// Hosts con la contraseña de sudo retenida (Fase 18c); `None` si no se
    /// pudo preguntar al servidor.
    pub retenciones: Option<Vec<FilaRetencion>>,
    /// `None` si no se pudo preguntar al servidor (sale `null`).
    pub conectados: Option<Vec<FilaConectado>>,
    /// `None` si no se pudo preguntar al servidor (sale `null`).
    pub peticiones: Option<Vec<FilaPeticion>>,
    /// Por qué no hay datos del servidor, para la salida de texto. No se
    /// serializa.
    #[serde(skip)]
    pub motivo_sin_servidor: Option<String>,
}

/// Lo que se lee de `magi.db` (y de `agentes.clave`) para armar la vista.
#[derive(Debug, Clone)]
pub struct LecturaAlmacen {
    pub clave: Option<ClaveAgentes>,
    /// La ruta de `agentes.clave` y cómo está frente a `CLAVE_AGENTES`.
    pub ruta_clave: std::path::PathBuf,
    pub fichero: EstadoFichero,
    /// Los modos vigentes ahora.
    pub modos: Vec<ModoDado>,
    pub hosts: Vec<Host>,
    pub grupos: Vec<Grupo>,
}

/// Lo que dijo el servidor de sesiones a `magi agentes`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct DelServidor {
    /// Las que trajo la `Bienvenida`.
    pub peticiones: Vec<InfoPeticionAgente>,
    /// `AgentesConectados`, que va detrás de la `Bienvenida`; `None` si no
    /// llegó en el plazo.
    pub conectados: Option<Vec<InfoAgenteConectado>>,
    /// Las vías libres: el servidor manda `LibreAgentes` (si hay alguna) antes
    /// que `AgentesConectados`, detrás de la `Bienvenida`. `Some` con la lista
    /// que llegó (vacía si `AgentesConectados` llegó sin una delante); `None`
    /// si no se pudo saber (no llegó ninguna de las dos en el plazo).
    pub libres: Option<Vec<InfoLibreHost>>,
    /// Los hosts con la contraseña de sudo retenida (`RetencionesSudo`, Fase
    /// 18c); `None` si no llegó en el plazo.
    pub retenciones: Option<Vec<InfoRetencionSudo>>,
}

// -------------------------------------------------------------- lo puro

/// Un texto que llega de fuera (la base, el servidor), listo para pintar: sin
/// caracteres de control ni marcas que reordenan o esconden texto (cada uno se
/// cambia por U+FFFD, uno por uno para no descolocar columnas), el tabulador
/// como espacio y con tope. La lista de marcas es la única de la vista Agentes
/// (`app::agentes::es_marca_peligrosa`).
#[must_use]
pub fn limpio(texto: &str) -> String {
    texto
        .chars()
        .take(TOPE_TEXTO)
        .map(|caracter| match caracter {
            '\t' => ' ',
            caracter if caracter.is_control() || es_marca_peligrosa(caracter) => '\u{FFFD}',
            caracter => caracter,
        })
        .collect()
}

/// Los segundos Unix de una fecha ISO 8601 (la que guarda el almacén).
fn epoca(fecha: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(fecha)
        .ok()
        .map(|instante| instante.timestamp())
}

/// Cómo está el fichero de la clave, como lo escribe el JSON.
fn texto_de_fichero(estado: &EstadoFichero) -> (&'static str, Option<MotivoSinClave>) {
    match estado {
        EstadoFichero::Bien => ("bien", None),
        EstadoFichero::Falta => ("falta", None),
        EstadoFichero::NoSeguro(motivo) => ("no_seguro", Some(*motivo)),
        EstadoFichero::NoCoincide => ("no_coincide", None),
    }
}

/// Arma lo que enseña `magi agentes`.
///
/// `ahora` es la hora de este equipo en el formato de las fechas del almacén
/// (`fecha_ahora()`). `servidor` es lo que dijo el servidor, o `None` si no se
/// pudo preguntar, con su motivo en `motivo`. Solo salen los modos vigentes en
/// `ahora` (uno quitado o caducado no autoriza nada), y un `ahora` que no se
/// entiende no deja ninguno.
#[must_use]
pub fn armar(
    lectura: &LecturaAlmacen,
    servidor: Option<&DelServidor>,
    motivo: Option<&str>,
    ahora: &str,
) -> Vista {
    let ahora_epoca = epoca(ahora);
    let hosts: HashMap<i64, &str> = lectura
        .hosts
        .iter()
        .map(|host| (host.id, host.nombre.as_str()))
        .collect();
    let grupos: HashMap<i64, &str> = lectura
        .grupos
        .iter()
        .map(|grupo| (grupo.id, grupo.nombre.as_str()))
        .collect();

    let (fichero, motivo_fichero) = texto_de_fichero(&lectura.fichero);
    let clave = FilaClave {
        prefijo: lectura
            .clave
            .as_ref()
            .map(|clave| limpio(&clave.clave_prefijo)),
        ruta: limpio(&lectura.ruta_clave.display().to_string()),
        fichero,
        motivo: motivo_fichero.map(|motivo| motivo.texto().to_string()),
        creada_en: lectura.clave.as_ref().and_then(|c| epoca(&c.creada_en)),
        cambiada_en: lectura.clave.as_ref().and_then(|c| epoca(&c.cambiada_en)),
    };

    let mut modos: Vec<FilaModo> = match ahora_epoca {
        None => Vec::new(),
        Some(ahora_epoca) => lectura
            .modos
            .iter()
            .filter(|modo| modo.vigente(ahora) || modo.empieza_en_futuro(ahora))
            .map(|modo| {
                let caduca_en = epoca(&modo.caduca_en);
                let futuro = modo.empieza_en_futuro(ahora);
                FilaModo {
                    id: modo.id,
                    modo: modo.modo.como_texto(),
                    destinos: modo
                        .destinos
                        .iter()
                        .map(|destino| fila_de_destino(destino, &hosts, &grupos))
                        .collect(),
                    caduca_en,
                    falta_seg: if futuro {
                        0
                    } else {
                        caduca_en
                            .map_or(0, |caduca| caduca.saturating_sub(ahora_epoca))
                            .max(1)
                    },
                    no_vale: futuro.then_some("no vale: empieza en el futuro"),
                }
            })
            .collect(),
    };
    modos.sort_by_key(|fila| fila.id);

    Vista {
        clave,
        modos,
        libres: servidor.and_then(|servidor| {
            servidor
                .libres
                .as_ref()
                .map(|lista| lista.iter().take(TOPE_FILAS).map(fila_de_libre).collect())
        }),
        retenciones: servidor.and_then(|servidor| {
            servidor.retenciones.as_ref().map(|lista| {
                lista
                    .iter()
                    .take(TOPE_FILAS)
                    .map(fila_de_retencion)
                    .collect()
            })
        }),
        conectados: servidor.and_then(|servidor| {
            servidor.conectados.as_ref().map(|lista| {
                let mut filas: Vec<(u32, FilaConectado)> = lista
                    .iter()
                    .take(TOPE_FILAS)
                    .map(|info| (info.puerta_id, fila_de_conectado(info)))
                    .collect();
                filas.sort_by_key(|(id, fila)| (fila.desde, *id));
                filas.into_iter().map(|(_, fila)| fila).collect()
            })
        }),
        peticiones: servidor.map(|servidor| {
            servidor
                .peticiones
                .iter()
                .take(TOPE_FILAS)
                .map(fila_de_peticion)
                .collect()
        }),
        motivo_sin_servidor: motivo.map(limpio),
    }
}

fn fila_de_destino(
    destino: &DestinoModo,
    hosts: &HashMap<i64, &str>,
    grupos: &HashMap<i64, &str>,
) -> FilaDestino {
    match destino {
        DestinoModo::Host(id) => FilaDestino {
            tipo: "host",
            nombre: Some(
                hosts
                    .get(id)
                    .map_or_else(|| format!("#{id}"), |nombre| limpio(nombre)),
            ),
        },
        DestinoModo::Grupo(id) => FilaDestino {
            tipo: "grupo",
            nombre: Some(
                grupos
                    .get(id)
                    .map_or_else(|| format!("#{id}"), |nombre| limpio(nombre)),
            ),
        },
        DestinoModo::Etiqueta(etiqueta) => FilaDestino {
            tipo: "etiqueta",
            nombre: Some(limpio(etiqueta)),
        },
        DestinoModo::Todos => FilaDestino {
            tipo: "todos",
            nombre: None,
        },
    }
}

fn fila_de_libre(info: &InfoLibreHost) -> FilaLibre {
    FilaLibre {
        modo_id: info.modo_id,
        host: limpio(&info.host),
        hasta: info.hasta_epoca,
        estado: match info.estado {
            EstadoLibre::Abierta => "abierta",
            EstadoLibre::Suspendida => "suspendida",
            EstadoLibre::Cerrando => "cerrando",
        },
        sudo: match info.sudo {
            SudoLibre::PidePermiso => "pide_permiso",
            SudoLibre::Permitido => "permitido",
        },
    }
}

fn fila_de_retencion(info: &InfoRetencionSudo) -> FilaRetencion {
    FilaRetencion {
        host: limpio(&info.host),
        motivo: limpio(&info.motivo),
        desde: info.desde_epoca,
        ptrace: info.ptrace,
    }
}

fn fila_de_conectado(info: &InfoAgenteConectado) -> FilaConectado {
    FilaConectado {
        nombre: limpio(&info.nombre),
        cliente: match info.cliente {
            ClientePuerta::Mcp => "mcp",
            ClientePuerta::Cli => "cli",
        },
        pid: info.pid,
        desde: info.desde_epoca,
        ultima_llamada: info.ultima_llamada_epoca,
        peticiones_vivas: info.peticiones_vivas,
    }
}

fn fila_de_peticion(info: &InfoPeticionAgente) -> FilaPeticion {
    FilaPeticion {
        id: info.id,
        agente: limpio(&info.agente),
        host: limpio(&info.host),
        herramienta: limpio(&info.herramienta),
        modo: limpio(&info.modo),
        estado: match info.estado {
            EstadoPeticion::EnCurso => "en_curso",
            // Una lista de peticiones solo trae pendientes y en curso; lo
            // demás (un servidor distinto) se enseña como pendiente: es lo que
            // la persona tiene que mirar.
            _ => "pendiente",
        },
        resumen: limpio(&info.resumen),
        creada_en: info.creada_epoca,
        caduca_en: info.caduca_epoca,
        delibera: info.delibera,
        sudo: match info.sudo {
            NecesidadSudo::No => "no",
            NecesidadSudo::SinClave => "sin_clave",
            NecesidadSudo::ConClave => "con_clave",
        },
        libre: info.libre,
        sudo_libre: info.sudo_libre,
    }
}

/// La salida de `--json`: el objeto, con sangría y un salto de línea al final.
#[must_use]
pub fn json(vista: &Vista) -> String {
    let mut texto = serde_json::to_string_pretty(vista).unwrap_or_else(|_| "{}".to_string());
    texto.push('\n');
    texto
}

fn plural(cantidad: usize, singular: &str, plural: &str) -> String {
    format!(
        "{cantidad} {}",
        if cantidad == 1 { singular } else { plural }
    )
}

/// Lo que falta para una hora: «7 h 59 min», «3 d 2 h», «12 min».
fn duracion(segundos: i64) -> String {
    match segundos {
        ..=59 => "menos de 1 min".to_string(),
        60..=3599 => format!("{} min", segundos / 60),
        3600..=86_399 => {
            let (horas, minutos) = (segundos / 3600, (segundos % 3600) / 60);
            if minutos == 0 {
                format!("{horas} h")
            } else {
                format!("{horas} h {minutos} min")
            }
        }
        _ => {
            let (dias, horas) = (segundos / 86_400, (segundos % 86_400) / 3600);
            if horas == 0 {
                format!("{dias} d")
            } else {
                format!("{dias} d {horas} h")
            }
        }
    }
}

/// «2026-12-01 10:15» para una hora Unix, en UTC («Z»): la hora de la pared del
/// equipo cambiaría con la zona y haría la salida distinta según dónde se
/// ejecuta; con el instante basta para reconocerla.
fn fecha_corta(segundos: Option<i64>) -> String {
    segundos
        .and_then(|segundos| chrono::DateTime::from_timestamp(segundos, 0))
        .map_or_else(
            || "—".to_string(),
            |instante| instante.format("%Y-%m-%d %H:%M").to_string(),
        )
}

/// Cómo se escribe un destino en la tabla: «web-01», «grupo produccion»,
/// «etiq. staging» o «todos los hosts».
fn destino_en_texto(destino: &FilaDestino) -> String {
    let nombre = destino.nombre.clone().unwrap_or_default();
    match destino.tipo {
        "grupo" => format!("grupo {nombre}"),
        "etiqueta" => format!("etiq. {nombre}"),
        "todos" => "todos los hosts".to_string(),
        _ => nombre,
    }
}

/// Cómo se dice un modo a la persona: «mirar», «con aprobación» o «libre».
fn modo_en_texto(modo: &str) -> String {
    ModoAgente::desde_texto(modo)
        .map_or_else(|| modo.to_string(), |modo| modo.para_persona().to_string())
}

/// Recorta un texto a `ancho` caracteres, con puntos suspensivos.
fn recortar(texto: &str, ancho: usize) -> String {
    if texto.chars().count() <= ancho {
        return texto.to_string();
    }
    let corte: String = texto.chars().take(ancho.saturating_sub(1)).collect();
    format!("{corte}…")
}

/// Una tabla de texto: la cabecera y las filas, con cada columna del ancho de
/// su celda más larga y la última sin relleno.
fn tabla(cabecera: &[&str], filas: &[Vec<String>]) -> String {
    let mut anchos: Vec<usize> = cabecera
        .iter()
        .map(|titulo| titulo.chars().count())
        .collect();
    for fila in filas {
        for (ancho, celda) in anchos.iter_mut().zip(fila) {
            *ancho = (*ancho).max(celda.chars().count());
        }
    }
    let linea = |celdas: &[String]| {
        let mut linea = String::new();
        let ultima = celdas.len().saturating_sub(1);
        for (indice, celda) in celdas.iter().enumerate() {
            if indice == ultima {
                linea.push_str(celda);
            } else {
                linea.push_str(&format!("{celda:<ancho$}  ", ancho = anchos[indice]));
            }
        }
        linea.truncate(linea.trim_end().len());
        linea.push('\n');
        linea
    };
    let mut texto = linea(
        &cabecera
            .iter()
            .map(|t| (*t).to_string())
            .collect::<Vec<_>>(),
    );
    for fila in filas {
        texto.push_str(&linea(fila));
    }
    texto
}

/// La línea de la clave en la salida de texto, y su aviso si el fichero no
/// está bien.
fn texto_de_clave(clave: &FilaClave) -> String {
    let Some(prefijo) = &clave.prefijo else {
        return "Clave: sin clave de agentes\n  créala con «magi agentes config claude» o en la \
                vista Agentes (F11, c)\n"
            .to_string();
    };
    let mut texto = format!(
        "Clave: {prefijo}… (la de todos tus agentes, desde {}) · {}\n",
        fecha_corta(clave.cambiada_en),
        clave.ruta
    );
    let aviso = match clave.fichero {
        "bien" => None,
        "falta" => Some("agentes.clave no existe".to_string()),
        "no_coincide" => Some("agentes.clave no es la clave de MAGI".to_string()),
        _ => Some(
            clave
                .motivo
                .clone()
                .unwrap_or_else(|| "agentes.clave no es seguro".to_string()),
        ),
    };
    if let Some(aviso) = aviso {
        texto.push_str(&format!(
            "  {aviso}: «magi mcp» no podrá leerla; rehazla con «magi agentes config claude \
             --rehacer» o con R en la vista Agentes\n"
        ));
    }
    texto
}

/// La salida de texto de `magi agentes`: cinco bloques (clave, modos vigentes,
/// vías libres, conectados y peticiones), sin colores ni secuencias de escape.
/// `ahora` es la hora de este equipo en segundos Unix, para decir cuánto falta.
#[must_use]
pub fn texto(vista: &Vista, ahora: i64) -> String {
    let mut salida = texto_de_clave(&vista.clave);
    let sin_servidor = vista
        .motivo_sin_servidor
        .clone()
        .unwrap_or_else(|| SIN_SERVIDOR.to_string());

    // Modos vigentes.
    salida.push('\n');
    salida.push_str(&format!("Modos vigentes: {}\n", vista.modos.len()));
    if vista.modos.is_empty() {
        salida.push_str("  sin modos vigentes: da uno desde la TUI (F11, m)\n");
    } else {
        let filas: Vec<Vec<String>> = vista
            .modos
            .iter()
            .map(|fila| {
                vec![
                    fila.id.to_string(),
                    modo_en_texto(fila.modo),
                    match fila.no_vale {
                        Some(motivo) => motivo.to_string(),
                        None => format!("en {}", duracion(fila.falta_seg)),
                    },
                    if fila.destinos.is_empty() {
                        "sin destinos".to_string()
                    } else {
                        fila.destinos
                            .iter()
                            .map(destino_en_texto)
                            .collect::<Vec<_>>()
                            .join(", ")
                    },
                ]
            })
            .collect();
        salida.push_str(&tabla(&["ID", "MODO", "CADUCA", "DESTINOS"], &filas));
    }

    // Vías libres.
    salida.push('\n');
    match &vista.libres {
        None => salida.push_str("Vías libres: sin comprobar\n"),
        Some(libres) if libres.is_empty() => {
            salida.push_str("Vías libres: 0\n  sin vías libres abiertas\n");
        }
        Some(libres) => {
            salida.push_str(&format!("Vías libres: {}\n", libres.len()));
            let filas: Vec<Vec<String>> = libres
                .iter()
                .map(|fila| {
                    vec![
                        fila.host.clone(),
                        format!("en {}", duracion(fila.hasta.saturating_sub(ahora))),
                        fila.estado.to_string(),
                        match fila.sudo {
                            "permitido" => "permitido hasta el final",
                            _ => "pide permiso",
                        }
                        .to_string(),
                    ]
                })
                .collect();
            salida.push_str(&tabla(&["HOST", "ACABA", "ESTADO", "SUDO"], &filas));
        }
    }

    // Sudo retenido (Fase 18c).
    salida.push('\n');
    match &vista.retenciones {
        None => salida.push_str("Sudo retenido: sin comprobar\n"),
        Some(retenciones) if retenciones.is_empty() => {
            salida.push_str("Sudo retenido: 0\n  ningún host con sudo retenido\n");
        }
        Some(retenciones) => {
            salida.push_str(&format!("Sudo retenido: {}\n", retenciones.len()));
            let filas: Vec<Vec<String>> = retenciones
                .iter()
                .map(|fila| {
                    vec![
                        fila.host.clone(),
                        format!("desde {}", fecha_corta(Some(fila.desde))),
                        format!(
                            "{} ({})",
                            crate::agentes::peticiones::motivo_retencion_corto(&fila.motivo),
                            fila.motivo
                        ),
                        if fila.ptrace {
                            "ptrace abierto".to_string()
                        } else {
                            "—".to_string()
                        },
                    ]
                })
                .collect();
            salida.push_str(&tabla(&["HOST", "DESDE", "MOTIVO", "PTRACE"], &filas));
        }
    }

    // Conectados.
    salida.push('\n');
    match &vista.conectados {
        None => salida.push_str("Conectados: sin comprobar\n"),
        Some(conectados) if conectados.is_empty() => {
            salida.push_str("Conectados: 0\n  ningún agente conectado ahora\n");
        }
        Some(conectados) => {
            salida.push_str(&format!("Conectados: {}\n", conectados.len()));
            let filas: Vec<Vec<String>> = conectados
                .iter()
                .map(|fila| {
                    vec![
                        fila.nombre.clone(),
                        fila.cliente.to_string(),
                        fila.pid
                            .map_or_else(|| "—".to_string(), |pid| pid.to_string()),
                        fecha_corta(Some(fila.desde)),
                        fecha_corta(fila.ultima_llamada),
                        fila.peticiones_vivas.to_string(),
                    ]
                })
                .collect();
            salida.push_str(&tabla(
                &["AGENTE", "CLIENTE", "PID", "DESDE", "ÚLTIMA", "VIVAS"],
                &filas,
            ));
        }
    }

    // Peticiones.
    salida.push('\n');
    match &vista.peticiones {
        None => {
            salida.push_str("Peticiones: sin comprobar\n");
            salida.push_str(&format!("  {sin_servidor}\n"));
        }
        Some(peticiones) => {
            let pendientes = peticiones
                .iter()
                .filter(|fila| fila.estado == "pendiente")
                .count();
            salida.push_str(&format!(
                "Peticiones: {} ({}, {} en curso)\n",
                peticiones.len(),
                plural(pendientes, "pendiente", "pendientes"),
                peticiones.len() - pendientes,
            ));
            if peticiones.is_empty() {
                salida.push_str("  sin peticiones: lo que pidan los agentes sale aquí\n");
            } else {
                let filas: Vec<Vec<String>> = peticiones
                    .iter()
                    .map(|fila| {
                        let mut notas = Vec::new();
                        if fila.libre {
                            notas.push("libre");
                        }
                        if fila.delibera {
                            notas.push("deliberación");
                        }
                        match fila.sudo {
                            "sin_clave" => notas.push("sudo"),
                            "con_clave" => notas.push("sudo con clave"),
                            _ => {}
                        }
                        if fila.sudo_libre {
                            notas.push("permiso de sudo");
                        }
                        vec![
                            fila.id.to_string(),
                            if fila.estado == "en_curso" {
                                "en curso"
                            } else {
                                "pendiente"
                            }
                            .to_string(),
                            fila.agente.clone(),
                            fila.host.clone(),
                            fila.herramienta.clone(),
                            modo_en_texto(&fila.modo),
                            if fila.estado == "pendiente" {
                                format!("en {}", duracion(fila.caduca_en.saturating_sub(ahora)))
                            } else {
                                "—".to_string()
                            },
                            notas.join(" + "),
                            recortar(&fila.resumen, ANCHO_RESUMEN),
                        ]
                    })
                    .collect();
                salida.push_str(&tabla(
                    &[
                        "ID",
                        "ESTADO",
                        "AGENTE",
                        "HOST",
                        "HERRAMIENTA",
                        "MODO",
                        "CADUCA",
                        "NOTAS",
                        "RESUMEN",
                    ],
                    &filas,
                ));
            }
        }
    }
    salida
}

// ------------------------------------------------------------- el servidor

/// Qué dijo el servidor de sesiones a una pregunta de esta orden.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Contestacion<T> {
    /// Contestó.
    Hecho(T),
    /// No hay servidor arrancado (no es un error).
    SinServidor,
    /// Hay servidor y no se pudo hablar con él (otra versión, sin respuesta en
    /// el plazo, se cerró...). El texto dice qué pasó y qué hacer.
    NoContesta(String),
}

/// Lo que cortó el servidor: pendientes, en curso y vías libres.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CorteServidor {
    pub pendientes: u32,
    pub en_curso: u32,
    pub libres: u32,
}

/// Lo que pasó al cortar en el servidor.
pub type ResultadoCorte = Contestacion<CorteServidor>;

/// Una conexión ya saludada con el servidor, con la lista de peticiones que
/// trajo la `Bienvenida`.
struct Conexion {
    lector: FramedRead<OwnedReadHalf, LinesCodec>,
    escritura: OwnedWriteHalf,
    peticiones: Vec<InfoPeticionAgente>,
}

/// Qué hacer cuando el servidor habla otra versión de protocolo. A uno
/// anterior se le puede parar a mano; uno más nuevo no se toca desde este
/// binario.
fn texto_de_version(version: u64, pid: Option<u64>) -> String {
    let pid = pid.map(|pid| format!(" (pid {pid})")).unwrap_or_default();
    let nuestra = VERSION_PROTOCOLO;
    if version > u64::from(nuestra) {
        format!(
            "el servidor{pid} habla la versión de protocolo {version}, más nueva que la {nuestra} de este MAGI: actualiza MAGI"
        )
    } else {
        format!(
            "el servidor{pid} habla la versión de protocolo {version} y este MAGI la {nuestra}: ciérralo con «magi servidor parar» y vuelve a abrir"
        )
    }
}

async fn escribir(escritura: &mut OwnedWriteHalf, mensaje: &MensajeCliente) -> Result<(), String> {
    let linea = protocolo::codificar(mensaje).map_err(|error| error.to_string())?;
    escritura
        .write_all(linea.as_bytes())
        .await
        .map_err(|error| error.to_string())?;
    escritura
        .write_all(b"\n")
        .await
        .map_err(|error| error.to_string())?;
    escritura.flush().await.map_err(|error| error.to_string())
}

fn texto_de_plazo() -> String {
    format!("el servidor no contestó en {} s", PLAZO_SERVIDOR.as_secs())
}

/// Conecta con el servidor de siempre SIN arrancarlo, lo saluda y espera su
/// `Bienvenida`. Todo con el plazo `fin`. Nunca por la puerta de los agentes.
async fn conectar(rutas: &Rutas, fin: Instant) -> Contestacion<Conexion> {
    let ruta = crate::servidor::ruta_socket(rutas);
    let flujo = match tokio::time::timeout_at(fin, UnixStream::connect(&ruta)).await {
        Ok(Ok(flujo)) => flujo,
        // Sin socket, o un socket que nadie atiende: no hay servidor.
        Ok(Err(error))
            if matches!(
                error.kind(),
                std::io::ErrorKind::NotFound | std::io::ErrorKind::ConnectionRefused
            ) =>
        {
            return Contestacion::SinServidor;
        }
        Ok(Err(error)) => {
            return Contestacion::NoContesta(format!(
                "no se pudo conectar con el servidor de sesiones: {error}"
            ));
        }
        Err(_) => return Contestacion::NoContesta(texto_de_plazo()),
    };
    let (lectura, mut escritura) = flujo.into_split();
    let mut lector = FramedRead::new(lectura, protocolo::codec());
    let saludo = MensajeCliente::Hola {
        version: VERSION_PROTOCOLO,
        pid: std::process::id(),
        interactiva: false,
    };
    match tokio::time::timeout_at(fin, escribir(&mut escritura, &saludo)).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            return Contestacion::NoContesta(format!("no se pudo saludar al servidor: {error}"));
        }
        Err(_) => return Contestacion::NoContesta(texto_de_plazo()),
    }
    let linea = match tokio::time::timeout_at(fin, lector.next()).await {
        Ok(Some(Ok(linea))) => linea,
        Ok(Some(Err(error))) => {
            return Contestacion::NoContesta(format!(
                "respuesta no válida del servidor: {}",
                limpio(&error.to_string())
            ));
        }
        Ok(None) => {
            return Contestacion::NoContesta(
                "el servidor cerró la conexión en el saludo".to_string(),
            );
        }
        Err(_) => return Contestacion::NoContesta(texto_de_plazo()),
    };
    // La primera respuesta se lee como JSON genérico: un rechazo de cualquier
    // versión, pasada o futura, se entiende sin conocer su forma exacta.
    let valor: serde_json::Value = match serde_json::from_str(&linea) {
        Ok(valor) => valor,
        Err(error) => {
            return Contestacion::NoContesta(format!(
                "respuesta no válida del servidor: {}",
                limpio(&error.to_string())
            ));
        }
    };
    match valor.get("tipo").and_then(serde_json::Value::as_str) {
        Some("Bienvenida") => match serde_json::from_value::<MensajeServidor>(valor) {
            Ok(MensajeServidor::Bienvenida {
                peticiones_agente, ..
            }) => Contestacion::Hecho(Conexion {
                lector,
                escritura,
                peticiones: peticiones_agente,
            }),
            Ok(_) | Err(_) => {
                Contestacion::NoContesta("la bienvenida del servidor no es válida".to_string())
            }
        },
        Some("VersionIncompatible") => {
            let version = valor
                .get("version")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0);
            let pid = valor.get("pid").and_then(serde_json::Value::as_u64);
            Contestacion::NoContesta(texto_de_version(version, pid))
        }
        _ => Contestacion::NoContesta("respuesta inesperada al saludo del servidor".to_string()),
    }
}

/// Cierra la conexión sin esperar: un servidor que no atiende no retiene esta
/// orden.
async fn cerrar(mut conexion: Conexion) {
    let _ = tokio::time::timeout(Duration::from_secs(1), conexion.escritura.shutdown()).await;
}

/// Lo que el servidor sabe de los agentes, sin arrancarlo: las peticiones de
/// la `Bienvenida`, las vías libres de `LibreAgentes` (que el servidor manda,
/// si hay alguna, antes que los conectados) y los conectados de
/// `AgentesConectados`, que va justo detrás (lo demás que llegue entre medias
/// se salta). Si `AgentesConectados` no llega en el plazo, los conectados (y
/// las vías libres, si tampoco llegó su lista) quedan sin comprobar, pero las
/// peticiones valen.
pub async fn consultar(rutas: &Rutas) -> Contestacion<DelServidor> {
    let fin = Instant::now() + PLAZO_SERVIDOR;
    let mut conexion = match conectar(rutas, fin).await {
        Contestacion::Hecho(conexion) => conexion,
        Contestacion::SinServidor => return Contestacion::SinServidor,
        Contestacion::NoContesta(motivo) => return Contestacion::NoContesta(motivo),
    };
    let mut del_servidor = DelServidor {
        peticiones: std::mem::take(&mut conexion.peticiones),
        conectados: None,
        libres: None,
        retenciones: None,
    };
    while let Ok(Some(Ok(linea))) = tokio::time::timeout_at(fin, conexion.lector.next()).await {
        match protocolo::decodificar::<MensajeServidor>(&linea) {
            Ok(MensajeServidor::AgentesConectados { lista }) => {
                del_servidor.conectados = Some(lista);
                // Sin `LibreAgentes` ni `RetencionesSudo` delante, no hay
                // ninguna vía libre ni retención.
                del_servidor.libres.get_or_insert_with(Vec::new);
                del_servidor.retenciones.get_or_insert_with(Vec::new);
                break;
            }
            Ok(MensajeServidor::LibreAgentes { lista }) => del_servidor.libres = Some(lista),
            Ok(MensajeServidor::RetencionesSudo { lista }) => {
                del_servidor.retenciones = Some(lista)
            }
            _ => {}
        }
    }
    cerrar(conexion).await;
    Contestacion::Hecho(del_servidor)
}

/// Manda `CortarAgentes` al servidor, sin arrancarlo, y espera
/// `AgentesCortados`: cuántas pendientes, cuántas en curso y cuántas vías
/// libres cortó. Después avisa de que los modos cambiaron (`ModosCambiados`).
pub async fn cortar_en_servidor(rutas: &Rutas) -> ResultadoCorte {
    let fin = Instant::now() + PLAZO_SERVIDOR;
    let mut conexion = match conectar(rutas, fin).await {
        Contestacion::Hecho(conexion) => conexion,
        Contestacion::SinServidor => return Contestacion::SinServidor,
        Contestacion::NoContesta(motivo) => return Contestacion::NoContesta(motivo),
    };
    let orden = MensajeCliente::CortarAgentes {
        peticion_id: PETICION_CORTE,
    };
    match tokio::time::timeout_at(fin, escribir(&mut conexion.escritura, &orden)).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) => {
            return Contestacion::NoContesta(format!(
                "no se pudo pedir el corte al servidor: {}",
                limpio(&error)
            ));
        }
        Err(_) => return Contestacion::NoContesta(texto_de_plazo()),
    }
    let resultado = loop {
        match tokio::time::timeout_at(fin, conexion.lector.next()).await {
            Ok(Some(Ok(linea))) => {
                // Lo que no se entiende (una difusión de otra cosa) no es el
                // corte: se salta, y el plazo manda.
                match protocolo::decodificar::<MensajeServidor>(&linea) {
                    Ok(MensajeServidor::AgentesCortados {
                        peticion_id,
                        pendientes,
                        en_curso,
                        libres,
                    }) if peticion_id == PETICION_CORTE => {
                        break Contestacion::Hecho(CorteServidor {
                            pendientes,
                            en_curso,
                            libres,
                        });
                    }
                    Ok(MensajeServidor::Error {
                        mensaje,
                        peticion_id,
                    }) if peticion_id.is_none_or(|id| id == PETICION_CORTE) => {
                        break Contestacion::NoContesta(limpio(&mensaje));
                    }
                    _ => {}
                }
            }
            Ok(Some(Err(error))) => {
                break Contestacion::NoContesta(format!(
                    "respuesta no válida del servidor: {}",
                    limpio(&error.to_string())
                ));
            }
            Ok(None) => {
                break Contestacion::NoContesta(
                    "el servidor cerró la conexión sin contestar: si se apagó, lo pendiente y lo que corría se cortó con él"
                        .to_string(),
                );
            }
            Err(_) => {
                break Contestacion::NoContesta(format!(
                    "{}: no se sabe si se cortó lo pendiente y lo que corre",
                    texto_de_plazo()
                ));
            }
        }
    };
    if matches!(resultado, Contestacion::Hecho(_)) {
        // Como la vista con X: el servidor relee los modos (y, con la vía
        // libre, cierra lo que quede). No tiene respuesta; si no sale, el
        // servidor los relee igual en su siguiente petición.
        let _ = tokio::time::timeout_at(
            fin,
            escribir(&mut conexion.escritura, &MensajeCliente::ModosCambiados),
        )
        .await;
    }
    cerrar(conexion).await;
    resultado
}

// ----------------------------------------------------------------- el corte

/// Lo que se quitó en `magi.db`: cuántos modos (y cuántos libres), o por qué no
/// se pudo.
pub type ModosQuitados = Result<CorteModos, String>;

/// «2 modos (1 vía libre)», o «2 modos» sin vías libres.
fn texto_de_modos(corte: &CorteModos) -> String {
    let modos = plural(corte.modos, "modo", "modos");
    if corte.libres == 0 {
        modos
    } else {
        format!(
            "{modos} ({})",
            plural(corte.libres, "vía libre", "vías libres")
        )
    }
}

/// La línea de lo que se cortó, para la salida estándar: «Cortado: 2 modos (1
/// vía libre), 1 pendiente, 1 en curso». «(1 vía libre)» cuenta los modos
/// libres quitados (cuyas vías cierra el servidor, cada una con su resumen).
/// Sin servidor o sin respuesta, solo lo que se quitó (el motivo va a la
/// salida de errores).
///
/// Si **no se pudieron quitar los modos**, la línea empieza por «NO se quitaron
/// los modos: <motivo>», como dice la vista con `X`: quien solo mira la salida
/// estándar (o redirige la de errores) no debe creer que el freno de
/// emergencia funcionó cuando los modos siguen vigentes. Lo que sí se cortó en
/// el servidor va aparte, detrás.
#[must_use]
pub fn texto_del_corte(quitados: &ModosQuitados, servidor: &ResultadoCorte) -> String {
    match quitados {
        Ok(corte) => {
            let modos = texto_de_modos(corte);
            match servidor {
                Contestacion::Hecho(cortado) => format!(
                    "Cortado: {modos}, {}, {} en curso",
                    plural(cortado.pendientes as usize, "pendiente", "pendientes"),
                    cortado.en_curso
                ),
                Contestacion::SinServidor | Contestacion::NoContesta(_) => {
                    format!("Cortado: {modos}")
                }
            }
        }
        Err(motivo) => {
            let primera = format!("NO se quitaron los modos: {}", limpio(motivo));
            match servidor {
                // Las vías libres que cerró el servidor se dicen aquí: los
                // modos no se pudieron contar.
                Contestacion::Hecho(cortado) => format!(
                    "{primera} · cortado en el servidor: {}, {} en curso{}",
                    plural(cortado.pendientes as usize, "pendiente", "pendientes"),
                    cortado.en_curso,
                    if cortado.libres == 0 {
                        String::new()
                    } else {
                        format!(
                            ", {}",
                            plural(cortado.libres as usize, "vía libre", "vías libres")
                        )
                    }
                ),
                Contestacion::SinServidor | Contestacion::NoContesta(_) => primera,
            }
        }
    }
}

/// Lo que se avisa en la salida de errores de un corte que no fue completo:
/// los modos que no se pudieron quitar y lo que el servidor no contestó.
#[must_use]
pub fn avisos_del_corte(quitados: &ModosQuitados, servidor: &ResultadoCorte) -> Vec<String> {
    let mut avisos = Vec::new();
    if let Err(motivo) = quitados {
        avisos.push(format!("no se pudieron quitar los modos: {motivo}"));
    }
    match servidor {
        Contestacion::Hecho(_) => {}
        Contestacion::SinServidor => avisos.push(
            "el servidor no está arrancado: no hay peticiones pendientes, órdenes en curso ni vías libres que cortar."
                .to_string(),
        ),
        Contestacion::NoContesta(motivo) => avisos.push(format!(
            "no se pudo cortar en el servidor: {motivo}. Los modos quitados ya no valen para ninguna petición nueva; para cortar lo que corre, ciérralo con «magi servidor parar»."
        )),
    }
    avisos
}

/// La fila de REGISTRO `agentes_cortados` y su resultado: lo mismo que anota
/// la vista con `X`, con el recuento de modos quitados (y vías libres), de
/// pendientes, de en curso y de las vías libres que cerró el servidor. Se
/// anota con el efecto ya producido.
#[must_use]
pub fn detalle_del_registro(
    quitados: &ModosQuitados,
    servidor: &ResultadoCorte,
) -> (String, ResultadoRegistro) {
    let modos = match quitados {
        Ok(corte) => format!(
            "{} {}",
            texto_de_modos(corte),
            if corte.modos == 1 {
                "quitado"
            } else {
                "quitados"
            }
        ),
        Err(motivo) => format!("no se pudieron quitar los modos: {}", limpio(motivo)),
    };
    let (parte_servidor, resultado) = match servidor {
        // Con las vías libres que cerró el servidor, como `X` en la vista.
        Contestacion::Hecho(cortado) => (
            format!(
                "{} pendientes y {} en curso cortadas{}",
                cortado.pendientes,
                cortado.en_curso,
                crate::app::agentes::texto_de_libres_cerradas(cortado.libres)
            ),
            ResultadoRegistro::Ok,
        ),
        Contestacion::SinServidor => (
            "sin conexión con el servidor".to_string(),
            ResultadoRegistro::Ok,
        ),
        Contestacion::NoContesta(motivo) => (
            format!(
                "el servidor no pudo cortar lo pendiente: {}",
                recortar(&limpio(motivo), 200)
            ),
            ResultadoRegistro::Error,
        ),
    };
    let resultado = if quitados.is_err() {
        ResultadoRegistro::Error
    } else {
        resultado
    };
    (format!("{modos} · {parte_servidor}"), resultado)
}

/// El detalle de la fila `modo_agentes_quitado` de cada modo que quitó un
/// corte, en el orden del corte: «<modo> · <destinos> · corte», el mismo que
/// anota `x` en la vista (con «usuario»), con los nombres del inventario de
/// ahora.
#[must_use]
pub fn detalles_de_modos_cortados(
    corte: &CorteModos,
    hosts: &[Host],
    grupos: &[Grupo],
) -> Vec<String> {
    corte
        .quitados
        .iter()
        .map(|modo| {
            crate::app::agentes::texto_de_modo_quitado(
                modo,
                hosts,
                grupos,
                crate::almacen::agentes::QUITADO_POR_CORTE,
            )
        })
        .collect()
}

/// Anota un `modo_agentes_quitado` por cada modo que quitó el corte. Si el
/// inventario no se puede leer, los destinos salen por su id; si una fila no
/// se puede anotar, se dice una vez y se sigue con las demás: el corte ya está
/// hecho.
fn anotar_modos_cortados(almacen: &crate::almacen::Almacen, corte: &CorteModos) {
    if corte.quitados.is_empty() {
        return;
    }
    let hosts = almacen.listar_hosts().unwrap_or_default();
    let grupos = almacen.listar_grupos().unwrap_or_default();
    let mut fallidas = 0usize;
    let mut primer_fallo = None;
    for detalle in detalles_de_modos_cortados(corte, &hosts, &grupos) {
        if let Err(error) = registro::anotar(
            almacen.conexion(),
            registro::MODO_AGENTES_QUITADO,
            None,
            None,
            &detalle,
            ResultadoRegistro::Ok,
        ) {
            fallidas += 1;
            primer_fallo.get_or_insert_with(|| format!("{error:#}"));
        }
    }
    if let Some(error) = primer_fallo {
        eprintln!(
            "no se pudieron anotar en el registro {fallidas} de los {} modos quitados: {error}",
            corte.quitados.len()
        );
    }
}

// ----------------------------------------------------------------- las órdenes

/// Lee de `magi.db` (y del fichero de la clave) lo que enseña `magi agentes`,
/// sin escribir nada.
pub fn leer_almacen(rutas: &Rutas) -> anyhow::Result<LecturaAlmacen> {
    let almacen = crate::almacen::abrir(&rutas.base_datos())?;
    let clave = almacen.clave_agentes()?;
    let modos = almacen.modos_vigentes_agentes()?;
    let hosts = almacen.listar_hosts()?;
    let grupos = almacen.listar_grupos()?;
    almacen.cerrar()?;
    let ruta_clave = clave::ruta(rutas);
    let fichero = clave::estado(clave.as_ref(), &ruta_clave);
    Ok(LecturaAlmacen {
        clave,
        ruta_clave,
        fichero,
        modos,
        hosts,
        grupos,
    })
}

/// Escribe en la salida estándar sin entrar en pánico si el otro extremo del
/// tubo se cierra (`magi agentes | head`).
fn imprimir(texto: &str) {
    let mut salida = std::io::stdout().lock();
    let _ = salida.write_all(texto.as_bytes());
    let _ = salida.flush();
}

/// Ejecuta `magi agentes [cortar|config …] [--json]` y devuelve su código de
/// salida.
pub async fn ejecutar(
    rutas: &Rutas,
    orden: Option<OrdenAgentes>,
    json_pedido: bool,
) -> anyhow::Result<i32> {
    match orden {
        None => listar(rutas, json_pedido).await,
        Some(OrdenAgentes::Cortar) => Ok(cortar(rutas).await),
        // Sin red: solo la base de datos, el fichero de la clave y el
        // terminal. Lo que espera a la persona (la respuesta) bloquea este
        // hilo, y no hay nada más que atender.
        Some(OrdenAgentes::Config { para }) => Ok(escribir_config(rutas, &para)),
    }
}

/// `magi agentes [--json]`.
async fn listar(rutas: &Rutas, json_pedido: bool) -> anyhow::Result<i32> {
    let lectura = leer_almacen(rutas)?;
    let (servidor, motivo, codigo) = match consultar(rutas).await {
        Contestacion::Hecho(del_servidor) => (Some(del_servidor), None, 0),
        Contestacion::SinServidor => (None, Some(SIN_SERVIDOR.to_string()), 0),
        Contestacion::NoContesta(motivo) => {
            eprintln!("{}", limpio(&motivo));
            (None, Some(motivo), 1)
        }
    };
    let ahora = crate::modelo::fecha_ahora();
    let vista = armar(&lectura, servidor.as_ref(), motivo.as_deref(), &ahora);
    if json_pedido {
        imprimir(&json(&vista));
    } else {
        let mut vista = vista;
        vista.clave.ruta = crate::diagnostico::ruta_legible(&lectura.ruta_clave, &rutas.hogar);
        imprimir(&texto(&vista, epoca(&ahora).unwrap_or_default()));
    }
    Ok(codigo)
}

/// `magi agentes cortar`: el freno de emergencia, sin confirmación. Se intenta
/// todo aunque algo falle: si no se pueden quitar los modos, se corta en el
/// servidor igualmente (y viceversa).
async fn cortar(rutas: &Rutas) -> i32 {
    // (a) Los modos primero: desde aquí, ninguna petición nueva (o por
    // aprobar) vale, y lo que corre se corta justo después.
    let almacen = crate::almacen::abrir(&rutas.base_datos());
    let quitados: ModosQuitados = match &almacen {
        Ok(almacen) => almacen
            .cortar_modos_agentes()
            .map_err(|error| limpio(&error.to_string())),
        Err(error) => Err(limpio(&format!("{error:#}"))),
    };
    // (b) Lo pendiente, lo que corre y las vías libres, en el servidor si lo
    // hay.
    let servidor = cortar_en_servidor(rutas).await;

    imprimir(&format!("{}\n", texto_del_corte(&quitados, &servidor)));
    for aviso in avisos_del_corte(&quitados, &servidor) {
        eprintln!("{aviso}");
    }

    // (c) REGISTRO, con el efecto ya producido. Si no se pudieron quitar los
    // modos y el servidor no cortó nada, no hubo efecto que anotar.
    let hubo_efecto = quitados.is_ok()
        || matches!(
            &servidor,
            Contestacion::Hecho(c) if c.pendientes > 0 || c.en_curso > 0 || c.libres > 0
        );
    if let (Ok(almacen), true) = (almacen, hubo_efecto) {
        // Primero qué modos se quitaron (lo primero que se hizo), cada uno con
        // sus destinos, como `x` en la vista y con el motivo «corte».
        if let Ok(corte) = &quitados {
            anotar_modos_cortados(&almacen, corte);
        }
        let (detalle, resultado) = detalle_del_registro(&quitados, &servidor);
        if let Err(error) = registro::anotar(
            almacen.conexion(),
            registro::AGENTES_CORTADOS,
            None,
            None,
            &detalle,
            resultado,
        ) {
            eprintln!("no se pudo anotar el corte en el registro: {error:#}");
        }
        // El punto de control del WAL es un lujo: no retrasa ni estropea el
        // corte si la base está ocupada.
        let _ = almacen.cerrar();
    }
    i32::from(quitados.is_err())
}

// ----------------------------------------------------------------- la config

/// ¿Es una respuesta afirmativa a «¿Seguir? [s/N]»? Solo «s», «si» y «sí», sin
/// importar mayúsculas ni espacios alrededor. Cualquier otra cosa, incluida la
/// línea vacía (la «N» mayúscula del aviso), es que no.
fn es_afirmativa(respuesta: &str) -> bool {
    matches!(respuesta.trim().to_lowercase().as_str(), "s" | "si" | "sí")
}

/// La salida estándar como un `File` sobre un duplicado de su descriptor, y
/// solo si se puede escribir en ella. La `Stdout` de Rust da por buena (en
/// silencio) cualquier escritura que falle con «descriptor no válido»: una
/// salida abierta solo para leer (`1<&0`) se tragaría el bloque sin ningún
/// error. Con el `File` el fallo es real, y mirar el modo de acceso antes
/// evita crear o rehacer la clave para nada.
fn salida_estandar() -> Result<std::fs::File, String> {
    use nix::fcntl::{fcntl, FcntlArg, OFlag};
    use std::os::fd::{AsFd as _, AsRawFd as _};

    let duplicado = std::io::stdout()
        .as_fd()
        .try_clone_to_owned()
        .map_err(|error| format!("la salida estándar no está abierta ({error})"))?;
    let banderas = fcntl(duplicado.as_raw_fd(), FcntlArg::F_GETFL)
        .map_err(|error| format!("no se pudo mirar la salida estándar ({error})"))?;
    if OFlag::from_bits_truncate(banderas) & OFlag::O_ACCMODE == OFlag::O_RDONLY {
        return Err("la salida estándar no está abierta para escribir".to_string());
    }
    Ok(std::fs::File::from(duplicado))
}

/// `magi agentes config claude|generica [--nombre N] [--rehacer] [--si]` con el
/// terminal, la salida estándar, el entorno, el generador de claves y el
/// lector de `agentes.clave` del proceso.
fn escribir_config(rutas: &Rutas, para: &ParaConfig) -> i32 {
    let mut consola = ConsolaTerminal;
    // Antes de crear o rehacer nada: un bloque que no tiene dónde salir no
    // cambia la clave.
    let mut salida = match salida_estandar() {
        Ok(salida) => salida,
        Err(motivo) => {
            consola.avisar(&format!(
                "no se puede escribir el bloque: {motivo}. No se ha cambiado nada"
            ));
            return 1;
        }
    };
    let entorno = EntornoConfig::del_proceso(rutas);
    config_con(
        rutas,
        para,
        &entorno,
        &mut consola,
        &mut salida,
        claves::generar,
        &clave::leer,
    )
}

/// Lo que se dice de una clave recién creada o rehecha (nunca la clave).
fn texto_de_clave_escrita(escrita: &ClaveEscrita, ruta: &std::path::Path) -> String {
    match escrita.cambio {
        crate::almacen::agentes::CambioClave::Creada => format!(
            "Clave de agentes creada ({}…): MAGI la guarda en {} y vale para todos tus agentes",
            escrita.prefijo,
            ruta.display()
        ),
        crate::almacen::agentes::CambioClave::Cambiada => format!(
            "Clave de agentes rehecha ({}…): la anterior ya no vale para ningún agente; «magi \
             mcp» relee la nueva solo",
            escrita.prefijo
        ),
    }
}

/// La clave cambió en `CLAVE_AGENTES` pero `agentes.clave` no se pudo colocar
/// ni se pudo volver a la fila anterior: la anterior ya no vale. Se anota con
/// el error (el efecto ya se produjo) y se dice qué pasa y cómo se arregla.
fn avisar_clave_sin_colocar(
    almacen: &crate::almacen::Almacen,
    consola: &mut dyn Consola,
    sin_colocar: &clave::ClaveSinColocar,
) {
    let (tipo, detalle) = sin_colocar.para_registro();
    if let Err(error) = registro::anotar(
        almacen.conexion(),
        tipo,
        None,
        None,
        &detalle,
        ResultadoRegistro::Error,
    ) {
        consola.avisar(&format!(
            "no se pudo anotar en el registro el cambio de la clave: {}",
            limpio(&format!("{error:#}"))
        ));
    }
    let efecto = match sin_colocar.escrita.cambio {
        crate::almacen::agentes::CambioClave::Creada => "ningún agente puede usarla",
        crate::almacen::agentes::CambioClave::Cambiada => {
            "la clave anterior ya no vale para ningún agente"
        }
    };
    consola.avisar(&format!(
        "la clave de agentes cambió en MAGI ({}…), pero no se pudo colocar {}: {}. Ahora {efecto}: \
         arréglalo con «magi agentes config claude --rehacer» (o con R en la vista Agentes)",
        sin_colocar.escrita.prefijo,
        clave::NOMBRE_FICHERO,
        limpio(&sin_colocar.motivo)
    ));
}

/// El corazón de `magi agentes config`, con todo lo de fuera inyectado para
/// probarlo sin un terminal de verdad: la `consola` (la pregunta, por la
/// salida de errores, y los avisos), la `salida` donde va el bloque (la
/// estándar, que puede estar redirigida a un fichero), el `entorno` de la
/// plataforma, el `generador` de claves y el `lector` de `agentes.clave`.
/// Devuelve el código de salida: 0 si escribió el bloque, 1 en cualquier otro
/// caso.
///
/// El orden, que importa:
///
/// 1. Con `--rehacer` y sin `--si`, se pregunta en el terminal; sin terminal,
///    es un error de uso y no se cambia nada. Solo «s» o «si» siguen.
/// 2. Se abre la base (la crea si no existe) y se crea la clave si no hay
///    ninguna (`clave::asegurar`), o se rehace con `--rehacer`
///    (`clave::rehacer`): temporal 600, transacción y `rename`, bajo un
///    cerrojo. Si falla, no queda nada a medias, salvo que la clave cambie y
///    su fichero no se pueda colocar ni volver atrás (`ClaveSinColocar`): eso
///    se anota con el error y se dice que la anterior ya no vale.
/// 3. Con la clave ya escrita, se anota `clave_agentes_creada` o
///    `clave_agentes_cambiada` en REGISTRO (solo el prefijo). Si no se puede
///    anotar, se avisa y se sigue: la clave ya cambió.
/// 4. El bloque, con el nombre del agente, sale por `salida` y nada más que
///    por ahí. Solo el de macOS lleva la clave, leída de `agentes.clave`; si no
///    se puede leer, error. Si no se puede escribir el bloque y la clave se
///    creó o se rehízo, se dice con todas las letras.
/// 5. Los avisos: el fichero de la clave si no está bien, los del bloque y lo
///    que pasó con la clave.
pub fn config_con(
    rutas: &Rutas,
    para: &ParaConfig,
    entorno: &EntornoConfig,
    consola: &mut dyn Consola,
    salida: &mut dyn std::io::Write,
    generador: Generador,
    lector: &dyn Fn(&std::path::Path) -> Result<Secreto, MotivoSinClave>,
) -> i32 {
    let (cliente, argumentos) = match para {
        ParaConfig::Claude(argumentos) => (ClienteBloque::Claude, argumentos),
        ParaConfig::Generica(argumentos) => (ClienteBloque::Generico, argumentos),
    };
    let nombre = argumentos
        .nombre
        .clone()
        .unwrap_or_else(|| cliente.nombre_por_defecto().to_string());

    // (1) La confirmación, antes de abrir nada.
    if argumentos.rehacer && !argumentos.si {
        if !consola.es_interactiva() {
            consola.avisar(
                "esto rehace la clave de agentes y la anterior deja de valer al momento para \
                 todos los agentes: hay que confirmarlo y aquí no hay un terminal con el que \
                 preguntar. No se ha cambiado nada. Repite la orden con --si para rehacerla sin \
                 preguntar",
            );
            return 1;
        }
        let pregunta = "Esto rehace la clave de agentes: la anterior deja de valer al momento \
                        para todos los agentes («magi mcp» relee la nueva solo; un agente con \
                        la clave copiada a mano habrá que reconfigurarlo). ¿Seguir? [s/N] ";
        match consola.leer_linea(pregunta) {
            Ok(respuesta) if es_afirmativa(&respuesta) => {}
            Ok(_) | Err(ErrorEntrada::Cancelada) => {
                consola.avisar("Cancelado: no se ha cambiado nada.");
                return 1;
            }
            Err(ErrorEntrada::Terminal(motivo)) => {
                consola.avisar(&format!(
                    "no se pudo leer la respuesta ({}): no se ha cambiado nada",
                    limpio(&motivo)
                ));
                return 1;
            }
        }
    }

    // (2) La clave: se crea si no hay, o se rehace.
    let almacen = match crate::almacen::abrir(&rutas.base_datos()) {
        Ok(almacen) => almacen,
        Err(error) => {
            consola.avisar(&format!(
                "no se pudo abrir la base de datos: {}. No se ha cambiado nada",
                limpio(&format!("{error:#}"))
            ));
            return 1;
        }
    };
    let escrita = if argumentos.rehacer {
        clave::rehacer(&almacen, rutas, generador).map(Some)
    } else {
        clave::asegurar(&almacen, rutas, generador)
    };
    let escrita = match escrita {
        Ok(escrita) => escrita,
        Err(error) => {
            if let Some(sin_colocar) = error.downcast_ref::<clave::ClaveSinColocar>() {
                avisar_clave_sin_colocar(&almacen, consola, sin_colocar);
                let _ = almacen.cerrar();
                return 1;
            }
            consola.avisar(&format!(
                "no se pudo {} la clave de agentes: {}. No se ha cambiado nada",
                if argumentos.rehacer {
                    "rehacer"
                } else {
                    "crear"
                },
                limpio(&format!("{error:#}"))
            ));
            return 1;
        }
    };

    // (3) REGISTRO, con el efecto ya producido y sin la clave.
    if let Some(escrita) = &escrita {
        let (tipo, detalle) = escrita.para_registro();
        if let Err(error) = registro::anotar(
            almacen.conexion(),
            tipo,
            None,
            None,
            &detalle,
            ResultadoRegistro::Ok,
        ) {
            consola.avisar(&format!(
                "la clave ya está escrita, pero no se pudo anotar en el registro: {}",
                limpio(&format!("{error:#}"))
            ));
        }
    }
    let guardada = almacen.clave_agentes().ok().flatten();
    // El punto de control del WAL es un lujo: no retrasa ni estropea nada.
    let _ = almacen.cerrar();
    let ruta = clave::ruta(rutas);
    let dicho_de_la_clave = escrita
        .as_ref()
        .map(|escrita| texto_de_clave_escrita(escrita, &ruta));

    // (4) El bloque, solo por la salida estándar.
    let bloque = match config_claude::bloque_con(cliente, &nombre, rutas, entorno, lector) {
        Ok(bloque) => bloque,
        Err(motivo) => {
            if let Some(dicho) = &dicho_de_la_clave {
                consola.avisar(dicho);
            }
            consola.avisar(&format!(
                "no se puede dar el bloque: lleva la clave y {}. Rehazla con «magi agentes \
                 config claude --rehacer»",
                motivo.texto()
            ));
            return 1;
        }
    };
    if let Err(error) = salida
        .write_all(bloque.as_bytes())
        .and_then(|()| salida.flush())
    {
        if let Some(dicho) = &dicho_de_la_clave {
            consola.avisar(dicho);
        }
        consola.avisar(&format!(
            "no se pudo escribir el bloque en la salida estándar: {}. Repite la orden (sin \
             --rehacer: la clave ya está en su sitio)",
            limpio(&error.to_string())
        ));
        return 1;
    }

    // (5) Los avisos.
    match clave::estado(guardada.as_ref(), &ruta) {
        EstadoFichero::Bien => {}
        otro => {
            let (_, motivo) = texto_de_fichero(&otro);
            let problema = match (&otro, motivo) {
                (EstadoFichero::Falta, _) => "agentes.clave no existe".to_string(),
                (EstadoFichero::NoCoincide, _) => {
                    "agentes.clave no es la clave de MAGI".to_string()
                }
                (_, Some(motivo)) => motivo.texto().to_string(),
                (_, None) => "agentes.clave no es seguro".to_string(),
            };
            consola.avisar(&format!(
                "AVISO: {problema}: «magi mcp» no podrá leer la clave. Rehazla con «magi agentes \
                 config claude --rehacer» (o con R en la vista Agentes)"
            ));
        }
    }
    match cliente {
        ClienteBloque::Generico => {
            for linea in CONSEJO_GENERICO {
                consola.avisar(linea);
            }
        }
        ClienteBloque::Claude => {
            // Un bloque generado sin la variable del bus puede dejar el
            // llavero al alcance del agente: se dice aquí, donde la persona lo
            // lee junto al bloque que va a pegar.
            for aviso in config_claude::avisos_del_bloque(rutas, entorno) {
                consola.avisar(&aviso);
            }
        }
    }
    if let Some(dicho) = dicho_de_la_clave {
        consola.avisar(&dicho);
    }
    0
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::almacen::agentes::CambioClave;
    use zeroize::Zeroizing;

    const AHORA: &str = "2026-12-06T12:00:00+00:00";

    fn host(id: i64, nombre: &str) -> Host {
        Host {
            id,
            nombre: nombre.to_string(),
            ..crate::modelo::host_de_prueba()
        }
    }

    fn grupo(id: i64, nombre: &str) -> Grupo {
        Grupo {
            id,
            nombre: nombre.to_string(),
            orden: 0,
            plegado: false,
            creado_en: String::new(),
        }
    }

    fn modo(id: i64, modo: ModoAgente, caduca_en: &str, destinos: Vec<DestinoModo>) -> ModoDado {
        ModoDado {
            id,
            modo,
            creado_en: "2026-12-06T08:00:00+00:00".to_string(),
            caduca_en: caduca_en.to_string(),
            renovado_en: None,
            quitado_en: None,
            quitado_por: None,
            destinos,
        }
    }

    fn clave_guardada() -> ClaveAgentes {
        ClaveAgentes {
            clave_hash: "f".repeat(64),
            clave_prefijo: "magi_ag_AbCd".to_string(),
            creada_en: "2026-12-01T10:15:00+00:00".to_string(),
            cambiada_en: "2026-12-02T10:15:00+00:00".to_string(),
        }
    }

    fn lectura() -> LecturaAlmacen {
        LecturaAlmacen {
            clave: Some(clave_guardada()),
            ruta_clave: "/home/usuario/.local/share/magi/agentes.clave".into(),
            fichero: EstadoFichero::Bien,
            modos: vec![
                // Vigente, en dos destinos.
                modo(
                    10,
                    ModoAgente::ConAprobacion,
                    "2026-12-06T19:59:00+00:00",
                    vec![DestinoModo::Host(7), DestinoModo::Etiqueta("prod".into())],
                ),
                // Caducado (la lectura del almacén ya no lo traería, pero no
                // se fía).
                modo(
                    11,
                    ModoAgente::Mirar,
                    "2026-12-06T11:00:00+00:00",
                    vec![DestinoModo::Host(7)],
                ),
                // Vigente, sin destinos (se borró el grupo).
                modo(13, ModoAgente::Mirar, "2026-12-13T12:00:00+00:00", vec![]),
                // Vigente, en todos los hosts.
                modo(
                    14,
                    ModoAgente::Mirar,
                    "2026-12-06T13:00:00+00:00",
                    vec![DestinoModo::Todos],
                ),
            ],
            hosts: vec![host(7, "web-01")],
            grupos: vec![grupo(3, "produccion")],
        }
    }

    fn peticion(id: u64, estado: EstadoPeticion, resumen: &str) -> InfoPeticionAgente {
        InfoPeticionAgente {
            id,
            agente: "claude-code".to_string(),
            host_id: 7,
            host: "web-01".to_string(),
            herramienta: "ejecutar".to_string(),
            modo: "con_aprobacion".to_string(),
            resumen: resumen.to_string(),
            creada_epoca: 1_796_558_000,
            caduca_epoca: 1_796_558_600,
            delibera: true,
            sudo: NecesidadSudo::ConClave,
            estado,
            libre: false,
            sudo_libre: false,
            aviso_arranque: None,
        }
    }

    fn conectado(puerta_id: u32, nombre: &str, desde: i64) -> InfoAgenteConectado {
        InfoAgenteConectado {
            puerta_id,
            nombre: nombre.to_string(),
            cliente: ClientePuerta::Mcp,
            pid: Some(4242),
            desde_epoca: desde,
            ultima_llamada_epoca: Some(desde + 60),
            peticiones_vivas: 1,
        }
    }

    fn servidor(peticiones: Vec<InfoPeticionAgente>) -> DelServidor {
        DelServidor {
            peticiones,
            conectados: Some(vec![conectado(2, "claude-code", 1_796_557_000)]),
            libres: Some(Vec::new()),
            retenciones: Some(Vec::new()),
        }
    }

    #[test]
    fn limpio_cambia_controles_y_marcas_por_el_caracter_de_reemplazo() {
        assert_eq!(limpio("a\u{1b}[2Jb"), "a\u{FFFD}[2Jb");
        assert_eq!(limpio("a\tb"), "a b");
        assert_eq!(limpio("a\u{202E}b\u{200B}c"), "a\u{FFFD}b\u{FFFD}c");
        assert_eq!(limpio("a\nb\r"), "a\u{FFFD}b\u{FFFD}");
        assert_eq!(limpio("a\u{9b}b"), "a\u{FFFD}b", "el CSI de 8 bits");
        // Una por familia de la lista única (`app::agentes::es_marca_peligrosa`).
        for marca in [
            '\u{00AD}',
            '\u{034F}',
            '\u{115F}',
            '\u{1160}',
            '\u{17B4}',
            '\u{17B5}',
            '\u{2060}',
            '\u{2800}',
            '\u{3164}',
            '\u{FE0F}',
            '\u{FFA0}',
            '\u{FFF9}',
            '\u{E0020}',
            '\u{E0100}',
        ] {
            assert_eq!(
                limpio(&format!("a{marca}b")),
                "a\u{FFFD}b",
                "U+{:04X} sale como marca",
                marca as u32
            );
        }
        assert_eq!(limpio("normal ñandú ✓"), "normal ñandú ✓");
        let largo = "x".repeat(TOPE_TEXTO * 3);
        assert_eq!(limpio(&largo).chars().count(), TOPE_TEXTO);
    }

    #[test]
    fn la_clave_sale_con_su_prefijo_y_su_fichero_y_nunca_la_huella() {
        let vista = armar(&lectura(), None, None, AHORA);
        assert_eq!(vista.clave.prefijo.as_deref(), Some("magi_ag_AbCd"));
        assert_eq!(vista.clave.fichero, "bien");
        assert_eq!(vista.clave.motivo, None);
        assert_eq!(
            vista.clave.ruta,
            "/home/usuario/.local/share/magi/agentes.clave"
        );
        assert_eq!(vista.clave.cambiada_en, epoca("2026-12-02T10:15:00+00:00"));
        let todo = format!("{}{}", json(&vista), texto(&vista, 0));
        assert!(!todo.contains(&"f".repeat(64)), "la huella no sale: {todo}");
        assert!(!todo.contains("clave_hash"));
        assert!(todo.contains("Clave: magi_ag_AbCd… (la de todos tus agentes"));
    }

    #[test]
    fn un_fichero_de_clave_que_no_esta_bien_se_dice_con_su_motivo() {
        for (estado, fichero, motivo, aviso) in [
            (
                EstadoFichero::Falta,
                "falta",
                None,
                "agentes.clave no existe",
            ),
            (
                EstadoFichero::NoCoincide,
                "no_coincide",
                None,
                "no es la clave de MAGI",
            ),
            (
                EstadoFichero::NoSeguro(MotivoSinClave::PermisosAbiertos),
                "no_seguro",
                Some(MotivoSinClave::PermisosAbiertos.texto()),
                "debe ser 600",
            ),
        ] {
            let mut lectura = lectura();
            lectura.fichero = estado;
            let vista = armar(&lectura, None, None, AHORA);
            assert_eq!(vista.clave.fichero, fichero);
            assert_eq!(vista.clave.motivo.as_deref(), motivo);
            let salida = texto(&vista, 0);
            assert!(salida.contains(aviso), "{salida}");
            assert!(salida.contains("--rehacer"), "{salida}");
        }
        // Sin clave, lo dice y cómo crearla.
        let mut sin = lectura();
        sin.clave = None;
        sin.fichero = EstadoFichero::Falta;
        let vista = armar(&sin, None, None, AHORA);
        assert_eq!(vista.clave.prefijo, None);
        let salida = texto(&vista, 0);
        assert!(salida.contains("sin clave de agentes"), "{salida}");
        assert!(salida.contains("magi agentes config claude"), "{salida}");
    }

    #[test]
    fn solo_salen_los_modos_vigentes() {
        let vista = armar(&lectura(), None, None, AHORA);
        let ids: Vec<(i64, &str, i64)> = vista
            .modos
            .iter()
            .map(|m| (m.id, m.modo, m.falta_seg))
            .collect();
        // Vigente (7 h 59 min), el de sin destinos (7 días) y el de todos (1
        // h); no el caducado.
        assert_eq!(
            ids,
            [
                (10, "con_aprobacion", 7 * 3600 + 59 * 60),
                (13, "mirar", 7 * 86_400),
                (14, "mirar", 3600)
            ]
        );
        assert_eq!(vista.modos[0].destinos.len(), 2);
        assert!(vista.modos[1].destinos.is_empty());
        // Un `ahora` que no se entiende no deja ninguno.
        assert!(armar(&lectura(), None, None, "ayer por la tarde")
            .modos
            .is_empty());
    }

    #[test]
    fn los_destinos_se_escriben_como_en_la_vista() {
        let mut lectura = lectura();
        lectura.modos[0].destinos = vec![
            DestinoModo::Host(7),
            DestinoModo::Grupo(3),
            DestinoModo::Etiqueta("staging".into()),
            DestinoModo::Host(99),
        ];
        let vista = armar(&lectura, None, None, AHORA);
        let texto = texto(&vista, 0);
        assert!(
            texto.contains("web-01, grupo produccion, etiq. staging, #99"),
            "{texto}"
        );
        assert!(texto.contains("sin destinos"), "{texto}");
        assert!(texto.contains("todos los hosts"), "{texto}");
        assert!(
            texto.contains("con aprobación"),
            "el modo para la persona: {texto}"
        );
        let tipos: Vec<&str> = vista.modos[0].destinos.iter().map(|d| d.tipo).collect();
        assert_eq!(tipos, ["host", "grupo", "etiqueta", "host"]);
        assert_eq!(
            vista.modos[2].destinos,
            [FilaDestino {
                tipo: "todos",
                nombre: None
            }]
        );
    }

    /// Comprueba que `claves` aparecen en `bruto` en ese orden a partir de
    /// `desde` (el orden del texto, no el de un mapa de `serde_json`).
    fn orden_de_claves(bruto: &str, desde: &str, claves: &[&str]) {
        let mut posicion = bruto.find(desde).unwrap_or_else(|| panic!("falta {desde}"));
        for clave in claves {
            let buscada = format!("\"{clave}\":");
            let relativa = bruto[posicion..]
                .find(&buscada)
                .unwrap_or_else(|| panic!("falta {buscada} tras {desde} en {bruto}"));
            posicion += relativa + buscada.len();
        }
    }

    #[test]
    fn el_json_lleva_los_campos_de_siempre_en_su_orden() {
        let mut del_servidor = servidor(vec![peticion(
            1 << 50,
            EstadoPeticion::Pendiente,
            "systemctl restart nginx",
        )]);
        del_servidor.libres = Some(vec![InfoLibreHost {
            modo_id: 20,
            host_id: 7,
            host: "web-01".into(),
            hasta_epoca: 1_796_560_000,
            estado: EstadoLibre::Abierta,
            preparado: true,
            aviso_fin: false,
            bloqueo: None,
            sudo: SudoLibre::Permitido,
            avisos: Vec::new(),
            recuentos: Default::default(),
            agentes: vec!["claude-code".into()],
            ptrace: false,
        }]);
        del_servidor.retenciones = Some(vec![InfoRetencionSudo {
            host_id: 7,
            host: "web-01".into(),
            motivo: "procesos_vivos".into(),
            desde_epoca: 1_796_557_000,
            ptrace: false,
        }]);
        let vista = armar(&lectura(), Some(&del_servidor), None, AHORA);
        let bruto = json(&vista);
        assert!(bruto.ends_with("}\n"), "{bruto}");
        let valor: serde_json::Value = serde_json::from_str(&bruto).expect("JSON válido");
        orden_de_claves(
            &bruto,
            "{",
            &[
                "clave",
                "modos",
                "libres",
                "retenciones",
                "conectados",
                "peticiones",
            ],
        );
        orden_de_claves(
            &bruto,
            "\"clave\"",
            &[
                "prefijo",
                "ruta",
                "fichero",
                "motivo",
                "creada_en",
                "cambiada_en",
            ],
        );
        orden_de_claves(
            &bruto,
            "\"modos\"",
            &[
                "id",
                "modo",
                "destinos",
                "tipo",
                "nombre",
                "caduca_en",
                "falta_seg",
            ],
        );
        orden_de_claves(
            &bruto,
            "\"libres\"",
            &["modo_id", "host", "hasta", "estado", "sudo"],
        );
        orden_de_claves(
            &bruto,
            "\"retenciones\"",
            &["host", "motivo", "desde", "ptrace"],
        );
        orden_de_claves(
            &bruto,
            "\"conectados\"",
            &[
                "nombre",
                "cliente",
                "pid",
                "desde",
                "ultima_llamada",
                "peticiones_vivas",
            ],
        );
        orden_de_claves(
            &bruto,
            "\"peticiones\"",
            &[
                "id",
                "agente",
                "host",
                "herramienta",
                "modo",
                "estado",
                "resumen",
                "creada_en",
                "caduca_en",
                "delibera",
                "sudo",
                "libre",
                "sudo_libre",
            ],
        );
        // Ni más ni menos campos de los documentados.
        assert_eq!(valor.as_object().unwrap().len(), 6);
        assert_eq!(valor["clave"].as_object().unwrap().len(), 6);
        assert_eq!(valor["modos"][0].as_object().unwrap().len(), 5);
        assert_eq!(
            valor["modos"][0]["destinos"][0].as_object().unwrap().len(),
            2
        );
        assert_eq!(valor["libres"][0].as_object().unwrap().len(), 5);
        assert_eq!(valor["retenciones"][0].as_object().unwrap().len(), 4);
        assert_eq!(valor["retenciones"][0]["host"], "web-01");
        assert_eq!(valor["retenciones"][0]["motivo"], "procesos_vivos");
        assert_eq!(valor["conectados"][0].as_object().unwrap().len(), 6);
        assert_eq!(valor["peticiones"][0].as_object().unwrap().len(), 13);
        assert_eq!(valor["peticiones"][0]["estado"], "pendiente");
        assert_eq!(valor["peticiones"][0]["sudo"], "con_clave");
        assert_eq!(valor["peticiones"][0]["modo"], "con_aprobacion");
        assert_eq!(valor["peticiones"][0]["id"], 1u64 << 50);
        assert_eq!(valor["conectados"][0]["nombre"], "claude-code");
        assert_eq!(valor["conectados"][0]["cliente"], "mcp");
        assert_eq!(valor["libres"][0]["sudo"], "permitido");
        assert_eq!(valor["modos"][2]["destinos"][0]["tipo"], "todos");
        assert!(valor["modos"][2]["destinos"][0]["nombre"].is_null());
    }

    #[test]
    fn sin_servidor_lo_suyo_sale_null_y_nunca_una_lista_vacia() {
        let vista = armar(&lectura(), None, Some(SIN_SERVIDOR), AHORA);
        let valor: serde_json::Value = serde_json::from_str(&json(&vista)).unwrap();
        for campo in ["libres", "retenciones", "conectados", "peticiones"] {
            assert!(valor[campo].is_null(), "{campo}");
        }
        assert!(
            !json(&vista).contains("motivo_sin"),
            "el motivo no se serializa"
        );
        let vacio = DelServidor::default();
        let vacia = armar(&lectura(), Some(&vacio), None, AHORA);
        let valor: serde_json::Value = serde_json::from_str(&json(&vacia)).unwrap();
        assert_eq!(valor["peticiones"], serde_json::json!([]));
        // Sin `AgentesConectados` a tiempo (ni `LibreAgentes` delante), los
        // conectados y las vías libres quedan sin comprobar: `null`, no `[]`.
        assert!(valor["conectados"].is_null());
        assert!(valor["libres"].is_null());
        let salida = texto(&vacia, 0);
        assert!(salida.contains("Conectados: sin comprobar"), "{salida}");
        assert!(salida.contains("Vías libres: sin comprobar"), "{salida}");
        // Con la lista de los conectados y ninguna vía libre delante: `[]`.
        let sin_libres = DelServidor {
            conectados: Some(Vec::new()),
            libres: Some(Vec::new()),
            ..DelServidor::default()
        };
        let vista = armar(&lectura(), Some(&sin_libres), None, AHORA);
        let valor: serde_json::Value = serde_json::from_str(&json(&vista)).unwrap();
        assert_eq!(valor["libres"], serde_json::json!([]));
        assert!(texto(&vista, 0).contains("sin vías libres abiertas"));
    }

    #[test]
    fn lo_que_llega_del_servidor_se_sanea_y_se_acota() {
        let mut hostil = peticion(
            1 << 50,
            EstadoPeticion::Pendiente,
            "ls\u{1b}[2J\u{202E}evil",
        );
        hostil.agente = "cla\u{7}ude".into();
        hostil.host = "web\u{0}-01".into();
        hostil.herramienta = "e".repeat(10_000);
        let mut del_servidor = servidor(vec![hostil]);
        del_servidor.conectados = Some(vec![conectado(1, "ma\u{1b}]52;c;eA==\u{7}lo", 1)]);
        let vista = armar(&lectura(), Some(&del_servidor), None, AHORA);
        let todo = format!("{}{}", json(&vista), texto(&vista, 0));
        for malo in ['\u{1b}', '\u{7}', '\u{0}', '\u{202E}'] {
            assert!(!todo.contains(malo), "salió {malo:?}: {todo:?}");
        }
        let fila = &vista.peticiones.unwrap()[0];
        assert_eq!(fila.herramienta.chars().count(), TOPE_TEXTO);
        assert_eq!(fila.host, "web\u{FFFD}-01");
    }

    #[test]
    fn nunca_salen_mas_filas_que_el_tope() {
        let lista: Vec<InfoPeticionAgente> = (0..TOPE_FILAS as u64 + 50)
            .map(|n| peticion((1 << 50) + n, EstadoPeticion::Pendiente, "x"))
            .collect();
        let mut del_servidor = servidor(lista);
        del_servidor.conectados = Some(
            (0..TOPE_FILAS as u32 + 5)
                .map(|n| conectado(n, "a", i64::from(n)))
                .collect(),
        );
        let vista = armar(&lectura(), Some(&del_servidor), None, AHORA);
        assert_eq!(vista.peticiones.unwrap().len(), TOPE_FILAS);
        assert_eq!(vista.conectados.unwrap().len(), TOPE_FILAS);
    }

    #[test]
    fn los_conectados_salen_por_antiguedad() {
        let mut del_servidor = servidor(Vec::new());
        del_servidor.conectados = Some(vec![
            conectado(3, "nuevo", 300),
            conectado(1, "viejo", 100),
            conectado(2, "medio", 200),
        ]);
        let vista = armar(&lectura(), Some(&del_servidor), None, AHORA);
        let nombres: Vec<String> = vista
            .conectados
            .unwrap()
            .into_iter()
            .map(|fila| fila.nombre)
            .collect();
        assert_eq!(nombres, ["viejo", "medio", "nuevo"]);
    }

    #[test]
    fn la_duracion_se_dice_con_las_dos_unidades_mayores() {
        assert_eq!(duracion(0), "menos de 1 min");
        assert_eq!(duracion(59), "menos de 1 min");
        assert_eq!(duracion(60), "1 min");
        assert_eq!(duracion(3599), "59 min");
        assert_eq!(duracion(3600), "1 h");
        assert_eq!(duracion(7 * 3600 + 59 * 60 + 59), "7 h 59 min");
        assert_eq!(duracion(86_400), "1 d");
        assert_eq!(duracion(3 * 86_400 + 2 * 3600 + 5), "3 d 2 h");
    }

    #[test]
    fn la_tabla_de_texto_no_lleva_colores_ni_escapes() {
        let mut libre = peticion((1 << 50) + 2, EstadoPeticion::Pendiente, "apt install");
        libre.libre = true;
        libre.sudo_libre = true;
        libre.delibera = false;
        let lista = vec![
            peticion(
                1 << 50,
                EstadoPeticion::Pendiente,
                "systemctl restart nginx",
            ),
            peticion((1 << 50) + 1, EstadoPeticion::EnCurso, &"larga ".repeat(40)),
            libre,
        ];
        let vista = armar(&lectura(), Some(&servidor(lista)), None, AHORA);
        let salida = texto(&vista, 1_796_558_100);
        assert!(!salida.contains('\u{1b}'), "{salida:?}");
        assert!(salida.contains("Modos vigentes: 3"), "{salida}");
        assert!(salida.contains("en 7 h 59 min"), "{salida}");
        assert!(salida.contains("Conectados: 1"), "{salida}");
        assert!(salida.contains("claude-code"), "{salida}");
        assert!(
            salida.contains("Peticiones: 3 (2 pendientes, 1 en curso)"),
            "{salida}"
        );
        assert!(salida.contains("deliberación + sudo con clave"), "{salida}");
        assert!(
            salida.contains("libre + sudo con clave + permiso de sudo"),
            "{salida}"
        );
        assert!(salida.contains("en 8 min"), "faltan 500 s: {salida}");
        // El resumen largo se recorta con puntos suspensivos.
        assert!(salida.contains('…'), "{salida}");
        assert!(salida.lines().all(|linea| linea == linea.trim_end()));
    }

    #[test]
    fn sin_nada_la_salida_dice_que_hacer() {
        let vacia = LecturaAlmacen {
            clave: None,
            ruta_clave: "/x/agentes.clave".into(),
            fichero: EstadoFichero::Falta,
            modos: vec![],
            hosts: vec![],
            grupos: vec![],
        };
        let vista = armar(&vacia, None, Some(SIN_SERVIDOR), AHORA);
        let salida = texto(&vista, 0);
        assert!(salida.contains("sin clave de agentes"), "{salida}");
        assert!(salida.contains("sin modos vigentes"), "{salida}");
        assert!(salida.contains("Vías libres: sin comprobar"), "{salida}");
        assert!(salida.contains(SIN_SERVIDOR), "{salida}");
        let vacio = DelServidor {
            conectados: Some(Vec::new()),
            ..DelServidor::default()
        };
        let con_servidor = armar(&vacia, Some(&vacio), None, AHORA);
        let salida = texto(&con_servidor, 0);
        assert!(salida.contains("sin peticiones"), "{salida}");
        assert!(salida.contains("ningún agente conectado"), "{salida}");
    }

    fn corte(pendientes: u32, en_curso: u32) -> ResultadoCorte {
        Contestacion::Hecho(CorteServidor {
            pendientes,
            en_curso,
            libres: 0,
        })
    }

    fn quitados(modos: usize, libres: usize) -> ModosQuitados {
        Ok(CorteModos {
            modos,
            libres,
            quitados: Vec::new(),
        })
    }

    #[test]
    fn el_texto_del_corte_cuenta_lo_que_se_hizo() {
        // El del informe (§5.5).
        assert_eq!(
            texto_del_corte(&quitados(2, 1), &corte(1, 1)),
            "Cortado: 2 modos (1 vía libre), 1 pendiente, 1 en curso"
        );
        assert_eq!(
            texto_del_corte(&quitados(3, 2), &corte(2, 0)),
            "Cortado: 3 modos (2 vías libres), 2 pendientes, 0 en curso"
        );
        assert_eq!(
            texto_del_corte(&quitados(1, 0), &corte(1, 0)),
            "Cortado: 1 modo, 1 pendiente, 0 en curso"
        );
        assert_eq!(
            texto_del_corte(&quitados(0, 0), &Contestacion::SinServidor),
            "Cortado: 0 modos"
        );
        assert_eq!(
            texto_del_corte(&quitados(3, 0), &Contestacion::NoContesta("x".into())),
            "Cortado: 3 modos"
        );
        // Con los modos sin quitar, lo primero es lo que falló (como `X` en la
        // vista): nunca «Cortado: 0 modos», que se leería como «no había
        // ninguno vigente».
        assert_eq!(
            texto_del_corte(&Err("ocupada".into()), &corte(1, 1)),
            "NO se quitaron los modos: ocupada · cortado en el servidor: 1 pendiente, 1 en curso"
        );
        assert_eq!(
            texto_del_corte(&Err("ocupada".into()), &Contestacion::SinServidor),
            "NO se quitaron los modos: ocupada"
        );
        // Lo que cerró el servidor se dice aunque los modos no se pudieran
        // contar.
        let con_libres = Contestacion::Hecho(CorteServidor {
            pendientes: 0,
            en_curso: 1,
            libres: 2,
        });
        assert_eq!(
            texto_del_corte(&Err("ocupada".into()), &con_libres),
            "NO se quitaron los modos: ocupada · cortado en el servidor: 0 pendientes, 1 en \
             curso, 2 vías libres"
        );
        // Con los modos quitados, «(1 vía libre)» son los modos libres.
        assert_eq!(
            texto_del_corte(&quitados(2, 1), &con_libres),
            "Cortado: 2 modos (1 vía libre), 0 pendientes, 1 en curso"
        );
        assert_eq!(
            texto_del_corte(
                &Err("ocupada".into()),
                &Contestacion::NoContesta("x".into())
            ),
            "NO se quitaron los modos: ocupada"
        );
    }

    #[test]
    fn los_avisos_del_corte_dicen_lo_que_no_se_hizo() {
        assert!(avisos_del_corte(&quitados(2, 0), &corte(0, 0)).is_empty());
        let sin = avisos_del_corte(&quitados(2, 0), &Contestacion::SinServidor);
        assert_eq!(sin.len(), 1);
        assert!(sin[0].contains("no está arrancado"), "{sin:?}");
        let mudo = avisos_del_corte(
            &quitados(2, 0),
            &Contestacion::NoContesta("no contestó".into()),
        );
        assert!(
            mudo[0].contains("no se pudo cortar en el servidor"),
            "{mudo:?}"
        );
        assert!(mudo[0].contains("magi servidor parar"), "{mudo:?}");
        let fallo = avisos_del_corte(&Err("ocupada".into()), &Contestacion::SinServidor);
        assert!(fallo[0].contains("no se pudieron quitar los modos: ocupada"));
    }

    #[test]
    fn cada_modo_cortado_se_anota_con_sus_destinos_y_el_motivo_corte() {
        let caduca = "2026-12-07T08:00:00+00:00";
        let corte = CorteModos {
            modos: 3,
            libres: 1,
            quitados: vec![
                modo(
                    1,
                    ModoAgente::ConAprobacion,
                    caduca,
                    vec![DestinoModo::Host(10)],
                ),
                modo(
                    2,
                    ModoAgente::Libre,
                    caduca,
                    vec![
                        DestinoModo::Etiqueta("staging".into()),
                        DestinoModo::Grupo(20),
                    ],
                ),
                modo(3, ModoAgente::Mirar, caduca, vec![DestinoModo::Todos]),
            ],
        };
        let hosts = [host(10, "web-01")];
        let grupos = [grupo(20, "produccion")];
        assert_eq!(
            detalles_de_modos_cortados(&corte, &hosts, &grupos),
            [
                "con_aprobacion · web-01 · corte",
                "libre · etiqueta staging, grupo produccion · corte",
                "mirar · todos los hosts · corte",
            ]
        );
        // Sin el inventario, por su id; y un nombre con escapes, limpio.
        assert_eq!(
            detalles_de_modos_cortados(&corte, &[], &[])[0],
            "con_aprobacion · host #10 · corte"
        );
        let raro = [host(10, "web\u{1b}[2J-01")];
        assert!(!detalles_de_modos_cortados(&corte, &raro, &grupos)[0].contains('\u{1b}'));
        // Un corte sin modos no anota ninguno.
        assert!(detalles_de_modos_cortados(&CorteModos::default(), &hosts, &grupos).is_empty());
    }

    #[test]
    fn el_registro_lleva_el_recuento_y_el_resultado() {
        let (detalle, resultado) = detalle_del_registro(&quitados(3, 1), &corte(2, 1));
        assert_eq!(
            detalle,
            "3 modos (1 vía libre) quitados · 2 pendientes y 1 en curso cortadas"
        );
        assert_eq!(resultado, ResultadoRegistro::Ok);
        let (detalle, resultado) =
            detalle_del_registro(&quitados(0, 0), &Contestacion::SinServidor);
        assert_eq!(detalle, "0 modos quitados · sin conexión con el servidor");
        assert_eq!(
            detalle_del_registro(&quitados(1, 1), &corte(0, 0)).0,
            "1 modo (1 vía libre) quitado · 0 pendientes y 0 en curso cortadas"
        );
        assert_eq!(resultado, ResultadoRegistro::Ok);
        let (detalle, resultado) = detalle_del_registro(
            &quitados(2, 0),
            &Contestacion::NoContesta("no contestó\u{1b}[2J".into()),
        );
        assert!(detalle.starts_with("2 modos quitados · el servidor no pudo cortar"));
        assert!(!detalle.contains('\u{1b}'), "{detalle:?}");
        assert_eq!(resultado, ResultadoRegistro::Error);
        let (detalle, resultado) = detalle_del_registro(&Err("ocupada".into()), &corte(1, 0));
        assert!(detalle.starts_with("no se pudieron quitar los modos: ocupada"));
        assert_eq!(resultado, ResultadoRegistro::Error);
        // Las vías libres que cerró el servidor, detrás.
        let cerradas = Contestacion::Hecho(CorteServidor {
            pendientes: 1,
            en_curso: 0,
            libres: 1,
        });
        assert_eq!(
            detalle_del_registro(&quitados(2, 1), &cerradas).0,
            "2 modos (1 vía libre) quitados · 1 pendientes y 0 en curso cortadas · 1 vía libre \
             cerrada"
        );
    }

    #[test]
    fn el_motivo_de_otra_version_dice_que_hacer() {
        let nuevo = texto_de_version(u64::from(VERSION_PROTOCOLO) + 1, Some(4242));
        assert!(
            nuevo.contains("(pid 4242)") && nuevo.contains("actualiza MAGI"),
            "{nuevo}"
        );
        let viejo = texto_de_version(3, None);
        assert!(viejo.contains("magi servidor parar"), "{viejo}");
    }

    #[test]
    fn recortar_respeta_el_ancho() {
        assert_eq!(recortar("abc", 5), "abc");
        assert_eq!(recortar("abcdef", 5), "abcd…");
        assert_eq!(recortar("ñandúes", 4).chars().count(), 4);
    }

    // ------------------------------------------------------------- config

    /// Las subórdenes como las entiende `magi agentes`.
    #[derive(clap::Parser, Debug)]
    struct Analizador {
        #[command(subcommand)]
        orden: OrdenAgentes,
    }

    fn analizar(argumentos: &[&str]) -> Result<OrdenAgentes, clap::Error> {
        use clap::Parser as _;
        Analizador::try_parse_from(std::iter::once("agentes").chain(argumentos.iter().copied()))
            .map(|analizador| analizador.orden)
    }

    fn config_de(argumentos: &[&str]) -> (bool, ArgumentosConfig) {
        match analizar(argumentos).expect("la orden se entiende") {
            OrdenAgentes::Config {
                para: ParaConfig::Claude(a),
            } => (false, a),
            OrdenAgentes::Config {
                para: ParaConfig::Generica(a),
            } => (true, a),
            otra => panic!("no es config: {otra:?}"),
        }
    }

    #[test]
    fn config_se_analiza_con_su_destino_su_nombre_y_sus_opciones() {
        let (generica, argumentos) = config_de(&["config", "claude"]);
        assert!(!generica);
        assert_eq!(argumentos.nombre, None);
        assert!(!argumentos.rehacer && !argumentos.si);
        let (generica, argumentos) = config_de(&[
            "config",
            "generica",
            "--nombre",
            "otro",
            "--rehacer",
            "--si",
        ]);
        assert!(generica);
        assert_eq!(argumentos.nombre.as_deref(), Some("otro"));
        assert!(argumentos.rehacer && argumentos.si);
        // Las opciones, en cualquier orden.
        let (_, argumentos) = config_de(&["config", "claude", "--si", "--rehacer"]);
        assert!(argumentos.rehacer && argumentos.si);
        // `cortar` sigue siendo `cortar`.
        assert_eq!(analizar(&["cortar"]).unwrap(), OrdenAgentes::Cortar);
    }

    #[test]
    fn config_rechaza_lo_que_le_falta_o_le_sobra() {
        for mala in [
            &["config"][..],
            &["config", "otra"],
            &["config", "claude", "claude"],
            &["config", "claude", "--nombre"],
            &["config", "claude", "--yes"],
            &["config", "claude", "--rehacer=1"],
            // `--si` sin `--rehacer` no hace nada: mejor decirlo.
            &["config", "claude", "--si"],
        ] {
            assert!(analizar(mala).is_err(), "{mala:?} no debería entenderse");
        }
    }

    #[test]
    fn la_ayuda_de_config_esta_en_castellano_y_dice_lo_importante() {
        use clap::CommandFactory as _;
        let orden = Analizador::command();
        let ayuda = |camino: &[&str]| {
            let mut actual = orden.clone();
            for nombre in camino {
                actual = actual
                    .find_subcommand(nombre)
                    .unwrap_or_else(|| panic!("falta la subórden {nombre}"))
                    .clone();
            }
            actual.render_long_help().to_string()
        };
        let config = ayuda(&["config"]);
        for debe in [
            "crea la",
            "agentes.clave",
            "--rehacer",
            "deja de valer",
            "clave_agentes_creada",
            "clave_agentes_cambiada",
            "Códigos de salida",
            "claude",
            "generica",
        ] {
            assert!(config.contains(debe), "falta «{debe}» en:\n{config}");
        }
        let claude = ayuda(&["config", "claude"]);
        for debe in [
            "claude mcp add",
            "MAGI_AGENTE_NOMBRE",
            "--nombre",
            "--rehacer",
            "No preguntar",
        ] {
            assert!(claude.contains(debe), "falta «{debe}» en:\n{claude}");
        }
        let generica = ayuda(&["config", "generica"]);
        assert!(generica.contains("mcpServers"), "{generica}");
        assert!(generica.contains("salida de errores"), "{generica}");
        let cortar = ayuda(&["cortar"]);
        assert!(cortar.contains("vía libre"), "{cortar}");
    }

    #[test]
    fn solo_s_y_si_son_un_si() {
        for si in [
            "s", "S", "si", "SI", "Si", " sí ", "s\n", "sí\r\n", "\tsi\n",
        ] {
            assert!(es_afirmativa(si), "{si:?}");
        }
        for no in [
            "",
            "\n",
            "n",
            "N",
            "no",
            "No",
            "y",
            "yes",
            "sii",
            "s s",
            "ss",
            "sí, claro",
            "1",
            "claro",
            "s\u{200b}",
            "\u{1b}s",
        ] {
            assert!(!es_afirmativa(no), "{no:?}");
        }
    }

    /// Una consola de pruebas: responde con lo que se le da y apunta lo que se
    /// le dice.
    struct ConsolaDePrueba {
        interactiva: bool,
        respuestas: std::collections::VecDeque<Result<String, ErrorEntrada>>,
        preguntas: Vec<String>,
        avisos: Vec<String>,
    }

    impl ConsolaDePrueba {
        fn nueva(interactiva: bool, respuestas: Vec<Result<String, ErrorEntrada>>) -> Self {
            Self {
                interactiva,
                respuestas: respuestas.into(),
                preguntas: Vec::new(),
                avisos: Vec::new(),
            }
        }
    }

    impl Consola for ConsolaDePrueba {
        fn es_interactiva(&self) -> bool {
            self.interactiva
        }
        fn leer_oculto(&mut self, _: &str) -> Result<Zeroizing<String>, ErrorEntrada> {
            Err(ErrorEntrada::Cancelada)
        }
        fn leer_linea(&mut self, pregunta: &str) -> Result<String, ErrorEntrada> {
            self.preguntas.push(pregunta.to_string());
            self.respuestas
                .pop_front()
                .unwrap_or(Err(ErrorEntrada::Cancelada))
        }
        fn decir(&mut self, _: &str) {
            panic!("config no usa `decir`: el bloque solo sale por la salida estándar");
        }
        fn avisar(&mut self, texto: &str) {
            self.avisos.push(texto.to_string());
        }
    }

    /// Un entorno aislado, sin base de datos ni clave.
    fn montar() -> (tempfile::TempDir, Rutas) {
        let temporal = tempfile::tempdir().unwrap();
        let raiz = temporal.path();
        let rutas = Rutas {
            datos: raiz.join("datos"),
            config: raiz.join("config"),
            estado: raiz.join("estado"),
            hogar: raiz.join("hogar"),
            runtime: raiz.join("run").join("magi"),
        };
        (temporal, rutas)
    }

    /// La clave que tiene MAGI (su huella) y lo que hay en `agentes.clave`.
    fn clave_de(rutas: &Rutas) -> (Option<String>, Option<String>) {
        let hash = crate::almacen::abrir(&rutas.base_datos())
            .ok()
            .and_then(|almacen| almacen.clave_agentes().ok().flatten())
            .map(|clave| clave.clave_hash);
        let fichero = clave::leer(&clave::ruta(rutas))
            .ok()
            .map(|secreto| secreto.como_str().to_string());
        (hash, fichero)
    }

    fn tipos_del_registro(rutas: &Rutas) -> Vec<(String, String)> {
        let almacen = crate::almacen::abrir(&rutas.base_datos()).unwrap();
        let mut sentencia = almacen
            .conexion()
            .prepare(
                "SELECT tipo, detalle FROM REGISTRO WHERE tipo LIKE 'clave_agentes%' ORDER BY id",
            )
            .unwrap();
        let filas = sentencia
            .query_map([], |fila| Ok((fila.get(0)?, fila.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        filas
    }

    fn orden(rehacer: bool, si: bool, nombre: Option<&str>) -> ParaConfig {
        ParaConfig::Claude(ArgumentosConfig {
            nombre: nombre.map(str::to_string),
            rehacer,
            si,
        })
    }

    fn linux() -> EntornoConfig {
        EntornoConfig::vacio(config_claude::Plataforma::Linux)
    }

    fn sin_lector(_: &std::path::Path) -> Result<Secreto, MotivoSinClave> {
        panic!("en Linux el bloque no lee la clave")
    }

    #[test]
    fn config_sin_clave_la_crea_y_da_el_bloque_sin_ella() {
        let (_temporal, rutas) = montar();
        let mut consola = ConsolaDePrueba::nueva(false, vec![]);
        let mut salida = Vec::new();
        let codigo = config_con(
            &rutas,
            &orden(false, false, None),
            &linux(),
            &mut consola,
            &mut salida,
            claves::generar,
            &sin_lector,
        );
        assert_eq!(codigo, 0, "{:?}", consola.avisos);
        let (hash, fichero) = clave_de(&rutas);
        let fichero = fichero.expect("agentes.clave escrito");
        assert_eq!(hash.as_deref(), Some(claves::hash_de(&fichero).as_str()));
        let bloque = String::from_utf8(salida).unwrap();
        assert!(
            !bloque.contains(&fichero),
            "en Linux no va la clave: {bloque}"
        );
        assert!(
            bloque.contains("--env MAGI_AGENTE_NOMBRE=claude "),
            "{bloque}"
        );
        assert!(consola.preguntas.is_empty(), "crear no pregunta");
        let avisos = consola.avisos.join("\n");
        assert!(!avisos.contains(&fichero), "{avisos}");
        assert!(avisos.contains("Clave de agentes creada"), "{avisos}");
        let registro = tipos_del_registro(&rutas);
        assert_eq!(registro.len(), 1, "{registro:?}");
        assert_eq!(registro[0].0, crate::registro::CLAVE_AGENTES_CREADA);
        assert_eq!(registro[0].1, format!("prefijo {}", &fichero[..12]));
        // El fichero, 600.
        use std::os::unix::fs::PermissionsExt as _;
        let modo = std::fs::metadata(clave::ruta(&rutas))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(modo & 0o777, 0o600);
    }

    #[test]
    fn config_con_clave_no_la_rehace_ni_anota_nada() {
        let (_temporal, rutas) = montar();
        let mut consola = ConsolaDePrueba::nueva(false, vec![]);
        let primera = config_con(
            &rutas,
            &orden(false, false, Some("Claude Code")),
            &linux(),
            &mut consola,
            &mut Vec::new(),
            claves::generar,
            &sin_lector,
        );
        assert_eq!(primera, 0);
        let antes = clave_de(&rutas);
        let mut consola = ConsolaDePrueba::nueva(false, vec![]);
        let mut salida = Vec::new();
        let segunda = config_con(
            &rutas,
            &ParaConfig::Generica(ArgumentosConfig {
                nombre: None,
                rehacer: false,
                si: false,
            }),
            &linux(),
            &mut consola,
            &mut salida,
            claves::generar,
            &sin_lector,
        );
        assert_eq!(segunda, 0, "{:?}", consola.avisos);
        assert_eq!(clave_de(&rutas), antes, "no se rehace sin --rehacer");
        assert_eq!(tipos_del_registro(&rutas).len(), 1, "solo la creación");
        let bloque = String::from_utf8(salida).unwrap();
        let valor: serde_json::Value = serde_json::from_str(&bloque).unwrap();
        assert_eq!(
            valor["mcpServers"]["magi"]["env"]["MAGI_AGENTE_NOMBRE"],
            "agente"
        );
        assert!(!consola
            .avisos
            .iter()
            .any(|aviso| aviso.contains("Clave de agentes")));
        // Los consejos del genérico, por la salida de errores.
        assert!(consola.avisos.join("\n").contains("magi agente comprobar"));
    }

    #[test]
    fn config_con_rehacer_y_si_cambia_la_clave_y_lo_anota() {
        let (_temporal, rutas) = montar();
        let mut consola = ConsolaDePrueba::nueva(false, vec![]);
        assert_eq!(
            config_con(
                &rutas,
                &orden(false, false, None),
                &linux(),
                &mut consola,
                &mut Vec::new(),
                claves::generar,
                &sin_lector,
            ),
            0
        );
        let (hash_viejo, _) = clave_de(&rutas);
        let mut consola = ConsolaDePrueba::nueva(false, vec![]);
        let codigo = config_con(
            &rutas,
            &orden(true, true, None),
            &linux(),
            &mut consola,
            &mut Vec::new(),
            claves::generar,
            &sin_lector,
        );
        assert_eq!(codigo, 0, "{:?}", consola.avisos);
        assert!(consola.preguntas.is_empty(), "con --si no se pregunta");
        let (hash, fichero) = clave_de(&rutas);
        assert_ne!(hash, hash_viejo);
        assert_eq!(
            hash.as_deref(),
            Some(claves::hash_de(&fichero.clone().unwrap()).as_str())
        );
        let registro = tipos_del_registro(&rutas);
        assert_eq!(registro.len(), 2, "{registro:?}");
        assert_eq!(registro[1].0, crate::registro::CLAVE_AGENTES_CAMBIADA);
        assert!(consola.avisos.join("\n").contains("rehecha"));
    }

    #[test]
    fn config_con_rehacer_pregunta_y_solo_una_s_o_un_si_siguen_adelante() {
        for (respuesta, sigue) in [
            (Ok("s\n".to_string()), true),
            (Ok("SI\n".to_string()), true),
            (Ok("\n".to_string()), false),
            (Ok("n\n".to_string()), false),
            (Ok("quizá\n".to_string()), false),
            (Err(ErrorEntrada::Cancelada), false),
            (Err(ErrorEntrada::Terminal("roto".into())), false),
        ] {
            let (_temporal, rutas) = montar();
            let mut consola = ConsolaDePrueba::nueva(false, vec![]);
            config_con(
                &rutas,
                &orden(false, false, None),
                &linux(),
                &mut consola,
                &mut Vec::new(),
                claves::generar,
                &sin_lector,
            );
            let antes = clave_de(&rutas);
            let mut consola = ConsolaDePrueba::nueva(true, vec![respuesta.clone()]);
            let mut salida = Vec::new();
            let codigo = config_con(
                &rutas,
                &orden(true, false, None),
                &linux(),
                &mut consola,
                &mut salida,
                claves::generar,
                &sin_lector,
            );
            assert_eq!(consola.preguntas.len(), 1, "{respuesta:?}");
            assert!(
                consola.preguntas[0].contains("[s/N]")
                    && consola.preguntas[0].contains("deja de valer")
                    && consola.preguntas[0].contains("todos los agentes"),
                "{:?}",
                consola.preguntas
            );
            if sigue {
                assert_eq!(codigo, 0, "{respuesta:?}");
                assert_ne!(clave_de(&rutas), antes);
                assert!(!salida.is_empty());
            } else {
                assert_eq!(codigo, 1, "{respuesta:?}");
                assert_eq!(clave_de(&rutas), antes, "{respuesta:?}");
                assert!(salida.is_empty(), "sin confirmar no sale ningún bloque");
            }
        }
    }

    #[test]
    fn config_con_rehacer_sin_terminal_y_sin_si_no_pregunta_ni_crea_nada() {
        let (_temporal, rutas) = montar();
        let mut consola = ConsolaDePrueba::nueva(false, vec![Ok("s\n".into())]);
        let mut salida = Vec::new();
        let codigo = config_con(
            &rutas,
            &orden(true, false, None),
            &linux(),
            &mut consola,
            &mut salida,
            claves::generar,
            &sin_lector,
        );
        assert_eq!(codigo, 1);
        assert!(consola.preguntas.is_empty());
        assert!(salida.is_empty());
        assert!(!rutas.base_datos().exists(), "ni se abre la base");
        assert_eq!(clave_de(&rutas), (None, None));
        let avisos = consola.avisos.join("\n");
        assert!(avisos.contains("--si"), "{avisos}");
        assert!(avisos.contains("No se ha cambiado nada"), "{avisos}");
    }

    #[test]
    fn config_con_un_fallo_del_generador_no_deja_nada() {
        let (_temporal, rutas) = montar();
        let mut consola = ConsolaDePrueba::nueva(false, vec![]);
        let mut salida = Vec::new();
        let codigo = config_con(
            &rutas,
            &orden(false, false, None),
            &linux(),
            &mut consola,
            &mut salida,
            || Err("sin aleatoriedad".to_string()),
            &sin_lector,
        );
        assert_eq!(codigo, 1);
        assert!(salida.is_empty());
        assert_eq!(clave_de(&rutas), (None, None));
        assert!(consola.avisos.join("\n").contains("sin aleatoriedad"));
    }

    /// Pone una carpeta con algo dentro en lugar de `agentes.clave`: el
    /// `rename` del temporal falla.
    fn estorbar_el_fichero(rutas: &Rutas) {
        let fichero = clave::ruta(rutas);
        let _ = std::fs::remove_file(&fichero);
        std::fs::create_dir_all(&fichero).unwrap();
        std::fs::write(fichero.join("algo"), b"estorbo").unwrap();
    }

    /// Las filas de REGISTRO de la clave con su resultado.
    fn registro_con_resultado(rutas: &Rutas) -> Vec<(String, String, String)> {
        let almacen = crate::almacen::abrir(&rutas.base_datos()).unwrap();
        let mut sentencia = almacen
            .conexion()
            .prepare(
                "SELECT tipo, detalle, resultado FROM REGISTRO WHERE tipo LIKE 'clave_agentes%' \
                 ORDER BY id",
            )
            .unwrap();
        let filas = sentencia
            .query_map([], |fila| Ok((fila.get(0)?, fila.get(1)?, fila.get(2)?)))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        filas
    }

    /// `config claude` (con `--rehacer --si` si `rehacer`) sobre `rutas`.
    fn config_sin_preguntar(rutas: &Rutas, rehacer: bool) -> (i32, String, Vec<u8>) {
        let mut consola = ConsolaDePrueba::nueva(false, vec![]);
        let mut salida = Vec::new();
        let codigo = config_con(
            rutas,
            &orden(rehacer, rehacer, None),
            &linux(),
            &mut consola,
            &mut salida,
            claves::generar,
            &sin_lector,
        );
        (codigo, consola.avisos.join("\n"), salida)
    }

    #[test]
    fn si_no_se_puede_colocar_el_fichero_al_rehacer_no_se_cambia_nada_de_verdad() {
        let (_temporal, rutas) = montar();
        assert_eq!(config_sin_preguntar(&rutas, false).0, 0);
        let fila = crate::almacen::abrir(&rutas.base_datos())
            .unwrap()
            .clave_agentes()
            .unwrap()
            .unwrap();
        estorbar_el_fichero(&rutas);
        let (codigo, avisos, salida) = config_sin_preguntar(&rutas, true);
        assert_eq!(codigo, 1, "{avisos}");
        assert!(salida.is_empty(), "sin bloque");
        assert!(avisos.contains("No se ha cambiado nada"), "{avisos}");
        assert!(avisos.contains("queda como estaba"), "{avisos}");
        // Y es verdad: la fila es la de antes y no se anota ningún cambio.
        let ahora = crate::almacen::abrir(&rutas.base_datos())
            .unwrap()
            .clave_agentes()
            .unwrap()
            .unwrap();
        assert_eq!(ahora, fila);
        let registro = registro_con_resultado(&rutas);
        assert_eq!(registro.len(), 1, "solo la creación: {registro:?}");
    }

    #[test]
    fn si_tampoco_se_puede_volver_atras_se_anota_con_error_y_se_dice_que_la_anterior_no_vale() {
        let (_temporal, rutas) = montar();
        assert_eq!(config_sin_preguntar(&rutas, false).0, 0);
        let (hash_viejo, _) = clave_de(&rutas);
        estorbar_el_fichero(&rutas);
        // Deja la primera escritura (no borra) e impide la vuelta atrás.
        crate::almacen::abrir(&rutas.base_datos())
            .unwrap()
            .conexion()
            .execute_batch(
                "CREATE TRIGGER impedir_vuelta BEFORE DELETE ON CLAVE_AGENTES \
                   BEGIN SELECT RAISE(ABORT, 'fallo de prueba'); END;",
            )
            .unwrap();
        let (codigo, avisos, salida) = config_sin_preguntar(&rutas, true);
        assert_eq!(codigo, 1, "{avisos}");
        assert!(salida.is_empty(), "sin bloque");
        assert!(!avisos.contains("No se ha cambiado nada"), "{avisos}");
        assert!(
            avisos.contains("la clave anterior ya no vale para ningún agente"),
            "{avisos}"
        );
        assert!(avisos.contains("--rehacer"), "{avisos}");
        let (hash, _) = clave_de(&rutas);
        assert_ne!(hash, hash_viejo, "la clave sí cambió en MAGI");
        // REGISTRO lo dice, con el error y sin la clave.
        let registro = registro_con_resultado(&rutas);
        assert_eq!(registro.len(), 2, "{registro:?}");
        let (tipo, detalle, resultado) = &registro[1];
        assert_eq!(tipo, crate::registro::CLAVE_AGENTES_CAMBIADA);
        assert_eq!(resultado, "error");
        assert!(detalle.starts_with("prefijo magi_ag_"), "{detalle}");
        assert!(
            detalle.ends_with(" · no se pudo colocar agentes.clave"),
            "{detalle}"
        );
        // Solo el prefijo y el motivo corto: ni rutas ni el error del sistema.
        assert_eq!(
            detalle.len(),
            "prefijo ".len() + 12 + " · no se pudo colocar agentes.clave".len()
        );
    }

    #[test]
    fn en_macos_el_bloque_lleva_la_clave_del_fichero_o_falla_con_su_motivo() {
        let (_temporal, rutas) = montar();
        let macos = EntornoConfig::vacio(config_claude::Plataforma::MacOs);
        let mut consola = ConsolaDePrueba::nueva(false, vec![]);
        let mut salida = Vec::new();
        let codigo = config_con(
            &rutas,
            &orden(false, false, None),
            &macos,
            &mut consola,
            &mut salida,
            claves::generar,
            &clave::leer,
        );
        assert_eq!(codigo, 0, "{:?}", consola.avisos);
        let (_, fichero) = clave_de(&rutas);
        let bloque = String::from_utf8(salida).unwrap();
        assert_eq!(bloque.matches(&fichero.unwrap()).count(), 1, "{bloque}");
        // Un fichero que no se puede leer: error con el motivo y sin bloque.
        let mut consola = ConsolaDePrueba::nueva(false, vec![]);
        let mut salida = Vec::new();
        let codigo = config_con(
            &rutas,
            &orden(false, false, None),
            &macos,
            &mut consola,
            &mut salida,
            claves::generar,
            &|_| Err(MotivoSinClave::PermisosAbiertos),
        );
        assert_eq!(codigo, 1);
        assert!(salida.is_empty());
        let avisos = consola.avisos.join("\n");
        assert!(avisos.contains("debe ser 600"), "{avisos}");
        assert!(avisos.contains("--rehacer"), "{avisos}");
    }

    #[test]
    fn un_fichero_de_clave_que_falta_se_avisa_aunque_el_bloque_no_la_lleve() {
        let (_temporal, rutas) = montar();
        let mut consola = ConsolaDePrueba::nueva(false, vec![]);
        config_con(
            &rutas,
            &orden(false, false, None),
            &linux(),
            &mut consola,
            &mut Vec::new(),
            claves::generar,
            &sin_lector,
        );
        std::fs::remove_file(clave::ruta(&rutas)).unwrap();
        let mut consola = ConsolaDePrueba::nueva(false, vec![]);
        let codigo = config_con(
            &rutas,
            &orden(false, false, None),
            &linux(),
            &mut consola,
            &mut Vec::new(),
            claves::generar,
            &sin_lector,
        );
        assert_eq!(codigo, 0);
        let avisos = consola.avisos.join("\n");
        assert!(
            avisos.contains("agentes.clave no existe") && avisos.contains("--rehacer"),
            "{avisos}"
        );
    }

    #[test]
    fn la_clave_escrita_se_dice_sin_la_clave() {
        let creada = ClaveEscrita {
            prefijo: "magi_ag_AbCd".into(),
            cambio: CambioClave::Creada,
        };
        let texto = texto_de_clave_escrita(&creada, std::path::Path::new("/x/agentes.clave"));
        assert!(texto.contains("creada (magi_ag_AbCd…)") && texto.contains("/x/agentes.clave"));
        let cambiada = ClaveEscrita {
            prefijo: "magi_ag_EfGh".into(),
            cambio: CambioClave::Cambiada,
        };
        let texto = texto_de_clave_escrita(&cambiada, std::path::Path::new("/x"));
        assert!(texto.contains("rehecha (magi_ag_EfGh…)") && texto.contains("ya no vale"));
    }
}
