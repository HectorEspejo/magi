//! Puerta para agentes de IA (Fase 18).
//!
//! Lo que un agente puede pedir a MAGI sin ver nunca una credencial: permisos
//! que caducan, órdenes de lectura, rutas sensibles y protegidas, tapado de
//! secretos y salida saneada. La puerta vive en el servidor
//! (`servidor/puerta.rs`); aquí está lo que no depende de la red.
//!
//! CONTRATO-S1: los módulos de esta lista los completa cada pista del sprint 1.
//! Los que faltan (`claves`, `permisos`, `protocolo`, `mcp`, `cli`...) se
//! añaden en las pistas siguientes.

pub mod ordenes_lectura;
pub mod protocolo;
pub mod rutas;
pub mod salida;
pub mod tapar;
