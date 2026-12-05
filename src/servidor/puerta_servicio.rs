//! `accion_servicio` y `lanzar_snippet` (informe de la Fase 18, §5.1, §7.2 y
//! §4.3): las acciones de la vista Servicios con sus reglas, y los snippets con
//! los mismos destinos, variables y deliberación que usa el escritorio.
//!
//! CONTRATO-S2-ACCIONES: la completa la pista de acciones de servicio y
//! snippets.
// CONTRATO-S2-ACCIONES: se quita cuando el ciclo de vida de las peticiones use todo esto.
#![allow(dead_code)]

use tokio_util::sync::CancellationToken;

use crate::agentes::herramientas::{ErrorPuerta, PeticionRemota, RespuestaHerramienta};
use crate::agentes::protocolo::CodigoError;
use crate::protocolo::Secreto;

use super::puerta_acciones::{PeticionPreparada, PlanServicio, PlanSnippet, Solicitud};
use super::puerta_herramientas::Estado;

fn sin_implementar() -> ErrorPuerta {
    ErrorPuerta::nuevo(
        CodigoError::FalloRemoto,
        "accion_servicio y lanzar_snippet sin implementar",
    )
}

/// Prepara una acción de servicio o un snippet.
pub(super) async fn preparar(
    _estado: &Estado,
    _peticion: &PeticionRemota,
    _solicitud: &Solicitud,
) -> Result<PeticionPreparada, ErrorPuerta> {
    Err(sin_implementar())
}

/// Hace una acción de servicio aprobada.
pub(super) async fn ejecutar_servicio(
    _estado: &Estado,
    _peticion: &PeticionRemota,
    _plan: &PlanServicio,
    _sudo: Option<Secreto>,
    _cancelar: &CancellationToken,
) -> Result<RespuestaHerramienta, ErrorPuerta> {
    Err(sin_implementar())
}

/// Lanza un snippet aprobado (o que no necesitaba aprobación).
pub(super) async fn ejecutar_snippet(
    _estado: &Estado,
    _peticion: &PeticionRemota,
    _plan: &PlanSnippet,
    _cancelar: &CancellationToken,
) -> Result<RespuestaHerramienta, ErrorPuerta> {
    Err(sin_implementar())
}
