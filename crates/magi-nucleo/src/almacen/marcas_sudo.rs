//! Marcas de sudo de los demás equipos (Fase 25, migración 14).
//!
//! Cada fila es una marca que otro equipo publicó en su fichero de
//! sincronización: un host con una vía libre viva o la contraseña de sudo
//! retenida. Las del propio equipo no se guardan aquí: salen de su estado de
//! vías y retenciones. Cada pasada rehace las marcas del equipo cuyo fichero
//! lee; un fichero ilegible no toca las últimas buenas.

use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};

use crate::modelo::fecha_ahora_epoca;

/// Una vía libre viva en el host (abierta, suspendida o cerrándose).
pub const TIPO_VIA_LIBRE: &str = "via_libre";
/// La contraseña de sudo está retenida en el host.
pub const TIPO_RETENIDA: &str = "retenida";

/// Longitud máxima del motivo de una marca.
pub const MOTIVO_MAX: usize = 200;

/// ¿Es un tipo de marca conocido?
pub fn tipo_valido(tipo: &str) -> bool {
    matches!(tipo, TIPO_VIA_LIBRE | TIPO_RETENIDA)
}

/// Marca de un host, tal como llega de otro equipo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarcaEntrante {
    pub host_uuid: String,
    pub tipo: String,
    pub motivo: String,
    pub desde: i64,
    pub ptrace: bool,
}

/// Marca de sudo guardada, con el nombre del equipo que la puso y del host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarcaSudo {
    pub id: i64,
    pub equipo_id: i64,
    pub equipo: String,
    pub host_id: i64,
    pub host_uuid: String,
    pub host_nombre: String,
    pub tipo: String,
    pub motivo: String,
    pub desde: i64,
    pub ptrace: bool,
    pub recibida_en: i64,
}

impl MarcaSudo {
    /// Texto para la persona. `via_libre` lleva el motivo (agente y modo);
    /// `retenida` no. Con ptrace abierto, se añade.
    pub fn texto(&self) -> String {
        let mut texto = if self.tipo == TIPO_VIA_LIBRE {
            format!(
                "vía libre en {} ({}): termínala allí",
                self.equipo, self.motivo
            )
        } else {
            format!("sudo retenido en {}: libéralo allí", self.equipo)
        };
        if self.ptrace {
            texto.push_str(" · ptrace abierto");
        }
        texto
    }

    /// Texto corto para Flota y la ficha: «sudo retenido · portatil · desde 11:42».
    pub fn resumen(&self, hora: &str) -> String {
        let que = if self.tipo == TIPO_VIA_LIBRE {
            "vía libre"
        } else {
            "sudo retenido"
        };
        let mut texto = format!("{que} · {} · desde {hora}", self.equipo);
        if self.tipo == TIPO_VIA_LIBRE && !self.motivo.is_empty() {
            texto.push_str(&format!(" ({})", self.motivo));
        }
        if self.ptrace {
            texto.push_str(" · ptrace abierto");
        }
        texto
    }
}

/// Recorta el motivo a `MOTIVO_MAX` caracteres y quita controles (viene de un
/// fichero ajeno: no puede romper la interfaz ni el log).
pub fn sanear_motivo(motivo: &str) -> String {
    motivo
        .chars()
        .filter(|caracter| !caracter.is_control())
        .take(MOTIVO_MAX)
        .collect()
}

const SELECCION: &str = "SELECT m.id, m.equipo_id, e.nombre, m.host_id, COALESCE(h.uuid, ''), \
     COALESCE(h.nombre, ''), m.tipo, m.motivo, m.desde, m.ptrace, m.recibida_en \
     FROM MARCAS_SUDO m \
     JOIN EQUIPOS e ON e.id = m.equipo_id \
     LEFT JOIN HOSTS h ON h.id = m.host_id";

fn mapear(fila: &rusqlite::Row<'_>) -> rusqlite::Result<MarcaSudo> {
    Ok(MarcaSudo {
        id: fila.get(0)?,
        equipo_id: fila.get(1)?,
        equipo: fila.get(2)?,
        host_id: fila.get(3)?,
        host_uuid: fila.get(4)?,
        host_nombre: fila.get(5)?,
        tipo: fila.get(6)?,
        motivo: fila.get(7)?,
        desde: fila.get(8)?,
        ptrace: fila.get::<_, i64>(9)? != 0,
        recibida_en: fila.get(10)?,
    })
}

/// Rehace las marcas de un equipo: borra las suyas e inserta las del fichero.
/// Los hosts desconocidos y los tipos inválidos se ignoran. Debe llamarse
/// dentro de la transacción de la pasada.
pub fn reemplazar_de_equipo(
    conexion: &Connection,
    equipo_id: i64,
    marcas: &[MarcaEntrante],
) -> Result<usize> {
    conexion.execute(
        "DELETE FROM MARCAS_SUDO WHERE equipo_id = ?1",
        params![equipo_id],
    )?;
    let recibida_en = fecha_ahora_epoca();
    let mut insertadas = 0;
    for marca in marcas {
        if !tipo_valido(&marca.tipo) {
            continue;
        }
        let host_id: Option<i64> = conexion
            .query_row(
                "SELECT id FROM HOSTS WHERE uuid = ?1",
                params![marca.host_uuid],
                |fila| fila.get(0),
            )
            .optional()?;
        let Some(host_id) = host_id else {
            continue;
        };
        let motivo = sanear_motivo(&marca.motivo);
        conexion.execute(
            "INSERT INTO MARCAS_SUDO \
             (equipo_id, host_id, tipo, motivo, desde, ptrace, recibida_en) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
             ON CONFLICT(equipo_id, host_id, tipo) DO UPDATE SET \
             motivo = excluded.motivo, desde = excluded.desde, \
             ptrace = excluded.ptrace, recibida_en = excluded.recibida_en",
            params![
                equipo_id,
                host_id,
                marca.tipo,
                motivo,
                marca.desde,
                marca.ptrace as i64,
                recibida_en
            ],
        )?;
        insertadas += 1;
    }
    Ok(insertadas)
}

/// Borra todas las marcas de un equipo (al quitarlo de la sincronización).
pub fn borrar_de_equipo(conexion: &Connection, equipo_id: i64) -> Result<usize> {
    Ok(conexion.execute(
        "DELETE FROM MARCAS_SUDO WHERE equipo_id = ?1",
        params![equipo_id],
    )?)
}

/// Todas las marcas guardadas, ordenadas por host y equipo.
pub fn listar(conexion: &Connection) -> Result<Vec<MarcaSudo>> {
    let mut sentencia = conexion.prepare(&format!(
        "{SELECCION} ORDER BY COALESCE(h.nombre, ''), m.host_id, e.nombre, m.tipo"
    ))?;
    let filas = sentencia.query_map([], mapear)?;
    Ok(filas.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Las marcas de un host (por id local).
pub fn por_host(conexion: &Connection, host_id: i64) -> Result<Vec<MarcaSudo>> {
    let mut sentencia = conexion.prepare(&format!(
        "{SELECCION} WHERE m.host_id = ?1 ORDER BY e.nombre, m.tipo"
    ))?;
    let filas = sentencia.query_map(params![host_id], mapear)?;
    Ok(filas.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// Las marcas de un host por su uuid de sincronización.
pub fn por_host_uuid(conexion: &Connection, host_uuid: &str) -> Result<Vec<MarcaSudo>> {
    let mut sentencia = conexion.prepare(&format!(
        "{SELECCION} WHERE h.uuid = ?1 ORDER BY e.nombre, m.tipo"
    ))?;
    let filas = sentencia.query_map(params![host_uuid], mapear)?;
    Ok(filas.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// ¿Hay alguna marca de otro equipo en este host? Devuelve la primera (para
/// el mensaje y el registro) o `None`.
pub fn bloqueo_para_host(conexion: &Connection, host_id: i64) -> Result<Option<MarcaSudo>> {
    Ok(por_host(conexion, host_id)?.into_iter().next())
}

/// Como [`bloqueo_para_host`], por uuid de host.
pub fn bloqueo_para_host_uuid(conexion: &Connection, host_uuid: &str) -> Result<Option<MarcaSudo>> {
    Ok(por_host_uuid(conexion, host_uuid)?.into_iter().next())
}

/// ¿Hay alguna marca de otro equipo en este host?
pub fn hay_marca(conexion: &Connection, host_id: i64) -> Result<bool> {
    let cuenta: i64 = conexion.query_row(
        "SELECT COUNT(*) FROM MARCAS_SUDO WHERE host_id = ?1",
        params![host_id],
        |fila| fila.get(0),
    )?;
    Ok(cuenta > 0)
}

/// Registra `marca_sudo_respetada` en REGISTRO (dentro de la conexión que se
/// pase; el servidor lo manda por su hilo escritor).
pub fn anotar_respetada(
    conexion: &Connection,
    host_id: Option<i64>,
    host_nombre: &str,
    marca: &MarcaSudo,
) -> Result<()> {
    let detalle = format!(
        "host «{host_nombre}»: {} en {} ({})",
        if marca.tipo == TIPO_VIA_LIBRE {
            "vía libre"
        } else {
            "sudo retenido"
        },
        marca.equipo,
        if marca.ptrace {
            "ptrace abierto"
        } else {
            "marca de otro equipo"
        }
    );
    crate::registro::anotar(
        conexion,
        crate::registro::MARCA_SUDO_RESPETADA,
        host_id,
        None,
        &detalle,
        crate::modelo::ResultadoRegistro::Ok,
    )
}
