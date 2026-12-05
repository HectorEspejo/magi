//! Tipos compartidos entre el núcleo de la puerta (`servidor/puerta.rs`) y las
//! herramientas que tocan un host (`servidor/puerta_herramientas.rs`).
//!
//! CONTRATO-S1-PUERTA: lo fija el coordinador antes de lanzar las pistas; las
//! pistas completan lo que lo usa, no cambian estas firmas sin avisar.

use std::collections::HashMap;

use serde_json::Value;

use crate::config::SeccionAgentes;
use crate::modelo::Host;

use super::protocolo::CodigoError;

/// Lo que devuelve una herramienta que terminó bien: el texto que ve el agente
/// (ya pasado por `salida_para_agente`: saneado, tapado, recortado y entre las
/// marcas de datos del host) y el mismo contenido en JSON.
#[derive(Debug, Clone, PartialEq)]
pub struct RespuestaHerramienta {
    pub texto: String,
    pub datos: Value,
    /// Código de salida de la orden remota, si hubo una y terminó.
    pub codigo_salida: Option<i32>,
    /// Bytes que se devolvieron al agente y secretos tapados: para anotar en
    /// REGISTRO (nunca la salida).
    pub bytes_devueltos: usize,
    pub tapados: usize,
}

/// Un error de la puerta: el código estable y un mensaje en castellano con lo
/// que el agente puede hacer. Nunca lleva direcciones, usuarios, puertos ni
/// identidades del inventario, ni credenciales (D478, T108).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ErrorPuerta {
    pub codigo: CodigoError,
    pub mensaje: String,
}

impl ErrorPuerta {
    pub fn nuevo(codigo: CodigoError, mensaje: impl Into<String>) -> Self {
        Self {
            codigo,
            mensaje: mensaje.into(),
        }
    }
}

/// Lo que una herramienta remota necesita saber de la petición, ya evaluada
/// por el núcleo de la puerta (ficha, permiso vigente, host `ssh` cubierto,
/// `sin-agentes`, nivel y rutas).
#[derive(Debug, Clone)]
pub struct PeticionRemota {
    /// Id de esta conexión de la puerta en `EstadoServidor.puertas`: es el
    /// «solicitante» de las políticas de conexión no interactivas y de
    /// `PideLlavero`. No es un cliente de ventana.
    pub puerta_id: u32,
    /// Nombre de la ficha del agente (para anotar y para las marcas).
    pub agente: String,
    /// El host al que va la petición, entero (el servidor sí ve su dirección;
    /// el agente nunca).
    pub host: Host,
    /// Todo el inventario, por id (lo pide `conexion_para_canal` para los
    /// saltos).
    pub hosts: HashMap<i64, Host>,
    /// `[agentes]` de `config.toml`: topes y plazos.
    pub config: SeccionAgentes,
    /// El permiso incluye «sensibles».
    pub sensibles: bool,
    /// Patrones de ficheros sensibles: la unión de `[archivos] avisar` con los
    /// de por defecto (así vaciar `avisar` para las subidas no deja a los
    /// agentes sin protección).
    pub patrones_sensibles: Vec<String>,
}
