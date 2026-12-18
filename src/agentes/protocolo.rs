//! Protocolo de la puerta para agentes (v2): lo que hablan `magi mcp` y
//! `magi agente` con el servidor de sesiones por su socket propio
//! (`magi-agentes/agentes.sock`). No es el protocolo de las ventanas
//! (`crate::protocolo`): el socket de la puerta no entiende ninguno de sus
//! mensajes ni al revés.
//!
//! Informe de la Fase 18, §5.2 (errores) y §5.3 (mensajes), con lo que cambia
//! la Fase 18b (§5.2 y §5.3): la v2 añade `Hola.nombre` (el nombre declarado del
//! agente; `Bienvenida.agente` es ese nombre normalizado), cambia lo que lleva
//! `ListaHosts` por host (`modo`, `libre_hasta` y `sudo` en lugar de `nivel` y
//! `sensibles`) y quita el código `agente_retirado`. JSON por líneas,
//! con el mismo códec y tamaño máximo que el de siempre
//! (`crate::protocolo::{codec, codificar, decodificar}`). Cada petición lleva
//! un `id` propio de la conexión y su respuesta lo repite.
//!
//! **Contrato estable:** `Hola`, `Bienvenida` y `Rechazo` no pierden ni
//! renombran campos (solo se añaden opcionales), y los códigos de error de
//! [`CodigoError`] no se renombran ni se quitan (están en el manual).
//! **Nada secreto va del servidor al cliente**: `Llavero` lleva la contraseña
//! del cliente al servidor, en `Secreto` (`Zeroizing`), y no se escribe en
//! ningún log.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::protocolo::Secreto;

/// Versión de la puerta; independiente de `VERSION_PROTOCOLO` para no atar los
/// agentes al protocolo de las ventanas. v2 (Fase 18b): modos y una clave; un
/// cliente v1 recibe `Rechazo{version_incompatible}` (D521).
pub const VERSION_PUERTA: u32 = 2;

/// Ninguna llamada de la puerta espera más de este tiempo: devuelve el
/// resultado o `Pendiente`, y el agente sigue con `Esperar` (informe §7.9).
pub const TRAMO_ESPERA_SEG: u64 = 50;

/// Quién habla con la puerta.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClientePuerta {
    /// `magi mcp`, el servidor MCP por stdio.
    Mcp,
    /// `magi agente`, la línea de órdenes.
    Cli,
}

/// Estado de una petición de agente (informe §3, «Petición de agente»).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EstadoPeticion {
    /// La orden terminó, con el código que sea.
    Hecha,
    /// Espera tu aprobación en MAGI.
    Pendiente,
    /// Aprobada y corriendo.
    EnCurso,
    /// No pasó la evaluación.
    Denegada,
    /// La persona la rechazó.
    Rechazada,
    /// Nadie la aprobó a tiempo.
    Caducada,
    /// La canceló el agente (o se fue).
    Cancelada,
    /// La persona lo cortó todo.
    Cortada,
    /// MAGI no pudo (conexión, plazo, permisos del host, fichero cambiado).
    Fallida,
}

impl EstadoPeticion {
    /// Los estados que ya no cambian.
    pub fn es_final(self) -> bool {
        !matches!(self, Self::Pendiente | Self::EnCurso)
    }
}

/// Códigos de error estables (contrato documentado en el manual): el agente
/// recibe el código y un mensaje en castellano con lo que puede hacer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CodigoError {
    /// `magi mcp` o `magi agente` sin `MAGI_AGENTE_CLAVE` ni un `agentes.clave`
    /// seguro.
    SinClave,
    /// La clave no es la vigente (se rehízo), también tras releer el fichero.
    ClaveNoValida,
    /// Ningún modo vigente (también si se quitó o caducó antes de aprobar).
    SinPermiso,
    /// El host no existe, no es `ssh`, no está cubierto o lleva `sin-agentes`.
    HostNoDisponible,
    /// La herramienta o la orden no caben en el modo del host. Conserva el
    /// nombre de la F18: es contrato.
    NivelInsuficiente,
    /// Un sensible en un host en *mirar*.
    FicheroSensible,
    /// Ruta que ningún agente escribe.
    RutaProtegida,
    /// 4 operaciones a la vez u 8 pendientes.
    Ocupado,
    /// La persona la rechazó (con su motivo, si lo dio).
    Rechazada,
    /// Nadie la aprobó a tiempo.
    Caducada,
    /// La persona lo cortó todo.
    Cortada,
    /// La cancelaste tú.
    Cancelada,
    /// El host no responde.
    HostInalcanzable,
    /// La huella del host no está aceptada.
    HuellaPendiente,
    /// La clave del host necesita su frase.
    FrasePendiente,
    /// La contraseña no está en el llavero, o la línea de órdenes no llega al
    /// llavero.
    SinCredenciales,
    /// Una lectura (logs) que pide la contraseña de sudo, que en *mirar* no
    /// se pide.
    NecesitaSudo,
    /// El usuario del host no puede (permiso denegado).
    SinPermisoEnHost,
    /// Ruta, unidad, contenedor o snippet que no existe.
    NoExiste,
    /// El fichero cambió entre el diff y la escritura.
    Cambiado,
    /// Contenido de más de 1 MiB o tope fuera de rango.
    DemasiadoGrande,
    /// La orden pasó su plazo.
    PlazoAgotado,
    /// Otro fallo del host (SFTP, script).
    FalloRemoto,
    /// La puerta del servidor es de otra versión.
    VersionIncompatible,
    /// `esperar` o `cancelar` con un id que no es tuyo o ya no existe.
    PeticionDesconocida,
    /// PROPUESTA-F18-1 (no está en el informe): argumentos mal formados que
    /// ninguno de los códigos anteriores describe (ruta que no se puede
    /// normalizar, `orden` en texto con `sudo`, plazo fuera de rango...).
    PeticionInvalida,
}

impl CodigoError {
    /// El texto estable del código, el mismo que viaja por el socket.
    pub fn como_texto(self) -> &'static str {
        match self {
            Self::SinClave => "sin_clave",
            Self::ClaveNoValida => "clave_no_valida",
            Self::SinPermiso => "sin_permiso",
            Self::HostNoDisponible => "host_no_disponible",
            Self::NivelInsuficiente => "nivel_insuficiente",
            Self::FicheroSensible => "fichero_sensible",
            Self::RutaProtegida => "ruta_protegida",
            Self::Ocupado => "ocupado",
            Self::Rechazada => "rechazada",
            Self::Caducada => "caducada",
            Self::Cortada => "cortada",
            Self::Cancelada => "cancelada",
            Self::HostInalcanzable => "host_inalcanzable",
            Self::HuellaPendiente => "huella_pendiente",
            Self::FrasePendiente => "frase_pendiente",
            Self::SinCredenciales => "sin_credenciales",
            Self::NecesitaSudo => "necesita_sudo",
            Self::SinPermisoEnHost => "sin_permiso_en_host",
            Self::NoExiste => "no_existe",
            Self::Cambiado => "cambiado",
            Self::DemasiadoGrande => "demasiado_grande",
            Self::PlazoAgotado => "plazo_agotado",
            Self::FalloRemoto => "fallo_remoto",
            Self::VersionIncompatible => "version_incompatible",
            Self::PeticionDesconocida => "peticion_desconocida",
            Self::PeticionInvalida => "peticion_invalida",
        }
    }

    /// Todos los códigos, en el orden del informe (§5.2): los 27 de la F18 sin
    /// `agente_retirado` (Fase 18b).
    pub const TODOS: [CodigoError; 26] = [
        Self::SinClave,
        Self::ClaveNoValida,
        Self::SinPermiso,
        Self::HostNoDisponible,
        Self::NivelInsuficiente,
        Self::FicheroSensible,
        Self::RutaProtegida,
        Self::Ocupado,
        Self::Rechazada,
        Self::Caducada,
        Self::Cortada,
        Self::Cancelada,
        Self::HostInalcanzable,
        Self::HuellaPendiente,
        Self::FrasePendiente,
        Self::SinCredenciales,
        Self::NecesitaSudo,
        Self::SinPermisoEnHost,
        Self::NoExiste,
        Self::Cambiado,
        Self::DemasiadoGrande,
        Self::PlazoAgotado,
        Self::FalloRemoto,
        Self::VersionIncompatible,
        Self::PeticionDesconocida,
        Self::PeticionInvalida,
    ];
}

/// Mensajes del cliente de la puerta (`magi mcp`, `magi agente`) al servidor.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tipo")]
pub enum MensajePuertaCliente {
    /// Primer mensaje, con plazo de 10 s. Contrato estable.
    Hola {
        version: u32,
        clave: Secreto,
        cliente: ClientePuerta,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version_app: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pid: Option<u32>,
        /// El nombre que declara el agente (v2): `MAGI_AGENTE_NOMBRE`, el del
        /// cliente MCP o `--nombre`. El servidor lo normaliza siempre; sin él,
        /// `agente` (`cli` en la línea de órdenes). Sirve para leer, no da
        /// permisos.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        nombre: Option<String>,
    },
    Hosts {
        id: u64,
    },
    EstadoHost {
        id: u64,
        host: String,
    },
    ListarDirectorio {
        id: u64,
        host: String,
        ruta: String,
    },
    LeerFichero {
        id: u64,
        host: String,
        ruta: String,
        /// Byte desde el que leer (0 por defecto).
        #[serde(default)]
        desde: u64,
        /// Tope en KiB (el de `[agentes] tope_lectura_kib` por defecto).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        tope: Option<u32>,
    },
    Logs {
        id: u64,
        host: String,
        objetivo: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lineas: Option<u32>,
        /// `10m`, `1h`, `1d`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        desde: Option<String>,
    },
    Servicios {
        id: u64,
        host: String,
    },
    Snippets {
        id: u64,
    },
    Ejecutar {
        id: u64,
        host: String,
        /// Orden como texto (una orden de lectura, o de shell con aprobación).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        orden: Option<String>,
        /// Orden como lista de argumentos (obligatoria con `sudo`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        argv: Option<Vec<String>>,
        #[serde(default)]
        sudo: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        plazo_seg: Option<u32>,
    },
    EscribirFichero {
        id: u64,
        host: String,
        ruta: String,
        contenido: String,
        /// Si es falso, solo sustituye un fichero que ya existe.
        #[serde(default)]
        crear: bool,
    },
    AccionServicio {
        id: u64,
        host: String,
        objetivo: String,
        accion: String,
    },
    LanzarSnippet {
        id: u64,
        nombre: String,
        host: String,
        #[serde(default)]
        variables: BTreeMap<String, String>,
    },
    Esperar {
        id: u64,
        peticion: u64,
    },
    Cancelar {
        id: u64,
        peticion: u64,
    },
    /// Respuesta a `PideLlavero`: la contraseña del host, o `None` si no la
    /// tiene. Va del cliente al servidor y nunca se escribe en un log.
    Llavero {
        peticion: u64,
        #[serde(default)]
        contrasena: Option<Secreto>,
        /// Sin contraseña porque el cliente no tiene ahora ninguna llamada en
        /// vuelo (no porque no esté en el llavero): el servidor lo trata como
        /// aplazado y vuelve a pedirla en la siguiente llamada, sin recordar el
        /// fallo (D503). Opcional y aditivo (llegó en la v1).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        aplazar: bool,
    },
}

/// Mensajes del servidor al cliente de la puerta.
///
/// Las respuestas de las herramientas de lectura llevan `texto` (lo que ve el
/// agente: ya saneado, tapado, recortado y entre las marcas de datos del host)
/// y `datos` (el mismo contenido estructurado, en JSON). Los campos de cada
/// herramienta están en el informe, §5.1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "tipo")]
pub enum MensajePuertaServidor {
    /// Contrato estable. `agente` es el nombre declarado, normalizado (v2).
    Bienvenida {
        agente: String,
        version: u32,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version_app: Option<String>,
    },
    /// Contrato estable. Tras él, el servidor cierra.
    Rechazo {
        codigo: CodigoError,
        mensaje: String,
    },
    ListaHosts {
        id: u64,
        texto: String,
        #[serde(default)]
        datos: Value,
    },
    Estado {
        id: u64,
        texto: String,
        #[serde(default)]
        datos: Value,
    },
    Directorio {
        id: u64,
        texto: String,
        #[serde(default)]
        datos: Value,
    },
    Fichero {
        id: u64,
        texto: String,
        #[serde(default)]
        datos: Value,
    },
    LineasLog {
        id: u64,
        texto: String,
        #[serde(default)]
        datos: Value,
    },
    ListaServicios {
        id: u64,
        texto: String,
        #[serde(default)]
        datos: Value,
    },
    ListaSnippets {
        id: u64,
        texto: String,
        #[serde(default)]
        datos: Value,
    },
    /// El resultado de una petición que pudo pasar por aprobación (o de
    /// `esperar` y `cancelar`).
    Resultado {
        id: u64,
        peticion: u64,
        estado: EstadoPeticion,
        texto: String,
        #[serde(default)]
        datos: Value,
        /// Código de salida de la orden remota, si terminó.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        codigo_salida: Option<i32>,
    },
    /// Acuse: la petición `id` quedó registrada con el número `peticion`. Llega
    /// antes que su `Resultado` o `Pendiente`, para que el cliente pueda
    /// cancelarla (`Cancelar`) aunque aún no haya respuesta (D503). Es aditivo
    /// (llegó en la v1).
    Aceptada { id: u64, peticion: u64 },
    /// La petición sigue esperando aprobación o corriendo; el agente sigue con
    /// `Esperar` (otros 50 s como mucho).
    Pendiente {
        id: u64,
        peticion: u64,
        estado: EstadoPeticion,
    },
    /// El servidor no toca el llavero: pide al cliente la contraseña del host
    /// (solo `magi mcp` la resuelve; la línea de órdenes no llega al llavero).
    PideLlavero {
        peticion: u64,
        host: String,
        usuario: String,
    },
    Error {
        /// La petición que falló; `None` si el error no es de una petición.
        #[serde(default)]
        id: Option<u64>,
        codigo: CodigoError,
        mensaje: String,
    },
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn ida_y_vuelta<M>(mensaje: &M) -> M
    where
        M: Serialize + serde::de::DeserializeOwned,
    {
        let texto = crate::protocolo::codificar(mensaje).expect("codifica");
        assert!(!texto.contains('\n'), "una línea por mensaje: {texto}");
        crate::protocolo::decodificar::<M>(&texto).expect("decodifica")
    }

    #[test]
    fn la_version_de_la_puerta_es_la_dos() {
        assert_eq!(VERSION_PUERTA, 2);
        assert_eq!(TRAMO_ESPERA_SEG, 50);
    }

    #[test]
    fn hola_tiene_un_json_estable() {
        let hola = MensajePuertaCliente::Hola {
            version: VERSION_PUERTA,
            clave: Secreto::nuevo("magi_ag_ejemplo"),
            cliente: ClientePuerta::Mcp,
            version_app: Some("1.7.0".into()),
            pid: Some(4242),
            nombre: Some("claude-code".into()),
        };
        assert_eq!(
            crate::protocolo::codificar(&hola).unwrap(),
            r#"{"tipo":"Hola","version":2,"clave":"magi_ag_ejemplo","cliente":"mcp","version_app":"1.7.0","pid":4242,"nombre":"claude-code"}"#
        );
        // Sin los opcionales sigue valiendo (también el Hola de la v1, que no
        // trae el nombre), y los que no conoce se ignoran.
        let minimo: MensajePuertaCliente = crate::protocolo::decodificar(
            r#"{"tipo":"Hola","version":1,"clave":"k","cliente":"cli","futuro":1}"#,
        )
        .unwrap();
        assert!(matches!(
            minimo,
            MensajePuertaCliente::Hola {
                version: 1,
                version_app: None,
                pid: None,
                nombre: None,
                ..
            }
        ));
    }

    #[test]
    fn la_clave_no_sale_en_el_depurado() {
        let hola = MensajePuertaCliente::Hola {
            version: VERSION_PUERTA,
            clave: Secreto::nuevo("magi_ag_secreta"),
            cliente: ClientePuerta::Cli,
            version_app: None,
            pid: None,
            nombre: None,
        };
        let depurado = format!("{hola:?}");
        assert!(!depurado.contains("magi_ag_secreta"), "{depurado}");
        let llavero = MensajePuertaCliente::Llavero {
            peticion: 7,
            contrasena: Some(Secreto::nuevo("hunter2")),
            aplazar: false,
        };
        assert!(!format!("{llavero:?}").contains("hunter2"));
    }

    #[test]
    fn bienvenida_y_rechazo_tienen_un_json_estable() {
        let bienvenida = MensajePuertaServidor::Bienvenida {
            agente: "claude".into(),
            version: VERSION_PUERTA,
            version_app: Some("1.7.0".into()),
        };
        assert_eq!(
            crate::protocolo::codificar(&bienvenida).unwrap(),
            r#"{"tipo":"Bienvenida","agente":"claude","version":2,"version_app":"1.7.0"}"#
        );
        let rechazo = MensajePuertaServidor::Rechazo {
            codigo: CodigoError::ClaveNoValida,
            mensaje: "x".into(),
        };
        assert_eq!(
            crate::protocolo::codificar(&rechazo).unwrap(),
            r#"{"tipo":"Rechazo","codigo":"clave_no_valida","mensaje":"x"}"#
        );
    }

    #[test]
    fn cada_mensaje_del_cliente_hace_ida_y_vuelta() {
        let mut variables = BTreeMap::new();
        variables.insert("version".to_string(), "1.2.3".to_string());
        let mensajes = vec![
            MensajePuertaCliente::Hola {
                version: VERSION_PUERTA,
                clave: Secreto::nuevo("k"),
                cliente: ClientePuerta::Mcp,
                version_app: None,
                pid: None,
                nombre: None,
            },
            MensajePuertaCliente::Hola {
                version: VERSION_PUERTA,
                clave: Secreto::nuevo("k"),
                cliente: ClientePuerta::Cli,
                version_app: Some("1.7.0".into()),
                pid: Some(4242),
                nombre: Some("Claude Code".into()),
            },
            MensajePuertaCliente::Hosts { id: 1 },
            MensajePuertaCliente::EstadoHost {
                id: 2,
                host: "web-01".into(),
            },
            MensajePuertaCliente::ListarDirectorio {
                id: 3,
                host: "web-01".into(),
                ruta: "/etc".into(),
            },
            MensajePuertaCliente::LeerFichero {
                id: 4,
                host: "web-01".into(),
                ruta: "/etc/hostname".into(),
                desde: 10,
                tope: Some(64),
            },
            MensajePuertaCliente::Logs {
                id: 5,
                host: "web-01".into(),
                objetivo: "nginx.service".into(),
                lineas: Some(100),
                desde: Some("1h".into()),
            },
            MensajePuertaCliente::Servicios {
                id: 6,
                host: "web-01".into(),
            },
            MensajePuertaCliente::Snippets { id: 7 },
            MensajePuertaCliente::Ejecutar {
                id: 8,
                host: "web-01".into(),
                orden: Some("df -h".into()),
                argv: None,
                sudo: false,
                plazo_seg: Some(60),
            },
            MensajePuertaCliente::Ejecutar {
                id: 9,
                host: "web-01".into(),
                orden: None,
                argv: Some(vec!["systemctl".into(), "status".into(), "nginx".into()]),
                sudo: true,
                plazo_seg: None,
            },
            MensajePuertaCliente::EscribirFichero {
                id: 10,
                host: "web-01".into(),
                ruta: "/etc/ejemplo.conf".into(),
                contenido: "a=1\n".into(),
                crear: true,
            },
            MensajePuertaCliente::AccionServicio {
                id: 11,
                host: "web-01".into(),
                objetivo: "nginx.service".into(),
                accion: "reiniciar".into(),
            },
            MensajePuertaCliente::LanzarSnippet {
                id: 12,
                nombre: "desplegar".into(),
                host: "web-01".into(),
                variables,
            },
            MensajePuertaCliente::Esperar {
                id: 13,
                peticion: 99,
            },
            MensajePuertaCliente::Cancelar {
                id: 14,
                peticion: 99,
            },
            MensajePuertaCliente::Llavero {
                peticion: 99,
                contrasena: None,
                aplazar: false,
            },
            MensajePuertaCliente::Llavero {
                peticion: 99,
                contrasena: None,
                aplazar: true,
            },
            MensajePuertaCliente::Llavero {
                peticion: 99,
                contrasena: Some(Secreto::nuevo("p")),
                aplazar: false,
            },
        ];
        for mensaje in &mensajes {
            assert_eq!(&ida_y_vuelta(mensaje), mensaje);
        }
    }

    #[test]
    fn cada_mensaje_del_servidor_hace_ida_y_vuelta() {
        let datos = serde_json::json!({"hosts": [{"nombre": "web-01"}]});
        let mensajes = vec![
            MensajePuertaServidor::Bienvenida {
                agente: "claude".into(),
                version: VERSION_PUERTA,
                version_app: None,
            },
            MensajePuertaServidor::Rechazo {
                codigo: CodigoError::VersionIncompatible,
                mensaje: "m".into(),
            },
            MensajePuertaServidor::ListaHosts {
                id: 1,
                texto: "t".into(),
                datos: datos.clone(),
            },
            MensajePuertaServidor::Estado {
                id: 2,
                texto: "t".into(),
                datos: Value::Null,
            },
            MensajePuertaServidor::Directorio {
                id: 3,
                texto: "t".into(),
                datos: datos.clone(),
            },
            MensajePuertaServidor::Fichero {
                id: 4,
                texto: "t".into(),
                datos: datos.clone(),
            },
            MensajePuertaServidor::LineasLog {
                id: 5,
                texto: "t".into(),
                datos: datos.clone(),
            },
            MensajePuertaServidor::ListaServicios {
                id: 6,
                texto: "t".into(),
                datos: datos.clone(),
            },
            MensajePuertaServidor::ListaSnippets {
                id: 7,
                texto: "t".into(),
                datos,
            },
            MensajePuertaServidor::Resultado {
                id: 8,
                peticion: 1 << 50,
                estado: EstadoPeticion::Hecha,
                texto: "t".into(),
                datos: Value::Null,
                codigo_salida: Some(0),
            },
            MensajePuertaServidor::Pendiente {
                id: 9,
                peticion: 1 << 50,
                estado: EstadoPeticion::Pendiente,
            },
            MensajePuertaServidor::Aceptada {
                id: 10,
                peticion: 1 << 50,
            },
            MensajePuertaServidor::PideLlavero {
                peticion: 5,
                host: "web-01".into(),
                usuario: "usuario".into(),
            },
            MensajePuertaServidor::Error {
                id: Some(3),
                codigo: CodigoError::HostNoDisponible,
                mensaje: "m".into(),
            },
            MensajePuertaServidor::Error {
                id: None,
                codigo: CodigoError::Ocupado,
                mensaje: "m".into(),
            },
        ];
        for mensaje in &mensajes {
            assert_eq!(&ida_y_vuelta(mensaje), mensaje);
        }
    }

    #[test]
    fn los_codigos_de_error_son_los_del_informe() {
        let esperados = [
            "sin_clave",
            "clave_no_valida",
            "sin_permiso",
            "host_no_disponible",
            "nivel_insuficiente",
            "fichero_sensible",
            "ruta_protegida",
            "ocupado",
            "rechazada",
            "caducada",
            "cortada",
            "cancelada",
            "host_inalcanzable",
            "huella_pendiente",
            "frase_pendiente",
            "sin_credenciales",
            "necesita_sudo",
            "sin_permiso_en_host",
            "no_existe",
            "cambiado",
            "demasiado_grande",
            "plazo_agotado",
            "fallo_remoto",
            "version_incompatible",
            "peticion_desconocida",
            // PROPUESTA-F18-1
            "peticion_invalida",
        ];
        assert_eq!(CodigoError::TODOS.len(), 26);
        assert_eq!(CodigoError::TODOS.len(), esperados.len());
        for (codigo, texto) in CodigoError::TODOS.iter().zip(esperados) {
            assert_eq!(codigo.como_texto(), texto);
            // El texto del socket y el del método son el mismo.
            let json = serde_json::to_string(codigo).unwrap();
            assert_eq!(json, format!("\"{texto}\""));
            let vuelta: CodigoError = serde_json::from_str(&json).unwrap();
            assert_eq!(vuelta, *codigo);
        }
    }

    #[test]
    fn un_codigo_desconocido_no_se_acepta() {
        let r: Result<CodigoError, _> = serde_json::from_str("\"inventado\"");
        assert!(r.is_err());
        // El de la F18 que salió en la 18b tampoco.
        let r: Result<CodigoError, _> = serde_json::from_str("\"agente_retirado\"");
        assert!(r.is_err());
    }

    #[test]
    fn los_estados_de_peticion_se_serializan_como_en_el_informe() {
        for (estado, texto, final_) in [
            (EstadoPeticion::Hecha, "hecha", true),
            (EstadoPeticion::Pendiente, "pendiente", false),
            (EstadoPeticion::EnCurso, "en_curso", false),
            (EstadoPeticion::Denegada, "denegada", true),
            (EstadoPeticion::Rechazada, "rechazada", true),
            (EstadoPeticion::Caducada, "caducada", true),
            (EstadoPeticion::Cancelada, "cancelada", true),
            (EstadoPeticion::Cortada, "cortada", true),
            (EstadoPeticion::Fallida, "fallida", true),
        ] {
            assert_eq!(
                serde_json::to_string(&estado).unwrap(),
                format!("\"{texto}\"")
            );
            assert_eq!(estado.es_final(), final_, "{texto}");
        }
    }

    #[test]
    fn un_mensaje_desconocido_da_error_y_no_panico() {
        let r = crate::protocolo::decodificar::<MensajePuertaCliente>(r#"{"tipo":"Inventado"}"#);
        assert!(r.is_err());
        // Un mensaje del protocolo de las ventanas tampoco vale en la puerta.
        let r = crate::protocolo::decodificar::<MensajePuertaCliente>(
            r#"{"tipo":"Hola","version":10,"pid":1}"#,
        );
        assert!(r.is_err(), "falta la clave: no es un Hola de la puerta");
    }
}
