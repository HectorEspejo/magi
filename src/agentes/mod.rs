//! Puerta para agentes de IA (Fase 18).
//!
//! Lo que un agente puede pedir a MAGI sin ver nunca una credencial: permisos
//! que caducan, órdenes de lectura, rutas sensibles y protegidas, tapado de
//! secretos y salida saneada. La puerta vive en el servidor
//! (`servidor/puerta.rs`); aquí está lo que no depende de la red.

pub mod avisos;
pub mod claves;
pub mod cli;
pub mod cli_gestion;
pub mod cliente_puerta;
pub mod comprobar;
pub mod config_claude;
pub mod herramientas;
pub mod mcp;
pub mod ordenes_lectura;
pub mod permisos;
pub mod peticiones;
pub mod protocolo;
pub mod rutas;
pub mod salida;
pub mod tapar;
