//! `escribir_fichero` (informe de la Fase 18, §4.4 y §7.7): diff en el
//! servidor, comprobación de que el fichero no cambió, escritura con el
//! renombrador de `sftp.rs` o con sudo por `agentes.sh`.
//!
//! CONTRATO-S2-ACCIONES: la completa la pista de escritura y sudo.
// CONTRATO-S2-ACCIONES: se quita cuando el ciclo de vida de las peticiones use todo esto.
#![allow(dead_code)]

use tokio_util::sync::CancellationToken;

use crate::agentes::herramientas::{ErrorPuerta, PeticionRemota, RespuestaHerramienta};
use crate::agentes::protocolo::CodigoError;
use crate::protocolo::Secreto;

use super::puerta_acciones::{PeticionPreparada, PlanEscritura, Solicitud};
use super::puerta_herramientas::Estado;

fn sin_implementar() -> ErrorPuerta {
    ErrorPuerta::nuevo(CodigoError::FalloRemoto, "escribir_fichero sin implementar")
}

/// Mira el fichero actual, calcula el diff y fija el plan.
pub(super) async fn preparar(
    _estado: &Estado,
    _peticion: &PeticionRemota,
    _solicitud: &Solicitud,
) -> Result<PeticionPreparada, ErrorPuerta> {
    Err(sin_implementar())
}

/// Escribe lo aprobado, tras comprobar que el fichero no cambió.
pub(super) async fn ejecutar(
    _estado: &Estado,
    _peticion: &PeticionRemota,
    _plan: &PlanEscritura,
    _sudo: Option<Secreto>,
    _cancelar: &CancellationToken,
) -> Result<RespuestaHerramienta, ErrorPuerta> {
    Err(sin_implementar())
}
