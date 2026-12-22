//! Operaciones de edición del inventario compartidas por el escritorio y el
//! móvil (Fase 26). Cada escritura que viaja sube la versión con el reloj
//! híbrido en la misma transacción que el cambio (corrección 10b), deja lápida
//! al borrar y cuenta los cambios de referencia (SET NULL) como edición del
//! elemento afectado (D161).

use std::collections::BTreeSet;

use anyhow::{anyhow, Result};
use rusqlite::{params, Connection, OptionalExtension};

use crate::almacen::conflictos::NuevoConflicto;
use crate::almacen::versiones::{self, Tabla};
use crate::almacen::{
    comprobaciones_servicio, etiquetas as etiquetas_bd, grupos as grupos_bd, hosts as hosts_bd,
    movil as movil_bd, snippets as snippets_bd, tuneles as tuneles_bd,
};
use crate::deliberacion::DatosVerificaciones;
use crate::inventario::validar;
use crate::modelo::{fecha_ahora, normalizar_servicios, DatosHost, DatosTunel, Origen};
use crate::snippets::DatosSnippet;

/// Lo que viaja aparte de `DatosHost` al guardar la ficha de un host.
#[derive(Default)]
pub struct ExtrasHost<'a> {
    /// Verificaciones previas del host (solo SSH). `None` = no tocarlas.
    pub verificaciones: Option<&'a DatosVerificaciones>,
    /// Snippet al conectar: `None` = no tocarlo; `Some(None)` = quitarlo;
    /// `Some(Some(uuid))` = fijarlo.
    pub snippet_al_conectar: Option<Option<&'a str>>,
    /// Marca de sesiones persistentes (`None` = no tocarla).
    pub sesiones_persistentes: Option<bool>,
}

pub fn id_de_host(conexion: &Connection, uuid: &str) -> Result<i64> {
    movil_bd::id_por_uuid(conexion, Tabla::Hosts, uuid)?
        .ok_or_else(|| anyhow!("no existe el host {uuid}"))
}

fn id_de_grupo(conexion: &Connection, uuid: &str) -> Result<i64> {
    movil_bd::id_por_uuid(conexion, Tabla::Grupos, uuid)?
        .ok_or_else(|| anyhow!("no existe el grupo {uuid}"))
}

fn id_de_snippet(conexion: &Connection, uuid: &str) -> Result<i64> {
    movil_bd::id_por_uuid(conexion, Tabla::Snippets, uuid)?
        .ok_or_else(|| anyhow!("no existe el snippet {uuid}"))
}

fn id_de_tunel(conexion: &Connection, uuid: &str) -> Result<i64> {
    movil_bd::id_por_uuid(conexion, Tabla::Tuneles, uuid)?
        .ok_or_else(|| anyhow!("no existe el túnel {uuid}"))
}

/// Guarda un host nuevo (`uuid` None) o edita el existente. Valida con las
/// reglas del escritorio y escribe host, etiquetas, verificaciones, snippet al
/// conectar y marca de sesiones persistentes en **una sola transacción**, con
/// la versión y el vector si algo viaja cambió. Devuelve el id local.
pub fn guardar_host(
    conexion: &Connection,
    uuid: Option<&str>,
    datos: &DatosHost,
    extras: &ExtrasHost<'_>,
    origen: Origen,
) -> Result<i64> {
    let host_id = match uuid {
        Some(uuid) => Some(id_de_host(conexion, uuid)?),
        None => None,
    };
    let mut datos = datos.clone();
    let errores = validar::validar_host(conexion, host_id, &mut datos);
    if let Some(error) = errores.first() {
        return Err(anyhow!("{}", error.mensaje));
    }
    if datos.tipo.es_ssh() {
        if let Ok(normalizados) = normalizar_servicios(&datos.servicios) {
            datos.servicios = normalizados;
        }
    }
    if let Some(verificaciones) = extras.verificaciones {
        if !datos.tipo.es_ssh()
            && (verificaciones.salud || verificaciones.backup || verificaciones.tests)
        {
            return Err(anyhow!("solo los hosts SSH tienen verificaciones"));
        }
        let errores = validar::validar_verificaciones_campos(verificaciones);
        if let Some(error) = errores.first() {
            return Err(anyhow!("{}", error.mensaje));
        }
    }
    if extras.sesiones_persistentes == Some(true) && !datos.tipo.es_ssh() {
        return Err(anyhow!(
            "solo los hosts SSH pueden ser sesiones persistentes"
        ));
    }
    let snippet_id = match extras.snippet_al_conectar {
        None => None,
        Some(None) => Some(None),
        Some(Some(uuid)) => Some(Some(id_de_snippet(conexion, uuid)?)),
    };
    let transaccion = crate::almacen::transaccion(conexion)?;
    let id = match host_id {
        Some(id) => {
            let antes = versiones::datos_de(&transaccion, Tabla::Hosts, id)?;
            let actualizado = transaccion.execute(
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
                    datos.keepalive_seg.map(i64::from),
                    datos.opciones_extra,
                    fecha_ahora(),
                    datos.servicios,
                    datos.escritorio_dominio.as_deref(),
                    datos.escritorio_opciones.a_json(),
                    id,
                ],
            )?;
            if actualizado == 0 {
                return Err(anyhow!("el host ya no existe"));
            }
            if let Some(snippet_id) = snippet_id {
                transaccion.execute(
                    "UPDATE HOSTS SET snippet_al_conectar_id = ?1 WHERE id = ?2",
                    params![snippet_id, id],
                )?;
            }
            if let Some(marcado) = extras.sesiones_persistentes {
                transaccion.execute(
                    "UPDATE HOSTS SET sesiones_persistentes = ?1 WHERE id = ?2",
                    params![marcado as i64, id],
                )?;
            }
            etiquetas_bd::fijar_de_host_en(&transaccion, id, &datos.etiquetas)?;
            if let Some(verificaciones) = extras.verificaciones {
                guardar_verificaciones_en(&transaccion, id, verificaciones)?;
            }
            versiones::subir_si_cambio(&transaccion, Tabla::Hosts, id, antes.as_deref())?;
            id
        }
        None => {
            transaccion
                .execute(
                    "INSERT INTO HOSTS (
                        nombre, grupo_id, direccion, puerto, usuario, identidad_ref,
                        salto_host_id, multiplexar, keepalive_seg, opciones_extra,
                        origen, creado_en, actualizado_en, servicios, tipo,
                        escritorio_dominio, escritorio_opciones,
                        sesiones_persistentes, snippet_al_conectar_id
                     ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?12,
                               ?13, ?14, ?15, ?16, ?17, ?18)",
                    params![
                        datos.nombre.trim(),
                        datos.grupo_id,
                        datos.direccion.trim(),
                        datos.puerto as i64,
                        datos.usuario.as_deref().filter(|u| !u.is_empty()),
                        datos.identidad_ref.a_bd(),
                        datos.salto_host_id,
                        datos.multiplexar as i64,
                        datos.keepalive_seg.map(i64::from),
                        datos.opciones_extra,
                        origen.como_texto(),
                        fecha_ahora(),
                        datos.servicios,
                        datos.tipo.como_texto(),
                        datos.escritorio_dominio.as_deref(),
                        datos.escritorio_opciones.a_json(),
                        extras.sesiones_persistentes.unwrap_or(false) as i64,
                        snippet_id.unwrap_or_default(),
                    ],
                )
                .map_err(|error| {
                    if crate::almacen::es_conflicto_unico(&error) {
                        anyhow!("ya existe un host con el nombre «{}»", datos.nombre.trim())
                    } else {
                        anyhow::Error::new(error)
                    }
                })?;
            let id = transaccion.last_insert_rowid();
            versiones::registrar_nuevo(&transaccion, Tabla::Hosts, id, None)?;
            etiquetas_bd::fijar_de_host_en(&transaccion, id, &datos.etiquetas)?;
            if let Some(verificaciones) = extras.verificaciones {
                if verificaciones.alguna_activa() {
                    guardar_verificaciones_en(&transaccion, id, verificaciones)?;
                }
            }
            id
        }
    };
    transaccion.commit()?;
    Ok(id)
}

fn guardar_verificaciones_en(
    conexion: &Connection,
    host_id: i64,
    datos: &DatosVerificaciones,
) -> Result<()> {
    let datos = datos.clone().normalizada();
    crate::deliberacion::validar_verificaciones(&datos).map_err(|motivo| anyhow!(motivo))?;
    let existe: Option<i64> = conexion
        .query_row(
            "SELECT host_id FROM VERIFICACIONES_HOST WHERE host_id = ?1",
            params![host_id],
            |fila| fila.get(0),
        )
        .optional()?;
    if !datos.alguna_activa() && existe.is_none() {
        return Ok(());
    }
    conexion.execute(
        "INSERT INTO VERIFICACIONES_HOST (host_id, salud, backup, backup_ruta, backup_patron,
         tests, tests_comando, actualizado_en) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
         ON CONFLICT(host_id) DO UPDATE SET salud = excluded.salud, backup = excluded.backup,
         backup_ruta = excluded.backup_ruta, backup_patron = excluded.backup_patron,
         tests = excluded.tests, tests_comando = excluded.tests_comando,
         actualizado_en = excluded.actualizado_en",
        params![
            host_id,
            datos.salud as i64,
            datos.backup as i64,
            datos.backup_ruta,
            datos.backup_patron,
            datos.tests as i64,
            datos.tests_comando,
            fecha_ahora(),
        ],
    )?;
    Ok(())
}

/// Mueve varios hosts a un grupo (o a «sin grupo») en una sola transacción.
/// Cada host es una edición: sube su versión si cambió lo que viaja.
pub fn mover_hosts_a_grupo(
    conexion: &Connection,
    host_uuids: &[String],
    grupo_uuid: Option<&str>,
) -> Result<usize> {
    let grupo_id = match grupo_uuid {
        Some(uuid) => Some(id_de_grupo(conexion, uuid)?),
        None => None,
    };
    let transaccion = crate::almacen::transaccion(conexion)?;
    let mut movidos = 0usize;
    for uuid in host_uuids {
        let id = id_de_host(&transaccion, uuid)?;
        let antes = versiones::datos_de(&transaccion, Tabla::Hosts, id)?;
        transaccion.execute(
            "UPDATE HOSTS SET grupo_id = ?1, actualizado_en = ?2 WHERE id = ?3",
            params![grupo_id, fecha_ahora(), id],
        )?;
        if versiones::subir_si_cambio(&transaccion, Tabla::Hosts, id, antes.as_deref())? {
            movidos += 1;
        }
    }
    transaccion.commit()?;
    Ok(movidos)
}

/// Pone y/o quita etiquetas a varios hosts en una sola transacción. Cada host
/// editado sube su versión.
pub fn etiquetar_hosts(
    conexion: &Connection,
    host_uuids: &[String],
    poner: &[String],
    quitar: &[String],
) -> Result<usize> {
    let poner = etiquetas_bd::normalizar(poner);
    let quitar = etiquetas_bd::normalizar(quitar);
    let transaccion = crate::almacen::transaccion(conexion)?;
    let mut editados = 0usize;
    for uuid in host_uuids {
        let id = id_de_host(&transaccion, uuid)?;
        let antes = versiones::datos_de(&transaccion, Tabla::Hosts, id)?;
        let mut actuales = etiquetas_bd::de_host(&transaccion, id)?;
        let mut nuevo: Vec<String> = actuales
            .drain(..)
            .filter(|etiqueta| !quitar.contains(etiqueta))
            .collect();
        for etiqueta in &poner {
            if !nuevo.contains(etiqueta) {
                nuevo.push(etiqueta.clone());
            }
        }
        nuevo.sort();
        etiquetas_bd::fijar_de_host_en(&transaccion, id, &nuevo)?;
        if versiones::subir_si_cambio(&transaccion, Tabla::Hosts, id, antes.as_deref())? {
            editados += 1;
        }
    }
    transaccion.commit()?;
    Ok(editados)
}

/// Crea un grupo. Devuelve su uuid.
pub fn crear_grupo(conexion: &Connection, nombre: &str) -> Result<String> {
    let nombre = nombre.trim();
    if nombre.is_empty() {
        return Err(anyhow!("el nombre del grupo es obligatorio"));
    }
    let id = grupos_bd::crear(conexion, nombre)?;
    Ok(movil_bd::uuid_por_id(conexion, Tabla::Grupos)?
        .get(&id)
        .cloned()
        .unwrap_or_default())
}

pub fn renombrar_grupo(conexion: &Connection, uuid: &str, nombre: &str) -> Result<()> {
    let nombre = nombre.trim();
    if nombre.is_empty() {
        return Err(anyhow!("el nombre del grupo es obligatorio"));
    }
    let id = id_de_grupo(conexion, uuid)?;
    grupos_bd::renombrar(conexion, id, nombre)
}

pub fn borrar_grupo(conexion: &Connection, uuid: &str) -> Result<()> {
    let id = id_de_grupo(conexion, uuid)?;
    grupos_bd::borrar(conexion, id)
}

/// Reordena los grupos según la lista de uuids (orden 1..n). Los grupos que no
/// aparecen conservan su orden relativo al final.
pub fn ordenar_grupos(conexion: &Connection, orden: &[String]) -> Result<()> {
    let transaccion = crate::almacen::transaccion(conexion)?;
    let grupos = grupos_bd::listar(&transaccion)?;
    let mut ids_ordenados = Vec::new();
    for uuid in orden {
        let id = id_de_grupo(&transaccion, uuid)?;
        if !ids_ordenados.contains(&id) {
            ids_ordenados.push(id);
        }
    }
    for grupo in &grupos {
        if !ids_ordenados.contains(&grupo.id) {
            ids_ordenados.push(grupo.id);
        }
    }
    // Un mismo orden por paso: se asigna 1..n solo a los que cambian.
    for (indice, id) in ids_ordenados.iter().enumerate() {
        let nuevo_orden = (indice + 1) as i64;
        let antes = versiones::datos_de(&transaccion, Tabla::Grupos, *id)?;
        transaccion.execute(
            "UPDATE GRUPOS SET orden = ?1 WHERE id = ?2",
            params![nuevo_orden, id],
        )?;
        versiones::subir_si_cambio(&transaccion, Tabla::Grupos, *id, antes.as_deref())?;
    }
    transaccion.commit()?;
    Ok(())
}

/// Resumen de una etiqueta para la pantalla Etiquetas.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EtiquetaResumen {
    pub nombre: String,
    pub hosts: usize,
    pub snippets: usize,
}

/// Todas las etiquetas con cuántos hosts y snippets las usan. Se incluyen las
/// que solo aparecen como destino de un snippet o en la clasificación de un
/// snippet.
pub fn etiquetas(conexion: &Connection) -> Result<Vec<EtiquetaResumen>> {
    let mut nombres: BTreeSet<String> = BTreeSet::new();
    for etiqueta in etiquetas_bd::listar(conexion)? {
        nombres.insert(etiqueta.nombre);
    }
    {
        let mut sentencia = conexion
            .prepare("SELECT DISTINCT etiqueta FROM SNIPPET_DESTINOS WHERE etiqueta IS NOT NULL")?;
        let filas = sentencia.query_map([], |fila| fila.get::<_, String>(0))?;
        for fila in filas {
            nombres.insert(fila?);
        }
    }
    {
        let mut sentencia = conexion.prepare("SELECT etiquetas FROM SNIPPETS")?;
        let filas = sentencia.query_map([], |fila| fila.get::<_, String>(0))?;
        for fila in filas {
            for etiqueta in fila?.split_whitespace() {
                nombres.insert(etiqueta.to_lowercase());
            }
        }
    }
    let mut lista = Vec::new();
    for nombre in nombres {
        let hosts: i64 = conexion.query_row(
            "SELECT COUNT(DISTINCT he.host_id) FROM HOST_ETIQUETAS he
             JOIN ETIQUETAS e ON e.id = he.etiqueta_id WHERE e.nombre = ?1",
            params![nombre],
            |fila| fila.get(0),
        )?;
        let clasificacion: i64 = {
            let mut sentencia = conexion.prepare("SELECT id, etiquetas FROM SNIPPETS")?;
            let filas = sentencia.query_map([], |fila| {
                Ok((fila.get::<_, i64>(0)?, fila.get::<_, String>(1)?))
            })?;
            let mut cuenta = 0;
            for fila in filas {
                let (_, etiquetas) = fila?;
                if etiquetas
                    .split_whitespace()
                    .any(|etiqueta| etiqueta.to_lowercase() == nombre)
                {
                    cuenta += 1;
                }
            }
            cuenta
        };
        // Un snippet puede usar la etiqueta como destino y como clasificación:
        // se cuenta una vez por snippet distinto.
        let mut snippets = BTreeSet::new();
        {
            let mut sentencia = conexion
                .prepare("SELECT DISTINCT snippet_id FROM SNIPPET_DESTINOS WHERE etiqueta = ?1")?;
            let filas = sentencia.query_map(params![nombre], |fila| fila.get::<_, i64>(0))?;
            for fila in filas {
                snippets.insert(fila?);
            }
        }
        if clasificacion > 0 {
            let mut sentencia = conexion.prepare("SELECT id, etiquetas FROM SNIPPETS")?;
            let filas = sentencia.query_map([], |fila| {
                Ok((fila.get::<_, i64>(0)?, fila.get::<_, String>(1)?))
            })?;
            for fila in filas {
                let (id, etiquetas) = fila?;
                if etiquetas
                    .split_whitespace()
                    .any(|etiqueta| etiqueta.to_lowercase() == nombre)
                {
                    snippets.insert(id);
                }
            }
        }
        lista.push(EtiquetaResumen {
            nombre,
            hosts: hosts.max(0) as usize,
            snippets: snippets.len(),
        });
    }
    Ok(lista)
}

/// Resultado de renombrar o quitar una etiqueta.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResultadoEtiqueta {
    pub hosts: usize,
    pub snippets: usize,
    /// True si la etiqueta era `sin-agentes`: al quitarla esos hosts vuelven
    /// al alcance de los agentes.
    pub aviso_sin_agentes: bool,
}

fn normalizar_etiqueta(nombre: &str) -> Result<String> {
    let nombre = nombre.trim().to_lowercase();
    if nombre.is_empty() {
        return Err(anyhow!("el nombre de la etiqueta es obligatorio"));
    }
    if nombre.chars().any(|c| c.is_control() || c.is_whitespace()) {
        return Err(anyhow!("la etiqueta no puede llevar espacios ni controles"));
    }
    Ok(nombre)
}

/// Renombra una etiqueta en todos los hosts y destinos de snippet que la usan,
/// en una sola transacción. Cada host y cada snippet afectado sube versión.
pub fn renombrar_etiqueta(
    conexion: &Connection,
    vieja: &str,
    nueva: &str,
) -> Result<ResultadoEtiqueta> {
    let vieja = normalizar_etiqueta(vieja)?;
    let nueva = normalizar_etiqueta(nueva)?;
    if vieja == nueva {
        return Ok(ResultadoEtiqueta {
            hosts: 0,
            snippets: 0,
            aviso_sin_agentes: false,
        });
    }
    let transaccion = crate::almacen::transaccion(conexion)?;
    // Hosts afectados (antes de tocar).
    let hosts_afectados: Vec<i64> = {
        let mut sentencia = transaccion.prepare(
            "SELECT DISTINCT he.host_id FROM HOST_ETIQUETAS he
             JOIN ETIQUETAS e ON e.id = he.etiqueta_id WHERE e.nombre = ?1 ORDER BY he.host_id",
        )?;
        let filas = sentencia.query_map(params![vieja], |fila| fila.get(0))?;
        filas.collect::<rusqlite::Result<Vec<i64>>>()?
    };
    let antes_hosts: Vec<Option<String>> = hosts_afectados
        .iter()
        .map(|id| versiones::datos_de(&transaccion, Tabla::Hosts, *id))
        .collect::<Result<Vec<_>>>()?;
    let snippets_afectados: Vec<i64> = {
        let mut sentencia = transaccion.prepare(
            "SELECT DISTINCT snippet_id FROM SNIPPET_DESTINOS WHERE etiqueta = ?1 ORDER BY snippet_id",
        )?;
        let filas = sentencia.query_map(params![vieja], |fila| fila.get(0))?;
        filas.collect::<rusqlite::Result<Vec<i64>>>()?
    };
    let antes_snippets: Vec<Option<String>> = snippets_afectados
        .iter()
        .map(|id| versiones::datos_de(&transaccion, Tabla::Snippets, *id))
        .collect::<Result<Vec<_>>>()?;
    let clasificacion_afectados: Vec<i64> = {
        let mut sentencia = transaccion.prepare("SELECT id, etiquetas FROM SNIPPETS")?;
        let filas = sentencia.query_map([], |fila| {
            Ok((fila.get::<_, i64>(0)?, fila.get::<_, String>(1)?))
        })?;
        let mut ids = Vec::new();
        for fila in filas {
            let (id, etiquetas) = fila?;
            if etiquetas
                .split_whitespace()
                .any(|etiqueta| etiqueta.to_lowercase() == vieja)
            {
                ids.push(id);
            }
        }
        ids
    };
    let antes_clasificacion: Vec<Option<String>> = clasificacion_afectados
        .iter()
        .filter(|id| !snippets_afectados.contains(id))
        .map(|id| versiones::datos_de(&transaccion, Tabla::Snippets, *id))
        .collect::<Result<Vec<_>>>()?;
    // Etiqueta nueva (se crea si no existe).
    transaccion.execute(
        "INSERT OR IGNORE INTO ETIQUETAS (nombre) VALUES (?1)",
        params![nueva],
    )?;
    let id_vieja: Option<i64> = transaccion
        .query_row(
            "SELECT id FROM ETIQUETAS WHERE nombre = ?1",
            params![vieja],
            |fila| fila.get(0),
        )
        .optional()?;
    let id_nueva: i64 = transaccion.query_row(
        "SELECT id FROM ETIQUETAS WHERE nombre = ?1",
        params![nueva],
        |fila| fila.get(0),
    )?;
    if let Some(id_vieja) = id_vieja {
        // Si un host ya tenía las dos, se quita la vieja sin duplicar.
        transaccion.execute(
            "DELETE FROM HOST_ETIQUETAS WHERE etiqueta_id = ?1
             AND host_id IN (SELECT host_id FROM HOST_ETIQUETAS WHERE etiqueta_id = ?2)",
            params![id_vieja, id_nueva],
        )?;
        transaccion.execute(
            "UPDATE HOST_ETIQUETAS SET etiqueta_id = ?1 WHERE etiqueta_id = ?2",
            params![id_nueva, id_vieja],
        )?;
        transaccion.execute("DELETE FROM ETIQUETAS WHERE id = ?1", params![id_vieja])?;
    }
    // Destinos de snippet.
    transaccion.execute(
        "DELETE FROM SNIPPET_DESTINOS WHERE etiqueta = ?1
         AND snippet_id IN (SELECT snippet_id FROM SNIPPET_DESTINOS WHERE etiqueta = ?2)",
        params![nueva, vieja],
    )?;
    transaccion.execute(
        "UPDATE SNIPPET_DESTINOS SET etiqueta = ?1 WHERE etiqueta = ?2",
        params![nueva, vieja],
    )?;
    // Clasificación de snippets (campo de texto).
    for id in &clasificacion_afectados {
        let (etiquetas,): (String,) = transaccion.query_row(
            "SELECT etiquetas FROM SNIPPETS WHERE id = ?1",
            params![id],
            |fila| Ok((fila.get(0)?,)),
        )?;
        let nuevas: Vec<String> = etiquetas
            .split_whitespace()
            .map(|etiqueta| {
                if etiqueta.to_lowercase() == vieja {
                    nueva.clone()
                } else {
                    etiqueta.to_lowercase()
                }
            })
            .collect();
        let mut unicas = Vec::new();
        for etiqueta in nuevas {
            if !unicas.contains(&etiqueta) {
                unicas.push(etiqueta);
            }
        }
        transaccion.execute(
            "UPDATE SNIPPETS SET etiquetas = ?1 WHERE id = ?2",
            params![unicas.join(" "), id],
        )?;
    }
    for (id, antes) in hosts_afectados.iter().zip(antes_hosts.iter()) {
        versiones::subir_si_cambio(&transaccion, Tabla::Hosts, *id, antes.as_deref())?;
    }
    for (id, antes) in snippets_afectados.iter().zip(antes_snippets.iter()) {
        versiones::subir_si_cambio(&transaccion, Tabla::Snippets, *id, antes.as_deref())?;
    }
    for (id, antes) in clasificacion_afectados
        .iter()
        .filter(|id| !snippets_afectados.contains(id))
        .zip(antes_clasificacion.iter())
    {
        versiones::subir_si_cambio(&transaccion, Tabla::Snippets, *id, antes.as_deref())?;
    }
    transaccion.commit()?;
    let snippets: BTreeSet<i64> = snippets_afectados
        .iter()
        .chain(clasificacion_afectados.iter())
        .copied()
        .collect();
    Ok(ResultadoEtiqueta {
        hosts: hosts_afectados.len(),
        snippets: snippets.len(),
        aviso_sin_agentes: vieja == crate::almacen::agentes::ETIQUETA_SIN_AGENTES,
    })
}

/// Quita una etiqueta de todos los hosts y destinos de snippet. Los hosts
/// vuelven a estar sin ella (cuenta como edición de cada uno).
pub fn quitar_etiqueta(conexion: &Connection, nombre: &str) -> Result<ResultadoEtiqueta> {
    let nombre = normalizar_etiqueta(nombre)?;
    let es_sin_agentes = nombre == crate::almacen::agentes::ETIQUETA_SIN_AGENTES;
    let transaccion = crate::almacen::transaccion(conexion)?;
    let hosts_afectados: Vec<i64> = {
        let mut sentencia = transaccion.prepare(
            "SELECT DISTINCT he.host_id FROM HOST_ETIQUETAS he
             JOIN ETIQUETAS e ON e.id = he.etiqueta_id WHERE e.nombre = ?1 ORDER BY he.host_id",
        )?;
        let filas = sentencia.query_map(params![nombre], |fila| fila.get(0))?;
        filas.collect::<rusqlite::Result<Vec<i64>>>()?
    };
    let antes_hosts: Vec<Option<String>> = hosts_afectados
        .iter()
        .map(|id| versiones::datos_de(&transaccion, Tabla::Hosts, *id))
        .collect::<Result<Vec<_>>>()?;
    let snippets_destino: Vec<i64> = {
        let mut sentencia = transaccion.prepare(
            "SELECT DISTINCT snippet_id FROM SNIPPET_DESTINOS WHERE etiqueta = ?1 ORDER BY snippet_id",
        )?;
        let filas = sentencia.query_map(params![nombre], |fila| fila.get(0))?;
        filas.collect::<rusqlite::Result<Vec<i64>>>()?
    };
    let antes_snippets: Vec<Option<String>> = snippets_destino
        .iter()
        .map(|id| versiones::datos_de(&transaccion, Tabla::Snippets, *id))
        .collect::<Result<Vec<_>>>()?;
    let clasificacion: Vec<i64> = {
        let mut sentencia = transaccion.prepare("SELECT id, etiquetas FROM SNIPPETS")?;
        let filas = sentencia.query_map([], |fila| {
            Ok((fila.get::<_, i64>(0)?, fila.get::<_, String>(1)?))
        })?;
        let mut ids = Vec::new();
        for fila in filas {
            let (id, etiquetas) = fila?;
            if etiquetas
                .split_whitespace()
                .any(|etiqueta| etiqueta.to_lowercase() == nombre)
            {
                ids.push(id);
            }
        }
        ids
    };
    let antes_clasif: Vec<Option<String>> = clasificacion
        .iter()
        .filter(|id| !snippets_destino.contains(id))
        .map(|id| versiones::datos_de(&transaccion, Tabla::Snippets, *id))
        .collect::<Result<Vec<_>>>()?;
    if let Some(id) = transaccion
        .query_row(
            "SELECT id FROM ETIQUETAS WHERE nombre = ?1",
            params![nombre],
            |fila| fila.get::<_, i64>(0),
        )
        .optional()?
    {
        transaccion.execute(
            "DELETE FROM HOST_ETIQUETAS WHERE etiqueta_id = ?1",
            params![id],
        )?;
        transaccion.execute("DELETE FROM ETIQUETAS WHERE id = ?1", params![id])?;
    }
    transaccion.execute(
        "DELETE FROM SNIPPET_DESTINOS WHERE etiqueta = ?1",
        params![nombre],
    )?;
    for id in &clasificacion {
        let etiquetas: String = transaccion.query_row(
            "SELECT etiquetas FROM SNIPPETS WHERE id = ?1",
            params![id],
            |fila| fila.get(0),
        )?;
        let quedan: Vec<&str> = etiquetas
            .split_whitespace()
            .filter(|etiqueta| etiqueta.to_lowercase() != nombre)
            .collect();
        transaccion.execute(
            "UPDATE SNIPPETS SET etiquetas = ?1 WHERE id = ?2",
            params![quedan.join(" "), id],
        )?;
    }
    for (id, antes) in hosts_afectados.iter().zip(antes_hosts.iter()) {
        versiones::subir_si_cambio(&transaccion, Tabla::Hosts, *id, antes.as_deref())?;
    }
    for (id, antes) in snippets_destino.iter().zip(antes_snippets.iter()) {
        versiones::subir_si_cambio(&transaccion, Tabla::Snippets, *id, antes.as_deref())?;
    }
    for (id, antes) in clasificacion
        .iter()
        .filter(|id| !snippets_destino.contains(id))
        .zip(antes_clasif.iter())
    {
        versiones::subir_si_cambio(&transaccion, Tabla::Snippets, *id, antes.as_deref())?;
    }
    transaccion.commit()?;
    let snippets: BTreeSet<i64> = snippets_destino
        .iter()
        .chain(clasificacion.iter())
        .copied()
        .collect();
    Ok(ResultadoEtiqueta {
        hosts: hosts_afectados.len(),
        snippets: snippets.len(),
        aviso_sin_agentes: es_sin_agentes,
    })
}

/// Crea o edita un snippet (los destinos se resuelven antes desde el móvil) y
/// devuelve su uuid.
pub fn guardar_snippet(
    conexion: &Connection,
    uuid: Option<&str>,
    datos: &DatosSnippet,
) -> Result<String> {
    let id = match uuid {
        Some(uuid) => Some(id_de_snippet(conexion, uuid)?),
        None => None,
    };
    let errores = validar::validar_snippet(conexion, id, datos);
    if let Some(error) = errores.first() {
        return Err(anyhow!("{}", error.mensaje));
    }
    let id = match id {
        Some(id) => {
            snippets_bd::actualizar(conexion, id, datos)?;
            id
        }
        None => snippets_bd::crear(conexion, datos)?,
    };
    Ok(movil_bd::uuid_por_id(conexion, Tabla::Snippets)?
        .get(&id)
        .cloned()
        .unwrap_or_default())
}

pub fn borrar_snippet(conexion: &Connection, uuid: &str) -> Result<()> {
    let id = id_de_snippet(conexion, uuid)?;
    snippets_bd::borrar(conexion, id)
}

/// Guarda un túnel (nuevo o editado) validando con las reglas del escritorio.
/// Devuelve el uuid y los avisos legibles (escucha no local, privilegiada…).
pub fn guardar_tunel(
    conexion: &Connection,
    uuid: Option<&str>,
    datos: &DatosTunel,
) -> Result<(String, Vec<String>)> {
    let id = match uuid {
        Some(uuid) => Some(id_de_tunel(conexion, uuid)?),
        None => None,
    };
    let (errores, avisos) = validar::validar_tunel(conexion, id, datos);
    if let Some(error) = errores.first() {
        return Err(anyhow!("{}", error.mensaje));
    }
    let id = match id {
        Some(id) => {
            tuneles_bd::actualizar(conexion, id, datos)?;
            id
        }
        None => tuneles_bd::crear(conexion, datos)?,
    };
    Ok((
        movil_bd::uuid_por_id(conexion, Tabla::Tuneles)?
            .get(&id)
            .cloned()
            .unwrap_or_default(),
        avisos,
    ))
}

pub fn borrar_tunel(conexion: &Connection, uuid: &str) -> Result<()> {
    let id = id_de_tunel(conexion, uuid)?;
    tuneles_bd::borrar(conexion, id)
}

/// Guarda (upsert) la comprobación propia de un objetivo de un host ssh.
pub fn guardar_comprobacion(
    conexion: &Connection,
    host_uuid: &str,
    objetivo_tipo: &str,
    objetivo: &str,
    comando: &str,
) -> Result<i64> {
    let host_id = id_de_host(conexion, host_uuid)?;
    let errores = validar::validar_comprobacion(host_id, objetivo_tipo, objetivo, comando);
    if let Some(error) = errores.first() {
        return Err(anyhow!("{}", error.mensaje));
    }
    let tipo = crate::servicios::TipoObjetivo::desde_texto(objetivo_tipo)
        .ok_or_else(|| anyhow!("tipo de objetivo desconocido"))?;
    comprobaciones_servicio::guardar(conexion, host_id, tipo, objetivo, comando)
}

pub fn borrar_comprobacion(
    conexion: &Connection,
    host_uuid: &str,
    objetivo_tipo: &str,
    objetivo: &str,
) -> Result<()> {
    let host_id = id_de_host(conexion, host_uuid)?;
    let tipo = crate::servicios::TipoObjetivo::desde_texto(objetivo_tipo)
        .ok_or_else(|| anyhow!("tipo de objetivo desconocido"))?;
    let id: Option<i64> = conexion
        .query_row(
            "SELECT id FROM COMPROBACIONES_SERVICIO
              WHERE host_id = ?1 AND objetivo_tipo = ?2 AND objetivo = ?3",
            params![host_id, tipo.texto(), objetivo.trim()],
            |fila| fila.get(0),
        )
        .optional()?;
    if let Some(id) = id {
        comprobaciones_servicio::borrar(conexion, id)?;
    }
    Ok(())
}

/// Borra un elemento del inventario con su lápida (y las ediciones de las
/// referencias que quedan a nulo). `tipo` es host, grupo, etiqueta, snippet,
/// tunel o comprobacion; `extra` lleva host/objetivo para comprobaciones y
/// `objetivo_tipo` si hace falta. Lo usa el móvil al aplicar un borrado
/// pendiente.
pub fn borrar_elemento(
    conexion: &Connection,
    tipo: &str,
    uuid: &str,
    extra: Option<&str>,
) -> Result<()> {
    match tipo {
        "host" => {
            let id = id_de_host(conexion, uuid)?;
            hosts_bd::borrar(conexion, id)
        }
        "grupo" => {
            let id = id_de_grupo(conexion, uuid)?;
            grupos_bd::borrar(conexion, id)
        }
        "etiqueta" => {
            quitar_etiqueta(conexion, uuid)?;
            Ok(())
        }
        "snippet" => {
            let id = id_de_snippet(conexion, uuid)?;
            snippets_bd::borrar(conexion, id)
        }
        "tunel" => {
            let id = id_de_tunel(conexion, uuid)?;
            tuneles_bd::borrar(conexion, id)
        }
        "comprobacion" => {
            // uuid de la comprobación: se borra directamente por uuid.
            let id: Option<i64> = conexion
                .query_row(
                    "SELECT id FROM COMPROBACIONES_SERVICIO WHERE uuid = ?1",
                    params![uuid],
                    |fila| fila.get(0),
                )
                .optional()?;
            if let Some(id) = id {
                comprobaciones_servicio::borrar(conexion, id)?;
            }
            let _ = extra;
            Ok(())
        }
        otro => Err(anyhow!("tipo de elemento desconocido: {otro}")),
    }
}

/// Resumen del alcance de un borrado para la confirmación.
pub fn alcance_borrado(conexion: &Connection, elementos: &[(String, String)]) -> Result<String> {
    let mut partes = Vec::new();
    for (tipo, uuid) in elementos {
        match tipo.as_str() {
            "host" => {
                let id = id_de_host(conexion, uuid)?;
                let nombre: String = conexion.query_row(
                    "SELECT nombre FROM HOSTS WHERE id = ?1",
                    params![id],
                    |fila| fila.get(0),
                )?;
                let tuneles: i64 = conexion.query_row(
                    "SELECT COUNT(*) FROM TUNELES WHERE host_id = ?1",
                    params![id],
                    |fila| fila.get(0),
                )?;
                if tuneles > 0 {
                    partes.push(format!("{nombre} y sus {tuneles} túneles"));
                } else {
                    partes.push(nombre);
                }
            }
            "grupo" => {
                let id = id_de_grupo(conexion, uuid)?;
                let nombre: String = conexion.query_row(
                    "SELECT nombre FROM GRUPOS WHERE id = ?1",
                    params![id],
                    |fila| fila.get(0),
                )?;
                let hosts: i64 = conexion.query_row(
                    "SELECT COUNT(*) FROM HOSTS WHERE grupo_id = ?1",
                    params![id],
                    |fila| fila.get(0),
                )?;
                if hosts > 0 {
                    partes.push(format!("{nombre}: {hosts} hosts quedan sin grupo"));
                } else {
                    partes.push(nombre);
                }
            }
            "snippet" => {
                let id = id_de_snippet(conexion, uuid)?;
                let nombre: String = conexion.query_row(
                    "SELECT nombre FROM SNIPPETS WHERE id = ?1",
                    params![id],
                    |fila| fila.get(0),
                )?;
                let hosts = snippets_bd::hosts_con_snippet_al_conectar(conexion, id)?.len();
                if hosts > 0 {
                    partes.push(format!("{nombre}: se quita de {hosts} hosts"));
                } else {
                    partes.push(nombre);
                }
            }
            "tunel" => {
                let id = id_de_tunel(conexion, uuid)?;
                let nombre: String = conexion.query_row(
                    "SELECT nombre FROM TUNELES WHERE id = ?1",
                    params![id],
                    |fila| fila.get(0),
                )?;
                partes.push(nombre);
            }
            "etiqueta" => partes.push(format!("la etiqueta {uuid}")),
            "comprobacion" => partes.push("la comprobación".to_string()),
            _ => {}
        }
    }
    Ok(partes.join(" · "))
}

/// Comprueba si una lista de elementos incluye un host concreto.
pub fn incluye_host(elementos: &[(String, String)], uuid: &str) -> bool {
    elementos
        .iter()
        .any(|(tipo, elemento)| tipo == "host" && elemento == uuid)
}

/// Crea un conflicto de borrado pendiente para que el móvil lo muestre en
/// Conflictos (lo usa el borrado aplazado de la pasada).
pub fn conflicto_borrado_pendiente(
    conexion: &Connection,
    tipo: &str,
    uuid: &str,
    nombre: &str,
) -> Result<()> {
    crate::almacen::conflictos::crear_si_nuevo(
        conexion,
        &NuevoConflicto {
            tipo: crate::almacen::conflictos::TIPO_BORRADO.to_string(),
            elemento_tipo: tipo.to_string(),
            uuid: uuid.to_string(),
            nombre: nombre.to_string(),
            version_perdedora_json: None,
            version_ganadora: None,
            equipo_ganador: None,
        },
    )?;
    Ok(())
}

/// Resuelve un conflicto de borrado aplicando el borrado del elemento.
pub fn aplicar_borrado_de_conflicto(
    conexion: &Connection,
    conflicto: &crate::almacen::conflictos::Conflicto,
) -> Result<()> {
    borrar_elemento(conexion, &conflicto.elemento_tipo, &conflicto.uuid, None)
}

/// Limpia el contexto de un error de ID para el móvil.
pub fn contexto_host(uuid: &str) -> String {
    format!("host {uuid}")
}
