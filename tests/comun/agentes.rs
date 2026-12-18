//! Apoyo común de las pruebas de agentes de la Fase 18b: la clave del equipo,
//! los modos y el `Hola` de la puerta v2. Sustituye a los `sembrar_agente` de
//! cada fichero de pruebas de la F18 (fichas y permisos).
//!
//! Todo escribe en la base de datos del entorno aislado (`rutas`), nunca en la
//! del usuario.

use std::io::Write as _;
use std::os::unix::fs::OpenOptionsExt as _;

use magi::agentes::claves;
use magi::agentes::protocolo::{ClientePuerta, MensajePuertaCliente, VERSION_PUERTA};
use magi::almacen::agentes::{DestinoModo, ModoAgente};
use magi::config::Rutas;
use magi::protocolo::Secreto;

/// Horas de los modos *mirar* y *con aprobación* que da [`dar_modo`] (las de
/// `[agentes] modo_horas` por defecto).
pub const HORAS_POR_DEFECTO: u32 = 8;

/// Minutos de la vía libre que da [`dar_modo`] (los de `[agentes] libre_min`
/// por defecto).
pub const LIBRE_POR_DEFECTO_MIN: u32 = 60;

fn abrir(rutas: &Rutas) -> magi::almacen::Almacen {
    magi::almacen::abrir(&rutas.base_datos()).expect("abriendo la base de datos")
}

/// Genera una clave de agentes y la deja en `CLAVE_AGENTES` (solo la huella y
/// el prefijo). Devuelve la clave en claro, para el `Hola`. No escribe
/// `agentes.clave`.
pub fn sembrar_clave(rutas: &Rutas) -> String {
    let generada = claves::generar().expect("clave");
    let almacen = abrir(rutas);
    almacen
        .fijar_clave_agentes(&generada.hash, &generada.prefijo)
        .expect("guardando la clave de agentes");
    almacen.cerrar().expect("cerrando");
    generada.clave.to_string()
}

/// Como [`sembrar_clave`], y además escribe `agentes.clave` (600) en la carpeta
/// de datos, como lo deja `magi agentes config`, para `magi mcp` y `magi agente`
/// sin `MAGI_AGENTE_CLAVE`.
pub fn sembrar_clave_y_fichero(rutas: &Rutas) -> String {
    let clave = sembrar_clave(rutas);
    std::fs::create_dir_all(&rutas.datos).expect("carpeta de datos");
    let ruta = magi::agentes::clave::ruta(rutas);
    let _ = std::fs::remove_file(&ruta);
    let mut fichero = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&ruta)
        .expect("creando agentes.clave");
    writeln!(fichero, "{clave}").expect("escribiendo agentes.clave");
    // La umask del proceso puede quitar bits, nunca ponerlos: se fija igual.
    std::fs::set_permissions(&ruta, std::os::unix::fs::PermissionsExt::from_mode(0o600))
        .expect("permisos de agentes.clave");
    clave
}

/// Da un modo sobre esos destinos con la duración de siempre: 8 h, o 60 min si
/// es libre. Devuelve su id.
pub fn dar_modo(rutas: &Rutas, modo: ModoAgente, destinos: &[DestinoModo]) -> i64 {
    let minutos = if modo == ModoAgente::Libre {
        LIBRE_POR_DEFECTO_MIN
    } else {
        HORAS_POR_DEFECTO * 60
    };
    dar_modo_por(rutas, modo, destinos, minutos)
}

/// Da un modo con una duración en minutos (la valida el almacén: *libre*, 15,
/// 60 o 240; los demás, horas enteras de 1 a 168).
pub fn dar_modo_por(
    rutas: &Rutas,
    modo: ModoAgente,
    destinos: &[DestinoModo],
    minutos: u32,
) -> i64 {
    let almacen = abrir(rutas);
    let id = almacen
        .dar_modo_agentes(modo, destinos, minutos)
        .expect("dando el modo");
    almacen.cerrar().expect("cerrando");
    id
}

/// Quita un modo, como `x` en la vista Agentes.
pub fn quitar_modo(rutas: &Rutas, id: i64) {
    let almacen = abrir(rutas);
    let _ = almacen.quitar_modo_agentes(id).expect("quitando el modo");
    almacen.cerrar().expect("cerrando");
}

/// El `Hola` de la puerta v2 con esa clave, ese cliente y, si se da, ese nombre
/// declarado.
pub fn hola(clave: &str, cliente: ClientePuerta, nombre: Option<&str>) -> MensajePuertaCliente {
    MensajePuertaCliente::Hola {
        version: VERSION_PUERTA,
        clave: Secreto::nuevo(clave),
        cliente,
        version_app: Some(env!("CARGO_PKG_VERSION").to_string()),
        pid: None,
        nombre: nombre.map(str::to_string),
    }
}
