//! Inventario del móvil: consultas de solo lectura para Hosts y la ficha,
//! más el plegado de grupos (campo propio del teléfono).

use magi_nucleo::almacen::movil as movil_bd;
use magi_nucleo::almacen::versiones::Tabla;
use magi_nucleo::conexion::huellas::entradas_de_host;
use magi_nucleo::modelo::{normalizar_busqueda, UltimoEstado};

use std::time::{Duration, Instant};

use crate::api::EstadoSesion;
use crate::api::{
    AlcanceBorradoMovil, BorradoPendienteMovil, ElementoBorradoMovil, ErrorNucleo, EstadoHost,
    FichaHost, GrupoInventario, HostInventario, HuellaHost, TipoHostMovil,
};
use crate::estado::{con_almacen, EstadoNucleo};

/// Traduce el tipo de host del núcleo al DTO de UniFFI (la app no ve el tipo
/// del núcleo directamente).
pub(crate) fn tipo_a_vista(tipo: magi_nucleo::escritorio::TipoHost) -> TipoHostMovil {
    use magi_nucleo::escritorio::TipoHost;
    match tipo {
        TipoHost::Ssh => TipoHostMovil::Ssh,
        TipoHost::Rdp => TipoHostMovil::Rdp,
        TipoHost::Vnc => TipoHostMovil::Vnc,
        TipoHost::Voxl => TipoHostMovil::Voxl,
    }
}

/// Grupos del inventario con su plegado y el número de hosts.
pub fn grupos(estado: &EstadoNucleo) -> Result<Vec<GrupoInventario>, ErrorNucleo> {
    let grupos = con_almacen(estado, |almacen| movil_bd::grupos(almacen.conexion()))
        .map_err(|error| ErrorNucleo::General {
            detalle: error.to_string(),
        })?
        .map_err(|error| ErrorNucleo::General {
            detalle: format!("leyendo los grupos: {error:#}"),
        })?;
    Ok(grupos
        .into_iter()
        .filter(|grupo| !esta_pendiente(estado, "grupo", &grupo.uuid))
        .map(|grupo| GrupoInventario {
            uuid: grupo.uuid,
            nombre: grupo.nombre,
            num_hosts: grupo.hosts.min(i64::from(u32::MAX)) as u32,
            plegado: grupo.plegado,
        })
        .collect())
}

/// ¿Casa el host con una consulta ya normalizada? Es el mismo filtro que la
/// lista de Hosts de la Fase 11 (nombre, dirección, usuario, grupo y
/// etiquetas) y lo comparten Hosts y Flota.
pub(crate) fn host_coincide(host: &magi_nucleo::modelo::Host, consulta: &str) -> bool {
    if consulta.is_empty() {
        return true;
    }
    [
        normalizar_busqueda(&host.nombre),
        normalizar_busqueda(&host.direccion),
        normalizar_busqueda(host.usuario.as_deref().unwrap_or_default()),
        host.grupo_nombre
            .as_deref()
            .map(normalizar_busqueda)
            .unwrap_or_default(),
        host.etiquetas
            .iter()
            .map(|etiqueta| normalizar_busqueda(etiqueta))
            .collect::<Vec<_>>()
            .join(" "),
    ]
    .iter()
    .any(|texto| texto.contains(consulta))
}

/// Hosts con estado, sesiones abiertas y etiquetas; filtro por subcadena.
pub fn hosts(
    estado: &EstadoNucleo,
    filtro: Option<&str>,
) -> Result<Vec<HostInventario>, ErrorNucleo> {
    let hosts = con_almacen(estado, |almacen| {
        let hosts = movil_bd::hosts(almacen.conexion())?;
        let grupos = movil_bd::uuid_por_id(almacen.conexion(), Tabla::Grupos)?;
        Ok::<_, anyhow::Error>((hosts, grupos))
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("leyendo los hosts: {error:#}"),
    })?;
    let (hosts, grupos) = hosts;
    let consulta = filtro.map(normalizar_busqueda);
    let errores = estado
        .ultimo_error
        .lock()
        .map(|errores| errores.clone())
        .unwrap_or_default();
    let mut filas = Vec::new();
    for fila in hosts {
        let host = fila.host;
        if let Some(consulta) = &consulta {
            if !host_coincide(&host, consulta) {
                continue;
            }
        }
        let uuid_host = fila.uuid.clone();
        if esta_pendiente(estado, "host", &uuid_host) {
            continue;
        }
        let tipo = tipo_a_vista(host.tipo);
        let (abiertas, abriendo, _caidas) = estado.recuento_sesiones(&uuid_host);
        let estado_host = if abriendas(&estado.sesiones, &fila.uuid) {
            EstadoHost::Conectando
        } else if abiertas > 0 {
            EstadoHost::ConSesiones
        } else if host.ultimo_estado == Some(UltimoEstado::Error) {
            EstadoHost::Error
        } else {
            EstadoHost::SinSesion
        };
        let _ = abriendo;
        filas.push(HostInventario {
            uuid: uuid_host.clone(),
            nombre: host.nombre,
            direccion: host.direccion,
            puerto: u32::from(host.puerto),
            tipo,
            usuario: host.usuario.unwrap_or_default(),
            grupo_uuid: host.grupo_id.and_then(|id| grupos.get(&id).cloned()),
            etiquetas: host.etiquetas,
            estado: estado_host,
            sesiones_abiertas: abiertas as u32,
            ultimo_error: errores.get(&uuid_host).cloned(),
            ultima_conexion_en: host.ultima_conexion_en.as_deref().and_then(fecha_a_epoca),
            marcas_sudo: crate::marcas::marcas_de_host(estado, &uuid_host).unwrap_or_default(),
        });
    }
    Ok(filas)
}

/// Ficha de solo lectura de un host, con sus huellas y si hay contraseña.
pub fn ficha(estado: &EstadoNucleo, host_uuid: &str) -> Result<FichaHost, ErrorNucleo> {
    if esta_pendiente(estado, "host", host_uuid) {
        return Err(ErrorNucleo::NoEncontrado {
            detalle: format!("el host {host_uuid}"),
        });
    }
    let host_uuid_buscado = host_uuid.to_string();
    let obtenido = con_almacen(estado, move |almacen| {
        let conexion = almacen.conexion();
        let Some(host) = movil_bd::host_por_uuid(conexion, &host_uuid_buscado)? else {
            return Ok::<_, anyhow::Error>(None);
        };
        let uuids = movil_bd::uuid_por_id(conexion, Tabla::Hosts)?;
        let salto_uuid = host.salto_host_id.and_then(|id| uuids.get(&id).cloned());
        let grupos = movil_bd::uuid_por_id(conexion, Tabla::Grupos)?;
        let grupo_uuid = host.grupo_id.and_then(|id| grupos.get(&id).cloned());
        Ok::<_, anyhow::Error>(Some((host, salto_uuid, grupo_uuid)))
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("leyendo la ficha: {error:#}"),
    })?;
    let Some((host, salto_uuid, grupo_uuid)) = obtenido else {
        return Err(ErrorNucleo::NoEncontrado {
            detalle: format!("el host {host_uuid}"),
        });
    };
    let huellas = entradas_de_host(
        &estado.rutas.fichero_known_hosts(),
        &host.direccion,
        host.puerto,
    )
    .unwrap_or_default()
    .into_iter()
    .map(|(tipo, sha256)| HuellaHost { tipo, sha256 })
    .collect();
    let tiene_contrasena = estado
        .llavero
        .tiene_contrasena(&host.nombre)
        .unwrap_or(false);
    let clave_elegida = host.clave_movil_id.and_then(|id| {
        con_almacen(estado, move |almacen| {
            magi_nucleo::almacen::claves_movil::por_id(almacen.conexion(), id)
        })
        .ok()
        .and_then(|resultado| resultado.ok())
        .flatten()
    });
    Ok(FichaHost {
        uuid: host_uuid.to_string(),
        nombre: host.nombre.clone(),
        direccion: host.direccion,
        puerto: u32::from(host.puerto),
        tipo: tipo_a_vista(host.tipo),
        usuario: host.usuario.unwrap_or_default(),
        grupo_uuid,
        grupo_nombre: host.grupo_nombre.clone(),
        etiquetas: host.etiquetas.clone(),
        salto_uuid,
        salto_nombre: host.salto_nombre.clone(),
        keepalive_segundos: host.keepalive_seg,
        identidad_escritorio: host
            .identidad_ref
            .a_bd()
            .or_else(|| Some("auto".to_string())),
        huellas,
        tiene_contrasena,
        // Bloques nuevos de la ficha (Fase 14, informe §6.2): los rellena el
        // módulo de Flota; de momento su esbozo devuelve None.
        flota: crate::flota::detalle(estado, host_uuid)?,
        verificaciones: crate::flota::verificaciones(estado, host_uuid)?,
        snippet_al_conectar: crate::flota::snippet_al_conectar(estado, host_uuid)?,
        marcas_sudo: crate::marcas::marcas_de_host(estado, host_uuid)?,
        clave_movil_id: clave_elegida.as_ref().map(|clave| clave.id.to_string()),
        clave_movil_nombre: clave_elegida.as_ref().map(|clave| clave.nombre.clone()),
        portapapeles_remoto: host.portapapeles_remoto,
    })
}

/// Guarda el plegado de un grupo (campo propio del móvil).
pub fn plegar(estado: &EstadoNucleo, uuid: &str, plegado: bool) -> Result<(), ErrorNucleo> {
    let uuid_cierre = uuid.to_string();
    let encontrado = con_almacen(estado, move |almacen| {
        movil_bd::plegar_grupo(almacen.conexion(), &uuid_cierre, plegado)
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("plegando el grupo: {error:#}"),
    })?;
    if !encontrado {
        return Err(ErrorNucleo::NoEncontrado {
            detalle: format!("el grupo {uuid}"),
        });
    }
    Ok(())
}

/// ¿Hay alguna sesión abriendo en ese host?
fn abriendas(
    sesiones: &std::sync::Mutex<
        std::collections::HashMap<u64, std::sync::Arc<crate::estado::SesionViva>>,
    >,
    host_uuid: &str,
) -> bool {
    sesiones
        .lock()
        .map(|sesiones| {
            sesiones.values().any(|sesion| {
                sesion.host_uuid == host_uuid && sesion.estado() == EstadoSesion::Abriendo
            })
        })
        .unwrap_or(false)
}

/// Convierte una fecha ISO de magi.db en segundos desde la época.
pub(crate) fn fecha_a_epoca(fecha: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(fecha)
        .ok()
        .map(|fecha| fecha.timestamp())
}

// ===========================================================================
// Borrado con «Deshacer» (Fase 26)
// ===========================================================================

/// Un borrado pendiente vive en la memoria de `magi-movil` durante 10 s: si
/// Android mata la app no se borra nada.
pub struct PendienteBorrado {
    pub id: u64,
    pub elementos: Vec<ElementoBorradoMovil>,
    pub alcance: String,
    pub vence: Instant,
}

/// ¿Está ese elemento pendiente de borrado? Las listas no lo enseñan.
pub fn esta_pendiente(estado: &EstadoNucleo, tipo: &str, uuid: &str) -> bool {
    estado
        .borrados_pendientes
        .lock()
        .map(|pendientes| {
            pendientes.iter().any(|pendiente| {
                pendiente
                    .elementos
                    .iter()
                    .any(|elemento| elemento.tipo == tipo && elemento.uuid == uuid)
            })
        })
        .unwrap_or(false)
}

/// Programa una pasada a los 5 s, agrupando los cambios seguidos.
pub fn programar_pasada(estado: &EstadoNucleo) {
    let vence = chrono::Utc::now().timestamp_millis() + 5_000;
    estado
        .pasada_programada_ms
        .store(vence, std::sync::atomic::Ordering::SeqCst);
}

fn host_tiene_trabajo(estado: &EstadoNucleo, host_uuid: &str) -> bool {
    let sesiones = estado
        .sesiones
        .lock()
        .map(|sesiones| {
            sesiones
                .values()
                .any(|sesion| sesion.host_uuid == host_uuid)
        })
        .unwrap_or(false);
    if sesiones {
        return true;
    }
    estado
        .tuneles
        .lock()
        .map(|tuneles| {
            tuneles.values().any(|tunel| {
                tunel.host_uuid == host_uuid
                    && matches!(
                        tunel.estado(),
                        crate::estado::EstadoTunelVivo::Activo
                            | crate::estado::EstadoTunelVivo::Activando
                    )
            })
        })
        .unwrap_or(false)
}

fn tunel_activo(estado: &EstadoNucleo, uuid: &str) -> bool {
    estado
        .tuneles
        .lock()
        .map(|tuneles| {
            tuneles
                .get(uuid)
                .map(|tunel| {
                    matches!(
                        tunel.estado(),
                        crate::estado::EstadoTunelVivo::Activo
                            | crate::estado::EstadoTunelVivo::Activando
                    )
                })
                .unwrap_or(false)
        })
        .unwrap_or(false)
}

/// Calcula el alcance de un borrado con el núcleo.
pub fn alcance_borrado(
    estado: &EstadoNucleo,
    elementos: Vec<ElementoBorradoMovil>,
) -> Result<AlcanceBorradoMovil, ErrorNucleo> {
    crate::edicion::alcance_borrado(estado, elementos)
}

/// Deja el borrado pendiente durante 10 s con «Deshacer».
pub fn borrar(
    estado: &EstadoNucleo,
    elementos: Vec<ElementoBorradoMovil>,
) -> Result<BorradoPendienteMovil, ErrorNucleo> {
    if elementos.is_empty() {
        return Err(ErrorNucleo::EstadoInvalido {
            detalle: "no hay nada que borrar".to_string(),
        });
    }
    for elemento in &elementos {
        if elemento.tipo == "host" && host_tiene_trabajo(estado, &elemento.uuid) {
            return Err(ErrorNucleo::EstadoInvalido {
                detalle: "cierra antes sus sesiones y túneles".to_string(),
            });
        }
        if elemento.tipo == "tunel" && tunel_activo(estado, &elemento.uuid) {
            return Err(ErrorNucleo::EstadoInvalido {
                detalle: "para el túnel antes de borrarlo".to_string(),
            });
        }
    }
    let alcance = alcance_borrado(estado, elementos.clone())?;
    let id = estado.siguiente_id();
    let mut pendientes = estado
        .borrados_pendientes
        .lock()
        .map_err(|_| ErrorNucleo::General {
            detalle: "estado de borrados envenenado".to_string(),
        })?;
    pendientes.push(PendienteBorrado {
        id,
        elementos,
        alcance: alcance.resumen.clone(),
        vence: Instant::now() + Duration::from_secs(10),
    });
    Ok(BorradoPendienteMovil {
        id,
        alcance: alcance.resumen,
        segundos: 10,
    })
}

/// Deshace un borrado pendiente: el elemento vuelve igual y nada sale del
/// móvil.
pub fn deshacer_borrado(estado: &EstadoNucleo, id: u64) -> Result<(), ErrorNucleo> {
    let mut pendientes = estado
        .borrados_pendientes
        .lock()
        .map_err(|_| ErrorNucleo::General {
            detalle: "estado de borrados envenenado".to_string(),
        })?;
    let antes = pendientes.len();
    pendientes.retain(|pendiente| pendiente.id != id);
    if pendientes.len() == antes {
        return Err(ErrorNucleo::EstadoInvalido {
            detalle: "el borrado ya no se puede deshacer".to_string(),
        });
    }
    Ok(())
}

/// Aplica los borrados pendientes vencidos (o todos al pasar a segundo plano).
/// Devuelve cuántos borrados se aplicaron.
pub fn aplicar_borrados_pendientes(estado: &EstadoNucleo, todos: bool) -> Result<u32, ErrorNucleo> {
    let ahora = Instant::now();
    let listos: Vec<PendienteBorrado> = {
        let Ok(mut pendientes) = estado.borrados_pendientes.lock() else {
            return Ok(0);
        };
        let mut listos = Vec::new();
        let mut quedan = Vec::new();
        for pendiente in pendientes.drain(..) {
            if todos || pendiente.vence <= ahora {
                listos.push(pendiente);
            } else {
                quedan.push(pendiente);
            }
        }
        *pendientes = quedan;
        listos
    };
    if listos.is_empty() {
        return Ok(0);
    }
    let mut aplicados = 0u32;
    let mut error_primero: Option<ErrorNucleo> = None;
    for pendiente in listos {
        if pendiente
            .elementos
            .iter()
            .any(|elemento| elemento.tipo == "host" && host_tiene_trabajo(estado, &elemento.uuid))
        {
            if let Ok(mut pendientes) = estado.borrados_pendientes.lock() {
                pendientes.push(PendienteBorrado {
                    id: pendiente.id,
                    elementos: pendiente.elementos.clone(),
                    alcance: pendiente.alcance.clone(),
                    vence: ahora,
                });
            }
            if error_primero.is_none() {
                error_primero = Some(ErrorNucleo::EstadoInvalido {
                    detalle: "cierra antes sus sesiones y túneles".to_string(),
                });
            }
            continue;
        }
        let resultado = con_almacen(estado, {
            let elementos = pendiente.elementos.clone();
            move |almacen| {
                let conexion = almacen.conexion();
                for elemento in &elementos {
                    editar_borrar(conexion, &elemento.tipo, &elemento.uuid).map_err(|error| {
                        ErrorNucleo::General {
                            detalle: format!("{error:#}"),
                        }
                    })?;
                }
                Ok::<_, ErrorNucleo>(true)
            }
        });
        match resultado {
            Ok(Ok(_)) => {
                aplicados += 1;
                programar_pasada(estado);
            }
            Ok(Err(error)) => {
                if error_primero.is_none() {
                    error_primero = Some(error);
                }
                if let Ok(mut pendientes) = estado.borrados_pendientes.lock() {
                    // Si no se pudo aplicar (trabajo vivo), vuelve a la lista
                    // con el mismo plazo vencido para reintentar.
                    pendientes.push(PendienteBorrado {
                        id: pendiente.id,
                        elementos: pendiente.elementos.clone(),
                        alcance: pendiente.alcance.clone(),
                        vence: ahora,
                    });
                }
            }
            Err(error) => {
                if error_primero.is_none() {
                    error_primero = Some(error);
                }
            }
        }
    }
    if let Some(error) = error_primero {
        if aplicados == 0 {
            return Err(error);
        }
    }
    Ok(aplicados)
}

fn editar_borrar(
    conexion: &magi_nucleo::almacen::ConexionSqlite,
    tipo: &str,
    uuid: &str,
) -> anyhow::Result<()> {
    magi_nucleo::inventario::editar::borrar_elemento(conexion, tipo, uuid, None)
}

/// Resuelve un conflicto aplicando la acción pedida (recuperar, aceptar o
/// descartar) con las reglas de la F10. Requiere un estado envuelto en Arc para
/// programar la pasada tras recuperar o aplicar un borrado.
pub async fn resolver_conflicto(
    estado: &std::sync::Arc<EstadoNucleo>,
    id: u64,
    accion: crate::api::AccionConflictoMovil,
) -> Result<(), ErrorNucleo> {
    use crate::api::AccionConflictoMovil;
    let conflicto = con_almacen(estado, move |almacen| {
        magi_nucleo::almacen::conflictos::obtener(almacen.conexion(), id as i64)
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?
    .map_err(|e| ErrorNucleo::General {
        detalle: format!("{e:#}"),
    })?
    .ok_or_else(|| ErrorNucleo::NoEncontrado {
        detalle: format!("el conflicto {id}"),
    })?;
    match accion {
        AccionConflictoMovil::Recuperar => {
            if conflicto.tipo == magi_nucleo::almacen::conflictos::TIPO_HUELLA {
                return Err(ErrorNucleo::EstadoInvalido {
                    detalle:
                        "las huellas no se recuperan: elige la del otro equipo o mantén la tuya"
                            .to_string(),
                });
            }
            if conflicto.tipo == magi_nucleo::almacen::conflictos::TIPO_BORRADO {
                return Err(ErrorNucleo::EstadoInvalido {
                    detalle: "un borrado aplazado no se recupera: acéptalo o descártalo"
                        .to_string(),
                });
            }
            if conflicto.tipo == magi_nucleo::almacen::conflictos::TIPO_HUERFANO {
                return Err(ErrorNucleo::EstadoInvalido {
                    detalle: "un huérfano no se recupera: descártalo".to_string(),
                });
            }
            let hogar = estado.rutas.hogar.clone();
            con_almacen(estado, move |almacen| {
                magi_nucleo::sincronizacion::aplicacion::recuperar_version(
                    almacen.conexion(),
                    &conflicto,
                    &hogar,
                )
            })
            .map_err(|e| ErrorNucleo::General {
                detalle: e.to_string(),
            })?
            .map_err(|e| ErrorNucleo::EstadoInvalido {
                detalle: format!("{e:#}"),
            })?;
            programar_pasada(estado);
            Ok(())
        }
        AccionConflictoMovil::Aceptar => match conflicto.tipo.as_str() {
            magi_nucleo::almacen::conflictos::TIPO_HUELLA => {
                let ruta = estado.rutas.fichero_known_hosts();
                con_almacen(estado, move |almacen| {
                    let conexion = almacen.conexion();
                    magi_nucleo::sincronizacion::huellas::aceptar_conflicto(
                        conexion, &ruta, &conflicto,
                    )?;
                    magi_nucleo::almacen::conflictos::resolver(
                        conexion,
                        conflicto.id,
                        magi_nucleo::almacen::conflictos::RESOLUCION_ACEPTADO,
                    )
                })
                .map_err(|e| ErrorNucleo::General {
                    detalle: e.to_string(),
                })?
                .map_err(|e| ErrorNucleo::EstadoInvalido {
                    detalle: format!("{e:#}"),
                })?;
                estado.emitir_sincronizacion();
                Ok(())
            }
            magi_nucleo::almacen::conflictos::TIPO_BORRADO => {
                if conflicto.elemento_tipo == "host" && host_tiene_trabajo(estado, &conflicto.uuid)
                {
                    return Err(ErrorNucleo::EstadoInvalido {
                        detalle: "no se puede aceptar el borrado: hay trabajo vivo".to_string(),
                    });
                }
                con_almacen(estado, move |almacen| {
                    let conexion = almacen.conexion();
                    magi_nucleo::inventario::editar::borrar_elemento(
                        conexion,
                        &conflicto.elemento_tipo,
                        &conflicto.uuid,
                        None,
                    )?;
                    magi_nucleo::almacen::conflictos::resolver(
                        conexion,
                        conflicto.id,
                        magi_nucleo::almacen::conflictos::RESOLUCION_ACEPTADO,
                    )
                })
                .map_err(|e| ErrorNucleo::General {
                    detalle: e.to_string(),
                })?
                .map_err(|e| ErrorNucleo::EstadoInvalido {
                    detalle: format!("{e:#}"),
                })?;
                programar_pasada(estado);
                crate::flota::emitir_flota(estado).await;
                Ok(())
            }
            _ => Err(ErrorNucleo::EstadoInvalido {
                detalle: "ese conflicto no se acepta: recupéralo o descártalo".to_string(),
            }),
        },
        AccionConflictoMovil::Descartar => {
            con_almacen(estado, move |almacen| {
                magi_nucleo::almacen::conflictos::resolver(
                    almacen.conexion(),
                    conflicto.id,
                    magi_nucleo::almacen::conflictos::RESOLUCION_DESCARTADO,
                )
            })
            .map_err(|e| ErrorNucleo::General {
                detalle: e.to_string(),
            })?
            .map_err(|e| ErrorNucleo::EstadoInvalido {
                detalle: format!("{e:#}"),
            })?;
            estado.emitir_sincronizacion();
            Ok(())
        }
    }
}

// ===========================================================================
// Conflictos (Fase 26)
// ===========================================================================

fn cuando_epoca(fecha: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(fecha)
        .map(|fecha| fecha.timestamp())
        .unwrap_or(0)
}

fn a_conflicto_movil(
    conflicto: &magi_nucleo::almacen::conflictos::Conflicto,
    equipos: &[(String, String)],
) -> crate::api::ConflictoMovil {
    let quien_gano = conflicto.equipo_ganador.as_deref().map(|uuid| {
        equipos
            .iter()
            .find(|(otro, _)| otro == uuid)
            .map(|(_, nombre)| nombre.clone())
            .unwrap_or_else(|| uuid.to_string())
    });
    crate::api::ConflictoMovil {
        id: conflicto.id.max(0) as u64,
        tipo: conflicto.tipo.clone(),
        elemento_tipo: conflicto.elemento_tipo.clone(),
        uuid: conflicto.uuid.clone(),
        nombre: conflicto.nombre.clone(),
        quien_gano,
        cuando: cuando_epoca(&conflicto.detectado_en),
        resuelto: conflicto.resuelto_en.is_some(),
        resolucion: conflicto.resolucion.clone(),
    }
}

/// Todos los conflictos (pendientes y resueltos de los últimos 90 días).
pub fn conflictos(estado: &EstadoNucleo) -> Result<Vec<crate::api::ConflictoMovil>, ErrorNucleo> {
    let (lista, equipos) = con_almacen(estado, |almacen| {
        let conexion = almacen.conexion();
        let lista = magi_nucleo::almacen::conflictos::listar(conexion, true)?;
        let equipos: Vec<(String, String)> = magi_nucleo::almacen::equipos::listar(conexion)?
            .into_iter()
            .map(|equipo| (equipo.uuid, equipo.nombre))
            .collect();
        Ok::<_, anyhow::Error>((lista, equipos))
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?
    .map_err(|e| ErrorNucleo::General {
        detalle: format!("{e:#}"),
    })?;
    Ok(lista
        .iter()
        .map(|conflicto| a_conflicto_movil(conflicto, &equipos))
        .collect())
}

fn valor_legible(valor: Option<&serde_json::Value>) -> String {
    match valor {
        None | Some(serde_json::Value::Null) => "—".to_string(),
        Some(serde_json::Value::String(texto)) => texto.clone(),
        Some(serde_json::Value::Bool(valor)) => {
            if *valor {
                "sí".to_string()
            } else {
                "no".to_string()
            }
        }
        Some(serde_json::Value::Array(lista)) => lista
            .iter()
            .map(|elemento| valor_legible(Some(elemento)))
            .collect::<Vec<_>>()
            .join(", "),
        Some(otro) => otro.to_string(),
    }
}

/// Detalle de un conflicto con la diferencia campo a campo (si es de
/// elemento) y la explicación legible.
pub fn detalle_conflicto(
    estado: &EstadoNucleo,
    id: u64,
) -> Result<crate::api::DetalleConflictoMovil, ErrorNucleo> {
    let id_i64 = i64::try_from(id).unwrap_or(i64::MAX);
    let hogar = estado.rutas.hogar.clone();
    let Some((conflicto, equipos, actual)) = con_almacen(estado, move |almacen| {
        let conexion = almacen.conexion();
        let Some(conflicto) = magi_nucleo::almacen::conflictos::obtener(conexion, id_i64)? else {
            return Ok::<_, anyhow::Error>(None);
        };
        let equipos: Vec<(String, String)> = magi_nucleo::almacen::equipos::listar(conexion)?
            .into_iter()
            .map(|equipo| (equipo.uuid, equipo.nombre))
            .collect();
        let actual = if conflicto.tipo == magi_nucleo::almacen::conflictos::TIPO_ELEMENTO {
            magi_nucleo::sincronizacion::elementos::estado_local(conexion, &hogar)?
                .into_iter()
                .find(|candidato| {
                    candidato.uuid == conflicto.uuid
                        && candidato.tipo == conflicto.elemento_tipo
                        && candidato.contenido.is_some()
                })
                .and_then(|candidato| candidato.contenido)
        } else {
            None
        };
        Ok(Some((conflicto, equipos, actual)))
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?
    .map_err(|e| ErrorNucleo::General {
        detalle: format!("{e:#}"),
    })?
    else {
        return Err(ErrorNucleo::NoEncontrado {
            detalle: format!("el conflicto {id}"),
        });
    };
    let movil = a_conflicto_movil(&conflicto, &equipos);
    let mut diferencias = Vec::new();
    let mut recuperable = false;
    let mut aceptable = false;
    use magi_nucleo::almacen::conflictos as bd;
    let explicacion = match conflicto.tipo.as_str() {
        bd::TIPO_ELEMENTO => {
            recuperable = conflicto.version_perdedora_json.is_some();
            let texto = format!(
                "{} «{}» cambiado a la vez",
                conflicto.elemento_tipo, conflicto.nombre
            );
            if let Some(perdedora) = conflicto.version_perdedora_json.as_deref() {
                if let Ok(perdidos) = serde_json::from_str::<serde_json::Value>(perdedora) {
                    if let (Some(perdidos), Some(ganados)) = (
                        perdidos.as_object(),
                        actual.as_ref().and_then(serde_json::Value::as_object),
                    ) {
                        let mut claves: Vec<String> = perdidos.keys().cloned().collect();
                        for clave in ganados.keys() {
                            if !perdidos.contains_key(clave) {
                                claves.push(clave.clone());
                            }
                        }
                        claves.sort();
                        claves.dedup();
                        for clave in claves {
                            let mio = perdidos.get(&clave);
                            let suyo = ganados.get(&clave);
                            if mio != suyo {
                                diferencias.push(crate::api::DiferenciaCampoMovil {
                                    campo: clave,
                                    mi_version: valor_legible(mio),
                                    gano: valor_legible(suyo),
                                });
                            }
                        }
                    }
                }
            }
            texto
        }
        bd::TIPO_NOMBRE => format!(
            "{} «{} (2)»: dos elementos acabaron con el mismo nombre",
            conflicto.elemento_tipo, conflicto.nombre
        ),
        bd::TIPO_HUERFANO => format!(
            "huérfano: {} «{}» perdió su host",
            conflicto.elemento_tipo, conflicto.nombre
        ),
        bd::TIPO_BORRADO => {
            aceptable = true;
            format!(
                "borrado aplazado de {} «{}»: se aplica con «Aplicar el borrado»",
                conflicto.elemento_tipo, conflicto.nombre
            )
        }
        bd::TIPO_HUELLA => {
            aceptable = true;
            if let Some(datos) =
                magi_nucleo::sincronizacion::huellas::datos_huella_ganadora(&conflicto)
            {
                let autor = if datos.nombre.is_empty() {
                    "otro equipo".to_string()
                } else {
                    datos.nombre
                };
                diferencias.push(crate::api::DiferenciaCampoMovil {
                    campo: "huella".to_string(),
                    mi_version: "la de este móvil".to_string(),
                    gano: format!("{} {}", datos.tipo, datos.huella),
                });
                format!(
                    "huella de «{}»: {} aceptó {} {}",
                    conflicto.nombre, autor, datos.tipo, datos.huella
                )
            } else {
                format!("huella de «{}»", conflicto.nombre)
            }
        }
        _ => format!(
            "conflicto de {} «{}»",
            conflicto.elemento_tipo, conflicto.nombre
        ),
    };
    Ok(crate::api::DetalleConflictoMovil {
        conflicto: movil,
        diferencias,
        explicacion,
        recuperable,
        aceptable,
    })
}
