//! Puerta para agentes de IA (Fase 18, segunda vuelta en la 18b).
//!
//! Lo que un agente puede pedir a MAGI sin ver nunca una credencial: modos que
//! caducan (*mirar*, *con aprobación* y *libre*), una sola clave por equipo,
//! órdenes de lectura, rutas sensibles y protegidas, tapado de secretos y salida
//! saneada. La puerta vive en el servidor (`servidor/puerta.rs`); aquí está lo
//! que no depende de la red.

pub mod avisos;
pub mod clave;
pub mod claves;
pub mod cli;
pub mod cli_gestion;
pub mod cliente_puerta;
pub mod comprobar;
pub mod config_claude;
pub mod foto;
pub mod herramientas;
pub mod mcp;
pub mod modos;
pub mod nombre;
pub mod ordenes_lectura;
// LEGADO-S1: la evaluación por fichas y niveles de la F18 (la sustituye `modos`).
pub mod permisos;
pub mod peticiones;
pub mod protocolo;
pub mod rutas;
pub mod salida;
pub mod tapar;
