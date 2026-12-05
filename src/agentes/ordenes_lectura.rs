//! Órdenes de lectura: lo único que `ejecutar` deja correr sin aprobación en
//! el nivel *mirar* (informe de la Fase 18, §7.3).
//!
//! CONTRATO-S1-TEXTO-A: firma que consume la puerta.
//!
//! ```text
//! pub fn es_orden_de_lectura(texto: &str) -> bool
//! ```
//!
//! La tabla es fija y no se configura. Una orden es de lectura solo si cumple
//! TODAS las reglas del informe; ante la duda, es una orden de shell.
