//! Validación y edición del inventario compartidas por el escritorio y el
//! móvil (Fase 26, T183). Aquí se mueve, sin reescribir, lo que validaba la
//! TUI al guardar hosts, snippets, túneles y comprobaciones; el móvil llama a
//! las mismas funciones y Kotlin nunca decide si un dato vale.

pub mod editar;
pub mod validar;

pub use validar::ErrorCampo;
