//! Las herramientas de la puerta que tocan un host: lo que `evaluar` del
//! núcleo de la puerta (`servidor/puerta.rs`) ya dejó pasar. Todo lo remoto va
//! por el pool (`conexion_para_canal`), sin diálogos, con plazo, y todo lo que
//! vuelve al agente pasa por `agentes::salida::salida_para_agente`.
//!
//! CONTRATO-S1-REMOTO: las firmas las fija el coordinador; la pista de las
//! herramientas remotas completa los cuerpos (hoy devuelven «no implementado»)
//! y quita el `allow(dead_code)` cuando el núcleo de la puerta las use.
#![allow(dead_code)]

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::Mutex;

use crate::agentes::herramientas::{ErrorPuerta, PeticionRemota, RespuestaHerramienta};
use crate::agentes::protocolo::CodigoError;

use super::EstadoServidor;

type Estado = Arc<Mutex<EstadoServidor>>;
type Resultado = Result<RespuestaHerramienta, ErrorPuerta>;

fn sin_implementar() -> ErrorPuerta {
    ErrorPuerta::nuevo(CodigoError::FalloRemoto, "herramienta sin implementar")
}

/// `estado_host`: sondea el host ahora con el script de Flota.
pub(super) async fn estado_host(_estado: &Estado, _peticion: &PeticionRemota) -> Resultado {
    Err(sin_implementar())
}

/// `listar_directorio`: hasta 1000 entradas por SFTP. `ruta` llega ya
/// normalizada y clasificada.
pub(super) async fn listar_directorio(
    _estado: &Estado,
    _peticion: &PeticionRemota,
    _ruta: &str,
) -> Resultado {
    Err(sin_implementar())
}

/// `leer_fichero`: un tramo de un fichero de texto por SFTP. `ruta` llega ya
/// normalizada y comprobada (sensibles); `tope_kib` ya acotado a
/// `tope_lectura_kib`.
pub(super) async fn leer_fichero(
    _estado: &Estado,
    _peticion: &PeticionRemota,
    _ruta: &str,
    _desde: u64,
    _tope_kib: usize,
) -> Resultado {
    Err(sin_implementar())
}

/// `logs`: las últimas `lineas` (hasta 500) del journal de una unidad o de un
/// contenedor; `desde` es `10m`, `1h` o `1d`. En *mirar* no se pide sudo:
/// si hiciera falta, `necesita_sudo`.
pub(super) async fn logs(
    _estado: &Estado,
    _peticion: &PeticionRemota,
    _objetivo: &str,
    _lineas: u32,
    _desde: Option<&str>,
) -> Resultado {
    Err(sin_implementar())
}

/// `servicios`: servicios, timers y contenedores del host, como la vista
/// Servicios.
pub(super) async fn servicios(_estado: &Estado, _peticion: &PeticionRemota) -> Resultado {
    Err(sin_implementar())
}

/// `ejecutar` con una orden de lectura (`agentes::ordenes_lectura`): sin
/// aprobación, siempre con plazo y tope de salida.
pub(super) async fn ejecutar_lectura(
    _estado: &Estado,
    _peticion: &PeticionRemota,
    _orden: &str,
    _plazo: Duration,
) -> Resultado {
    Err(sin_implementar())
}
