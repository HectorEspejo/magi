//! Pintado del panel de agentes de la pestaña (informe de la Fase 18b, §6.2 y
//! Notas de UX): se pinta encima del terminal, con la cabecera (el modo del
//! host y lo que queda, y el sudo de su vía libre), PENDIENTE con la petición
//! elegida entera (la región de `agentes_aprobacion`, incrustada y registrada
//! como `Lista::Modal`, para que `Ctrl+K` solo apruebe lo pintado entero), el
//! resumen FIN del host si espera, ÚLTIMO y las teclas.
//!
//! Se deriva todo del área en cada pintado (T45): por debajo de
//! `ESTRECHO_PANEL_AGENTES` columnas se ve un bloque cada vez (el de la fila
//! del cursor, `PanelAgentes::bloque_actual`). Glifos con su degradado ASCII
//! (`disposicion::adaptar`/`texto_ascii`, el único degradador) y ningún estado
//! solo por color (T5): `LIBRE` siempre con su texto.
//!
//! Este fichero es del contrato del Sprint 3: lo completa la pista P2.

use ratatui::layout::Rect;
use ratatui::Frame;

use crate::app::agentes_panel::PanelAgentes;
use crate::app::App;
use crate::ui::disposicion::{Disposicion, Minimo, MINIMO_PANEL_AGENTES};

/// Tamaño mínimo del panel (T45).
#[must_use]
pub fn minimo(_panel: &PanelAgentes) -> Minimo {
    Minimo {
        tamano: MINIMO_PANEL_AGENTES,
        exige: "panel de agentes",
    }
}

/// Pinta el panel encima de lo que haya (el terminal de la Sesión).
pub fn dibujar(
    _marco: &mut Frame,
    _area: Rect,
    _app: &App,
    _panel: &PanelAgentes,
    _disp: &mut Disposicion,
) {
    // CONTRATO-S3-P2: el marco «AGENTES · <host>» con el modo y lo que queda a
    // la derecha; la cabecera (`App::cabecera_panel_agentes`); las filas
    // (`App::filas_del_panel`, ventana en `Lista::PanelAgentes`); la elegida con
    // `agentes_aprobacion::dibujar_incrustado`; FIN; ÚLTIMO; las teclas; el
    // modo estrecho (<60 columnas, un bloque cada vez) y ASCII.
}
