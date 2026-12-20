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
    /// Lo que el servidor necesita saber del fallo además del código, para la
    /// vía libre (Fase 18b): **nunca viaja** (el agente solo ve `codigo` y
    /// `mensaje`) y `nuevo` lo deja en `None`.
    pub causa: Option<CausaError>,
}

/// Por qué falló algo, solo para el servidor (Fase 18b): lo que hace con ello
/// la vía libre (`servidor::puerta_libre`). No se serializa ni llega al agente.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CausaError {
    /// sudo rechazó la contraseña guardada con el permiso «hasta que acabe la
    /// ventana» (salida 80): se olvida y el permiso vuelve a «pide permiso»
    /// (`puerta_libre::clave_rechazada`).
    ClaveRechazada,
    /// El bloqueo de sudo con el que se preparó el host ya no está
    /// (`ejecutar_libre` salió con 90 y su marca): el host se prepara otra vez
    /// en su siguiente acción (`puerta_libre::bloqueo_perdido`).
    BloqueoPerdido,
    /// El shell de acceso es csh o tcsh (Fase 18c): MAGI no puede ejecutar
    /// scripts en ese host y lo dice claro.
    ShellNoSoportado,
}

impl ErrorPuerta {
    pub fn nuevo(codigo: CodigoError, mensaje: impl Into<String>) -> Self {
        Self {
            codigo,
            mensaje: mensaje.into(),
            causa: None,
        }
    }

    /// El mismo error, con su causa para el servidor.
    #[must_use]
    pub fn con_causa(mut self, causa: CausaError) -> Self {
        self.causa = Some(causa);
        self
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
