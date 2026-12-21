//! `CLAVES_MOVIL` (Fase 26, migración 15): las claves SSH del móvil.
//!
//! La parte privada vive solo en el Android Keystore; aquí van el alias, el
//! nombre, el tipo, la pública y la huella. Es propia del equipo: no viaja.
//! En el escritorio la tabla existe vacía. Las enumeraciones se validan en
//! código, nunca con `CHECK` en SQLite.

use anyhow::{anyhow, Result};
use rusqlite::{params, Connection, OptionalExtension};

/// Tipos que entiende el Keystore del móvil.
pub const TIPO_ED25519: &str = "ed25519";
pub const TIPO_ECDSA_P256: &str = "ecdsa-p256";
pub const TIPO_ECDSA_P384: &str = "ecdsa-p384";
pub const TIPO_ECDSA_P521: &str = "ecdsa-p521";
pub const TIPO_RSA: &str = "rsa";
pub const TIPOS: [&str; 5] = [
    TIPO_ED25519,
    TIPO_ECDSA_P256,
    TIPO_ECDSA_P384,
    TIPO_ECDSA_P521,
    TIPO_RSA,
];

/// Procedencia de una clave del móvil.
pub const ORIGEN_F11: &str = "f11";
pub const ORIGEN_CREADA: &str = "creada";
pub const ORIGEN_IMPORTADA: &str = "importada";
pub const ORIGENES: [&str; 3] = [ORIGEN_F11, ORIGEN_CREADA, ORIGEN_IMPORTADA];

/// Dónde está guardada la privada.
pub const SEGURIDAD_STRONGBOX: &str = "strongbox";
pub const SEGURIDAD_TEE: &str = "tee";

/// Longitud máxima del nombre de una clave.
pub const NOMBRE_MAX: usize = 40;

/// Fila de `CLAVES_MOVIL`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaveMovil {
    pub id: i64,
    pub alias: String,
    pub nombre: String,
    pub tipo: String,
    pub bits: Option<u32>,
    pub origen: String,
    pub publica: String,
    pub huella: String,
    pub seguridad: String,
    pub por_defecto: bool,
    pub creada_en: i64,
    pub ultimo_uso_en: Option<i64>,
    pub invalidada_en: Option<i64>,
}

impl ClaveMovil {
    pub fn esta_invalidada(&self) -> bool {
        self.invalidada_en.is_some()
    }
}

const SELECCION: &str = "
    SELECT id, alias, nombre, tipo, bits, origen, publica, huella, seguridad,
           por_defecto, creada_en, ultimo_uso_en, invalidada_en
      FROM CLAVES_MOVIL";

fn mapear(fila: &rusqlite::Row<'_>) -> rusqlite::Result<ClaveMovil> {
    let bits: Option<i64> = fila.get(4)?;
    Ok(ClaveMovil {
        id: fila.get(0)?,
        alias: fila.get(1)?,
        nombre: fila.get(2)?,
        tipo: fila.get(3)?,
        bits: bits.and_then(|valor| u32::try_from(valor).ok()),
        origen: fila.get(5)?,
        publica: fila.get(6)?,
        huella: fila.get(7)?,
        seguridad: fila.get(8)?,
        por_defecto: fila.get::<_, i64>(9)? != 0,
        creada_en: fila.get(10)?,
        ultimo_uso_en: fila.get(11)?,
        invalidada_en: fila.get(12)?,
    })
}

pub fn tipo_valido(tipo: &str) -> bool {
    TIPOS.contains(&tipo)
}

pub fn origen_valido(origen: &str) -> bool {
    ORIGENES.contains(&origen)
}

pub fn seguridad_valida(seguridad: &str) -> bool {
    matches!(seguridad, SEGURIDAD_STRONGBOX | SEGURIDAD_TEE)
}

/// Valida y recorta un nombre de clave del móvil.
pub fn validar_nombre(nombre: &str) -> Result<String, String> {
    let nombre = nombre.trim();
    if nombre.is_empty() {
        return Err("el nombre es obligatorio".to_string());
    }
    if nombre.chars().count() > NOMBRE_MAX {
        return Err(format!(
            "el nombre no puede pasar de {NOMBRE_MAX} caracteres"
        ));
    }
    if nombre.chars().any(char::is_control) {
        return Err("el nombre no puede llevar caracteres de control".to_string());
    }
    Ok(nombre.to_string())
}

/// Valida los bits de una clave: solo RSA los usa, de 2048 a 4096.
pub fn validar_bits(tipo: &str, bits: Option<u32>) -> Result<(), String> {
    match (tipo, bits) {
        (TIPO_RSA, Some(valor)) if (2048..=4096).contains(&valor) => Ok(()),
        (TIPO_RSA, Some(_)) => Err("RSA de 2048 a 4096 bits".to_string()),
        (TIPO_RSA, None) => Err("falta el tamaño de la clave RSA".to_string()),
        (_, Some(_)) => Err("solo RSA lleva tamaño en bits".to_string()),
        (_, None) => Ok(()),
    }
}

/// Todas las claves del móvil: primero la de por defecto y luego por nombre.
pub fn listar(conexion: &Connection) -> Result<Vec<ClaveMovil>> {
    let mut sentencia =
        conexion.prepare(&format!("{SELECCION} ORDER BY por_defecto DESC, nombre"))?;
    let filas = sentencia.query_map([], mapear)?;
    Ok(filas.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn por_id(conexion: &Connection, id: i64) -> Result<Option<ClaveMovil>> {
    Ok(conexion
        .query_row(&format!("{SELECCION} WHERE id = ?1"), params![id], mapear)
        .optional()?)
}

pub fn por_alias(conexion: &Connection, alias: &str) -> Result<Option<ClaveMovil>> {
    Ok(conexion
        .query_row(
            &format!("{SELECCION} WHERE alias = ?1"),
            params![alias],
            mapear,
        )
        .optional()?)
}

pub fn por_nombre(conexion: &Connection, nombre: &str) -> Result<Option<ClaveMovil>> {
    Ok(conexion
        .query_row(
            &format!("{SELECCION} WHERE nombre = ?1"),
            params![nombre.trim()],
            mapear,
        )
        .optional()?)
}

pub fn por_huella(conexion: &Connection, huella: &str) -> Result<Option<ClaveMovil>> {
    Ok(conexion
        .query_row(
            &format!("{SELECCION} WHERE huella = ?1"),
            params![huella],
            mapear,
        )
        .optional()?)
}

/// La clave marcada por defecto. Si hay filas y ninguna lo está (base tocada a
/// mano), devuelve la primera por id para no dejar el móvil sin clave.
pub fn por_defecto(conexion: &Connection) -> Result<Option<ClaveMovil>> {
    let marcada = conexion
        .query_row(
            &format!("{SELECCION} WHERE por_defecto <> 0 LIMIT 1"),
            [],
            mapear,
        )
        .optional()?;
    if marcada.is_some() {
        return Ok(marcada);
    }
    Ok(conexion
        .query_row(&format!("{SELECCION} ORDER BY id LIMIT 1"), [], mapear)
        .optional()?)
}

/// Datos necesarios para insertar una clave del móvil.
pub struct NuevaClave<'a> {
    pub alias: &'a str,
    pub nombre: &'a str,
    pub tipo: &'a str,
    pub bits: Option<u32>,
    pub origen: &'a str,
    pub publica: &'a str,
    pub huella: &'a str,
    pub seguridad: &'a str,
    pub por_defecto: bool,
    pub creada_en: i64,
}

/// Inserta una clave del móvil. Valida tipo, origen, seguridad, nombre,
/// bits y huella. Si es la primera o se pide por defecto, desmarca las demás.
pub fn crear(conexion: &Connection, nueva: &NuevaClave<'_>) -> Result<ClaveMovil> {
    if !tipo_valido(nueva.tipo) {
        return Err(anyhow!(
            "tipo de clave del móvil desconocido: «{}»",
            nueva.tipo
        ));
    }
    if !origen_valido(nueva.origen) {
        return Err(anyhow!(
            "origen de clave del móvil desconocido: «{}»",
            nueva.origen
        ));
    }
    if !seguridad_valida(nueva.seguridad) {
        return Err(anyhow!(
            "seguridad de clave del móvil desconocida: «{}»",
            nueva.seguridad
        ));
    }
    let nombre = validar_nombre(nueva.nombre).map_err(|motivo| anyhow!(motivo))?;
    validar_bits(nueva.tipo, nueva.bits).map_err(|motivo| anyhow!(motivo))?;
    if !nueva.huella.starts_with("SHA256:") || nueva.huella.len() < 12 {
        return Err(anyhow!(
            "la huella de la clave no tiene el formato SHA256:…"
        ));
    }
    if nueva.publica.trim().is_empty() {
        return Err(anyhow!("la clave pública está vacía"));
    }
    if nueva.alias.trim().is_empty() {
        return Err(anyhow!("el alias de la clave está vacío"));
    }
    let transaccion = crate::almacen::transaccion(conexion)?;
    let total: i64 =
        transaccion.query_row("SELECT COUNT(*) FROM CLAVES_MOVIL", [], |fila| fila.get(0))?;
    let por_defecto = nueva.por_defecto || total == 0;
    if por_defecto {
        transaccion.execute("UPDATE CLAVES_MOVIL SET por_defecto = 0", [])?;
    }
    transaccion
        .execute(
            "INSERT INTO CLAVES_MOVIL
                (alias, nombre, tipo, bits, origen, publica, huella, seguridad,
                 por_defecto, creada_en, ultimo_uso_en, invalidada_en)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, NULL, NULL)",
            params![
                nueva.alias.trim(),
                nombre,
                nueva.tipo,
                nueva.bits.map(i64::from),
                nueva.origen,
                nueva.publica.trim(),
                nueva.huella,
                nueva.seguridad,
                por_defecto as i64,
                nueva.creada_en,
            ],
        )
        .map_err(|error| {
            if crate::almacen::es_conflicto_unico(&error) {
                // El caller distingue el nombre o la huella repetidos mirando
                // antes; aquí el mensaje es genérico pero legible.
                anyhow!("ya existe una clave del móvil con ese nombre o esa huella")
            } else {
                anyhow::Error::new(error)
            }
        })?;
    let id = transaccion.last_insert_rowid();
    transaccion.commit()?;
    Ok(por_id(conexion, id)?.expect("la clave recién creada existe"))
}

pub fn renombrar(conexion: &Connection, id: i64, nombre: &str) -> Result<()> {
    let nombre = validar_nombre(nombre).map_err(|motivo| anyhow!(motivo))?;
    conexion
        .execute(
            "UPDATE CLAVES_MOVIL SET nombre = ?1 WHERE id = ?2",
            params![nombre, id],
        )
        .map_err(|error| {
            if crate::almacen::es_conflicto_unico(&error) {
                anyhow!("ya existe una clave con el nombre «{nombre}»")
            } else {
                anyhow::Error::new(error)
            }
        })?;
    Ok(())
}

/// Cambia la pública (por si el nombre como comentario cambia) sin tocar la
/// huella.
pub fn fijar_publica(conexion: &Connection, id: i64, publica: &str) -> Result<()> {
    conexion.execute(
        "UPDATE CLAVES_MOVIL SET publica = ?1 WHERE id = ?2",
        params![publica.trim(), id],
    )?;
    Ok(())
}

/// Marca una clave como la de por defecto; desmarca las demás en la misma
/// transacción.
pub fn marcar_por_defecto(conexion: &Connection, id: i64) -> Result<()> {
    let transaccion = crate::almacen::transaccion(conexion)?;
    let existe: Option<i64> = transaccion
        .query_row(
            "SELECT id FROM CLAVES_MOVIL WHERE id = ?1",
            params![id],
            |fila| fila.get(0),
        )
        .optional()?;
    if existe.is_none() {
        return Err(anyhow!("no existe la clave del móvil {id}"));
    }
    transaccion.execute(
        "UPDATE CLAVES_MOVIL SET por_defecto = CASE WHEN id = ?1 THEN 1 ELSE 0 END",
        params![id],
    )?;
    transaccion.commit()?;
    Ok(())
}

/// Anota que la clave firmó por primera vez (o de nuevo).
pub fn marcar_uso(conexion: &Connection, id: i64, cuando: i64) -> Result<()> {
    conexion.execute(
        "UPDATE CLAVES_MOVIL SET ultimo_uso_en = ?1 WHERE id = ?2",
        params![cuando, id],
    )?;
    Ok(())
}

/// Marca la clave como invalidada por Android.
pub fn marcar_invalidada(conexion: &Connection, id: i64, cuando: i64) -> Result<()> {
    conexion.execute(
        "UPDATE CLAVES_MOVIL SET invalidada_en = ?1 WHERE id = ?2 AND invalidada_en IS NULL",
        params![cuando, id],
    )?;
    Ok(())
}

/// Borra la fila. La de por defecto no se borra: primero se elige otra.
pub fn borrar(conexion: &Connection, id: i64) -> Result<()> {
    let clave =
        por_id(conexion, id)?.ok_or_else(|| anyhow!("no existe la clave del móvil {id}"))?;
    if clave.por_defecto {
        return Err(anyhow!(
            "la clave «{}» es la de por defecto: elige otra antes de borrarla",
            clave.nombre
        ));
    }
    conexion.execute("DELETE FROM CLAVES_MOVIL WHERE id = ?1", params![id])?;
    Ok(())
}

/// Hosts (uuid y nombre) que tienen fijada esta clave.
pub fn hosts_que_usan(conexion: &Connection, id: i64) -> Result<Vec<(String, String)>> {
    let mut sentencia = conexion.prepare(
        "SELECT COALESCE(uuid, ''), nombre FROM HOSTS WHERE clave_movil_id = ?1 ORDER BY nombre",
    )?;
    let filas = sentencia.query_map(params![id], |fila| {
        Ok((fila.get::<_, String>(0)?, fila.get::<_, String>(1)?))
    })?;
    Ok(filas.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn contar_hosts(conexion: &Connection, id: i64) -> Result<i64> {
    Ok(conexion.query_row(
        "SELECT COUNT(*) FROM HOSTS WHERE clave_movil_id = ?1",
        params![id],
        |fila| fila.get(0),
    )?)
}

/// Deja la clave por defecto como única fila a 1 (si la tabla tiene filas y
/// nadie está marcado). Se usa al arrancar el móvil tras migrar.
pub fn asegurar_por_defecto(conexion: &Connection) -> Result<()> {
    let total: i64 =
        conexion.query_row("SELECT COUNT(*) FROM CLAVES_MOVIL", [], |fila| fila.get(0))?;
    if total == 0 {
        return Ok(());
    }
    let marcadas: i64 = conexion.query_row(
        "SELECT COUNT(*) FROM CLAVES_MOVIL WHERE por_defecto <> 0",
        [],
        |fila| fila.get(0),
    )?;
    if marcadas == 0 {
        let id: i64 = conexion.query_row(
            "SELECT id FROM CLAVES_MOVIL ORDER BY id LIMIT 1",
            [],
            |fila| fila.get(0),
        )?;
        marcar_por_defecto(conexion, id)?;
    } else if marcadas > 1 {
        let id: i64 = conexion.query_row(
            "SELECT id FROM CLAVES_MOVIL WHERE por_defecto <> 0 ORDER BY id LIMIT 1",
            [],
            |fila| fila.get(0),
        )?;
        marcar_por_defecto(conexion, id)?;
    }
    Ok(())
}

/// Genera un alias nuevo de Keystore para una clave del móvil.
pub fn generar_alias() -> String {
    format!("magi-clave-{}", uuid::Uuid::new_v4())
}

/// Compara la fecha de un entorno de pruebas con la época.
pub fn ahora_epoca() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Contexto para los errores que suben como `anyhow`.
pub fn contexto_leyendo(clave: &ClaveMovil) -> String {
    format!("leyendo la clave «{}»", clave.nombre)
}
