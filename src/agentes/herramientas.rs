//! Tipos compartidos entre el núcleo de la puerta (`servidor/puerta.rs`) y las
//! herramientas que tocan un host (`servidor/puerta_herramientas.rs`).

use std::collections::HashMap;

use serde_json::Value;

use crate::almacen::agentes::ModoAgente;
use crate::config::SeccionAgentes;
use crate::modelo::Host;

use super::nombre::IdentidadAgente;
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
/// por el núcleo de la puerta (clave, modo vigente, host `ssh` cubierto,
/// `sin-agentes`, modo del host y rutas).
#[derive(Debug, Clone)]
pub struct PeticionRemota {
    /// Id de esta conexión de la puerta en `EstadoServidor.puertas`: es el
    /// «solicitante» de las políticas de conexión no interactivas y de
    /// `PideLlavero`. No es un cliente de ventana.
    pub puerta_id: u32,
    /// Quién la pide (nombre declarado, prefijo de la clave y cliente): para
    /// anotar en REGISTRO y para los avisos y la deliberación (solo el nombre).
    pub identidad: IdentidadAgente,
    /// El host al que va la petición, entero (el servidor sí ve su dirección;
    /// el agente nunca).
    pub host: Host,
    /// Todo el inventario, por id (lo pide `conexion_para_canal` para los
    /// saltos).
    pub hosts: HashMap<i64, Host>,
    /// `[agentes]` de `config.toml`: topes y plazos.
    pub config: SeccionAgentes,
    /// El modo efectivo del agente en el host (Fase 18b): lo que se le dice
    /// cuando la ruta real de un fichero resulta sensible.
    pub modo: ModoAgente,
    /// Puede tocar ficheros sensibles: lo decide el modo
    /// (`modos::sensibles_permitidos`, §7.3). En *con aprobación*, solo lo que
    /// la persona aprueba (leer un sensible, escribir con su diff).
    pub sensibles: bool,
    /// Patrones de ficheros sensibles: la unión de `[archivos] avisar` con los
    /// de por defecto (así vaciar `avisar` para las subidas no deja a los
    /// agentes sin protección).
    pub patrones_sensibles: Vec<String>,
}
