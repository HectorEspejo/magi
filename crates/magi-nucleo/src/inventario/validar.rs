//! Validación campo a campo del inventario (Fase 26). Cada error lleva el
//! campo al que afecta y un mensaje legible; el escritorio usa el primero en el
//! mismo orden de siempre y el móvil los pinta debajo de cada campo.

use std::collections::HashMap;

use rusqlite::{params, Connection, OptionalExtension};

use crate::almacen::{
    comprobaciones_servicio, hosts as hosts_bd, snippets as snippets_bd, tuneles as tuneles_bd,
};
use crate::deliberacion::DatosVerificaciones;
use crate::escritorio::TipoHost;
use crate::modelo::{
    validar_direccion, validar_keepalive, validar_nombre, validar_opciones_extra, validar_salto,
    validar_tunel as validar_tunel_datos, validar_usuario, validar_y_normalizar_host, DatosHost,
    DatosTunel, Host,
};
use crate::servicios::TipoObjetivo;
use crate::snippets::{self, DatosSnippet};

/// Error de validación de un campo concreto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorCampo {
    pub campo: String,
    pub mensaje: String,
}

impl ErrorCampo {
    pub fn nuevo(campo: impl Into<String>, mensaje: impl Into<String>) -> Self {
        Self {
            campo: campo.into(),
            mensaje: mensaje.into(),
        }
    }
}

/// ¿Esta línea de `opciones_extra` es un reenvío que MAGI representa como
/// túnel? Copia de la regla del escritorio, para que el móvil no acepte lo que
/// el escritorio rechaza (Fase 26).
pub fn reenvio_gestionado(linea: &str) -> bool {
    let linea = linea.trim();
    if linea.is_empty() || linea.starts_with('#') {
        return false;
    }
    let Some((nombre, valor)) = linea.split_once(char::is_whitespace) else {
        return false;
    };
    let tipo = match nombre.to_lowercase().as_str() {
        "localforward" => Some(0u8),
        "remoteforward" => Some(1),
        "dynamicforward" => Some(2),
        _ => None,
    };
    let Some(tipo) = tipo else {
        return false;
    };
    let partes: Vec<&str> = valor
        .split_whitespace()
        .map(sin_comillas)
        .filter(|parte| !parte.is_empty())
        .collect();
    let (escucha, destino) = match (tipo, partes.as_slice()) {
        (2, [escucha]) => (*escucha, None),
        (2, _) => return false,
        (_, [escucha, destino]) => (*escucha, Some(*destino)),
        _ => return false,
    };
    if partir_escucha(escucha).is_none() {
        return false;
    }
    destino.is_none_or(|destino| partir_destino(destino).is_some())
}

fn sin_comillas(valor: &str) -> &str {
    let valor = valor.trim();
    if valor.len() >= 2 {
        let primera = valor.chars().next().unwrap_or(' ');
        let ultima = valor.chars().last().unwrap_or(' ');
        if (primera == '"' && ultima == '"') || (primera == '\'' && ultima == '\'') {
            return &valor[1..valor.len() - 1];
        }
    }
    valor
}

fn partir_escucha(texto: &str) -> Option<String> {
    if texto.parse::<u16>().is_ok() {
        return Some(texto.to_string());
    }
    let (direccion, puerto) = crate::modelo::partir_direccion_puerto(texto)?;
    Some(crate::modelo::juntar_direccion_puerto(&direccion, puerto))
}

fn partir_destino(texto: &str) -> Option<String> {
    let (direccion, puerto) = crate::modelo::partir_direccion_puerto(texto)?;
    Some(crate::modelo::juntar_direccion_puerto(&direccion, puerto))
}

/// Valida una línea de opciones extra que no sea un reenvío gestionado.
pub fn validar_reenvios_gestionados(texto: &str) -> Result<(), String> {
    for (indice, linea) in texto.lines().enumerate() {
        if reenvio_gestionado(linea) {
            let directiva = linea.split_whitespace().next().unwrap_or_default();
            return Err(format!(
                "línea {}: «{directiva}» ya la gestiona MAGI; usa los túneles de la ficha",
                indice + 1
            ));
        }
    }
    Ok(())
}

fn campo_de_mensaje_host(mensaje: &str) -> String {
    let minusculas = mensaje.to_lowercase();
    if minusculas.contains("tipo") {
        "tipo".to_string()
    } else if minusculas.contains("dirección") || minusculas.contains("voxl escucha") {
        "direccion".to_string()
    } else if minusculas.contains("usuario") {
        "usuario".to_string()
    } else if minusculas.contains("puerto") {
        "puerto".to_string()
    } else if minusculas.contains("a través")
        || minusculas.contains("ciclo")
        || minusculas.contains("salto")
    {
        "salto".to_string()
    } else if minusculas.contains("escritorio") || minusculas.contains("opciones") {
        "escritorio_opciones".to_string()
    } else if minusculas.contains("contraseña") || minusculas.contains("identidad") {
        "identidad".to_string()
    } else {
        "general".to_string()
    }
}

/// Valida un host contra el inventario actual. Devuelve todos los errores por
/// campo (no solo el primero): el móvil los enseña debajo de cada campo y el
/// escritorio usa el primero, que es el mismo que daba antes.
///
/// Muta `datos` igual que `validar_y_normalizar_host`: normaliza el dominio
/// RDP, fija 127.0.0.1 en voxl y limpia lo que no aplica al tipo.
pub fn validar_host(
    conexion: &Connection,
    host_id: Option<i64>,
    datos: &mut DatosHost,
) -> Vec<ErrorCampo> {
    let mut errores = Vec::new();
    if let Err(motivo) = validar_nombre(&datos.nombre) {
        errores.push(ErrorCampo::nuevo("nombre", motivo));
    }
    match hosts_bd::existe_nombre(conexion, &datos.nombre, host_id) {
        Ok(true) => errores.push(ErrorCampo::nuevo(
            "nombre",
            format!("ya existe un host con el nombre «{}»", datos.nombre),
        )),
        Ok(false) => {}
        Err(error) => errores.push(ErrorCampo::nuevo("nombre", error.to_string())),
    }
    if let Err(motivo) = validar_direccion(&datos.direccion) {
        errores.push(ErrorCampo::nuevo("direccion", motivo));
    }
    if let Err(motivo) = validar_usuario(datos.usuario.as_deref()) {
        errores.push(ErrorCampo::nuevo("usuario", motivo));
    }
    if datos.puerto == 0 {
        errores.push(ErrorCampo::nuevo("puerto", "puerto fuera de rango"));
    }
    let hosts: HashMap<i64, Host> = match hosts_bd::listar(conexion) {
        Ok(lista) => lista.into_iter().map(|host| (host.id, host)).collect(),
        Err(error) => {
            errores.push(ErrorCampo::nuevo("general", error.to_string()));
            return errores;
        }
    };
    let tipo_guardado = host_id.and_then(|id| hosts.get(&id).map(|host| host.tipo));
    // Se llama a la función común para conservar las mismas reglas y
    // normalizaciones; su error se añade por campo si no había ya otro en ese
    // campo.
    if let Err(motivo) = validar_y_normalizar_host(datos, host_id, tipo_guardado, &hosts) {
        let campo = campo_de_mensaje_host(&motivo);
        if !errores.iter().any(|error| error.campo == campo) {
            errores.push(ErrorCampo::nuevo(campo, motivo));
        }
    }
    // Validación detallada por campo, en el mismo orden de la TUI.
    if let Some(salto_id) = datos.salto_host_id {
        match hosts.get(&salto_id) {
            None => {
                if !errores.iter().any(|error| error.campo == "salto") {
                    errores.push(ErrorCampo::nuevo(
                        "salto",
                        "el host «a través de» no existe",
                    ));
                }
            }
            Some(salto)
                if !salto.tipo.es_ssh() && !errores.iter().any(|error| error.campo == "salto") =>
            {
                errores.push(ErrorCampo::nuevo(
                    "salto",
                    "«a través de» tiene que ser un host SSH",
                ));
            }
            _ => {}
        }
        if let Err(motivo) = validar_salto(host_id, datos.salto_host_id, &hosts) {
            if !errores.iter().any(|error| error.campo == "salto") {
                errores.push(ErrorCampo::nuevo("salto", motivo));
            }
        }
    }
    if let Err(motivo) = datos.escritorio_opciones.validar(datos.tipo) {
        if !errores
            .iter()
            .any(|error| error.campo == "escritorio_opciones")
        {
            errores.push(ErrorCampo::nuevo("escritorio_opciones", motivo));
        }
    }
    if datos.tipo == TipoHost::Voxl {
        if datos.salto_host_id.is_none() && !errores.iter().any(|error| error.campo == "salto") {
            errores.push(ErrorCampo::nuevo(
                "salto",
                "voxl se arranca en un host SSH: elige «a través de»",
            ));
        }
        if datos.puerto < 1024 && !errores.iter().any(|error| error.campo == "puerto") {
            errores.push(ErrorCampo::nuevo(
                "puerto",
                "voxl escucha como usuario normal: usa un puerto desde 1024",
            ));
        }
    }
    if datos.tipo.es_ssh() {
        if let Err(motivo) = validar_keepalive(datos.keepalive_seg) {
            errores.push(ErrorCampo::nuevo("keepalive", motivo));
        }
        if let Err(motivo) = validar_opciones_extra(&datos.opciones_extra) {
            errores.push(ErrorCampo::nuevo("opciones_extra", motivo));
        }
        if let Err(motivo) = validar_reenvios_gestionados(&datos.opciones_extra) {
            if !errores.iter().any(|error| error.campo == "opciones_extra") {
                errores.push(ErrorCampo::nuevo("opciones_extra", motivo));
            }
        }
        if let Err(motivo) = crate::modelo::normalizar_servicios(&datos.servicios) {
            errores.push(ErrorCampo::nuevo("servicios", motivo));
        }
    }
    errores
}

/// Comprueba si un nombre de host ya existe (excluyendo un id).
pub fn nombre_de_host_repetido(
    conexion: &Connection,
    nombre: &str,
    excluyendo: Option<i64>,
) -> bool {
    hosts_bd::existe_nombre(conexion, nombre, excluyendo).unwrap_or(false)
}

/// Valida las verificaciones de un host (Fase 6/13) por campo.
pub fn validar_verificaciones_campos(datos: &DatosVerificaciones) -> Vec<ErrorCampo> {
    let mut errores = Vec::new();
    if datos.backup
        && datos
            .backup_ruta
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .is_empty()
    {
        errores.push(ErrorCampo::nuevo("backup_ruta", "falta la ruta del backup"));
    }
    if datos.backup
        && datos
            .backup_patron
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .is_empty()
    {
        errores.push(ErrorCampo::nuevo(
            "backup_patron",
            "falta el patrón del backup",
        ));
    }
    if datos.tests
        && datos
            .tests_comando
            .as_deref()
            .map(str::trim)
            .unwrap_or("")
            .is_empty()
    {
        errores.push(ErrorCampo::nuevo(
            "tests_comando",
            "falta el comando de los tests",
        ));
    }
    if errores.is_empty() {
        if let Err(motivo) = crate::deliberacion::validar_verificaciones(datos) {
            errores.push(ErrorCampo::nuevo("verificaciones", motivo));
        }
    }
    errores
}

/// Valida un snippet por campo, con las reglas del escritorio (normaliza antes
/// igual que el almacén). `id` es el snippet que se edita, si existe.
pub fn validar_snippet(
    conexion: &Connection,
    id: Option<i64>,
    datos: &DatosSnippet,
) -> Vec<ErrorCampo> {
    let datos = snippets::normalizar(datos.clone());
    let mut errores = Vec::new();
    if datos.nombre.is_empty() {
        errores.push(ErrorCampo::nuevo("nombre", "el snippet necesita un nombre"));
    } else if datos.nombre.chars().count() > 80 {
        errores.push(ErrorCampo::nuevo(
            "nombre",
            "el nombre no puede pasar de 80 caracteres",
        ));
    } else if datos.nombre.chars().any(char::is_control) {
        errores.push(ErrorCampo::nuevo(
            "nombre",
            "el nombre no puede llevar caracteres de control",
        ));
    }
    if !datos.nombre.is_empty() {
        let repetido: Option<i64> = conexion
            .query_row(
                "SELECT id FROM SNIPPETS WHERE nombre = ?1 AND id <> ?2",
                params![datos.nombre, id.unwrap_or(-1)],
                |fila| fila.get(0),
            )
            .optional()
            .ok()
            .flatten();
        if repetido.is_some() && !errores.iter().any(|e| e.campo == "nombre") {
            errores.push(ErrorCampo::nuevo(
                "nombre",
                format!("ya existe un snippet con el nombre «{}»", datos.nombre),
            ));
        }
    }
    if datos.comando.trim().is_empty() {
        errores.push(ErrorCampo::nuevo(
            "comando",
            "el comando no puede estar vacío",
        ));
    } else if datos.comando.contains('\0') {
        errores.push(ErrorCampo::nuevo(
            "comando",
            "el comando no puede llevar el carácter nulo",
        ));
    } else if let Err(motivo) = snippets::variables::validar_contexto(&datos.comando) {
        errores.push(ErrorCampo::nuevo("comando", motivo));
    }
    if !(snippets::TIMEOUT_MIN..=snippets::TIMEOUT_MAX).contains(&datos.timeout_seg) {
        errores.push(ErrorCampo::nuevo(
            "timeout",
            format!(
                "el timeout debe estar entre {} y {} segundos",
                snippets::TIMEOUT_MIN,
                snippets::TIMEOUT_MAX
            ),
        ));
    }
    if datos.destinos.is_empty() {
        errores.push(ErrorCampo::nuevo(
            "destinos",
            "el snippet necesita al menos un destino (etiqueta o host)",
        ));
    }
    for destino in &datos.destinos {
        if let snippets::Destino::Host { id, .. } = destino {
            if conexion
                .query_row(
                    "SELECT COUNT(*) FROM HOSTS WHERE id = ?1",
                    params![id],
                    |fila| fila.get::<_, i64>(0),
                )
                .unwrap_or(0)
                == 0
            {
                errores.push(ErrorCampo::nuevo(
                    "destinos",
                    "el snippet apunta a un host que ya no existe",
                ));
                break;
            }
        }
    }
    if errores.is_empty() {
        if let Err(motivo) = snippets::validar(&datos) {
            let campo = if motivo.contains("timeout") {
                "timeout"
            } else if motivo.contains("destino") {
                "destinos"
            } else if motivo.contains("nombre") {
                "nombre"
            } else {
                "comando"
            };
            errores.push(ErrorCampo::nuevo(campo, motivo));
        }
    }
    errores
}

/// Valida un túnel por campo, con las reglas del escritorio. Devuelve también
/// los avisos (escucha no local, puerto privilegiado…).
pub fn validar_tunel(
    conexion: &Connection,
    id: Option<i64>,
    datos: &DatosTunel,
) -> (Vec<ErrorCampo>, Vec<String>) {
    let mut errores = Vec::new();
    let mut avisos = Vec::new();
    if let Err(motivo) = validar_nombre(&datos.nombre) {
        errores.push(ErrorCampo::nuevo("nombre", motivo));
    }
    if datos.host_id <= 0 {
        errores.push(ErrorCampo::nuevo("host", "el túnel necesita un host"));
    } else {
        let fila: Option<(String, String)> = conexion
            .query_row(
                "SELECT COALESCE(uuid, ''), tipo FROM HOSTS WHERE id = ?1",
                params![datos.host_id],
                |fila| Ok((fila.get(0)?, fila.get(1)?)),
            )
            .optional()
            .ok()
            .flatten();
        match fila {
            None => errores.push(ErrorCampo::nuevo("host", "el host del túnel no existe")),
            Some((_, tipo)) if tipo != "ssh" => errores.push(ErrorCampo::nuevo(
                "host",
                "solo los hosts SSH tienen túneles",
            )),
            Some((uuid, _)) => {
                let repetido: Option<i64> = conexion
                    .query_row(
                        "SELECT id FROM TUNELES WHERE host_id = ?1 AND nombre = ?2 AND id <> ?3",
                        params![datos.host_id, datos.nombre.trim(), id.unwrap_or(-1)],
                        |fila| fila.get(0),
                    )
                    .optional()
                    .ok()
                    .flatten();
                if repetido.is_some() && !errores.iter().any(|e| e.campo == "nombre") {
                    errores.push(ErrorCampo::nuevo(
                        "nombre",
                        format!(
                            "ya existe un túnel con el nombre «{}» en ese host",
                            datos.nombre.trim()
                        ),
                    ));
                }
                let _ = uuid;
            }
        }
    }
    match validar_tunel_datos(datos) {
        Ok(()) => {
            if let Some((direccion, _)) = crate::modelo::partir_direccion_puerto(&datos.escucha) {
                let _ = direccion;
                if let Some(aviso) = crate::modelo::aviso_escucha(datos.tipo, &datos.escucha) {
                    avisos.push(aviso);
                }
            }
            if let Some(nombre) =
                tuneles_bd::duplicado(conexion, datos.tipo, &datos.escucha, datos.host_id, id)
                    .ok()
                    .flatten()
            {
                errores.push(ErrorCampo::nuevo(
                    "escucha",
                    format!(
                        "ya hay un túnel {} escuchando en {} ({})",
                        datos.tipo.etiqueta(),
                        datos.escucha,
                        nombre
                    ),
                ));
            }
        }
        Err(motivo) => {
            let campo = if motivo.contains("nombre") {
                "nombre"
            } else if motivo.contains("host") {
                "host"
            } else if motivo.contains("destino") {
                "destino"
            } else {
                "escucha"
            };
            if !errores.iter().any(|error| error.campo == campo) {
                errores.push(ErrorCampo::nuevo(campo, motivo));
            }
        }
    }
    (errores, avisos)
}

/// Valida una comprobación propia de servicio o contenedor (F13).
pub fn validar_comprobacion(
    host_id: i64,
    objetivo_tipo: &str,
    objetivo: &str,
    comando: &str,
) -> Vec<ErrorCampo> {
    let mut errores = Vec::new();
    let Some(tipo) = TipoObjetivo::desde_texto(objetivo_tipo) else {
        return vec![ErrorCampo::nuevo(
            "objetivo_tipo",
            format!("tipo de objetivo desconocido: «{objetivo_tipo}»"),
        )];
    };
    if host_id <= 0 {
        errores.push(ErrorCampo::nuevo(
            "host",
            "la comprobación necesita un host",
        ));
    }
    match comprobaciones_servicio::validar(tipo, objetivo, comando) {
        Ok(()) => {}
        Err(motivo) => {
            let campo = if motivo.contains("nombre") || motivo.contains("objetivo") {
                if tipo == TipoObjetivo::Unidad || tipo == TipoObjetivo::Proyecto {
                    if crate::servicios::orden::validar_objetivo(&crate::servicios::Objetivo {
                        tipo,
                        nombre: objetivo.trim().to_string(),
                    })
                    .is_err()
                    {
                        "objetivo"
                    } else {
                        "comando"
                    }
                } else {
                    "objetivo"
                }
            } else {
                "comando"
            };
            errores.push(ErrorCampo::nuevo(campo, motivo));
        }
    }
    errores
}

/// Ayuda a comprobar la existencia de un snippet por nombre.
pub fn snippet_por_nombre_existe(conexion: &Connection, nombre: &str) -> bool {
    snippets_bd::por_nombre(conexion, nombre)
        .ok()
        .flatten()
        .is_some()
}
