//! Pasada de sincronización del móvil escritor (Fase 26): es la pasada del
//! escritorio sobre una carpeta inyectada (SAF), con copia previa, umbral de
//! borrados masivos, todos los conflictos y exportación de su propio fichero.
//!
//! Reutiliza la misma lectura/validación de ficheros, la misma fusión y la
//! misma aplicación que el escritorio; solo cambian la carpeta (un trait con
//! escritura) y el sitio de la copia previa (la carpeta privada de la app).

use std::collections::BTreeSet;

use anyhow::Result;
use rusqlite::Connection;

use crate::almacen::{conflictos, equipos as equipos_bd, versiones};
use crate::modelo::ResultadoRegistro;
use crate::registro;
use crate::rutas::Rutas;
use crate::trabajo_vivo::TrabajoVivo;

use super::aplicacion::{self, OpcionesAplicacion};
use super::carpeta::{self, uuid_de_nombre, EntradaCarpeta, TAMANO_MAXIMO};
use super::cifrado::{self, ClaveSincronizacion};
use super::elementos;
use super::formato;
use super::fusion::{self, ConflictoFusion};
use super::huellas;
use super::{
    anterior_permitida, aplicar_equipos_quitados, aplicar_marcas_leidas, aviso_danado,
    aviso_rechazado, hosts_a_borrar, interpretar_fichero, marcas_de_documento, plan_cambia,
    requiere_confirmacion, BorradosPendientes, EstadoPasada, FalloLectura, FicheroLeido,
    GanchoCopia, PoliticaBorrados, ResultadoPasada, ResumenImportacion,
};

/// Carpeta del móvil para la pasada escritora: lo que ya había (listar y
/// leer) más escribir y borrar **solo** el fichero propio y decir si hay
/// permiso de escritura.
pub trait CarpetaEscritora: Send + Sync {
    fn listar(&self) -> Result<Vec<EntradaCarpeta>, String>;
    fn leer(&self, nombre: &str, maximo: u64) -> Result<Vec<u8>, String>;
    /// Escribe el fichero propio (`magi-<uuid>.age`) de forma atómica: la
    /// plataforma usa un temporal que no casa con `magi-<uuid>.age` y luego
    /// sustituye. `uuid` es el uuid canónico de este equipo.
    fn escribir_propio(&self, uuid: &str, bytes: &[u8]) -> Result<(), String>;
    /// Borra el fichero propio; nunca el de otro equipo. No falla si no está.
    fn borrar_propio(&self, uuid: &str) -> Result<(), String>;
    /// ¿El permiso actual incluye escritura?
    fn puede_escribir(&self) -> bool;
}

pub struct OpcionesMovil<'a> {
    pub politica_borrados: PoliticaBorrados,
    pub trabajo_vivo: &'a dyn TrabajoVivo,
    pub copia_previa: GanchoCopia<'a>,
    pub umbral_n: u64,
    pub umbral_pct: u64,
}

/// Resultado de una pasada del móvil: el resultado común y si faltó permiso de
/// escritura (la pasada hizo todo menos exportar).
#[derive(Debug, Clone)]
pub struct ResultadoPasadaMovil {
    pub resultado: ResultadoPasada,
    pub sin_escritura: bool,
    /// Cambiaron los ajustes publicados por algún equipo (para emitir
    /// `ajustes_cambiados`).
    pub ajustes_cambiados: bool,
    /// Nombre del equipo que nos quitó de la sincronización, si se sabe.
    pub quitado_por: Option<String>,
}

/// Pasada completa del móvil escritor. No toma cerrojo (el móvil es el único
/// proceso que abre su `magi.db`).
pub fn pasada_movil(
    conexion: &Connection,
    rutas: &Rutas,
    app: &str,
    carpeta: &dyn CarpetaEscritora,
    claves: &[ClaveSincronizacion],
    opciones: &OpcionesMovil<'_>,
) -> Result<ResultadoPasadaMovil> {
    if claves.is_empty() {
        return Ok(ResultadoPasadaMovil {
            resultado: ResultadoPasada::nuevo(EstadoPasada::SinClave),
            sin_escritura: !carpeta.puede_escribir(),
            ajustes_cambiados: false,
            quitado_por: None,
        });
    }
    let mut resultado = ResultadoPasada::nuevo(EstadoPasada::AlDia);
    let escritura = carpeta.puede_escribir();
    let este = equipos_bd::este(conexion)?;
    if este.estado == equipos_bd::ESTADO_QUITADO {
        return Ok(ResultadoPasadaMovil {
            resultado: ResultadoPasada::nuevo(EstadoPasada::Quitado),
            sin_escritura: !escritura,
            ajustes_cambiados: false,
            quitado_por: None,
        });
    }
    // 1. Listar. La lista se usa también para saber si el fichero propio
    //    existe (SAF no tiene stat de ruta).
    let entradas = match carpeta.listar() {
        Ok(entradas) => entradas,
        Err(error) => {
            return Ok(ResultadoPasadaMovil {
                resultado: ResultadoPasada::nuevo(EstadoPasada::Error(error)),
                sin_escritura: !escritura,
                ajustes_cambiados: false,
                quitado_por: None,
            })
        }
    };
    let propio_existe = entradas
        .iter()
        .any(|entrada| uuid_de_nombre(&entrada.nombre).as_deref() == Some(este.uuid.as_str()));
    let mut ficheros: Vec<(String, EntradaCarpeta)> = Vec::new();
    for entrada in entradas {
        let Some(uuid) = uuid_de_nombre(&entrada.nombre) else {
            continue;
        };
        if uuid == este.uuid {
            continue;
        }
        if entrada.tamano > TAMANO_MAXIMO {
            resultado.avisos.push(format!(
                "se ignora «{}»: ocupa {} bytes y el máximo es {} (T81)",
                entrada.nombre, entrada.tamano, TAMANO_MAXIMO
            ));
            continue;
        }
        ficheros.push((uuid, entrada));
    }
    ficheros.sort_by(|a, b| a.0.cmp(&b.0));

    // 2. Leer y validar los ficheros que hayan cambiado.
    let mut leidos: Vec<FicheroLeido> = Vec::new();
    let mut fallos_de_lectura = 0usize;
    for (uuid, entrada) in &ficheros {
        let equipo = equipos_bd::por_uuid(conexion, uuid)?;
        if let Some(equipo) = &equipo {
            if equipo.estado == equipos_bd::ESTADO_QUITADO {
                continue;
            }
        }
        let bytes = match carpeta.leer(&entrada.nombre, TAMANO_MAXIMO) {
            Ok(bytes) => bytes,
            Err(error) => {
                fallos_de_lectura += 1;
                resultado
                    .avisos
                    .push(format!("no se pudo leer «{}»: {error}", entrada.nombre));
                continue;
            }
        };
        if bytes.len() as u64 > TAMANO_MAXIMO {
            resultado.avisos.push(format!(
                "se ignora «{}»: supera el tamaño máximo",
                entrada.nombre
            ));
            continue;
        }
        let hash = cifrado::sha256_hex(&bytes);
        if let Some(equipo) = &equipo {
            if equipo.hash_ultimo_fichero.as_deref() == Some(hash.as_str()) {
                if equipo.estado == equipos_bd::ESTADO_DANADO {
                    equipos_bd::fijar_estado(conexion, equipo.id, equipos_bd::ESTADO_AL_DIA)?;
                }
                resultado.equipos_al_dia.push(equipo.nombre.clone());
                continue;
            }
        }
        match interpretar_fichero(&bytes, claves, uuid, anterior_permitida(equipo.as_ref())) {
            Ok(leido) => {
                if equipo.is_none() {
                    equipos_bd::crear(
                        conexion,
                        uuid,
                        &leido.documento.equipo.nombre,
                        &leido.documento.equipo.plataforma,
                    )?;
                }
                leidos.push(leido);
            }
            Err(FalloLectura::SinClave) => {
                if let Some(equipo) = &equipo {
                    equipos_bd::fijar_estado(conexion, equipo.id, equipos_bd::ESTADO_ILEGIBLE)?;
                    resultado.estado = EstadoPasada::EsperandoClave(equipo.nombre.clone());
                    resultado.avisos.push(format!(
                        "el fichero de «{}» no se abre con la clave de este móvil; escanea la nueva si la cambiaste en el escritorio",
                        equipo.nombre
                    ));
                    return Ok(ResultadoPasadaMovil {
                        resultado,
                        sin_escritura: !escritura,
                        ajustes_cambiados: false,
                        quitado_por: None,
                    });
                }
                resultado.avisos.push(format!(
                    "un fichero de la carpeta ({}) no se abre con esta clave",
                    entrada.nombre
                ));
            }
            Err(FalloLectura::Rechazado) => {
                resultado.avisos.push(aviso_rechazado(uuid));
                resultado.rechazados.push(carpeta::nombre_fichero(uuid));
            }
            Err(FalloLectura::Danado(motivo)) => {
                if let Some(equipo) = &equipo {
                    equipos_bd::fijar_estado(conexion, equipo.id, equipos_bd::ESTADO_DANADO)?;
                }
                resultado.avisos.push(aviso_danado(uuid, &motivo));
            }
            Err(FalloLectura::FormatoNuevo(_)) => {
                if let Some(equipo) = &equipo {
                    equipos_bd::fijar_estado(
                        conexion,
                        equipo.id,
                        equipos_bd::ESTADO_FORMATO_NUEVO,
                    )?;
                }
                let nombre = equipo
                    .as_ref()
                    .map(|equipo| equipo.nombre.clone())
                    .unwrap_or_else(|| uuid.clone());
                resultado.avisos.push(format!(
                    "el equipo {nombre} usa una versión más nueva de MAGI; actualiza"
                ));
            }
            Err(FalloLectura::EquipoInvalido(motivo)) => {
                if let Some(equipo) = &equipo {
                    equipos_bd::fijar_estado(conexion, equipo.id, equipos_bd::ESTADO_DANADO)?;
                }
                resultado.avisos.push(motivo);
            }
        }
    }
    if !ficheros.is_empty() && leidos.is_empty() && fallos_de_lectura == ficheros.len() {
        resultado.estado = EstadoPasada::Error(
            "no se pudo leer ningún fichero de la carpeta de sincronización".to_string(),
        );
        return Ok(ResultadoPasadaMovil {
            resultado,
            sin_escritura: !escritura,
            ajustes_cambiados: false,
            quitado_por: None,
        });
    }

    // 3. ¿Este equipo está quitado por otro?
    let documentos: Vec<formato::Documento> =
        leidos.iter().map(|leido| leido.documento.clone()).collect();
    let quitados = aplicar_equipos_quitados(conexion, &documentos)?;
    leidos.retain(|leido| !quitados.contains_key(&leido.uuid));
    if quitados.contains_key(&este.uuid) {
        equipos_bd::marcar_quitado(conexion, este.id, &crate::modelo::fecha_ahora())?;
        registro::anotar(
            conexion,
            registro::INVENTARIO_SINC_ERROR,
            None,
            None,
            "este equipo ha sido quitado de la sincronización; únete de nuevo con la clave nueva",
            ResultadoRegistro::Ok,
        )?;
        let quien = documentos
            .iter()
            .find(|documento| {
                documento
                    .equipos_quitados
                    .iter()
                    .any(|quitado| quitado.uuid == este.uuid)
            })
            .map(|documento| documento.equipo.nombre.clone());
        return Ok(ResultadoPasadaMovil {
            resultado: ResultadoPasada::nuevo(EstadoPasada::Quitado),
            sin_escritura: !escritura,
            ajustes_cambiados: false,
            quitado_por: quien,
        });
    }
    resultado.equipos_importados = leidos
        .iter()
        .map(|leido| leido.documento.equipo.nombre.clone())
        .collect();

    // 4. Fusionar con la misma fusión que el escritorio.
    let documentos: Vec<formato::Documento> =
        leidos.iter().map(|leido| leido.documento.clone()).collect();
    let local = elementos::estado_local(conexion, &rutas.hogar)?;
    let mut plan = fusion::fusionar(&local, &documentos)?;
    let mut cambia = plan_cambia(&plan, &local);

    // 5. Umbral de borrados masivos: copia y, si toca, preguntar sin aplicar.
    let (mut hosts_borrados, total_hosts) = hosts_a_borrar(&plan, &local);
    let umbral = requiere_confirmacion(
        hosts_borrados.len(),
        total_hosts,
        opciones.umbral_n,
        opciones.umbral_pct,
    );
    if umbral && opciones.politica_borrados == PoliticaBorrados::Preguntar && cambia {
        let copia = (opciones.copia_previa)(conexion)?;
        return Ok(ResultadoPasadaMovil {
            resultado: ResultadoPasada {
                estado: EstadoPasada::DecisionPendiente(BorradosPendientes {
                    copia,
                    hosts: std::mem::take(&mut hosts_borrados),
                    total_hosts,
                }),
                avisos: std::mem::take(&mut resultado.avisos),
                rechazados: std::mem::take(&mut resultado.rechazados),
                ..ResultadoPasada::nuevo(EstadoPasada::AlDia)
            },
            sin_escritura: !escritura,
            ajustes_cambiados: false,
            quitado_por: None,
        });
    }

    // 6. «Mantener los míos»: resucita los hosts que iban a borrarse con una
    //    edición nueva y vuelve a fusionar.
    if cambia
        && opciones.politica_borrados == PoliticaBorrados::Mantener
        && !hosts_borrados.is_empty()
    {
        {
            let transaccion = crate::almacen::transaccion(conexion)?;
            versiones::al_importar(&transaccion, plan.reloj_ms)?;
            for nombre in &hosts_borrados {
                let id: Option<i64> = transaccion
                    .query_row(
                        "SELECT id FROM HOSTS WHERE nombre = ?1",
                        rusqlite::params![nombre],
                        |fila| fila.get(0),
                    )
                    .ok();
                if let Some(id) = id {
                    versiones::subir(&transaccion, versiones::Tabla::Hosts, id)?;
                }
            }
            transaccion.commit()?;
        }
        let local = elementos::estado_local(conexion, &rutas.hogar)?;
        plan = fusion::fusionar(&local, &documentos)?;
        cambia = plan_cambia(&plan, &local);
    }

    // 7. Aplicar: copia previa si se va a tocar algo (inventario o huellas).
    let hay_huellas = documentos
        .iter()
        .any(|documento| !documento.huellas.is_empty());
    let hay_cambios_huellas = hay_huellas && !leidos.is_empty();
    let mut resumen = ResumenImportacion {
        equipos: leidos.len(),
        ..ResumenImportacion::default()
    };
    if cambia || hay_cambios_huellas {
        (opciones.copia_previa)(conexion)?;
    }
    if cambia {
        let mut aplazados: BTreeSet<String> = BTreeSet::new();
        let vivos_plan: BTreeSet<&str> = plan.vivos.iter().map(|v| v.uuid.as_str()).collect();
        let mut conflictos_borrado = Vec::new();
        for candidato in &local {
            if candidato.contenido.is_none() || vivos_plan.contains(candidato.uuid.as_str()) {
                continue;
            }
            if candidato.tipo != "host" && candidato.tipo != "tunel" {
                continue;
            }
            if opciones
                .trabajo_vivo
                .tiene_trabajo(&candidato.tipo, &candidato.uuid)
            {
                aplazados.insert(candidato.uuid.clone());
                resultado.aplazados.push(super::BorradoAplazado {
                    tipo: candidato.tipo.clone(),
                    uuid: candidato.uuid.clone(),
                    nombre: candidato.nombre.clone(),
                });
                conflictos_borrado.push(ConflictoFusion {
                    tipo: conflictos::TIPO_BORRADO.to_string(),
                    elemento_tipo: candidato.tipo.clone(),
                    uuid: candidato.uuid.clone(),
                    nombre: candidato.nombre.clone(),
                    version_perdedora_json: None,
                    version_ganadora: None,
                    equipo_ganador: None,
                });
            }
        }
        versiones::al_importar(conexion, plan.reloj_ms)?;
        let max_conflicto: i64 = conexion
            .query_row("SELECT COALESCE(MAX(id), 0) FROM CONFLICTOS", [], |fila| {
                fila.get(0)
            })
            .unwrap_or(0);
        let marcas_sudo: Vec<(String, Vec<crate::almacen::marcas_sudo::MarcaEntrante>)> = leidos
            .iter()
            .map(|leido| (leido.uuid.clone(), marcas_de_documento(&leido.documento)))
            .collect();
        let opciones_aplicar = OpcionesAplicacion {
            borrados_aplazados: aplazados,
            tipos_conflicto: None,
            marcas_sudo,
        };
        let aplicado = aplicacion::aplicar(conexion, &plan, &opciones_aplicar, &rutas.hogar)?;
        resumen = ResumenImportacion {
            equipos: leidos.len(),
            creados: aplicado.creados,
            actualizados: aplicado.actualizados,
            borrados: aplicado.borrados,
            conflictos: aplicado.conflictos,
            huellas: 0,
        };
        for conflicto in &conflictos_borrado {
            let nuevo = conflictos::NuevoConflicto {
                tipo: conflicto.tipo.clone(),
                elemento_tipo: conflicto.elemento_tipo.clone(),
                uuid: conflicto.uuid.clone(),
                nombre: conflicto.nombre.clone(),
                version_perdedora_json: conflicto.version_perdedora_json.clone(),
                version_ganadora: conflicto.version_ganadora.clone(),
                equipo_ganador: conflicto.equipo_ganador.clone(),
            };
            conflictos::crear_si_nuevo(conexion, &nuevo)?;
        }
        {
            let mut sentencia = conexion.prepare(
                "SELECT tipo, elemento_tipo, nombre FROM CONFLICTOS WHERE id > ?1 ORDER BY id",
            )?;
            let filas = sentencia.query_map(rusqlite::params![max_conflicto], |fila| {
                Ok((
                    fila.get::<_, String>(0)?,
                    fila.get::<_, String>(1)?,
                    fila.get::<_, String>(2)?,
                ))
            })?;
            let nuevos: Vec<(String, String, String)> = filas.collect::<rusqlite::Result<_>>()?;
            resumen.conflictos = nuevos.len();
            for (tipo, elemento_tipo, nombre) in &nuevos {
                registro::anotar(
                    conexion,
                    registro::INVENTARIO_CONFLICTO,
                    None,
                    None,
                    &format!("conflicto {tipo} de {elemento_tipo} «{nombre}»"),
                    ResultadoRegistro::Ok,
                )?;
            }
        }
        registro::anotar(
            conexion,
            registro::INVENTARIO_IMPORTADO,
            None,
            None,
            &format!(
                "equipos: {}, creados: {}, actualizados: {}, borrados: {}, conflictos: {}",
                resumen.equipos,
                resumen.creados,
                resumen.actualizados,
                resumen.borrados,
                resumen.conflictos
            ),
            ResultadoRegistro::Ok,
        )?;
        // Al aplicar inventario, las marcas de sudo de los equipos leídos ya
        // fueron dentro de `aplicar`; se rehacen abajo solo si no hubo cambios.
    } else if !leidos.is_empty() {
        aplicar_marcas_leidas(conexion, &leidos)?;
    }

    // Ajustes de deliberación publicados: se rehacen con cada fichero leído;
    // un fichero ilegible deja los últimos buenos.
    let ajustes_cambiados = if leidos.is_empty() {
        false
    } else {
        super::aplicar_ajustes_leidos(conexion, &leidos)?
    };
    if !leidos.is_empty() {
        super::aplicar_aviso_push_leidos(conexion, &leidos)?;
    }

    // 8. Huellas: las aceptadas aquí viajan en el fichero propio (se exportan
    //    desde known_hosts); las ajenas se importan con la misma política.
    if hay_huellas {
        let mut todas = Vec::new();
        let mut mapa_equipos = std::collections::BTreeMap::new();
        for documento in &documentos {
            todas.extend(documento.huellas.iter().cloned());
            mapa_equipos.insert(
                documento.equipo.uuid.clone(),
                (
                    documento.equipo.nombre.clone(),
                    documento.generado_en.clone(),
                ),
            );
        }
        let resultado_huellas = huellas::importar(
            conexion,
            &rutas.fichero_known_hosts(),
            &todas,
            &mapa_equipos,
        )?;
        resumen.huellas = resultado_huellas.anadidas.len();
        for conflicto in &resultado_huellas.conflictos {
            let nuevo = conflictos::NuevoConflicto {
                tipo: conflicto.tipo.clone(),
                elemento_tipo: conflicto.elemento_tipo.clone(),
                uuid: conflicto.uuid.clone(),
                nombre: conflicto.nombre.clone(),
                version_perdedora_json: conflicto.version_perdedora_json.clone(),
                version_ganadora: conflicto.version_ganadora.clone(),
                equipo_ganador: conflicto.equipo_ganador.clone(),
            };
            if conflictos::crear_si_nuevo(conexion, &nuevo)?.is_some() {
                resumen.conflictos += 1;
                registro::anotar(
                    conexion,
                    registro::INVENTARIO_CONFLICTO,
                    None,
                    None,
                    &format!(
                        "conflicto {} de {} «{}»",
                        conflicto.tipo, conflicto.elemento_tipo, conflicto.nombre
                    ),
                    ResultadoRegistro::Ok,
                )?;
            }
        }
        resultado.avisos.extend(resultado_huellas.avisos);
    }

    // 9. Marcar los ficheros leídos como importados.
    for leido in &leidos {
        if let Some(equipo) = equipos_bd::por_uuid(conexion, &leido.uuid)? {
            equipos_bd::fijar_ultimo_fichero(
                conexion,
                equipo.id,
                &leido.hash,
                &leido.documento.generado_en,
                Some(&leido.documento.app),
            )?;
            equipos_bd::fijar_importacion(conexion, equipo.id, &leido.documento.generado_en)?;
        }
    }
    if cambia || hay_cambios_huellas {
        resultado.resumen = Some(resumen);
    }

    // 10. Exportar el fichero propio si su contenido cambió (o no existe) y
    //     hay permiso de escritura. El del móvil nunca lleva marcas de sudo ni
    //     ajustes de deliberación, y sale con el formato mínimo de su inventario.
    let escribible = carpeta.puede_escribir();
    let documento = super::documento_propio_con_publicaciones(conexion, rutas, app, &[], None)?;
    let hash = super::hash_canonico(&documento)?;
    let hash_anterior = equipos_bd::este(conexion)?.hash_ultimo_fichero;
    if (hash_anterior.as_deref() != Some(hash.as_str()) || !propio_existe) && escribible {
        let clave = &claves[0];
        let json = formato::serializar(&documento)?;
        let firma = clave.firmar(json.as_bytes())?;
        let plano = formato::componer(&json, &firma, documento.formato);
        let cifrado = clave.cifrar(&plano)?;
        if let Err(error) = carpeta.escribir_propio(&este.uuid, &cifrado) {
            resultado.estado = EstadoPasada::Error(format!(
                "no se pudo escribir el fichero de este equipo: {error}"
            ));
            return Ok(ResultadoPasadaMovil {
                resultado,
                sin_escritura: !escribible,
                ajustes_cambiados,
                quitado_por: None,
            });
        }
        equipos_bd::fijar_hash_propio(conexion, este.id, &hash)?;
        resultado.exportado = true;
    }
    resultado.conflictos_pendientes = conflictos::contar_pendientes(conexion)?;
    Ok(ResultadoPasadaMovil {
        resultado,
        sin_escritura: !escribible,
        ajustes_cambiados,
        quitado_por: None,
    })
}

/// Borra el fichero propio de la carpeta (al dejar de sincronizar). Solo el
/// propio: el uuid se valida antes de llegar a la plataforma.
pub fn borrar_fichero_propio(
    conexion: &Connection,
    carpeta: &dyn CarpetaEscritora,
) -> Result<bool> {
    let este = equipos_bd::este(conexion)?;
    if este.estado == equipos_bd::ESTADO_QUITADO {
        return Ok(false);
    }
    carpeta
        .borrar_propio(&este.uuid)
        .map_err(|error| anyhow::anyhow!(error))?;
    equipos_bd::olvidar_hash_propio(conexion, este.id)?;
    Ok(true)
}
