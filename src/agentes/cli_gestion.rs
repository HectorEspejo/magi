//! `magi agentes`: la gestión de los agentes de IA por línea de órdenes, para
//! la persona (informe de la Fase 18, §4.5, §5.5 y D482). `magi agente` (sin
//! «s»), que es lo que usa el agente, vive en `cli.rs`.
//!
//! - **`magi agentes [--json]`**: las fichas de los agentes (con el prefijo de
//!   su clave, nunca la clave ni su huella), los permisos vigentes con lo que
//!   les falta para caducar y las peticiones que esperan aprobación o corren
//!   ahora. Las dos primeras salen de `magi.db`; las peticiones, del servidor
//!   de sesiones (tras la `Bienvenida` llega `peticiones_agente`). Sin
//!   servidor arrancado no se arranca ninguno y se dice «el servidor no está
//!   arrancado: sin peticiones que mostrar»: no es un error.
//! - **`magi agentes cortar`**: lo mismo que `X` en la vista Agentes, sin
//!   confirmación (D482): retira todos los permisos vigentes
//!   (`retirado_por = corte`), manda `CortarAgentes` al servidor si lo hay
//!   (con 5 s de plazo) y anota `agentes_cortados` en REGISTRO cuando el efecto
//!   ya se produjo. Sin servidor, o sin respuesta, los permisos se retiran
//!   igual y lo dice.
//! - **`magi agentes config claude|generica <nombre> [--si]`**: rehace la
//!   clave del agente (tras confirmarlo en el terminal; `--si` no pregunta) y
//!   escribe en la salida estándar el bloque de configuración para conectarlo
//!   (informe §5.5 y §7.11, en `config_claude.rs`). La clave anterior deja de
//!   valer al momento y la nueva solo sale dentro del bloque, por la salida
//!   estándar: nunca por la de errores, ni al log, ni a REGISTRO (que anota
//!   `agente_clave_cambiada` con el prefijo, cuando la clave ya está
//!   cambiada). No habla con el servidor ni con la puerta, y tampoco lee
//!   `MAGI_AGENTE_CLAVE`: la puerta recompara el hash en cada petición.
//!
//! `magi agentes` y `cortar` hablan con el servidor por el socket de siempre
//! (`servidor.sock`, protocolo de las ventanas) y **nunca por la puerta de los
//! agentes ni con la clave de ningún agente**: aunque `MAGI_AGENTE_CLAVE`
//! esté en el entorno, ni se lee. Nada de lo que llega del servidor se pinta sin
//! sanear (caracteres de control y marcas que reordenan el texto) ni sin tope.
//!
//! # Códigos de salida
//!
//! | Orden | Código | Cuándo |
//! |---|---|---|
//! | `magi agentes` | 0 | Se leyó `magi.db`; sin servidor arrancado también es 0 |
//! | `magi agentes` | 1 | No se pudo leer `magi.db`, o hay servidor y no se le pudo preguntar (otra versión, sin respuesta en 5 s) |
//! | `magi agentes cortar` | 0 | Se retiraron los permisos (también si no había ninguno; si el servidor no respondió, lo dice en la salida de error) |
//! | `magi agentes cortar` | 1 | No se pudieron retirar los permisos |
//! | `magi agentes config …` | 0 | Se rehízo la clave y se escribió el bloque |
//! | `magi agentes config …` | 1 | Cualquier otra cosa: nombre no válido, agente inexistente o retirado, sin terminal y sin `--si`, respuesta que no es «s», base de datos no disponible o no se pudo escribir el bloque (en este último caso la clave YA se rehízo y lo dice) |
//!
//! # Salida JSON de `magi agentes --json`
//!
//! Un objeto con tres listas, en este orden. Los campos de cada objeto, y su
//! orden, son estables: solo se añaden campos al final. Todas las horas son
//! segundos Unix (como `magi sesiones --json`) o `null` si no se entienden.
//! Nunca sale una clave, su huella ni nada del inventario que no sea el
//! nombre de un host o de un grupo.
//!
//! **`agentes`**, una ficha por agente (retiradas incluidas), por antigüedad:
//!
//! | Campo | Tipo | Significado |
//! |---|---|---|
//! | `nombre` | texto | Nombre del agente (`^[a-z0-9][a-z0-9-]{0,31}$`) |
//! | `nota` | texto | Nota de la ficha (vacía si no tiene) |
//! | `prefijo` | texto | Los 12 primeros caracteres de su clave (`magi_ag_…`), para reconocerla |
//! | `estado` | texto | `activo` o `retirado` |
//! | `creada_en` | entero o `null` | Cuándo se creó la ficha |
//! | `retirada_en` | entero o `null` | Cuándo se retiró (`null` si está activa) |
//!
//! **`permisos`**, solo los vigentes (ni retirados ni caducados), por agente:
//!
//! | Campo | Tipo | Significado |
//! |---|---|---|
//! | `agente` | texto | Nombre del agente |
//! | `nivel` | texto | `mirar`, `operar` o `shell` |
//! | `destinos` | lista | Cada destino es `{"tipo": "host"\|"grupo"\|"etiqueta", "nombre": …}`; vacía si el host o el grupo se borraron (el permiso no cubre nada) |
//! | `sensibles` | booleano | Cubre también ficheros sensibles |
//! | `caduca_en` | entero o `null` | Cuándo caduca |
//! | `falta_seg` | entero | Segundos que le quedan (siempre mayor que 0) |
//!
//! **`peticiones`**, las que esperan aprobación o corren ahora, de la más
//! antigua a la más nueva, o `null` si no se pudo preguntar al servidor (no
//! hay servidor arrancado o no contestó; nunca una lista vacía en su lugar):
//!
//! | Campo | Tipo | Significado |
//! |---|---|---|
//! | `id` | entero | Id de la petición (el que el agente usa con `esperar`) |
//! | `agente` | texto | Quién la pide |
//! | `host` | texto | Nombre del host en el inventario |
//! | `herramienta` | texto | `ejecutar`, `escribir_fichero`, `accion_servicio` o `lanzar_snippet` |
//! | `nivel` | texto | Nivel del agente en ese host |
//! | `estado` | texto | `pendiente` o `en_curso` |
//! | `resumen` | texto | El objetivo en una línea, ya saneado y tapado por el servidor |
//! | `creada_en` | entero | Cuándo se pidió |
//! | `caduca_en` | entero | Cuándo caduca la espera de la aprobación |
//! | `delibera` | booleano | Pasa por la deliberación de MAGI |
//! | `sudo` | texto | `no`, `sin_clave` o `con_clave` |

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
use zeroize::Zeroizing;

use crate::agentes::claves::{self, ClaveGenerada};
use crate::agentes::config_claude::{self, EntornoConfig, CONSEJO_GENERICO};
use crate::agentes::peticiones::{InfoPeticionAgente, NecesidadSudo};
use crate::agentes::protocolo::EstadoPeticion;
use crate::almacen::agentes::{Agente, DestinoPermiso, PermisoAgente};
use crate::app::agentes::es_marca_peligrosa;
use crate::config::Rutas;
use crate::llavero_cli::{Consola, ConsolaTerminal, ErrorEntrada};
use crate::modelo::{Grupo, Host, ResultadoRegistro};
use crate::protocolo::{
    self, LinesCodec, MensajeCliente, MensajeServidor, RANGO_AGENTES, VERSION_PROTOCOLO,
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

/// Cuántas peticiones se enseñan como mucho (el servidor ya acota las
/// pendientes por agente; esto es un tope de lo que se acepta de fuera).
const TOPE_PETICIONES: usize = 1000;

/// Ancho del resumen de una petición en la tabla de texto.
const ANCHO_RESUMEN: usize = 80;

/// La frase de «sin servidor» de las peticiones. Es una constante porque la
/// prueban los tests y la citan el manual y `--help`.
pub const SIN_SERVIDOR: &str = "el servidor no está arrancado: sin peticiones que mostrar";

/// Las subórdenes de `magi agentes`. Sin subórden, lista.
#[derive(Debug, Clone, Subcommand, PartialEq, Eq)]
pub enum OrdenAgentes {
    /// Corta todo: retira los permisos vigentes y corta lo pendiente y lo que
    /// corre, sin pedir confirmación.
    ///
    /// Es el freno de emergencia, lo mismo que X en la vista Agentes (F11).
    /// Solo retira acceso: no borra ninguna ficha ni nada de lo tuyo. Lo que
    /// estaba en marcha en un host se corta como si se cayera la red. Sin
    /// servidor de sesiones (o si no responde en 5 s), los permisos se retiran
    /// igual y lo dice. Anota «agentes_cortados» en el registro. Código de
    /// salida 0 si retiró los permisos (aunque no hubiera ninguno), 1 si no
    /// pudo.
    Cortar,
    /// Rehace la clave de un agente y escribe el bloque de configuración para
    /// conectarlo.
    ///
    /// Es lo que da la vista Agentes (F11) al crear un agente o al rehacer su
    /// clave con R, desde la línea de órdenes: la clave solo se ve una vez, así
    /// que cada vez que la necesites se rehace. «claude» escribe la orden
    /// «claude mcp add» y los ajustes del sandbox para ~/.claude/settings.json;
    /// «generica» escribe el bloque «mcpServers» que entienden casi todos los
    /// clientes MCP. MAGI no escribe la configuración de ninguna otra
    /// aplicación: tú aplicas el bloque.
    ///
    /// Rehacer la clave es inmediato: la anterior deja de valer en su siguiente
    /// petición, también para un agente que esté conectado ahora. Por eso
    /// pregunta antes en el terminal («¿Seguir? [s/N]»); con --si no pregunta, y
    /// sin terminal y sin --si no hace nada y sale con 1. La clave sale solo
    /// dentro del bloque, por la salida estándar (si la rediriges a un fichero,
    /// que no lo lea nadie más, y bórralo al aplicarlo): nunca por la salida de
    /// errores, ni al log, ni al registro, que anota «agente_clave_cambiada» con
    /// su prefijo. MAGI no guarda la clave y no se puede volver a ver.
    ///
    /// Códigos de salida: 0 si escribió el bloque; 1 en cualquier otro caso
    /// (nombre no válido, agente inexistente o retirado, sin terminal y sin
    /// --si, una respuesta que no es «s», la base de datos no disponible o no
    /// se pudo escribir en la salida estándar; en este último caso la clave ya
    /// se rehízo y lo dice).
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
    /// La orden lleva primero los «--env» y después «--scope user --transport
    /// stdio», el nombre «magi» y «-- magi mcp». Los ajustes activan el sandbox
    /// sin arrancar sin él ni reintentar fuera, y le niegan ~/.ssh, las
    /// carpetas de MAGI, el bus de sesión, las carpetas de control del llavero
    /// que existan y el agente SSH. En Linux no se abre ningún socket Unix: el
    /// agente usa MCP; y el bloque recomienda instalar el filtro seccomp del
    /// sandbox (@anthropic-ai/sandbox-runtime), que es el que bloquea los
    /// sockets Unix. En macOS se añade la puerta de los agentes a
    /// «allowUnixSockets» y la clave a «env», para que «magi agente» funcione
    /// dentro. Después de aplicarlo, reinicia Claude Code y pide al agente que
    /// ejecute «magi agente comprobar».
    Claude(ArgumentosConfig),
    /// Bloque «mcpServers» genérico para otros clientes MCP.
    ///
    /// Por la salida estándar sale solo el JSON (redirigible a un fichero); los
    /// tres consejos de aislamiento (que el agente no lea ~/.ssh ni las
    /// carpetas de MAGI ni llegue al socket de siempre, y que lo compruebe con
    /// «magi agente comprobar») salen por la salida de errores.
    Generica(ArgumentosConfig),
}

/// Los argumentos de `magi agentes config claude|generica`.
#[derive(Debug, Clone, Args, PartialEq, Eq)]
pub struct ArgumentosConfig {
    /// Nombre del agente: el que enseña «magi agentes» (de 1 a 32 caracteres:
    /// letras minúsculas sin acentos, cifras y guiones).
    #[arg(value_name = "NOMBRE")]
    pub nombre: String,
    /// No preguntar: rehace la clave sin pedir confirmación.
    ///
    /// Sin esta opción la orden pregunta en el terminal; sin terminal no hace
    /// nada.
    #[arg(long)]
    pub si: bool,
}

// ------------------------------------------------------------------ el modelo

/// Una ficha en `magi agentes`. Nunca lleva la clave ni su huella: solo su
/// prefijo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FilaAgente {
    pub nombre: String,
    pub nota: String,
    pub prefijo: String,
    /// `activo` o `retirado`.
    pub estado: &'static str,
    pub creada_en: Option<i64>,
    pub retirada_en: Option<i64>,
}

/// Un destino de un permiso, tal como se escribe en la vista (el texto) y como
/// lo lee un script (el tipo y el nombre por separado).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FilaDestino {
    /// `host`, `grupo` o `etiqueta`.
    pub tipo: &'static str,
    pub nombre: String,
}

/// Un permiso vigente en `magi agentes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FilaPermiso {
    pub agente: String,
    pub nivel: String,
    pub destinos: Vec<FilaDestino>,
    pub sensibles: bool,
    pub caduca_en: Option<i64>,
    pub falta_seg: i64,
}

/// Una petición de agente en `magi agentes`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FilaPeticion {
    pub id: u64,
    pub agente: String,
    pub host: String,
    pub herramienta: String,
    pub nivel: String,
    /// `pendiente` o `en_curso`.
    pub estado: &'static str,
    pub resumen: String,
    pub creada_en: i64,
    pub caduca_en: i64,
    pub delibera: bool,
    /// `no`, `sin_clave` o `con_clave`.
    pub sudo: &'static str,
}

/// Todo lo que enseña `magi agentes`. Es también el objeto de `--json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Vista {
    pub agentes: Vec<FilaAgente>,
    pub permisos: Vec<FilaPermiso>,
    /// `None` si no se pudo preguntar al servidor (sale `null`).
    pub peticiones: Option<Vec<FilaPeticion>>,
    /// Por qué no hay peticiones, para la salida de texto. No se serializa.
    #[serde(skip)]
    pub motivo_sin_peticiones: Option<String>,
}

/// Una ficha con todos sus permisos, tal como salen del almacén.
#[derive(Debug, Clone)]
pub struct FichaConPermisos {
    pub agente: Agente,
    pub permisos: Vec<PermisoAgente>,
}

/// Lo que se lee de `magi.db` para armar la vista.
#[derive(Debug, Clone)]
pub struct LecturaAlmacen {
    pub fichas: Vec<FichaConPermisos>,
    pub hosts: Vec<Host>,
    pub grupos: Vec<Grupo>,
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

/// Arma lo que enseña `magi agentes`.
///
/// `ahora` es la hora de este equipo en el formato de las fechas del almacén
/// (`fecha_ahora()`). `peticiones` es lo que dijo el servidor, o `None` si no
/// se pudo preguntar, con su motivo en `motivo`. Los permisos de una ficha
/// retirada no salen (retirar la ficha los retira en su transacción, pero un
/// permiso vigente de una ficha retirada no autoriza nada), y un `ahora` que
/// no se entiende no deja ningún permiso vigente.
#[must_use]
pub fn armar(
    lectura: &LecturaAlmacen,
    peticiones: Option<&[InfoPeticionAgente]>,
    motivo: Option<&str>,
    ahora: &str,
) -> Vista {
    let ahora_epoca = epoca(ahora).unwrap_or_default();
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

    let agentes = lectura
        .fichas
        .iter()
        .map(|ficha| FilaAgente {
            nombre: limpio(&ficha.agente.nombre),
            nota: limpio(&ficha.agente.nota),
            prefijo: limpio(&ficha.agente.clave_prefijo),
            estado: if ficha.agente.esta_retirada() {
                "retirado"
            } else {
                "activo"
            },
            creada_en: epoca(&ficha.agente.creado_en),
            retirada_en: ficha.agente.retirado_en.as_deref().and_then(epoca),
        })
        .collect();

    let mut permisos: Vec<(i64, FilaPermiso)> = Vec::new();
    for ficha in lectura
        .fichas
        .iter()
        .filter(|ficha| !ficha.agente.esta_retirada())
    {
        for permiso in ficha
            .permisos
            .iter()
            .filter(|permiso| permiso.vigente(ahora))
        {
            let caduca_en = epoca(&permiso.caduca_en);
            permisos.push((
                permiso.id,
                FilaPermiso {
                    agente: limpio(&ficha.agente.nombre),
                    nivel: permiso.nivel.como_texto().to_string(),
                    destinos: permiso
                        .destinos
                        .iter()
                        .map(|destino| fila_de_destino(destino, &hosts, &grupos))
                        .collect(),
                    sensibles: permiso.sensibles,
                    caduca_en,
                    falta_seg: caduca_en.map_or(0, |caduca| caduca.saturating_sub(ahora_epoca)),
                },
            ));
        }
    }
    permisos.sort_by(|a, b| (&a.1.agente, a.0).cmp(&(&b.1.agente, b.0)));

    Vista {
        agentes,
        permisos: permisos.into_iter().map(|(_, fila)| fila).collect(),
        peticiones: peticiones.map(|lista| {
            lista
                .iter()
                .take(TOPE_PETICIONES)
                .map(fila_de_peticion)
                .collect()
        }),
        motivo_sin_peticiones: motivo.map(limpio),
    }
}

fn fila_de_destino(
    destino: &DestinoPermiso,
    hosts: &HashMap<i64, &str>,
    grupos: &HashMap<i64, &str>,
) -> FilaDestino {
    match destino {
        DestinoPermiso::Host(id) => FilaDestino {
            tipo: "host",
            nombre: hosts
                .get(id)
                .map_or_else(|| format!("#{id}"), |nombre| limpio(nombre)),
        },
        DestinoPermiso::Grupo(id) => FilaDestino {
            tipo: "grupo",
            nombre: grupos
                .get(id)
                .map_or_else(|| format!("#{id}"), |nombre| limpio(nombre)),
        },
        DestinoPermiso::Etiqueta(etiqueta) => FilaDestino {
            tipo: "etiqueta",
            nombre: limpio(etiqueta),
        },
    }
}

fn fila_de_peticion(info: &InfoPeticionAgente) -> FilaPeticion {
    FilaPeticion {
        id: info.id,
        agente: limpio(&info.agente),
        host: limpio(&info.host),
        herramienta: limpio(&info.herramienta),
        // CONTRATO-S1-C: la columna pasa a ser `modo`.
        nivel: limpio(&info.modo),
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

/// Cómo se escribe un destino en la tabla: «web-01», «grupo produccion» o
/// «etiq. staging».
fn destino_en_texto(destino: &FilaDestino) -> String {
    match destino.tipo {
        "grupo" => format!("grupo {}", destino.nombre),
        "etiqueta" => format!("etiq. {}", destino.nombre),
        _ => destino.nombre.clone(),
    }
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

/// La salida de texto de `magi agentes`: tres bloques (agentes, permisos
/// vigentes y peticiones), sin colores ni secuencias de escape. `ahora` es la
/// hora de este equipo en segundos Unix, para decir cuánto falta.
#[must_use]
pub fn texto(vista: &Vista, ahora: i64) -> String {
    let mut salida = String::new();

    // Agentes.
    let activos = vista
        .agentes
        .iter()
        .filter(|fila| fila.estado == "activo")
        .count();
    let retirados = vista.agentes.len() - activos;
    if vista.agentes.is_empty() {
        salida.push_str("Agentes: 0\n");
        salida.push_str("  sin agentes: crea uno desde la TUI (F11, n), que te da su clave\n");
    } else {
        salida.push_str(&format!(
            "Agentes: {} ({}, {})\n",
            vista.agentes.len(),
            plural(activos, "activo", "activos"),
            plural(retirados, "retirado", "retirados"),
        ));
        let filas: Vec<Vec<String>> = vista
            .agentes
            .iter()
            .map(|fila| {
                vec![
                    fila.nombre.clone(),
                    fila.estado.to_string(),
                    fila.prefijo.clone(),
                    fecha_corta(fila.creada_en),
                    fila.nota.clone(),
                ]
            })
            .collect();
        salida.push_str(&tabla(
            &["AGENTE", "ESTADO", "CLAVE", "CREADA", "NOTA"],
            &filas,
        ));
    }

    // Permisos vigentes.
    salida.push('\n');
    salida.push_str(&format!("Permisos vigentes: {}\n", vista.permisos.len()));
    if vista.permisos.is_empty() {
        salida.push_str("  sin permisos vigentes: da uno desde la TUI (F11, p)\n");
    } else {
        let filas: Vec<Vec<String>> = vista
            .permisos
            .iter()
            .map(|fila| {
                vec![
                    fila.agente.clone(),
                    fila.nivel.clone(),
                    format!("en {}", duracion(fila.falta_seg)),
                    if fila.sensibles { "sí" } else { "no" }.to_string(),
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
        salida.push_str(&tabla(
            &["AGENTE", "NIVEL", "CADUCA", "SENSIBLES", "DESTINOS"],
            &filas,
        ));
    }

    // Peticiones.
    salida.push('\n');
    match &vista.peticiones {
        None => {
            salida.push_str("Peticiones: sin comprobar\n");
            salida.push_str(&format!(
                "  {}\n",
                vista
                    .motivo_sin_peticiones
                    .as_deref()
                    .unwrap_or(SIN_SERVIDOR)
            ));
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
                        if fila.delibera {
                            notas.push("deliberación");
                        }
                        match fila.sudo {
                            "sin_clave" => notas.push("sudo"),
                            "con_clave" => notas.push("sudo con clave"),
                            _ => {}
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
                            fila.nivel.clone(),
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
                        "NIVEL",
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

/// Lo que pasó al cortar en el servidor.
pub type ResultadoCorte = Contestacion<(u32, u32)>;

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

/// Las peticiones de agente que tiene el servidor, sin arrancarlo.
pub async fn consultar_peticiones(rutas: &Rutas) -> Contestacion<Vec<InfoPeticionAgente>> {
    let fin = Instant::now() + PLAZO_SERVIDOR;
    match conectar(rutas, fin).await {
        Contestacion::Hecho(mut conexion) => {
            let peticiones = std::mem::take(&mut conexion.peticiones);
            cerrar(conexion).await;
            Contestacion::Hecho(peticiones)
        }
        Contestacion::SinServidor => Contestacion::SinServidor,
        Contestacion::NoContesta(motivo) => Contestacion::NoContesta(motivo),
    }
}

/// Manda `CortarAgentes` al servidor, sin arrancarlo, y espera
/// `AgentesCortados`: cuántas pendientes y cuántas en curso cortó.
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
                    // CONTRATO-S1-C: «Cortado: 2 modos (1 vía libre), …», con
                    // los modos quitados y `libres`.
                    Ok(MensajeServidor::AgentesCortados {
                        peticion_id,
                        pendientes,
                        en_curso,
                        ..
                    }) if peticion_id == PETICION_CORTE => {
                        break Contestacion::Hecho((pendientes, en_curso));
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
    cerrar(conexion).await;
    resultado
}

// ----------------------------------------------------------------- el corte

/// Lo que se retiró en `magi.db`: cuántos permisos, o por qué no se pudo.
pub type PermisosRetirados = Result<usize, String>;

/// La línea de lo que se cortó, para la salida estándar: «Cortado: 3
/// permisos, 2 pendientes, 1 en curso». Sin servidor o sin respuesta, solo lo
/// que se retiró (el motivo va a la salida de errores).
///
/// Si **no se pudieron retirar los permisos**, la línea empieza por «NO se
/// retiraron los permisos: <motivo>», como dice la vista con `X`: quien solo
/// mira la salida estándar (o redirige la de errores) no debe creer que el
/// freno de emergencia funcionó cuando los permisos siguen vigentes. Lo que sí
/// se cortó en el servidor va aparte, detrás.
#[must_use]
pub fn texto_del_corte(retirados: &PermisosRetirados, servidor: &ResultadoCorte) -> String {
    match retirados {
        Ok(permisos) => {
            let permisos = plural(*permisos, "permiso", "permisos");
            match servidor {
                Contestacion::Hecho((pendientes, en_curso)) => format!(
                    "Cortado: {permisos}, {}, {en_curso} en curso",
                    plural(*pendientes as usize, "pendiente", "pendientes"),
                ),
                Contestacion::SinServidor | Contestacion::NoContesta(_) => {
                    format!("Cortado: {permisos}")
                }
            }
        }
        Err(motivo) => {
            let primera = format!("NO se retiraron los permisos: {}", limpio(motivo));
            match servidor {
                Contestacion::Hecho((pendientes, en_curso)) => format!(
                    "{primera} · cortado en el servidor: {}, {en_curso} en curso",
                    plural(*pendientes as usize, "pendiente", "pendientes"),
                ),
                Contestacion::SinServidor | Contestacion::NoContesta(_) => primera,
            }
        }
    }
}

/// Lo que se avisa en la salida de errores de un corte que no fue completo:
/// los permisos que no se pudieron retirar y lo que el servidor no contestó.
#[must_use]
pub fn avisos_del_corte(retirados: &PermisosRetirados, servidor: &ResultadoCorte) -> Vec<String> {
    let mut avisos = Vec::new();
    if let Err(motivo) = retirados {
        avisos.push(format!("no se pudieron retirar los permisos: {motivo}"));
    }
    match servidor {
        Contestacion::Hecho(_) => {}
        Contestacion::SinServidor => avisos.push(
            "el servidor no está arrancado: no hay peticiones pendientes ni órdenes en curso que cortar."
                .to_string(),
        ),
        Contestacion::NoContesta(motivo) => avisos.push(format!(
            "no se pudo cortar en el servidor: {motivo}. Los permisos retirados ya no valen para ninguna petición nueva; para cortar lo que corre, ciérralo con «magi servidor parar»."
        )),
    }
    avisos
}

/// La fila de REGISTRO `agentes_cortados` y su resultado: lo mismo que anota
/// la vista con `X`, con el recuento de permisos retirados, de pendientes y de
/// en curso. Se anota con el efecto ya producido.
#[must_use]
pub fn detalle_del_registro(
    retirados: &PermisosRetirados,
    servidor: &ResultadoCorte,
) -> (String, ResultadoRegistro) {
    let permisos = match retirados {
        Ok(permisos) => format!("{permisos} permisos retirados"),
        Err(motivo) => format!("no se pudieron retirar los permisos: {}", limpio(motivo)),
    };
    let (parte_servidor, resultado) = match servidor {
        Contestacion::Hecho((pendientes, en_curso)) => (
            format!("{pendientes} pendientes y {en_curso} en curso cortadas"),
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
    let resultado = if retirados.is_err() {
        ResultadoRegistro::Error
    } else {
        resultado
    };
    (format!("{permisos} · {parte_servidor}"), resultado)
}

// ----------------------------------------------------------------- las órdenes

/// Lee de `magi.db` lo que enseña `magi agentes`, sin escribir nada.
pub fn leer_almacen(rutas: &Rutas) -> anyhow::Result<LecturaAlmacen> {
    let almacen = crate::almacen::abrir(&rutas.base_datos())?;
    let mut fichas = Vec::new();
    for agente in almacen.listar_agentes()? {
        // Los permisos de una ficha retirada ya están retirados: no se leen.
        let permisos = if agente.esta_retirada() {
            Vec::new()
        } else {
            almacen.listar_permisos_agente(agente.id)?
        };
        fichas.push(FichaConPermisos { agente, permisos });
    }
    let hosts = almacen.listar_hosts()?;
    let grupos = almacen.listar_grupos()?;
    almacen.cerrar()?;
    Ok(LecturaAlmacen {
        fichas,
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

/// Ejecuta `magi agentes [cortar] [--json]` y devuelve su código de salida.
pub async fn ejecutar(
    rutas: &Rutas,
    orden: Option<OrdenAgentes>,
    json_pedido: bool,
) -> anyhow::Result<i32> {
    match orden {
        None => listar(rutas, json_pedido).await,
        Some(OrdenAgentes::Cortar) => Ok(cortar(rutas).await),
        // Sin red: solo la base de datos y el terminal. Lo que espera a la
        // persona (la respuesta) bloquea este hilo, y no hay nada más que
        // atender.
        Some(OrdenAgentes::Config { para }) => Ok(escribir_config(rutas, &para)),
    }
}

/// `magi agentes [--json]`.
async fn listar(rutas: &Rutas, json_pedido: bool) -> anyhow::Result<i32> {
    let lectura = leer_almacen(rutas)?;
    let (peticiones, motivo, codigo) = match consultar_peticiones(rutas).await {
        Contestacion::Hecho(lista) => (Some(lista), None, 0),
        Contestacion::SinServidor => (None, Some(SIN_SERVIDOR.to_string()), 0),
        Contestacion::NoContesta(motivo) => {
            eprintln!("{}", limpio(&motivo));
            (None, Some(motivo), 1)
        }
    };
    let ahora = crate::modelo::fecha_ahora();
    let vista = armar(&lectura, peticiones.as_deref(), motivo.as_deref(), &ahora);
    if json_pedido {
        imprimir(&json(&vista));
    } else {
        imprimir(&texto(&vista, epoca(&ahora).unwrap_or_default()));
    }
    Ok(codigo)
}

/// `magi agentes cortar`: el freno de emergencia, sin confirmación. Se intenta
/// todo aunque algo falle: si no se pueden retirar los permisos, se corta en
/// el servidor igualmente (y viceversa).
async fn cortar(rutas: &Rutas) -> i32 {
    // (a) Los permisos primero: desde aquí, ninguna petición nueva (o por
    // aprobar) vale, y lo que corre se corta justo después.
    let almacen = crate::almacen::abrir(&rutas.base_datos());
    let retirados: PermisosRetirados = match &almacen {
        Ok(almacen) => almacen
            .cortar_permisos_agentes()
            .map_err(|error| limpio(&error.to_string())),
        Err(error) => Err(limpio(&format!("{error:#}"))),
    };
    // (b) Lo pendiente y lo que corre, en el servidor si lo hay.
    let servidor = cortar_en_servidor(rutas).await;

    imprimir(&format!("{}\n", texto_del_corte(&retirados, &servidor)));
    for aviso in avisos_del_corte(&retirados, &servidor) {
        eprintln!("{aviso}");
    }

    // (c) REGISTRO, con el efecto ya producido. Si no se pudieron retirar los
    // permisos y el servidor no cortó nada, no hubo efecto que anotar.
    let hubo_efecto =
        retirados.is_ok() || matches!(servidor, Contestacion::Hecho((p, c)) if p + c > 0);
    if let (Ok(almacen), true) = (almacen, hubo_efecto) {
        let (detalle, resultado) = detalle_del_registro(&retirados, &servidor);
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
    i32::from(retirados.is_err())
}

// ----------------------------------------------------------------- la config

/// ¿Es una respuesta afirmativa a «¿Seguir? [s/N]»? Solo «s», «si» y «sí», sin
/// importar mayúsculas ni espacios alrededor. Cualquier otra cosa, incluida la
/// línea vacía (la «N» mayúscula del aviso), es que no.
fn es_afirmativa(respuesta: &str) -> bool {
    matches!(respuesta.trim().to_lowercase().as_str(), "s" | "si" | "sí")
}

/// Un nombre que llega de fuera, listo para un mensaje: saneado y recortado
/// (puede ser cualquier cosa que alguien haya escrito en la línea de órdenes).
fn nombre_para_mensaje(nombre: &str) -> String {
    recortar(&limpio(nombre), 40)
}

/// La salida estándar como un `File` sobre un duplicado de su descriptor, y
/// solo si se puede escribir en ella. La `Stdout` de Rust da por buena (en
/// silencio) cualquier escritura que falle con «descriptor no válido»: una
/// salida abierta solo para leer (`1<&0`) se tragaría la clave sin ningún error,
/// y la clave no se vuelve a ver. Con el `File` el fallo es real, y mirar el
/// modo de acceso antes evita rehacer la clave para nada.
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

/// `magi agentes config claude|generica <nombre> [--si]` con el terminal, la
/// salida estándar, el entorno y el generador de claves del proceso.
fn escribir_config(rutas: &Rutas, para: &ParaConfig) -> i32 {
    let mut consola = ConsolaTerminal;
    // Antes de rehacer nada: una clave que no tiene dónde salir no se rehace.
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
        &claves::generar,
    )
}

/// El corazón de `magi agentes config`, con todo lo de fuera inyectado para
/// probarlo sin un terminal de verdad: la `consola` (la pregunta, por la
/// salida de errores, y los avisos), la `salida` donde va el bloque (la
/// estándar, que puede estar redirigida a un fichero), el `entorno` de la
/// plataforma y el `generador` de claves. Devuelve el código de salida: 0 si
/// escribió el bloque, 1 en cualquier otro caso.
///
/// El orden, que importa:
///
/// 1. El nombre se valida antes de abrir nada, y la ficha se busca en la base
///    (sin crearla si no existe): inexistente o retirada, error sin tocar nada.
/// 2. Sin `--si`, se pregunta en el terminal; sin terminal, es un error de uso
///    y no se cambia nada. Solo «s» o «si» siguen adelante.
/// 3. Se genera la clave y se cambia en una transacción, por el `id` de la
///    ficha que se miró antes de preguntar: si entre tanto se retiró, no se
///    cambia nada. Si falla, no hay clave nueva ni se dice que la haya.
/// 4. Con la clave ya cambiada, se anota `agente_clave_cambiada` en REGISTRO
///    (solo el prefijo, nunca la clave ni su huella). Si no se puede anotar, se
///    avisa y se sigue: la clave ya cambió y hay que entregarla.
/// 5. El bloque, con la clave, sale por `salida` y nada más que por ahí. Si no
///    se puede escribir, la clave YA cambió: se dice con todas las letras, y se
///    sale con 1.
pub fn config_con(
    rutas: &Rutas,
    para: &ParaConfig,
    entorno: &EntornoConfig,
    consola: &mut dyn Consola,
    salida: &mut dyn std::io::Write,
    generador: &dyn Fn() -> Result<ClaveGenerada, String>,
) -> i32 {
    let (generica, argumentos) = match para {
        ParaConfig::Claude(argumentos) => (false, argumentos),
        ParaConfig::Generica(argumentos) => (true, argumentos),
    };
    let nombre = argumentos.nombre.as_str();
    let visible = nombre_para_mensaje(nombre);

    // (1) El nombre y la ficha.
    if let Err(error) = crate::almacen::agentes::validar_nombre(nombre) {
        consola.avisar(&format!(
            "«{visible}» no es un nombre de agente válido: {}",
            limpio(&error.to_string())
        ));
        return 1;
    }
    let base = rutas.base_datos();
    if !base.exists() {
        // Sin base de datos no hay agentes; abrirla la crearía.
        consola.avisar(&format!(
            "no hay ningún agente llamado «{visible}»: todavía no hay ninguna ficha. Crea uno desde la TUI (F11, n)"
        ));
        return 1;
    }
    let almacen = match crate::almacen::abrir(&base) {
        Ok(almacen) => almacen,
        Err(error) => {
            consola.avisar(&format!(
                "no se pudo abrir la base de datos: {}",
                limpio(&format!("{error:#}"))
            ));
            return 1;
        }
    };
    let ficha = match almacen.agente_por_nombre(nombre) {
        Ok(Some(ficha)) => ficha,
        Ok(None) => {
            consola.avisar(&format!(
                "no hay ningún agente llamado «{visible}»: «magi agentes» enseña los que hay"
            ));
            return 1;
        }
        Err(error) => {
            consola.avisar(&format!(
                "no se pudo leer la ficha de «{visible}»: {}",
                limpio(&format!("{error:#}"))
            ));
            return 1;
        }
    };
    if ficha.esta_retirada() {
        consola.avisar(&format!(
            "«{visible}» está retirado: su ficha no se reactiva y no se le rehace la clave. Crea otro agente desde la TUI (F11, n)"
        ));
        return 1;
    }

    // (2) La confirmación.
    if !argumentos.si {
        if !consola.es_interactiva() {
            consola.avisar(&format!(
                "esto rehace la clave de «{visible}» y la anterior deja de valer al momento: hay que confirmarlo y aquí no hay un terminal con el que preguntar. No se ha cambiado nada. Repite la orden con --si para rehacerla sin preguntar"
            ));
            return 1;
        }
        let pregunta = format!(
            "Esto rehace la clave de «{visible}»: la anterior deja de valer al momento. ¿Seguir? [s/N] "
        );
        match consola.leer_linea(&pregunta) {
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

    // (3) La clave nueva, en la base.
    let nueva = match generador() {
        Ok(nueva) => nueva,
        Err(motivo) => {
            consola.avisar(&format!(
                "no se pudo generar la clave: {}. No se ha cambiado nada",
                limpio(&motivo)
            ));
            return 1;
        }
    };
    match almacen.cambiar_clave_agente(ficha.id, &nueva.hash, &nueva.prefijo) {
        Ok(true) => {}
        Ok(false) => {
            consola.avisar(&format!(
                "«{visible}» se ha retirado mientras tanto: no se ha cambiado nada"
            ));
            return 1;
        }
        Err(error) => {
            consola.avisar(&format!(
                "no se pudo cambiar la clave de «{visible}»: {}. No se ha cambiado nada",
                limpio(&format!("{error:#}"))
            ));
            return 1;
        }
    }

    // (4) REGISTRO, con el efecto ya producido y sin la clave.
    if let Err(error) = registro::anotar(
        almacen.conexion(),
        registro::AGENTE_CLAVE_CAMBIADA,
        None,
        None,
        &format!("{} · clave nueva {}", ficha.nombre, nueva.prefijo),
        ResultadoRegistro::Ok,
    ) {
        consola.avisar(&format!(
            "la clave ya está cambiada, pero no se pudo anotar en el registro: {}",
            limpio(&format!("{error:#}"))
        ));
    }
    // El punto de control del WAL es un lujo: no retrasa ni estropea nada.
    let _ = almacen.cerrar();

    // (5) El bloque, con la clave, solo por la salida estándar.
    let bloque = Zeroizing::new(if generica {
        config_claude::bloque_generico_con(&ficha.nombre, &nueva.clave, rutas, entorno)
    } else {
        config_claude::bloque_claude_con(&ficha.nombre, &nueva.clave, rutas, entorno)
    });
    if let Err(error) = salida
        .write_all(bloque.as_bytes())
        .and_then(|()| salida.flush())
    {
        consola.avisar(&format!(
            "la clave de «{visible}» YA se ha rehecho (la anterior ya no vale) pero no se pudo escribir el bloque en la salida estándar: {}. La clave nueva no se ha guardado en ningún sitio: repite la orden para rehacerla otra vez",
            limpio(&error.to_string())
        ));
        return 1;
    }
    if generica {
        for linea in CONSEJO_GENERICO {
            consola.avisar(linea);
        }
    } else {
        // Un bloque generado sin la variable del bus puede dejar el llavero al
        // alcance del agente: se dice aquí, donde la persona lo lee junto al
        // bloque que va a pegar.
        for aviso in config_claude::avisos_del_bloque(rutas, entorno) {
            consola.avisar(&aviso);
        }
    }
    consola.avisar(&format!(
        "Clave de «{visible}» rehecha ({}…): la anterior ya no vale. MAGI no guarda la clave y no se puede volver a ver: guarda este bloque",
        nueva.prefijo
    ));
    0
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::almacen::agentes::NivelAgente;

    const AHORA: &str = "2026-12-06T12:00:00+00:00";

    fn ficha(id: i64, nombre: &str, retirada: bool) -> Agente {
        Agente {
            id,
            nombre: nombre.to_string(),
            nota: "Claude Code del portátil".to_string(),
            clave_hash: "f".repeat(64),
            clave_prefijo: "magi_ag_AbCd".to_string(),
            clave_cambiada_en: "2026-12-01T10:15:00+00:00".to_string(),
            creado_en: "2026-12-01T10:15:00+00:00".to_string(),
            retirado_en: retirada.then(|| "2026-12-05T09:00:00+00:00".to_string()),
        }
    }

    fn permiso(
        id: i64,
        agente_id: i64,
        caduca_en: &str,
        retirado: bool,
        destinos: Vec<DestinoPermiso>,
    ) -> PermisoAgente {
        PermisoAgente {
            id,
            agente_id,
            nivel: NivelAgente::Operar,
            sensibles: false,
            creado_en: "2026-12-06T08:00:00+00:00".to_string(),
            caduca_en: caduca_en.to_string(),
            renovado_en: None,
            retirado_en: retirado.then(|| "2026-12-06T09:00:00+00:00".to_string()),
            retirado_por: retirado.then(|| "usuario".to_string()),
            destinos,
        }
    }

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

    fn lectura() -> LecturaAlmacen {
        LecturaAlmacen {
            fichas: vec![
                FichaConPermisos {
                    agente: ficha(1, "claude", false),
                    permisos: vec![
                        // Vigente, en dos destinos.
                        permiso(
                            10,
                            1,
                            "2026-12-06T19:59:00+00:00",
                            false,
                            vec![
                                DestinoPermiso::Host(7),
                                DestinoPermiso::Etiqueta("prod".into()),
                            ],
                        ),
                        // Caducado.
                        permiso(
                            11,
                            1,
                            "2026-12-06T11:00:00+00:00",
                            false,
                            vec![DestinoPermiso::Host(7)],
                        ),
                        // Retirado.
                        permiso(
                            12,
                            1,
                            "2026-12-07T11:00:00+00:00",
                            true,
                            vec![DestinoPermiso::Host(7)],
                        ),
                        // Vigente, sin destinos (se borró el grupo).
                        permiso(13, 1, "2026-12-13T12:00:00+00:00", false, vec![]),
                    ],
                },
                FichaConPermisos {
                    agente: ficha(2, "viejo", true),
                    // Un permiso vigente de una ficha retirada no sale.
                    permisos: vec![permiso(
                        20,
                        2,
                        "2026-12-07T11:00:00+00:00",
                        false,
                        vec![DestinoPermiso::Host(7)],
                    )],
                },
            ],
            hosts: vec![host(7, "web-01")],
            grupos: vec![grupo(3, "produccion")],
        }
    }

    fn peticion(id: u64, estado: EstadoPeticion, resumen: &str) -> InfoPeticionAgente {
        InfoPeticionAgente {
            id,
            agente: "claude".to_string(),
            host_id: 7,
            host: "web-01".to_string(),
            herramienta: "ejecutar".to_string(),
            modo: "shell".to_string(),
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
    fn las_fichas_salen_con_el_prefijo_y_sin_la_huella() {
        let vista = armar(&lectura(), None, None, AHORA);
        assert_eq!(vista.agentes.len(), 2);
        assert_eq!(vista.agentes[0].nombre, "claude");
        assert_eq!(vista.agentes[0].prefijo, "magi_ag_AbCd");
        assert_eq!(vista.agentes[0].estado, "activo");
        assert_eq!(vista.agentes[0].retirada_en, None);
        assert_eq!(vista.agentes[1].estado, "retirado");
        assert!(vista.agentes[1].retirada_en.is_some());
        let todo = format!("{}{}", json(&vista), texto(&vista, 0));
        assert!(!todo.contains(&"f".repeat(64)), "la huella no sale: {todo}");
        assert!(!todo.contains("clave_hash"));
    }

    #[test]
    fn solo_salen_los_permisos_vigentes_de_fichas_activas() {
        let vista = armar(&lectura(), None, None, AHORA);
        let ids: Vec<(&str, i64)> = vista
            .permisos
            .iter()
            .map(|p| (p.agente.as_str(), p.falta_seg))
            .collect();
        // Vigente (7 h 59 min) y el de sin destinos (7 días); no el caducado,
        // ni el retirado, ni el de la ficha retirada.
        assert_eq!(
            ids,
            [("claude", 7 * 3600 + 59 * 60), ("claude", 7 * 86_400)]
        );
        assert_eq!(vista.permisos[0].destinos.len(), 2);
        assert!(vista.permisos[1].destinos.is_empty());
    }

    #[test]
    fn los_destinos_se_escriben_como_en_la_vista() {
        let mut lectura = lectura();
        lectura.fichas[0].permisos[0].destinos = vec![
            DestinoPermiso::Host(7),
            DestinoPermiso::Grupo(3),
            DestinoPermiso::Etiqueta("staging".into()),
            DestinoPermiso::Host(99),
        ];
        let vista = armar(&lectura, None, None, AHORA);
        let texto = texto(&vista, 0);
        assert!(
            texto.contains("web-01, grupo produccion, etiq. staging, #99"),
            "{texto}"
        );
        assert!(texto.contains("sin destinos"), "{texto}");
        let tipos: Vec<&str> = vista.permisos[0].destinos.iter().map(|d| d.tipo).collect();
        assert_eq!(tipos, ["host", "grupo", "etiqueta", "host"]);
    }

    #[test]
    fn un_ahora_que_no_se_entiende_no_deja_ningun_permiso_vigente() {
        let vista = armar(&lectura(), None, None, "ayer por la tarde");
        assert!(vista.permisos.is_empty());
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
        let lista = [peticion(
            1 << 50,
            EstadoPeticion::Pendiente,
            "systemctl restart nginx",
        )];
        let vista = armar(&lectura(), Some(&lista), None, AHORA);
        let bruto = json(&vista);
        assert!(bruto.ends_with("}\n"), "{bruto}");
        let valor: serde_json::Value = serde_json::from_str(&bruto).expect("JSON válido");
        orden_de_claves(&bruto, "{", &["agentes", "permisos", "peticiones"]);
        orden_de_claves(
            &bruto,
            "\"agentes\"",
            &[
                "nombre",
                "nota",
                "prefijo",
                "estado",
                "creada_en",
                "retirada_en",
            ],
        );
        orden_de_claves(
            &bruto,
            "\"permisos\"",
            &[
                "agente",
                "nivel",
                "destinos",
                "tipo",
                "nombre",
                "sensibles",
                "caduca_en",
                "falta_seg",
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
                "nivel",
                "estado",
                "resumen",
                "creada_en",
                "caduca_en",
                "delibera",
                "sudo",
            ],
        );
        // Ni más ni menos campos de los documentados.
        assert_eq!(valor.as_object().unwrap().len(), 3);
        assert_eq!(valor["agentes"][0].as_object().unwrap().len(), 6);
        assert_eq!(valor["permisos"][0].as_object().unwrap().len(), 6);
        assert_eq!(
            valor["permisos"][0]["destinos"][0]
                .as_object()
                .unwrap()
                .len(),
            2
        );
        assert_eq!(valor["peticiones"][0].as_object().unwrap().len(), 11);
        assert_eq!(valor["peticiones"][0]["estado"], "pendiente");
        assert_eq!(valor["peticiones"][0]["sudo"], "con_clave");
        assert_eq!(valor["peticiones"][0]["id"], 1u64 << 50);
        assert_eq!(
            valor["agentes"][0]["creada_en"],
            epoca("2026-12-01T10:15:00+00:00").unwrap()
        );
    }

    #[test]
    fn sin_peticiones_conocidas_sale_null_y_nunca_una_lista_vacia() {
        let vista = armar(&lectura(), None, Some(SIN_SERVIDOR), AHORA);
        let valor: serde_json::Value = serde_json::from_str(&json(&vista)).unwrap();
        assert!(valor["peticiones"].is_null());
        assert!(
            !json(&vista).contains("motivo"),
            "el motivo no se serializa"
        );
        let vacia = armar(&lectura(), Some(&[]), None, AHORA);
        let valor: serde_json::Value = serde_json::from_str(&json(&vacia)).unwrap();
        assert_eq!(valor["peticiones"], serde_json::json!([]));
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
        let vista = armar(&lectura(), Some(&[hostil]), None, AHORA);
        let todo = format!("{}{}", json(&vista), texto(&vista, 0));
        for malo in ['\u{1b}', '\u{7}', '\u{0}', '\u{202E}'] {
            assert!(!todo.contains(malo), "salió {malo:?}: {todo:?}");
        }
        let fila = &vista.peticiones.unwrap()[0];
        assert_eq!(fila.herramienta.chars().count(), TOPE_TEXTO);
        assert_eq!(fila.host, "web\u{FFFD}-01");
    }

    #[test]
    fn nunca_salen_mas_peticiones_que_el_tope() {
        let lista: Vec<InfoPeticionAgente> = (0..TOPE_PETICIONES as u64 + 50)
            .map(|n| peticion((1 << 50) + n, EstadoPeticion::Pendiente, "x"))
            .collect();
        let vista = armar(&lectura(), Some(&lista), None, AHORA);
        assert_eq!(vista.peticiones.unwrap().len(), TOPE_PETICIONES);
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
        let lista = [
            peticion(
                1 << 50,
                EstadoPeticion::Pendiente,
                "systemctl restart nginx",
            ),
            peticion((1 << 50) + 1, EstadoPeticion::EnCurso, &"larga ".repeat(40)),
        ];
        let vista = armar(&lectura(), Some(&lista), None, AHORA);
        let salida = texto(&vista, 1_796_558_100);
        assert!(!salida.contains('\u{1b}'), "{salida:?}");
        assert!(
            salida.contains("Agentes: 2 (1 activo, 1 retirado)"),
            "{salida}"
        );
        assert!(salida.contains("Permisos vigentes: 2"), "{salida}");
        assert!(salida.contains("en 7 h 59 min"), "{salida}");
        assert!(
            salida.contains("Peticiones: 2 (1 pendiente, 1 en curso)"),
            "{salida}"
        );
        assert!(salida.contains("deliberación + sudo con clave"), "{salida}");
        assert!(salida.contains("en 8 min"), "faltan 500 s: {salida}");
        // El resumen largo se recorta con puntos suspensivos.
        assert!(salida.contains('…'), "{salida}");
        assert!(salida.lines().all(|linea| linea == linea.trim_end()));
    }

    #[test]
    fn sin_nada_la_salida_dice_que_hacer() {
        let vacia = LecturaAlmacen {
            fichas: vec![],
            hosts: vec![],
            grupos: vec![],
        };
        let vista = armar(&vacia, None, Some(SIN_SERVIDOR), AHORA);
        let salida = texto(&vista, 0);
        assert!(
            salida.contains("sin agentes: crea uno desde la TUI"),
            "{salida}"
        );
        assert!(salida.contains("sin permisos vigentes"), "{salida}");
        assert!(salida.contains(SIN_SERVIDOR), "{salida}");
        let con_servidor = armar(&vacia, Some(&[]), None, AHORA);
        assert!(texto(&con_servidor, 0).contains("sin peticiones"));
    }

    #[test]
    fn el_texto_del_corte_cuenta_lo_que_se_hizo() {
        let ok = Ok(3);
        assert_eq!(
            texto_del_corte(&ok, &Contestacion::Hecho((2, 1))),
            "Cortado: 3 permisos, 2 pendientes, 1 en curso"
        );
        assert_eq!(
            texto_del_corte(&Ok(1), &Contestacion::Hecho((1, 0))),
            "Cortado: 1 permiso, 1 pendiente, 0 en curso"
        );
        assert_eq!(
            texto_del_corte(&Ok(0), &Contestacion::SinServidor),
            "Cortado: 0 permisos"
        );
        assert_eq!(
            texto_del_corte(&ok, &Contestacion::NoContesta("x".into())),
            "Cortado: 3 permisos"
        );
        // Con los permisos sin retirar, lo primero es lo que falló (como `X`
        // en la vista): nunca «Cortado: 0 permisos», que se leería como «no
        // había ninguno vigentes».
        assert_eq!(
            texto_del_corte(&Err("ocupada".into()), &Contestacion::Hecho((1, 1))),
            "NO se retiraron los permisos: ocupada · cortado en el servidor: 1 pendiente, 1 en curso"
        );
        assert_eq!(
            texto_del_corte(&Err("disco lleno".into()), &Contestacion::Hecho((2, 1))),
            "NO se retiraron los permisos: disco lleno · cortado en el servidor: 2 pendientes, 1 en curso"
        );
        assert_eq!(
            texto_del_corte(&Err("ocupada".into()), &Contestacion::SinServidor),
            "NO se retiraron los permisos: ocupada"
        );
        assert_eq!(
            texto_del_corte(
                &Err("ocupada".into()),
                &Contestacion::NoContesta("x".into())
            ),
            "NO se retiraron los permisos: ocupada"
        );
    }

    #[test]
    fn los_avisos_del_corte_dicen_lo_que_no_se_hizo() {
        assert!(avisos_del_corte(&Ok(2), &Contestacion::Hecho((0, 0))).is_empty());
        let sin = avisos_del_corte(&Ok(2), &Contestacion::SinServidor);
        assert_eq!(sin.len(), 1);
        assert!(sin[0].contains("no está arrancado"), "{sin:?}");
        let mudo = avisos_del_corte(&Ok(2), &Contestacion::NoContesta("no contestó".into()));
        assert!(
            mudo[0].contains("no se pudo cortar en el servidor"),
            "{mudo:?}"
        );
        assert!(mudo[0].contains("magi servidor parar"), "{mudo:?}");
        let fallo = avisos_del_corte(&Err("ocupada".into()), &Contestacion::SinServidor);
        assert!(fallo[0].contains("no se pudieron retirar los permisos: ocupada"));
    }

    #[test]
    fn el_registro_lleva_el_recuento_y_el_resultado() {
        let (detalle, resultado) = detalle_del_registro(&Ok(3), &Contestacion::Hecho((2, 1)));
        assert_eq!(
            detalle,
            "3 permisos retirados · 2 pendientes y 1 en curso cortadas"
        );
        assert_eq!(resultado, ResultadoRegistro::Ok);
        let (detalle, resultado) = detalle_del_registro(&Ok(0), &Contestacion::SinServidor);
        assert_eq!(
            detalle,
            "0 permisos retirados · sin conexión con el servidor"
        );
        assert_eq!(resultado, ResultadoRegistro::Ok);
        let (detalle, resultado) = detalle_del_registro(
            &Ok(2),
            &Contestacion::NoContesta("no contestó\u{1b}[2J".into()),
        );
        assert!(detalle.starts_with("2 permisos retirados · el servidor no pudo cortar"));
        assert!(!detalle.contains('\u{1b}'), "{detalle:?}");
        assert_eq!(resultado, ResultadoRegistro::Error);
        let (detalle, resultado) =
            detalle_del_registro(&Err("ocupada".into()), &Contestacion::Hecho((1, 0)));
        assert!(detalle.starts_with("no se pudieron retirar los permisos: ocupada"));
        assert_eq!(resultado, ResultadoRegistro::Error);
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
        assert_eq!(recortar("abc", 3), "abc");
        assert_eq!(recortar("abcdef", 4), "abc…");
        assert_eq!(recortar("ñandú largo", 5).chars().count(), 5);
    }

    // ------------------------------------------------------------- config

    #[derive(clap::Parser)]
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
    fn config_se_analiza_con_su_destino_su_nombre_y_el_si() {
        let (generica, argumentos) = config_de(&["config", "claude", "web-01"]);
        assert!(!generica);
        assert_eq!(argumentos.nombre, "web-01");
        assert!(!argumentos.si);
        let (generica, argumentos) = config_de(&["config", "generica", "otro", "--si"]);
        assert!(generica);
        assert_eq!((argumentos.nombre.as_str(), argumentos.si), ("otro", true));
        // `--si` también antes del nombre.
        let (_, argumentos) = config_de(&["config", "claude", "--si", "otro"]);
        assert_eq!((argumentos.nombre.as_str(), argumentos.si), ("otro", true));
        // `cortar` sigue siendo `cortar`.
        assert_eq!(analizar(&["cortar"]).unwrap(), OrdenAgentes::Cortar);
    }

    #[test]
    fn config_rechaza_lo_que_le_falta_o_le_sobra() {
        for mala in [
            &["config"][..],
            &["config", "claude"],
            &["config", "generica"],
            &["config", "otra", "x"],
            &["config", "claude", "a", "b"],
            &["config", "claude", "x", "--yes"],
            &["config", "claude", "x", "--si=1"],
        ] {
            assert!(analizar(mala).is_err(), "{mala:?} no debería entenderse");
        }
    }

    #[test]
    fn la_ayuda_de_config_esta_en_castellano_y_dice_lo_importante() {
        use clap::CommandFactory as _;
        let mut orden = Analizador::command();
        let ayuda = |orden: &mut clap::Command, camino: &[&str]| {
            let mut actual = orden.clone();
            for nombre in camino {
                actual = actual
                    .find_subcommand(nombre)
                    .unwrap_or_else(|| panic!("falta la subórden {nombre}"))
                    .clone();
            }
            actual.render_long_help().to_string()
        };
        let config = ayuda(&mut orden, &["config"]);
        for debe in [
            "Rehace la clave",
            "la anterior deja de valer",
            "--si",
            "agente_clave_cambiada",
            "Códigos de salida",
            "claude",
            "generica",
        ] {
            assert!(config.contains(debe), "falta «{debe}» en:\n{config}");
        }
        let claude = ayuda(&mut orden, &["config", "claude"]);
        assert!(claude.contains("claude mcp add"), "{claude}");
        assert!(claude.contains("NOMBRE"), "{claude}");
        assert!(claude.contains("No preguntar"), "{claude}");
        let generica = ayuda(&mut orden, &["config", "generica"]);
        assert!(generica.contains("mcpServers"), "{generica}");
        assert!(generica.contains("salida de errores"), "{generica}");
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

    #[test]
    fn un_nombre_hostil_sale_saneado_y_corto_en_los_mensajes() {
        let visible = nombre_para_mensaje("a\u{1b}[2J\u{202E}b\n");
        assert!(!visible.contains('\u{1b}') && !visible.contains('\u{202E}'));
        assert!(!visible.contains('\n'));
        assert_eq!(nombre_para_mensaje(&"x".repeat(5000)).chars().count(), 40);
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
            panic!("config no usa `decir`: la clave solo sale por la salida estándar");
        }
        fn avisar(&mut self, texto: &str) {
            self.avisos.push(texto.to_string());
        }
    }

    /// Un entorno aislado con la ficha `claude` sembrada. Devuelve la clave
    /// sembrada.
    fn montar() -> (tempfile::TempDir, Rutas, String) {
        let temporal = tempfile::tempdir().unwrap();
        let raiz = temporal.path();
        let rutas = Rutas {
            datos: raiz.join("datos"),
            config: raiz.join("config"),
            estado: raiz.join("estado"),
            hogar: raiz.join("hogar"),
            runtime: raiz.join("run").join("magi"),
        };
        let almacen = crate::almacen::abrir(&rutas.base_datos()).unwrap();
        let sembrada = claves::generar().unwrap();
        almacen
            .crear_agente("claude", "", &sembrada.hash, &sembrada.prefijo)
            .unwrap();
        almacen.cerrar().unwrap();
        (temporal, rutas, sembrada.hash.clone())
    }

    fn hash_guardado(rutas: &Rutas) -> String {
        let almacen = crate::almacen::abrir(&rutas.base_datos()).unwrap();
        let hash = almacen
            .agente_por_nombre("claude")
            .unwrap()
            .unwrap()
            .clave_hash;
        almacen.cerrar().unwrap();
        hash
    }

    fn orden_claude(si: bool) -> ParaConfig {
        ParaConfig::Claude(ArgumentosConfig {
            nombre: "claude".into(),
            si,
        })
    }

    #[test]
    fn config_con_si_rehace_la_clave_y_solo_la_da_por_la_salida() {
        let (_temporal, rutas, hash_viejo) = montar();
        let mut consola = ConsolaDePrueba::nueva(false, vec![]);
        let mut salida = Vec::new();
        let codigo = config_con(
            &rutas,
            &orden_claude(true),
            &EntornoConfig::vacio(config_claude::Plataforma::Linux),
            &mut consola,
            &mut salida,
            &claves::generar,
        );
        assert_eq!(codigo, 0, "{:?}", consola.avisos);
        let bloque = String::from_utf8(salida).unwrap();
        let clave_nueva = bloque
            .split(['=', ' ', '\n'])
            .find(|trozo| claves::tiene_formato(trozo))
            .expect("la clave nueva sale en el bloque")
            .to_string();
        assert_eq!(hash_guardado(&rutas), claves::hash_de(&clave_nueva));
        assert_ne!(hash_guardado(&rutas), hash_viejo);
        assert!(consola.preguntas.is_empty(), "con --si no se pregunta");
        let avisos = consola.avisos.join("\n");
        assert!(!avisos.contains(&clave_nueva), "{avisos}");
        assert!(avisos.contains("rehecha"), "{avisos}");
    }

    #[test]
    fn config_con_pregunta_y_solo_una_s_o_un_si_siguen_adelante() {
        for (respuesta, sigue) in [
            (Ok("s\n".to_string()), true),
            (Ok("SI\n".to_string()), true),
            (Ok("\n".to_string()), false),
            (Ok("n\n".to_string()), false),
            (Ok("no\n".to_string()), false),
            (Ok("quizá\n".to_string()), false),
            (Err(ErrorEntrada::Cancelada), false),
            (Err(ErrorEntrada::Terminal("roto".into())), false),
        ] {
            let (_temporal, rutas, hash_viejo) = montar();
            let mut consola = ConsolaDePrueba::nueva(true, vec![respuesta.clone()]);
            let mut salida = Vec::new();
            let codigo = config_con(
                &rutas,
                &orden_claude(false),
                &EntornoConfig::vacio(config_claude::Plataforma::Linux),
                &mut consola,
                &mut salida,
                &claves::generar,
            );
            assert_eq!(consola.preguntas.len(), 1, "{respuesta:?}");
            assert!(
                consola.preguntas[0].contains("«claude»")
                    && consola.preguntas[0].contains("[s/N]")
                    && consola.preguntas[0].contains("deja de valer"),
                "{:?}",
                consola.preguntas
            );
            if sigue {
                assert_eq!(codigo, 0, "{respuesta:?}");
                assert_ne!(hash_guardado(&rutas), hash_viejo);
                assert!(!salida.is_empty());
            } else {
                assert_eq!(codigo, 1, "{respuesta:?}");
                assert_eq!(hash_guardado(&rutas), hash_viejo, "{respuesta:?}");
                assert!(salida.is_empty(), "sin clave nueva no sale ningún bloque");
            }
        }
    }

    #[test]
    fn config_con_sin_terminal_y_sin_si_no_pregunta_ni_cambia_nada() {
        let (_temporal, rutas, hash_viejo) = montar();
        let mut consola = ConsolaDePrueba::nueva(false, vec![Ok("s\n".into())]);
        let mut salida = Vec::new();
        let codigo = config_con(
            &rutas,
            &orden_claude(false),
            &EntornoConfig::vacio(config_claude::Plataforma::Linux),
            &mut consola,
            &mut salida,
            &claves::generar,
        );
        assert_eq!(codigo, 1);
        assert!(consola.preguntas.is_empty());
        assert!(salida.is_empty());
        assert_eq!(hash_guardado(&rutas), hash_viejo);
        let avisos = consola.avisos.join("\n");
        assert!(avisos.contains("--si"), "{avisos}");
        assert!(avisos.contains("No se ha cambiado nada"), "{avisos}");
    }

    #[test]
    fn config_con_un_fallo_del_generador_no_cambia_nada() {
        let (_temporal, rutas, hash_viejo) = montar();
        let mut consola = ConsolaDePrueba::nueva(false, vec![]);
        let mut salida = Vec::new();
        let codigo = config_con(
            &rutas,
            &orden_claude(true),
            &EntornoConfig::vacio(config_claude::Plataforma::Linux),
            &mut consola,
            &mut salida,
            &|| Err("sin aleatoriedad".to_string()),
        );
        assert_eq!(codigo, 1);
        assert!(salida.is_empty());
        assert_eq!(hash_guardado(&rutas), hash_viejo);
        assert!(consola.avisos.join("\n").contains("sin aleatoriedad"));
    }
}
