//! Avisos con la app cerrada: dirección del móvil y configuración del host
//! (Fase 27, §7.1 y §7.7 del informe).
//!
//! El móvil publica su dirección en su fichero de sincronización; cada MAGI la
//! guarda en `EQUIPOS.aviso_push_json` y la pone en el tmux de MAGI del host
//! como `@magi_push_<equipo>` = `<desde> <dirección>`. Aquí vive la lógica
//! pura: validar la dirección, decidir qué entradas se ponen o se quitan y
//! preparar el texto que viaja por la entrada estándar del script.

use anyhow::Result;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};

use crate::almacen::{equipos as equipos_bd, lapidas};
use crate::sesiones_persistentes::validadores::MAXIMO_NOMBRE;

/// Entradas de aviso que se ponen como mucho en un host.
pub const MAXIMO_PUSH_POR_HOST: usize = 8;
/// Lápidas que se mandan al host para retirar `@magi_ficha` (las más nuevas).
pub const MAXIMO_LAPIDAS: usize = 256;

/// Dirección de avisos UnifiedPush de un equipo (`EQUIPOS.aviso_push_json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AvisoPush {
    pub direccion: String,
    pub desde: i64,
}

impl AvisoPush {
    /// Lee un JSON guardado; un valor corrupto o una dirección inválida se
    /// tratan como «sin aviso».
    #[must_use]
    pub fn desde_json(texto: &str) -> Option<Self> {
        let aviso: Self = serde_json::from_str(texto).ok()?;
        direccion_valida(&aviso.direccion).then_some(aviso)
    }

    #[must_use]
    pub fn a_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// La dirección tiene que ser una URL http/https con el esquema, host y
    /// longitud permitidos (§7.7): sin comillas, espacios, `$`, `#`, `\` ni
    /// nada que rompa la configuración de curl o una opción de tmux.
    #[must_use]
    pub fn valida(&self) -> bool {
        self.desde >= 0 && direccion_valida(&self.direccion)
    }
}

/// `^https?://[A-Za-z0-9.\-\[\]:]{1,253}(/[A-Za-z0-9._~%/\-]*)?(\?[A-Za-z0-9._~%=&\-]*)?$`
/// y como mucho 512 bytes. Solo ASCII imprimible de la lista.
#[must_use]
pub fn direccion_valida(direccion: &str) -> bool {
    if direccion.is_empty() || direccion.len() > 512 {
        return false;
    }
    let resto = if let Some(resto) = direccion.strip_prefix("https://") {
        resto
    } else if let Some(resto) = direccion.strip_prefix("http://") {
        resto
    } else {
        return false;
    };
    let (autoridad, resto) = match resto.find(['/', '?']) {
        Some(posicion) => resto.split_at(posicion),
        None => (resto, ""),
    };
    if autoridad.is_empty() || autoridad.len() > 253 {
        return false;
    }
    let autoridad_ok = autoridad.bytes().all(|byte| {
        byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'[' | b']' | b':')
    });
    if !autoridad_ok {
        return false;
    }
    if let Some(consulta) = resto.strip_prefix('?') {
        return consulta.bytes().all(|byte| {
            byte.is_ascii_alphanumeric()
                || matches!(byte, b'.' | b'_' | b'~' | b'%' | b'=' | b'&' | b'-')
        });
    }
    if let Some(ruta) = resto.strip_prefix('/') {
        let (ruta, consulta) = match ruta.find('?') {
            Some(posicion) => (&ruta[..posicion], Some(&ruta[posicion + 1..])),
            None => (ruta, None),
        };
        let ruta_ok = ruta.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'_' | b'~' | b'%' | b'/' | b'-')
        });
        if !ruta_ok {
            return false;
        }
        if let Some(consulta) = consulta {
            return consulta.bytes().all(|byte| {
                byte.is_ascii_alphanumeric()
                    || matches!(byte, b'.' | b'_' | b'~' | b'%' | b'=' | b'&' | b'-')
            });
        }
        return true;
    }
    resto.is_empty()
}

/// Esquema y host de una dirección (nunca la dirección completa), para
/// anotar en REGISTRO `avisos_push_activados`: p. ej. `https://ntfy.sh`.
#[must_use]
pub fn servidor_de_direccion(direccion: &str) -> Option<String> {
    if !direccion_valida(direccion) {
        return None;
    }
    let (esquema, resto) = if let Some(resto) = direccion.strip_prefix("https://") {
        ("https", resto)
    } else {
        ("http", direccion.strip_prefix("http://")?)
    };
    let autoridad = resto.split(['/', '?']).next().unwrap_or(resto);
    Some(format!("{esquema}://{autoridad}"))
}

/// El uuid en hexadecimal sin guiones (32 caracteres) que va en
/// `@magi_push_<equipo>`.
#[must_use]
pub fn id_de_equipo(uuid: &str) -> Option<String> {
    let id: String = uuid
        .chars()
        .filter(|caracter| *caracter != '-')
        .map(|caracter| caracter.to_ascii_lowercase())
        .collect();
    (id.len() == 32 && id.bytes().all(|byte| byte.is_ascii_hexdigit())).then_some(id)
}

/// Un equipo tal como se conoce para decidir las entradas de aviso del host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EquipoAviso {
    pub uuid: String,
    /// `este`, `al_dia`, `ilegible`, `danado`, `formato_nuevo` o `quitado`.
    pub estado: String,
    /// Su dirección publicada (la del último fichero bueno).
    pub aviso: Option<AvisoPush>,
    /// Segundos Unix en que se le quitó de la sincronización, si consta.
    pub quitado_en: Option<i64>,
    /// Segundos Unix del último fichero bueno leído, si consta.
    pub ultimo_fichero_en: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntradaPoner {
    pub equipo: String,
    pub desde: i64,
    pub direccion: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntradaQuitar {
    pub equipo: String,
    pub desde: i64,
}

/// Lo que hay que pedirle al tmux de MAGI de un host (§7.1): las direcciones
/// de equipo que se ponen o quitan y las fichas/lápidas de sus sesiones.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ConfigAvisos {
    pub poner: Vec<EntradaPoner>,
    pub quitar: Vec<EntradaQuitar>,
    pub fichas: Vec<(String, String)>,
    pub lapidas: Vec<String>,
}

impl ConfigAvisos {
    /// Texto que viaja por la entrada estándar del script (una línea por dato).
    #[must_use]
    pub fn payload(&self) -> String {
        let mut lineas = Vec::new();
        for entrada in &self.poner {
            lineas.push(format!(
                "P {} {} {}",
                entrada.equipo, entrada.desde, entrada.direccion
            ));
        }
        for entrada in &self.quitar {
            lineas.push(format!("Q {} {}", entrada.equipo, entrada.desde));
        }
        for (nombre, uuid) in &self.fichas {
            lineas.push(format!("F {nombre} {uuid}"));
        }
        for uuid in &self.lapidas {
            lineas.push(format!("L {uuid}"));
        }
        lineas.join("\n")
    }

    /// ¿No hay nada que configurar? (ni direcciones ni fichas)
    #[must_use]
    pub fn vacia(&self) -> bool {
        self.poner.is_empty()
            && self.quitar.is_empty()
            && self.fichas.is_empty()
            && self.lapidas.is_empty()
    }
}

/// §7.1: con los equipos que conoce este MAGI, decide qué entradas se ponen y
/// cuáles se quitan. Las de equipos que no conoce no se tocan. Gana siempre la
/// información más reciente (`desde` más nuevo). Como mucho se ponen 8
/// direcciones (las 8 más recientes).
#[must_use]
pub fn entradas_aviso(equipos: &[EquipoAviso]) -> (Vec<EntradaPoner>, Vec<EntradaQuitar>) {
    let mut poner = Vec::new();
    let mut quitar = Vec::new();
    for equipo in equipos {
        let Some(id) = id_de_equipo(&equipo.uuid) else {
            continue;
        };
        if equipo.estado != equipos_bd::ESTADO_QUITADO {
            if let Some(aviso) = &equipo.aviso {
                if aviso.valida() {
                    poner.push(EntradaPoner {
                        equipo: id,
                        desde: aviso.desde,
                        direccion: aviso.direccion.clone(),
                    });
                    continue;
                }
            }
            // Activo pero sin aviso (o con uno inválido) y con un fichero
            // bueno posterior: si el host aún tiene una dirección vieja, se
            // quita.
            if let Some(desde) = equipo.ultimo_fichero_en {
                quitar.push(EntradaQuitar { equipo: id, desde });
            }
        } else if let Some(desde) = equipo.quitado_en.or(equipo.ultimo_fichero_en) {
            quitar.push(EntradaQuitar { equipo: id, desde });
        }
    }
    poner.sort_by(|a, b| b.desde.cmp(&a.desde).then_with(|| a.equipo.cmp(&b.equipo)));
    poner.truncate(MAXIMO_PUSH_POR_HOST);
    poner.sort_by(|a, b| a.equipo.cmp(&b.equipo));
    quitar.sort_by(|a, b| a.equipo.cmp(&b.equipo));
    quitar.dedup_by(|a, b| a.equipo == b.equipo);
    (poner, quitar)
}

/// Convierte una fecha ISO (con zona o sin ella) a segundos Unix.
#[must_use]
pub fn epoca_de_fecha(texto: &str) -> Option<i64> {
    let texto = texto.trim();
    if texto.is_empty() {
        return None;
    }
    if let Ok(fecha) = chrono::DateTime::parse_from_rfc3339(texto) {
        return Some(fecha.timestamp());
    }
    for formato in ["%Y-%m-%dT%H:%M:%S%.f%:z", "%Y-%m-%dT%H:%M:%S%:z"] {
        if let Ok(fecha) = chrono::DateTime::parse_from_str(texto, formato) {
            return Some(fecha.timestamp());
        }
    }
    if let Ok(fecha) = chrono::NaiveDateTime::parse_from_str(texto, "%Y-%m-%dT%H:%M:%S%.f") {
        return Some(fecha.and_utc().timestamp());
    }
    chrono::NaiveDateTime::parse_from_str(texto, "%Y-%m-%dT%H:%M:%S")
        .ok()
        .map(|fecha| fecha.and_utc().timestamp())
}

/// Arma la configuración para un host a partir de `EQUIPOS` y sus fichas
/// (Fase 27). Los datos son los que conoce este MAGI; no lee el host.
pub fn config_para_host(conexion: &Connection, host_id: i64) -> Result<ConfigAvisos> {
    let mut equipos = Vec::new();
    for equipo in equipos_bd::listar(conexion)? {
        let aviso = equipo
            .aviso_push_json
            .as_deref()
            .and_then(AvisoPush::desde_json);
        equipos.push(EquipoAviso {
            uuid: equipo.uuid,
            estado: equipo.estado,
            aviso,
            quitado_en: equipo.quitado_en.as_deref().and_then(epoca_de_fecha),
            ultimo_fichero_en: equipo.ultimo_fichero_en.as_deref().and_then(epoca_de_fecha),
        });
    }
    let (poner, quitar) = entradas_aviso(&equipos);
    let mut fichas = Vec::new();
    for ficha in crate::almacen::sesiones_persistentes::de_host(conexion, host_id)? {
        if ficha.nombre.len() <= MAXIMO_NOMBRE {
            fichas.push((ficha.nombre, ficha.uuid));
        }
    }
    let mut lapidas: Vec<String> = lapidas::listar_de_tipo(conexion, "sesion_persistente")?
        .into_iter()
        .rev()
        .map(|lapida| lapida.uuid)
        .take(MAXIMO_LAPIDAS)
        .collect();
    lapidas.reverse();
    Ok(ConfigAvisos {
        poner,
        quitar,
        fichas,
        lapidas,
    })
}

/// Asignación de entorno para la entrada estándar del script: `NOMBRE='valor'`
/// con las comillas simples escapadas (`'` → `'\''`). `None` si el valor lleva
/// un byte nulo o el nombre no es un identificador.
#[must_use]
pub fn asignacion_shell(nombre: &str, valor: &str) -> Option<String> {
    if valor.contains('\0')
        || nombre.is_empty()
        || !nombre
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_')
    {
        return None;
    }
    let escapado = valor.replace('\'', "'\\''");
    Some(format!("{nombre}='{escapado}'\n"))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn valida_direcciones_y_saca_el_servidor() {
        for valida in [
            "https://ntfy.sh/upAbCdef123?up=1",
            "http://192.0.2.10:8080/magi/abc",
            "https://[2001:db8::1]:8443/up/x_y.z~%20-",
            "https://ejemplo.org",
        ] {
            assert!(direccion_valida(valida), "{valida}");
        }
        for invalida in [
            "",
            "ftp://ejemplo.org/x",
            "https://ejemplo.org/con espacio",
            "https://ejemplo.org/a'b",
            "https://ejemplo.org/a\"b",
            "https://ejemplo.org/a#b",
            "https://ejemplo.org/a\\b",
            "https://ejemplo.org/a$b",
            "https://ejemplo.org/ñ",
            &format!("https://{}/x", "a".repeat(300)),
        ] {
            assert!(!direccion_valida(invalida), "{invalida}");
        }
        assert_eq!(
            servidor_de_direccion("https://ntfy.sh/upAbC?up=1").as_deref(),
            Some("https://ntfy.sh")
        );
        assert_eq!(
            servidor_de_direccion("http://192.0.2.10:8080/x").as_deref(),
            Some("http://192.0.2.10:8080")
        );
    }

    #[test]
    fn decide_poner_y_quitar_con_la_informacion_mas_reciente() {
        let uuid_a = "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee";
        let uuid_b = "bbbbbbbb-cccc-4ddd-8eee-ffffffffffff";
        let equipos = vec![
            EquipoAviso {
                uuid: uuid_a.to_string(),
                estado: "este".to_string(),
                aviso: Some(AvisoPush {
                    direccion: "https://ntfy.sh/upA".to_string(),
                    desde: 100,
                }),
                quitado_en: None,
                ultimo_fichero_en: Some(100),
            },
            EquipoAviso {
                uuid: uuid_b.to_string(),
                estado: "al_dia".to_string(),
                aviso: None,
                quitado_en: None,
                ultimo_fichero_en: Some(200),
            },
            EquipoAviso {
                uuid: "cccccccc-dddd-4eee-8fff-000000000000".to_string(),
                estado: "quitado".to_string(),
                aviso: None,
                quitado_en: Some(300),
                ultimo_fichero_en: Some(250),
            },
        ];
        let (poner, quitar) = entradas_aviso(&equipos);
        assert_eq!(poner.len(), 1);
        assert_eq!(poner[0].equipo, "aaaaaaaabbbb4ccc8dddeeeeeeeeeeee");
        assert_eq!(poner[0].desde, 100);
        assert_eq!(poner[0].direccion, "https://ntfy.sh/upA");
        assert_eq!(quitar.len(), 2);
        assert_eq!(quitar[0].equipo, "bbbbbbbbcccc4ddd8eeeffffffffffff");
        assert_eq!(quitar[0].desde, 200);
        assert_eq!(quitar[1].desde, 300);
    }

    #[test]
    fn como_mucho_ocho_direcciones_las_mas_recientes() {
        let equipos: Vec<EquipoAviso> = (0..10)
            .map(|n| {
                let uuid = format!("{:08x}-0000-4000-8000-000000000000", n);
                EquipoAviso {
                    uuid,
                    estado: "al_dia".to_string(),
                    aviso: Some(AvisoPush {
                        direccion: format!("https://ntfy.sh/up{n}"),
                        desde: i64::from(n),
                    }),
                    quitado_en: None,
                    ultimo_fichero_en: Some(i64::from(n)),
                }
            })
            .collect();
        let (poner, _) = entradas_aviso(&equipos);
        assert_eq!(poner.len(), 8);
        assert!(poner.iter().all(|entrada| entrada.desde >= 2));
    }

    #[test]
    fn escapa_las_comillas_simples_en_la_asignacion() {
        assert_eq!(
            asignacion_shell("MAGI_X", "a'b").as_deref(),
            Some("MAGI_X='a'\\''b'\n")
        );
        assert!(asignacion_shell("MAGI_X", "a\0b").is_none());
        assert!(asignacion_shell("mal nombre", "x").is_none());
    }

    #[test]
    fn una_fecha_iso_pasa_a_epoca_y_una_corrupta_a_none() {
        assert_eq!(epoca_de_fecha("1970-01-01T00:00:10+00:00"), Some(10));
        assert!(epoca_de_fecha("2026-11-05T09:12:44.123+01:00").is_some());
        assert_eq!(epoca_de_fecha("ayer"), None);
        assert_eq!(epoca_de_fecha(""), None);
    }
}
