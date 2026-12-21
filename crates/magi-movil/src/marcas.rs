//! Marcas de sudo en el móvil (Fase 25): lo que otros equipos publicaron en
//! sus ficheros, y el bloqueo de la contraseña de sudo en esos hosts.

use magi_nucleo::almacen::marcas_sudo::{self, MarcaSudo};

use crate::api::{ErrorNucleo, MarcaSudoMovil};
use crate::estado::{con_almacen, EstadoNucleo};

fn a_movil(marca: &MarcaSudo) -> MarcaSudoMovil {
    MarcaSudoMovil {
        equipo: marca.equipo.clone(),
        host_uuid: marca.host_uuid.clone(),
        host_nombre: marca.host_nombre.clone(),
        tipo: marca.tipo.clone(),
        motivo: marca.motivo.clone(),
        desde: marca.desde,
        ptrace: marca.ptrace,
        texto: marca.texto(),
    }
}

/// Todas las marcas de sudo de otros equipos.
pub fn marcas_sudo(estado: &EstadoNucleo) -> Result<Vec<MarcaSudoMovil>, ErrorNucleo> {
    let lista = con_almacen(estado, |almacen| marcas_sudo::listar(almacen.conexion()))?.map_err(
        |error| ErrorNucleo::General {
            detalle: format!("leyendo las marcas de sudo: {error:#}"),
        },
    )?;
    Ok(lista.iter().map(a_movil).collect())
}

/// Las marcas de un host por su uuid.
pub fn marcas_de_host(
    estado: &EstadoNucleo,
    host_uuid: &str,
) -> Result<Vec<MarcaSudoMovil>, ErrorNucleo> {
    let uuid = host_uuid.to_string();
    let lista = con_almacen(estado, move |almacen| {
        marcas_sudo::por_host_uuid(almacen.conexion(), &uuid)
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("leyendo las marcas de sudo: {error:#}"),
    })?;
    Ok(lista.iter().map(a_movil).collect())
}

/// ¿Hay una marca de otro equipo en este host? Devuelve el texto para la
/// persona y anota `marca_sudo_respetada`. Olvida la contraseña de sudo en
/// memoria del host. `anotar` distingue el intento real de un sudo (se anota)
/// de una lectura que solo suelta la contraseña (no se anota).
pub fn bloqueo(
    estado: &EstadoNucleo,
    host_uuid: &str,
    anotar: bool,
) -> Result<Option<String>, ErrorNucleo> {
    let uuid = host_uuid.to_string();
    let marca = con_almacen(estado, move |almacen| {
        marcas_sudo::bloqueo_para_host_uuid(almacen.conexion(), &uuid)
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("leyendo las marcas de sudo: {error:#}"),
    })?;
    let Some(marca) = marca else {
        return Ok(None);
    };
    if let Ok(mut memoria) = estado.sudo_en_memoria.lock() {
        memoria.olvidar(host_uuid);
    }
    if anotar {
        let marca_registro = marca.clone();
        let _ = estado.escritor.con_almacen(move |almacen| {
            let _ = marcas_sudo::anotar_respetada(
                almacen.conexion(),
                Some(marca_registro.host_id),
                &marca_registro.host_nombre,
                &marca_registro,
            );
        });
    }
    Ok(Some(marca.texto()))
}

/// Texto con el que se bloquea si no se pueden leer las marcas: nunca se
/// arriesga a mandar una contraseña por un fallo de lectura.
const ERROR_MARCAS: &str = "no se pudieron leer las marcas de sudo; no se manda la contraseña";

/// Bloqueo sin anotar: para las lecturas de Servicios, que siguen sin
/// contraseña. Devuelve el texto de la marca, si la hay.
pub fn bloqueo_lectura(estado: &EstadoNucleo, host_uuid: &str) -> Option<String> {
    match bloqueo(estado, host_uuid, false) {
        Ok(marca) => marca,
        Err(_) => {
            if let Ok(mut memoria) = estado.sudo_en_memoria.lock() {
                memoria.olvidar(host_uuid);
            }
            Some(ERROR_MARCAS.to_string())
        }
    }
}

/// Bloqueo que anota en REGISTRO: para cualquier camino que iba a mandar una
/// contraseña de sudo.
pub fn bloqueo_sudo(estado: &EstadoNucleo, host_uuid: &str) -> Option<String> {
    match bloqueo(estado, host_uuid, true) {
        Ok(marca) => marca,
        Err(_) => {
            if let Ok(mut memoria) = estado.sudo_en_memoria.lock() {
                memoria.olvidar(host_uuid);
            }
            Some(ERROR_MARCAS.to_string())
        }
    }
}

/// Publica la lista actual y olvida las contraseñas de sudo de los hosts
/// marcados. Se llama al terminar cada pasada de sincronización y al borrar
/// datos. Solo emite el evento si la lista cambió.
pub fn actualizar_y_emitir(estado: &EstadoNucleo) {
    let Ok(lista) = marcas_sudo(estado) else {
        return;
    };
    if let Ok(mut memoria) = estado.sudo_en_memoria.lock() {
        for marca in &lista {
            memoria.olvidar(&marca.host_uuid);
        }
    }
    let cambiada = match estado.marcas_publicadas.lock() {
        Ok(mut anteriores) => {
            if *anteriores == lista {
                false
            } else {
                *anteriores = lista.clone();
                true
            }
        }
        Err(_) => true,
    };
    if cambiada {
        estado.retrollamadas.oyente.marcas_cambiadas(lista);
    }
}

/// ¿La orden de un snippet usa sudo? Se mira sin ejecutarla: al principio de
/// una orden o después de un separador de shell.
pub fn comando_usa_sudo(comando: &str) -> bool {
    for trozo in comando.split(['\n', ';', '&', '|', '(', ')', '`']) {
        let limpio = trozo.trim_start();
        if limpio == "sudo"
            || limpio.starts_with("sudo ")
            || limpio.starts_with("sudo\t")
            || limpio.starts_with("sudo-")
        {
            return true;
        }
    }
    false
}
