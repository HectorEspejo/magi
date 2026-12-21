//! Marcas de sudo en el servidor de sesiones (Fase 25): las propias que se
//! publican en el fichero de sincronización, las de otros equipos que se leen
//! de MARCAS_SUDO y el bloqueo de sudo en Servicios, ComprobarSudo y agentes.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use magi_nucleo::almacen::marcas_sudo::{self, MarcaSudo, TIPO_RETENIDA, TIPO_VIA_LIBRE};
use magi_nucleo::modelo::ResultadoRegistro;
use magi_nucleo::sincronizacion::formato::MarcaSudoDocumento;

use crate::protocolo::InfoMarcaSudo;
use crate::servidor::puerta_libre::MarcaSudoPropia;
use crate::servidor::{EstadoServidor, OrdenBd};

/// Plazo de la lectura de las marcas en la base de datos.
/// Las marcas de otros equipos para las ventanas (lista completa).
pub fn listar_info(estado: &EstadoServidor) -> Vec<InfoMarcaSudo> {
    let lectura = match estado.lectura.lock() {
        Ok(lectura) => lectura,
        Err(_) => return Vec::new(),
    };
    let Ok(marcas) = marcas_sudo::listar(lectura.conexion()) else {
        return Vec::new();
    };
    marcas
        .into_iter()
        .map(|marca| InfoMarcaSudo {
            equipo: marca.equipo,
            host_id: marca.host_id,
            host: marca.host_nombre,
            tipo: marca.tipo,
            motivo: marca.motivo,
            desde_epoca: marca.desde,
            ptrace: marca.ptrace,
        })
        .collect()
}

/// ¿Hay una marca de otro equipo en este host? Devuelve la marca.
pub fn bloqueo_sync(estado: &EstadoServidor, host_id: i64) -> Option<MarcaSudo> {
    let lectura = match estado.lectura.lock() {
        Ok(lectura) => lectura,
        Err(_) => return marca_de_error(host_id, "la conexión de lectura no está disponible"),
    };
    match marcas_sudo::bloqueo_para_host(lectura.conexion(), host_id) {
        Ok(marca) => marca,
        Err(error) => marca_de_error(host_id, &format!("error leyendo MARCAS_SUDO: {error:#}")),
    }
}

/// Si no se pueden leer las marcas, se bloquea el sudo igualmente: es peor
/// mandar la contraseña a un host marcado que decir que no se pudo mirar.
fn marca_de_error(host_id: i64, motivo: &str) -> Option<MarcaSudo> {
    tracing::error!(host_id, %motivo, "no se pudieron leer las marcas de sudo: se bloquea el sudo");
    Some(MarcaSudo {
        id: 0,
        equipo_id: 0,
        equipo: "MAGI".to_string(),
        host_id,
        host_uuid: String::new(),
        host_nombre: String::new(),
        tipo: TIPO_RETENIDA.to_string(),
        motivo: marcas_sudo::sanear_motivo(motivo),
        desde: 0,
        ptrace: false,
        recibida_en: 0,
    })
}

/// Lo mismo, desde una tarea async, sin bloquear el runtime.
pub async fn bloqueo(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    host_id: i64,
) -> Option<MarcaSudo> {
    let lectura = {
        let estado_bloqueado = estado.lock().await;
        estado_bloqueado.lectura.clone()
    };
    match tokio::task::spawn_blocking(move || {
        let lectura = match lectura.lock() {
            Ok(lectura) => lectura,
            Err(_) => return marca_de_error(host_id, "la conexión de lectura no está disponible"),
        };
        match marcas_sudo::bloqueo_para_host(lectura.conexion(), host_id) {
            Ok(marca) => marca,
            Err(error) => marca_de_error(host_id, &format!("error leyendo MARCAS_SUDO: {error:#}")),
        }
    })
    .await
    {
        Ok(marca) => marca,
        Err(_) => marca_de_error(host_id, "la tarea de lectura de marcas falló"),
    }
}

/// Anota `marca_sudo_respetada` por el hilo escritor del servidor.
pub fn anotar_respetada(estado: &EstadoServidor, host_id: i64, host: &str, marca: &MarcaSudo) {
    let detalle = format!(
        "host «{host}»: {} en {} ({})",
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
    let _ = estado.bd.send(OrdenBd::Anotar {
        tipo: crate::registro::MARCA_SUDO_RESPETADA.to_string(),
        host_id: Some(host_id),
        identidad_id: None,
        detalle,
        resultado: ResultadoRegistro::Ok,
    });
}

/// Texto del bloqueo para la persona: «marcado por <equipo>: <texto>».
pub fn texto_bloqueo(marca: &MarcaSudo) -> String {
    format!("marcado por {}: {}", marca.equipo, marca.texto())
}

/// ¿Este host tiene una marca de otro equipo? Si la hay, anota
/// `marca_sudo_respetada` y devuelve el texto.
pub fn respetar(estado: &EstadoServidor, host_id: i64, host: &str) -> Option<String> {
    let marca = bloqueo_sync(estado, host_id)?;
    anotar_respetada(estado, host_id, host, &marca);
    Some(texto_bloqueo(&marca))
}

/// Igual que [`respetar`], desde una tarea async.
pub async fn respetar_async(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    host_id: i64,
    host: &str,
) -> Option<String> {
    let marca = bloqueo(estado, host_id).await?;
    let estado_bloqueado = estado.lock().await;
    anotar_respetada(&estado_bloqueado, host_id, host, &marca);
    Some(texto_bloqueo(&marca))
}

/// Convierte las marcas propias del servidor en el documento del fichero de
/// sincronización, resolviendo el uuid de cada host del inventario.
pub fn propias_documento(
    estado: &EstadoServidor,
    propias: &[MarcaSudoPropia],
) -> Vec<MarcaSudoDocumento> {
    let lectura = match estado.lectura.lock() {
        Ok(lectura) => lectura,
        Err(_) => return Vec::new(),
    };
    let mut por_id: BTreeMap<i64, String> = BTreeMap::new();
    if let Ok(mut sentencia) = lectura
        .conexion()
        .prepare("SELECT id, uuid FROM HOSTS WHERE uuid IS NOT NULL AND uuid <> ''")
    {
        if let Ok(filas) = sentencia.query_map([], |fila| {
            Ok((fila.get::<_, i64>(0)?, fila.get::<_, String>(1)?))
        }) {
            for fila in filas.flatten() {
                por_id.insert(fila.0, fila.1);
            }
        }
    }
    let mut lista: Vec<MarcaSudoDocumento> = propias
        .iter()
        .filter_map(|marca| {
            let host = por_id.get(&marca.host_id)?;
            Some(MarcaSudoDocumento {
                host: host.clone(),
                tipo: if marca.tipo == TIPO_RETENIDA {
                    TIPO_RETENIDA.to_string()
                } else {
                    TIPO_VIA_LIBRE.to_string()
                },
                motivo: marcas_sudo::sanear_motivo(&marca.motivo),
                desde: marca.desde,
                ptrace: marca.ptrace,
            })
        })
        .collect();
    lista.sort_by(|a, b| (&a.host, &a.tipo).cmp(&(&b.host, &b.tipo)));
    lista
}

/// Revisa cada segundo las marcas propias y las de otros equipos (Fase 25):
/// difunde `MarcasSudo` cuando cambia la lista y, si cambian las propias,
/// programa una pasada de sincronización agrupada 10 s, haya ventanas o no.
pub async fn revisar(estado: Arc<tokio::sync::Mutex<EstadoServidor>>) {
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let (lista, propias, toca_pasar) = {
            let estado_bloqueado = estado.lock().await;
            let lista = listar_info(&estado_bloqueado);
            let propias = estado_bloqueado.libres_agentes.marcas_sudo_propias();
            let documento = propias_documento(&estado_bloqueado, &propias);
            let cambiaron = estado_bloqueado
                .marcas_propias_ultima
                .as_ref()
                .map(|ultima| *ultima != documento)
                .unwrap_or(!documento.is_empty());
            let toca = estado_bloqueado
                .marcas_sync_desde
                .is_some_and(|desde| desde.elapsed() >= Duration::from_secs(10))
                && !estado_bloqueado.marcas_sync_en_curso;
            (lista, Some((documento, cambiaron)), toca)
        };
        let mut estado_bloqueado = estado.lock().await;
        if estado_bloqueado.marcas_sudo_ultima.as_ref() != Some(&lista) {
            estado_bloqueado.marcas_sudo_ultima = Some(lista.clone());
            if !estado_bloqueado.clientes.is_empty() {
                crate::servidor::difusion::difundir(
                    &estado_bloqueado.clientes,
                    crate::protocolo::MensajeServidor::MarcasSudo { lista },
                );
            }
        }
        if let Some((documento, cambiaron)) = propias {
            if cambiaron {
                if estado_bloqueado.marcas_propias_ultima.is_none()
                    && !documento.is_empty()
                    && !estado_bloqueado.aviso_formato_nuevo_dado
                {
                    estado_bloqueado.aviso_formato_nuevo_dado = true;
                    tracing::warn!(
                        "este equipo publica marcas de sudo: los equipos con versiones anteriores \
                         dejarán de leerlo (formato_nuevo) hasta actualizarse"
                    );
                }
                estado_bloqueado.marcas_propias_ultima = Some(documento);
                // Agrupa los cambios 10 s: el plazo empieza con el primero y
                // no se reinicia si llegan más mientras tanto.
                if estado_bloqueado.marcas_sync_desde.is_none() {
                    estado_bloqueado.marcas_sync_desde = Some(std::time::Instant::now());
                }
            }
        }
        if !toca_pasar {
            continue;
        }
        if estado_bloqueado.marcas_sync_en_curso {
            continue;
        }
        let documento = estado_bloqueado
            .marcas_propias_ultima
            .clone()
            .unwrap_or_default();
        let documento_de_la_pasada = documento.clone();
        if !estado_bloqueado.config.sincronizacion.activa() {
            estado_bloqueado.marcas_sync_desde = None;
            continue;
        }
        estado_bloqueado.marcas_sync_en_curso = true;
        let rutas = estado_bloqueado.rutas.clone();
        let config = estado_bloqueado.config.clone();
        // Instantánea del trabajo vivo: el servidor no puede dejar que una
        // pasada borre un host con sesiones o túneles vivos.
        let trabajo: Vec<(String, String)> = estado_bloqueado
            .sesiones
            .values()
            .filter_map(|sesion| {
                estado_bloqueado
                    .lectura
                    .lock()
                    .ok()
                    .and_then(|lectura| {
                        lectura
                            .conexion()
                            .query_row(
                                "SELECT uuid FROM HOSTS WHERE id = ?1",
                                rusqlite::params![sesion.host_id],
                                |fila| fila.get::<_, String>(0),
                            )
                            .ok()
                    })
                    .map(|uuid| ("host".to_string(), uuid))
            })
            .collect();
        drop(estado_bloqueado);
        let estado_tarea = estado.clone();
        tokio::spawn(async move {
            let resultado = tokio::task::spawn_blocking(move || {
                ejecutar_pasada(&rutas, &config, &documento, &trabajo)
            })
            .await;
            let fallo = match &resultado {
                Ok(Ok(())) => false,
                Ok(Err(error)) => {
                    tracing::warn!("la pasada de marcas de sudo falló: {error:#}");
                    true
                }
                Err(error) => {
                    tracing::warn!("la pasada de marcas de sudo falló: {error}");
                    true
                }
            };
            let mut estado_bloqueado = estado_tarea.lock().await;
            estado_bloqueado.marcas_sync_en_curso = false;
            // Si las marcas cambiaron mientras la pasada estaba en curso, se
            // vuelve a agrupar 10 s para no perder el cambio. Un fallo de
            // carpeta o de escritura se reintenta en la siguiente vuelta.
            let actual = estado_bloqueado
                .marcas_propias_ultima
                .clone()
                .unwrap_or_default();
            if fallo || actual != documento_de_la_pasada {
                estado_bloqueado.marcas_sync_desde = Some(std::time::Instant::now());
            } else {
                estado_bloqueado.marcas_sync_desde = None;
            }
        });
    }
}

/// Pasada de sincronización en el servidor: lee los ficheros de los demás,
/// rehace MARCAS_SUDO y escribe el fichero propio con las marcas del servidor.
/// Corre en un hilo aparte con su propia conexión a magi.db.
fn ejecutar_pasada(
    rutas: &crate::config::Rutas,
    config: &crate::config::Config,
    documento: &[MarcaSudoDocumento],
    trabajo: &[(String, String)],
) -> anyhow::Result<()> {
    use anyhow::Context as _;
    let llavero = crate::llavero::del_equipo(rutas);
    let claves = crate::sincronizacion::equipos::claves_para_leer(config, &*llavero)
        .map_err(|error| anyhow::anyhow!("leyendo la clave de sincronización: {error}"))?;
    if claves.is_empty() {
        return Ok(());
    }
    let cerrojo = crate::sincronizacion::carpeta::adquirir_cerrojo(
        rutas,
        Some(crate::sincronizacion::ESPERA_CERROJO),
    )
    .map_err(|error| anyhow::anyhow!("cerrojo de sincronización: {error:#}"))?;
    let Some(cerrojo) = cerrojo else {
        return Ok(());
    };
    let almacen = crate::almacen::abrir(&rutas.base_datos())
        .context("abriendo la base de datos para la pasada de marcas")?;
    let trabajo_vivo = |tipo: &str, uuid: &str| trabajo.iter().any(|(t, u)| t == tipo && u == uuid);
    let opciones = crate::sincronizacion::OpcionesPasada {
        politica_borrados: crate::sincronizacion::PoliticaBorrados::Aplicar,
        trabajo_vivo: &trabajo_vivo,
        marcas_sudo: documento,
        conservar_marcas_propias: false,
    };
    let resultado =
        crate::sincronizacion::pasada(almacen.conexion(), rutas, config, &claves, &opciones)?;
    match resultado.estado {
        crate::sincronizacion::EstadoPasada::AlDia
        | crate::sincronizacion::EstadoPasada::Quitado => {}
        otro => anyhow::bail!("la pasada de sincronización de las marcas no terminó: {otro:?}"),
    }
    drop(cerrojo);
    let _ = almacen.cerrar();
    Ok(())
}
