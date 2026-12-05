//! Las herramientas de la puerta que tocan un host: lo que `evaluar` del
//! núcleo de la puerta (`servidor/puerta.rs`) ya dejó pasar. Todo lo remoto va
//! por el pool (`conexion_para_canal`), sin diálogos, con plazo, y todo lo que
//! vuelve al agente pasa por `agentes::salida::salida_para_agente`.
//!
//! Este módulo reúne lo común y reexporta las herramientas, que viven en dos
//! ficheros: `puerta_sftp` (listar y leer) y `puerta_exec` (estado, logs,
//! servicios y órdenes de lectura).
//!
//! **Lo que ve el agente nunca lleva datos del inventario** (D478): los textos
//! de error de la conexión incluyen la dirección real del host («huella
//! desconocida de 192.0.2.10 en known_hosts»), así que aquí se traducen a
//! mensajes constantes y nunca se reenvía el texto original.

use std::sync::Arc;

use tokio::sync::Mutex;

use crate::agentes::herramientas::{ErrorPuerta, PeticionRemota, RespuestaHerramienta};
use crate::agentes::protocolo::CodigoError;

use super::conexiones::{conexion_para_canal, ConexionTomada, PoliticaConexion, UsoCanal};
use super::EstadoServidor;

pub(super) use super::puerta_exec::{ejecutar_lectura, estado_host, logs, servicios};
pub(super) use super::puerta_sftp::{leer_fichero, listar_directorio};

pub(super) type Estado = Arc<Mutex<EstadoServidor>>;
pub(super) type Resultado = Result<RespuestaHerramienta, ErrorPuerta>;

/// Mensajes constantes para el agente: dicen qué puede hacer, sin direcciones,
/// usuarios, puertos, rutas de claves ni identidades.
pub(super) const MENSAJE_HUELLA: &str = "La huella de ese host no está aceptada en MAGI, o ha cambiado. Pide a la persona que se conecte una vez al host desde MAGI y la revise.";
pub(super) const MENSAJE_FRASE: &str = "La clave de ese host necesita su frase y MAGI no puede pedirla desde aquí. Pide a la persona que la cargue en su agente SSH o que se conecte una vez al host desde MAGI.";
pub(super) const MENSAJE_CREDENCIALES: &str = "MAGI no tiene credenciales válidas para ese host (la contraseña no está en el llavero o no vale). Pide a la persona que se conecte una vez al host desde MAGI.";
pub(super) const MENSAJE_INALCANZABLE: &str =
    "El host no responde ahora mismo. No insistas: prueba más tarde o avisa a la persona.";
pub(super) const MENSAJE_FALLO_CONEXION: &str =
    "MAGI no pudo abrir una conexión con ese host. Avisa a la persona.";

/// Toma una conexión del pool para una herramienta de la puerta: **sin
/// diálogos** (política no interactiva con la conexión de la puerta como
/// solicitante: solo el diálogo del llavero llega al cliente de la puerta, y
/// huella, frase y contraseña se descartan). Quien la toma la suelta con
/// `soltar().await` en TODAS las ramas, por identidad.
pub(super) async fn tomar_conexion(
    estado: &Estado,
    peticion: &PeticionRemota,
    uso: UsoCanal,
) -> Result<ConexionTomada, ErrorPuerta> {
    let (rutas, id_solicitud) = {
        let mut bloqueado = estado.lock().await;
        let id = bloqueado.siguiente_sesion_id;
        bloqueado.siguiente_sesion_id += 1;
        (bloqueado.rutas.clone(), id)
    };
    let politica = PoliticaConexion::NoInteractiva {
        solicitante: Some(peticion.puerta_id),
        id_solicitud,
    };
    conexion_para_canal(
        estado,
        &peticion.host,
        &peticion.hosts,
        &rutas,
        politica,
        uso,
    )
    .await
    .map_err(|motivo| clasificar_error_conexion(&motivo))
}

/// Traduce el texto de un fallo de conexión al código estable de la puerta,
/// con un mensaje CONSTANTE (el original lleva la dirección del host).
#[must_use]
pub(super) fn clasificar_error_conexion(motivo: &str) -> ErrorPuerta {
    let minusculas = motivo.to_lowercase();
    let contiene = |trozos: &[&str]| trozos.iter().any(|trozo| minusculas.contains(trozo));
    if contiene(&["huella"]) {
        return ErrorPuerta::nuevo(CodigoError::HuellaPendiente, MENSAJE_HUELLA);
    }
    if contiene(&["requiere frase", "frase incorrecta", "pide frase"]) {
        return ErrorPuerta::nuevo(CodigoError::FrasePendiente, MENSAJE_FRASE);
    }
    if contiene(&[
        magi_nucleo::conexion::cliente::SIN_CONTRASENA_EN_LLAVERO,
        "autenticación rechazada",
        "credenciales rechazadas",
        "usa contraseña",
        "ssh-add",
    ]) {
        return ErrorPuerta::nuevo(CodigoError::SinCredenciales, MENSAJE_CREDENCIALES);
    }
    if contiene(&[
        "tiempo",
        "timed out",
        "timeout",
        "rechazada",
        "refused",
        "no route",
        "unreachable",
        "no se pudo conectar",
        "no se pudo resolver",
        "resolve",
        "dns",
        "se cayó",
        "connection reset",
        "broken pipe",
        "eof",
        "no abrió el canal",
        "closed",
    ]) {
        return ErrorPuerta::nuevo(CodigoError::HostInalcanzable, MENSAJE_INALCANZABLE);
    }
    ErrorPuerta::nuevo(CodigoError::FalloRemoto, MENSAJE_FALLO_CONEXION)
}

/// Traduce el texto de un fallo de SFTP o de un canal ya abierto: ruta que no
/// existe, permiso denegado, conexión caída u otro fallo, con mensajes
/// constantes (el texto original puede llevar rutas del host).
#[must_use]
pub(super) fn clasificar_error_remoto(motivo: &str) -> ErrorPuerta {
    let minusculas = motivo.to_lowercase();
    let contiene = |trozos: &[&str]| trozos.iter().any(|trozo| minusculas.contains(trozo));
    if contiene(&[
        "no such file",
        "nosuchfile",
        "la ruta no existe",
        "no existe",
    ]) {
        return ErrorPuerta::nuevo(CodigoError::NoExiste, "Esa ruta no existe en el host.");
    }
    if contiene(&["permission denied", "permissiondenied", "permiso denegado"]) {
        return ErrorPuerta::nuevo(
            CodigoError::SinPermisoEnHost,
            "El usuario con el que MAGI entra en ese host no tiene permiso para eso.",
        );
    }
    if contiene(&[
        "no connection",
        "noconnection",
        "unexpectedeof",
        "unexpected eof",
        "broken pipe",
        "connection reset",
        "session closed",
        "sender dropped",
        "se cayó la conexión",
    ]) {
        return ErrorPuerta::nuevo(CodigoError::HostInalcanzable, MENSAJE_INALCANZABLE);
    }
    ErrorPuerta::nuevo(
        CodigoError::FalloRemoto,
        "El host devolvió un fallo y MAGI no pudo completar la petición.",
    )
}

#[cfg(test)]
mod pruebas {
    use super::*;

    /// Ningún mensaje que ve el agente lleva direcciones, usuarios ni rutas.
    fn limpio(error: &ErrorPuerta) {
        for prohibido in [
            "192.0.2.",
            "usuario@",
            "known_hosts",
            "/home/",
            "id_ed25519",
            "ssh-add",
        ] {
            assert!(
                !error.mensaje.contains(prohibido),
                "{prohibido:?} en {:?}",
                error.mensaje
            );
        }
    }

    #[test]
    fn la_huella_pendiente_no_filtra_la_direccion() {
        for texto in [
            "huella desconocida de 192.0.2.10 en known_hosts; conéctate una vez con ↵",
            "huella cambiada de 192.0.2.10 (anterior SHA256:abc); conéctate una vez con ↵",
        ] {
            let error = clasificar_error_conexion(texto);
            assert_eq!(error.codigo, CodigoError::HuellaPendiente, "{texto}");
            assert_eq!(error.mensaje, MENSAJE_HUELLA);
            limpio(&error);
        }
    }

    #[test]
    fn la_frase_pendiente_no_filtra_la_ruta_de_la_clave() {
        let error = clasificar_error_conexion(
            "la clave /home/usuario/.ssh/id_ed25519 requiere frase y no hay diálogo posible; cárgala en el agente con ssh-add; conéctate una vez con ↵",
        );
        assert_eq!(error.codigo, CodigoError::FrasePendiente);
        limpio(&error);
        let incorrecta = clasificar_error_conexion("frase incorrecta tras 3 intentos en id_rsa");
        assert_eq!(incorrecta.codigo, CodigoError::FrasePendiente);
    }

    #[test]
    fn sin_credenciales_cubre_el_llavero_vacio_y_la_autenticacion_rechazada() {
        for texto in [
            "«web-01» usa contraseña y no hay ninguna guardada en el llavero; conéctate una vez con ↵ y marca «recordar»",
            "autenticación rechazada",
            "autenticación rechazada: agente y claves por defecto agotados",
            "la clave /home/usuario/.ssh/x no está cargada en el agente; ejecuta ssh-add",
        ] {
            let error = clasificar_error_conexion(texto);
            assert_eq!(error.codigo, CodigoError::SinCredenciales, "{texto}");
            assert_eq!(error.mensaje, MENSAJE_CREDENCIALES);
            limpio(&error);
        }
    }

    #[test]
    fn lo_que_no_responde_es_inalcanzable_y_lo_raro_es_fallo_remoto() {
        for texto in [
            "se agotó el tiempo de conexión con 192.0.2.10:22 (10 s)",
            "no se pudo conectar con 192.0.2.10:22: Connection refused (os error 111)",
            "el host no abrió el canal a tiempo",
            "failed to lookup address information: Name or service not known (dns)",
            "Connection reset by peer",
        ] {
            let error = clasificar_error_conexion(texto);
            assert_eq!(error.codigo, CodigoError::HostInalcanzable, "{texto}");
            limpio(&error);
        }
        let raro = clasificar_error_conexion("el host «web-01» no tiene identidad configurada");
        assert_eq!(raro.codigo, CodigoError::FalloRemoto);
        assert_eq!(raro.mensaje, MENSAJE_FALLO_CONEXION);
        limpio(&raro);
    }

    #[test]
    fn la_autenticacion_rechazada_no_se_confunde_con_la_conexion_rechazada() {
        assert_eq!(
            clasificar_error_conexion("autenticación rechazada").codigo,
            CodigoError::SinCredenciales
        );
        assert_eq!(
            clasificar_error_conexion("conexión rechazada").codigo,
            CodigoError::HostInalcanzable
        );
    }

    #[test]
    fn los_errores_de_sftp_se_traducen_sin_rutas() {
        for (texto, codigo) in [
            (
                "No such file (/home/usuario/secreto.txt)",
                CodigoError::NoExiste,
            ),
            ("la ruta no existe", CodigoError::NoExiste),
            (
                "Permission denied: /etc/shadow",
                CodigoError::SinPermisoEnHost,
            ),
            ("permiso denegado", CodigoError::SinPermisoEnHost),
            ("se cayó la conexión", CodigoError::HostInalcanzable),
            ("broken pipe", CodigoError::HostInalcanzable),
            (
                "algo inesperado en /home/usuario/x",
                CodigoError::FalloRemoto,
            ),
        ] {
            let error = clasificar_error_remoto(texto);
            assert_eq!(error.codigo, codigo, "{texto}");
            limpio(&error);
            assert!(!error.mensaje.contains("/etc/shadow"), "{}", error.mensaje);
        }
    }
}
