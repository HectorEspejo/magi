//! La foto de la vía libre (Fase 18b, informe §7.7 y §7.8): lo que se mira de un
//! host antes y después de una vía libre para decir, al acabar, qué cambió y qué
//! sigue vivo. Guarda tipo, tamaño, fecha y SHA-256 de cada entrada de una lista
//! fija (grupos A a E) y los procesos (F), **nunca el contenido**.
//!
//! CONTRATO-S2-FOTO: aquí solo están los tipos. El parseo de la salida de
//! `agentes.sh foto` y `foto_sudo` (entrada no fiable, con topes y sin pánicos),
//! la comparación, el fichero de estado y el resumen los escribe la pista de la
//! foto del Sprint 2, con estas firmas:
//!
//! ```text
//! pub fn parsear_salida(bytes: &[u8], pedidos: Grupos) -> Result<(Foto, Option<Procesos>), ErrorFoto>;
//! pub fn comparar(antes: &Foto, despues: &Foto, grupos: Grupos) -> Comparacion;
//! impl Foto { pub fn solo(&self, g: Grupos) -> Foto; pub fn unir_e(&mut self, e: Foto); }
//! ```
//!
//! Los tipos que viajan a las ventanas dentro del resumen y del aviso del
//! arranque (`CambioFoto`, `ClaseCambio`, `Grupo`, `Aspectos` y `ProcesoVivo`)
//! llevan `serde`; los demás son de la memoria del servidor.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Los grupos de la foto (informe §7.7). F, los procesos, no es un grupo de
/// entradas: va aparte ([`Procesos`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Grupo {
    /// Accesos: `~/.ssh` y lo que hay dentro.
    A,
    /// Arranque del shell: los ficheros de inicio, `~/bin` y `~/.local/bin`.
    B,
    /// Tareas y servicios del usuario: `crontab`, `atq` y
    /// `~/.config/systemd/user`.
    C,
    /// Del sistema, legible sin sudo.
    D,
    /// Con sudo en esa vía libre.
    E,
}

/// Un conjunto de grupos y, si se piden, los procesos (F): el argumento de
/// `agentes.sh foto` («ABCDF»). Bit `1 << n` para cada grupo en el orden de
/// [`Grupo`] y `1 << 5` para F.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Grupos(pub u8);

/// Con qué calcula el host los SHA-256 (cabecera de la foto).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Calculadora {
    Sha256sum,
    Shasum,
    /// Ninguna: se compara solo por tamaño y fecha, y el resumen lo dice.
    No,
}

/// El tipo de una entrada, tal como lo da el script (`f d l o c x ?`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tipo {
    Fichero,
    Directorio,
    /// Su SHA-256 es el del texto de `readlink`.
    Enlace,
    Otro,
    /// La salida de una orden (`@crontab`, `@atq`, `@crontab_root`).
    Salida,
    /// Un nombre raro (con tabulador, salto de línea, retorno o `\`): se
    /// enseña con `?` y no se calcula su SHA-256.
    Raro,
    /// No se pudo leer: distinto de «no está».
    NoLeido,
}

/// Una entrada de la foto, sin su ruta (es la clave del mapa).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntradaFoto {
    pub grupo: Grupo,
    pub tipo: Tipo,
    pub tamano: Option<u64>,
    pub mtime: Option<i64>,
    pub sha256: Option<[u8; 32]>,
}

/// Si un grupo se pudo mirar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EstadoGrupo {
    Ok,
    /// No se pudo, con su motivo (`HOME` no absoluto; en E, `pide_clave`,
    /// `rechazada`, `no_permitido`, `sin_sudo` o `plazo`).
    NoDisponible(String),
}

/// Una foto de un host: la época del host al tomarla, cómo calculó los SHA-256,
/// el estado de cada grupo pedido, las entradas por ruta (las del hogar como
/// `~/…`) y lo que quedó sin mirar por el tope.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Foto {
    pub epoca_host: i64,
    pub calculadora: Calculadora,
    pub grupos: BTreeMap<Grupo, EstadoGrupo>,
    pub entradas: BTreeMap<String, EntradaFoto>,
    pub sin_mirar: BTreeMap<Grupo, u32>,
}

/// Un proceso del usuario que sigue vivo, tal como lo da el host. Los
/// argumentos van **sin tapar**: son entrada no fiable y se tapan al armar el
/// resumen ([`ProcesoVivo`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proceso {
    pub pid: u32,
    pub inicio_epoca: i64,
    pub args: String,
}

/// Los procesos (F): si el host los pudo dar, la lista (200 como mucho) y
/// cuántos más había.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Procesos {
    pub disponible: bool,
    pub lista: Vec<Proceso>,
    pub mas: u32,
}

/// Qué le pasó a una entrada entre la foto de antes y la de después.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClaseCambio {
    Nuevo,
    Cambiado,
    Borrado,
}

/// En qué cambió una entrada `cambiado`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Aspectos {
    #[serde(default)]
    pub tipo: bool,
    #[serde(default)]
    pub tamano: bool,
    #[serde(default)]
    pub fecha: bool,
    #[serde(default)]
    pub contenido: bool,
}

/// Un cambio de la foto, para el resumen y el aviso del arranque. La ruta ya va
/// saneada y acotada (512 B).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CambioFoto {
    pub clase: ClaseCambio,
    pub grupo: Grupo,
    pub ruta: String,
    #[serde(default)]
    pub aspectos: Aspectos,
}

/// Un proceso que sigue vivo al acabar la vía libre, para el resumen: los
/// argumentos ya tapados y recortados a 200 caracteres.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProcesoVivo {
    pub pid: u32,
    /// Cuándo empezó, con el reloj del host; `None` si el host no lo da.
    #[serde(default)]
    pub inicio_epoca: Option<i64>,
    pub argumentos: String,
}

/// El resultado de comparar dos fotos.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Comparacion {
    pub cambios: Vec<CambioFoto>,
    /// Los grupos que no estaban bien en alguna de las dos.
    pub grupos_sin_comprobar: Vec<Grupo>,
    /// Entradas que no se pudieron leer en alguna de las dos: no cuentan como
    /// cambio.
    pub no_leidas: Vec<String>,
    pub sin_mirar: u32,
    /// Alguna de las dos se tomó sin SHA-256.
    pub sin_hash: bool,
}

/// Por qué no vale la salida de una foto. Nunca se trata como «borrado».
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorFoto {
    /// Pasa de los topes de tamaño o de líneas.
    DemasiadoGrande,
    /// Sin cabecera, sin `FIN` o con un `FIN` cuyo recuento no cuadra.
    Incompleta,
    /// Una línea que no sigue la gramática, con su número.
    Invalida(usize),
}
