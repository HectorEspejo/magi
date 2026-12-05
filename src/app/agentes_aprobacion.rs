//! Diálogos de aprobación de las peticiones de agente (Fase 18, informe §4.3 y
//! §6.4-6.5): la orden entera, el diff con desplazamiento o la unidad y la
//! acción, con `Ctrl+K` como única tecla que aprueba (T41), `x` para rechazar
//! con un motivo, la contraseña de sudo si hace falta, y la deliberación MAGI
//! cuando la petición ya deliberaba (`PlanDeliberado::Agente`).
//!
//! CONTRATO-S2-UI-APROBACION: lo completa la pista de los diálogos de
//! aprobación; hoy solo fija la frontera con la vista Agentes. La vista llama a
//! `revisar_peticion_agente` al pulsar `↵` sobre una petición, y el despacho de
//! eventos del servidor pasa por `evento_aprobacion_agente` antes que por el de
//! la vista.
#![allow(dead_code)]

use crossterm::event::KeyEvent;

use crate::protocolo::MensajeServidor;

use super::{App, Dialogo};

/// El diálogo de aprobación abierto de una petición (fijados su id y sus datos,
/// T33: no relee el estado al confirmar).
#[derive(Debug)]
pub struct DialogoAprobacion {
    /// El id de la petición de agente (rango 2^50).
    pub peticion: u64,
}

impl DialogoAprobacion {
    /// Pegar texto en el campo con el foco (la contraseña de sudo, el motivo).
    pub fn pegar_texto(&mut self, _texto: &str) -> bool {
        false
    }
}

impl App {
    /// Pide el detalle de una petición pendiente y abre su diálogo de
    /// aprobación (o la deliberación MAGI) sobre lo que esté abierto.
    pub(crate) fn revisar_peticion_agente(&mut self, _peticion: u64) {}

    /// Eventos del servidor que son de un diálogo de aprobación (`DetallePeticion`,
    /// `PeticionAgenteResuelta`, `SudoComprobado` de la contraseña de sudo de
    /// una aprobación...). Devuelve `true` si consume el mensaje.
    pub(crate) fn evento_aprobacion_agente(&mut self, _mensaje: &MensajeServidor) -> bool {
        false
    }

    /// Una tecla en el diálogo de aprobación. El diálogo llega sacado de
    /// `self.dialogo`: si sigue abierto, se vuelve a dejar ahí.
    pub(crate) fn tecla_dialogo_aprobacion(
        &mut self,
        dialogo: Box<DialogoAprobacion>,
        _tecla: KeyEvent,
    ) {
        self.dialogo = Some(Dialogo::Aprobacion(dialogo));
    }
}
