//! LEGADO-S1: el almacén de agentes de la Fase 18 (AGENTES, PERMISOS_AGENTE y
//! PERMISO_DESTINOS, migración 12), tal cual estaba, reexportado desde
//! [`super::agentes`]. La migración 13 de la Fase 18b quita esas tablas, así
//! que contra una base abierta por el camino normal estas funciones fallan con
//! «no such table»: solo siguen aquí para que el escritorio compile mientras las
//! pistas del Sprint 1 pasan a CLAVE_AGENTES, MODOS_AGENTES y MODO_DESTINOS. Se
//! borra al cerrar el sprint, con sus envoltorios de `Almacen`; nadie debe
//! empezar a usarlo.
//!
//! Lo que comparte con el almacén nuevo (la lectura tolerante, las fechas, la
//! huella y el prefijo de la clave, las etiquetas) vive en `super::agentes`.
//!
//! Lo que sigue es la documentación de la Fase 18:
//!
//! - **Fichas.** Una ficha de agente nunca se borra: se retira (baja lógica,
//!   final) y su nombre no se reutiliza. Retirarla retira en la misma
//!   transacción sus permisos vigentes: no queda nada colgando. La clave del
//!   agente no se guarda en ningún sitio: aquí solo viven su SHA-256 (64
//!   hexadecimales en minúscula) y su prefijo (12 caracteres que empiezan por
//!   `magi_ag_`), que calcula quien la genera y que se validan al guardarlos. La
//!   huella no puede ser ya de otra ficha (retirada o no): la columna no es
//!   `UNIQUE`, así que lo comprueban `crear_agente` y `cambiar_clave`.
//! - **Permisos.** Un permiso da un nivel (`mirar`, `operar` o `shell`) sobre
//!   unos destinos hasta una fecha. «Caducado» no se escribe: se deriva de
//!   `caduca_en` en cada lectura ([`PermisoAgente::vigente`]). Un permiso
//!   retirado no vuelve; se da otro. Un caducado sí se puede renovar.
//! - **Destinos.** Exactamente uno de tres: un host `ssh` (los escritorios
//!   remotos no tienen agente), un grupo (con los hosts que entren después) o
//!   una etiqueta por su nombre, en minúsculas y recortada (sobrevive a quedarse
//!   sin hosts). `sin-agentes` no vale como destino: esa etiqueta saca al host de
//!   todo permiso. Si el host o el grupo se borran, el destino cae en cascada y
//!   el permiso se queda «sin destinos»: sigue existiendo, pero no cubre nada.
//!
//! Este módulo no escribe en REGISTRO: lo anotan el cliente y el servidor con
//! `registro::anotar`, cuando el efecto ya se ha producido.

use std::fmt;

use anyhow::{anyhow, bail, Result};
use chrono::{DateTime, FixedOffset, TimeDelta};
use rusqlite::{params, Connection, OptionalExtension, Row};

use crate::almacen::transaccion;
use crate::escritorio::TipoHost;

use super::agentes::{
    avisar_ilegibles, es_huella_valida, es_prefijo_valido, exigir_ahora, existe, fila_ilegible,
    formatear_fecha, parsear_fecha, tolerar, validar_clave, Ilegible, ETIQUETA_MAX_CARACTERES,
    ETIQUETA_SIN_AGENTES,
};

/// Longitud máxima del nombre de un agente (`^[a-z0-9][a-z0-9-]{0,31}$`).
pub const NOMBRE_MAX_CARACTERES: usize = 32;
/// Longitud máxima de la nota de un agente.
pub const NOTA_MAX_CARACTERES: usize = 200;
/// Duración mínima de un permiso, en horas.
pub const DURACION_MIN_HORAS: u32 = 1;
/// Duración máxima de un permiso, en horas (7 días).
pub const DURACION_MAX_HORAS: u32 = 168;
/// Quién retira un permiso: el usuario, con `x`.
pub const RETIRADO_POR_USUARIO: &str = "usuario";
/// Quién retira un permiso: un corte (`X` o `magi agentes cortar`).
pub const RETIRADO_POR_CORTE: &str = "corte";

// ---------------------------------------------------------------------- tipos

/// Nivel de un permiso. El orden de las variantes es el de los niveles: el
/// efectivo en un host es el mayor de los permisos vigentes que lo cubren.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum NivelAgente {
    /// Solo leer.
    Mirar,
    /// Además, escribir, acciones de servicio y snippets (con aprobación).
    Operar,
    /// Además, órdenes libres (con aprobación).
    Shell,
}

impl NivelAgente {
    /// El valor que se guarda en `PERMISOS_AGENTE.nivel`.
    #[must_use]
    pub const fn como_texto(self) -> &'static str {
        match self {
            Self::Mirar => "mirar",
            Self::Operar => "operar",
            Self::Shell => "shell",
        }
    }

    /// El nivel de un texto guardado; `None` si no es uno de los tres (sin
    /// distinguir nada más: ni mayúsculas ni espacios).
    #[must_use]
    pub fn desde_texto(texto: &str) -> Option<Self> {
        match texto {
            "mirar" => Some(Self::Mirar),
            "operar" => Some(Self::Operar),
            "shell" => Some(Self::Shell),
            _ => None,
        }
    }

    /// 1 (`mirar`), 2 (`operar`) o 3 (`shell`).
    #[must_use]
    pub const fn rango(self) -> u8 {
        match self {
            Self::Mirar => 1,
            Self::Operar => 2,
            Self::Shell => 3,
        }
    }
}

/// Una ficha de agente (fila de AGENTES).
#[derive(Clone, PartialEq, Eq)]
pub struct Agente {
    pub id: i64,
    pub nombre: String,
    pub nota: String,
    /// SHA-256 de la clave, en hexadecimal. La clave no se guarda nunca.
    pub clave_hash: String,
    /// Los 12 primeros caracteres de la clave, para reconocerla.
    pub clave_prefijo: String,
    pub clave_cambiada_en: String,
    pub creado_en: String,
    pub retirado_en: Option<String>,
}

/// `Debug` a mano: la huella de la clave no sale nunca (ni en un `{:?}` perdido
/// en un log ni dentro de otro tipo que derive `Debug`). El prefijo sí.
impl fmt::Debug for Agente {
    fn fmt(&self, formato: &mut fmt::Formatter<'_>) -> fmt::Result {
        formato
            .debug_struct("Agente")
            .field("id", &self.id)
            .field("nombre", &self.nombre)
            .field("nota", &self.nota)
            .field("clave_prefijo", &self.clave_prefijo)
            .field("clave_cambiada_en", &self.clave_cambiada_en)
            .field("creado_en", &self.creado_en)
            .field("retirado_en", &self.retirado_en)
            .finish_non_exhaustive()
    }
}

impl Agente {
    /// ¿La ficha está retirada? Es final: no se reactiva.
    #[must_use]
    pub fn esta_retirada(&self) -> bool {
        self.retirado_en.is_some()
    }
}

/// Un destino de un permiso: exactamente uno de los tres.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum DestinoPermiso {
    /// Un host `ssh` suelto, por su id.
    Host(i64),
    /// Un grupo entero, con los hosts que entren en él después.
    Grupo(i64),
    /// Una etiqueta por su nombre, en minúsculas y recortada.
    Etiqueta(String),
}

/// Un permiso de un agente (fila de PERMISOS_AGENTE con sus destinos).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PermisoAgente {
    pub id: i64,
    pub agente_id: i64,
    pub nivel: NivelAgente,
    /// Puede leer ficheros sensibles, y escribirlos con aprobación.
    pub sensibles: bool,
    pub creado_en: String,
    pub caduca_en: String,
    pub renovado_en: Option<String>,
    pub retirado_en: Option<String>,
    /// `usuario` o `corte` (si está retirado).
    pub retirado_por: Option<String>,
    /// Vacío si el host o el grupo se borraron: el permiso no cubre nada.
    pub destinos: Vec<DestinoPermiso>,
}

impl PermisoAgente {
    /// ¿Está retirado? Es final: se da otro permiso.
    #[must_use]
    pub fn esta_retirado(&self) -> bool {
        self.retirado_en.is_some()
    }

    /// ¿Autoriza algo en `ahora`? Sin retirar y con `caduca_en` posterior a
    /// `ahora`. Un `ahora` o un `caduca_en` que no se entienden no autorizan
    /// nada.
    #[must_use]
    pub fn vigente(&self, ahora: &str) -> bool {
        if self.retirado_en.is_some() {
            return false;
        }
        match (parsear_fecha(&self.caduca_en), parsear_fecha(ahora)) {
            (Some(caduca), Some(ahora)) => caduca > ahora,
            _ => false,
        }
    }
}

// ----------------------------------------------------------------- validación

/// Valida el nombre de un agente: `^[a-z0-9][a-z0-9-]{0,31}$`.
pub fn validar_nombre(nombre: &str) -> Result<()> {
    let bytes = nombre.as_bytes();
    let valido = match bytes.split_first() {
        Some((primero, resto)) => {
            bytes.len() <= NOMBRE_MAX_CARACTERES
                && matches!(primero, b'a'..=b'z' | b'0'..=b'9')
                && resto
                    .iter()
                    .all(|byte| matches!(byte, b'a'..=b'z' | b'0'..=b'9' | b'-'))
        }
        None => false,
    };
    if valido {
        Ok(())
    } else {
        bail!(
            "el nombre del agente tiene de 1 a {NOMBRE_MAX_CARACTERES} caracteres: letras \
             minúsculas sin acentos, cifras y guiones, y empieza por una letra o una cifra"
        )
    }
}

/// ¿Es un carácter que una nota no puede llevar? Los de control (también los
/// C1: NEL y el CSI de 8 bits), los saltos de línea y de párrafo Unicode, las
/// marcas invisibles (ancho cero, marcas de dirección, separadores de
/// aislamiento, orden de bytes), las que cambian la dirección del texto (bidi)
/// y las etiquetas U+E0000 a U+E007F. Con ellos una nota podría mover el cursor
/// o repintar la pantalla del terminal (`ESC [2J`, OSC 52), partir una fila de
/// la vista o disfrazar su texto (`U+202E`).
fn es_caracter_peligroso(caracter: char) -> bool {
    caracter.is_control()
        || matches!(
            caracter,
            '\u{061C}'            // marca de letra árabe
            | '\u{180E}'          // separador de vocales mongol
            | '\u{200B}'..='\u{200F}' // ancho cero, ZWNJ, ZWJ y marcas LRM y RLM
            | '\u{2028}'..='\u{202E}' // separadores de línea y de párrafo, bidi
            | '\u{2060}'..='\u{206F}' // unión de palabras, operadores y bidi obsoletos
            | '\u{FEFF}'          // orden de bytes / ancho cero sin salto
            | '\u{FFF9}'..='\u{FFFB}' // anotaciones interlineales
            | '\u{E0000}'..='\u{E007F}' // etiquetas
        )
}

/// Valida la nota de un agente: hasta 200 caracteres y sin caracteres de
/// control ni marcas invisibles o de dirección del texto (§7.14).
pub fn validar_nota(nota: &str) -> Result<()> {
    if nota.chars().count() > NOTA_MAX_CARACTERES {
        bail!("la nota del agente admite hasta {NOTA_MAX_CARACTERES} caracteres");
    }
    if nota.chars().any(es_caracter_peligroso) {
        bail!(
            "la nota del agente no admite caracteres de control, saltos de línea ni marcas \
             invisibles o de cambio de dirección del texto"
        );
    }
    Ok(())
}

/// La nota de una fila leída: recortada a su tope y con cada carácter peligroso
/// sustituido por U+FFFD. Una nota rara no es motivo para dejar sin ficha a un
/// agente (la escribió otro proceso y solo decora), pero tampoco llega tal cual
/// a la pantalla.
fn limpiar_nota(nota: &str) -> String {
    nota.chars()
        .take(NOTA_MAX_CARACTERES)
        .map(|caracter| {
            if es_caracter_peligroso(caracter) {
                '\u{FFFD}'
            } else {
                caracter
            }
        })
        .collect()
}

fn validar_duracion(duracion_horas: u32) -> Result<()> {
    if !(DURACION_MIN_HORAS..=DURACION_MAX_HORAS).contains(&duracion_horas) {
        bail!("la duración de un permiso va de {DURACION_MIN_HORAS} a {DURACION_MAX_HORAS} horas");
    }
    Ok(())
}

/// `ahora` más una duración en horas, en el formato de las fechas guardadas.
fn sumar_horas(ahora: &DateTime<FixedOffset>, duracion_horas: u32) -> Result<String> {
    let desplazamiento = TimeDelta::try_hours(i64::from(duracion_horas))
        .ok_or_else(|| anyhow!("la duración del permiso no es válida"))?;
    let caduca = ahora
        .checked_add_signed(desplazamiento)
        .ok_or_else(|| anyhow!("la fecha de caducidad queda fuera de rango"))?;
    Ok(formatear_fecha(&caduca))
}

/// Normaliza y valida los destinos de un permiso: etiquetas recortadas y en
/// minúsculas (como `etiquetas::normalizar`), sin repetidos y al menos uno.
/// `sin-agentes` no vale como destino: esa etiqueta saca a los hosts de todo
/// permiso, así que nunca cubriría un host visible.
fn normalizar_destinos(destinos: &[DestinoPermiso]) -> Result<Vec<DestinoPermiso>> {
    let mut normalizados: Vec<DestinoPermiso> = Vec::with_capacity(destinos.len());
    for destino in destinos {
        let destino = match destino {
            DestinoPermiso::Etiqueta(etiqueta) => {
                let etiqueta = etiqueta.trim().to_lowercase();
                if etiqueta.is_empty() {
                    bail!("una etiqueta de destino no puede estar vacía");
                }
                if etiqueta.chars().count() > ETIQUETA_MAX_CARACTERES {
                    bail!(
                        "una etiqueta de destino admite hasta {ETIQUETA_MAX_CARACTERES} caracteres"
                    );
                }
                if etiqueta == ETIQUETA_SIN_AGENTES {
                    bail!(
                        "la etiqueta «{ETIQUETA_SIN_AGENTES}» no puede ser un destino: esa \
                         etiqueta saca a los hosts de todo permiso"
                    );
                }
                DestinoPermiso::Etiqueta(etiqueta)
            }
            otro => otro.clone(),
        };
        if !normalizados.contains(&destino) {
            normalizados.push(destino);
        }
    }
    if normalizados.is_empty() {
        bail!("un permiso necesita al menos un destino (host, grupo o etiqueta)");
    }
    Ok(normalizados)
}

// --------------------------------------------------------------------- fichas

const SELECCION_AGENTE: &str = "SELECT id, nombre, nota, clave_hash, clave_prefijo, \
                                clave_cambiada_en, creado_en, retirado_en FROM AGENTES";

type FilaAgente = std::result::Result<Agente, Ilegible>;

fn mapear_agente(fila: &Row<'_>) -> rusqlite::Result<FilaAgente> {
    let id: i64 = fila.get(0)?;
    tolerar(id, leer_agente(fila, id))
}

fn leer_agente(fila: &Row<'_>, id: i64) -> rusqlite::Result<FilaAgente> {
    let nombre: String = fila.get(1)?;
    let nota: String = fila.get(2)?;
    let clave_hash: String = fila.get(3)?;
    let clave_prefijo: String = fila.get(4)?;
    let clave_cambiada_en: String = fila.get(5)?;
    let creado_en: String = fila.get(6)?;
    let retirado_en: Option<String> = fila.get(7)?;

    if validar_nombre(&nombre).is_err() {
        return fila_ilegible(id, "el nombre no es válido");
    }
    if !es_huella_valida(&clave_hash) || !es_prefijo_valido(&clave_prefijo) {
        return fila_ilegible(id, "no tiene la huella o el prefijo de la clave");
    }
    if clave_cambiada_en.trim().is_empty() || creado_en.trim().is_empty() {
        return fila_ilegible(id, "tiene una fecha vacía");
    }
    if retirado_en
        .as_deref()
        .is_some_and(|fecha| fecha.trim().is_empty())
    {
        return fila_ilegible(id, "tiene la fecha de retirada vacía");
    }
    Ok(Ok(Agente {
        id,
        nombre,
        // Una nota demasiado larga o con caracteres peligrosos (la base tocada
        // a mano) se corrige: no es motivo para dejar sin ficha a un agente.
        nota: limpiar_nota(&nota),
        clave_hash,
        clave_prefijo,
        clave_cambiada_en,
        creado_en,
        retirado_en,
    }))
}

/// Lee fichas de una consulta, saltando (con un aviso) las ilegibles. Un error
/// real de SQLite sí se propaga.
fn consultar_agentes(
    conexion: &Connection,
    resto: &str,
    parametros: &[&dyn rusqlite::ToSql],
) -> Result<Vec<Agente>> {
    let mut sentencia = conexion.prepare(&format!("{SELECCION_AGENTE} {resto}"))?;
    let filas = sentencia.query_map(parametros, mapear_agente)?;
    let mut agentes = Vec::new();
    let mut ilegibles = Vec::new();
    for fila in filas {
        match fila? {
            Ok(agente) => agentes.push(agente),
            Err(ilegible) => ilegibles.push(ilegible),
        }
    }
    let legibles: Vec<i64> = agentes.iter().map(|agente| agente.id).collect();
    avisar_ilegibles(conexion, "AGENTES", &legibles, ilegibles);
    Ok(agentes)
}

fn conflicto_nombre(nombre: &str, error: rusqlite::Error) -> anyhow::Error {
    if crate::almacen::es_conflicto_unico(&error) {
        anyhow!("ya existe un agente con el nombre «{nombre}»")
    } else {
        anyhow::Error::new(error)
    }
}

/// La huella de una clave no puede ser ya de **otra** ficha (retirada o no):
/// `AGENTES.clave_hash` no es `UNIQUE` en el esquema (no se añade migración) y la
/// puerta busca la ficha por huella, así que dos fichas con la misma confundirían
/// sus identidades (y si una está retirada, la activa se quedaría con
/// `agente_retirado`). `propia` es la ficha que cambia su clave: su huella
/// actual no cuenta. El error no lleva la huella.
fn exigir_huella_libre(conexion: &Connection, clave_hash: &str, propia: Option<i64>) -> Result<()> {
    let de_otra: Option<i64> = conexion
        .query_row(
            "SELECT id FROM AGENTES WHERE clave_hash = ?1 AND id <> ?2 LIMIT 1",
            params![clave_hash, propia.unwrap_or(-1)],
            |fila| fila.get(0),
        )
        .optional()?;
    if de_otra.is_some() {
        bail!(
            "esa clave ya es de otra ficha de agente: genera una clave nueva (una clave no se \
             comparte entre fichas)"
        );
    }
    Ok(())
}

/// Crea una ficha de agente y devuelve su id. El nombre es único y el de una
/// ficha retirada no se reutiliza. `clave_hash` (SHA-256, 64 hexadecimales en
/// minúscula) y `clave_prefijo` (12 caracteres que empiezan por `magi_ag_`) los
/// calcula quien genera la clave: aquí nunca llega la clave, y lo que no tiene
/// esa forma se rechaza, igual que una huella que ya es de otra ficha.
pub fn crear_agente(
    conexion: &Connection,
    nombre: &str,
    nota: &str,
    clave_hash: &str,
    clave_prefijo: &str,
    ahora: &str,
) -> Result<i64> {
    validar_nombre(nombre)?;
    let nota = nota.trim();
    validar_nota(nota)?;
    validar_clave(clave_hash, clave_prefijo)?;
    let ahora = formatear_fecha(&exigir_ahora(ahora)?);

    let transaccion = transaccion(conexion)?;
    let existente: Option<Option<String>> = transaccion
        .query_row(
            "SELECT retirado_en FROM AGENTES WHERE nombre = ?1",
            params![nombre],
            |fila| fila.get(0),
        )
        .optional()?;
    match existente {
        Some(None) => bail!("ya existe un agente con el nombre «{nombre}»"),
        Some(Some(_)) => bail!(
            "el nombre «{nombre}» es de una ficha de agente retirada y no se reutiliza: \
             elige otro"
        ),
        None => {}
    }
    exigir_huella_libre(&transaccion, clave_hash, None)?;
    transaccion
        .execute(
            "INSERT INTO AGENTES (nombre, nota, clave_hash, clave_prefijo, clave_cambiada_en, \
             creado_en, retirado_en) VALUES (?1, ?2, ?3, ?4, ?5, ?5, NULL)",
            params![nombre, nota, clave_hash, clave_prefijo, ahora],
        )
        .map_err(|error| conflicto_nombre(nombre, error))?;
    let id = transaccion.last_insert_rowid();
    transaccion.commit()?;
    Ok(id)
}

/// Todas las fichas, retiradas incluidas, por id. Las filas ilegibles se saltan
/// con un aviso en el log.
pub fn listar_agentes(conexion: &Connection) -> Result<Vec<Agente>> {
    consultar_agentes(conexion, "ORDER BY id", &[])
}

/// Una ficha por su id. `None` si no existe o no se puede leer.
pub fn obtener_agente(conexion: &Connection, id: i64) -> Result<Option<Agente>> {
    Ok(consultar_agentes(conexion, "WHERE id = ?1", &[&id])?
        .into_iter()
        .next())
}

/// Una ficha por su nombre exacto. `None` si no existe o no se puede leer.
pub fn agente_por_nombre(conexion: &Connection, nombre: &str) -> Result<Option<Agente>> {
    Ok(
        consultar_agentes(conexion, "WHERE nombre = ?1", &[&nombre])?
            .into_iter()
            .next(),
    )
}

/// Sustituye la huella y el prefijo de la clave de una ficha (la clave
/// anterior deja de valer desde la siguiente petición). `false` si la ficha
/// está retirada o no existe: nunca se cambia la clave de una retirada. La
/// huella y el prefijo se validan como al crear la ficha, y la huella no puede
/// ser ya de otra ficha (error claro, sin imprimirla).
pub fn cambiar_clave(
    conexion: &Connection,
    id: i64,
    clave_hash: &str,
    clave_prefijo: &str,
    ahora: &str,
) -> Result<bool> {
    validar_clave(clave_hash, clave_prefijo)?;
    let ahora = formatear_fecha(&exigir_ahora(ahora)?);
    // La comprobación y el cambio, juntos.
    let transaccion = transaccion(conexion)?;
    let activa: Option<i64> = transaccion
        .query_row(
            "SELECT id FROM AGENTES WHERE id = ?1 AND retirado_en IS NULL",
            params![id],
            |fila| fila.get(0),
        )
        .optional()?;
    if activa.is_none() {
        return Ok(false);
    }
    exigir_huella_libre(&transaccion, clave_hash, Some(id))?;
    let cambiadas = transaccion.execute(
        "UPDATE AGENTES SET clave_hash = ?1, clave_prefijo = ?2, clave_cambiada_en = ?3 \
         WHERE id = ?4 AND retirado_en IS NULL",
        params![clave_hash, clave_prefijo, ahora, id],
    )?;
    transaccion.commit()?;
    Ok(cambiadas > 0)
}

/// Retira una ficha (baja lógica). Es final: no se reactiva ni se borra, y su
/// nombre no se reutiliza. Retira también, en la misma transacción, todos sus
/// permisos vigentes (`retirado_por = usuario`, `retirado_en = ahora`): sin
/// ficha no hay permisos colgando que sigan contando. Los caducados y los que
/// ya estaban retirados no se tocan. `false` si ya estaba retirada o no existe.
pub fn retirar_agente(conexion: &Connection, id: i64, ahora: &str) -> Result<bool> {
    let ahora_fecha = exigir_ahora(ahora)?;
    let ahora = formatear_fecha(&ahora_fecha);
    let transaccion = transaccion(conexion)?;
    let cambiadas = transaccion.execute(
        "UPDATE AGENTES SET retirado_en = ?1 WHERE id = ?2 AND retirado_en IS NULL",
        params![ahora, id],
    )?;
    if cambiadas == 0 {
        return Ok(false);
    }
    retirar_vigentes(
        &transaccion,
        Some(id),
        &ahora_fecha,
        &ahora,
        RETIRADO_POR_USUARIO,
    )?;
    transaccion.commit()?;
    Ok(true)
}

// ------------------------------------------------------------------- permisos

const SELECCION_PERMISO: &str = "SELECT id, agente_id, nivel, sensibles, creado_en, caduca_en, \
                                 renovado_en, retirado_en, retirado_por FROM PERMISOS_AGENTE";

type FilaPermiso = std::result::Result<PermisoAgente, Ilegible>;

fn mapear_permiso(fila: &Row<'_>) -> rusqlite::Result<FilaPermiso> {
    let id: i64 = fila.get(0)?;
    tolerar(id, leer_permiso(fila, id))
}

fn leer_permiso(fila: &Row<'_>, id: i64) -> rusqlite::Result<FilaPermiso> {
    let agente_id: i64 = fila.get(1)?;
    let nivel: String = fila.get(2)?;
    let sensibles: i64 = fila.get(3)?;
    let creado_en: String = fila.get(4)?;
    let caduca_en: String = fila.get(5)?;
    let renovado_en: Option<String> = fila.get(6)?;
    let retirado_en: Option<String> = fila.get(7)?;
    let retirado_por: Option<String> = fila.get(8)?;

    let Some(nivel) = NivelAgente::desde_texto(&nivel) else {
        return fila_ilegible(id, "el nivel es desconocido");
    };
    // Solo 0 y 1: cualquier otro valor no se interpreta como un «sí».
    let sensibles = match sensibles {
        0 => false,
        1 => true,
        _ => return fila_ilegible(id, "el valor de «sensibles» no es válido"),
    };
    if creado_en.trim().is_empty() || caduca_en.trim().is_empty() {
        return fila_ilegible(id, "tiene una fecha vacía");
    }
    if parsear_fecha(&caduca_en).is_none() {
        return fila_ilegible(id, "la fecha de caducidad no es válida");
    }
    let vacia = |fecha: &Option<String>| fecha.as_deref().is_some_and(|f| f.trim().is_empty());
    if vacia(&renovado_en) || vacia(&retirado_en) {
        return fila_ilegible(id, "tiene una fecha vacía");
    }
    Ok(Ok(PermisoAgente {
        id,
        agente_id,
        nivel,
        sensibles,
        creado_en,
        caduca_en,
        renovado_en,
        retirado_en,
        retirado_por,
        destinos: Vec::new(),
    }))
}

/// Un destino leído de una fila: uno de los tres, o por qué no se entiende.
fn leer_destino(fila: &Row<'_>) -> rusqlite::Result<std::result::Result<DestinoPermiso, Ilegible>> {
    let id: i64 = fila.get(0)?;
    tolerar(id, leer_destino_columnas(fila, id))
}

fn leer_destino_columnas(
    fila: &Row<'_>,
    id: i64,
) -> rusqlite::Result<std::result::Result<DestinoPermiso, Ilegible>> {
    let host_id: Option<i64> = fila.get(1)?;
    let grupo_id: Option<i64> = fila.get(2)?;
    let etiqueta: Option<String> = fila.get(3)?;
    match (host_id, grupo_id, etiqueta) {
        (Some(host), None, None) => Ok(Ok(DestinoPermiso::Host(host))),
        (None, Some(grupo), None) => Ok(Ok(DestinoPermiso::Grupo(grupo))),
        (None, None, Some(etiqueta)) => {
            let etiqueta = etiqueta.trim().to_lowercase();
            if etiqueta.is_empty() {
                fila_ilegible(id, "la etiqueta del destino está vacía")
            } else {
                Ok(Ok(DestinoPermiso::Etiqueta(etiqueta)))
            }
        }
        (None, None, None) => fila_ilegible(id, "el destino está vacío"),
        _ => fila_ilegible(id, "el destino tiene más de un campo rellenado"),
    }
}

/// Rellena los destinos de unos permisos, en el orden en que se guardaron,
/// saltando (con un aviso) los que no se entienden y sin repetir los que dicen
/// lo mismo. Una sola sentencia preparada para todos, que busca por el índice de
/// `permiso_id`, y un solo aviso por lectura.
fn cargar_destinos(conexion: &Connection, permisos: &mut [PermisoAgente]) -> Result<()> {
    if permisos.is_empty() {
        return Ok(());
    }
    let mut sentencia = conexion.prepare_cached(
        "SELECT id, host_id, grupo_id, etiqueta FROM PERMISO_DESTINOS \
         WHERE permiso_id = ?1 ORDER BY id",
    )?;
    let mut legibles = Vec::new();
    let mut ilegibles = Vec::new();
    for permiso in permisos.iter_mut() {
        let filas = sentencia.query_map(params![permiso.id], |fila| {
            let id: i64 = fila.get(0)?;
            Ok((id, leer_destino(fila)?))
        })?;
        for fila in filas {
            let (id, destino) = fila?;
            match destino {
                Ok(destino) => {
                    legibles.push(id);
                    if !permiso.destinos.contains(&destino) {
                        permiso.destinos.push(destino);
                    }
                }
                Err(ilegible) => ilegibles.push(ilegible),
            }
        }
    }
    drop(sentencia);
    avisar_ilegibles(conexion, "PERMISO_DESTINOS", &legibles, ilegibles);
    Ok(())
}

/// Lee permisos de una consulta, saltando (con un aviso) los ilegibles, y se
/// queda con los que cumplen `conservar` antes de cargar sus destinos: así los
/// destinos de los que no interesan (los caducados, que pueden ser miles) no se
/// leen. Un error real de SQLite sí se propaga.
fn consultar_permisos(
    conexion: &Connection,
    resto: &str,
    parametros: &[&dyn rusqlite::ToSql],
    conservar: impl Fn(&PermisoAgente) -> bool,
) -> Result<Vec<PermisoAgente>> {
    let mut sentencia = conexion.prepare(&format!("{SELECCION_PERMISO} {resto}"))?;
    let filas = sentencia.query_map(parametros, mapear_permiso)?;
    let mut permisos = Vec::new();
    let mut ilegibles = Vec::new();
    for fila in filas {
        match fila? {
            Ok(permiso) => permisos.push(permiso),
            Err(ilegible) => ilegibles.push(ilegible),
        }
    }
    let legibles: Vec<i64> = permisos.iter().map(|permiso| permiso.id).collect();
    avisar_ilegibles(conexion, "PERMISOS_AGENTE", &legibles, ilegibles);
    permisos.retain(|permiso| conservar(permiso));
    cargar_destinos(conexion, &mut permisos)?;
    Ok(permisos)
}

/// a 168 horas desde `ahora`) y si puede leer ficheros sensibles. Exige una
/// ficha activa, al menos un destino y que los hosts (de tipo `ssh`: los
/// escritorios remotos no tienen agente) y los grupos existan; las etiquetas se
/// guardan recortadas y en minúsculas, sin repetir, y `sin-agentes` no vale.
/// Todo va en una transacción, la comprobación de la ficha incluida: o se guarda
/// el permiso con todos sus destinos, o nada, y un permiso nunca nace en una
/// ficha que se retira a la vez.
pub fn dar_permiso(
    conexion: &Connection,
    agente_id: i64,
    nivel: NivelAgente,
    sensibles: bool,
    destinos: &[DestinoPermiso],
    duracion_horas: u32,
    ahora: &str,
) -> Result<i64> {
    validar_duracion(duracion_horas)?;
    let ahora = exigir_ahora(ahora)?;
    let caduca_en = sumar_horas(&ahora, duracion_horas)?;
    let ahora = formatear_fecha(&ahora);
    let destinos = normalizar_destinos(destinos)?;

    let transaccion = transaccion(conexion)?;
    let ficha: Option<Option<String>> = transaccion
        .query_row(
            "SELECT retirado_en FROM AGENTES WHERE id = ?1",
            params![agente_id],
            |fila| fila.get(0),
        )
        .optional()?;
    match ficha {
        None => bail!("ese agente ya no existe"),
        Some(Some(_)) => bail!("la ficha del agente está retirada: no se le pueden dar permisos"),
        Some(None) => {}
    }
    for destino in &destinos {
        match destino {
            DestinoPermiso::Host(id) => {
                let tipo: Option<String> = transaccion
                    .query_row(
                        "SELECT tipo FROM HOSTS WHERE id = ?1",
                        params![id],
                        |fila| fila.get(0),
                    )
                    .optional()?;
                match tipo {
                    None => bail!("ese host ya no existe"),
                    Some(tipo) if TipoHost::desde_texto(&tipo) != Some(TipoHost::Ssh) => bail!(
                        "ese host no es un host ssh: un permiso de agente solo cubre hosts ssh, \
                         no escritorios remotos"
                    ),
                    Some(_) => {}
                }
            }
            DestinoPermiso::Grupo(id) if !existe(&transaccion, "GRUPOS", *id)? => {
                bail!("ese grupo ya no existe")
            }
            _ => {}
        }
    }
    transaccion.execute(
        "INSERT INTO PERMISOS_AGENTE (agente_id, nivel, sensibles, creado_en, caduca_en, \
         renovado_en, retirado_en, retirado_por) VALUES (?1, ?2, ?3, ?4, ?5, NULL, NULL, NULL)",
        params![
            agente_id,
            nivel.como_texto(),
            i64::from(sensibles),
            ahora,
            caduca_en
        ],
    )?;
    let permiso_id = transaccion.last_insert_rowid();
    for destino in &destinos {
        match destino {
            DestinoPermiso::Host(id) => transaccion.execute(
                "INSERT INTO PERMISO_DESTINOS (permiso_id, host_id, grupo_id, etiqueta) \
                 VALUES (?1, ?2, NULL, NULL)",
                params![permiso_id, id],
            )?,
            DestinoPermiso::Grupo(id) => transaccion.execute(
                "INSERT INTO PERMISO_DESTINOS (permiso_id, host_id, grupo_id, etiqueta) \
                 VALUES (?1, NULL, ?2, NULL)",
                params![permiso_id, id],
            )?,
            DestinoPermiso::Etiqueta(etiqueta) => transaccion.execute(
                "INSERT INTO PERMISO_DESTINOS (permiso_id, host_id, grupo_id, etiqueta) \
                 VALUES (?1, NULL, NULL, ?2)",
                params![permiso_id, etiqueta],
            )?,
        };
    }
    transaccion.commit()?;
    Ok(permiso_id)
}

/// Renueva un permiso: `caduca_en` pasa a ser `ahora` más la duración (de 1 a
/// 168 horas) y `renovado_en`, `ahora`. Un permiso caducado sí se puede
/// renovar. `false` si está retirado, si su ficha de agente está retirada o si
/// no existe: un retirado no vuelve (se da otro permiso).
pub fn renovar_permiso(
    conexion: &Connection,
    permiso_id: i64,
    duracion_horas: u32,
    ahora: &str,
) -> Result<bool> {
    validar_duracion(duracion_horas)?;
    let ahora = exigir_ahora(ahora)?;
    let caduca_en = sumar_horas(&ahora, duracion_horas)?;
    let ahora = formatear_fecha(&ahora);
    let cambiadas = conexion.execute(
        "UPDATE PERMISOS_AGENTE SET caduca_en = ?1, renovado_en = ?2 \
         WHERE id = ?3 AND retirado_en IS NULL \
           AND agente_id IN (SELECT id FROM AGENTES WHERE retirado_en IS NULL)",
        params![caduca_en, ahora, permiso_id],
    )?;
    Ok(cambiadas > 0)
}

/// Retira un permiso (es final). `por` es `usuario` (con `x`) o `corte` (con `X`
/// o `magi agentes cortar`); cualquier otro valor es un error. `false` si ya
/// estaba retirado o no existe.
pub fn retirar_permiso(
    conexion: &Connection,
    permiso_id: i64,
    por: &str,
    ahora: &str,
) -> Result<bool> {
    if por != RETIRADO_POR_USUARIO && por != RETIRADO_POR_CORTE {
        bail!("un permiso solo lo retira «{RETIRADO_POR_USUARIO}» o un «{RETIRADO_POR_CORTE}»");
    }
    let ahora = formatear_fecha(&exigir_ahora(ahora)?);
    let cambiadas = conexion.execute(
        "UPDATE PERMISOS_AGENTE SET retirado_en = ?1, retirado_por = ?2 \
         WHERE id = ?3 AND retirado_en IS NULL",
        params![ahora, por, permiso_id],
    )?;
    Ok(cambiadas > 0)
}

/// Retira, dentro de la transacción de quien llama, los permisos vigentes en
/// `ahora_fecha` (sin retirar y sin caducar) de un agente o de todos, con el
/// `por` dado, y devuelve cuántos. Los caducados no se tocan: ya no autorizan
/// nada. Lo que no se puede leer (una caducidad que no es texto o fecha) no
/// cuenta como vigente. Un permiso con un nivel que no se entiende sí se retira
/// si su caducidad es válida: retirar siempre es del lado seguro.
fn retirar_vigentes(
    conexion: &Connection,
    agente_id: Option<i64>,
    ahora_fecha: &DateTime<FixedOffset>,
    ahora: &str,
    por: &str,
) -> Result<usize> {
    let candidatos: Vec<(i64, Option<String>)> = {
        let mut sentencia = match agente_id {
            Some(_) => conexion.prepare(
                "SELECT id, caduca_en FROM PERMISOS_AGENTE \
                 WHERE retirado_en IS NULL AND agente_id = ?1 ORDER BY id",
            )?,
            None => conexion.prepare(
                "SELECT id, caduca_en FROM PERMISOS_AGENTE WHERE retirado_en IS NULL ORDER BY id",
            )?,
        };
        let leer = |fila: &Row<'_>| -> rusqlite::Result<(i64, Option<String>)> {
            // Una caducidad con otro tipo no se entiende: no cuenta como vigente.
            Ok((fila.get::<_, i64>(0)?, fila.get::<_, String>(1).ok()))
        };
        let filas = match agente_id {
            Some(agente_id) => sentencia.query_map(params![agente_id], leer)?,
            None => sentencia.query_map([], leer)?,
        };
        filas.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut retirados = 0;
    for (id, caduca_en) in candidatos {
        let vigente = caduca_en
            .as_deref()
            .and_then(parsear_fecha)
            .is_some_and(|caduca| caduca > *ahora_fecha);
        if !vigente {
            continue;
        }
        retirados += conexion.execute(
            "UPDATE PERMISOS_AGENTE SET retirado_en = ?1, retirado_por = ?2 \
             WHERE id = ?3 AND retirado_en IS NULL",
            params![ahora, por, id],
        )?;
    }
    Ok(retirados)
}

/// Retira todos los permisos vigentes en `ahora` (sin retirar y sin caducar)
/// con `retirado_por = corte` y devuelve cuántos. Los caducados no se tocan:
/// ya no autorizan nada. Es la mitad de `X` y de `magi agentes cortar`.
pub fn cortar_permisos(conexion: &Connection, ahora: &str) -> Result<usize> {
    let ahora_fecha = exigir_ahora(ahora)?;
    let ahora = formatear_fecha(&ahora_fecha);
    let transaccion = transaccion(conexion)?;
    let retirados = retirar_vigentes(&transaccion, None, &ahora_fecha, &ahora, RETIRADO_POR_CORTE)?;
    transaccion.commit()?;
    Ok(retirados)
}

/// Todos los permisos de un agente, con sus destinos, por id: vigentes,
/// caducados y retirados. Los ilegibles se saltan con un aviso.
pub fn listar_permisos(conexion: &Connection, agente_id: i64) -> Result<Vec<PermisoAgente>> {
    consultar_permisos(
        conexion,
        "WHERE agente_id = ?1 ORDER BY id",
        &[&agente_id],
        |_| true,
    )
}

/// Un permiso por su id. `None` si no existe o no se puede leer.
pub fn obtener_permiso(conexion: &Connection, permiso_id: i64) -> Result<Option<PermisoAgente>> {
    Ok(
        consultar_permisos(conexion, "WHERE id = ?1", &[&permiso_id], |_| true)?
            .into_iter()
            .next(),
    )
}

/// Los permisos de un agente que autorizan algo en `ahora`: sin retirar y con
/// `caduca_en` posterior a `ahora`, comparados como instantes. Solo carga los
/// destinos de esos: los caducados, que pueden ser muchos, no se leen más allá
/// de su fila.
pub fn permisos_vigentes(
    conexion: &Connection,
    agente_id: i64,
    ahora: &str,
) -> Result<Vec<PermisoAgente>> {
    exigir_ahora(ahora)?;
    consultar_permisos(
        conexion,
        "WHERE agente_id = ?1 AND retirado_en IS NULL ORDER BY id",
        &[&agente_id],
        |permiso| permiso.vigente(ahora),
    )
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_nombre_valido_es_minusculas_cifras_y_guiones() {
        for bueno in [
            "a",
            "claude",
            "0",
            "agente-1",
            "a-",
            "a--b",
            &"a".repeat(32),
        ] {
            assert!(validar_nombre(bueno).is_ok(), "{bueno}");
        }
    }

    #[test]
    fn el_nombre_invalido_se_rechaza_sin_panico() {
        let largo = "a".repeat(33);
        for malo in [
            "",
            "-a",
            "A",
            "Claude",
            "con espacio",
            "con_guion_bajo",
            "a.b",
            "ñu",
            "añ",
            "a\n",
            "a\0",
            "日本",
            "🙂",
            largo.as_str(),
            "a\u{200b}",
        ] {
            assert!(validar_nombre(malo).is_err(), "{malo:?}");
        }
    }

    #[test]
    fn la_nota_admite_hasta_200_caracteres_no_bytes() {
        assert!(validar_nota("").is_ok());
        assert!(validar_nota(&"ñ".repeat(200)).is_ok());
        assert!(validar_nota(&"🙂".repeat(200)).is_ok());
        assert!(validar_nota(&"a".repeat(201)).is_err());
        assert!(validar_nota(&"ñ".repeat(201)).is_err());
    }

    #[test]
    fn la_nota_rechaza_controles_y_marcas_invisibles_pero_no_texto_corriente() {
        for mala in [
            "\x1b[2J",
            "\x1b]52;c;SGVsbG8=\x07",
            "a\nb",
            "a\rb",
            "a\tb",
            "a\0b",
            "a\u{7f}b",
            "a\u{85}b",
            "a\u{9b}b",
            "a\u{202e}b",
            "a\u{2066}b",
            "a\u{2069}b",
            "a\u{2028}b",
            "a\u{2029}b",
            "a\u{200b}b",
            "a\u{200f}b",
            "a\u{2060}b",
            "a\u{feff}b",
            "a\u{e0041}b",
            "a\u{e007f}b",
        ] {
            assert!(validar_nota(mala).is_err(), "{mala:?}");
            assert!(limpiar_nota(mala)
                .chars()
                .all(|c| !es_caracter_peligroso(c)));
        }
        for buena in ["", "Niño — «prueba» (1/2) 🙂", "日本語", "a b  c"] {
            assert!(validar_nota(buena).is_ok(), "{buena:?}");
            assert_eq!(limpiar_nota(buena), buena);
        }
        // Lo leído se corrige sin cambiar de largo ni pasar del tope.
        assert_eq!(limpiar_nota("a\x1bb"), "a\u{fffd}b");
        assert_eq!(
            limpiar_nota(&"x".repeat(NOTA_MAX_CARACTERES + 50))
                .chars()
                .count(),
            NOTA_MAX_CARACTERES
        );
    }

    #[test]
    fn sin_agentes_no_vale_como_destino_ni_con_otras_mayusculas() {
        for etiqueta in ["sin-agentes", " SIN-Agentes ", "Sin-Agentes\t"] {
            let error =
                normalizar_destinos(&[DestinoPermiso::Etiqueta(etiqueta.to_string())]).unwrap_err();
            assert!(
                error
                    .to_string()
                    .contains("saca a los hosts de todo permiso"),
                "{etiqueta:?}: {error}"
            );
        }
        assert!(normalizar_destinos(&[DestinoPermiso::Etiqueta("sin-agente".to_string())]).is_ok());
        let tope = "x".repeat(ETIQUETA_MAX_CARACTERES);
        assert!(normalizar_destinos(&[DestinoPermiso::Etiqueta(tope)]).is_ok());
    }

    #[test]
    fn el_debug_de_una_ficha_no_lleva_la_huella() {
        let ficha = Agente {
            id: 1,
            nombre: "claude".to_string(),
            nota: String::new(),
            clave_hash: "f".repeat(64),
            clave_prefijo: "magi_ag_AbCd".to_string(),
            clave_cambiada_en: "2026-12-05T10:00:00+01:00".to_string(),
            creado_en: "2026-12-05T10:00:00+01:00".to_string(),
            retirado_en: None,
        };
        let texto = format!("{ficha:?}");
        assert!(!texto.contains(&ficha.clave_hash), "{texto}");
        assert!(!texto.contains("clave_hash"), "{texto}");
        assert!(texto.contains("magi_ag_AbCd"), "{texto}");
    }

    #[test]
    fn los_niveles_van_y_vienen_del_texto_y_se_ordenan() {
        for (nivel, texto, rango) in [
            (NivelAgente::Mirar, "mirar", 1),
            (NivelAgente::Operar, "operar", 2),
            (NivelAgente::Shell, "shell", 3),
        ] {
            assert_eq!(nivel.como_texto(), texto);
            assert_eq!(NivelAgente::desde_texto(texto), Some(nivel));
            assert_eq!(nivel.rango(), rango);
        }
        assert!(NivelAgente::Mirar < NivelAgente::Operar);
        assert!(NivelAgente::Operar < NivelAgente::Shell);
        for malo in ["", "Mirar", "MIRAR", " mirar", "mirar ", "root", "admin"] {
            assert_eq!(NivelAgente::desde_texto(malo), None, "{malo:?}");
        }
    }

    #[test]
    fn sumar_horas_conserva_el_desfase_y_el_formato() {
        let ahora = exigir_ahora("2026-12-05T10:00:00+01:00").unwrap();
        assert_eq!(sumar_horas(&ahora, 8).unwrap(), "2026-12-05T18:00:00+01:00");
        assert_eq!(
            sumar_horas(&ahora, 168).unwrap(),
            "2026-12-12T10:00:00+01:00"
        );
        let en_utc = exigir_ahora("2026-12-05T23:30:00Z").unwrap();
        assert_eq!(
            sumar_horas(&en_utc, 1).unwrap(),
            "2026-12-06T00:30:00+00:00"
        );
    }

    #[test]
    fn las_fechas_se_comparan_como_instantes_no_como_cadenas() {
        let permiso = |caduca_en: &str| PermisoAgente {
            id: 1,
            agente_id: 1,
            nivel: NivelAgente::Mirar,
            sensibles: false,
            creado_en: "2026-10-25T00:00:00+02:00".to_string(),
            caduca_en: caduca_en.to_string(),
            renovado_en: None,
            retirado_en: None,
            retirado_por: None,
            destinos: Vec::new(),
        };
        // Cambio de hora: 02:30+02:00 (00:30 UTC) es anterior a 02:10+01:00
        // (01:10 UTC) aunque como texto «02:30» sea mayor que «02:10».
        assert!(permiso("2026-10-25T02:10:00+01:00").vigente("2026-10-25T02:30:00+02:00"));
        assert!(!permiso("2026-10-25T02:30:00+02:00").vigente("2026-10-25T02:10:00+01:00"));
        // El instante exacto de la caducidad ya no autoriza.
        assert!(!permiso("2026-12-05T10:00:00+01:00").vigente("2026-12-05T09:00:00Z"));
        assert!(permiso("2026-12-05T10:00:00+01:00").vigente("2026-12-05T08:59:59Z"));
        // Lo que no se entiende no autoriza.
        assert!(!permiso("mañana").vigente("2026-12-05T10:00:00+01:00"));
        assert!(!permiso("2026-12-05T10:00:00+01:00").vigente("ahora"));
    }

    #[test]
    fn los_destinos_se_normalizan_y_no_se_repiten() {
        let destinos = normalizar_destinos(&[
            DestinoPermiso::Etiqueta("  Prod ".to_string()),
            DestinoPermiso::Etiqueta("prod".to_string()),
            DestinoPermiso::Host(3),
            DestinoPermiso::Host(3),
            DestinoPermiso::Grupo(3),
        ])
        .unwrap();
        assert_eq!(
            destinos,
            vec![
                DestinoPermiso::Etiqueta("prod".to_string()),
                DestinoPermiso::Host(3),
                DestinoPermiso::Grupo(3),
            ]
        );
        assert!(normalizar_destinos(&[]).is_err());
        assert!(normalizar_destinos(&[DestinoPermiso::Etiqueta("   ".to_string())]).is_err());
        let enorme = "x".repeat(ETIQUETA_MAX_CARACTERES + 1);
        assert!(normalizar_destinos(&[DestinoPermiso::Etiqueta(enorme)]).is_err());
    }
}
