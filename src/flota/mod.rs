//! Orquestación del sondeo en el escritorio: la conexión (por el servidor o
//! efímera) y el lote con semáforo. La lectura, los estados y el script viven
//! en el núcleo desde la Fase 14 (D274).

pub use magi_nucleo::flota::{estado, lectura as parser};

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use russh::{ChannelMsg, Disconnect};
use tokio::sync::{mpsc, Semaphore};
use tracing::warn;

use crate::conexion::cliente::{Cliente, Contexto};
use crate::conexion::salto::{conectar_cadena, construir_cadena};
use crate::conexion::RegistroSesiones;
use crate::modelo::{Host, ResultadoSondeo, Sondeo};

/// Script, sondeos simultáneos y tiempo máximo por host (DNS, TCP,
/// autenticación y comando incluidos): los pone el núcleo.
pub use magi_nucleo::flota::{CONCURRENTES, SCRIPT, TIMEOUT_SEG};

/// Todo lo necesario para sondear un host, calculado en el hilo de la UI.
pub struct PeticionSondeo {
    pub host: Host,
    pub todos_los_hosts: HashMap<i64, Host>,
    pub known_hosts: PathBuf,
    pub dir_ssh: PathBuf,
    pub hogar: PathBuf,
    pub usuario_local: String,
    pub servicios: Vec<String>,
    /// Motores de contenedores de `[servicios] contenedores` (R125): el
    /// sondeo los recibe como `<motores>`.
    pub motores: Vec<String>,
    /// El llavero del cliente que sondea (el de fichero de Termux, abierto o
    /// no). Un sondeo nunca abre diálogos: con el llavero cerrado falla con
    /// «llavero bloqueado».
    pub llavero: std::sync::Arc<dyn crate::llavero::LlaveroHost>,
}

/// Sondea un host y devuelve su `Sondeo` (nunca falla: los errores van dentro).
pub async fn sondear(peticion: &PeticionSondeo, registro: &RegistroSesiones) -> Sondeo {
    let inicio = Instant::now();
    let mut sondeo = Sondeo::vacio(peticion.host.id);
    match tokio::time::timeout(
        Duration::from_secs(TIMEOUT_SEG),
        intento(peticion, registro),
    )
    .await
    {
        Ok(Ok(metricas)) => {
            rellenar(&mut sondeo, metricas);
        }
        Ok(Err(motivo)) => {
            sondeo.resultado = ResultadoSondeo::Error;
            sondeo.error = Some(motivo);
        }
        Err(_) => {
            sondeo.resultado = ResultadoSondeo::Error;
            sondeo.error = Some(format!("timeout tras {TIMEOUT_SEG} s"));
        }
    }
    sondeo.duracion_ms = inicio.elapsed().as_millis() as i64;
    sondeo
}

/// Sondeo con sesión viva: pide `Ejecutar` al servidor (sobre la conexión del
/// pool o de cualquier sesión abierta); con `SinSesion` cae a la conexión
/// efímera de la Fase 2. El juicio es el de la vía efímera: vale la salida,
/// no el código (el script puede terminar en ≠ 0 en un host sin `/proc`).
pub async fn sondear_via_servidor(
    peticion: &PeticionSondeo,
    cliente: &crate::cliente::Cliente,
) -> Sondeo {
    let inicio = Instant::now();
    let mut sondeo = Sondeo::vacio(peticion.host.id);
    let comando = magi_nucleo::flota::comando_de_sondeo(&peticion.servicios, &peticion.motores);
    let respuesta = tokio::time::timeout(
        Duration::from_secs(TIMEOUT_SEG),
        cliente.ejecutar(peticion.host.id, &comando),
    )
    .await;
    // Sin respuesta a tiempo es lo mismo que sin sesión: la conexión viva
    // puede estar medio muerta y la efímera funcionar.
    let respuesta = respuesta.unwrap_or(crate::cliente::ResultadoEjecutar::SinSesion);
    match respuesta {
        crate::cliente::ResultadoEjecutar::Salida { salida, codigo } => {
            let recortada = salida.trim();
            if recortada.starts_with("el shell de acceso es") {
                sondeo.resultado = ResultadoSondeo::Error;
                sondeo.error = Some(recortada.to_string());
            } else if !recortada.is_empty() {
                rellenar(&mut sondeo, parser::parsear(&salida));
            } else {
                sondeo.resultado = ResultadoSondeo::Error;
                sondeo.error = Some(format!("el sondeo no devolvió nada (código {codigo})"));
            }
        }
        crate::cliente::ResultadoEjecutar::SinSesion => {
            // Sin conexión viva al host: efímera como en la Fase 2.
            let registro_vacio = crate::conexion::registro_sesiones();
            return sondear(peticion, &registro_vacio).await;
        }
    }
    sondeo.duracion_ms = inicio.elapsed().as_millis() as i64;
    sondeo
}

fn shell_de_passwd(passwd: &str, usuario: &str) -> Option<String> {
    for linea in passwd.lines() {
        let campos: Vec<&str> = linea.split(':').collect();
        if campos.first() == Some(&usuario) {
            return Some(campos.get(6).copied().unwrap_or("").to_string());
        }
    }
    None
}

/// Confirma por SFTP, sobre la conexión ya tomada, si el shell de acceso es
/// csh o tcsh (Fase 18c) y devuelve el mensaje claro; `None` si es otro.
async fn mensaje_shell_no_soportado(
    handle: &std::sync::Arc<russh::client::Handle<Cliente>>,
    host: &Host,
) -> Option<String> {
    let usuario = host
        .usuario
        .clone()
        .unwrap_or_else(crate::conexion::usuario_local);
    let passwd = crate::servidor::sftp::leer_passwd_por_handle(
        std::sync::Arc::clone(handle),
        Duration::from_secs(10),
    )
    .await;
    match passwd {
        Ok(texto) => match shell_de_passwd(&texto, &usuario) {
            Some(shell) => {
                let nombre = shell.rsplit('/').next().unwrap_or("").trim();
                match nombre {
                    "csh" | "tcsh" => Some(format!(
                        "el shell de acceso es {nombre}: MAGI necesita sh, bash, dash, zsh o fish"
                    )),
                    "" => Some(
                        "el shell de acceso es probablemente csh o tcsh: MAGI necesita sh, bash, dash, zsh o fish"
                            .to_string(),
                    ),
                    _ => None,
                }
            }
            None => Some(
                "el shell de acceso es probablemente csh o tcsh: MAGI necesita sh, bash, dash, zsh o fish"
                    .to_string(),
            ),
        },
        Err(_) => Some(
            "el shell de acceso es probablemente csh o tcsh: MAGI necesita sh, bash, dash, zsh o fish"
                .to_string(),
        ),
    }
}

fn rellenar(sondeo: &mut Sondeo, metricas: parser::Metricas) {
    magi_nucleo::flota::aplicar_metricas(sondeo, metricas);
}

async fn intento(
    peticion: &PeticionSondeo,
    registro: &RegistroSesiones,
) -> Result<parser::Metricas, String> {
    let comando = magi_nucleo::flota::comando_de_sondeo(&peticion.servicios, &peticion.motores);
    let viva = registro.lock().await.get(&peticion.host.id).cloned();
    if let Some(handle) = viva {
        match ejecutar_en_handle(&handle, &comando).await {
            Ok(salida) => {
                if crate::servidor::puerta_exec::pistas_csh(salida.as_bytes()) {
                    if let Some(mensaje) = mensaje_shell_no_soportado(&handle, &peticion.host).await
                    {
                        return Err(mensaje);
                    }
                }
                return Ok(parser::parsear(&salida));
            }
            Err(error) => warn!(
                host = %peticion.host.nombre,
                "el canal sobre la sesión viva falló ({error}); se usa conexión efímera"
            ),
        }
    }
    let cadena = construir_cadena(&peticion.host, &peticion.todos_los_hosts)
        .map_err(|error| error.to_string())?;
    let nombre_salto = cadena
        .get(cadena.len().saturating_sub(2))
        .map(|host| host.nombre.clone());
    let contexto = Contexto {
        known_hosts: peticion.known_hosts.clone(),
        dir_ssh: peticion.dir_ssh.clone(),
        hogar: peticion.hogar.clone(),
        usuario_local: peticion.usuario_local.clone(),
        tx: canal_testigo(),
        interactivo: false,
        fuente_contrasena: crate::conexion::FuenteContrasena::Llavero,
        // El sondeo no acepta reenvíos: no es una conexión de túneles.
        reenvios: None,
        llavero: peticion.llavero.clone(),
    };
    let transporte = conectar_cadena(&cadena, &contexto).await.map_err(|error| {
        let motivo = error.to_string();
        match &nombre_salto {
            Some(salto) if cadena.len() > 1 => format!("salto {salto}: {motivo}"),
            _ => motivo,
        }
    })?;
    let resultado = match ejecutar_en_handle(&transporte.handle, &comando).await {
        Ok(salida) if crate::servidor::puerta_exec::pistas_csh(salida.as_bytes()) => {
            match mensaje_shell_no_soportado(&transporte.handle, &peticion.host).await {
                Some(mensaje) => Err(mensaje),
                None => Ok(salida),
            }
        }
        otro => otro,
    };
    let _ = transporte
        .handle
        .disconnect(Disconnect::ByApplication, "", "")
        .await;
    resultado.map(|salida| parser::parsear(&salida))
}

/// El sondeo nunca dialoga, pero `Contexto` exige un canal de eventos por
/// compatibilidad: se descarta nada más crear el contexto.
fn canal_testigo() -> mpsc::UnboundedSender<crate::conexion::EventoConexion> {
    let (tx, rx) = mpsc::unbounded_channel();
    drop(rx);
    tx
}

/// Tope de la salida del sondeo que se acumula: el script solo manda líneas
/// `MAGI_*` (mismo tope que el servidor de sesiones para su `Ejecutar`). Un
/// host que inunde el canal no puede inflar la memoria del proceso.
const TOPE_SALIDA_SONDEO: usize = 4 * 1024 * 1024;

/// Añade un trozo de la salida al acumulador sin pasar del tope; lo que sobra
/// se descarta (el sondeo no necesita más para sus métricas).
fn acumular_salida(salida: &mut Vec<u8>, datos: &[u8]) {
    if salida.len() >= TOPE_SALIDA_SONDEO {
        return;
    }
    let hueco = TOPE_SALIDA_SONDEO - salida.len();
    let trozo = datos.get(..hueco).unwrap_or(datos);
    salida.extend_from_slice(trozo);
}

/// Ejecuta el comando en un canal `exec` y devuelve su salida.
async fn ejecutar_en_handle(
    handle: &russh::client::Handle<Cliente>,
    comando: &str,
) -> Result<String, String> {
    let mut canal = handle
        .channel_open_session()
        .await
        .map_err(|error| error.to_string())?;
    canal
        .exec(true, comando.as_bytes().to_vec())
        .await
        .map_err(|error| error.to_string())?;
    let mut salida = Vec::new();
    loop {
        match canal.wait().await {
            Some(ChannelMsg::Data { data }) => acumular_salida(&mut salida, &data),
            Some(ChannelMsg::ExtendedData { data, .. }) => {
                acumular_salida(&mut salida, &data);
            }
            Some(ChannelMsg::Eof) | Some(ChannelMsg::Close) | None => break,
            _ => {}
        }
    }
    let _ = canal.close().await;
    Ok(String::from_utf8_lossy(&salida).to_string())
}

/// Lanza un sondeo por host respetando el semáforo de 8 concurrentes. Los
/// hosts con sesión viva van por el servidor (`Ejecutar`); el resto, por
/// conexión efímera.
pub fn lanzar_lote(
    runtime: &tokio::runtime::Runtime,
    peticiones: Vec<PeticionSondeo>,
    tx: mpsc::UnboundedSender<Sondeo>,
    con_sesion: std::collections::HashSet<i64>,
    cliente: crate::cliente::Cliente,
) {
    let semaforo = Arc::new(Semaphore::new(CONCURRENTES));
    for peticion in peticiones {
        let tx = tx.clone();
        let semaforo = semaforo.clone();
        let con_sesion = con_sesion.clone();
        let cliente = cliente.clone();
        runtime.spawn(async move {
            let _permiso = semaforo.acquire().await;
            let sondeo = if con_sesion.contains(&peticion.host.id) {
                sondear_via_servidor(&peticion, &cliente).await
            } else {
                sondear(&peticion, &crate::conexion::registro_sesiones()).await
            };
            let _ = tx.send(sondeo);
        });
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_salida_del_sondeo_se_corta_al_tope() {
        let mut salida = Vec::new();
        acumular_salida(&mut salida, &vec![b'a'; TOPE_SALIDA_SONDEO + 100]);
        assert_eq!(salida.len(), TOPE_SALIDA_SONDEO);
        // Lo que llega después del tope no se acumula, pero no falla.
        acumular_salida(&mut salida, b"mas");
        assert_eq!(salida.len(), TOPE_SALIDA_SONDEO);
        // Y cabe justo: no se pierde nada.
        let mut justa = Vec::new();
        acumular_salida(&mut justa, &[b'x'; 10]);
        assert_eq!(justa, vec![b'x'; 10]);
    }
}
