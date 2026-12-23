//! Avisos con la app cerrada en el móvil (Fase 27): publicar la dirección de
//! UnifiedPush, resolver un aviso recibido con la ficha local sin conectar ni
//! arrancar el servicio (T189, T191) y probar los avisos de un host.

use std::sync::Arc;
use std::time::Duration;

use rusqlite::{Connection, OpenFlags, OptionalExtension};
use zeroize::Zeroizing;

use magi_nucleo::almacen::movil as movil_bd;
use magi_nucleo::registro::{self, ResultadoRegistro};
use magi_nucleo::sesiones_persistentes::aviso::{self, TipoAviso};
use magi_nucleo::sesiones_persistentes::avisos::{direccion_valida, servidor_de_direccion};
use magi_nucleo::terminal::tmux::{linea_de_exec, OrdenTmux};

use crate::api::{AvisoResueltoMovil, ErrorNucleo, ResultadoProbarAvisoMovil};
use crate::conexiones::{self, Politica};
use crate::estado::{con_almacen, EstadoNucleo};

/// Tope de avisos ya vistos que se recuerdan en memoria.
const MAXIMO_VISTOS: usize = 200;

fn error_general(detalle: impl Into<String>) -> ErrorNucleo {
    ErrorNucleo::General {
        detalle: detalle.into(),
    }
}

fn abrir_solo_lectura(ruta: &std::path::Path) -> Result<Connection, ErrorNucleo> {
    let conexion = Connection::open_with_flags(
        ruta,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| error_general(format!("no se pudo abrir magi.db en solo lectura: {error}")))?;
    let _ = conexion.busy_timeout(Duration::from_millis(5000));
    let version: i64 = conexion
        .query_row("PRAGMA user_version", [], |fila| fila.get(0))
        .map_err(|error| {
            error_general(format!("no se pudo leer la versión de magi.db: {error}"))
        })?;
    if version > magi_nucleo::almacen::migraciones::VERSION_BD {
        return Err(error_general(
            "esta base de datos es de una versión más nueva de MAGI",
        ));
    }
    Ok(conexion)
}

/// Activa (con dirección) o apaga (None) los avisos con la app cerrada. La
/// dirección se valida; se guarda en la fila de este equipo y se publica en el
/// siguiente fichero de sincronización. En REGISTRO va solo el servidor.
pub fn fijar_aviso_push(
    estado: &Arc<EstadoNucleo>,
    direccion: Option<String>,
) -> Result<(), ErrorNucleo> {
    if let Some(direccion) = &direccion {
        if !direccion_valida(direccion) {
            return Err(ErrorNucleo::EstadoInvalido {
                detalle: "dirección de avisos no válida".to_string(),
            });
        }
    }
    let ahora = chrono::Utc::now().timestamp();
    let direccion_guardar = direccion.clone();
    con_almacen(estado, move |almacen| {
        almacen
            .fijar_aviso_push_propio(direccion_guardar.as_deref(), ahora)
            .map_err(|error| error.to_string())?;
        let detalle = match &direccion_guardar {
            Some(direccion) => format!(
                "servidor: {}",
                servidor_de_direccion(direccion).unwrap_or_else(|| "desconocido".to_string())
            ),
            None => "avisos con la app cerrada apagados".to_string(),
        };
        let tipo = if direccion_guardar.is_some() {
            registro::AVISOS_PUSH_ACTIVADOS
        } else {
            registro::AVISOS_PUSH_APAGADOS
        };
        registro::anotar(
            almacen.conexion(),
            tipo,
            None,
            None,
            &detalle,
            ResultadoRegistro::Ok,
        )
        .map_err(|error| error.to_string())
    })
    .map_err(|error| error_general(error.to_string()))?
    .map_err(error_general)?;
    // Programa la pasada para publicar/quitar la dirección en el fichero.
    let vence = chrono::Utc::now().timestamp_millis() + 5_000;
    estado
        .pasada_programada_ms
        .store(vence, std::sync::atomic::Ordering::SeqCst);
    Ok(())
}

/// Dirección de avisos propia actual, si está encendida.
pub fn aviso_push(estado: &Arc<EstadoNucleo>) -> Result<Option<String>, ErrorNucleo> {
    con_almacen(estado, |almacen| {
        almacen
            .aviso_push_propio()
            .map(|aviso| aviso.map(|aviso| aviso.direccion))
    })
    .map_err(|error| error_general(error.to_string()))?
    .map_err(|error| error_general(format!("{error:#}")))
}

/// Resuelve el contenido de un aviso UnifiedPush con la ficha local, abriendo
/// `magi.db` en solo lectura y sin conectar ni arrancar el servicio (T191).
/// Devuelve `None` si no es de MAGI, está repetido, los avisos están apagados,
/// la ficha tiene lápida o el host tiene los avisos apagados.
pub fn resolver_aviso(estado: &Arc<EstadoNucleo>, contenido: String) -> Option<AvisoResueltoMovil> {
    let entrante = aviso::parsear(&contenido)?;
    let clave = (
        match entrante.tipo {
            TipoAviso::Atencion => "a",
            TipoAviso::Fin => "f",
            TipoAviso::Prueba => "p",
        }
        .to_string(),
        entrante.ficha.clone(),
        entrante.hora,
    );
    {
        let mut vistos = estado.avisos_vistos.lock().ok()?;
        if vistos.iter().any(|visto| visto == &clave) {
            return None;
        }
        if vistos.len() >= MAXIMO_VISTOS {
            vistos.remove(0);
        }
        vistos.push(clave);
    }
    if entrante.tipo == TipoAviso::Prueba {
        return Some(AvisoResueltoMovil {
            tipo: "prueba".to_string(),
            ficha: None,
            host_uuid: None,
            host_nombre: None,
            nombre: None,
            texto: None,
            hora: entrante.hora,
            nonce: Some(entrante.ficha),
        });
    }
    let ruta = estado.rutas.base_datos();
    let conexion = match abrir_solo_lectura(&ruta) {
        Ok(conexion) => conexion,
        Err(_) => return None,
    };
    resolver_aviso_con_conexion(
        &conexion,
        &entrante,
        &crate::ajustes::actuales(estado).avisos_hosts_apagados,
    )
}

/// Parte pura de la resolución (también la usan las pruebas con una conexión
/// en memoria): comprueba dirección propia activa, lápida, ficha, host y
/// avisos apagados del host.
pub fn resolver_aviso_con_conexion(
    conexion: &Connection,
    entrante: &magi_nucleo::sesiones_persistentes::aviso::AvisoEntrante,
    hosts_apagados: &[String],
) -> Option<AvisoResueltoMovil> {
    // Con la app cerrada hay que tener la dirección propia publicada.
    let propia: Option<Option<String>> = conexion
        .query_row(
            "SELECT aviso_push_json FROM EQUIPOS WHERE es_este = 1",
            [],
            |fila| fila.get(0),
        )
        .optional()
        .ok()?;
    let propia = propia?.filter(|json| {
        magi_nucleo::sesiones_persistentes::avisos::AvisoPush::desde_json(json).is_some()
    });
    propia.as_ref()?;
    let lapida: Option<i64> = conexion
        .query_row(
            "SELECT 1 FROM LAPIDAS WHERE tipo = 'sesion_persistente' AND uuid = ?1",
            [&entrante.ficha],
            |fila| fila.get(0),
        )
        .optional()
        .ok()?;
    if lapida.is_some() {
        return None;
    }
    let ficha: Option<(String, String, String, String)> = conexion
        .query_row(
            "SELECT s.uuid, h.uuid, h.nombre, s.nombre
               FROM SESIONES_PERSISTENTES s JOIN HOSTS h ON h.id = s.host_id
              WHERE s.uuid = ?1 AND h.tipo = 'ssh'",
            [&entrante.ficha],
            |fila| {
                Ok((
                    fila.get::<_, String>(0)?,
                    fila.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    fila.get::<_, String>(2)?,
                    fila.get::<_, String>(3)?,
                ))
            },
        )
        .optional()
        .ok()?;
    let Some((uuid, host_uuid, host_nombre, nombre)) = ficha else {
        return Some(AvisoResueltoMovil {
            tipo: "desconocida".to_string(),
            ficha: Some(entrante.ficha.clone()),
            host_uuid: None,
            host_nombre: None,
            nombre: None,
            texto: None,
            hora: entrante.hora,
            nonce: None,
        });
    };
    if hosts_apagados.iter().any(|apagado| apagado == &host_uuid) {
        return None;
    }
    let texto = match entrante.tipo {
        TipoAviso::Atencion => "pide atención".to_string(),
        TipoAviso::Fin => format!("terminó con código {}", entrante.salida.unwrap_or(0)),
        TipoAviso::Prueba => return None,
    };
    Some(AvisoResueltoMovil {
        tipo: match entrante.tipo {
            TipoAviso::Atencion => "atencion".to_string(),
            TipoAviso::Fin => "fin".to_string(),
            TipoAviso::Prueba => "prueba".to_string(),
        },
        ficha: Some(uuid),
        host_uuid: Some(host_uuid),
        host_nombre: Some(host_nombre),
        nombre: Some(nombre),
        texto: Some(texto),
        hora: entrante.hora,
        nonce: None,
    })
}

// Ajustes de avisos por host: se leen del estado en memoria del núcleo.
pub mod ajustes_apagados {
    use super::*;
    pub fn leer(estado: &Arc<EstadoNucleo>) -> Vec<String> {
        crate::ajustes::actuales(estado).avisos_hosts_apagados
    }
}

fn parsear_salida_prueba(stdout: &[u8]) -> (bool, Option<String>) {
    let texto = String::from_utf8_lossy(stdout);
    let mut curl = false;
    let mut aviso = None;
    for linea in texto.lines() {
        if let Some(valor) = linea.strip_prefix("MAGI_CURL=") {
            curl = valor.trim() == "si";
        } else if let Some(valor) = linea.strip_prefix("MAGI_AVISO=") {
            let valor = valor.trim();
            if valor != "-" && !valor.is_empty() && valor.len() <= 40 {
                aviso = Some(valor.to_string());
            }
        }
    }
    (curl, aviso)
}

/// «Probar avisos» con un host: pide un aviso de prueba desde el host y
/// devuelve si tiene `curl` y el código HTTP del último envío. La llegada la
/// mide la app (30 s).
pub async fn probar_aviso(
    estado: &Arc<EstadoNucleo>,
    host_uuid: String,
    nonce: String,
) -> Result<ResultadoProbarAvisoMovil, ErrorNucleo> {
    if nonce.len() != 8
        || !nonce
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    {
        return Err(ErrorNucleo::EstadoInvalido {
            detalle: "nonce de prueba no válido".to_string(),
        });
    }
    let leido = con_almacen(estado, {
        let host_uuid = host_uuid.clone();
        move |almacen| -> Result<
            Option<(magi_nucleo::modelo::Host, String, String, bool)>,
            anyhow::Error,
        > {
            let Some(host) = movil_bd::host_por_uuid(almacen.conexion(), &host_uuid)? else {
                return Ok(None);
            };
            let propio = almacen.aviso_push_propio()?;
            let activo = propio.as_ref().is_some_and(|aviso| aviso.valida());
            let config = magi_nucleo::sesiones_persistentes::avisos::config_para_host(
                almacen.conexion(),
                host.id,
            )?;
            let este = magi_nucleo::almacen::equipos::este(almacen.conexion())?;
            let equipo32 = magi_nucleo::sesiones_persistentes::avisos::id_de_equipo(&este.uuid)
                .unwrap_or_default();
            Ok(Some((host, config.payload(), equipo32, activo)))
        }
    })
    .map_err(|error| error_general(error.to_string()))?
    .map_err(|error| error_general(format!("{error:#}")))?;
    let Some((host, config, equipo32, activo)) = leido else {
        return Err(ErrorNucleo::NoEncontrado {
            detalle: format!("el host {host_uuid}"),
        });
    };
    if !host.tipo.es_ssh() {
        return Err(ErrorNucleo::EstadoInvalido {
            detalle: "el host no es ssh".to_string(),
        });
    }
    if !activo || equipo32.is_empty() {
        return Ok(ResultadoProbarAvisoMovil {
            curl: false,
            aviso: None,
            codigo_http: None,
            error: Some("activa los avisos con la app cerrada primero".to_string()),
        });
    }
    let uso = conexiones::conexion_para_host(estado, &host_uuid, Politica::Interactiva).await?;
    let orden = OrdenTmux::AvisosPrueba {
        equipo: &equipo32,
        nonce: &nonce,
        config: Some(&config),
    };
    let argumentos = orden
        .argumentos()
        .ok_or_else(|| error_general("datos de la prueba no válidos"))?;
    let comando = linea_de_exec(&argumentos);
    let entrada = orden.entrada_texto();
    let salida = conexiones::ejecutar_remoto(
        &uso,
        &comando,
        entrada.as_deref().map(str::as_bytes),
        Duration::from_secs(20),
        256 * 1024,
    )
    .await;
    drop(uso);
    let salida = salida.map_err(|error| error_general(error.to_string()))?;
    if salida.codigo != Some(0) {
        return Ok(ResultadoProbarAvisoMovil {
            curl: false,
            aviso: None,
            codigo_http: None,
            error: Some(format!(
                "el host no pudo probar los avisos (código {:?})",
                salida.codigo
            )),
        });
    }
    let (curl, aviso) = parsear_salida_prueba(&salida.stdout);
    if !curl {
        return Ok(ResultadoProbarAvisoMovil {
            curl: false,
            aviso: None,
            codigo_http: None,
            error: Some(format!("{} no tiene curl: no puede avisar", host.nombre)),
        });
    }
    let codigo = aviso
        .as_deref()
        .and_then(|texto| texto.split_once(' '))
        .and_then(|(_, codigo)| codigo.parse::<u32>().ok());
    Ok(ResultadoProbarAvisoMovil {
        curl: true,
        aviso,
        codigo_http: codigo,
        error: None,
    })
}

/// Lee el fichero propio y devuelve la dirección si existe (pruebas/avisos).
#[doc(hidden)]
pub fn leer_aviso_propio(ruta: &std::path::Path) -> Option<String> {
    let conexion = abrir_solo_lectura(ruta).ok()?;
    let json: Option<String> = conexion
        .query_row(
            "SELECT aviso_push_json FROM EQUIPOS WHERE es_este = 1",
            [],
            |fila| fila.get::<_, Option<String>>(0),
        )
        .optional()
        .ok()
        .flatten()
        .flatten();
    let json = json?;
    magi_nucleo::sesiones_persistentes::avisos::AvisoPush::desde_json(&json)
        .map(|aviso| aviso.direccion)
}

#[allow(dead_code)]
fn _usar_zeroizing(_: Zeroizing<String>) {}

// ===========================================================================
// Puerta sin Nucleo para el PushService (proceso despertado con la app cerrada)
// ===========================================================================

/// Fija (o apaga) la dirección publicada por este equipo abriendo `magi.db`
/// directamente, sin arrancar el núcleo ni el servicio en primer plano. La usa
/// `ServicioPush.onNewEndpoint` cuando Android despierta el proceso. Valida la
/// dirección y anota el servidor (nunca la dirección completa).
#[uniffi::export]
pub fn fijar_aviso_push_offline(
    rutas: crate::api::Rutas,
    direccion: Option<String>,
    desde: i64,
    registrar: bool,
) -> Result<(), ErrorNucleo> {
    if let Some(direccion) = &direccion {
        if !direccion_valida(direccion) {
            return Err(ErrorNucleo::EstadoInvalido {
                detalle: "dirección de avisos no válida".to_string(),
            });
        }
    }
    let ruta = std::path::PathBuf::from(&rutas.datos).join("magi.db");
    let conexion = Connection::open_with_flags(
        &ruta,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|error| error_general(format!("no se pudo abrir magi.db: {error}")))?;
    let _ = conexion.busy_timeout(Duration::from_millis(5000));
    let version: i64 = conexion
        .query_row("PRAGMA user_version", [], |fila| fila.get(0))
        .map_err(|error| error_general(format!("no se pudo leer la versión: {error}")))?;
    if version > magi_nucleo::almacen::migraciones::VERSION_BD {
        return Err(error_general(
            "esta base de datos es de una versión más nueva de MAGI",
        ));
    }
    let transaccion = conexion
        .unchecked_transaction()
        .map_err(|error| error_general(error.to_string()))?;
    let este: Option<i64> = transaccion
        .query_row("SELECT id FROM EQUIPOS WHERE es_este = 1", [], |fila| {
            fila.get(0)
        })
        .optional()
        .map_err(|error| error_general(error.to_string()))?;
    let Some(este) = este else {
        return Err(error_general(
            "la base de datos no tiene equipo de este móvil",
        ));
    };
    let anterior: Option<Option<String>> = transaccion
        .query_row(
            "SELECT aviso_push_json FROM EQUIPOS WHERE id = ?1",
            rusqlite::params![este],
            |fila| fila.get(0),
        )
        .optional()
        .map_err(|error| error_general(error.to_string()))?;
    let habia = anterior.as_ref().and_then(|json| json.as_deref()).is_some();
    match &direccion {
        Some(direccion) => {
            let json = magi_nucleo::sesiones_persistentes::avisos::AvisoPush {
                direccion: direccion.clone(),
                desde,
            }
            .a_json();
            transaccion
                .execute(
                    "UPDATE EQUIPOS SET aviso_push_json = ?1, hash_ultimo_fichero = NULL WHERE id = ?2",
                    rusqlite::params![json, este],
                )
                .map_err(|error| error_general(error.to_string()))?;
            if registrar {
                let nuevo_json = magi_nucleo::sesiones_persistentes::avisos::AvisoPush {
                    direccion: direccion.clone(),
                    desde,
                }
                .a_json();
                let cambio = anterior
                    .as_ref()
                    .and_then(|json| json.as_deref())
                    .is_none_or(|antes| antes != nuevo_json.as_str());
                if cambio {
                    let detalle = format!(
                        "servidor: {}",
                        servidor_de_direccion(direccion)
                            .unwrap_or_else(|| "desconocido".to_string())
                    );
                    registro::anotar(
                        &transaccion,
                        registro::AVISOS_PUSH_ACTIVADOS,
                        None,
                        None,
                        &detalle,
                        ResultadoRegistro::Ok,
                    )
                    .map_err(|error| error_general(error.to_string()))?;
                }
            }
        }
        None => {
            transaccion
                .execute(
                    "UPDATE EQUIPOS SET aviso_push_json = NULL, hash_ultimo_fichero = NULL,
                            ultimo_fichero_en = ?1 WHERE id = ?2",
                    rusqlite::params![
                        chrono::Local::now()
                            .format("%Y-%m-%dT%H:%M:%S%:z")
                            .to_string(),
                        este
                    ],
                )
                .map_err(|error| error_general(error.to_string()))?;
            if registrar && habia {
                registro::anotar(
                    &transaccion,
                    registro::AVISOS_PUSH_APAGADOS,
                    None,
                    None,
                    "avisos con la app cerrada apagados",
                    ResultadoRegistro::Ok,
                )
                .map_err(|error| error_general(error.to_string()))?;
            }
        }
    }
    transaccion
        .commit()
        .map_err(|error| error_general(error.to_string()))?;
    Ok(())
}

/// Resuelve un aviso con la base en solo lectura, sin red ni servicio en primer
/// plano (T191). `hosts_apagados` son los uuid con los avisos por host apagados
/// (F25), que la app guarda en DataStore. Si la base no existe o no se puede
/// abrir, devuelve `None`.
#[uniffi::export]
pub fn resolver_aviso_offline(
    rutas: crate::api::Rutas,
    contenido: String,
    hosts_apagados: Vec<String>,
) -> Option<AvisoResueltoMovil> {
    let entrante = aviso::parsear(&contenido)?;
    let ruta = std::path::PathBuf::from(&rutas.datos).join("magi.db");
    let conexion = abrir_solo_lectura(&ruta).ok()?;
    if entrante.tipo == TipoAviso::Prueba {
        return Some(AvisoResueltoMovil {
            tipo: "prueba".to_string(),
            ficha: None,
            host_uuid: None,
            host_nombre: None,
            nombre: None,
            texto: None,
            hora: entrante.hora,
            nonce: Some(entrante.ficha),
        });
    }
    resolver_aviso_con_conexion(&conexion, &entrante, &hosts_apagados)
}
