//! La vista Agentes (Fase 18, informe §6.1): las peticiones pendientes, las
//! fichas y sus permisos, y la actividad en vivo; el alta de agentes, dar,
//! renovar y retirar permisos, rehacer la clave, retirar una ficha y `X`, que lo
//! corta todo.
//!
//! CONTRATO-S2-UI-VISTA: lo completa la pista de la vista Agentes.
#![allow(dead_code)]

use crate::protocolo::MensajeServidor;

use super::App;

/// Lo que la ventana sabe de los agentes: las listas completas que difunde el
/// servidor (T27) y el estado de la vista.
#[derive(Debug, Default)]
pub struct EstadoAgentes {}

impl App {
    /// Eventos del servidor de los agentes (`PeticionesAgente`,
    /// `ActividadAgentes`, `AgentesCortados`...). Devuelve `true` si consume el
    /// mensaje.
    pub(crate) fn evento_agentes(&mut self, _mensaje: &MensajeServidor) -> bool {
        false
    }
}
