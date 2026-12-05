//! Tapado de secretos en lo que vuelve a un agente (informe de la Fase 18,
//! §7.5): patrones fijos, una prueba por patrón y otra de falsos positivos.
//!
//! CONTRATO-S1-TEXTO-B: firma que consume `salida`.
//!
//! ```text
//! pub struct Tapado { pub texto: String, pub tapados: usize }
//! pub fn tapar(texto: &str) -> Tapado
//! ```
