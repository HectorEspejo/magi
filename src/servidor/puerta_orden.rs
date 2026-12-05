//! `ejecutar` libre y con sudo (informe de la Fase 18, §5.1 y §7.8).
//!
//! CONTRATO-S2-ACCIONES: hoy solo la orden libre en texto y sin sudo, que usa el
//! mismo script de las órdenes de lectura (`puerta_exec::ejecutar_texto`) pero
//! con el plazo del agente y tras la aprobación de la persona. La pista de
//! escritura y sudo la completa: `argv` con sudo orden a orden (`sudo -S -p ''`,
//! nunca `sudo sh -c`), la contraseña por la entrada estándar y la comprobación
//! previa de `sudo -n`.
// CONTRATO-S2-ACCIONES: se quita cuando el ciclo de vida de las peticiones use todo esto.
#![allow(dead_code)]

use std::time::Duration;

use tokio_util::sync::CancellationToken;

use crate::agentes::herramientas::{ErrorPuerta, PeticionRemota, RespuestaHerramienta};
use crate::agentes::peticiones::{DetallePeticionAgente, NecesidadSudo};
use crate::agentes::protocolo::CodigoError;
use crate::protocolo::Secreto;

use super::puerta_acciones::{PeticionPreparada, PlanOrden, PlanPeticion, Solicitud};
use super::puerta_exec::ejecutar_texto;
use super::puerta_herramientas::Estado;

/// Prepara una orden libre: fija el plan y enseña la orden entera.
pub(super) async fn preparar(
    _estado: &Estado,
    peticion: &PeticionRemota,
    solicitud: &Solicitud,
) -> Result<PeticionPreparada, ErrorPuerta> {
    let Solicitud::Ejecutar {
        orden,
        argv,
        sudo,
        plazo,
    } = solicitud
    else {
        return Err(ErrorPuerta::nuevo(
            CodigoError::PeticionInvalida,
            "Petición no válida.",
        ));
    };
    if *sudo || argv.is_some() {
        // CONTRATO-S2-ACCIONES: sudo y argv, de la pista de escritura y sudo.
        return Err(ErrorPuerta::nuevo(
            CodigoError::FalloRemoto,
            "ejecutar con sudo llega con la pista de escritura y sudo",
        ));
    }
    let texto = orden.clone().unwrap_or_default();
    let detalle = DetallePeticionAgente {
        peticion: 0,
        agente: String::new(),
        host_id: peticion.host.id,
        host: peticion.host.nombre.clone(),
        herramienta: "ejecutar".to_string(),
        nivel: String::new(),
        creada_epoca: 0,
        caduca_epoca: 0,
        sudo: NecesidadSudo::No,
        orden: Some(texto.clone()),
        plazo_seg: Some(plazo.as_secs() as u32),
        ruta: None,
        cabecera: None,
        diff: None,
        bytes_antes: None,
        bytes_despues: None,
        sha256_actual: None,
        objetivo: None,
        accion: None,
        snippet: None,
        comando: None,
        plan: None,
    };
    Ok(PeticionPreparada {
        plan: PlanPeticion::Orden(PlanOrden {
            orden: Some(texto.clone()),
            argv: None,
            sudo: false,
            plazo: *plazo,
        }),
        herramienta: "ejecutar",
        resumen: texto,
        detalle,
        sudo: NecesidadSudo::No,
        deliberacion: None,
        sin_aprobacion: false,
    })
}

/// Ejecuta una orden libre aprobada, con plazo y cancelable.
pub(super) async fn ejecutar(
    estado: &Estado,
    peticion: &PeticionRemota,
    plan: &PlanOrden,
    _sudo: Option<Secreto>,
    cancelar: &CancellationToken,
) -> Result<RespuestaHerramienta, ErrorPuerta> {
    let Some(orden) = plan.orden.as_deref() else {
        return Err(ErrorPuerta::nuevo(
            CodigoError::PeticionInvalida,
            "Petición no válida.",
        ));
    };
    let margen = Duration::from_secs(5);
    tokio::select! {
        resultado = ejecutar_texto(estado, peticion, orden, plan.plazo) => resultado,
        () = cancelar.cancelled() => Err(ErrorPuerta::nuevo(
            CodigoError::Cortada,
            "La persona cortó la petición.",
        )),
        () = tokio::time::sleep(plan.plazo + margen + Duration::from_secs(60)) => Err(ErrorPuerta::nuevo(
            CodigoError::PlazoAgotado,
            "La orden pasó su plazo.",
        )),
    }
}
