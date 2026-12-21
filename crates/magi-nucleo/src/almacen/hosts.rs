use anyhow::{Context, Result};
use rusqlite::{params, Connection, Row};

use crate::almacen::{etiquetas, versiones};
use crate::escritorio::{OpcionesEscritorio, TipoHost};
use crate::modelo::{fecha_ahora, DatosHost, Host, IdentidadRef, Origen, UltimoEstado};

/// Error de lectura de una fila que no se puede validar (T38): una fila con
/// un tipo o unas opciones que este binario no entiende se rechaza al leerla.
fn fila_invalida(columna: usize, motivo: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        columna,
        rusqlite::types::Type::Text,
        Box::new(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            motivo.to_string(),
        )),
    )
}

const SELECCION: &str = "
    SELECT h.id, h.nombre, h.grupo_id, h.direccion, h.puerto, h.usuario,
           h.identidad_ref, h.salto_host_id, h.multiplexar, h.keepalive_seg,
           h.opciones_extra, h.origen, h.ultimo_estado, h.ultima_conexion_en,
           h.creado_en, h.actualizado_en, g.nombre, s.nombre, h.servicios,
           h.sftp_dir_local, h.sftp_dir_remoto, h.snippet_al_conectar_id,
           h.tipo, h.escritorio_dominio, h.escritorio_opciones, h.huella_escritorio,
           h.reconectar, h.tmux_persistente, h.portapapeles_remoto,
           h.sesiones_persistentes, h.clave_movil_id
      FROM HOSTS h
      LEFT JOIN GRUPOS g ON g.id = h.grupo_id
      LEFT JOIN HOSTS  s ON s.id = h.salto_host_id";

fn mapear(fila: &Row<'_>) -> rusqlite::Result<Host> {
    Ok(Host {
        id: fila.get(0)?,
        nombre: fila.get(1)?,
        grupo_id: fila.get(2)?,
        direccion: fila.get(3)?,
        puerto: fila.get::<_, i64>(4)? as u16,
        usuario: fila.get(5)?,
        identidad_ref: IdentidadRef::desde_bd(fila.get::<_, Option<String>>(6)?.as_deref()),
        salto_host_id: fila.get(7)?,
        multiplexar: fila.get::<_, i64>(8)? != 0,
        keepalive_seg: fila.get::<_, Option<i64>>(9)?.map(|valor| valor as u32),
        opciones_extra: fila.get(10)?,
        origen: Origen::desde_texto(&fila.get::<_, String>(11)?),
        ultimo_estado: UltimoEstado::desde_texto(fila.get::<_, Option<String>>(12)?.as_deref()),
        ultima_conexion_en: fila.get(13)?,
        creado_en: fila.get(14)?,
        actualizado_en: fila.get(15)?,
        etiquetas: Vec::new(),
        grupo_nombre: fila.get(16)?,
        salto_nombre: fila.get(17)?,
        servicios: fila.get(18)?,
        sftp_dir_local: fila.get(19)?,
        sftp_dir_remoto: fila.get(20)?,
        snippet_al_conectar_id: fila.get(21)?,
        tipo: {
            let texto: String = fila.get(22)?;
            TipoHost::desde_texto(&texto)
                .ok_or_else(|| fila_invalida(22, "tipo de host desconocido"))?
        },
        escritorio_dominio: fila.get(23)?,
        escritorio_opciones: {
            let texto: Option<String> = fila.get(24)?;
            OpcionesEscritorio::desde_json(texto.as_deref())
                .map_err(|motivo| fila_invalida(24, &motivo))?
        },
        huella_escritorio: fila.get(25)?,
        reconectar: fila.get::<_, i64>(26)? != 0,
        tmux_persistente: fila.get::<_, i64>(27)? != 0,
        portapapeles_remoto: fila.get::<_, i64>(28)? != 0,
        sesiones_persistentes: fila.get::<_, i64>(29)? != 0,
        clave_movil_id: fila.get(30)?,
    })
}

pub fn listar(conexion: &Connection) -> Result<Vec<Host>> {
    let mut sentencia = conexion.prepare(&format!("{SELECCION} ORDER BY h.nombre"))?;
    let filas = sentencia.query_map([], mapear)?;
    let mut hosts = filas.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut etiquetas_por_host = etiquetas::por_host(conexion)?;
    for host in &mut hosts {
        if let Some(nombres) = etiquetas_por_host.remove(&host.id) {
            host.etiquetas = nombres;
        }
    }
    Ok(hosts)
}

pub fn obtener(conexion: &Connection, id: i64) -> Result<Host> {
    let mut host =
        conexion.query_row(&format!("{SELECCION} WHERE h.id = ?1"), params![id], mapear)?;
    host.etiquetas = etiquetas::de_host(conexion, id)?;
    Ok(host)
}

pub fn por_nombre(conexion: &Connection, nombre: &str) -> Result<Option<Host>> {
    let mut sentencia = conexion.prepare(&format!("{SELECCION} WHERE h.nombre = ?1"))?;
    let mut filas = sentencia.query_map(params![nombre], mapear)?;
    match filas.next() {
        Some(host) => {
            let mut host = host?;
            host.etiquetas = etiquetas::de_host(conexion, host.id)?;
            Ok(Some(host))
        }
        None => Ok(None),
    }
}

pub fn existe_nombre(conexion: &Connection, nombre: &str, excluyendo: Option<i64>) -> Result<bool> {
    let total: i64 = match excluyendo {
        Some(id) => conexion.query_row(
            "SELECT COUNT(*) FROM HOSTS WHERE nombre = ?1 AND id <> ?2",
            params![nombre, id],
            |fila| fila.get(0),
        )?,
        None => conexion.query_row(
            "SELECT COUNT(*) FROM HOSTS WHERE nombre = ?1",
            params![nombre],
            |fila| fila.get(0),
        )?,
    };
    Ok(total > 0)
}

pub fn crear(conexion: &Connection, datos: &DatosHost, origen: Origen) -> Result<i64> {
    let ahora = fecha_ahora();
    let transaccion = crate::almacen::transaccion(conexion)?;
    transaccion
        .execute(
            "INSERT INTO HOSTS (
                nombre, grupo_id, direccion, puerto, usuario, identidad_ref,
                salto_host_id, multiplexar, keepalive_seg, opciones_extra,
                origen, creado_en, actualizado_en, servicios, tipo,
                escritorio_dominio, escritorio_opciones
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12, ?13, ?14, ?15, ?16)",
            params![
                datos.nombre.trim(),
                datos.grupo_id,
                datos.direccion.trim(),
                datos.puerto as i64,
                datos.usuario.as_deref().filter(|u| !u.is_empty()),
                datos.identidad_ref.a_bd(),
                datos.salto_host_id,
                datos.multiplexar as i64,
                datos.keepalive_seg.map(|valor| valor as i64),
                datos.opciones_extra,
                origen.como_texto(),
                ahora,
                datos.servicios,
                datos.tipo.como_texto(),
                datos.escritorio_dominio.as_deref(),
                datos.escritorio_opciones.a_json(),
            ],
        )
        .map_err(|error| {
            if crate::almacen::es_conflicto_unico(&error) {
                anyhow::anyhow!("ya existe un host con el nombre «{}»", datos.nombre.trim())
            } else {
                anyhow::Error::new(error)
            }
        })?;
    let id = transaccion.last_insert_rowid();
    // Un host nuevo nace con uuid, versión y vector (Fase 10). Sus etiquetas
    // viajan con él: van en la misma transacción (R84).
    versiones::registrar_nuevo(&transaccion, versiones::Tabla::Hosts, id, None)?;
    etiquetas::fijar_de_host_en(&transaccion, id, &datos.etiquetas)?;
    transaccion.commit()?;
    Ok(id)
}

pub fn actualizar(conexion: &Connection, id: i64, datos: &DatosHost) -> Result<()> {
    // El cambio, las etiquetas y la versión nueva van en una sola transacción
    // (R84). Solo sube la versión si cambió algo que viaja: los campos propios
    // del equipo no cuentan (Fase 10).
    versiones::cambiar_con_version(conexion, versiones::Tabla::Hosts, id, |conexion| {
        conexion
            .execute(
                "UPDATE HOSTS SET
                    nombre = ?1, grupo_id = ?2, direccion = ?3, puerto = ?4,
                    usuario = ?5, identidad_ref = ?6, salto_host_id = ?7,
                    multiplexar = ?8, keepalive_seg = ?9, opciones_extra = ?10,
                    actualizado_en = ?11, servicios = ?12, escritorio_dominio = ?13,
                    escritorio_opciones = ?14
                 WHERE id = ?15",
                params![
                    datos.nombre.trim(),
                    datos.grupo_id,
                    datos.direccion.trim(),
                    datos.puerto as i64,
                    datos.usuario.as_deref().filter(|u| !u.is_empty()),
                    datos.identidad_ref.a_bd(),
                    datos.salto_host_id,
                    datos.multiplexar as i64,
                    datos.keepalive_seg.map(|valor| valor as i64),
                    datos.opciones_extra,
                    fecha_ahora(),
                    datos.servicios,
                    datos.escritorio_dominio.as_deref(),
                    datos.escritorio_opciones.a_json(),
                    id,
                ],
            )
            .map_err(|error| {
                if crate::almacen::es_conflicto_unico(&error) {
                    anyhow::anyhow!("ya existe un host con el nombre «{}»", datos.nombre.trim())
                } else {
                    anyhow::Error::new(error)
                }
            })?;
        etiquetas::fijar_de_host_en(conexion, id, &datos.etiquetas)
    })
}

/// Filas de otra tabla que cuelgan de un host por `host_id` y dejan su propia
/// lápida cuando el host se borra en cascada.
fn hijas_para_lapida(
    conexion: &Connection,
    tabla: versiones::Tabla,
    columna_nombre: &str,
    host_id: i64,
) -> Result<Vec<crate::almacen::FilaParaLapida>> {
    let mut sentencia = conexion.prepare(&format!(
        "SELECT uuid, {columna_nombre}, vector FROM {} WHERE host_id = ?1 ORDER BY id",
        tabla.nombre()
    ))?;
    let filas = sentencia.query_map(params![host_id], |fila| {
        Ok(crate::almacen::FilaParaLapida {
            uuid: fila.get(0)?,
            nombre: fila.get(1)?,
            vector: fila.get::<_, Option<String>>(2)?.unwrap_or_default(),
        })
    })?;
    Ok(filas.collect::<rusqlite::Result<Vec<_>>>()?)
}

pub fn borrar(conexion: &Connection, id: i64) -> Result<()> {
    let transaccion = crate::almacen::transaccion(conexion)?;
    let Some(host) = crate::almacen::fila_para_lapida(&transaccion, versiones::Tabla::Hosts, id)?
    else {
        // No hay fila que borrar: ni lápida ni cambios.
        return Ok(());
    };
    // Túneles, sincronizaciones, comprobaciones de servicio y fichas de sesión
    // del host caen en cascada: también dejan lápida (Fase 10, Fase 13 y Fase 16).
    let tuneles = hijas_para_lapida(&transaccion, versiones::Tabla::Tuneles, "nombre", id)?;
    let sincronizaciones = hijas_para_lapida(
        &transaccion,
        versiones::Tabla::SincronizacionesDir,
        "nombre",
        id,
    )?;
    let comprobaciones = hijas_para_lapida(
        &transaccion,
        versiones::Tabla::ComprobacionesServicio,
        "objetivo",
        id,
    )?;
    // Las fichas de sesiones persistentes también caen en cascada y dejan su
    // lápida (§3.7 de la Fase 16). Borrar el host no termina sus sesiones: si
    // viven, siguen en el host sin ficha.
    let fichas = hijas_para_lapida(
        &transaccion,
        versiones::Tabla::SesionesPersistentes,
        "nombre",
        id,
    )?;
    // Los hosts que lo usaban como salto se quedan con la referencia a nulo
    // (ON DELETE SET NULL): eso cuenta como edición de cada uno.
    let saltos: Vec<i64> = {
        let mut sentencia =
            transaccion.prepare("SELECT id FROM HOSTS WHERE salto_host_id = ?1 ORDER BY id")?;
        let filas = sentencia.query_map(params![id], |fila| fila.get(0))?;
        filas.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let antes_saltos: Vec<Option<String>> = saltos
        .iter()
        .map(|host_id| versiones::datos_de(&transaccion, versiones::Tabla::Hosts, *host_id))
        .collect::<Result<Vec<_>>>()?;
    // Los snippets que lo tenían como destino pierden ese destino en cascada:
    // su contenido que viaja cambia y también cuentan como edición.
    let snippets: Vec<i64> = {
        let mut sentencia = transaccion
            .prepare("SELECT DISTINCT snippet_id FROM SNIPPET_DESTINOS WHERE host_id = ?1 ORDER BY snippet_id")?;
        let filas = sentencia.query_map(params![id], |fila| fila.get(0))?;
        filas.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let antes_snippets: Vec<Option<String>> = snippets
        .iter()
        .map(|snippet_id| {
            versiones::datos_de(&transaccion, versiones::Tabla::Snippets, *snippet_id)
        })
        .collect::<Result<Vec<_>>>()?;
    crate::almacen::dejar_lapida(
        &transaccion,
        versiones::Tabla::Hosts,
        &host.uuid,
        &host.nombre,
        &host.vector,
    )?;
    for hija in &tuneles {
        crate::almacen::dejar_lapida(
            &transaccion,
            versiones::Tabla::Tuneles,
            &hija.uuid,
            &hija.nombre,
            &hija.vector,
        )?;
    }
    for hija in &sincronizaciones {
        crate::almacen::dejar_lapida(
            &transaccion,
            versiones::Tabla::SincronizacionesDir,
            &hija.uuid,
            &hija.nombre,
            &hija.vector,
        )?;
    }
    for hija in &comprobaciones {
        crate::almacen::dejar_lapida(
            &transaccion,
            versiones::Tabla::ComprobacionesServicio,
            &hija.uuid,
            &hija.nombre,
            &hija.vector,
        )?;
    }
    for hija in &fichas {
        crate::almacen::dejar_lapida(
            &transaccion,
            versiones::Tabla::SesionesPersistentes,
            &hija.uuid,
            &hija.nombre,
            &hija.vector,
        )?;
    }
    transaccion.execute("DELETE FROM HOSTS WHERE id = ?1", params![id])?;
    etiquetas::limpiar_huerfanas(&transaccion)?;
    for (host_id, antes) in saltos.iter().zip(antes_saltos.iter()) {
        versiones::subir_si_cambio(
            &transaccion,
            versiones::Tabla::Hosts,
            *host_id,
            antes.as_deref(),
        )?;
    }
    for (snippet_id, antes) in snippets.iter().zip(antes_snippets.iter()) {
        versiones::subir_si_cambio(
            &transaccion,
            versiones::Tabla::Snippets,
            *snippet_id,
            antes.as_deref(),
        )?;
    }
    transaccion.commit()?;
    Ok(())
}

pub fn mover_a_grupo(conexion: &Connection, id: i64, grupo_id: Option<i64>) -> Result<()> {
    versiones::cambiar_con_version(conexion, versiones::Tabla::Hosts, id, |conexion| {
        conexion.execute(
            "UPDATE HOSTS SET grupo_id = ?1, actualizado_en = ?2 WHERE id = ?3",
            params![grupo_id, fecha_ahora(), id],
        )?;
        Ok(())
    })
}

pub fn marcar_origen(conexion: &Connection, id: i64, origen: Origen) -> Result<()> {
    versiones::cambiar_con_version(conexion, versiones::Tabla::Hosts, id, |conexion| {
        conexion.execute(
            "UPDATE HOSTS SET origen = ?1, actualizado_en = ?2 WHERE id = ?3",
            params![origen.como_texto(), fecha_ahora(), id],
        )?;
        Ok(())
    })
}

pub fn fijar_salto(conexion: &Connection, id: i64, salto_host_id: Option<i64>) -> Result<()> {
    versiones::cambiar_con_version(conexion, versiones::Tabla::Hosts, id, |conexion| {
        conexion.execute(
            "UPDATE HOSTS SET salto_host_id = ?1, actualizado_en = ?2 WHERE id = ?3",
            params![salto_host_id, fecha_ahora(), id],
        )?;
        Ok(())
    })
}

pub fn anadir_opciones_extra(conexion: &Connection, id: i64, linea: &str) -> Result<()> {
    versiones::cambiar_con_version(conexion, versiones::Tabla::Hosts, id, |conexion| {
        // Se lee lo que hay dentro de la transacción: no se pisa lo que otro
        // proceso acabe de añadir.
        let actuales: String = conexion.query_row(
            "SELECT opciones_extra FROM HOSTS WHERE id = ?1",
            params![id],
            |fila| fila.get(0),
        )?;
        let nuevas = if actuales.trim().is_empty() {
            linea.to_string()
        } else {
            format!("{}\n{}", actuales.trim_end(), linea)
        };
        conexion.execute(
            "UPDATE HOSTS SET opciones_extra = ?1, actualizado_en = ?2 WHERE id = ?3",
            params![nuevas, fecha_ahora(), id],
        )?;
        Ok(())
    })
}

/// Cuántos hosts usan a este como salto.
pub fn dependientes_de_salto(conexion: &Connection, id: i64) -> Result<i64> {
    let total = conexion.query_row(
        "SELECT COUNT(*) FROM HOSTS WHERE salto_host_id = ?1",
        params![id],
        |fila| fila.get(0),
    )?;
    Ok(total)
}

/// Cambia solo la referencia de identidad (p. ej. al guardar la contraseña
/// en el llavero).
pub fn marcar_identidad_ref(
    conexion: &Connection,
    id: i64,
    identidad: &IdentidadRef,
) -> Result<()> {
    versiones::cambiar_con_version(conexion, versiones::Tabla::Hosts, id, |conexion| {
        conexion.execute(
            "UPDATE HOSTS SET identidad_ref = ?1, actualizado_en = ?2 WHERE id = ?3",
            params![identidad.a_bd(), fecha_ahora(), id],
        )?;
        Ok(())
    })
}

/// Marca una conexión abierta con éxito.
pub fn marcar_conexion(conexion: &Connection, id: i64) -> Result<()> {
    let ahora = fecha_ahora();
    conexion.execute(
        "UPDATE HOSTS SET ultimo_estado = 'ok', ultima_conexion_en = ?1,
         actualizado_en = ?1 WHERE id = ?2",
        params![ahora, id],
    )?;
    Ok(())
}

/// Marca el resultado del último intento.
pub fn marcar_estado(conexion: &Connection, id: i64, estado: Option<UltimoEstado>) -> Result<()> {
    conexion.execute(
        "UPDATE HOSTS SET ultimo_estado = ?1, actualizado_en = ?2 WHERE id = ?3",
        params![estado.map(UltimoEstado::como_texto), fecha_ahora(), id],
    )?;
    Ok(())
}

/// Fija (o borra) la huella del certificado RDP aceptado. Es propia del
/// equipo: no sube la versión del host ni viaja (D218).
pub fn fijar_huella_escritorio(conexion: &Connection, id: i64, huella: Option<&str>) -> Result<()> {
    conexion.execute(
        "UPDATE HOSTS SET huella_escritorio = ?1 WHERE id = ?2",
        params![huella, id],
    )?;
    Ok(())
}

/// Fija la reconexión automática de este host. Es propia del equipo: no sube
/// la versión del host ni viaja (Fase 15).
pub fn fijar_reconectar(conexion: &Connection, id: i64, reconectar: bool) -> Result<()> {
    conexion.execute(
        "UPDATE HOSTS SET reconectar = ?1 WHERE id = ?2",
        params![reconectar as i64, id],
    )?;
    Ok(())
}

/// Fija la sesión persistente con tmux de este host. Propia del equipo.
///
/// Obsoleta desde la Fase 16: la sustituye `fijar_sesiones_persistentes` y la
/// migración 11 copia su valor allí. Se queda como está hasta que el cliente
/// deje de llamarla (Sprint 3).
pub fn fijar_tmux_persistente(conexion: &Connection, id: i64, persistente: bool) -> Result<()> {
    conexion.execute(
        "UPDATE HOSTS SET tmux_persistente = ?1 WHERE id = ?2",
        params![persistente as i64, id],
    )?;
    Ok(())
}

/// Marca (o desmarca) el host para que toda pestaña nueva sea una sesión
/// persistente con nombre automático (Fase 16). A diferencia de las marcas
/// propias del equipo, viaja con el inventario: sube la versión del host, como
/// `fijar_snippet_al_conectar`. Solo se puede marcar un host `ssh`; desmarcar
/// vale en cualquiera. Va aparte de `DatosHost` para que la importación de
/// `~/.ssh/config` no la pise.
pub fn fijar_sesiones_persistentes(conexion: &Connection, id: i64, marcado: bool) -> Result<()> {
    let transaccion = crate::almacen::transaccion(conexion)?;
    if marcado {
        crate::almacen::sesiones_persistentes::comprobar_host_ssh(&transaccion, id)?;
    }
    let antes = versiones::datos_de(&transaccion, versiones::Tabla::Hosts, id)?;
    // Solo escribe si el valor cambia: marcar lo ya marcado no toca la ficha.
    transaccion.execute(
        "UPDATE HOSTS SET sesiones_persistentes = ?1, actualizado_en = ?2
          WHERE id = ?3 AND sesiones_persistentes <> ?1",
        params![marcado as i64, fecha_ahora(), id],
    )?;
    versiones::subir_si_cambio(&transaccion, versiones::Tabla::Hosts, id, antes.as_deref())?;
    transaccion.commit()?;
    Ok(())
}

/// Fija el permiso del portapapeles del remoto (OSC 52) de este host. Propia
/// del equipo. Leer el portapapeles, nunca.
pub fn fijar_portapapeles_remoto(conexion: &Connection, id: i64, permitido: bool) -> Result<()> {
    conexion.execute(
        "UPDATE HOSTS SET portapapeles_remoto = ?1 WHERE id = ?2",
        params![permitido as i64, id],
    )?;
    Ok(())
}

pub fn contar(conexion: &Connection) -> Result<i64> {
    let total = conexion
        .query_row("SELECT COUNT(*) FROM HOSTS", [], |fila| fila.get(0))
        .context("contando hosts")?;
    Ok(total)
}

/// Fija la clave del móvil que usa este host. Es propia del móvil: no sube la
/// versión del host ni viaja (Fase 26).
pub fn fijar_clave_movil(
    conexion: &Connection,
    id: i64,
    clave_movil_id: Option<i64>,
) -> Result<()> {
    conexion.execute(
        "UPDATE HOSTS SET clave_movil_id = ?1 WHERE id = ?2",
        params![clave_movil_id, id],
    )?;
    Ok(())
}

/// Fija (o quita) el «snippet al conectar» de un host. Va aparte de
/// `DatosHost` para que la importación de `~/.ssh/config`, que reescribe la
/// ficha, no lo pise.
pub fn fijar_snippet_al_conectar(
    conexion: &Connection,
    id: i64,
    snippet_id: Option<i64>,
) -> Result<()> {
    versiones::cambiar_con_version(conexion, versiones::Tabla::Hosts, id, |conexion| {
        conexion.execute(
            "UPDATE HOSTS SET snippet_al_conectar_id = ?1, actualizado_en = ?2 WHERE id = ?3",
            params![snippet_id, fecha_ahora(), id],
        )?;
        Ok(())
    })
}

/// Guarda los últimos directorios de la vista Archivos de un host. No toca
/// `actualizado_en`: navegar no es editar la ficha.
pub fn fijar_dirs_sftp(
    conexion: &Connection,
    id: i64,
    dir_local: Option<&str>,
    dir_remoto: Option<&str>,
) -> Result<()> {
    conexion.execute(
        "UPDATE HOSTS SET sftp_dir_local = ?1, sftp_dir_remoto = ?2 WHERE id = ?3",
        params![dir_local, dir_remoto, id],
    )?;
    Ok(())
}
