//! Almacén de la puerta para agentes de IA (Fase 18b): CLAVE_AGENTES,
//! MODOS_AGENTES y MODO_DESTINOS (migración 13, informe §3).
//!
//! Las tres tablas son propias del equipo: no viajan con la sincronización, no
//! llevan `uuid`, `version` ni `vector` y solo las escribe el cliente. El
//! servidor de sesiones las lee, con su propia conexión, para evaluar cada
//! petición de un agente.
//!
//! - **La clave.** Una sola por equipo, para todos los agentes: una fila como
//!   mucho (`id = 1`). Aquí solo viven su SHA-256 (64 hexadecimales en
//!   minúscula) y su prefijo (12 caracteres que empiezan por `magi_ag_`), que
//!   calcula quien la genera y que se validan al guardarlos; la clave va en
//!   `agentes.clave`, que escribe el escritorio y que el servidor no lee nunca.
//!   Rehacerla sustituye la fila y conserva `creada_en`.
//! - **Modos.** Un modo (*mirar*, *con aprobación* o *libre*) sobre unos
//!   destinos hasta una fecha. «Caducado» no se escribe: se deriva de
//!   `caduca_en` en cada lectura ([`ModoDado::vigente`]). Un modo quitado no
//!   vuelve; se da otro. Uno caducado sí se puede renovar, salvo una vía
//!   libre: se abre otra (informe §7.12). En un host vale el mayor de los
//!   vigentes que lo cubren (eso lo decide la puerta, no el almacén).
//! - **Destinos.** Exactamente uno de cuatro: un host `ssh` (los escritorios
//!   remotos no tienen agente), un grupo (con los hosts que entren después),
//!   una etiqueta por su nombre, en minúsculas y recortada (sobrevive a quedarse
//!   sin hosts), o «todos los hosts» (`todos = 1`), que nunca vale para *libre*.
//!   `sin-agentes` no vale como etiqueta de destino: esa etiqueta saca al host
//!   de todo modo, también de «todos». Si el host o el grupo se borran, el
//!   destino cae en cascada y el modo se queda «sin destinos»: sigue existiendo,
//!   pero no cubre nada.
//!
//! **Lectura tolerante (T38).** Las escribe otro proceso, así que cada fila se
//! valida al leerla y las ilegibles (un modo desconocido, un destino con dos
//! campos rellenos o con ninguno, un `todos` que no es 0 ni 1, una fecha vacía
//! o que no es una fecha, una caducidad que pasa de la duración máxima de su
//! modo, una huella que no es un SHA-256, una columna con otro tipo, un texto
//! que no es UTF-8...) se saltan con un aviso en el log, una sola vez por fila
//! mientras siga rota: una fila mala no deja sin listar a las demás ni provoca
//! un pánico. Saltarla es siempre del lado seguro: una fila que no se entiende
//! nunca concede nada, y una clave ilegible cuenta como «sin clave». Pasado un
//! tope de filas recordadas, el aviso es uno por lectura, con el recuento.
//!
//! **Fechas.** Son texto en el formato de [`crate::modelo::fecha_ahora`]
//! (ISO 8601 con el desfase local). Se comparan como instantes, no como
//! cadenas (un cambio de hora cambia el desfase), y las operaciones que
//! dependen del reloj reciben `ahora` para poder probarse.
//!
//! Este módulo no escribe en REGISTRO: lo anotan el cliente y el servidor con
//! `registro::anotar`, cuando el efecto ya se ha producido. La única excepción
//! es la propia migración 13 (`agentes_migrados`), que no pasa por aquí.

use std::collections::HashSet;
use std::fmt;
use std::sync::{Mutex, PoisonError};

use anyhow::{anyhow, bail, Result};
use chrono::{DateTime, FixedOffset, TimeDelta};
use rusqlite::{params, Connection, OptionalExtension, Row};
use serde::{Deserialize, Serialize};

use crate::almacen::transaccion;
use crate::escritorio::TipoHost;

/// Quién quita un modo: el usuario (`x` en la vista, `t` o `m` en el panel).
pub const QUITADO_POR_USUARIO: &str = "usuario";
/// Quién quita un modo: un corte (`X` o `magi agentes cortar`).
pub const QUITADO_POR_CORTE: &str = "corte";
/// Duración mínima de *mirar* y *con aprobación*, en horas.
pub const MODO_MIN_HORAS: u32 = 1;
/// Duración máxima de *mirar* y *con aprobación*, en horas (7 días).
pub const MODO_MAX_HORAS: u32 = 168;
/// Las únicas duraciones de la vía libre, en minutos (15 min, 1 h y 4 h).
pub const DURACIONES_LIBRE_MIN: [u32; 3] = [15, 60, 240];
/// Longitud máxima del nombre de una etiqueta de destino: la de los nombres
/// del inventario (255), porque las etiquetas de los hosts no tienen otro tope
/// y un modo tiene que poder apuntar a cualquiera de ellas.
pub const ETIQUETA_MAX_CARACTERES: usize = 255;
/// La etiqueta que saca a un host de todo modo, también de «todos». No vale
/// como destino: nunca podría cubrir un host visible para el agente.
pub const ETIQUETA_SIN_AGENTES: &str = "sin-agentes";
/// Cómo empieza la clave de agentes y, por tanto, su prefijo.
pub const PREFIJO_CLAVE: &str = "magi_ag_";
/// Caracteres del prefijo que se guarda de la clave (`magi_ag_` y cuatro más).
pub const LONGITUD_PREFIJO_CLAVE: usize = 12;
/// Caracteres de la huella de la clave: un SHA-256 en hexadecimal.
pub const LONGITUD_HUELLA_CLAVE: usize = 64;

/// Formato de las fechas que escribe este módulo: el de `fecha_ahora()`.
const FORMATO_FECHA: &str = "%Y-%m-%dT%H:%M:%S%:z";

// ---------------------------------------------------------------------- tipos

/// Modo de los agentes en un host (D510). El orden de las variantes es su
/// rango: en un host vale el mayor de los modos vigentes que lo cubren.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModoAgente {
    /// Solo leer, sin aprobación (ni ficheros sensibles).
    Mirar,
    /// Leer sin aprobación; todo lo demás, cada cosa con `Ctrl+K`.
    ConAprobacion,
    /// La vía libre: nada pide aprobación salvo sudo.
    Libre,
}

impl ModoAgente {
    /// El valor que se guarda en `MODOS_AGENTES.modo` (y el de la puerta).
    #[must_use]
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Mirar => "mirar",
            Self::ConAprobacion => "con_aprobacion",
            Self::Libre => "libre",
        }
    }

    /// El modo de un texto guardado; `None` si no es uno de los tres (sin
    /// distinguir nada más: ni mayúsculas ni espacios).
    #[must_use]
    pub fn desde_texto(texto: &str) -> Option<Self> {
        match texto {
            "mirar" => Some(Self::Mirar),
            "con_aprobacion" => Some(Self::ConAprobacion),
            "libre" => Some(Self::Libre),
            _ => None,
        }
    }

    /// 1 (*mirar*), 2 (*con aprobación*) o 3 (*libre*).
    #[must_use]
    pub const fn rango(self) -> u8 {
        match self {
            Self::Mirar => 1,
            Self::ConAprobacion => 2,
            Self::Libre => 3,
        }
    }

    /// Cómo se escribe para la persona: «mirar», «con aprobación» o «libre».
    #[must_use]
    pub const fn para_persona(self) -> &'static str {
        match self {
            Self::Mirar => "mirar",
            Self::ConAprobacion => "con aprobación",
            Self::Libre => "libre",
        }
    }
}

/// La clave de agentes del equipo (la fila de CLAVE_AGENTES).
#[derive(Clone, PartialEq, Eq)]
pub struct ClaveAgentes {
    /// SHA-256 de la clave, en hexadecimal. La clave no se guarda aquí.
    pub clave_hash: String,
    /// Los 12 primeros caracteres de la clave, para reconocerla.
    pub clave_prefijo: String,
    /// Cuándo se creó la primera.
    pub creada_en: String,
    /// Cuándo se hizo la vigente.
    pub cambiada_en: String,
}

/// `Debug` a mano: la huella de la clave no sale nunca (ni en un `{:?}` perdido
/// en un log ni dentro de otro tipo que derive `Debug`). El prefijo sí.
impl fmt::Debug for ClaveAgentes {
    fn fmt(&self, formato: &mut fmt::Formatter<'_>) -> fmt::Result {
        formato
            .debug_struct("ClaveAgentes")
            .field("clave_prefijo", &self.clave_prefijo)
            .field("creada_en", &self.creada_en)
            .field("cambiada_en", &self.cambiada_en)
            .finish_non_exhaustive()
    }
}

/// Qué hizo [`fijar_clave`]: crear la primera clave del equipo o sustituir la
/// que había (de ahí `clave_agentes_creada` o `clave_agentes_cambiada`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CambioClave {
    Creada,
    Cambiada,
}

/// Un destino de un modo: exactamente uno de los cuatro.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum DestinoModo {
    /// Un host `ssh` suelto, por su id.
    Host(i64),
    /// Un grupo entero, con los hosts que entren en él después.
    Grupo(i64),
    /// Una etiqueta por su nombre, en minúsculas y recortada.
    Etiqueta(String),
    /// Todos los hosts `ssh` sin `sin-agentes`, también los que se añadan
    /// después. Nunca en un modo libre.
    Todos,
}

/// Un modo dado (fila de MODOS_AGENTES con sus destinos).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModoDado {
    pub id: i64,
    pub modo: ModoAgente,
    pub creado_en: String,
    pub caduca_en: String,
    pub renovado_en: Option<String>,
    pub quitado_en: Option<String>,
    /// `usuario` o `corte` (si está quitado).
    pub quitado_por: Option<String>,
    /// Vacío si el host o el grupo se borraron: el modo no cubre nada.
    pub destinos: Vec<DestinoModo>,
}

impl ModoDado {
    /// ¿Está quitado? Es final: se da otro modo.
    #[must_use]
    pub fn esta_quitado(&self) -> bool {
        self.quitado_en.is_some()
    }

    /// ¿Empieza más de un minuto después de `ahora`? Una fila con `creado_en`
    /// así no vale (Fase 18c): absorbe un reloj algo adelantado, no un modo
    /// puesto al futuro.
    #[must_use]
    pub fn empieza_en_futuro(&self, ahora: &str) -> bool {
        if self.quitado_en.is_some() {
            return false;
        }
        match (parsear_fecha(&self.creado_en), parsear_fecha(ahora)) {
            (Some(creado), Some(ahora)) => creado > ahora + TimeDelta::minutes(1),
            _ => false,
        }
    }

    /// ¿Autoriza algo en `ahora`? Sin quitar, con `caduca_en` posterior a
    /// `ahora` y con `creado_en` no más de un minuto en el futuro. Un `ahora`,
    /// un `caduca_en` o un `creado_en` que no se entiendan no autorizan nada.
    #[must_use]
    pub fn vigente(&self, ahora: &str) -> bool {
        if self.quitado_en.is_some() {
            return false;
        }
        let Some(ahora_fecha) = parsear_fecha(ahora) else {
            return false;
        };
        let Some(creado) = parsear_fecha(&self.creado_en) else {
            return false;
        };
        if creado > ahora_fecha + TimeDelta::minutes(1) {
            return false;
        }
        match parsear_fecha(&self.caduca_en) {
            Some(caduca) => caduca > ahora_fecha,
            None => false,
        }
    }
}

/// Lo que quitó un corte ([`cortar_modos`]): cuántos modos vigentes, cuántos de
/// ellos eran vías libres y cuáles.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CorteModos {
    pub modos: usize,
    pub libres: usize,
    /// Los modos quitados, tal como estaban antes del corte (sin quitar) y con
    /// sus destinos, en orden de id, para anotar un `modo_agentes_quitado` con
    /// «corte» por cada uno. Solo los que se pueden leer: una fila que no se
    /// entiende se quita y cuenta en `modos`, pero no se sabe qué era.
    pub quitados: Vec<ModoDado>,
}

// ----------------------------------------------------------------- validación

/// ¿Es una huella válida? SHA-256 en hexadecimal: 64 caracteres en minúscula.
fn es_huella_valida(huella: &str) -> bool {
    huella.len() == LONGITUD_HUELLA_CLAVE
        && huella
            .bytes()
            .all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

/// ¿Es un prefijo válido? `magi_ag_` y cuatro caracteres del alfabeto de la
/// clave (base64url): 12 en total. Nunca es la clave entera.
fn es_prefijo_valido(prefijo: &str) -> bool {
    prefijo.len() == LONGITUD_PREFIJO_CLAVE
        && prefijo.starts_with(PREFIJO_CLAVE)
        && prefijo
            .bytes()
            .skip(PREFIJO_CLAVE.len())
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

/// Comprueba la huella y el prefijo antes de guardarlos. Los mensajes no repiten
/// lo recibido: podría ser la clave entera.
fn validar_clave(clave_hash: &str, clave_prefijo: &str) -> Result<()> {
    if !es_huella_valida(clave_hash) {
        bail!(
            "la huella de la clave de agentes es un SHA-256: {LONGITUD_HUELLA_CLAVE} caracteres \
             hexadecimales en minúscula"
        );
    }
    if !es_prefijo_valido(clave_prefijo) {
        bail!(
            "el prefijo de la clave de agentes son sus {LONGITUD_PREFIJO_CLAVE} primeros \
             caracteres y empieza por «{PREFIJO_CLAVE}»"
        );
    }
    Ok(())
}

/// Valida la duración de un modo, en minutos: la vía libre dura 15, 60 o 240;
/// *mirar* y *con aprobación*, horas enteras de 1 a 168 (60 a 10 080 minutos).
pub fn validar_duracion(modo: ModoAgente, duracion_min: u32) -> Result<()> {
    match modo {
        ModoAgente::Libre => {
            if !DURACIONES_LIBRE_MIN.contains(&duracion_min) {
                bail!("la vía libre dura 15 minutos, 1 hora o 4 horas");
            }
        }
        ModoAgente::Mirar | ModoAgente::ConAprobacion => {
            let minimo = MODO_MIN_HORAS * 60;
            let maximo = MODO_MAX_HORAS * 60;
            if duracion_min % 60 != 0 || !(minimo..=maximo).contains(&duracion_min) {
                bail!(
                    "un modo «{}» dura de {MODO_MIN_HORAS} a {MODO_MAX_HORAS} horas, en horas \
                     enteras",
                    modo.para_persona()
                );
            }
        }
    }
    Ok(())
}

/// Margen, en minutos, sobre la duración máxima de un modo al leerlo.
const MARGEN_DURACION_MIN: i64 = 1;

/// La duración máxima de un modo, en minutos: 4 h la vía libre y 168 h *mirar*
/// y *con aprobación*.
fn duracion_maxima_min(modo: ModoAgente) -> u32 {
    match modo {
        ModoAgente::Libre => DURACIONES_LIBRE_MIN.iter().copied().max().unwrap_or(0),
        ModoAgente::Mirar | ModoAgente::ConAprobacion => MODO_MAX_HORAS * 60,
    }
}

/// ¿Pasa `caduca` de lo que puede durar el modo contado `desde` que se dio o se
/// renovó, con un minuto de margen? Un tope que no se puede calcular cuenta
/// como que pasa: no autoriza nada.
fn pasa_de_su_duracion(
    modo: ModoAgente,
    desde: DateTime<FixedOffset>,
    caduca: DateTime<FixedOffset>,
) -> bool {
    TimeDelta::try_minutes(i64::from(duracion_maxima_min(modo)) + MARGEN_DURACION_MIN)
        .and_then(|maximo| desde.checked_add_signed(maximo))
        .is_none_or(|tope| caduca > tope)
}

/// La fecha de un texto guardado, o `None` si no es una fecha ISO 8601.
fn parsear_fecha(texto: &str) -> Option<DateTime<FixedOffset>> {
    DateTime::parse_from_rfc3339(texto).ok()
}

/// El `ahora` que recibe una operación. Un reloj que no se entiende es un error
/// de quien llama, nunca algo que escribir en la base.
fn exigir_ahora(ahora: &str) -> Result<DateTime<FixedOffset>> {
    parsear_fecha(ahora).ok_or_else(|| anyhow!("la fecha de la operación no es válida"))
}

fn formatear_fecha(fecha: &DateTime<FixedOffset>) -> String {
    fecha.format(FORMATO_FECHA).to_string()
}

/// `ahora` más una duración en minutos, en el formato de las fechas guardadas.
/// Una caducidad que este módulo no sabría leer (pasado el año 9999, chrono la
/// escribe con signo y RFC 3339 no la admite) es un error: el modo nacería
/// ilegible.
fn sumar_minutos(ahora: &DateTime<FixedOffset>, duracion_min: u32) -> Result<String> {
    let desplazamiento = TimeDelta::try_minutes(i64::from(duracion_min))
        .ok_or_else(|| anyhow!("la duración del modo no es válida"))?;
    let caduca = ahora
        .checked_add_signed(desplazamiento)
        .map(|caduca| formatear_fecha(&caduca))
        .filter(|texto| parsear_fecha(texto).is_some())
        .ok_or_else(|| anyhow!("la fecha de caducidad queda fuera de rango"))?;
    Ok(caduca)
}

/// Una etiqueta de destino normalizada (recortada y en minúsculas, como
/// `etiquetas::normalizar`) o por qué no vale: vacía, de más de 255
/// caracteres o `sin-agentes`.
fn normalizar_etiqueta(etiqueta: &str) -> std::result::Result<String, &'static str> {
    let etiqueta = etiqueta.trim().to_lowercase();
    if etiqueta.is_empty() {
        return Err("una etiqueta de destino no puede estar vacía");
    }
    if etiqueta.chars().count() > ETIQUETA_MAX_CARACTERES {
        return Err("una etiqueta de destino admite hasta 255 caracteres");
    }
    if etiqueta == ETIQUETA_SIN_AGENTES {
        return Err(
            "la etiqueta «sin-agentes» no puede ser un destino: esa etiqueta saca a los hosts \
             de todo modo",
        );
    }
    Ok(etiqueta)
}

/// Normaliza y valida los destinos de un modo: etiquetas recortadas y en
/// minúsculas, sin repetidos y al menos uno. `sin-agentes` no vale como
/// destino (nunca cubriría un host visible) y «todos» no vale para la vía
/// libre (D512).
fn normalizar_destinos(modo: ModoAgente, destinos: &[DestinoModo]) -> Result<Vec<DestinoModo>> {
    let mut normalizados: Vec<DestinoModo> = Vec::with_capacity(destinos.len());
    for destino in destinos {
        let destino = match destino {
            DestinoModo::Etiqueta(etiqueta) => DestinoModo::Etiqueta(
                normalizar_etiqueta(etiqueta).map_err(|motivo| anyhow!(motivo))?,
            ),
            DestinoModo::Todos if modo == ModoAgente::Libre => bail!(
                "«todos los hosts» no vale para la vía libre: elige hosts, grupos o etiquetas"
            ),
            otro => otro.clone(),
        };
        if !normalizados.contains(&destino) {
            normalizados.push(destino);
        }
    }
    if normalizados.is_empty() {
        bail!("un modo necesita al menos un destino (host, grupo, etiqueta o todos los hosts)");
    }
    Ok(normalizados)
}

// ------------------------------------------------------------ lectura tolerante

/// Una fila que no se puede interpretar: su id y por qué (sin datos de la fila:
/// el motivo va al log).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Ilegible {
    id: i64,
    motivo: String,
}

fn fila_ilegible<T>(
    id: i64,
    motivo: impl Into<String>,
) -> rusqlite::Result<std::result::Result<T, Ilegible>> {
    Ok(Err(Ilegible {
        id,
        motivo: motivo.into(),
    }))
}

/// Convierte en fila ilegible todo error de lectura de una columna: un tipo
/// distinto del esperado (un BLOB, un NULL, un texto donde va un número), un
/// texto que no es UTF-8 o un entero fuera de rango. Solo lo que viene del
/// propio SQLite (un fallo de entrada y salida, una base ocupada) se propaga: no
/// es culpa de la fila. El motivo nunca lleva el valor.
fn tolerar<T>(
    id: i64,
    leido: rusqlite::Result<std::result::Result<T, Ilegible>>,
) -> rusqlite::Result<std::result::Result<T, Ilegible>> {
    match leido {
        Err(
            rusqlite::Error::FromSqlConversionFailure(columna, ..)
            | rusqlite::Error::InvalidColumnType(columna, ..),
        ) => fila_ilegible(
            id,
            format!("la columna {columna} no tiene el tipo esperado"),
        ),
        Err(rusqlite::Error::Utf8Error(columna, _)) => fila_ilegible(
            id,
            format!("la columna {columna} no es un texto UTF-8 válido"),
        ),
        Err(rusqlite::Error::IntegralValueOutOfRange(columna, _)) => {
            fila_ilegible(id, format!("la columna {columna} está fuera de rango"))
        }
        otro => otro,
    }
}

/// Un aviso ya dado de una fila ilegible.
struct Avisada {
    /// Ruta de la base de datos, para no mezclar las de dos `magi.db`.
    base: String,
    tabla: &'static str,
    id: i64,
    motivo: String,
}

/// Tope de filas avisadas que se recuerdan por base de datos.
const MAXIMO_AVISADAS: usize = 256;
/// Tope de filas avisadas que se recuerdan en todo el proceso, sumadas las de
/// todas las bases (un proceso normal abre una; las pruebas, muchas).
const MAXIMO_AVISADAS_TOTAL: usize = 4096;

/// Las filas ilegibles de las que ya se avisó en este proceso. La lectura vive
/// en el núcleo y la usan procesos distintos (cliente, servidor, CLI), así que
/// el recuerdo es del propio módulo.
static AVISADAS: Mutex<Vec<Avisada>> = Mutex::new(Vec::new());

/// Avisa en el log de las filas ilegibles de una lectura de las que todavía no
/// se había avisado (o cuyo motivo cambió). Una fila que se vuelve a leer bien
/// sale del recuerdo: si se rompe otra vez, se avisa otra vez. Pasado el tope de
/// una base no se recuerda nada más: las filas de sobra no avisan una a una, sino
/// con **un** aviso por lectura que dice cuántas son, y así ni la memoria crece
/// sin límite ni el log se inunda (600 filas rotas no son 600 líneas por cada
/// lectura). Una base en memoria no tiene ruta con la que distinguirla de otra:
/// avisa de cada fila en cada lectura, con el mismo tope y el mismo resumen.
fn avisar_ilegibles(
    conexion: &Connection,
    tabla: &'static str,
    legibles: &[i64],
    ilegibles: Vec<Ilegible>,
) {
    let base = conexion
        .path()
        .filter(|ruta| !ruta.is_empty())
        .map(str::to_string);
    let mut nuevas: Vec<Ilegible> = Vec::new();
    let mut sin_recordar = 0_usize;
    match base {
        None => {
            for ilegible in ilegibles {
                if nuevas.len() < MAXIMO_AVISADAS {
                    nuevas.push(ilegible);
                } else {
                    sin_recordar += 1;
                }
            }
        }
        Some(base) => {
            let mut avisadas = AVISADAS.lock().unwrap_or_else(PoisonError::into_inner);
            if !avisadas.is_empty() {
                let legibles: HashSet<i64> = legibles.iter().copied().collect();
                avisadas.retain(|avisada| {
                    avisada.base != base
                        || avisada.tabla != tabla
                        || !legibles.contains(&avisada.id)
                });
            }
            let mut de_esta_base = avisadas
                .iter()
                .filter(|avisada| avisada.base == base)
                .count();
            for ilegible in ilegibles {
                let ya = avisadas.iter().position(|avisada| {
                    avisada.base == base && avisada.tabla == tabla && avisada.id == ilegible.id
                });
                match ya {
                    Some(posicion) if avisadas[posicion].motivo == ilegible.motivo => {}
                    Some(posicion) => {
                        avisadas[posicion].motivo.clone_from(&ilegible.motivo);
                        nuevas.push(ilegible);
                    }
                    None if de_esta_base < MAXIMO_AVISADAS
                        && avisadas.len() < MAXIMO_AVISADAS_TOTAL =>
                    {
                        avisadas.push(Avisada {
                            base: base.clone(),
                            tabla,
                            id: ilegible.id,
                            motivo: ilegible.motivo.clone(),
                        });
                        de_esta_base += 1;
                        nuevas.push(ilegible);
                    }
                    None => sin_recordar += 1,
                }
            }
        }
    }
    for ilegible in nuevas {
        tracing::warn!(
            tabla,
            fila = ilegible.id,
            "fila de agentes ilegible, se salta: {}",
            ilegible.motivo
        );
    }
    if sin_recordar > 0 {
        tracing::warn!(
            tabla,
            filas = sin_recordar,
            "{sin_recordar} filas más de {tabla} ilegibles, se saltan (son demasiadas para \
             avisar de cada una)"
        );
    }
}

/// ¿Existe una fila con ese id en la tabla? Solo se llama con un nombre de
/// tabla fijo del código (GRUPOS), nunca con texto de fuera.
fn existe(conexion: &Connection, tabla: &str, id: i64) -> Result<bool> {
    Ok(conexion
        .query_row(
            &format!("SELECT 1 FROM {tabla} WHERE id = ?1"),
            params![id],
            |_| Ok(()),
        )
        .optional()?
        .is_some())
}

/// ¿Es una fecha opcional que está, pero vacía?
fn fecha_vacia(fecha: Option<&String>) -> bool {
    fecha.is_some_and(|fecha| fecha.trim().is_empty())
}

// ---------------------------------------------------------------------- clave

/// El id de la única fila de CLAVE_AGENTES.
const ID_CLAVE: i64 = 1;

type FilaClave = std::result::Result<ClaveAgentes, Ilegible>;

fn mapear_clave(fila: &Row<'_>) -> rusqlite::Result<FilaClave> {
    let id: i64 = fila.get(0)?;
    tolerar(id, leer_fila_clave(fila, id))
}

fn leer_fila_clave(fila: &Row<'_>, id: i64) -> rusqlite::Result<FilaClave> {
    let clave_hash: String = fila.get(1)?;
    let clave_prefijo: String = fila.get(2)?;
    let creada_en: String = fila.get(3)?;
    let cambiada_en: String = fila.get(4)?;
    if !es_huella_valida(&clave_hash) || !es_prefijo_valido(&clave_prefijo) {
        return fila_ilegible(id, "no tiene la huella o el prefijo de la clave");
    }
    if creada_en.trim().is_empty() || cambiada_en.trim().is_empty() {
        return fila_ilegible(id, "tiene una fecha vacía");
    }
    Ok(Ok(ClaveAgentes {
        clave_hash,
        clave_prefijo,
        creada_en,
        cambiada_en,
    }))
}

/// La clave de agentes del equipo, o `None` si no hay. Una fila que no se puede
/// leer (una huella que no es un SHA-256, un prefijo raro, una fecha vacía, una
/// columna con otro tipo) también da `None`, con un aviso en el log: falla
/// cerrado, porque sin una huella válida ninguna clave casa con ella.
pub fn leer_clave(conexion: &Connection) -> Result<Option<ClaveAgentes>> {
    let fila = conexion
        .query_row(
            "SELECT id, clave_hash, clave_prefijo, creada_en, cambiada_en FROM CLAVE_AGENTES \
             WHERE id = ?1",
            params![ID_CLAVE],
            mapear_clave,
        )
        .optional()?;
    match fila {
        Some(Ok(clave)) => {
            avisar_ilegibles(conexion, "CLAVE_AGENTES", &[ID_CLAVE], Vec::new());
            Ok(Some(clave))
        }
        Some(Err(ilegible)) => {
            avisar_ilegibles(conexion, "CLAVE_AGENTES", &[], vec![ilegible]);
            Ok(None)
        }
        None => Ok(None),
    }
}

/// Guarda la huella y el prefijo de la clave de agentes: crea la fila si no
/// había ninguna (`Creada`) o la sustituye (`Cambiada`), conservando
/// `creada_en`; `cambiada_en` pasa a ser `ahora`. Una fila que había pero no se
/// podía leer se sustituye igual, y su `creada_en` solo se conserva si es una
/// fecha que se sabe leer: si no (vacía, otro tipo, UTF-8 inválido), se rehace
/// con `ahora`, porque conservarla dejaría la fila rota tras cada `R`. La
/// huella (SHA-256, 64 hexadecimales en minúscula) y el prefijo (12 caracteres
/// que empiezan por `magi_ag_`) los calcula quien genera la clave: aquí nunca
/// llega la clave, y lo que no tiene esa forma se rechaza. Va en su propia
/// transacción `IMMEDIATE`: quien llama no puede tener otra abierta en la misma
/// conexión.
pub fn fijar_clave(
    conexion: &Connection,
    clave_hash: &str,
    clave_prefijo: &str,
    ahora: &str,
) -> Result<CambioClave> {
    validar_clave(clave_hash, clave_prefijo)?;
    let ahora = formatear_fecha(&exigir_ahora(ahora)?);
    let transaccion = transaccion(conexion)?;
    // `None`: no había fila. `Some(None)`: había, con una `creada_en` que no se
    // puede leer como fecha.
    let anterior: Option<Option<String>> = transaccion
        .query_row(
            "SELECT creada_en FROM CLAVE_AGENTES WHERE id = ?1",
            params![ID_CLAVE],
            |fila| {
                Ok(fila
                    .get::<_, String>(0)
                    .ok()
                    .filter(|creada| parsear_fecha(creada).is_some()))
            },
        )
        .optional()?;
    let habia = anterior.is_some();
    let creada_en = anterior.flatten().unwrap_or_else(|| ahora.clone());
    transaccion.execute(
        "INSERT INTO CLAVE_AGENTES (id, clave_hash, clave_prefijo, creada_en, cambiada_en) \
         VALUES (?1, ?2, ?3, ?4, ?5) \
         ON CONFLICT(id) DO UPDATE SET \
           clave_hash = excluded.clave_hash, \
           clave_prefijo = excluded.clave_prefijo, \
           creada_en = excluded.creada_en, \
           cambiada_en = excluded.cambiada_en",
        params![ID_CLAVE, clave_hash, clave_prefijo, creada_en, ahora],
    )?;
    transaccion.commit()?;
    Ok(if habia {
        CambioClave::Cambiada
    } else {
        CambioClave::Creada
    })
}

// ---------------------------------------------------------------------- modos

const SELECCION_MODO: &str = "SELECT id, modo, creado_en, caduca_en, renovado_en, quitado_en, \
                              quitado_por FROM MODOS_AGENTES";

type FilaModo = std::result::Result<ModoDado, Ilegible>;

fn mapear_modo(fila: &Row<'_>) -> rusqlite::Result<FilaModo> {
    let id: i64 = fila.get(0)?;
    tolerar(id, leer_fila_modo(fila, id))
}

fn leer_fila_modo(fila: &Row<'_>, id: i64) -> rusqlite::Result<FilaModo> {
    let modo: String = fila.get(1)?;
    let creado_en: String = fila.get(2)?;
    let caduca_en: String = fila.get(3)?;
    let renovado_en: Option<String> = fila.get(4)?;
    let quitado_en: Option<String> = fila.get(5)?;
    let quitado_por: Option<String> = fila.get(6)?;

    let Some(modo) = ModoAgente::desde_texto(&modo) else {
        return fila_ilegible(id, "el modo es desconocido");
    };
    if creado_en.trim().is_empty() || caduca_en.trim().is_empty() {
        return fila_ilegible(id, "tiene una fecha vacía");
    }
    let Some(caduca) = parsear_fecha(&caduca_en) else {
        return fila_ilegible(id, "la fecha de caducidad no es válida");
    };
    if fecha_vacia(renovado_en.as_ref()) || fecha_vacia(quitado_en.as_ref()) {
        return fila_ilegible(id, "tiene una fecha vacía");
    }
    let Some(creado) = parsear_fecha(&creado_en) else {
        return fila_ilegible(id, "la fecha de creación no es válida");
    };
    let renovado = match renovado_en.as_deref().map(parsear_fecha) {
        None => None,
        Some(Some(renovado)) => Some(renovado),
        Some(None) => return fila_ilegible(id, "la fecha de renovación no es válida"),
    };
    // Como al darlo o renovarlo: la caducidad cuenta desde la última de las dos
    // y no pasa de lo que dura su modo. Una que pasa (una base tocada a mano)
    // sería un modo sin fin: se salta.
    if pasa_de_su_duracion(modo, renovado.unwrap_or(creado), caduca) {
        return fila_ilegible(id, "la caducidad pasa de la duración máxima de su modo");
    }
    // Quitado y quién lo quitó van juntos, y solo lo quitan el usuario o un
    // corte. Una fila a medias se salta: nunca concede nada.
    match (&quitado_en, quitado_por.as_deref()) {
        (None, None) | (Some(_), Some(QUITADO_POR_USUARIO | QUITADO_POR_CORTE)) => {}
        _ => return fila_ilegible(id, "no se sabe si está quitado ni quién lo quitó"),
    }
    Ok(Ok(ModoDado {
        id,
        modo,
        creado_en,
        caduca_en,
        renovado_en,
        quitado_en,
        quitado_por,
        destinos: Vec::new(),
    }))
}

/// Un destino leído de una fila: uno de los cuatro, o por qué no se entiende.
fn leer_destino(fila: &Row<'_>) -> rusqlite::Result<std::result::Result<DestinoModo, Ilegible>> {
    let id: i64 = fila.get(0)?;
    tolerar(id, leer_destino_columnas(fila, id))
}

fn leer_destino_columnas(
    fila: &Row<'_>,
    id: i64,
) -> rusqlite::Result<std::result::Result<DestinoModo, Ilegible>> {
    let host_id: Option<i64> = fila.get(1)?;
    let grupo_id: Option<i64> = fila.get(2)?;
    let etiqueta: Option<String> = fila.get(3)?;
    let todos: i64 = fila.get(4)?;
    // Solo 0 y 1: cualquier otro valor no se interpreta como un «sí».
    let todos = match todos {
        0 => false,
        1 => true,
        _ => return fila_ilegible(id, "el valor de «todos» no es válido"),
    };
    match (host_id, grupo_id, etiqueta, todos) {
        (Some(host), None, None, false) => Ok(Ok(DestinoModo::Host(host))),
        (None, Some(grupo), None, false) => Ok(Ok(DestinoModo::Grupo(grupo))),
        (None, None, Some(etiqueta), false) => match normalizar_etiqueta(&etiqueta) {
            Ok(etiqueta) => Ok(Ok(DestinoModo::Etiqueta(etiqueta))),
            Err(_) => fila_ilegible(id, "la etiqueta del destino no vale como destino"),
        },
        (None, None, None, true) => Ok(Ok(DestinoModo::Todos)),
        (None, None, None, false) => fila_ilegible(id, "el destino está vacío"),
        _ => fila_ilegible(id, "el destino tiene más de un campo rellenado"),
    }
}

/// Rellena los destinos de unos modos, en el orden en que se guardaron,
/// saltando (con un aviso) los que no se entienden y sin repetir los que dicen
/// lo mismo. «Todos» en un modo libre (la base tocada a mano) también se salta:
/// la vía libre nunca cubre toda la flota. Una sola sentencia preparada para
/// todos, que busca por el índice de `modo_id`, y un solo aviso por lectura.
fn cargar_destinos(conexion: &Connection, modos: &mut [ModoDado]) -> Result<()> {
    if modos.is_empty() {
        return Ok(());
    }
    let mut sentencia = conexion.prepare_cached(
        "SELECT id, host_id, grupo_id, etiqueta, todos FROM MODO_DESTINOS \
         WHERE modo_id = ?1 ORDER BY id",
    )?;
    let mut legibles = Vec::new();
    let mut ilegibles = Vec::new();
    for modo in modos.iter_mut() {
        let filas = sentencia.query_map(params![modo.id], |fila| {
            let id: i64 = fila.get(0)?;
            Ok((id, leer_destino(fila)?))
        })?;
        for fila in filas {
            let (id, destino) = fila?;
            match destino {
                Ok(DestinoModo::Todos) if modo.modo == ModoAgente::Libre => {
                    ilegibles.push(Ilegible {
                        id,
                        motivo: "«todos los hosts» no vale en un modo libre".to_string(),
                    });
                }
                Ok(destino) => {
                    legibles.push(id);
                    if !modo.destinos.contains(&destino) {
                        modo.destinos.push(destino);
                    }
                }
                Err(ilegible) => ilegibles.push(ilegible),
            }
        }
    }
    drop(sentencia);
    avisar_ilegibles(conexion, "MODO_DESTINOS", &legibles, ilegibles);
    Ok(())
}

/// Lee modos de una consulta, saltando (con un aviso) los ilegibles, y se queda
/// con los que cumplen `conservar` antes de cargar sus destinos: así los
/// destinos de los que no interesan (los caducados, que pueden ser miles) no se
/// leen. Un error real de SQLite sí se propaga.
fn consultar_modos(
    conexion: &Connection,
    resto: &str,
    parametros: &[&dyn rusqlite::ToSql],
    conservar: impl Fn(&ModoDado) -> bool,
) -> Result<Vec<ModoDado>> {
    let mut sentencia = conexion.prepare(&format!("{SELECCION_MODO} {resto}"))?;
    let filas = sentencia.query_map(parametros, mapear_modo)?;
    let mut modos = Vec::new();
    let mut ilegibles = Vec::new();
    for fila in filas {
        match fila? {
            Ok(modo) => modos.push(modo),
            Err(ilegible) => ilegibles.push(ilegible),
        }
    }
    let legibles: Vec<i64> = modos.iter().map(|modo| modo.id).collect();
    avisar_ilegibles(conexion, "MODOS_AGENTES", &legibles, ilegibles);
    modos.retain(|modo| conservar(modo));
    cargar_destinos(conexion, &mut modos)?;
    Ok(modos)
}

/// Comprueba, dentro de la transacción de quien llama, que los hosts de los
/// destinos existen y son `ssh` (los escritorios remotos no tienen agente) y
/// que los grupos existen.
fn comprobar_destinos(conexion: &Connection, destinos: &[DestinoModo]) -> Result<()> {
    for destino in destinos {
        match destino {
            DestinoModo::Host(id) => {
                let tipo: Option<String> = conexion
                    .query_row(
                        "SELECT tipo FROM HOSTS WHERE id = ?1",
                        params![id],
                        |fila| fila.get(0),
                    )
                    .optional()?;
                match tipo {
                    None => bail!("ese host ya no existe"),
                    Some(tipo) if TipoHost::desde_texto(&tipo) != Some(TipoHost::Ssh) => bail!(
                        "ese host no es un host ssh: un modo para agentes solo cubre hosts ssh, \
                         no escritorios remotos"
                    ),
                    Some(_) => {}
                }
            }
            DestinoModo::Grupo(id) if !existe(conexion, "GRUPOS", *id)? => {
                bail!("ese grupo ya no existe")
            }
            _ => {}
        }
    }
    Ok(())
}

/// Da un modo y devuelve su id: modo, destinos y duración en minutos desde
/// `ahora` (la vía libre, 15, 60 o 240; los demás, horas enteras de 1 a 168).
/// Exige al menos un destino y que los hosts (de tipo `ssh`) y los grupos
/// existan; las etiquetas se guardan recortadas y en minúsculas, sin repetir,
/// `sin-agentes` no vale y «todos» no vale para la vía libre. Todo va en una
/// transacción: o se guarda el modo con todos sus destinos, o nada.
pub fn dar_modo(
    conexion: &Connection,
    modo: ModoAgente,
    destinos: &[DestinoModo],
    duracion_min: u32,
    ahora: &str,
) -> Result<i64> {
    validar_duracion(modo, duracion_min)?;
    let ahora = exigir_ahora(ahora)?;
    let caduca_en = sumar_minutos(&ahora, duracion_min)?;
    let ahora = formatear_fecha(&ahora);
    let destinos = normalizar_destinos(modo, destinos)?;

    let transaccion = transaccion(conexion)?;
    comprobar_destinos(&transaccion, &destinos)?;
    transaccion.execute(
        "INSERT INTO MODOS_AGENTES (modo, creado_en, caduca_en, renovado_en, quitado_en, \
         quitado_por) VALUES (?1, ?2, ?3, NULL, NULL, NULL)",
        params![modo.como_texto(), ahora, caduca_en],
    )?;
    let modo_id = transaccion.last_insert_rowid();
    for destino in &destinos {
        match destino {
            DestinoModo::Host(id) => transaccion.execute(
                "INSERT INTO MODO_DESTINOS (modo_id, host_id, grupo_id, etiqueta, todos) \
                 VALUES (?1, ?2, NULL, NULL, 0)",
                params![modo_id, id],
            )?,
            DestinoModo::Grupo(id) => transaccion.execute(
                "INSERT INTO MODO_DESTINOS (modo_id, host_id, grupo_id, etiqueta, todos) \
                 VALUES (?1, NULL, ?2, NULL, 0)",
                params![modo_id, id],
            )?,
            DestinoModo::Etiqueta(etiqueta) => transaccion.execute(
                "INSERT INTO MODO_DESTINOS (modo_id, host_id, grupo_id, etiqueta, todos) \
                 VALUES (?1, NULL, NULL, ?2, 0)",
                params![modo_id, etiqueta],
            )?,
            DestinoModo::Todos => transaccion.execute(
                "INSERT INTO MODO_DESTINOS (modo_id, host_id, grupo_id, etiqueta, todos) \
                 VALUES (?1, NULL, NULL, NULL, 1)",
                params![modo_id],
            )?,
        };
    }
    transaccion.commit()?;
    Ok(modo_id)
}

/// Renueva un modo: `caduca_en` pasa a ser `ahora` más la duración (en minutos,
/// la que admite su modo) y `renovado_en`, `ahora`. Uno de *mirar* o *con
/// aprobación* caducado sí se puede renovar; una vía libre caducada no, se abre
/// otra (informe §7.12). `false` si está quitado, si es una vía libre que ya no
/// está vigente en `ahora`, si no existe o si su fila no se puede leer: un
/// quitado no vuelve (se da otro modo).
pub fn renovar_modo(
    conexion: &Connection,
    id: i64,
    duracion_min: u32,
    ahora: &str,
) -> Result<bool> {
    let ahora = exigir_ahora(ahora)?;
    let caduca_en = sumar_minutos(&ahora, duracion_min)?;
    let ahora = formatear_fecha(&ahora);
    // La lectura del modo (para validar la duración) y el cambio, juntos. La
    // fila se lee como en los listados: una que no se entiende (que nunca se
    // listó ni concedió nada) no se arregla renovándola.
    let transaccion = transaccion(conexion)?;
    let fila = transaccion
        .query_row(
            &format!("{SELECCION_MODO} WHERE id = ?1"),
            params![id],
            mapear_modo,
        )
        .optional()?;
    let Some(Ok(modo)) = fila else {
        return Ok(false);
    };
    if modo.esta_quitado() {
        return Ok(false);
    }
    // Se mira aquí, con el `ahora` de la transacción, y no solo en la vista: así
    // ningún camino reabre una vía libre sin prepararla ni pasar por `Ctrl+K`.
    if modo.modo == ModoAgente::Libre && !modo.vigente(&ahora) {
        return Ok(false);
    }
    validar_duracion(modo.modo, duracion_min)?;
    let cambiadas = transaccion.execute(
        "UPDATE MODOS_AGENTES SET caduca_en = ?1, renovado_en = ?2 \
         WHERE id = ?3 AND quitado_en IS NULL",
        params![caduca_en, ahora, id],
    )?;
    transaccion.commit()?;
    Ok(cambiadas > 0)
}

/// Quita un modo (es final). `por` es `usuario` (con `x`, `t` o `m`) o `corte`
/// (con `X` o `magi agentes cortar`); cualquier otro valor es un error. `false`
/// si ya estaba quitado o no existe.
pub fn quitar_modo(conexion: &Connection, id: i64, por: &str, ahora: &str) -> Result<bool> {
    if por != QUITADO_POR_USUARIO && por != QUITADO_POR_CORTE {
        bail!("un modo solo lo quita «{QUITADO_POR_USUARIO}» o un «{QUITADO_POR_CORTE}»");
    }
    let ahora = formatear_fecha(&exigir_ahora(ahora)?);
    let cambiadas = conexion.execute(
        "UPDATE MODOS_AGENTES SET quitado_en = ?1, quitado_por = ?2 \
         WHERE id = ?3 AND quitado_en IS NULL",
        params![ahora, por, id],
    )?;
    Ok(cambiadas > 0)
}

/// Quita todos los modos vigentes en `ahora` (sin quitar y sin caducar) con
/// `quitado_por = corte` y dice cuántos, cuántos de ellos eran vías libres y
/// cuáles (como estaban antes, con sus destinos, leídos en la misma
/// transacción). Los caducados no se tocan: ya no autorizan nada. Lo que no se
/// puede leer (una caducidad que no es texto o fecha) no cuenta como vigente;
/// un modo con un valor que no se entiende sí se quita si su caducidad es
/// válida (quitar siempre es del lado seguro), pero no cuenta como vía libre ni
/// va en `quitados`. Es la mitad de `X` y de `magi agentes cortar`; la otra la
/// hace el servidor.
pub fn cortar_modos(conexion: &Connection, ahora: &str) -> Result<CorteModos> {
    let ahora_fecha = exigir_ahora(ahora)?;
    let ahora = formatear_fecha(&ahora_fecha);
    let transaccion = transaccion(conexion)?;
    let candidatos: Vec<(i64, Option<String>, Option<String>, FilaModo)> = {
        let mut sentencia = transaccion.prepare(&format!(
            "{SELECCION_MODO} WHERE quitado_en IS NULL ORDER BY id"
        ))?;
        let filas = sentencia.query_map([], |fila| {
            // Lo que tiene otro tipo no se entiende: ni vigente ni libre. La
            // fila entera, como en los listados, es lo que se devuelve.
            Ok((
                fila.get::<_, i64>(0)?,
                fila.get::<_, String>(1).ok(),
                fila.get::<_, String>(3).ok(),
                mapear_modo(fila)?,
            ))
        })?;
        filas.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut corte = CorteModos::default();
    for (id, modo, caduca_en, como_estaba) in candidatos {
        let vigente = caduca_en
            .as_deref()
            .and_then(parsear_fecha)
            .is_some_and(|caduca| caduca > ahora_fecha);
        if !vigente {
            continue;
        }
        let quitadas = transaccion.execute(
            "UPDATE MODOS_AGENTES SET quitado_en = ?1, quitado_por = ?2 \
             WHERE id = ?3 AND quitado_en IS NULL",
            params![ahora, QUITADO_POR_CORTE, id],
        )?;
        if quitadas > 0 {
            corte.modos += 1;
            if modo.as_deref().and_then(ModoAgente::desde_texto) == Some(ModoAgente::Libre) {
                corte.libres += 1;
            }
            if let Ok(como_estaba) = como_estaba {
                corte.quitados.push(como_estaba);
            }
        }
    }
    cargar_destinos(&transaccion, &mut corte.quitados)?;
    transaccion.commit()?;
    Ok(corte)
}

/// Los modos con sus destinos, por id: vigentes y caducados y, con
/// `incluir_quitados`, también los quitados. Los ilegibles se saltan con un
/// aviso.
pub fn listar_modos(conexion: &Connection, incluir_quitados: bool) -> Result<Vec<ModoDado>> {
    if incluir_quitados {
        consultar_modos(conexion, "ORDER BY id", &[], |_| true)
    } else {
        consultar_modos(
            conexion,
            "WHERE quitado_en IS NULL ORDER BY id",
            &[],
            |_| true,
        )
    }
}

/// Un modo por su id. `None` si no existe o no se puede leer.
pub fn obtener_modo(conexion: &Connection, id: i64) -> Result<Option<ModoDado>> {
    Ok(
        consultar_modos(conexion, "WHERE id = ?1", &[&id], |_| true)?
            .into_iter()
            .next(),
    )
}

/// Los modos que autorizan algo en `ahora`: sin quitar y con `caduca_en`
/// posterior a `ahora`, comparados como instantes. Solo carga los destinos de
/// esos: los caducados, que pueden ser muchos, no se leen más allá de su fila.
pub fn modos_vigentes(conexion: &Connection, ahora: &str) -> Result<Vec<ModoDado>> {
    exigir_ahora(ahora)?;
    consultar_modos(
        conexion,
        "WHERE quitado_en IS NULL ORDER BY id",
        &[],
        |modo| modo.vigente(ahora),
    )
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn los_modos_van_y_vienen_del_texto_y_se_ordenan_por_rango() {
        for (modo, texto, rango, persona) in [
            (ModoAgente::Mirar, "mirar", 1, "mirar"),
            (
                ModoAgente::ConAprobacion,
                "con_aprobacion",
                2,
                "con aprobación",
            ),
            (ModoAgente::Libre, "libre", 3, "libre"),
        ] {
            assert_eq!(modo.como_texto(), texto);
            assert_eq!(ModoAgente::desde_texto(texto), Some(modo));
            assert_eq!(modo.rango(), rango);
            assert_eq!(modo.para_persona(), persona);
            // Lo que va por la puerta y el protocolo es el mismo texto.
            assert_eq!(
                serde_json::to_string(&modo).unwrap(),
                format!("\"{texto}\"")
            );
            assert_eq!(
                serde_json::from_str::<ModoAgente>(&format!("\"{texto}\"")).unwrap(),
                modo
            );
        }
        assert!(ModoAgente::Mirar < ModoAgente::ConAprobacion);
        assert!(ModoAgente::ConAprobacion < ModoAgente::Libre);
        for malo in [
            "",
            "Mirar",
            "MIRAR",
            " mirar",
            "con aprobación",
            "con-aprobacion",
            "operar",
            "shell",
        ] {
            assert_eq!(ModoAgente::desde_texto(malo), None, "{malo:?}");
        }
    }

    #[test]
    fn la_huella_es_un_sha256_en_minuscula_y_el_prefijo_son_doce_caracteres() {
        assert!(es_huella_valida(&"0123456789abcdef".repeat(4)));
        for mala in [
            "",
            &"a".repeat(63),
            &"a".repeat(65),
            &"A".repeat(64),
            &"g".repeat(64),
            &format!("{} ", "a".repeat(63)),
            &"é".repeat(32),
        ] {
            assert!(!es_huella_valida(mala), "{mala:?}");
        }
        for bueno in ["magi_ag_AbCd", "magi_ag_0-_9", "magi_ag_zzzz"] {
            assert!(es_prefijo_valido(bueno), "{bueno}");
        }
        for malo in [
            "",
            "magi_ag_",
            "magi_ag_abc",
            "magi_ag_abcde",
            "Magi_ag_abcd",
            "magi_xx_abcd",
            "magi_ag_ab d",
            "magi_ag_ab\n_",
            "magi_ag_ñññ",
            "magi_ag_AbCdEfGhIjKlMnOpQrStUvWxYz0123456789AbCdEfG",
        ] {
            assert!(!es_prefijo_valido(malo), "{malo:?}");
        }
        assert!(validar_clave(&"a".repeat(64), "magi_ag_AbCd").is_ok());
        assert!(validar_clave("", "magi_ag_AbCd").is_err());
        assert!(validar_clave(&"a".repeat(64), "").is_err());
    }

    #[test]
    fn un_reloj_que_no_se_entiende_es_un_error() {
        for malo in ["", "ayer", "2026-12-05", "2026-13-45T00:00:00+01:00", "\0"] {
            assert!(exigir_ahora(malo).is_err(), "{malo:?}");
        }
    }

    #[test]
    fn las_duraciones_dependen_del_modo() {
        for buena in DURACIONES_LIBRE_MIN {
            assert!(
                validar_duracion(ModoAgente::Libre, buena).is_ok(),
                "{buena}"
            );
        }
        for mala in [0, 14, 16, 30, 59, 61, 120, 239, 241, 480, 10_080] {
            assert!(validar_duracion(ModoAgente::Libre, mala).is_err(), "{mala}");
        }
        for modo in [ModoAgente::Mirar, ModoAgente::ConAprobacion] {
            for buena in [60, 120, 480, 1_440, 10_080] {
                assert!(validar_duracion(modo, buena).is_ok(), "{modo:?} {buena}");
            }
            for mala in [0, 15, 59, 61, 90, 10_020 + 61, 10_140, u32::MAX] {
                assert!(validar_duracion(modo, mala).is_err(), "{modo:?} {mala}");
            }
        }
    }

    #[test]
    fn la_caducidad_leida_no_pasa_de_lo_que_dura_su_modo_con_un_minuto_de_margen() {
        assert_eq!(duracion_maxima_min(ModoAgente::Libre), 240);
        assert_eq!(duracion_maxima_min(ModoAgente::Mirar), 10_080);
        assert_eq!(duracion_maxima_min(ModoAgente::ConAprobacion), 10_080);
        let desde = exigir_ahora("2026-12-05T10:00:00+01:00").unwrap();
        let en = |texto: &str| exigir_ahora(texto).unwrap();
        let libre = |caduca: &str| pasa_de_su_duracion(ModoAgente::Libre, desde, en(caduca));
        assert!(!libre("2026-12-05T14:01:00+01:00"));
        assert!(!libre("2026-12-05T13:01:00Z"), "es el mismo instante");
        assert!(libre("2026-12-05T14:01:01+01:00"));
        assert!(libre("2027-12-05T10:00:00+01:00"));
        // Una caducidad ya pasada no pasa de nada: es un modo caducado.
        assert!(!libre("2020-01-01T00:00:00+00:00"));
        for modo in [ModoAgente::Mirar, ModoAgente::ConAprobacion] {
            let pasa = |caduca: &str| pasa_de_su_duracion(modo, desde, en(caduca));
            assert!(!pasa("2026-12-12T10:01:00+01:00"), "{modo:?}");
            assert!(pasa("2026-12-12T10:01:01+01:00"), "{modo:?}");
            assert!(pasa("9999-12-31T23:59:59+00:00"), "{modo:?}");
        }
    }

    #[test]
    fn sumar_minutos_conserva_el_desfase_y_el_formato() {
        let ahora = exigir_ahora("2026-12-05T10:00:00+01:00").unwrap();
        assert_eq!(
            sumar_minutos(&ahora, 15).unwrap(),
            "2026-12-05T10:15:00+01:00"
        );
        assert_eq!(
            sumar_minutos(&ahora, 480).unwrap(),
            "2026-12-05T18:00:00+01:00"
        );
        assert_eq!(
            sumar_minutos(&ahora, 10_080).unwrap(),
            "2026-12-12T10:00:00+01:00"
        );
        let en_utc = exigir_ahora("2026-12-05T23:30:00Z").unwrap();
        assert_eq!(
            sumar_minutos(&en_utc, 60).unwrap(),
            "2026-12-06T00:30:00+00:00"
        );
    }

    /// Regresión: pasado el año 9999, chrono escribe la fecha con signo
    /// (`+10000-…`), que RFC 3339 no admite: el modo nacería ilegible. Es un
    /// error al darlo, no una fila que luego se salta.
    #[test]
    fn una_caducidad_que_no_se_sabria_leer_es_un_error() {
        let al_final = exigir_ahora("9999-12-31T23:30:00+00:00").unwrap();
        assert_eq!(
            sumar_minutos(&al_final, 15).unwrap(),
            "9999-12-31T23:45:00+00:00"
        );
        let error = sumar_minutos(&al_final, 60).unwrap_err();
        assert!(error.to_string().contains("fuera de rango"), "{error}");
    }

    #[test]
    fn los_destinos_se_normalizan_no_se_repiten_y_todos_no_vale_para_libre() {
        let destinos = normalizar_destinos(
            ModoAgente::ConAprobacion,
            &[
                DestinoModo::Etiqueta("  Prod ".to_string()),
                DestinoModo::Etiqueta("prod".to_string()),
                DestinoModo::Host(3),
                DestinoModo::Host(3),
                DestinoModo::Grupo(3),
                DestinoModo::Todos,
                DestinoModo::Todos,
            ],
        )
        .unwrap();
        assert_eq!(
            destinos,
            vec![
                DestinoModo::Etiqueta("prod".to_string()),
                DestinoModo::Host(3),
                DestinoModo::Grupo(3),
                DestinoModo::Todos,
            ]
        );
        assert!(normalizar_destinos(ModoAgente::Mirar, &[]).is_err());
        assert!(normalizar_destinos(
            ModoAgente::Mirar,
            &[DestinoModo::Etiqueta("   ".to_string())]
        )
        .is_err());
        let enorme = "x".repeat(ETIQUETA_MAX_CARACTERES + 1);
        assert!(normalizar_destinos(ModoAgente::Mirar, &[DestinoModo::Etiqueta(enorme)]).is_err());
        let tope = "x".repeat(ETIQUETA_MAX_CARACTERES);
        assert!(normalizar_destinos(ModoAgente::Mirar, &[DestinoModo::Etiqueta(tope)]).is_ok());
        let error = normalizar_destinos(ModoAgente::Libre, &[DestinoModo::Todos]).unwrap_err();
        assert!(error.to_string().contains("vía libre"), "{error}");
        assert!(normalizar_destinos(ModoAgente::Libre, &[DestinoModo::Host(1)]).is_ok());
    }

    #[test]
    fn sin_agentes_no_vale_como_destino_ni_con_otras_mayusculas() {
        for etiqueta in ["sin-agentes", " SIN-Agentes ", "Sin-Agentes\t"] {
            let error = normalizar_destinos(
                ModoAgente::Mirar,
                &[DestinoModo::Etiqueta(etiqueta.to_string())],
            )
            .unwrap_err();
            assert!(
                error.to_string().contains("saca a los hosts de todo modo"),
                "{etiqueta:?}: {error}"
            );
        }
        assert!(normalizar_destinos(
            ModoAgente::Mirar,
            &[DestinoModo::Etiqueta("sin-agente".to_string())]
        )
        .is_ok());
    }

    #[test]
    fn el_debug_de_la_clave_no_lleva_la_huella() {
        let clave = ClaveAgentes {
            clave_hash: "f".repeat(64),
            clave_prefijo: "magi_ag_AbCd".to_string(),
            creada_en: "2026-12-05T10:00:00+01:00".to_string(),
            cambiada_en: "2026-12-05T10:00:00+01:00".to_string(),
        };
        let texto = format!("{clave:?}");
        assert!(!texto.contains(&clave.clave_hash), "{texto}");
        assert!(!texto.contains("clave_hash"), "{texto}");
        assert!(texto.contains("magi_ag_AbCd"), "{texto}");
    }

    #[test]
    fn las_fechas_de_un_modo_se_comparan_como_instantes_no_como_cadenas() {
        let modo = |caduca_en: &str| ModoDado {
            id: 1,
            modo: ModoAgente::Mirar,
            creado_en: "2026-10-25T00:00:00+02:00".to_string(),
            caduca_en: caduca_en.to_string(),
            renovado_en: None,
            quitado_en: None,
            quitado_por: None,
            destinos: Vec::new(),
        };
        // Cambio de hora: 02:30+02:00 (00:30 UTC) es anterior a 02:10+01:00
        // (01:10 UTC) aunque como texto «02:30» sea mayor que «02:10».
        assert!(modo("2026-10-25T02:10:00+01:00").vigente("2026-10-25T02:30:00+02:00"));
        assert!(!modo("2026-10-25T02:30:00+02:00").vigente("2026-10-25T02:10:00+01:00"));
        // El instante exacto de la caducidad ya no autoriza.
        assert!(!modo("2026-12-05T10:00:00+01:00").vigente("2026-12-05T09:00:00Z"));
        assert!(modo("2026-12-05T10:00:00+01:00").vigente("2026-12-05T08:59:59Z"));
        // Lo que no se entiende no autoriza, ni lo quitado.
        assert!(!modo("mañana").vigente("2026-12-05T10:00:00+01:00"));
        assert!(!modo("2026-12-05T10:00:00+01:00").vigente("ahora"));
        let mut quitado = modo("2026-12-06T10:00:00+01:00");
        quitado.quitado_en = Some("2026-12-05T09:00:00+01:00".to_string());
        quitado.quitado_por = Some(QUITADO_POR_USUARIO.to_string());
        assert!(quitado.esta_quitado());
        assert!(!quitado.vigente("2026-12-05T10:00:00+01:00"));
        // Fase 18c: un modo creado más de un minuto en el futuro no vale; un
        // minuto exacto o menos (reloj algo adelantado) sí. Un `creado_en`
        // ilegible tampoco vale.
        let con_creado = |creado_en: &str| ModoDado {
            id: 1,
            modo: ModoAgente::Mirar,
            creado_en: creado_en.to_string(),
            caduca_en: "2026-12-05T12:00:00+01:00".to_string(),
            renovado_en: None,
            quitado_en: None,
            quitado_por: None,
            destinos: Vec::new(),
        };
        let ahora = "2026-12-05T10:00:00+01:00";
        assert!(con_creado("2026-12-05T10:01:00+01:00").vigente(ahora));
        assert!(!con_creado("2026-12-05T10:01:01+01:00").vigente(ahora));
        assert!(!con_creado("mañana").vigente(ahora));
        assert!(!con_creado("2026-12-05T10:01:01+01:00").empieza_en_futuro("ahora"));
        assert!(con_creado("2026-12-05T10:01:01+01:00").empieza_en_futuro(ahora));
    }
}
