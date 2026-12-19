//! La vía libre de los agentes (Fase 18b, informe §4.5, §4.6, §7.4 a §7.8): el
//! estado en memoria de cada vía libre abierta (por modo y por host), su
//! preparación, el permiso de sudo por host, la foto de antes y de después, el
//! cierre con su resumen y la recuperación al arrancar.
//!
//! CONTRATO-S2-LIBRE: esto es un esqueleto del Sprint 1. El Sprint 2 lo llena
//! (diseño del Sprint 2, §1); mientras tanto la puerta trata todo modo libre
//! como *con aprobación* (`CondicionesHost.libre_suspendido`) y el servidor
//! contesta `Error` a `PrepararLibre`, `AceptarLibre`, `ReintentarComprobacion`
//! y `OlvidarSudoLibre`.

use super::EstadoServidor;

/// Una vía libre concreta: el modo libre y el host por el que va una petición.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RefLibre {
    pub modo_id: i64,
    pub host_id: i64,
}

/// El texto con el que el servidor contesta, en el Sprint 1, a los mensajes de
/// la vía libre.
pub(super) const AUN_NO: &str = "la vía libre llega con el Sprint 2 de la Fase 18b";

/// El servidor acaba de releer los modos (`ModosCambiados` o la relectura
/// periódica, `puerta::modos_cambiados`), ya en `estado.modos_agentes`: abre,
/// cierra o rearma las vías libres. CONTRATO-S2-LIBRE: en el Sprint 1 no hace
/// nada.
pub(super) fn modos_releidos(estado: &mut EstadoServidor) {
    let _ = estado;
}
