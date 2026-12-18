//! Evaluación de las peticiones de un agente por modos (Fase 18b, informe §7.1,
//! §7.2 y §7.3).
//!
//! Toda petición se evalúa entera **en el servidor y en el momento**, leyendo
//! las tablas (las escribe el cliente): la clave de la conexión contra la de
//! `CLAVE_AGENTES` (un solo hash, en tiempo constante), los modos vigentes, el
//! host `ssh` cubierto y sin `sin-agentes`, el modo del host y la clase de lo
//! que pide. Este módulo es la parte pura: recibe lo que el servidor ya leyó y
//! devuelve el código de error de la puerta o lo que el agente puede hacer.
//!
//! - **Modo de un host:** el mayor de los modos vigentes que lo cubren
//!   (`ModoAgente` ordena por rango). *libre* no vale en un host con
//!   verificaciones previas ni en uno suspendido: para ellos cuenta como *con
//!   aprobación* ([`modo_efectivo`], D515). `sin-agentes` gana a todo.
//! - **Destinos:** host, grupo, etiqueta o «todos» (cualquier host visible,
//!   también los que se añadan después; nunca con *libre*, D512).
//! - **Clase** de una petición ([`clasificar`]): lectura, sensible, cambio o
//!   sudo; con el modo, da el [`Requisito`] (tabla de §7.1 y §7.2).
//!
//! Un host que el agente no ve da siempre [`CodigoError::HostNoDisponible`],
//! igual que uno que no existe (D479): los errores no delatan hosts.
//!
//! CONTRATO-S1-F2: esqueleto con los tipos y las firmas; lo implementa la pista
//! de la evaluación (con sus pruebas: las de `permisos.rs` de la F18, más
//! «todos», el modo mayor, `modo_efectivo`, `clasificar` y la tabla de
//! requisitos). Hasta entonces, la puerta sigue evaluando con `permisos`
//! (LEGADO-S1).

use crate::modelo::Host;

pub use crate::almacen::agentes::{
    ClaveAgentes, DestinoModo, ModoAgente, ModoDado, ETIQUETA_SIN_AGENTES,
};

use super::protocolo::CodigoError;

/// Qué herramienta pide el agente (informe §5.1). Son las trece de la F18.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Herramienta {
    Hosts,
    EstadoHost,
    ListarDirectorio,
    LeerFichero,
    Logs,
    Servicios,
    Snippets,
    Ejecutar,
    EscribirFichero,
    AccionServicio,
    LanzarSnippet,
    Esperar,
    Cancelar,
}

/// La clase de una petición (informe §7.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clase {
    /// Las herramientas de *mirar*, `leer_fichero` de un no sensible y las
    /// órdenes de lectura.
    Lectura,
    /// `leer_fichero` de un sensible.
    Sensible,
    /// Lo que no es lectura ni sudo: órdenes libres, escrituras, acciones de
    /// servicio y snippets.
    Cambio,
    /// `ejecutar` con `sudo`, una escritura o una acción que lo necesitan y un
    /// snippet cuyo comando lleva sudo.
    Sudo,
}

/// Lo que cambia la clase según la petición concreta.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ContextoPeticion {
    /// `ejecutar`: la orden es de lectura (`ordenes_lectura`), se da como
    /// texto y sin `sudo`.
    pub orden_de_lectura: bool,
    /// La ruta pedida (o la real) es de un fichero sensible.
    pub ruta_sensible: bool,
    /// La petición usa sudo.
    pub con_sudo: bool,
}

/// Lo que sabe el servidor de un host que cambia su modo efectivo.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CondicionesHost {
    /// Tiene verificaciones previas (VERIFICACIONES_HOST).
    pub con_verificaciones: bool,
    /// Su vía libre está suspendida (o cerrándose). CONTRATO-S2-LIBRE: en el
    /// Sprint 1 la puerta lo pone siempre a `true`, así que un modo libre
    /// cuenta como *con aprobación* hasta que llegue la vía libre.
    pub libre_suspendido: bool,
}

/// Cómo cubren los modos vigentes un host: el modo nominal (el mayor de los que
/// lo cubren), el efectivo (tras [`modo_efectivo`]), los ids de los modos que lo
/// cubren y, si el efectivo es *libre*, hasta cuándo (UTC).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cobertura {
    pub nominal: ModoAgente,
    pub efectivo: ModoAgente,
    pub modos: Vec<i64>,
    pub libre_hasta: Option<String>,
}

/// Lo que exige una petición con un modo: si espera la aprobación de la
/// persona, si va por la vía libre y si pide el permiso de sudo del host con
/// vía libre.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Requisito {
    pub aprobacion: bool,
    pub libre: bool,
    pub sudo_libre: bool,
}

// ------------------------------------------------------------------- clave

/// Compara la clave de la conexión con la vigente (un solo hash, en tiempo
/// constante). Sin fila, con una fila ilegible o con otra clave:
/// `clave_no_valida`.
///
/// CONTRATO-S1-F2: esqueleto.
#[expect(unused_variables, reason = "CONTRATO-S1-F2")]
pub fn comprobar_clave(clave: Option<&ClaveAgentes>, hash_sesion: &str) -> Result<(), CodigoError> {
    todo!("CONTRATO-S1-F2: modos::comprobar_clave")
}

// ------------------------------------------------------------------- hosts

/// ¿Lleva la etiqueta `sin-agentes`? Sin distinguir mayúsculas ni espacios
/// alrededor.
///
/// CONTRATO-S1-F2: esqueleto.
#[expect(unused_variables, reason = "CONTRATO-S1-F2")]
#[must_use]
pub fn lleva_sin_agentes(host: &Host) -> bool {
    todo!("CONTRATO-S1-F2: modos::lleva_sin_agentes")
}

/// ¿Puede un agente llegar a este host en algún caso? Solo los `ssh` y sin
/// `sin-agentes`.
///
/// CONTRATO-S1-F2: esqueleto.
#[expect(unused_variables, reason = "CONTRATO-S1-F2")]
#[must_use]
pub fn es_visible(host: &Host) -> bool {
    todo!("CONTRATO-S1-F2: modos::es_visible")
}

/// Los destinos de un modo que cubren el host (para la ficha del host).
///
/// CONTRATO-S1-F2: esqueleto.
#[expect(unused_variables, reason = "CONTRATO-S1-F2")]
#[must_use]
pub fn destinos_que_cubren<'a>(modo: &'a ModoDado, host: &Host) -> Vec<&'a DestinoModo> {
    todo!("CONTRATO-S1-F2: modos::destinos_que_cubren")
}

/// ¿Cubre el modo este host? Algún destino es el host, su grupo, una de sus
/// etiquetas (por nombre) o «todos» (cualquier host visible).
///
/// CONTRATO-S1-F2: esqueleto.
#[expect(unused_variables, reason = "CONTRATO-S1-F2")]
#[must_use]
pub fn cubre(modo: &ModoDado, host: &Host) -> bool {
    todo!("CONTRATO-S1-F2: modos::cubre")
}

/// Los modos que autorizan algo en `ahora`: sin quitar y con `caduca_en`
/// posterior.
///
/// CONTRATO-S1-F2: esqueleto.
#[expect(unused_variables, reason = "CONTRATO-S1-F2")]
#[must_use]
pub fn vigentes<'a>(modos: &'a [ModoDado], ahora: &str) -> Vec<&'a ModoDado> {
    todo!("CONTRATO-S1-F2: modos::vigentes")
}

/// El modo que vale de verdad: *libre* con verificaciones previas o con la vía
/// libre suspendida cuenta como *con aprobación* (D515).
///
/// CONTRATO-S1-F2: esqueleto.
#[expect(unused_variables, reason = "CONTRATO-S1-F2")]
#[must_use]
pub fn modo_efectivo(nominal: ModoAgente, condiciones: CondicionesHost) -> ModoAgente {
    todo!("CONTRATO-S1-F2: modos::modo_efectivo")
}

/// Cómo cubren los modos vigentes un host; `None` si ninguno lo cubre o el host
/// no es visible para un agente.
///
/// CONTRATO-S1-F2: esqueleto.
#[expect(unused_variables, reason = "CONTRATO-S1-F2")]
#[must_use]
pub fn cobertura(
    vigentes: &[&ModoDado],
    host: &Host,
    condiciones: CondicionesHost,
) -> Option<Cobertura> {
    todo!("CONTRATO-S1-F2: modos::cobertura")
}

/// Evalúa una petición sobre un host concreto, por su NOMBRE entero. Sin ningún
/// modo vigente: `sin_permiso`; host inexistente, que no es `ssh`, con
/// `sin-agentes` o sin cubrir: `host_no_disponible` (el mismo código, D479).
///
/// CONTRATO-S1-F2: esqueleto.
#[expect(unused_variables, reason = "CONTRATO-S1-F2")]
pub fn cobertura_en_host<'a>(
    modos: &[ModoDado],
    hosts: &'a [Host],
    nombre: &str,
    ahora: &str,
    condiciones: impl Fn(&Host) -> CondicionesHost,
) -> Result<(&'a Host, Cobertura), CodigoError> {
    todo!("CONTRATO-S1-F2: modos::cobertura_en_host")
}

/// Los hosts que ve el agente (para `hosts` y `snippets`), ordenados por
/// nombre. Sin ningún modo vigente: `sin_permiso`.
///
/// CONTRATO-S1-F2: esqueleto.
#[expect(unused_variables, reason = "CONTRATO-S1-F2")]
pub fn hosts_visibles<'a>(
    modos: &[ModoDado],
    hosts: &'a [Host],
    ahora: &str,
    condiciones: impl Fn(&Host) -> CondicionesHost,
) -> Result<Vec<(&'a Host, Cobertura)>, CodigoError> {
    todo!("CONTRATO-S1-F2: modos::hosts_visibles")
}

// -------------------------------------------------------------- herramientas

/// La clase de una petición (informe §7.1).
///
/// CONTRATO-S1-F2: esqueleto.
#[expect(unused_variables, reason = "CONTRATO-S1-F2")]
#[must_use]
pub fn clasificar(herramienta: Herramienta, contexto: ContextoPeticion) -> Clase {
    todo!("CONTRATO-S1-F2: modos::clasificar")
}

/// Lo que exige una clase en un modo (tablas de §7.1 y §7.2): en *mirar*, solo
/// lectura (un sensible da `fichero_sensible`, lo demás `nivel_insuficiente`);
/// en *con aprobación*, todo lo que no es lectura pide aprobación; en *libre*,
/// nada salvo sudo sin el permiso del host (`sudo_permitido`).
///
/// CONTRATO-S1-F2: esqueleto.
#[expect(unused_variables, reason = "CONTRATO-S1-F2")]
pub fn requisito(
    modo: ModoAgente,
    clase: Clase,
    sudo_permitido: bool,
) -> Result<Requisito, CodigoError> {
    todo!("CONTRATO-S1-F2: modos::requisito")
}

/// ¿Puede la herramienta tocar ficheros sensibles en ese modo (§7.3)? En
/// *mirar*, nunca; en *con aprobación*, solo lo aprobado; con vía libre, sí.
///
/// CONTRATO-S1-F2: esqueleto.
#[expect(unused_variables, reason = "CONTRATO-S1-F2")]
#[must_use]
pub fn sensibles_permitidos(modo: ModoAgente, herramienta: Herramienta, aprobada: bool) -> bool {
    todo!("CONTRATO-S1-F2: modos::sensibles_permitidos")
}

/// ¿Va por la deliberación MAGI? Solo lo que ya pide aprobación, y entre eso,
/// lo crítico, lo que deja algo parado y lo que cae en un host con
/// verificaciones (T41). Con vía libre no delibera nada.
///
/// CONTRATO-S1-F2: esqueleto.
#[expect(unused_variables, reason = "CONTRATO-S1-F2")]
#[must_use]
pub fn delibera(
    requisito: Requisito,
    critico: bool,
    deja_parado: bool,
    con_verificaciones: bool,
) -> bool {
    todo!("CONTRATO-S1-F2: modos::delibera")
}

/// La frase del diálogo de cada modo (§7.2).
///
/// CONTRATO-S1-F2: esqueleto.
#[expect(unused_variables, reason = "CONTRATO-S1-F2")]
#[must_use]
pub fn frase_del_modo(modo: ModoAgente) -> &'static str {
    todo!("CONTRATO-S1-F2: modos::frase_del_modo")
}
