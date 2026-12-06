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
//!
//! Las dos órdenes hablan con el servidor por el socket de siempre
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

use clap::Subcommand;
use serde::Serialize;
use tokio::io::AsyncWriteExt as _;
use tokio::net::unix::{OwnedReadHalf, OwnedWriteHalf};
use tokio::net::UnixStream;
use tokio::time::Instant;
use tokio_stream::StreamExt as _;
use tokio_util::codec::FramedRead;

use crate::agentes::peticiones::{InfoPeticionAgente, NecesidadSudo};
use crate::agentes::protocolo::EstadoPeticion;
use crate::almacen::agentes::{Agente, DestinoPermiso, PermisoAgente};
use crate::app::agentes::es_marca_peligrosa;
use crate::config::Rutas;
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
    // CONTRATO-S3-CONFIG: aquí se añade la subórden `config claude|generica
    // <nombre> [--si]` (informe §5.5 y §7.11) como una variante más de este
    // enum, con sus argumentos. Hay que completar el `match` de `ejecutar` y
    // quitar este comentario.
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
        nivel: limpio(&info.nivel),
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
                    Ok(MensajeServidor::AgentesCortados {
                        peticion_id,
                        pendientes,
                        en_curso,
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
#[must_use]
pub fn texto_del_corte(retirados: &PermisosRetirados, servidor: &ResultadoCorte) -> String {
    let permisos = match retirados {
        Ok(permisos) => plural(*permisos, "permiso", "permisos"),
        Err(_) => "0 permisos".to_string(),
    };
    match servidor {
        Contestacion::Hecho((pendientes, en_curso)) => format!(
            "Cortado: {permisos}, {}, {en_curso} en curso",
            plural(*pendientes as usize, "pendiente", "pendientes"),
        ),
        Contestacion::SinServidor | Contestacion::NoContesta(_) => format!("Cortado: {permisos}"),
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
        // CONTRATO-S3-CONFIG: aquí va `Some(OrdenAgentes::Config { .. })`.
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
            nivel: "shell".to_string(),
            resumen: resumen.to_string(),
            creada_epoca: 1_796_558_000,
            caduca_epoca: 1_796_558_600,
            delibera: true,
            sudo: NecesidadSudo::ConClave,
            estado,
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
        assert_eq!(
            texto_del_corte(&Err("ocupada".into()), &Contestacion::Hecho((1, 1))),
            "Cortado: 0 permisos, 1 pendiente, 1 en curso"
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
}
