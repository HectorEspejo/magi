//! Pintado de los diálogos de aprobación de las peticiones de agente (informe
//! de la Fase 18, §6.4 y §6.5).
//!
//! CONTRATO-S2-UI-APROBACION: lo completa la pista de los diálogos de
//! aprobación.
#![allow(dead_code)]

use ratatui::layout::Rect;
use ratatui::Frame;

use crate::app::agentes_aprobacion::DialogoAprobacion;
use crate::app::App;
use crate::ui::disposicion::{Disposicion, Minimo, Tamano};

/// Tamaño mínimo del diálogo de aprobación.
pub fn minimo(_dialogo: &DialogoAprobacion) -> Minimo {
    Minimo {
        tamano: Tamano {
            cols: 40,
            filas: 12,
        },
        exige: "",
    }
}

pub fn dibujar(
    _marco: &mut Frame,
    _area: Rect,
    _app: &App,
    _dialogo: &DialogoAprobacion,
    _disp: &mut Disposicion,
) {
}
