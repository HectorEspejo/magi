//! La clave de agentes del equipo (Fase 18b, informe §7.9): una sola para toda
//! la puerta, en `agentes.clave` (600, en la carpeta de datos de MAGI) para
//! `magi mcp` y `magi agente`, con su SHA-256 y su prefijo en `CLAVE_AGENTES`.
//!
//! - **Crear y rehacer** (la vista Agentes y `magi agentes config`): bajo un
//!   `flock` de `agentes.clave.lock`, se escribe un temporal 600 junto al
//!   fichero, se actualiza `CLAVE_AGENTES` en una transacción y solo entonces se
//!   renombra el temporal encima; si la transacción falla, el temporal se borra.
//!   Así dos «rehacer» a la vez (la ventana y la línea de órdenes) no dejan el
//!   hash de una y el fichero de otra.
//! - **Leer** (`magi mcp`, `magi agente`, la vista, `magi agentes` y
//!   `diagnostico`): con `lstat` y `O_NOFOLLOW`, comprobando que es un fichero
//!   normal del usuario, sin permisos para grupo ni otros y con un tope de
//!   tamaño (T163). **El servidor no lo lee nunca** (T25): compara el hash.
//! - La clave no va nunca al log ni a REGISTRO: solo su prefijo.
//!
//! CONTRATO-S1-F1: esqueleto; lo implementa la pista de la clave y el nombre
//! (con `ficheros::TemporalPreparado` del núcleo).

use std::path::{Path, PathBuf};

use crate::almacen::agentes::{CambioClave, ClaveAgentes};
use crate::almacen::Almacen;
use crate::config::Rutas;
use crate::protocolo::Secreto;

use super::claves;

/// Nombre del fichero de la clave, en la carpeta de datos.
pub const NOMBRE_FICHERO: &str = "agentes.clave";

/// Bytes como mucho de `agentes.clave` (la clave son 51 caracteres; lo demás es
/// margen para un salto de línea y espacios).
pub const TAMANO_MAXIMO: u64 = 256;

/// Lo que genera una clave nueva: `claves::generar` (inyectable en las
/// pruebas). Es lo que en la F18 era `app::agentes::GeneradorClave`.
pub type Generador = fn() -> Result<claves::ClaveGenerada, String>;

/// Ruta de `agentes.clave`.
#[must_use]
pub fn ruta(rutas: &Rutas) -> PathBuf {
    rutas.datos.join(NOMBRE_FICHERO)
}

/// Lo que dejó una creación o un cambio de clave: el prefijo de la nueva y si se
/// creó o se cambió (para la fila de REGISTRO).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaveEscrita {
    pub prefijo: String,
    pub cambio: CambioClave,
}

impl ClaveEscrita {
    /// El tipo de la fila de REGISTRO (`clave_agentes_creada` o
    /// `clave_agentes_cambiada`) y su detalle, que lleva solo el prefijo.
    #[must_use]
    pub fn para_registro(&self) -> (&'static str, String) {
        let tipo = match self.cambio {
            CambioClave::Creada => crate::registro::CLAVE_AGENTES_CREADA,
            CambioClave::Cambiada => crate::registro::CLAVE_AGENTES_CAMBIADA,
        };
        (tipo, format!("prefijo {}", self.prefijo))
    }
}

/// Crea la clave si no hay ninguna en `CLAVE_AGENTES` (`None`: ya había fila y
/// no se toca nada).
///
/// CONTRATO-S1-F1: esqueleto.
#[expect(unused_variables, reason = "CONTRATO-S1-F1")]
pub fn asegurar(
    almacen: &Almacen,
    rutas: &Rutas,
    generador: Generador,
) -> anyhow::Result<Option<ClaveEscrita>> {
    todo!("CONTRATO-S1-F1: clave::asegurar")
}

/// Rehace la clave: la anterior deja de valer desde la siguiente petición de
/// cualquier conexión.
///
/// CONTRATO-S1-F1: esqueleto.
#[expect(unused_variables, reason = "CONTRATO-S1-F1")]
pub fn rehacer(
    almacen: &Almacen,
    rutas: &Rutas,
    generador: Generador,
) -> anyhow::Result<ClaveEscrita> {
    todo!("CONTRATO-S1-F1: clave::rehacer")
}

/// Por qué no se puede usar `agentes.clave` (el agente recibe `sin_clave` con
/// este motivo).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotivoSinClave {
    NoExiste,
    EsEnlace,
    NoEsFichero,
    DeOtroUsuario,
    /// Con permisos para el grupo o para otros.
    PermisosAbiertos,
    DemasiadoGrande,
    Ilegible,
    /// No tiene el formato de una clave de agente.
    SinFormato,
}

impl MotivoSinClave {
    /// El motivo en castellano, para el agente y para la persona.
    ///
    /// CONTRATO-S1-F1: esqueleto.
    #[must_use]
    pub fn texto(self) -> &'static str {
        todo!("CONTRATO-S1-F1: MotivoSinClave::texto")
    }
}

/// Lee `agentes.clave` con todas sus comprobaciones (ver el módulo).
///
/// CONTRATO-S1-F1: esqueleto.
#[expect(unused_variables, reason = "CONTRATO-S1-F1")]
pub fn leer(ruta: &Path) -> Result<Secreto, MotivoSinClave> {
    todo!("CONTRATO-S1-F1: clave::leer")
}

/// Cómo está `agentes.clave` respecto a `CLAVE_AGENTES`, para la vista, `magi
/// agentes` y `diagnostico` (nunca para el servidor, que no lo lee).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EstadoFichero {
    Bien,
    Falta,
    NoSeguro(MotivoSinClave),
    /// Es una clave, pero no la de `CLAVE_AGENTES`.
    NoCoincide,
}

/// El estado del fichero frente a la clave guardada.
///
/// CONTRATO-S1-F1: esqueleto.
#[expect(unused_variables, reason = "CONTRATO-S1-F1")]
#[must_use]
pub fn estado(clave: Option<&ClaveAgentes>, ruta: &Path) -> EstadoFichero {
    todo!("CONTRATO-S1-F1: clave::estado")
}
