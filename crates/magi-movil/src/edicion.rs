//! Edición del inventario desde el móvil (Fase 26): conversión de los
//! borradores UniFFI a los tipos del núcleo, validación con las reglas del
//! escritorio y guardado en una transacción con versión y vector.

use magi_nucleo::almacen::movil as movil_bd;
use magi_nucleo::almacen::versiones::Tabla;
use magi_nucleo::almacen::{
    claves_movil as claves_bd, comprobaciones_servicio, hosts as hosts_bd, snippets as snippets_bd,
};
use magi_nucleo::deliberacion::DatosVerificaciones;
use magi_nucleo::escritorio::{OpcionesEscritorio, TipoHost};
use magi_nucleo::inventario::editar::{self, ExtrasHost};
use magi_nucleo::inventario::validar;
use magi_nucleo::modelo::{DatosHost, DatosTunel, IdentidadRef, Origen, TipoTunel};
use magi_nucleo::snippets::{DatosSnippet, Destino};

use crate::api::{
    AlcanceBorradoMovil, BorradorHostMovil, BorradorSnippetMovil, BorradorTunelMovil,
    ComprobacionServicioMovil, DatosVerificacionesMovil, ElementoBorradoMovil, ErrorCampoMovilF26,
    ErrorNucleo, EtiquetaMovil, IdentidadOpcionMovil, ResultadoEtiquetaMovil, TipoHostMovil,
    TipoTunel as TipoTunelApi, ValidacionMovil,
};
use crate::estado::{con_almacen, EstadoNucleo};

pub(crate) fn tipo_host_a_nucleo(tipo: TipoHostMovil) -> TipoHost {
    match tipo {
        TipoHostMovil::Ssh => TipoHost::Ssh,
        TipoHostMovil::Rdp => TipoHost::Rdp,
        TipoHostMovil::Vnc => TipoHost::Vnc,
        TipoHostMovil::Voxl => TipoHost::Voxl,
    }
}

fn tipo_host_a_vista(tipo: TipoHost) -> TipoHostMovil {
    crate::inventario::tipo_a_vista(tipo)
}

fn tipo_tunel_a_nucleo(tipo: TipoTunelApi) -> TipoTunel {
    match tipo {
        TipoTunelApi::Local => TipoTunel::Local,
        TipoTunelApi::Remoto => TipoTunel::Remoto,
        TipoTunelApi::Dinamico => TipoTunel::Dinamico,
    }
}

fn error(campo: &str, mensaje: impl Into<String>) -> ErrorCampoMovilF26 {
    ErrorCampoMovilF26 {
        campo: campo.to_string(),
        mensaje: mensaje.into(),
    }
}

fn a_errores_movil(
    campo: &str,
    errores: Vec<magi_nucleo::inventario::validar::ErrorCampo>,
) -> Vec<ErrorCampoMovilF26> {
    errores
        .into_iter()
        .map(|error| ErrorCampoMovilF26 {
            campo: if error.campo == "general" {
                campo.to_string()
            } else {
                error.campo
            },
            mensaje: error.mensaje,
        })
        .collect()
}

fn identificador_de_ref(texto: &str) -> IdentidadRef {
    let texto = texto.trim();
    if texto.is_empty() || texto.eq_ignore_ascii_case("auto") {
        IdentidadRef::Auto
    } else {
        IdentidadRef::desde_bd(Some(texto))
    }
}

fn ref_a_texto(identidad: &IdentidadRef) -> String {
    identidad.a_bd().unwrap_or_else(|| "auto".to_string())
}

fn datos_desde_borrador(
    estado: &EstadoNucleo,
    host_uuid: Option<&str>,
    borrador: &BorradorHostMovil,
    errores: &mut Vec<ErrorCampoMovilF26>,
) -> DatosHost {
    let tipo = tipo_host_a_nucleo(borrador.tipo);
    let grupo_id = match borrador.grupo_uuid.as_deref() {
        None | Some("") => None,
        Some(uuid) => {
            let uuid = uuid.to_string();
            let id = con_almacen(estado, move |almacen| {
                movil_bd::id_por_uuid(almacen.conexion(), Tabla::Grupos, &uuid)
            })
            .ok()
            .and_then(|resultado| resultado.ok())
            .flatten();
            if id.is_none() {
                errores.push(error("grupo", "el grupo elegido ya no existe"));
            }
            id
        }
    };
    let salto_host_id = match borrador.salto_uuid.as_deref() {
        None | Some("") => None,
        Some(uuid) => {
            let uuid = uuid.to_string();
            let id = con_almacen(estado, move |almacen| {
                movil_bd::id_por_uuid(almacen.conexion(), Tabla::Hosts, &uuid)
            })
            .ok()
            .and_then(|resultado| resultado.ok())
            .flatten();
            if id.is_none() {
                errores.push(error("salto", "el host «a través de» no existe"));
            }
            id
        }
    };
    if let Some(uuid) = borrador
        .salto_uuid
        .as_deref()
        .filter(|uuid| !uuid.is_empty())
    {
        if host_uuid == Some(uuid) {
            errores.push(error(
                "salto",
                "un host no puede saltar a través de sí mismo",
            ));
        }
    }
    let opciones = match OpcionesEscritorio::desde_json(Some(&borrador.escritorio_opciones_json)) {
        Ok(opciones) => {
            if let Err(motivo) = opciones.validar(tipo) {
                errores.push(error("escritorio_opciones", motivo));
            }
            opciones
        }
        Err(motivo) => {
            errores.push(error("escritorio_opciones", motivo));
            OpcionesEscritorio::por_defecto(tipo)
        }
    };
    let puerto = if borrador.puerto == 0 || borrador.puerto > u32::from(u16::MAX) {
        errores.push(error("puerto", "puerto fuera de rango"));
        0
    } else {
        borrador.puerto as u16
    };
    let mut datos = DatosHost {
        nombre: borrador.nombre.clone(),
        grupo_id,
        direccion: borrador.direccion.clone(),
        puerto,
        tipo,
        escritorio_dominio: borrador.escritorio_dominio.clone(),
        escritorio_opciones: opciones,
        usuario: borrador
            .usuario
            .clone()
            .map(|usuario| usuario.trim().to_string())
            .filter(|usuario| !usuario.is_empty()),
        identidad_ref: identificador_de_ref(&borrador.identidad),
        salto_host_id,
        multiplexar: borrador.multiplexar,
        keepalive_seg: borrador.keepalive_seg,
        opciones_extra: borrador.opciones_extra.clone(),
        servicios: borrador.servicios.clone(),
        etiquetas: borrador.etiquetas.clone(),
    };
    // Si el borrador trae el puerto 0 por el error ya anotado, no se duplica.
    if puerto == 0 && errores.iter().any(|error| error.campo == "puerto") {
        datos.puerto = 1;
    }
    datos
}

fn verificar_extras(
    estado: &EstadoNucleo,
    host_uuid: Option<&str>,
    borrador: &BorradorHostMovil,
    datos: &DatosHost,
    errores: &mut Vec<ErrorCampoMovilF26>,
) -> Option<DatosVerificaciones> {
    if let Some(verificaciones) = &borrador.verificaciones {
        let datos_verif = DatosVerificaciones {
            salud: verificaciones.salud,
            backup: verificaciones.backup,
            backup_ruta: verificaciones.backup_ruta.clone(),
            backup_patron: verificaciones.backup_patron.clone(),
            tests: verificaciones.tests,
            tests_comando: verificaciones.tests_comando.clone(),
        };
        if !datos.tipo.es_ssh() && datos_verif.alguna_activa() {
            errores.push(error(
                "verificaciones",
                "solo los hosts SSH tienen verificaciones",
            ));
        }
        for extra in validar::validar_verificaciones_campos(&datos_verif) {
            errores.push(error(&extra.campo, extra.mensaje));
        }
        if let Some(uuid) = borrador
            .snippet_al_conectar_uuid
            .as_deref()
            .filter(|u| !u.is_empty())
        {
            let uuid = uuid.to_string();
            let existe = con_almacen(estado, move |almacen| {
                movil_bd::id_por_uuid(almacen.conexion(), Tabla::Snippets, &uuid)
            })
            .ok()
            .and_then(|resultado| resultado.ok())
            .flatten()
            .is_some();
            if !existe {
                errores.push(error(
                    "snippet_al_conectar",
                    "el snippet elegido ya no existe",
                ));
            }
        }
        if borrador.sesiones_persistentes && !datos.tipo.es_ssh() {
            errores.push(error(
                "sesiones_persistentes",
                "solo los hosts SSH pueden ser sesiones persistentes",
            ));
        }
        let _ = host_uuid;
        Some(datos_verif)
    } else {
        if let Some(uuid) = borrador
            .snippet_al_conectar_uuid
            .as_deref()
            .filter(|u| !u.is_empty())
        {
            let uuid = uuid.to_string();
            let existe = con_almacen(estado, move |almacen| {
                movil_bd::id_por_uuid(almacen.conexion(), Tabla::Snippets, &uuid)
            })
            .ok()
            .and_then(|resultado| resultado.ok())
            .flatten()
            .is_some();
            if !existe {
                errores.push(error(
                    "snippet_al_conectar",
                    "el snippet elegido ya no existe",
                ));
            }
        }
        if borrador.sesiones_persistentes && !datos.tipo.es_ssh() {
            errores.push(error(
                "sesiones_persistentes",
                "solo los hosts SSH pueden ser sesiones persistentes",
            ));
        }
        None
    }
}

fn validar_clave_movil(
    estado: &EstadoNucleo,
    borrador: &BorradorHostMovil,
    errores: &mut Vec<ErrorCampoMovilF26>,
) {
    if let Some(clave) = borrador.clave_movil_id.as_deref().filter(|c| !c.is_empty()) {
        let clave = clave.to_string();
        let existe = con_almacen(estado, move |almacen| {
            let conexion = almacen.conexion();
            if let Ok(id) = clave.parse::<i64>() {
                claves_bd::por_id(conexion, id).map(|c| c.is_some())
            } else {
                claves_bd::por_nombre(conexion, &clave).map(|c| c.is_some())
            }
        })
        .ok()
        .and_then(|resultado| resultado.ok())
        .unwrap_or(false);
        if !existe {
            errores.push(error("clave_movil", "la clave elegida ya no existe"));
        }
    }
}

/// Valida un borrador de host con las reglas del escritorio, devolviendo un
/// error por campo.
pub fn validar_host(
    estado: &EstadoNucleo,
    uuid: Option<&str>,
    borrador: &BorradorHostMovil,
) -> Result<Vec<ErrorCampoMovilF26>, ErrorNucleo> {
    let mut errores = Vec::new();
    let datos = datos_desde_borrador(estado, uuid, borrador, &mut errores);
    let host_id = match uuid {
        Some(uuid) => {
            let uuid = uuid.to_string();
            con_almacen(estado, move |almacen| {
                movil_bd::id_por_uuid(almacen.conexion(), Tabla::Hosts, &uuid)
            })
            .map_err(|e| ErrorNucleo::General {
                detalle: e.to_string(),
            })?
            .map_err(|e| ErrorNucleo::General {
                detalle: format!("{e:#}"),
            })?
        }
        None => None,
    };
    if uuid.is_some() && host_id.is_none() {
        return Err(ErrorNucleo::NoEncontrado {
            detalle: format!("el host {}", uuid.unwrap_or_default()),
        });
    }
    let mut datos_validacion = datos.clone();
    let nucleo_errores = con_almacen(estado, move |almacen| {
        validar::validar_host(almacen.conexion(), host_id, &mut datos_validacion)
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?;
    for mut error in nucleo_errores {
        // El móvil usa el texto de la especificación para el nombre repetido.
        if error.campo == "nombre" && error.mensaje.starts_with("ya existe un host con el nombre") {
            error.mensaje = format!("ya hay un host {}", borrador.nombre.trim());
        }
        if errores
            .iter()
            .any(|previo| previo.campo == error.campo && previo.mensaje == error.mensaje)
        {
            continue;
        }
        errores.push(ErrorCampoMovilF26 {
            campo: error.campo,
            mensaje: error.mensaje,
        });
    }
    let verificaciones = verificar_extras(estado, uuid, borrador, &datos, &mut errores);
    let _ = verificaciones;
    validar_clave_movil(estado, borrador, &mut errores);
    Ok(errores)
}

/// Borrador de un host nuevo con los valores por defecto del escritorio.
pub fn borrador_host_nuevo(tipo: TipoHostMovil) -> BorradorHostMovil {
    let tipo_nucleo = tipo_host_a_nucleo(tipo);
    BorradorHostMovil {
        nombre: String::new(),
        direccion: String::new(),
        puerto: u32::from(tipo_nucleo.puerto_por_defecto()),
        tipo,
        usuario: None,
        escritorio_dominio: None,
        escritorio_opciones_json: OpcionesEscritorio::por_defecto(tipo_nucleo).a_json(),
        identidad: "auto".to_string(),
        salto_uuid: None,
        grupo_uuid: None,
        multiplexar: false,
        keepalive_seg: Some(30),
        opciones_extra: String::new(),
        servicios: String::new(),
        etiquetas: Vec::new(),
        verificaciones: Some(DatosVerificacionesMovil {
            salud: false,
            backup: false,
            backup_ruta: None,
            backup_patron: None,
            tests: false,
            tests_comando: None,
        }),
        snippet_al_conectar_uuid: None,
        sesiones_persistentes: false,
        clave_movil_id: None,
        portapapeles_remoto: false,
    }
}

/// Borrador de un host existente para abrir la ficha de edición.
pub fn borrador_host(estado: &EstadoNucleo, uuid: &str) -> Result<BorradorHostMovil, ErrorNucleo> {
    if crate::inventario::esta_pendiente(estado, "host", uuid) {
        return Err(ErrorNucleo::NoEncontrado {
            detalle: format!("el host {uuid}"),
        });
    }
    let uuid_busqueda = uuid.to_string();
    let datos = con_almacen(estado, move |almacen| {
        let conexion = almacen.conexion();
        let Some(host) = movil_bd::host_por_uuid(conexion, &uuid_busqueda)? else {
            return Ok::<_, anyhow::Error>(None);
        };
        let hosts = movil_bd::uuid_por_id(conexion, Tabla::Hosts)?;
        let grupos = movil_bd::uuid_por_id(conexion, Tabla::Grupos)?;
        let snippets = movil_bd::uuid_por_id(conexion, Tabla::Snippets)?;
        let salto_uuid = host.salto_host_id.and_then(|id| hosts.get(&id).cloned());
        let grupo_uuid = host.grupo_id.and_then(|id| grupos.get(&id).cloned());
        let snippet_uuid = host
            .snippet_al_conectar_id
            .and_then(|id| snippets.get(&id).cloned());
        let verificaciones = almacen.verificaciones_de_host(host.id)?;
        let comprobaciones = almacen.comprobaciones_de_host(host.id)?;
        let _ = comprobaciones;
        let clave_id = host.clave_movil_id.map(|id| id.to_string());
        Ok(Some((
            host,
            salto_uuid,
            grupo_uuid,
            snippet_uuid,
            verificaciones,
            clave_id,
        )))
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?
    .map_err(|e| ErrorNucleo::General {
        detalle: format!("{e:#}"),
    })?;
    let Some((host, salto_uuid, grupo_uuid, snippet_uuid, verificaciones, clave_id)) = datos else {
        return Err(ErrorNucleo::NoEncontrado {
            detalle: format!("el host {uuid}"),
        });
    };
    Ok(BorradorHostMovil {
        nombre: host.nombre.clone(),
        direccion: host.direccion.clone(),
        puerto: u32::from(host.puerto),
        tipo: tipo_host_a_vista(host.tipo),
        usuario: host.usuario.clone(),
        escritorio_dominio: host.escritorio_dominio.clone(),
        escritorio_opciones_json: host.escritorio_opciones.a_json(),
        identidad: ref_a_texto(&host.identidad_ref),
        salto_uuid,
        grupo_uuid,
        multiplexar: host.multiplexar,
        keepalive_seg: host.keepalive_seg,
        opciones_extra: host.opciones_extra.clone(),
        servicios: host.servicios.clone(),
        etiquetas: host.etiquetas.clone(),
        verificaciones: verificaciones.map(|v| DatosVerificacionesMovil {
            salud: v.salud,
            backup: v.backup,
            backup_ruta: v.backup_ruta,
            backup_patron: v.backup_patron,
            tests: v.tests,
            tests_comando: v.tests_comando,
        }),
        snippet_al_conectar_uuid: snippet_uuid,
        sesiones_persistentes: host.sesiones_persistentes,
        clave_movil_id: clave_id,
        portapapeles_remoto: host.portapapeles_remoto,
    })
}

fn interpretar_error_validacion(errores: Vec<ErrorCampoMovilF26>) -> Option<ErrorNucleo> {
    errores
        .into_iter()
        .next()
        .map(|error| ErrorNucleo::EstadoInvalido {
            detalle: format!("{}: {}", error.campo, error.mensaje),
        })
}

fn guardar_host_interno(
    estado: &EstadoNucleo,
    uuid: Option<&str>,
    borrador: &BorradorHostMovil,
) -> Result<String, ErrorNucleo> {
    let errores = validar_host(estado, uuid, borrador)?;
    if let Some(error) = interpretar_error_validacion(errores) {
        return Err(error);
    }
    let mut sin_errores = Vec::new();
    let datos = datos_desde_borrador(estado, uuid, borrador, &mut sin_errores);
    let verificaciones = borrador
        .verificaciones
        .as_ref()
        .map(|v| DatosVerificaciones {
            salud: v.salud,
            backup: v.backup,
            backup_ruta: v.backup_ruta.clone(),
            backup_patron: v.backup_patron.clone(),
            tests: v.tests,
            tests_comando: v.tests_comando.clone(),
        });
    let uuid_guardado = con_almacen(estado, {
        let borrador = borrador.clone();
        let uuid = uuid.map(str::to_string);
        move |almacen| {
            let conexion = almacen.conexion();
            let extras = ExtrasHost {
                verificaciones: verificaciones.as_ref(),
                snippet_al_conectar: Some(
                    borrador
                        .snippet_al_conectar_uuid
                        .as_deref()
                        .filter(|u| !u.is_empty()),
                ),
                sesiones_persistentes: Some(borrador.sesiones_persistentes),
            };
            let id =
                editar::guardar_host(conexion, uuid.as_deref(), &datos, &extras, Origen::Manual)?;
            if let Some(clave) = borrador.clave_movil_id.as_deref().filter(|c| !c.is_empty()) {
                let clave_id = if let Ok(id) = clave.parse::<i64>() {
                    claves_bd::por_id(conexion, id)?.map(|c| c.id)
                } else {
                    claves_bd::por_nombre(conexion, clave)?.map(|c| c.id)
                };
                hosts_bd::fijar_clave_movil(conexion, id, clave_id)?;
            } else {
                hosts_bd::fijar_clave_movil(conexion, id, None)?;
            }
            hosts_bd::fijar_portapapeles_remoto(conexion, id, borrador.portapapeles_remoto)?;
            let uuid = movil_bd::uuid_por_id(conexion, Tabla::Hosts)?
                .get(&id)
                .cloned()
                .unwrap_or_default();
            Ok::<_, anyhow::Error>(uuid)
        }
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?
    .map_err(|e| ErrorNucleo::General {
        detalle: format!("{e:#}"),
    })?;
    crate::inventario::programar_pasada(estado);
    Ok(uuid_guardado)
}

pub fn crear_host(
    estado: &EstadoNucleo,
    borrador: BorradorHostMovil,
) -> Result<String, ErrorNucleo> {
    guardar_host_interno(estado, None, &borrador)
}

pub fn editar_host(
    estado: &EstadoNucleo,
    uuid: String,
    borrador: BorradorHostMovil,
) -> Result<(), ErrorNucleo> {
    guardar_host_interno(estado, Some(&uuid), &borrador)?;
    Ok(())
}

/// Valida un borrador de snippet con las reglas del escritorio.
pub fn datos_snippet_desde_borrador(
    estado: &EstadoNucleo,
    borrador: &BorradorSnippetMovil,
    errores: &mut Vec<ErrorCampoMovilF26>,
) -> DatosSnippet {
    let mut destinos = Vec::new();
    for etiqueta in &borrador.etiquetas_destino {
        let etiqueta = etiqueta.trim().to_lowercase();
        if !etiqueta.is_empty() {
            destinos.push(Destino::Etiqueta(etiqueta));
        }
    }
    for uuid in &borrador.hosts_destino {
        let uuid_buscado = uuid.clone();
        let host = con_almacen(estado, move |almacen| {
            let conexion = almacen.conexion();
            let Some(id) = movil_bd::id_por_uuid(conexion, Tabla::Hosts, &uuid_buscado)? else {
                return Ok::<_, anyhow::Error>(None);
            };
            let host = hosts_bd::obtener(conexion, id)?;
            Ok(Some((id, host.nombre)))
        })
        .ok()
        .and_then(|resultado| resultado.ok())
        .flatten();
        match host {
            Some((id, nombre)) => destinos.push(Destino::Host { id, nombre }),
            None => errores.push(error(
                "destinos",
                format!("el host {uuid} del snippet ya no existe"),
            )),
        }
    }
    DatosSnippet {
        nombre: borrador.nombre.clone(),
        comando: borrador.comando.clone(),
        descripcion: borrador.descripcion.clone(),
        etiquetas: borrador.etiquetas.clone(),
        critico: borrador.critico,
        timeout_seg: borrador.timeout_seg,
        parar_al_fallo: borrador.parar_al_fallo,
        destinos,
    }
}

pub fn validar_snippet(
    estado: &EstadoNucleo,
    uuid: Option<&str>,
    borrador: &BorradorSnippetMovil,
) -> Result<Vec<ErrorCampoMovilF26>, ErrorNucleo> {
    let mut extra = Vec::new();
    let datos = datos_snippet_desde_borrador(estado, borrador, &mut extra);
    let id = match uuid {
        Some(uuid) => {
            let uuid = uuid.to_string();
            con_almacen(estado, move |almacen| {
                movil_bd::id_por_uuid(almacen.conexion(), Tabla::Snippets, &uuid)
            })
            .map_err(|e| ErrorNucleo::General {
                detalle: e.to_string(),
            })?
            .map_err(|e| ErrorNucleo::General {
                detalle: format!("{e:#}"),
            })?
        }
        None => None,
    };
    let errores = con_almacen(estado, move |almacen| {
        validar::validar_snippet(almacen.conexion(), id, &datos)
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?;
    let mut lista = extra;
    lista.extend(a_errores_movil("snippet", errores));
    Ok(lista)
}

pub fn crear_snippet(
    estado: &EstadoNucleo,
    borrador: BorradorSnippetMovil,
) -> Result<String, ErrorNucleo> {
    let errores = validar_snippet(estado, None, &borrador)?;
    if let Some(error) = interpretar_error_validacion(errores) {
        return Err(error);
    }
    let mut sin_errores = Vec::new();
    let datos = datos_snippet_desde_borrador(estado, &borrador, &mut sin_errores);
    let uuid = con_almacen(estado, move |almacen| {
        editar::guardar_snippet(almacen.conexion(), None, &datos)
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?
    .map_err(|e| ErrorNucleo::General {
        detalle: format!("{e:#}"),
    })?;
    crate::inventario::programar_pasada(estado);
    Ok(uuid)
}

pub fn editar_snippet(
    estado: &EstadoNucleo,
    uuid: String,
    borrador: BorradorSnippetMovil,
) -> Result<(), ErrorNucleo> {
    let errores = validar_snippet(estado, Some(&uuid), &borrador)?;
    if let Some(error) = interpretar_error_validacion(errores) {
        return Err(error);
    }
    let mut sin_errores = Vec::new();
    let datos = datos_snippet_desde_borrador(estado, &borrador, &mut sin_errores);
    con_almacen(estado, move |almacen| {
        editar::guardar_snippet(almacen.conexion(), Some(&uuid), &datos)
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?
    .map_err(|e| ErrorNucleo::General {
        detalle: format!("{e:#}"),
    })?;
    crate::inventario::programar_pasada(estado);
    Ok(())
}

pub fn borrador_snippet(
    estado: &EstadoNucleo,
    uuid: &str,
) -> Result<BorradorSnippetMovil, ErrorNucleo> {
    let uuid_busqueda = uuid.to_string();
    let datos = con_almacen(estado, move |almacen| {
        let conexion = almacen.conexion();
        let Some(id) = movil_bd::id_por_uuid(conexion, Tabla::Snippets, &uuid_busqueda)? else {
            return Ok::<_, anyhow::Error>(None);
        };
        let snippet = snippets_bd::obtener(conexion, id)?;
        let hosts = movil_bd::uuid_por_id(conexion, Tabla::Hosts)?;
        let mut etiquetas_destino = Vec::new();
        let mut hosts_destino = Vec::new();
        for destino in &snippet.destinos {
            match destino {
                Destino::Etiqueta(etiqueta) => etiquetas_destino.push(etiqueta.clone()),
                Destino::Host { id, .. } => {
                    if let Some(uuid) = hosts.get(id) {
                        hosts_destino.push(uuid.clone());
                    }
                }
            }
        }
        Ok(Some(BorradorSnippetMovil {
            nombre: snippet.nombre,
            comando: snippet.comando,
            descripcion: snippet.descripcion,
            etiquetas: snippet.etiquetas,
            critico: snippet.critico,
            timeout_seg: snippet.timeout_seg,
            parar_al_fallo: snippet.parar_al_fallo,
            etiquetas_destino,
            hosts_destino,
        }))
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?
    .map_err(|e| ErrorNucleo::General {
        detalle: format!("{e:#}"),
    })?;
    datos.ok_or_else(|| ErrorNucleo::NoEncontrado {
        detalle: format!("el snippet {uuid}"),
    })
}

fn datos_tunel_desde_borrador(
    estado: &EstadoNucleo,
    borrador: &BorradorTunelMovil,
    errores: &mut Vec<ErrorCampoMovilF26>,
) -> DatosTunel {
    let host_id = {
        let uuid = borrador.host_uuid.clone();
        con_almacen(estado, move |almacen| {
            movil_bd::id_por_uuid(almacen.conexion(), Tabla::Hosts, &uuid)
        })
        .ok()
        .and_then(|resultado| resultado.ok())
        .flatten()
    };
    if host_id.is_none() {
        errores.push(error("host", "el host del túnel no existe"));
    }
    DatosTunel {
        host_id: host_id.unwrap_or(0),
        nombre: borrador.nombre.clone(),
        tipo: tipo_tunel_a_nucleo(borrador.tipo),
        escucha: borrador.escucha.clone(),
        destino: borrador.destino.clone(),
        automatico: borrador.automatico,
    }
}

pub fn validar_tunel(
    estado: &EstadoNucleo,
    uuid: Option<&str>,
    borrador: &BorradorTunelMovil,
) -> Result<ValidacionMovil, ErrorNucleo> {
    let mut extra = Vec::new();
    let datos = datos_tunel_desde_borrador(estado, borrador, &mut extra);
    let id = match uuid {
        Some(uuid) => {
            let uuid = uuid.to_string();
            con_almacen(estado, move |almacen| {
                movil_bd::id_por_uuid(almacen.conexion(), Tabla::Tuneles, &uuid)
            })
            .map_err(|e| ErrorNucleo::General {
                detalle: e.to_string(),
            })?
            .map_err(|e| ErrorNucleo::General {
                detalle: format!("{e:#}"),
            })?
        }
        None => None,
    };
    let (errores, avisos) = con_almacen(estado, move |almacen| {
        validar::validar_tunel(almacen.conexion(), id, &datos)
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?;
    let mut lista = extra;
    lista.extend(a_errores_movil("tunel", errores));
    Ok(ValidacionMovil {
        errores: lista,
        avisos,
    })
}

pub fn crear_tunel(
    estado: &EstadoNucleo,
    borrador: BorradorTunelMovil,
) -> Result<String, ErrorNucleo> {
    let validacion = validar_tunel(estado, None, &borrador)?;
    if let Some(error) = interpretar_error_validacion(validacion.errores) {
        return Err(error);
    }
    let mut sin_errores = Vec::new();
    let datos = datos_tunel_desde_borrador(estado, &borrador, &mut sin_errores);
    let (uuid, _) = con_almacen(estado, move |almacen| {
        editar::guardar_tunel(almacen.conexion(), None, &datos)
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?
    .map_err(|e| ErrorNucleo::General {
        detalle: format!("{e:#}"),
    })?;
    crate::inventario::programar_pasada(estado);
    Ok(uuid)
}

/// Edita un túnel. Devuelve avisos (por ejemplo, si estaba activo y el cambio
/// vale en su próxima activación, o si la escucha no es 127.0.0.1).
pub fn editar_tunel(
    estado: &EstadoNucleo,
    uuid: String,
    borrador: BorradorTunelMovil,
) -> Result<Vec<String>, ErrorNucleo> {
    let mut validacion = validar_tunel(estado, Some(&uuid), &borrador)?;
    if let Some(error) = interpretar_error_validacion(validacion.errores) {
        return Err(error);
    }
    let activo = estado
        .tuneles
        .lock()
        .map(|tuneles| {
            tuneles
                .get(&uuid)
                .map(|tunel| {
                    matches!(
                        tunel.estado(),
                        crate::estado::EstadoTunelVivo::Activo
                            | crate::estado::EstadoTunelVivo::Activando
                    )
                })
                .unwrap_or(false)
        })
        .unwrap_or(false);
    if activo {
        validacion
            .avisos
            .push("el túnel está activo: el cambio vale en su próxima activación".to_string());
    }
    let mut sin_errores = Vec::new();
    let datos = datos_tunel_desde_borrador(estado, &borrador, &mut sin_errores);
    con_almacen(estado, move |almacen| {
        editar::guardar_tunel(almacen.conexion(), Some(&uuid), &datos)
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?
    .map_err(|e| ErrorNucleo::General {
        detalle: format!("{e:#}"),
    })?;
    crate::inventario::programar_pasada(estado);
    Ok(validacion.avisos)
}

pub fn etiquetas(estado: &EstadoNucleo) -> Result<Vec<EtiquetaMovil>, ErrorNucleo> {
    let lista = con_almacen(estado, |almacen| editar::etiquetas(almacen.conexion()))
        .map_err(|e| ErrorNucleo::General {
            detalle: e.to_string(),
        })?
        .map_err(|e| ErrorNucleo::General {
            detalle: format!("{e:#}"),
        })?;
    Ok(lista
        .into_iter()
        .map(|etiqueta| EtiquetaMovil {
            nombre: etiqueta.nombre,
            hosts: etiqueta.hosts.min(u32::MAX as usize) as u32,
            snippets: etiqueta.snippets.min(u32::MAX as usize) as u32,
        })
        .collect())
}

fn resultado_etiqueta(
    estado: &EstadoNucleo,
    resultado: magi_nucleo::inventario::editar::ResultadoEtiqueta,
) -> ResultadoEtiquetaMovil {
    let _ = estado;
    ResultadoEtiquetaMovil {
        hosts: resultado.hosts.min(u32::MAX as usize) as u32,
        snippets: resultado.snippets.min(u32::MAX as usize) as u32,
        aviso_sin_agentes: resultado.aviso_sin_agentes,
    }
}

pub fn renombrar_etiqueta(
    estado: &EstadoNucleo,
    vieja: String,
    nueva: String,
) -> Result<ResultadoEtiquetaMovil, ErrorNucleo> {
    let resultado = con_almacen(estado, move |almacen| {
        editar::renombrar_etiqueta(almacen.conexion(), &vieja, &nueva)
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?
    .map_err(|e| ErrorNucleo::General {
        detalle: format!("{e:#}"),
    })?;
    crate::inventario::programar_pasada(estado);
    Ok(resultado_etiqueta(estado, resultado))
}

pub fn quitar_etiqueta(
    estado: &EstadoNucleo,
    nombre: String,
) -> Result<ResultadoEtiquetaMovil, ErrorNucleo> {
    let resultado = con_almacen(estado, move |almacen| {
        editar::quitar_etiqueta(almacen.conexion(), &nombre)
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?
    .map_err(|e| ErrorNucleo::General {
        detalle: format!("{e:#}"),
    })?;
    crate::inventario::programar_pasada(estado);
    Ok(resultado_etiqueta(estado, resultado))
}

pub fn crear_grupo(estado: &EstadoNucleo, nombre: String) -> Result<String, ErrorNucleo> {
    let uuid = con_almacen(estado, move |almacen| {
        editar::crear_grupo(almacen.conexion(), &nombre)
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?
    .map_err(|e| ErrorNucleo::General {
        detalle: format!("{e:#}"),
    })?;
    crate::inventario::programar_pasada(estado);
    Ok(uuid)
}

pub fn renombrar_grupo(
    estado: &EstadoNucleo,
    uuid: String,
    nombre: String,
) -> Result<(), ErrorNucleo> {
    con_almacen(estado, move |almacen| {
        editar::renombrar_grupo(almacen.conexion(), &uuid, &nombre)
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?
    .map_err(|e| ErrorNucleo::General {
        detalle: format!("{e:#}"),
    })?;
    crate::inventario::programar_pasada(estado);
    Ok(())
}

pub fn ordenar_grupos(estado: &EstadoNucleo, orden: Vec<String>) -> Result<(), ErrorNucleo> {
    con_almacen(estado, move |almacen| {
        editar::ordenar_grupos(almacen.conexion(), &orden)
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?
    .map_err(|e| ErrorNucleo::General {
        detalle: format!("{e:#}"),
    })?;
    crate::inventario::programar_pasada(estado);
    Ok(())
}

pub fn mover_a_grupo(
    estado: &EstadoNucleo,
    hosts: Vec<String>,
    grupo: Option<String>,
) -> Result<(), ErrorNucleo> {
    con_almacen(estado, move |almacen| {
        editar::mover_hosts_a_grupo(almacen.conexion(), &hosts, grupo.as_deref())
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?
    .map_err(|e| ErrorNucleo::General {
        detalle: format!("{e:#}"),
    })?;
    crate::inventario::programar_pasada(estado);
    Ok(())
}

pub fn etiquetar(
    estado: &EstadoNucleo,
    hosts: Vec<String>,
    poner: Vec<String>,
    quitar: Vec<String>,
) -> Result<(), ErrorNucleo> {
    con_almacen(estado, move |almacen| {
        editar::etiquetar_hosts(almacen.conexion(), &hosts, &poner, &quitar)
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?
    .map_err(|e| ErrorNucleo::General {
        detalle: format!("{e:#}"),
    })?;
    crate::inventario::programar_pasada(estado);
    Ok(())
}

pub fn guardar_comprobacion(
    estado: &EstadoNucleo,
    host_uuid: String,
    objetivo_tipo: String,
    objetivo: String,
    comando: String,
) -> Result<(), ErrorNucleo> {
    con_almacen(estado, move |almacen| {
        editar::guardar_comprobacion(
            almacen.conexion(),
            &host_uuid,
            &objetivo_tipo,
            &objetivo,
            &comando,
        )
        .map(|_| ())
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?
    .map_err(|e| ErrorNucleo::General {
        detalle: format!("{e:#}"),
    })?;
    crate::inventario::programar_pasada(estado);
    Ok(())
}

pub fn borrar_comprobacion(
    estado: &EstadoNucleo,
    host_uuid: String,
    objetivo_tipo: String,
    objetivo: String,
) -> Result<(), ErrorNucleo> {
    con_almacen(estado, move |almacen| {
        editar::borrar_comprobacion(almacen.conexion(), &host_uuid, &objetivo_tipo, &objetivo)
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?
    .map_err(|e| ErrorNucleo::General {
        detalle: format!("{e:#}"),
    })?;
    crate::inventario::programar_pasada(estado);
    Ok(())
}

pub fn comprobaciones_de_host(
    estado: &EstadoNucleo,
    host_uuid: String,
) -> Result<Vec<ComprobacionServicioMovil>, ErrorNucleo> {
    let lista = con_almacen(estado, move |almacen| {
        let conexion = almacen.conexion();
        let Some(host_id) = movil_bd::id_por_uuid(conexion, Tabla::Hosts, &host_uuid)? else {
            return Ok(Vec::new());
        };
        let comprobaciones = comprobaciones_servicio::de_host(conexion, host_id)?;
        Ok::<_, anyhow::Error>(
            comprobaciones
                .into_iter()
                .map(|comprobacion| ComprobacionServicioMovil {
                    uuid: comprobacion.uuid.unwrap_or_default(),
                    host_uuid: host_uuid.clone(),
                    objetivo_tipo: comprobacion.objetivo.tipo.texto().to_string(),
                    objetivo: comprobacion.objetivo.nombre,
                    comando: comprobacion.comando,
                })
                .collect(),
        )
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?
    .map_err(|e| ErrorNucleo::General {
        detalle: format!("{e:#}"),
    })?;
    Ok(lista)
}

/// Identidades del escritorio que se pueden elegir en la ficha del móvil, más
/// «auto» y las dos formas de contraseña. Las revocadas no se ofrecen.
pub fn identidades_disponibles(
    estado: &EstadoNucleo,
) -> Result<Vec<IdentidadOpcionMovil>, ErrorNucleo> {
    let lista = con_almacen(estado, |almacen| {
        magi_nucleo::almacen::identidades::listar(almacen.conexion(), false)
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?
    .map_err(|e| ErrorNucleo::General {
        detalle: format!("{e:#}"),
    })?;
    let mut opciones = vec![
        IdentidadOpcionMovil {
            valor: "auto".to_string(),
            etiqueta: "auto".to_string(),
        },
        IdentidadOpcionMovil {
            valor: "contrasena".to_string(),
            etiqueta: "contraseña · se pide al conectar".to_string(),
        },
        IdentidadOpcionMovil {
            valor: "contrasena:llavero".to_string(),
            etiqueta: "contraseña · llavero del sistema".to_string(),
        },
    ];
    for identidad in lista {
        let valor = match identidad.origen {
            magi_nucleo::modelo::OrigenIdentidad::Agente
            | magi_nucleo::modelo::OrigenIdentidad::Token => {
                format!("agente:{}", identidad.huella)
            }
            magi_nucleo::modelo::OrigenIdentidad::Fichero => {
                format!("fichero:{}", identidad.ruta.unwrap_or_default())
            }
        };
        opciones.push(IdentidadOpcionMovil {
            etiqueta: format!(
                "{} · {} · {}",
                identidad.alias,
                identidad.tipo,
                identidad.origen.como_texto()
            ),
            valor,
        });
    }
    Ok(opciones)
}

/// Alcance de un borrado para la confirmación, calculado por el núcleo.
pub fn alcance_borrado(
    estado: &EstadoNucleo,
    elementos: Vec<ElementoBorradoMovil>,
) -> Result<AlcanceBorradoMovil, ErrorNucleo> {
    let mut pares = Vec::new();
    let mut aviso_sin_agentes = false;
    for elemento in &elementos {
        if elemento.tipo == "etiqueta"
            && elemento.uuid.trim().to_lowercase()
                == magi_nucleo::almacen::agentes::ETIQUETA_SIN_AGENTES
        {
            aviso_sin_agentes = true;
        }
        pares.push((elemento.tipo.clone(), elemento.uuid.clone()));
    }
    let resumen = con_almacen(estado, move |almacen| {
        editar::alcance_borrado(almacen.conexion(), &pares)
    })
    .map_err(|e| ErrorNucleo::General {
        detalle: e.to_string(),
    })?
    .map_err(|e| ErrorNucleo::General {
        detalle: format!("{e:#}"),
    })?;
    Ok(AlcanceBorradoMovil {
        resumen: resumen.clone(),
        elementos: if resumen.is_empty() {
            Vec::new()
        } else {
            resumen.split(" · ").map(str::to_string).collect()
        },
        aviso_sin_agentes,
    })
}
