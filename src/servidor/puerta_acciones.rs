//! Lo que una petición de agente hace una vez aprobada, y lo que se enseña a la
//! persona antes de aprobar (informe de la Fase 18, §4.3, §4.4, §7.7 y §7.8).
//!
//! Dos pasos por herramienta, que el ciclo de vida de las peticiones
//! (`puerta_peticiones`) encadena sin conocer los detalles de cada una:
//!
//! 1. **`preparar`**, cuando la petición ya pasó la evaluación y antes de dejarla
//!    pendiente: mira lo que haga falta en el host (el fichero actual y su
//!    diff, si `sudo -n` vale, el comando del snippet resuelto...) y devuelve
//!    una [`PeticionPreparada`]: el plan **fijado** (T33: la ejecución usa ESTO,
//!    no relee nada de lo que la persona vio), el detalle para el diálogo de
//!    aprobación y, si procede, lo que necesita la deliberación MAGI.
//! 2. **`ejecutar`**, tras aprobar y volver a evaluar: hace el plan, con el
//!    token de cancelación (`X`, el cierre de la conexión o el plazo) y, si hace
//!    falta, la contraseña de sudo, que llega en `Zeroizing` y nunca sale de
//!    aquí hacia el agente, el log ni REGISTRO.
//!
//! CONTRATO-S2-ACCIONES: el dispatch y los tipos los fija el coordinador. Las
//! pistas de escritura (`puerta_escritura`, y el sudo de `puerta_orden`) y de
//! acciones de servicio y snippets (`puerta_servicio`) completan sus módulos
//! sin cambiar estas firmas.

use std::time::Duration;

use tokio_util::sync::CancellationToken;

use crate::agentes::herramientas::{ErrorPuerta, PeticionRemota, RespuestaHerramienta};
use crate::agentes::peticiones::{DetallePeticionAgente, NecesidadSudo, PlanDeliberacionAgente};
use crate::protocolo::{Accion, Objetivo, Secreto};

use super::puerta_herramientas::Estado;
use super::{puerta_escritura, puerta_orden, puerta_servicio};

/// Lo que pide el agente y necesita aprobación (la parte de la petición de la
/// puerta que ya pasó la evaluación y cuyos argumentos están validados).
// CONTRATO-S2-ACCIONES: lo leen las pistas de escritura, sudo, servicios y snippets; se
// quita cuando lo usen.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub(super) enum Solicitud {
    /// `ejecutar` libre (en *shell*) o con sudo: texto, o lista de argumentos
    /// si lleva sudo. El plazo ya viene acotado a 1-600 s.
    Ejecutar {
        orden: Option<String>,
        argv: Option<Vec<String>>,
        sudo: bool,
        plazo: Duration,
    },
    /// `escribir_fichero`: la ruta ya normalizada y comprobada contra la ruta
    /// pedida, el contenido (hasta 1 MiB) y si puede crear el fichero.
    Escribir {
        ruta: String,
        contenido: String,
        crear: bool,
    },
    /// `accion_servicio`: el objetivo y la acción ya validados.
    AccionServicio { objetivo: Objetivo, accion: Accion },
    /// `lanzar_snippet`: el nombre y las variables que da el agente. La
    /// resolución (destinos, variables, `shell-escape`) la hace `preparar`.
    LanzarSnippet {
        nombre: String,
        variables: std::collections::BTreeMap<String, String>,
    },
}

/// El fichero que había en el host al preparar una escritura (para comprobar
/// que no cambió antes de escribir y para conservar su modo y su dueño).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FicheroExistente {
    pub tamano: u64,
    /// Fecha de modificación, segundos desde la época.
    pub mtime: i64,
    pub sha256: String,
    pub modo: u32,
    pub uid: u32,
    pub gid: u32,
}

/// Lo que hará una escritura aprobada, fijado al prepararla.
// CONTRATO-S2-ACCIONES: lo leen las pistas de escritura, sudo, servicios y snippets; se
// quita cuando lo usen.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub(super) struct PlanEscritura {
    /// La ruta pedida (normalizada) y la real (`realpath`, o la del directorio
    /// más el nombre si el fichero aún no existe).
    pub ruta: String,
    pub real: String,
    pub contenido: String,
    pub crear: bool,
    pub existente: Option<FicheroExistente>,
    /// El fichero (o el directorio, si es nuevo) no es del usuario de la
    /// conexión: se escribe con sudo, orden a orden.
    pub con_sudo: bool,
    /// SHA-256 del contenido nuevo, en hexadecimal (lo anota REGISTRO).
    pub sha256_nuevo: String,
}

/// Lo que hará una orden libre aprobada.
// CONTRATO-S2-ACCIONES: lo leen las pistas de escritura, sudo, servicios y snippets; se
// quita cuando lo usen.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub(super) struct PlanOrden {
    pub orden: Option<String>,
    pub argv: Option<Vec<String>>,
    pub sudo: bool,
    pub plazo: Duration,
}

/// Lo que hará una acción de servicio aprobada.
// CONTRATO-S2-ACCIONES: lo leen las pistas de escritura, sudo, servicios y snippets; se
// quita cuando lo usen.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub(super) struct PlanServicio {
    pub objetivo: Objetivo,
    pub accion: Accion,
}

/// Lo que hará un snippet aprobado (o que no necesitaba aprobación).
// CONTRATO-S2-ACCIONES: lo leen las pistas de escritura, sudo, servicios y snippets; se
// quita cuando lo usen.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub(super) struct PlanSnippet {
    pub snippet_id: i64,
    pub nombre: String,
    /// El comando ya resuelto (variables sustituidas y escapadas con
    /// `shell-escape`): lo que se ejecutará, sin releer SNIPPETS.
    pub comando: String,
    pub critico: bool,
}

/// El plan fijado de una petición.
// CONTRATO-S2-ACCIONES: lo leen las pistas de escritura, sudo, servicios y snippets; se
// quita cuando lo usen.
#[allow(dead_code)]
#[derive(Debug, Clone)]
pub(super) enum PlanPeticion {
    Orden(PlanOrden),
    Escritura(PlanEscritura),
    Servicio(PlanServicio),
    Snippet(PlanSnippet),
}

/// El resultado de `preparar`.
#[derive(Debug, Clone)]
pub(super) struct PeticionPreparada {
    pub plan: PlanPeticion,
    /// `ejecutar`, `escribir_fichero`, `accion_servicio` o `lanzar_snippet`.
    pub herramienta: &'static str,
    /// El objetivo en una línea para la lista de peticiones y la actividad (se
    /// tapa y se recorta antes de enseñarlo o anotarlo).
    pub resumen: String,
    /// El detalle del diálogo de aprobación, sin los datos de la petición
    /// (agente, host, nivel y fechas), que rellena el ciclo de vida.
    pub detalle: DetallePeticionAgente,
    pub sudo: NecesidadSudo,
    /// Si la petición pasa por la deliberación MAGI (snippet crítico, acción de
    /// servicio que deja algo parado o un host con verificaciones): lo que esta
    /// necesita. El ciclo de vida añade lo de los hosts con verificaciones.
    pub deliberacion: Option<PlanDeliberacionAgente>,
    /// Esta petición no pide aprobación (un snippet que no es crítico): se
    /// ejecuta al momento.
    pub sin_aprobacion: bool,
}

/// Prepara una petición que puede necesitar aprobación.
pub(super) async fn preparar(
    estado: &Estado,
    peticion: &PeticionRemota,
    solicitud: &Solicitud,
) -> Result<PeticionPreparada, ErrorPuerta> {
    match solicitud {
        Solicitud::Ejecutar { .. } => puerta_orden::preparar(estado, peticion, solicitud).await,
        Solicitud::Escribir { .. } => puerta_escritura::preparar(estado, peticion, solicitud).await,
        Solicitud::AccionServicio { .. } | Solicitud::LanzarSnippet { .. } => {
            puerta_servicio::preparar(estado, peticion, solicitud).await
        }
    }
}

/// Hace el plan de una petición ya aprobada y vuelta a evaluar. Cancelable.
pub(super) async fn ejecutar(
    estado: &Estado,
    peticion: &PeticionRemota,
    plan: &PlanPeticion,
    sudo: Option<Secreto>,
    cancelar: &CancellationToken,
) -> Result<RespuestaHerramienta, ErrorPuerta> {
    match plan {
        PlanPeticion::Orden(plan) => {
            puerta_orden::ejecutar(estado, peticion, plan, sudo, cancelar).await
        }
        PlanPeticion::Escritura(plan) => {
            puerta_escritura::ejecutar(estado, peticion, plan, sudo, cancelar).await
        }
        PlanPeticion::Servicio(plan) => {
            puerta_servicio::ejecutar_servicio(estado, peticion, plan, sudo, cancelar).await
        }
        PlanPeticion::Snippet(plan) => {
            puerta_servicio::ejecutar_snippet(estado, peticion, plan, cancelar).await
        }
    }
}
