//! Rutas de los agentes: normalización, ficheros sensibles y rutas protegidas
//! (informe de la Fase 18, §7.4).
//!
//! CONTRATO-S1-TEXTO-A: firmas que consume la puerta.
//!
//! ```text
//! pub fn normalizar(ruta: &str) -> Result<String, String>
//! pub enum VeredictoRuta { Permitida, Sensible, Protegida }
//! pub fn clasificar(pedida: &str, real: Option<&str>, patrones_avisar: &[String]) -> VeredictoRuta
//! ```
//!
//! `normalizar` rechaza `..`, NUL, más de 4096 bytes y rutas ni absolutas ni
//! `~/`; junta barras repetidas. `clasificar` mira la ruta pedida y la real
//! (`realpath`) y se queda con el veredicto más restrictivo (Protegida >
//! Sensible > Permitida). Las protegidas no se escriben nunca; las sensibles,
//! solo con permiso de «sensibles».
