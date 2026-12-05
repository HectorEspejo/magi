//! `salida_para_agente`: todo lo que vuelve a un agente pasa por aquí, en este
//! orden: captura con tope, saneado, tapado, topes y marcas de datos del host
//! (informe de la Fase 18, §7.6).
//!
//! CONTRATO-S1-TEXTO-B: firmas que consume la puerta.
//!
//! ```text
//! pub enum Origen { Orden, Fichero, Log, Servicio, Snippet }
//! pub struct SalidaParaAgente { pub texto: String, pub bytes: usize, pub truncado: bool,
//!                               pub tapados: usize, pub binario: bool }
//! pub fn salida_para_agente(host: &str, origen: Origen, bytes: &[u8], tope_kib: usize) -> SalidaParaAgente
//! ```
