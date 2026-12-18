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
//! Este módulo solo reparte: cada herramienta vive en su módulo
//! (`puerta_orden`, `puerta_escritura`, `puerta_servicio` y, desde la Fase 18b,
//! `puerta_sftp` para la lectura de un sensible en *con aprobación*).

use std::time::Duration;

use tokio_util::sync::CancellationToken;

use crate::agentes::herramientas::{ErrorPuerta, PeticionRemota, RespuestaHerramienta};
use crate::agentes::peticiones::{DetallePeticionAgente, NecesidadSudo, PlanDeliberacionAgente};
use crate::protocolo::{Accion, Objetivo, Secreto};

use super::puerta_herramientas::Estado;
use super::{puerta_escritura, puerta_orden, puerta_servicio, puerta_sftp};

/// Lo que pide el agente y necesita aprobación (la parte de la petición de la
/// puerta que ya pasó la evaluación y cuyos argumentos están validados).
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
    /// `leer_fichero` de un sensible en *con aprobación* (Fase 18b, §7.3): la
    /// ruta ya normalizada, el byte desde el que leer y el tope ya validado.
    /// CONTRATO-S1-PETICIONES: lo arma `solicitud_de` y lo prepara
    /// `puerta_sftp::preparar_lectura`.
    #[expect(dead_code, reason = "CONTRATO-S1-PETICIONES")]
    Leer {
        ruta: String,
        desde: u64,
        tope_kib: usize,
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
    /// Si el destino ya se sustituyó (la comparten todas las copias del plan: la
    /// tarea que escribe y el cierre de la petición, que anota en REGISTRO la
    /// escritura de una petición cortada).
    pub marca: puerta_escritura::MarcaSustitucion,
}

/// Lo que hará una orden libre aprobada.
#[derive(Debug, Clone)]
pub(super) struct PlanOrden {
    pub orden: Option<String>,
    pub argv: Option<Vec<String>>,
    pub sudo: bool,
    pub plazo: Duration,
}

/// Lo que hará una acción de servicio aprobada.
#[derive(Debug, Clone)]
pub(super) struct PlanServicio {
    pub objetivo: Objetivo,
    pub accion: Accion,
}

/// Lo que hará un snippet aprobado (o que no necesitaba aprobación).
#[derive(Debug, Clone)]
pub(super) struct PlanSnippet {
    pub snippet_id: i64,
    pub nombre: String,
    /// El comando ya resuelto (variables sustituidas y escapadas con
    /// `shell-escape`): lo que se ejecutará, sin releer SNIPPETS.
    pub comando: String,
    pub critico: bool,
    /// El plazo del snippet (`SNIPPETS.timeout_seg`, de 5 a 3600 s), fijado con
    /// el comando: la ejecución tampoco relee SNIPPETS para saberlo.
    pub timeout_seg: u32,
}

/// Lo que hará la lectura aprobada de un sensible (Fase 18b): se lee con los
/// sensibles permitidos y se contesta con un `Resultado`.
#[derive(Debug, Clone)]
#[expect(dead_code, reason = "CONTRATO-S1-PETICIONES")]
pub(super) struct PlanLectura {
    pub ruta: String,
    pub desde: u64,
    pub tope_kib: usize,
}

/// El plan fijado de una petición.
#[derive(Debug, Clone)]
pub(super) enum PlanPeticion {
    Orden(PlanOrden),
    Escritura(PlanEscritura),
    Servicio(PlanServicio),
    Snippet(PlanSnippet),
    /// CONTRATO-S1-PETICIONES: lo crea `puerta_sftp::preparar_lectura`.
    #[expect(dead_code, reason = "CONTRATO-S1-PETICIONES")]
    Lectura(PlanLectura),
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
    /// ejecuta al momento. CONTRATO-S1-PETICIONES: sale en la 18b; lo decide
    /// `Admision.requisito.aprobacion` (D510).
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
        Solicitud::Leer { .. } => puerta_sftp::preparar_lectura(estado, peticion, solicitud).await,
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
        PlanPeticion::Lectura(plan) => {
            puerta_sftp::ejecutar_lectura_aprobada(estado, peticion, plan, cancelar).await
        }
    }
}
