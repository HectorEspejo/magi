//! Gestor del núcleo móvil: una conexión viva por host (compartida por
//! sesiones y túneles), sesiones con su terminal por tramos, túneles local,
//! remoto y dinámico, automáticos, trabajo vivo e «instalar mi clave».

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use magi_nucleo::almacen::{hosts as hosts_bd, movil as movil_bd};
use magi_nucleo::conexion::cliente::abrir_canal;
use magi_nucleo::conexion::reenvios::{Contadores, Reenvio};
use magi_nucleo::conexion::salto::construir_cadena;
use magi_nucleo::modelo::{Host, TipoTunel};
use magi_nucleo::registro::{self, ResultadoRegistro};
use magi_nucleo::terminal::emulador::{OrigenAviso as OrigenAvisoNucleo, SALIDA_SINCRONIZADA_MAX};
use magi_nucleo::terminal::emulador::{MAX_COLUMNAS, MAX_FILAS};
use magi_nucleo::terminal::historial::lineas_de_historial;
use magi_nucleo::terminal::teclas::{self, ModoTerminal};
use magi_nucleo::terminal::tramos::GeneradorTramos;
use magi_nucleo::terminal::PantallaEmulada;
use magi_nucleo::terminal::{enlaces, historial, pegado, raton};
use magi_nucleo::tuneles::escucha::{
    abrir_escucha_movil, escucha_movil, partir_escucha, validar_puerto_movil, EscuchaMovil,
};
use magi_nucleo::tuneles::local::{servir_local, servir_socks};
use russh::ChannelMsg;
use tokio::sync::{mpsc, watch};

use crate::api::{
    AvisoMovil, Color, CopiaRemotaMovil, EnlaceMovil, ErrorNucleo, EstadoReconexion,
    EstadoReconexionMovil, EstadoSesion, EstadoTunel, EventoRaton, FilaPantalla, Modificadores,
    OrigenAviso, Pantalla as PantallaDto, Posicion, ResultadoInstalacionClave, Tecla, Tramo,
    TunelVivo,
};
use crate::conexiones::{self, Politica, UsoConexion};
use crate::estado::{
    con_almacen, ComandoSesion, CopiaPendiente, EstadoNucleo, EstadoTunelVivo, HistorialActivo,
    SesionViva, TunelActivo,
};

/// Plazo de las operaciones con el host (pedir reenvíos, abrir canales).
const PLAZO: Duration = Duration::from_secs(10);

/// Qué hay que escribir en una sesión normal al conectar por el snippet del
/// host (F14, §7.9).
#[derive(Debug, Clone, PartialEq, Eq)]
enum AlConectar {
    /// El host no tiene snippet al conectar (o ya no existe).
    Nada,
    /// El snippet se puede escribir: su comando, con el salto de línea final.
    Comando(String),
    /// El snippet existe pero no se puede escribir (crítico o con variables):
    /// se ignora con un aviso en la sesión.
    Invalido(String),
}

/// Decide qué hacer con el snippet al conectar a partir del snippet del host.
/// El escritorio solo deja elegir snippets no críticos y sin variables, pero lo
/// que llega por la sincronización es entrada no fiable: el móvil lo vuelve a
/// comprobar.
fn decidir_al_conectar(snippet: Option<&magi_nucleo::snippets::Snippet>) -> AlConectar {
    match snippet {
        None => AlConectar::Nada,
        Some(snippet) if snippet.apto_al_conectar() => AlConectar::Comando(
            magi_nucleo::snippets::texto_comando_inicial(&snippet.comando),
        ),
        Some(snippet) => AlConectar::Invalido(snippet.nombre.clone()),
    }
}

/// Snippet al conectar del host, leído de la base de datos del móvil (solo
/// lectura: lo edita el escritorio y llega por la sincronización).
fn resolver_snippet_al_conectar(estado: &EstadoNucleo, host_uuid: &str) -> AlConectar {
    let uuid = host_uuid.to_string();
    let snippet = con_almacen(
        estado,
        move |almacen| -> anyhow::Result<Option<magi_nucleo::snippets::Snippet>> {
            let Some(host) = movil_bd::host_por_uuid(almacen.conexion(), &uuid)? else {
                return Ok(None);
            };
            let Some(snippet_id) = host.snippet_al_conectar_id else {
                return Ok(None);
            };
            Ok(almacen.obtener_snippet(snippet_id).ok())
        },
    );
    match snippet {
        Ok(Ok(snippet)) => decidir_al_conectar(snippet.as_ref()),
        _ => AlConectar::Nada,
    }
}

/// Texto del aviso que se escribe en la pantalla de la sesión cuando el snippet
/// al conectar no vale.
fn aviso_al_conectar(nombre_snippet: &str) -> String {
    format!(
        "snippet al conectar «{nombre_snippet}» no válido: es crítico o tiene variables; edítalo en el escritorio"
    )
}

/// Toma un uso interactivo de la conexión del host. La Fase 11 no tenía
/// políticas: todo lo que pedía el usuario podía dialogar. El código nuevo usa
/// conexiones::conexion_para_host con su política; esta función se conserva
/// porque la prueba de extremo a extremo de los túneles de la Fase 11 la llama
/// por su nombre.
pub async fn conexion_para_host(
    estado: &Arc<EstadoNucleo>,
    host_uuid: &str,
) -> Result<UsoConexion, ErrorNucleo> {
    conexiones::conexion_para_host(estado, host_uuid, Politica::Interactiva).await
}

// ----------------------------------------------------------------- sesiones

/// Abre una sesión nueva contra el host y devuelve su id.
pub async fn abrir_sesion(estado: &Arc<EstadoNucleo>, host_uuid: &str) -> Result<u64, ErrorNucleo> {
    abrir_sesion_interna(estado, host_uuid, None, None, true).await
}

/// Abre una sesión con nombre propio y comando inicial (D286): la usan las
/// pestañas ordenadas de Servicios (shell de un contenedor o seguimiento de
/// logs). No escribe snippet al conectar.
pub async fn abrir_sesion_con_orden(
    estado: &Arc<EstadoNucleo>,
    host_uuid: &str,
    nombre_sesion: String,
    comando_inicial: String,
) -> Result<u64, ErrorNucleo> {
    abrir_sesion_interna(
        estado,
        host_uuid,
        Some(nombre_sesion),
        Some(comando_inicial),
        false,
    )
    .await
}

async fn abrir_sesion_interna(
    estado: &Arc<EstadoNucleo>,
    host_uuid: &str,
    nombre: Option<String>,
    comando_inicial: Option<String>,
    respetar_marcado: bool,
) -> Result<u64, ErrorNucleo> {
    let host = con_almacen(estado, {
        let host_uuid = host_uuid.to_string();
        move |almacen| movil_bd::host_por_uuid(almacen.conexion(), &host_uuid)
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("leyendo el host: {error:#}"),
    })?
    .ok_or_else(|| ErrorNucleo::NoEncontrado {
        detalle: format!("el host {host_uuid}"),
    })?;
    // Un escritorio no se abre desde el móvil (F12): se ve en el inventario y se
    // abre en el ordenador con MAGI de escritorio.
    if !host.tipo.es_ssh() {
        return Err(ErrorNucleo::EstadoInvalido {
            detalle: format!(
                "«{}» es un escritorio {} y se abre en el ordenador, no en el móvil",
                host.nombre,
                host.tipo.etiqueta()
            ),
        });
    }
    // Snippet al conectar (F14, §7.9): solo en las sesiones normales; las
    // ordenadas de Servicios llevan su propio comando (D286).
    let (comando_inicial, mut aviso_al_conectar) = if nombre.is_none() && comando_inicial.is_none()
    {
        match resolver_snippet_al_conectar(estado, host_uuid) {
            AlConectar::Comando(comando) => (Some(comando), None),
            AlConectar::Invalido(nombre_snippet) => {
                (None, Some(aviso_al_conectar(&nombre_snippet)))
            }
            AlConectar::Nada => (None, None),
        }
    } else {
        (comando_inicial, None)
    };
    // En un host marcado, toda pestaña normal nueva es persistente (Fase 27):
    // nombre automático <etiqueta>-<n>, ficha con origen = host. Sin tmux o con
    // uno antiguo, cae a la pestaña normal con aviso.
    if respetar_marcado && nombre.is_none() && host.sesiones_persistentes && host.tipo.es_ssh() {
        let resultado = crate::persistentes::abrir_automatica(estado, host_uuid.to_string()).await;
        if let Ok(resultado) = resultado {
            if let Some(id) = resultado.pestana {
                return Ok(id);
            }
            if let Some(fallida) = resultado.fallida {
                if matches!(fallida.causa.as_str(), "sin_tmux" | "tmux_antiguo") {
                    let motivo = if fallida.causa == "sin_tmux" {
                        format!(
                            "{} no tiene tmux: esta pestaña no es persistente",
                            host.nombre
                        )
                    } else {
                        format!(
                            "tmux demasiado antiguo en {}: esta pestaña no es persistente",
                            host.nombre
                        )
                    };
                    aviso_al_conectar = Some(match aviso_al_conectar {
                        Some(otro) => format!("{otro} · {motivo}"),
                        None => motivo,
                    });
                }
            }
        }
    }
    let id = estado.siguiente_id();
    let pantalla = nueva_pantalla(24, 80, estado);
    let sesion = nueva_sesion(
        id,
        host_uuid,
        nombre.as_deref().unwrap_or(&host.nombre),
        pantalla,
        EstadoSesion::Abriendo,
        Some("resolviendo".to_string()),
        comando_inicial,
        aviso_al_conectar,
        siguiente_orden(estado),
    );
    estado
        .sesiones
        .lock()
        .map_err(|_| ErrorNucleo::General {
            detalle: "estado de sesiones envenenado".to_string(),
        })?
        .insert(id, sesion.clone());
    estado.emitir_sesiones();
    let estado_tarea = estado.clone();
    estado.runtime.spawn(async move {
        abrir_y_servir(estado_tarea, sesion).await;
    });
    Ok(id)
}

/// Parser de la sesión con el historial configurado en Ajustes de terminal
/// (Fase 25: 10 000 líneas y tope de memoria del escritorio). El emulador
/// responde a las consultas del remoto (DA1, DA2, XTVERSION…).
pub(crate) fn nueva_pantalla(
    filas: u16,
    columnas: u16,
    estado: &EstadoNucleo,
) -> Arc<std::sync::Mutex<PantallaEmulada>> {
    let ajustes = crate::ajustes::actuales(estado);
    let lineas = lineas_de_historial(
        ajustes.terminal_historial_lineas as usize,
        ajustes.terminal_historial_mib,
        columnas.max(2),
    );
    let mut pantalla = PantallaEmulada::nueva(filas.max(1), columnas.max(2), lineas, true);
    pantalla
        .emulador_mut()
        .fijar_version(env!("CARGO_PKG_VERSION"));
    Arc::new(std::sync::Mutex::new(pantalla))
}

fn tope_historial_de(estado: &EstadoNucleo, columnas: u16) -> usize {
    let ajustes = crate::ajustes::actuales(estado);
    lineas_de_historial(
        ajustes.terminal_historial_lineas as usize,
        ajustes.terminal_historial_mib,
        columnas.max(2),
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn nueva_sesion(
    id: u64,
    host_uuid: &str,
    host_nombre: &str,
    pantalla: Arc<std::sync::Mutex<PantallaEmulada>>,
    estado_inicial: EstadoSesion,
    detalle: Option<String>,
    comando_inicial: Option<String>,
    aviso_al_conectar: Option<String>,
    orden: u64,
) -> Arc<SesionViva> {
    let (comandos, receptor) = mpsc::unbounded_channel();
    Arc::new(SesionViva {
        id,
        host_uuid: host_uuid.to_string(),
        host_nombre: host_nombre.to_string(),
        estado: std::sync::Mutex::new(estado_inicial),
        detalle: std::sync::Mutex::new(detalle),
        comandos: std::sync::Mutex::new(comandos),
        receptor: std::sync::Mutex::new(Some(receptor)),
        pantalla,
        abierta_en: Some(chrono::Utc::now().timestamp()),
        titulo_remoto: std::sync::Mutex::new(None),
        titulo_personalizado: std::sync::Mutex::new(None),
        orden: std::sync::Mutex::new(orden),
        reconexion: Arc::new(tokio::sync::Notify::new()),
        intento_reconexion: std::sync::atomic::AtomicU32::new(0),
        reconexion_activa: std::sync::atomic::AtomicBool::new(false),
        comando_inicial,
        aviso_al_conectar,
        persistente: std::sync::Mutex::new(None),
    })
}

pub(crate) fn siguiente_orden(estado: &EstadoNucleo) -> u64 {
    estado
        .sesiones
        .lock()
        .ok()
        .map(|sesiones| {
            sesiones
                .values()
                .filter_map(|sesion| sesion.orden.lock().ok().map(|orden| *orden))
                .max()
                .map_or(1, |maximo| maximo.saturating_add(1))
        })
        .unwrap_or(1)
}

async fn abrir_y_servir(estado: Arc<EstadoNucleo>, sesion: Arc<SesionViva>) {
    let host_uuid = sesion.host_uuid.clone();
    // Los comandos que llegan mientras la sesión abre no se pierden: el tamaño
    // pedido se aplica al PTY y un cierre se atiende antes de abrir el canal.
    let mut receptor = sesion
        .receptor
        .lock()
        .ok()
        .and_then(|mut receptor| receptor.take());
    let mut tamano_pedido: Option<(u16, u16)> = None;
    let mut bytes_tempranos: Vec<u8> = Vec::new();
    if let Some(receptor) = receptor.as_mut() {
        while let Ok(comando) = receptor.try_recv() {
            match comando {
                ComandoSesion::Datos(bytes) => {
                    let hueco = 64 * 1024usize.saturating_sub(bytes_tempranos.len());
                    if hueco > 0 {
                        bytes_tempranos.extend_from_slice(&bytes[..bytes.len().min(hueco)]);
                    }
                }
                ComandoSesion::Redimensionar(columnas, filas) => {
                    tamano_pedido =
                        Some((columnas.clamp(2, MAX_COLUMNAS), filas.clamp(1, MAX_FILAS)));
                }
                ComandoSesion::Cerrar => {
                    fallar_sesion(&estado, &sesion, "cerrada antes de abrir").await;
                    return;
                }
                ComandoSesion::Desplazar(_) | ComandoSesion::Foco(_) => {}
            }
        }
    }
    let uso = match conexion_para_host(&estado, &host_uuid).await {
        Ok(uso) => uso,
        Err(error) => {
            fallar_sesion(&estado, &sesion, &error.to_string()).await;
            return;
        }
    };
    sesion.fijar_estado(EstadoSesion::Abriendo, Some("conectando".to_string()));
    estado.emitir_sesiones();
    let (columnas, filas) = match tamano_pedido {
        Some(tamano) => tamano,
        None => match sesion.pantalla.lock() {
            Ok(pantalla) => pantalla.screen().size(),
            Err(_) => (80, 24),
        },
    };
    if let Ok(mut pantalla) = sesion.pantalla.lock() {
        pantalla.screen_mut().set_size(filas, columnas);
    }
    // Aviso del snippet al conectar no válido: se escribe solo en la pantalla
    // local de la sesión (nunca se manda al host) antes de que llegue la salida
    // del shell.
    if let Some(aviso) = sesion.aviso_al_conectar.clone() {
        if let Ok(mut pantalla) = sesion.pantalla.lock() {
            pantalla.procesar(format!("\r\n[aviso] {aviso}\r\n").as_bytes());
        }
    }
    let canal = match abrir_canal_sesion(&estado, &sesion, &uso).await {
        Ok(canal) => canal,
        Err(motivo) => {
            fallar_sesion(&estado, &sesion, &motivo).await;
            return;
        }
    };
    if !bytes_tempranos.is_empty() {
        let _ = canal.data_bytes(bytes_tempranos).await;
    }
    // Comando inicial de las sesiones ordenadas (D286): el shell del
    // contenedor o el seguimiento de logs. Se escribe como lo haría el
    // usuario con un intro; no hay snippet al conectar en esta variante.
    if let Some(comando) = sesion.comando_inicial.clone() {
        let mut bytes = comando.into_bytes();
        if !bytes.ends_with(b"\n") {
            bytes.push(b'\n');
        }
        if let Err(error) = canal.data_bytes(bytes).await {
            fallar_sesion(&estado, &sesion, &error.to_string()).await;
            return;
        }
    }
    let rx_comandos = match receptor {
        Some(receptor) => receptor,
        None => mpsc::unbounded_channel().1,
    };
    sesion.fijar_estado(EstadoSesion::Abierta, None);
    let _ = estado.escritor.con_almacen({
        let host_uuid = host_uuid.clone();
        move |almacen| movil_bd::marcar_conexion(almacen.conexion(), &host_uuid)
    });
    estado.limpiar_error(&host_uuid);
    estado.emitir_sesiones();
    actualizar_automaticos(&estado, &host_uuid);
    bucle_con_reconexion(estado, sesion, canal, rx_comandos, uso).await;
}

/// Abre el canal PTY con el tamaño actual de la pantalla (plazo 10 s).
async fn abrir_canal_sesion(
    _estado: &EstadoNucleo,
    sesion: &SesionViva,
    uso: &UsoConexion,
) -> Result<russh::Channel<russh::client::Msg>, String> {
    let (columnas, filas) = match sesion.pantalla.lock() {
        Ok(pantalla) => pantalla.screen().size(),
        Err(_) => (80, 24),
    };
    match tokio::time::timeout(
        Duration::from_secs(10),
        abrir_canal(&uso.handle, columnas, filas),
    )
    .await
    {
        Err(_) => Err("se agotó el plazo abriendo el PTY (10 s)".to_string()),
        Ok(Err(error)) => Err(error.to_string()),
        Ok(Ok(canal)) => Ok(canal),
    }
}

async fn fallar_sesion(estado: &Arc<EstadoNucleo>, sesion: &SesionViva, motivo: &str) {
    if let Ok(mut sesiones) = estado.sesiones.lock() {
        sesiones.remove(&sesion.id);
    }
    estado.anotar_error(&sesion.host_uuid, motivo);
    let _ = estado.escritor.con_almacen({
        let host_uuid = sesion.host_uuid.clone();
        move |almacen| {
            movil_bd::marcar_estado(
                almacen.conexion(),
                &host_uuid,
                Some(magi_nucleo::modelo::UltimoEstado::Error),
            )
        }
    });
    estado.emitir_sesiones();
}

/// Fin de un bucle de canal abierto.
pub(crate) enum FinCanal {
    Cerrar,
    Eof(Option<i32>),
    Perdida(String),
}

/// Bucle de vida de una sesión: sirve el canal y, si la red cae y el host lo
/// permite, reconecta sola conservando el historial (Fase 25).
async fn bucle_con_reconexion(
    estado: Arc<EstadoNucleo>,
    sesion: Arc<SesionViva>,
    mut canal: russh::Channel<russh::client::Msg>,
    mut comandos: mpsc::UnboundedReceiver<ComandoSesion>,
    mut uso: UsoConexion,
) {
    loop {
        match servir_canal(&estado, &sesion, &mut canal, &mut comandos).await {
            FinCanal::Cerrar => {
                let _ = canal.eof().await;
                let _ = canal.close().await;
                cerrar_sesion_definitiva(&estado, &sesion).await;
                return;
            }
            FinCanal::Eof(_) => {
                cerrar_sesion_definitiva(&estado, &sesion).await;
                return;
            }
            FinCanal::Perdida(motivo) => {
                let handle_cerrado = uso.handle.is_closed();
                drop(uso);
                if handle_cerrado {
                    estado.conexiones.forzar_cierre(&sesion.host_uuid);
                }
                // Si el host no tiene reconexión automática, se queda caída y
                // se ofrece «Reconectar».
                if !host_reconectar(&estado, &sesion.host_uuid) {
                    sesion.fijar_estado(EstadoSesion::Caida, Some(motivo));
                    estado.emitir_sesiones();
                    actualizar_automaticos(&estado, &sesion.host_uuid);
                    return;
                }
                match reconectar_con_esperas(&estado, &sesion, &mut comandos, false).await {
                    Ok((nuevo_uso, nuevo_canal)) => {
                        uso = nuevo_uso;
                        canal = nuevo_canal;
                    }
                    Err(FinReconexion::Cerrar) => {
                        cerrar_sesion_definitiva(&estado, &sesion).await;
                        return;
                    }
                    Err(FinReconexion::Fatal(motivo)) => {
                        cerrar_por_reconexion(&estado, &sesion, &motivo).await;
                        return;
                    }
                }
            }
        }
    }
}

/// Cierra una pestaña que no puede volver (credenciales rechazadas o host
/// borrado), sin reintentos.
async fn cerrar_por_reconexion(estado: &Arc<EstadoNucleo>, sesion: &SesionViva, motivo: &str) {
    if let Ok(mut sesiones) = estado.sesiones.lock() {
        sesiones.remove(&sesion.id);
    }
    let _ = estado.escritor.con_almacen({
        let host_uuid = sesion.host_uuid.clone();
        let motivo = motivo.to_string();
        move |almacen| {
            let conexion = almacen.conexion();
            let host_id: Option<i64> = conexion
                .query_row(
                    "SELECT id FROM HOSTS WHERE uuid = ?1",
                    [&host_uuid],
                    |fila| fila.get(0),
                )
                .ok();
            if let Some(host_id) = host_id {
                let _ = registro::anotar(
                    conexion,
                    registro::SESION_CERRADA,
                    Some(host_id),
                    None,
                    &format!("la pestaña se cerró al reconectar: {motivo}"),
                    ResultadoRegistro::Error,
                );
            }
        }
    });
    estado
        .retrollamadas
        .oyente
        .estado_reconexion(EstadoReconexionMovil {
            sesion: sesion.id,
            estado: EstadoReconexion::Cerrada,
            intento: sesion.intento_reconexion(),
            detalle: Some(motivo.to_string()),
        });
    estado.emitir_sesiones();
    actualizar_automaticos(estado, &sesion.host_uuid);
    cerrar_tuneles_temporales_de_sesion(estado, sesion.id).await;
}

fn host_reconectar(estado: &EstadoNucleo, host_uuid: &str) -> bool {
    let uuid = host_uuid.to_string();
    con_almacen(estado, move |almacen| {
        movil_bd::host_por_uuid(almacen.conexion(), &uuid)
            .ok()
            .flatten()
            .map(|host| host.reconectar)
            .unwrap_or(false)
    })
    .unwrap_or(false)
}

enum FinReconexion {
    Cerrar,
    Fatal(String),
}

/// Esperas crecientes de la reconexión automática: 1, 2, 5, 10 y 30 s.
const ESPERAS_RECONEXION: [u64; 5] = [1, 2, 5, 10, 30];

/// Reintenta conectar con esperas crecientes, despertando antes si vuelve la
/// red, la app pasa al frente o se pulsa «Reconectar ahora». Conserva el
/// historial y añade la línea «── reconectada HH:MM ──» sin mandarla al
/// remoto. `manual` salta la espera inicial y puede dialogar.
async fn reconectar_con_esperas(
    estado: &Arc<EstadoNucleo>,
    sesion: &Arc<SesionViva>,
    comandos: &mut mpsc::UnboundedReceiver<ComandoSesion>,
    manual: bool,
) -> Result<(UsoConexion, russh::Channel<russh::client::Msg>), FinReconexion> {
    sesion
        .reconexion_activa
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let mut intento = 0u32;
    let mut huella_pedida = false;
    loop {
        // Cierre pedido por la persona mientras se espera o se reintenta.
        while let Ok(comando) = comandos.try_recv() {
            if matches!(comando, ComandoSesion::Cerrar) {
                sesion
                    .reconexion_activa
                    .store(false, std::sync::atomic::Ordering::Relaxed);
                return Err(FinReconexion::Cerrar);
            }
        }
        if intento > 0 || !manual {
            let espera = if manual {
                0
            } else {
                ESPERAS_RECONEXION[usize::try_from(intento).unwrap_or(0).min(4)]
            };
            if espera > 0 {
                let dormir = tokio::time::sleep(Duration::from_secs(espera));
                tokio::pin!(dormir);
                tokio::select! {
                    _ = &mut dormir => {}
                    _ = sesion.reconexion.notified() => {}
                    comando = comandos.recv() => {
                        if matches!(comando, Some(ComandoSesion::Cerrar) | None) {
                            sesion.reconexion_activa.store(false, std::sync::atomic::Ordering::Relaxed);
                            return Err(FinReconexion::Cerrar);
                        }
                    }
                }
            }
        }
        intento = intento.saturating_add(1);
        sesion.fijar_intento_reconexion(intento);
        sesion.fijar_estado(
            EstadoSesion::Reconectando,
            Some(format!("reconectando… intento {intento}")),
        );
        estado
            .retrollamadas
            .oyente
            .estado_reconexion(EstadoReconexionMovil {
                sesion: sesion.id,
                estado: EstadoReconexion::Reconectando,
                intento,
                detalle: Some(format!("reconectando… intento {intento}")),
            });
        estado.emitir_sesiones();

        let politica = if manual || huella_pedida {
            Politica::Interactiva
        } else {
            Politica::Automatica
        };
        let resultado = conexiones::conexion_para_host(estado, &sesion.host_uuid, politica).await;
        match resultado {
            Ok(uso) => match abrir_canal_sesion(estado, sesion, &uso).await {
                Ok(canal) => {
                    sesion
                        .reconexion_activa
                        .store(false, std::sync::atomic::Ordering::Relaxed);
                    sesion.fijar_intento_reconexion(0);
                    sesion.fijar_estado(EstadoSesion::Abierta, None);
                    // La línea de reconexión es local: nunca llega al remoto.
                    let hora = chrono::Local::now().format("%H:%M");
                    if let Ok(mut pantalla) = sesion.pantalla.lock() {
                        pantalla.procesar(format!("\r\n── reconectada {hora} ──\r\n").as_bytes());
                    }
                    estado.limpiar_error(&sesion.host_uuid);
                    estado.emitir_sesiones();
                    estado
                        .retrollamadas
                        .oyente
                        .estado_reconexion(EstadoReconexionMovil {
                            sesion: sesion.id,
                            estado: EstadoReconexion::Conectada,
                            intento,
                            detalle: None,
                        });
                    return Ok((uso, canal));
                }
                Err(motivo) => {
                    drop(uso);
                    if !manual && !huella_pedida {
                        // Sigue con la espera creciente.
                        let _ = motivo;
                    } else {
                        sesion
                            .reconexion_activa
                            .store(false, std::sync::atomic::Ordering::Relaxed);
                        return Err(FinReconexion::Fatal(motivo));
                    }
                }
            },
            Err(ErrorNucleo::HuellaSinAceptar) if !manual && !huella_pedida => {
                // Una huella cambiada nunca se acepta sola: se para el reintento
                // automático y se abre el diálogo de huella de siempre.
                huella_pedida = true;
                sesion.fijar_estado(
                    EstadoSesion::Reconectando,
                    Some("huella cambiada: esperando confirmación".to_string()),
                );
                estado.emitir_sesiones();
                continue;
            }
            Err(ErrorNucleo::NoEncontrado { .. }) => {
                sesion
                    .reconexion_activa
                    .store(false, std::sync::atomic::Ordering::Relaxed);
                return Err(FinReconexion::Fatal(
                    "el host ya no está en el inventario".to_string(),
                ));
            }
            Err(ErrorNucleo::SinCredenciales) => {
                sesion
                    .reconexion_activa
                    .store(false, std::sync::atomic::Ordering::Relaxed);
                return Err(FinReconexion::Fatal(
                    "credenciales rechazadas: no se puede reconectar".to_string(),
                ));
            }
            Err(error) if manual || huella_pedida => {
                sesion
                    .reconexion_activa
                    .store(false, std::sync::atomic::Ordering::Relaxed);
                return Err(FinReconexion::Fatal(error.to_string()));
            }
            Err(_) => {
                // Error de red: se reintenta con la siguiente espera.
            }
        }
        // Si la persona pulsó «Reconectar ahora» o llegó un aviso de red, no
        // se espera la espera completa en la siguiente vuelta.
    }
}

pub(crate) async fn servir_canal(
    estado: &Arc<EstadoNucleo>,
    sesion: &Arc<SesionViva>,
    canal: &mut russh::Channel<russh::client::Msg>,
    comandos: &mut mpsc::UnboundedReceiver<ComandoSesion>,
) -> FinCanal {
    let mut generador = GeneradorTramos::nuevo(sesion.id);
    let mut intervalo = tokio::time::interval(Duration::from_millis(33));
    let mut sucio = true;
    let mut completa = true;
    let mut vio_eof = false;
    let mut codigo_salida: Option<i32> = None;
    // El redimensionado se agrupa 50 ms (F7): la UI puede pedir varios al
    // abrirse o cerrarse el teclado y el remoto recibe el último.
    let mut redimension_pendiente: Option<(u16, u16)> = None;
    let mut ultimo_redimension = std::time::Instant::now();
    let mut sincronizada_desde: Option<std::time::Instant> = None;
    loop {
        tokio::select! {
            comando = comandos.recv() => match comando {
                Some(ComandoSesion::Datos(bytes)) => {
                    if canal.data_bytes(bytes).await.is_err() {
                        return FinCanal::Perdida("la conexión se ha perdido".to_string());
                    }
                }
                Some(ComandoSesion::Redimensionar(columnas, filas)) => {
                    redimension_pendiente = Some((
                        columnas.clamp(2, MAX_COLUMNAS),
                        filas.clamp(1, MAX_FILAS),
                    ));
                }
                Some(ComandoSesion::Desplazar(filas)) => {
                    if let Ok(mut pantalla) = sesion.pantalla.lock() {
                        let actual = pantalla.screen().scrollback() as i32;
                        let nuevo = (actual + filas).max(0) as usize;
                        pantalla.desplazar_historial(nuevo);
                    }
                    completa = true;
                    sucio = true;
                }
                Some(ComandoSesion::Foco(si)) => {
                    let foco = sesion
                        .pantalla
                        .lock()
                        .map(|pantalla| pantalla.emulador().modos().foco)
                        .unwrap_or(false);
                    if foco {
                        let bytes: &[u8] = if si { b"\x1b[I" } else { b"\x1b[O" };
                        if canal.data_bytes(bytes.to_vec()).await.is_err() {
                            return FinCanal::Perdida("la conexión se ha perdido".to_string());
                        }
                    }
                }
                Some(ComandoSesion::Cerrar) | None => {
                    return FinCanal::Cerrar;
                }
            },
            mensaje = canal.wait() => match mensaje {
                Some(ChannelMsg::Data { data }) | Some(ChannelMsg::ExtendedData { data, .. }) => {
                    let mut respuestas = Vec::new();
                    let mut titulo = None;
                    let mut aviso = None;
                    let mut portapapeles = None;
                    let mut portapapeles_descartado = false;
                    let mut pedido = false;
                    if let Ok(mut pantalla) = sesion.pantalla.lock() {
                        respuestas = pantalla.procesar(&data);
                        titulo = pantalla.emulador_mut().tomar_titulo();
                        aviso = pantalla.emulador_mut().tomar_aviso();
                        portapapeles = pantalla.emulador_mut().tomar_portapapeles();
                        portapapeles_descartado =
                            pantalla.emulador_mut().tomar_portapapeles_descartado();
                        pedido = pantalla.emulador_mut().tomar_portapapeles_pedido();
                    }
                    if !respuestas.is_empty()
                        && canal.data_bytes(respuestas).await.is_err()
                    {
                        return FinCanal::Perdida("la conexión se ha perdido".to_string());
                    }
                    procesar_eventos_pantalla(
                        estado,
                        sesion,
                        titulo,
                        aviso,
                        portapapeles,
                        portapapeles_descartado,
                        pedido,
                    );
                    sucio = true;
                }
                Some(ChannelMsg::ExitStatus { exit_status }) => {
                    codigo_salida = i32::try_from(exit_status).ok();
                }
                Some(ChannelMsg::Failure) => {
                    return FinCanal::Perdida("el host rechazó la orden".to_string());
                }
                Some(ChannelMsg::Eof) => {
                    vio_eof = true;
                }
                Some(ChannelMsg::Close) | None => {
                    if vio_eof || codigo_salida.is_some() {
                        return FinCanal::Eof(codigo_salida);
                    }
                    return FinCanal::Perdida("la conexión se ha perdido".to_string());
                }
                _ => {}
            },
            _ = intervalo.tick() => {
                if let Some((columnas, filas)) = redimension_pendiente {
                    if ultimo_redimension.elapsed() >= Duration::from_millis(50) {
                        let _ = canal
                            .window_change(
                                u32::from(columnas.min(MAX_COLUMNAS)),
                                u32::from(filas.min(MAX_FILAS)),
                                0,
                                0,
                            )
                            .await;
                        if let Ok(mut pantalla) = sesion.pantalla.lock() {
                            let tope = tope_historial_de(estado, columnas);
                            pantalla.redimensionar(
                                filas.min(MAX_FILAS),
                                columnas.min(MAX_COLUMNAS),
                                tope,
                            );
                        }
                        redimension_pendiente = None;
                        ultimo_redimension = std::time::Instant::now();
                        completa = true;
                        sucio = true;
                    }
                }
                // Modo 2026 (salida sincronizada): no se pinta un bloque a
                // medias; como mucho se espera SALIDA_SINCRONIZADA_MAX.
                let sincronizada = sesion
                    .pantalla
                    .lock()
                    .map(|pantalla| pantalla.emulador().modos().salida_sincronizada)
                    .unwrap_or(false);
                if sincronizada {
                    let desde = *sincronizada_desde.get_or_insert_with(std::time::Instant::now);
                    if desde.elapsed() < SALIDA_SINCRONIZADA_MAX {
                        continue;
                    }
                } else {
                    sincronizada_desde = None;
                }
                if sucio {
                    let pantalla = sesion.pantalla.lock().ok().and_then(|pantalla| {
                        let ahora = std::time::Instant::now();
                        generador.actualizar_screen(pantalla.screen(), completa, ahora)
                    });
                    if let Some(pantalla) = pantalla {
                        estado.retrollamadas.oyente.pantalla(mapear_pantalla(&pantalla));
                        sucio = false;
                        completa = false;
                    }
                }
            }
        }
    }
}

fn procesar_eventos_pantalla(
    estado: &Arc<EstadoNucleo>,
    sesion: &Arc<SesionViva>,
    titulo: Option<String>,
    aviso: Option<magi_nucleo::terminal::emulador::Aviso>,
    portapapeles: Option<String>,
    portapapeles_descartado: bool,
    pedido_lectura: bool,
) {
    if let Some(titulo) = titulo {
        if let Ok(mut actual) = sesion.titulo_remoto.lock() {
            *actual = Some(titulo.clone());
        }
        estado.retrollamadas.oyente.titulo(sesion.id, titulo);
        estado.emitir_sesiones();
    }
    if let Some(aviso) = aviso {
        let origen = match aviso.origen {
            OrigenAvisoNucleo::Campana => OrigenAviso::Campana,
            OrigenAvisoNucleo::Osc9 => OrigenAviso::Osc9,
            OrigenAvisoNucleo::Osc777 => OrigenAviso::Osc777,
        };
        estado.retrollamadas.oyente.aviso(AvisoMovil {
            sesion: sesion.id,
            host_uuid: sesion.host_uuid.clone(),
            host_nombre: sesion.host_nombre.clone(),
            texto: aviso.texto,
            origen,
            hora: aviso.hora,
        });
    }
    // El remoto nunca lee el portapapeles: una lectura no se contesta.
    let _ = pedido_lectura;
    if let Some(texto) = portapapeles {
        entregar_copia_remota(estado, sesion, texto);
    }
    if portapapeles_descartado {
        estado.retrollamadas.oyente.copia_remota(CopiaRemotaMovil {
            sesion: sesion.id,
            host_uuid: sesion.host_uuid.clone(),
            host_nombre: sesion.host_nombre.clone(),
            texto: String::new(),
            bytes: 0,
            permitida: false,
            demasiado: true,
        });
    }
}

/// Entrega o deja pendiente una copia del remoto (OSC 52) según el permiso
/// del host (columna propia del equipo `HOSTS.portapapeles_remoto`).
fn entregar_copia_remota(estado: &Arc<EstadoNucleo>, sesion: &SesionViva, texto: String) {
    let bytes = texto.len() as u64;
    let host_uuid = sesion.host_uuid.clone();
    let permitido = con_almacen(estado, move |almacen| {
        movil_bd::host_por_uuid(almacen.conexion(), &host_uuid)
            .ok()
            .flatten()
            .map(|host| host.portapapeles_remoto)
            .unwrap_or(false)
    })
    .unwrap_or(false);
    if permitido {
        estado.retrollamadas.oyente.copia_remota(CopiaRemotaMovil {
            sesion: sesion.id,
            host_uuid: sesion.host_uuid.clone(),
            host_nombre: sesion.host_nombre.clone(),
            texto,
            bytes,
            permitida: true,
            demasiado: false,
        });
        return;
    }
    if let Ok(mut pendientes) = estado.copias_pendientes.lock() {
        // Caducan a los 60 s y se acotan en número y bytes: lo pendiente vive
        // en memoria sin permiso y el remoto no puede llenarla.
        pendientes.retain(|_, pendiente| pendiente.instante.elapsed() <= Duration::from_secs(60));
        if pendientes.len() >= 16 {
            let viejo = pendientes
                .iter()
                .min_by_key(|(_, pendiente)| pendiente.instante)
                .map(|(host, _)| host.clone());
            if let Some(viejo) = viejo {
                pendientes.remove(&viejo);
            }
        }
        let mut bytes_totales: usize = pendientes
            .values()
            .map(|pendiente| pendiente.texto.len())
            .sum();
        while bytes_totales.saturating_add(texto.len()) > 4 * 1024 * 1024 && !pendientes.is_empty()
        {
            let viejo = pendientes
                .iter()
                .min_by_key(|(_, pendiente)| pendiente.instante)
                .map(|(host, _)| host.clone());
            let Some(viejo) = viejo else {
                break;
            };
            if let Some(quitado) = pendientes.remove(&viejo) {
                bytes_totales = bytes_totales.saturating_sub(quitado.texto.len());
            }
        }
        if texto.len() <= 4 * 1024 * 1024 {
            pendientes.insert(
                sesion.host_uuid.clone(),
                CopiaPendiente {
                    texto: texto.clone(),
                    sesion: sesion.id,
                    host_nombre: sesion.host_nombre.clone(),
                    instante: std::time::Instant::now(),
                },
            );
        }
    }
    estado.retrollamadas.oyente.copia_remota(CopiaRemotaMovil {
        sesion: sesion.id,
        host_uuid: sesion.host_uuid.clone(),
        host_nombre: sesion.host_nombre.clone(),
        texto,
        bytes,
        permitida: false,
        demasiado: false,
    });
}

async fn cerrar_sesion_definitiva(estado: &Arc<EstadoNucleo>, sesion: &SesionViva) {
    if let Ok(mut sesiones) = estado.sesiones.lock() {
        sesiones.remove(&sesion.id);
    }
    let _ = estado.escritor.con_almacen({
        let host_uuid = sesion.host_uuid.clone();
        move |almacen| {
            let conexion = almacen.conexion();
            let host_id: Option<i64> = conexion
                .query_row(
                    "SELECT id FROM HOSTS WHERE uuid = ?1",
                    [&host_uuid],
                    |fila| fila.get(0),
                )
                .ok();
            if let Some(host_id) = host_id {
                let _ = registro::anotar(
                    conexion,
                    registro::SESION_CERRADA,
                    Some(host_id),
                    None,
                    "la sesión del móvil terminó",
                    ResultadoRegistro::Ok,
                );
            }
        }
    });
    estado.emitir_sesiones();
    actualizar_automaticos(estado, &sesion.host_uuid);
    cerrar_tuneles_temporales_de_sesion(estado, sesion.id).await;
}

fn mapear_pantalla(pantalla: &magi_nucleo::terminal::tramos::PantallaTramos) -> PantallaDto {
    let filas_cambiadas = pantalla
        .filas_cambiadas
        .iter()
        .map(|(fila, tramos)| FilaPantalla {
            fila: u32::from(*fila),
            tramos: tramos.iter().map(mapear_tramo).collect(),
        })
        .collect();
    PantallaDto {
        sesion: pantalla.sesion,
        columnas: u32::from(pantalla.columnas),
        filas: u32::from(pantalla.filas),
        filas_cambiadas,
        cursor: pantalla.cursor.map(|(columna, fila)| Posicion {
            columna: u32::from(columna),
            fila: u32::from(fila),
        }),
        desplazamiento: pantalla.desplazamiento.min(u32::MAX as usize) as u32,
        completa: pantalla.completa,
    }
}

fn mapear_tramo(tramo: &magi_nucleo::terminal::tramos::Tramo) -> Tramo {
    Tramo {
        texto: tramo.texto.clone(),
        primer_plano: mapear_color(tramo.primer_plano),
        fondo: mapear_color(tramo.fondo),
        negrita: tramo.negrita,
        cursiva: tramo.cursiva,
        subrayado: tramo.subrayado,
        inverso: tramo.inverso,
    }
}

fn mapear_color(color: magi_nucleo::terminal::tramos::Color) -> Color {
    match color {
        magi_nucleo::terminal::tramos::Color::Predeterminado => Color::Predeterminado,
        magi_nucleo::terminal::tramos::Color::Indice(indice) => Color::Indice(indice),
        magi_nucleo::terminal::tramos::Color::Rgb(rojo, verde, azul) => {
            Color::Rgb(rojo, verde, azul)
        }
    }
}

pub(crate) fn sesion_de(estado: &EstadoNucleo, id: u64) -> Result<Arc<SesionViva>, ErrorNucleo> {
    estado
        .sesiones
        .lock()
        .ok()
        .and_then(|sesiones| sesiones.get(&id).cloned())
        .ok_or(ErrorNucleo::NoEncontrado {
            detalle: format!("la sesión {id}"),
        })
}

/// Escribe bytes tal cual en el PTY.
pub fn escribir(estado: &EstadoNucleo, id: u64, bytes: Vec<u8>) -> Result<(), ErrorNucleo> {
    sesion_de(estado, id)?.ordenar(ComandoSesion::Datos(bytes));
    Ok(())
}

/// Codifica una tecla según el modo del terminal (kitty, modifyOtherKeys,
/// cursor de aplicación) y la escribe.
pub fn tecla(
    estado: &EstadoNucleo,
    id: u64,
    tecla: Tecla,
    modificadores: Modificadores,
) -> Result<(), ErrorNucleo> {
    let sesion = sesion_de(estado, id)?;
    let modo = sesion
        .pantalla
        .lock()
        .map(|pantalla| ModoTerminal::desde_emulador(&pantalla))
        .unwrap_or_default();
    let tecla = mapear_tecla(tecla)?;
    let modificadores = teclas::Modificadores {
        mayusculas: modificadores.mayus,
        alt: modificadores.alt,
        ctrl: modificadores.ctrl,
    };
    if let Some(bytes) = teclas::codificar(tecla, modificadores, modo) {
        sesion.ordenar(ComandoSesion::Datos(bytes));
    }
    Ok(())
}

fn mapear_tecla(tecla: Tecla) -> Result<teclas::Tecla, ErrorNucleo> {
    Ok(match tecla {
        Tecla::Escape => teclas::Tecla::Escape,
        Tecla::Tab => teclas::Tecla::Tabulador,
        Tecla::Enter => teclas::Tecla::Intro,
        Tecla::Retroceso => teclas::Tecla::Retroceso,
        Tecla::Arriba => teclas::Tecla::Arriba,
        Tecla::Abajo => teclas::Tecla::Abajo,
        Tecla::Izquierda => teclas::Tecla::Izquierda,
        Tecla::Derecha => teclas::Tecla::Derecha,
        Tecla::Inicio => teclas::Tecla::Inicio,
        Tecla::Fin => teclas::Tecla::Fin,
        Tecla::RePag => teclas::Tecla::RePagina,
        Tecla::AvPag => teclas::Tecla::AvPagina,
        Tecla::Supr => teclas::Tecla::Suprimir,
        Tecla::Insert => teclas::Tecla::Insertar,
        Tecla::F(numero) => teclas::Tecla::F(numero),
        Tecla::Caracter(texto) => {
            let mut caracteres = texto.chars();
            match (caracteres.next(), caracteres.next()) {
                (Some(caracter), None) => teclas::Tecla::Caracter(caracter),
                _ => {
                    return Err(ErrorNucleo::EstadoInvalido {
                        detalle: format!("«{texto}» no es un solo carácter"),
                    })
                }
            }
        }
    })
}

/// Pega texto saneado (pegado entre corchetes si el remoto lo activó).
pub fn pegar(estado: &EstadoNucleo, id: u64, texto: String) -> Result<(), ErrorNucleo> {
    let sesion = sesion_de(estado, id)?;
    let modo = sesion
        .pantalla
        .lock()
        .map(|pantalla| ModoTerminal::desde_emulador(&pantalla))
        .unwrap_or_default();
    let saneado = pegado::sanear(&texto);
    if let Some(bytes) = pegado::pegar(&saneado, modo.pegado_corchetes) {
        sesion.ordenar(ComandoSesion::Datos(bytes));
    }
    Ok(())
}

/// ¿Hace falta avisar antes de pegar (varias líneas sin pegado entre
/// corchetes)?
pub fn necesita_aviso_pegado(
    estado: &EstadoNucleo,
    id: u64,
    texto: &str,
) -> Result<bool, ErrorNucleo> {
    let sesion = sesion_de(estado, id)?;
    let modo = sesion
        .pantalla
        .lock()
        .map(|pantalla| ModoTerminal::desde_emulador(&pantalla))
        .unwrap_or_default();
    Ok(!modo.pegado_corchetes && pegado::varias_lineas(&pegado::sanear(texto)))
}

pub fn pegado_entre_corchetes(estado: &EstadoNucleo, id: u64) -> Result<bool, ErrorNucleo> {
    Ok(sesion_de(estado, id)?.pegado_entre_corchetes())
}

pub fn redimensionar(
    estado: &EstadoNucleo,
    id: u64,
    columnas: u32,
    filas: u32,
) -> Result<(), ErrorNucleo> {
    sesion_de(estado, id)?.ordenar(ComandoSesion::Redimensionar(
        columnas.clamp(2u32, u32::from(MAX_COLUMNAS)) as u16,
        filas.clamp(1u32, u32::from(MAX_FILAS)) as u16,
    ));
    Ok(())
}

pub fn desplazar(estado: &EstadoNucleo, id: u64, filas: i32) -> Result<(), ErrorNucleo> {
    sesion_de(estado, id)?.ordenar(ComandoSesion::Desplazar(filas));
    Ok(())
}

pub fn foco(estado: &EstadoNucleo, id: u64, si: bool) -> Result<(), ErrorNucleo> {
    sesion_de(estado, id)?.ordenar(ComandoSesion::Foco(si));
    Ok(())
}

pub fn raton_activo(estado: &EstadoNucleo, id: u64) -> Result<bool, ErrorNucleo> {
    let sesion = sesion_de(estado, id)?;
    let activo = sesion
        .pantalla
        .lock()
        .map(|pantalla| raton::ModoRaton::desde_pantalla(pantalla.screen()).pedido())
        .unwrap_or(false);
    Ok(activo)
}

pub fn raton(estado: &EstadoNucleo, id: u64, evento: EventoRaton) -> Result<(), ErrorNucleo> {
    let sesion = sesion_de(estado, id)?;
    let (modo, bytes) = {
        let pantalla = sesion.pantalla.lock().map_err(|_| ErrorNucleo::General {
            detalle: "la pantalla de la sesión no está disponible".to_string(),
        })?;
        let modo = raton::ModoRaton::desde_pantalla(pantalla.screen());
        let evento = raton::Evento {
            accion: match evento.accion {
                crate::api::AccionRaton::Pulsar => raton::Accion::Pulsar,
                crate::api::AccionRaton::Soltar => raton::Accion::Soltar,
                crate::api::AccionRaton::Arrastrar => raton::Accion::Arrastrar,
                crate::api::AccionRaton::RuedaArriba => raton::Accion::RuedaArriba,
                crate::api::AccionRaton::RuedaAbajo => raton::Accion::RuedaAbajo,
            },
            boton: match evento.boton {
                crate::api::BotonRaton::Izquierda => raton::Boton::Izquierda,
                crate::api::BotonRaton::Media => raton::Boton::Media,
                crate::api::BotonRaton::Derecha => raton::Boton::Derecha,
                crate::api::BotonRaton::Ninguno => raton::Boton::Ninguno,
            },
            columna: evento.columna.saturating_add(1).min(u32::from(u16::MAX)) as u16,
            fila: evento.fila.saturating_add(1).min(u32::from(u16::MAX)) as u16,
            modificadores: teclas::Modificadores {
                mayusculas: evento.modificadores.mayus,
                alt: evento.modificadores.alt,
                ctrl: evento.modificadores.ctrl,
            },
        };
        (modo, raton::codificar(&evento, modo))
    };
    let _ = modo;
    if let Some(bytes) = bytes {
        sesion.ordenar(ComandoSesion::Datos(bytes));
    }
    Ok(())
}

pub fn texto_seleccion(
    estado: &EstadoNucleo,
    id: u64,
    desde: Posicion,
    hasta: Posicion,
) -> Result<String, ErrorNucleo> {
    let sesion = sesion_de(estado, id)?;
    sesion
        .texto_seleccion(
            (
                desde.columna.min(u32::from(u16::MAX)) as u16,
                desde.fila.min(u32::from(u16::MAX)) as u16,
            ),
            (
                hasta.columna.min(u32::from(u16::MAX)) as u16,
                hasta.fila.min(u32::from(u16::MAX)) as u16,
            ),
        )
        .ok_or_else(|| ErrorNucleo::General {
            detalle: "no se pudo leer la pantalla".to_string(),
        })
}

pub fn cerrar_sesion(estado: &EstadoNucleo, id: u64) -> Result<(), ErrorNucleo> {
    let sesion = sesion_de(estado, id)?;
    if matches!(
        sesion.estado(),
        EstadoSesion::Caida
            | EstadoSesion::Reconectando
            | EstadoSesion::Soltada
            | EstadoSesion::EnPausa
    ) {
        // Una sesión caída o reconectando no tiene tarea que atienda el cierre
        // en el canal; se quita ya del mapa.
        if let Ok(mut sesiones) = estado.sesiones.lock() {
            sesiones.remove(&id);
        }
        estado.emitir_sesiones();
        return Ok(());
    }
    sesion.ordenar(ComandoSesion::Cerrar);
    Ok(())
}

/// Renombra una pestaña (o quita el nombre propio con None). El nombre dura lo
/// que la pestaña y gana al título del remoto.
pub fn renombrar_sesion(
    estado: &EstadoNucleo,
    id: u64,
    nombre: Option<String>,
) -> Result<(), ErrorNucleo> {
    let sesion = sesion_de(estado, id)?;
    let limpio = nombre
        .map(|nombre| {
            nombre
                .chars()
                .filter(|caracter| !caracter.is_control())
                .collect::<String>()
                .trim()
                .chars()
                .take(80)
                .collect::<String>()
        })
        .filter(|nombre| !nombre.is_empty());
    if let Ok(mut actual) = sesion.titulo_personalizado.lock() {
        *actual = limpio;
    }
    estado.emitir_sesiones();
    Ok(())
}

/// Mueve una pestaña a la posición indicada (0 = primera).
pub fn mover_sesion(estado: &EstadoNucleo, id: u64, posicion: u32) -> Result<(), ErrorNucleo> {
    let sesion = sesion_de(estado, id)?;
    let mut ids: Vec<(u64, u64)> = estado
        .sesiones
        .lock()
        .ok()
        .map(|sesiones| {
            sesiones
                .values()
                .map(|sesion| {
                    let orden = sesion
                        .orden
                        .lock()
                        .ok()
                        .map(|orden| *orden)
                        .unwrap_or(sesion.id);
                    (orden, sesion.id)
                })
                .collect()
        })
        .unwrap_or_default();
    ids.sort();
    ids.retain(|(_, sesion_id)| *sesion_id != id);
    let posicion = (posicion as usize).min(ids.len());
    ids.insert(posicion, (0, id));
    for (indice, (_, sesion_id)) in ids.into_iter().enumerate() {
        if let Some(sesion) = estado
            .sesiones
            .lock()
            .ok()
            .and_then(|sesiones| sesiones.get(&sesion_id).cloned())
        {
            if let Ok(mut orden) = sesion.orden.lock() {
                *orden = indice as u64 + 1;
            }
        }
    }
    let _ = sesion;
    estado.emitir_sesiones();
    Ok(())
}

/// Reconecta una sesión caída con el mismo nombre, conservando su historial.
pub async fn reconectar(estado: &Arc<EstadoNucleo>, id: u64) -> Result<(), ErrorNucleo> {
    let sesion = sesion_de(estado, id)?;
    let actual = sesion.estado();
    if actual == EstadoSesion::Reconectando {
        sesion.despertar_reconexion();
        return Ok(());
    }
    if actual != EstadoSesion::Caida {
        return Err(ErrorNucleo::EstadoInvalido {
            detalle: "solo se reconecta una sesión caída".to_string(),
        });
    }
    // Nuevo canal de comandos para la tarea que vuelve a abrir.
    let (tx, mut rx) = mpsc::unbounded_channel();
    if let Ok(mut comandos) = sesion.comandos.lock() {
        *comandos = tx;
    }
    sesion.fijar_estado(
        EstadoSesion::Reconectando,
        Some("reconectando…".to_string()),
    );
    estado.emitir_sesiones();
    let estado_tarea = estado.clone();
    let sesion_tarea = sesion.clone();
    estado.runtime.spawn(async move {
        match reconectar_con_esperas(&estado_tarea, &sesion_tarea, &mut rx, true).await {
            Ok((uso, canal)) => {
                // El comando inicial se reescribe al reconectar (como la F11):
                // snippet al conectar o comando de la pestaña ordenada.
                let comando_inicial = match sesion_tarea.comando_inicial.clone() {
                    Some(comando) => Some(comando),
                    None => {
                        match resolver_snippet_al_conectar(&estado_tarea, &sesion_tarea.host_uuid) {
                            AlConectar::Comando(comando) => Some(comando),
                            _ => None,
                        }
                    }
                };
                if let Some(comando) = comando_inicial {
                    let mut bytes = comando.into_bytes();
                    if !bytes.ends_with(b"\n") {
                        bytes.push(b'\n');
                    }
                    let _ = canal.data_bytes(bytes).await;
                }
                sesion_tarea.fijar_estado(EstadoSesion::Abierta, None);
                estado_tarea.emitir_sesiones();
                bucle_con_reconexion(estado_tarea, sesion_tarea, canal, rx, uso).await;
            }
            Err(FinReconexion::Cerrar) => {
                cerrar_sesion_definitiva(&estado_tarea, &sesion_tarea).await;
            }
            Err(FinReconexion::Fatal(motivo)) => {
                sesion_tarea.fijar_estado(EstadoSesion::Caida, Some(motivo));
                estado_tarea.emitir_sesiones();
            }
        }
    });
    Ok(())
}

// ------------------------------------------------------- historial y enlaces

/// Abre una captura de la pestaña en el modo historial (Fase 25).
pub fn historial_abrir(
    estado: &EstadoNucleo,
    id: u64,
) -> Result<crate::api::HistorialVista, ErrorNucleo> {
    let sesion = sesion_de(estado, id)?;
    let (captura, alterna) = {
        let mut pantalla = sesion.pantalla.lock().map_err(|_| ErrorNucleo::General {
            detalle: "la pantalla de la sesión no está disponible".to_string(),
        })?;
        let alterna = pantalla.screen().alternate_screen();
        (historial::capturar(&mut pantalla), alterna)
    };
    let lineas = captura.lineas.clone();
    if let Ok(mut activo) = estado.historial_activo.lock() {
        *activo = Some(HistorialActivo {
            sesion: id,
            lineas,
            alterna,
            seleccion: None,
        });
    }
    Ok(crate::api::HistorialVista {
        sesion: id,
        lineas: captura
            .lineas
            .iter()
            .map(|linea| crate::api::LineaHistorialMovil {
                texto: linea.texto(),
                envuelta: linea.envuelta,
            })
            .collect(),
        historial: u32::try_from(captura.historial).unwrap_or(u32::MAX),
        alterna,
    })
}

/// Busca en la captura abierta (texto o expresión regular). Devuelve las
/// coincidencias o el error de la expresión.
pub fn historial_buscar(
    estado: &EstadoNucleo,
    texto: &str,
    regex: bool,
    _sentido: bool,
) -> Result<crate::api::BusquedaHistorial, ErrorNucleo> {
    let activo = estado
        .historial_activo
        .lock()
        .map_err(|_| ErrorNucleo::General {
            detalle: "el modo historial no está disponible".to_string(),
        })?;
    let Some(activo) = activo.as_ref() else {
        return Err(ErrorNucleo::EstadoInvalido {
            detalle: "abre primero el historial".to_string(),
        });
    };
    let clase = if regex {
        historial::ClaseBusqueda::Expresion
    } else {
        historial::ClaseBusqueda::Texto
    };
    let desde = activo.lineas.len().saturating_sub(1);
    match historial::buscar(&activo.lineas, texto, clase, desde) {
        Ok(coincidencias) => Ok(crate::api::BusquedaHistorial {
            coincidencias: coincidencias
                .into_iter()
                .map(|c| crate::api::CoincidenciaHistorial {
                    linea: c.linea as u32,
                    inicio: c.inicio as u32,
                    fin: c.fin as u32,
                })
                .collect(),
            error: None,
        }),
        Err(historial::ErrorBusqueda::Vacio) => Ok(crate::api::BusquedaHistorial {
            coincidencias: Vec::new(),
            error: Some("escribe un texto para buscar".to_string()),
        }),
        Err(historial::ErrorBusqueda::DemasiadoLargo) => Ok(crate::api::BusquedaHistorial {
            coincidencias: Vec::new(),
            error: Some("el patrón es demasiado largo".to_string()),
        }),
        Err(historial::ErrorBusqueda::Invalida(motivo)) => Ok(crate::api::BusquedaHistorial {
            coincidencias: Vec::new(),
            error: Some(motivo),
        }),
    }
}

/// Guarda la selección del historial (base 0).
pub fn historial_seleccionar(
    estado: &EstadoNucleo,
    desde: crate::api::SeleccionHistorial,
    hasta: crate::api::SeleccionHistorial,
) -> Result<(), ErrorNucleo> {
    let mut activo = estado
        .historial_activo
        .lock()
        .map_err(|_| ErrorNucleo::General {
            detalle: "el modo historial no está disponible".to_string(),
        })?;
    let Some(activo) = activo.as_mut() else {
        return Err(ErrorNucleo::EstadoInvalido {
            detalle: "abre primero el historial".to_string(),
        });
    };
    activo.seleccion = Some((
        (desde.linea as usize, desde.columna as usize),
        (hasta.linea as usize, hasta.columna as usize),
    ));
    Ok(())
}

/// Copia la selección del historial. Más de 1 MiB no se copia: se propone
/// guardar.
pub fn historial_copiar(estado: &EstadoNucleo) -> Result<crate::api::CopiaHistorial, ErrorNucleo> {
    let activo = estado
        .historial_activo
        .lock()
        .map_err(|_| ErrorNucleo::General {
            detalle: "el modo historial no está disponible".to_string(),
        })?;
    let Some(activo) = activo.as_ref() else {
        return Err(ErrorNucleo::EstadoInvalido {
            detalle: "abre primero el historial".to_string(),
        });
    };
    let Some((desde, hasta)) = activo.seleccion else {
        return Ok(crate::api::CopiaHistorial {
            texto: None,
            bytes: 0,
            demasiado: false,
        });
    };
    let texto = historial::texto_seleccion(&activo.lineas, desde, hasta, false);
    let bytes = texto.len() as u64;
    if bytes > 1024 * 1024 {
        return Ok(crate::api::CopiaHistorial {
            texto: None,
            bytes,
            demasiado: true,
        });
    }
    Ok(crate::api::CopiaHistorial {
        texto: Some(texto),
        bytes,
        demasiado: false,
    })
}

/// Guarda la captura del historial en el descriptor que da Android (nunca
/// sobrescribe: el selector crea el documento). Anota `historial_guardado` en
/// REGISTRO sin el contenido.
pub fn historial_guardar(estado: &EstadoNucleo, destino: u64) -> Result<u64, ErrorNucleo> {
    let activo = estado
        .historial_activo
        .lock()
        .map_err(|_| ErrorNucleo::General {
            detalle: "el modo historial no está disponible".to_string(),
        })?;
    let Some(activo) = activo.as_ref() else {
        return Err(ErrorNucleo::EstadoInvalido {
            detalle: "abre primero el historial".to_string(),
        });
    };
    let texto = historial::texto_plano(&activo.lineas);
    let bytes = texto.len() as u64;
    let fd = i32::try_from(destino).map_err(|_| ErrorNucleo::EstadoInvalido {
        detalle: "descriptor de fichero no válido".to_string(),
    })?;
    use std::io::Write as _;
    use std::os::unix::io::FromRawFd as _;
    let mut fichero = std::mem::ManuallyDrop::new(unsafe { std::fs::File::from_raw_fd(fd) });
    fichero
        .write_all(texto.as_bytes())
        .and_then(|()| fichero.flush())
        .map_err(|error| ErrorNucleo::General {
            detalle: format!("no se pudo guardar el historial: {error}"),
        })?;
    let sesion = activo.sesion;
    let lineas = activo.lineas.len();
    let host_uuid = sesion_de(estado, sesion)
        .map(|sesion| sesion.host_uuid.clone())
        .unwrap_or_default();
    let _ = estado.escritor.con_almacen(move |almacen| {
        let conexion = almacen.conexion();
        let host_id: Option<i64> = conexion
            .query_row(
                "SELECT id FROM HOSTS WHERE uuid = ?1",
                [&host_uuid],
                |fila| fila.get(0),
            )
            .ok();
        let _ = registro::anotar(
            conexion,
            registro::HISTORIAL_GUARDADO,
            host_id,
            None,
            &format!("historial guardado · {lineas} líneas · {bytes} bytes"),
            ResultadoRegistro::Ok,
        );
    });
    Ok(bytes)
}

/// Enlaces http/https visibles en la captura de una pestaña (Fase 25).
pub fn enlaces_visibles(estado: &EstadoNucleo, id: u64) -> Result<Vec<EnlaceMovil>, ErrorNucleo> {
    let sesion = sesion_de(estado, id)?;
    let mut pantalla = sesion.pantalla.lock().map_err(|_| ErrorNucleo::General {
        detalle: "la pantalla de la sesión no está disponible".to_string(),
    })?;
    let desplazamiento = pantalla.screen().scrollback();
    let captura = historial::capturar(&mut pantalla);
    // Consultar enlaces no debe mover la vista del terminal.
    pantalla.desplazar_historial(desplazamiento);
    // Une las líneas envueltas en líneas lógicas y busca en ellas; la fila
    // devuelta es la primera de la línea lógica.
    let mut logicas: Vec<(usize, String)> = Vec::new();
    let mut indice = 0;
    while indice < captura.lineas.len() {
        let inicio = indice;
        let mut texto = String::new();
        loop {
            texto.push_str(&captura.lineas[indice].texto());
            let envuelta = captura.lineas[indice].envuelta;
            indice += 1;
            if !envuelta || indice >= captura.lineas.len() {
                break;
            }
        }
        logicas.push((inicio, texto));
    }
    let filas_pantalla = usize::from(pantalla.screen().size().0);
    let inicio_pantalla = captura.lineas.len().saturating_sub(filas_pantalla);
    Ok(enlaces::enlaces(&logicas)
        .into_iter()
        .map(|enlace| EnlaceMovil {
            linea: enlace.linea as u32,
            linea_visible: enlace
                .linea
                .checked_sub(inicio_pantalla)
                .and_then(|fila| u32::try_from(fila).ok()),
            columna: enlace.columna as u32,
            url: enlace.url,
        })
        .collect())
}

/// Permite al host copiar al portapapeles (OSC 52) y entrega la copia
/// pendiente si sigue dentro de los 60 s.
pub fn permitir_portapapeles(estado: &EstadoNucleo, host_uuid: &str) -> Result<(), ErrorNucleo> {
    let uuid = host_uuid.to_string();
    con_almacen(estado, move |almacen| {
        let Some(host) = movil_bd::host_por_uuid(almacen.conexion(), &uuid)? else {
            return Ok::<_, anyhow::Error>(false);
        };
        hosts_bd::fijar_portapapeles_remoto(almacen.conexion(), host.id, true)?;
        Ok(true)
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("guardando el permiso del portapapeles: {error:#}"),
    })?;
    let pendiente = estado
        .copias_pendientes
        .lock()
        .ok()
        .and_then(|mut pendientes| pendientes.remove(host_uuid));
    if let Some(pendiente) = pendiente {
        if pendiente.instante.elapsed() <= Duration::from_secs(60) {
            let bytes = pendiente.texto.len() as u64;
            estado.retrollamadas.oyente.copia_remota(CopiaRemotaMovil {
                sesion: pendiente.sesion,
                host_uuid: host_uuid.to_string(),
                host_nombre: pendiente.host_nombre,
                texto: pendiente.texto,
                bytes,
                permitida: true,
                demasiado: false,
            });
        }
    }
    Ok(())
}

/// ¿Tiene el host permiso para copiar al portapapeles?
pub fn portapapeles_permitido(estado: &EstadoNucleo, host_uuid: &str) -> Result<bool, ErrorNucleo> {
    let uuid = host_uuid.to_string();
    con_almacen(estado, move |almacen| {
        Ok::<_, anyhow::Error>(
            movil_bd::host_por_uuid(almacen.conexion(), &uuid)?
                .map(|host| host.portapapeles_remoto)
                .unwrap_or(false),
        )
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("leyendo el permiso del portapapeles: {error:#}"),
    })
}

/// Despierta las reconexiones en espera (vuelve la red o la app al frente).
pub fn reanudar_reconexiones(estado: &EstadoNucleo) {
    if let Ok(sesiones) = estado.sesiones.lock() {
        for sesion in sesiones.values() {
            if sesion.estado() == EstadoSesion::Reconectando {
                sesion.despertar_reconexion();
            }
        }
    }
}

/// Abre un túnel temporal de un enlace a `127.0.0.1:<puerto>` del host de la
/// pestaña, en un puerto libre de `127.0.0.1` del móvil. Devuelve el puerto
/// local. Si el host rechaza el puerto, no queda nada abierto.
pub async fn abrir_tunel_temporal(
    estado: &Arc<EstadoNucleo>,
    sesion_id: u64,
    puerto: u16,
) -> Result<u16, ErrorNucleo> {
    if puerto == 0 {
        return Err(ErrorNucleo::EstadoInvalido {
            detalle: "puerto no válido".to_string(),
        });
    }
    let sesion = sesion_de(estado, sesion_id)?;
    if sesion.estado() != EstadoSesion::Abierta {
        return Err(ErrorNucleo::EstadoInvalido {
            detalle: "la pestaña no está abierta".to_string(),
        });
    }
    let host_uuid = sesion.host_uuid.clone();
    let host_nombre = sesion.host_nombre.clone();
    let uso = conexiones::conexion_para_host(estado, &host_uuid, Politica::Interactiva)
        .await
        .map_err(|error| ErrorNucleo::General {
            detalle: error.to_string(),
        })?;
    // Comprueba que el host acepta el puerto antes de escuchar en el móvil.
    let preflight = tokio::time::timeout(
        Duration::from_secs(10),
        uso.handle.channel_open_direct_tcpip(
            "127.0.0.1".to_string(),
            u32::from(puerto),
            "127.0.0.1".to_string(),
            0,
        ),
    )
    .await;
    match preflight {
        Ok(Ok(canal)) => {
            let _ = tokio::time::timeout(Duration::from_secs(2), canal.close()).await;
        }
        Ok(Err(_)) => {
            return Err(ErrorNucleo::EstadoInvalido {
                detalle: format!("{host_nombre} no deja abrir el puerto {puerto}"),
            });
        }
        Err(_) => {
            return Err(ErrorNucleo::General {
                detalle: "se agotó el plazo abriendo el túnel temporal".to_string(),
            });
        }
    }
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|error| ErrorNucleo::General {
            detalle: format!("no se pudo escuchar en 127.0.0.1: {error}"),
        })?;
    let puerto_local = listener
        .local_addr()
        .map_err(|error| ErrorNucleo::General {
            detalle: format!("no se pudo leer el puerto local: {error}"),
        })?
        .port();
    let (cancelacion, aviso) = tokio::sync::watch::channel(false);
    let contadores = Arc::new(Contadores::default());
    let parada = servir_local(
        listener,
        uso.handle.clone(),
        format!("127.0.0.1:{puerto}"),
        contadores.clone(),
        aviso,
    );
    let uuid = format!("temporal-{}", estado.siguiente_id());
    let activo = Arc::new(TunelActivo {
        uuid: uuid.clone(),
        host_uuid: host_uuid.clone(),
        host_nombre: host_nombre.clone(),
        nombre: format!("temporal · :{puerto_local} → {host_nombre}:{puerto}"),
        tipo: TipoTunel::Local,
        escucha: escucha_movil(TipoTunel::Local, &format!("127.0.0.1:{puerto_local}"))
            .unwrap_or_else(|_| EscuchaMovil {
                direccion: "127.0.0.1".to_string(),
                puerto: puerto_local,
                aviso: false,
            }),
        escucha_efectiva: std::sync::Mutex::new(format!("127.0.0.1:{puerto_local}")),
        destino: Some(format!("127.0.0.1:{puerto}")),
        automatico: false,
        estado: std::sync::Mutex::new(EstadoTunelVivo::Activo),
        contadores,
        parada: std::sync::Mutex::new(Some(parada)),
        cancelacion,
        reenvio: std::sync::Mutex::new(None),
        puerto_efectivo: std::sync::Mutex::new(Some(puerto_local)),
        id_numerico: estado.siguiente_id() as i64,
        uso: std::sync::Mutex::new(Some(uso)),
        temporal: true,
        sesion: Some(sesion_id),
    });
    if let Ok(mut tuneles) = estado.tuneles.lock() {
        tuneles.insert(uuid, activo);
    }
    emitir_tuneles(estado);
    Ok(puerto_local)
}

/// Cierra los túneles temporales de una pestaña (al cerrarla).
pub(crate) async fn cerrar_tuneles_temporales_de_sesion(
    estado: &Arc<EstadoNucleo>,
    sesion_id: u64,
) {
    let uuids: Vec<String> = estado
        .tuneles
        .lock()
        .ok()
        .map(|tuneles| {
            tuneles
                .values()
                .filter(|tunel| tunel.temporal && tunel.sesion == Some(sesion_id))
                .map(|tunel| tunel.uuid.clone())
                .collect()
        })
        .unwrap_or_default();
    for uuid in uuids {
        let _ = parar_tunel(estado, &uuid).await;
    }
}

// ---------------------------------------------------------------- túneles

fn mapear_tipo_tunel(tipo: TipoTunel) -> crate::api::TipoTunel {
    match tipo {
        TipoTunel::Local => crate::api::TipoTunel::Local,
        TipoTunel::Remoto => crate::api::TipoTunel::Remoto,
        TipoTunel::Dinamico => crate::api::TipoTunel::Dinamico,
    }
}

/// Túneles del inventario con su estado vivo, de un host o todos.
pub fn tuneles(
    estado: &EstadoNucleo,
    host_uuid: Option<&str>,
) -> Result<Vec<TunelVivo>, ErrorNucleo> {
    let (tuneles, uuids_hosts, tipos_hosts, uuids_tuneles) = con_almacen(estado, |almacen| {
        let conexion = almacen.conexion();
        let tuneles = almacen.listar_tuneles()?;
        let uuids = movil_bd::uuid_por_id(conexion, magi_nucleo::almacen::versiones::Tabla::Hosts)?;
        let uuids_tuneles =
            movil_bd::uuid_por_id(conexion, magi_nucleo::almacen::versiones::Tabla::Tuneles)?;
        // Un túnel solo cuelga de un host SSH; el resto (un escritorio) no
        // debe salir en la vista ni poder activarse desde el móvil.
        let tipos = hosts_bd::listar(conexion)?
            .into_iter()
            .map(|host| (host.id, host.tipo))
            .collect::<HashMap<_, _>>();
        Ok::<_, anyhow::Error>((tuneles, uuids, tipos, uuids_tuneles))
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("leyendo los túneles: {error:#}"),
    })?;
    let vivos = estado
        .tuneles
        .lock()
        .map(|tuneles| tuneles.clone())
        .unwrap_or_default();
    let mut lista = Vec::new();
    for tunel in tuneles {
        if !tipos_hosts
            .get(&tunel.host_id)
            .is_some_and(|tipo| tipo.es_ssh())
        {
            continue;
        }
        let uuid_host = uuids_hosts.get(&tunel.host_id).cloned().unwrap_or_default();
        if let Some(filtro) = host_uuid {
            if uuid_host != filtro {
                continue;
            }
        }
        let uuid = uuids_tuneles.get(&tunel.id).cloned().unwrap_or_default();
        if crate::inventario::esta_pendiente(estado, "tunel", &uuid) {
            continue;
        }
        let vivo = vivos.get(&uuid).cloned();
        let escucha = escucha_movil(tunel.tipo, &tunel.escucha);
        let (
            estado_tunel,
            error,
            conexiones,
            aceptadas,
            ultimo_error,
            ultimo_error_en,
            subidos,
            bajados,
            puerto_efectivo,
        ) = match vivo.as_ref() {
            Some(activo) => {
                let (conexiones, aceptadas, subidos, bajados) = activo.contadores.instantanea();
                let (ultimo_error, ultimo_error_en) = activo.contadores.error_con_fecha();
                let estado_vivo = activo.estado();
                let estado_tunel = match &estado_vivo {
                    EstadoTunelVivo::Inactivo => EstadoTunel::Inactivo,
                    EstadoTunelVivo::Activando => EstadoTunel::Activando,
                    EstadoTunelVivo::Activo => EstadoTunel::Activo,
                    EstadoTunelVivo::Caido(_) => EstadoTunel::Caido,
                };
                let motivo = match estado_vivo {
                    EstadoTunelVivo::Caido(motivo) => Some(motivo),
                    _ => None,
                };
                let puerto = activo
                    .puerto_efectivo
                    .lock()
                    .map(|puerto| *puerto)
                    .unwrap_or(None);
                (
                    estado_tunel,
                    motivo,
                    conexiones,
                    aceptadas.min(u64::from(u32::MAX)) as u32,
                    ultimo_error,
                    ultimo_error_en,
                    subidos,
                    bajados,
                    puerto.map(u32::from),
                )
            }
            None => (EstadoTunel::Inactivo, None, 0, 0, None, None, 0, 0, None),
        };
        // Con el túnel vivo se enseña la escucha de verdad (puede ser un
        // puerto libre); si no, la del inventario normalizada para el móvil.
        let (escucha_texto, aviso) = match vivo.as_ref() {
            Some(activo) => {
                let texto = activo
                    .escucha_efectiva
                    .lock()
                    .map(|texto| texto.clone())
                    .unwrap_or_else(|_| tunel.escucha.clone());
                (texto, escucha.as_ref().map(|e| e.aviso).unwrap_or(false))
            }
            None => match (&escucha, tunel.tipo) {
                (Ok(_escucha), TipoTunel::Remoto) => (tunel.escucha.clone(), false),
                (Ok(escucha), _) => (escucha.texto(), escucha.aviso),
                (Err(_), _) => (tunel.escucha.clone(), false),
            },
        };
        lista.push(TunelVivo {
            uuid,
            host_uuid: uuid_host,
            host_nombre: tunel.host_nombre,
            nombre: tunel.nombre,
            tipo: mapear_tipo_tunel(tunel.tipo),
            escucha: escucha_texto,
            escucha_aviso: aviso,
            destino: tunel.destino.unwrap_or_default(),
            automatico: tunel.automatico,
            estado: estado_tunel,
            error,
            conexiones,
            aceptadas,
            ultimo_error,
            ultimo_error_en,
            bytes_subida: subidos,
            bytes_bajada: bajados,
            puerto_efectivo,
            temporal: false,
        });
    }
    // Túneles temporales de enlaces (Fase 25): no están en el inventario,
    // salen marcados como temporales y se cierran con su pestaña o a mano.
    for activo in vivos.values().filter(|tunel| tunel.temporal) {
        if let Some(filtro) = host_uuid {
            if activo.host_uuid != filtro {
                continue;
            }
        }
        let (conexiones, aceptadas, subidos, bajados) = activo.contadores.instantanea();
        let (ultimo_error, ultimo_error_en) = activo.contadores.error_con_fecha();
        let estado_tunel = match activo.estado() {
            EstadoTunelVivo::Inactivo => EstadoTunel::Inactivo,
            EstadoTunelVivo::Activando => EstadoTunel::Activando,
            EstadoTunelVivo::Activo => EstadoTunel::Activo,
            EstadoTunelVivo::Caido(_) => EstadoTunel::Caido,
        };
        let error = match activo.estado() {
            EstadoTunelVivo::Caido(motivo) => Some(motivo),
            _ => None,
        };
        let puerto = activo
            .puerto_efectivo
            .lock()
            .map(|puerto| *puerto)
            .unwrap_or(None);
        lista.push(TunelVivo {
            uuid: activo.uuid.clone(),
            host_uuid: activo.host_uuid.clone(),
            host_nombre: activo.host_nombre.clone(),
            nombre: activo.nombre.clone(),
            tipo: mapear_tipo_tunel(activo.tipo),
            escucha: activo
                .escucha_efectiva
                .lock()
                .map(|texto| texto.clone())
                .unwrap_or_else(|_| activo.escucha.texto()),
            escucha_aviso: false,
            destino: activo.destino.clone().unwrap_or_default(),
            automatico: false,
            estado: estado_tunel,
            error,
            conexiones,
            aceptadas: aceptadas.min(u64::from(u32::MAX)) as u32,
            ultimo_error,
            ultimo_error_en,
            bytes_subida: subidos,
            bytes_bajada: bajados,
            puerto_efectivo: puerto.map(u32::from),
            temporal: true,
        });
    }
    Ok(lista)
}

/// Marca caídos los túneles activos de un host cuya conexión se ha perdido y
/// suelta el uso que cada uno tenía tomado (F14, D277).
pub(crate) fn marcar_tuneles_caidos(estado: &EstadoNucleo, host_uuid: &str, motivo: &str) {
    if let Ok(activos) = estado.tuneles.lock() {
        for tunel in activos.values() {
            if tunel.host_uuid != host_uuid {
                continue;
            }
            if !matches!(
                tunel.estado(),
                EstadoTunelVivo::Activo | EstadoTunelVivo::Activando
            ) {
                continue;
            }
            tunel.fijar_estado(EstadoTunelVivo::Caido(motivo.to_string()));
            if let Ok(mut parada) = tunel.parada.lock() {
                if let Some(parada) = parada.take() {
                    let _ = parada.send(());
                }
            }
            if let Ok(mut uso) = tunel.uso.lock() {
                uso.take();
            }
        }
    }
    emitir_tuneles(estado);
}

pub fn emitir_tuneles(estado: &EstadoNucleo) {
    if let Ok(lista) = tuneles(estado, None) {
        estado.retrollamadas.oyente.tuneles(lista);
    }
}

/// Activa un túnel; con puerto_libre lo abre en un puerto que asigna el sistema.
pub async fn activar_tunel(
    estado: &Arc<EstadoNucleo>,
    uuid: &str,
    puerto_libre: bool,
) -> Result<(), ErrorNucleo> {
    let (tunel, host, uuid_host) = con_almacen(estado, {
        let uuid = uuid.to_string();
        move |almacen| {
            let conexion = almacen.conexion();
            let tunel = movil_bd::tunel_por_uuid(conexion, &uuid)?;
            let mut uuid_host = String::new();
            let host = match &tunel {
                Some(tunel) => {
                    let uuids = movil_bd::uuid_por_id(
                        conexion,
                        magi_nucleo::almacen::versiones::Tabla::Hosts,
                    )?;
                    uuid_host = uuids.get(&tunel.host_id).cloned().unwrap_or_default();
                    movil_bd::host_por_uuid(conexion, &uuid_host)?
                }
                None => None,
            };
            Ok::<_, anyhow::Error>((tunel, host, uuid_host))
        }
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("leyendo el túnel: {error:#}"),
    })?;
    let Some(tunel) = tunel else {
        return Err(ErrorNucleo::NoEncontrado {
            detalle: format!("el túnel {uuid}"),
        });
    };
    let Some(host) = host else {
        return Err(ErrorNucleo::NoEncontrado {
            detalle: "el host del túnel".to_string(),
        });
    };
    let escucha =
        escucha_movil(tunel.tipo, &tunel.escucha).map_err(|detalle| ErrorNucleo::General {
            detalle: format!("la escucha del túnel no es válida: {detalle}"),
        })?;
    let puerto = if puerto_libre {
        0
    } else {
        if tunel.tipo != TipoTunel::Remoto {
            validar_puerto_movil(escucha.puerto)
                .map_err(|detalle| ErrorNucleo::General { detalle })?;
        }
        escucha.puerto
    };
    let (cancelacion, receptor_cancelacion) = watch::channel(false);
    let host_uuid = uuid_host;
    let activo = Arc::new(TunelActivo {
        uuid: uuid.to_string(),
        host_uuid,
        host_nombre: host.nombre.clone(),
        nombre: tunel.nombre.clone(),
        tipo: tunel.tipo,
        escucha: escucha.clone(),
        escucha_efectiva: std::sync::Mutex::new(escucha.texto()),
        destino: tunel.destino.clone(),
        automatico: tunel.automatico,
        estado: std::sync::Mutex::new(EstadoTunelVivo::Activando),
        contadores: Arc::new(Contadores::default()),
        parada: std::sync::Mutex::new(None),
        cancelacion,
        reenvio: std::sync::Mutex::new(None),
        puerto_efectivo: std::sync::Mutex::new(None),
        id_numerico: estado.siguiente_id() as i64,
        uso: std::sync::Mutex::new(None),
        temporal: false,
        sesion: None,
    });
    {
        let mut activos = estado.tuneles.lock().map_err(|_| ErrorNucleo::General {
            detalle: "estado de túneles envenenado".to_string(),
        })?;
        if let Some(existente) = activos.get(uuid) {
            if matches!(
                existente.estado(),
                EstadoTunelVivo::Activo | EstadoTunelVivo::Activando
            ) {
                return Ok(());
            }
        }
        activos.insert(uuid.to_string(), activo.clone());
    }
    emitir_tuneles(estado);
    let resultado = levantar_tunel(
        estado,
        &activo,
        &host,
        &tunel,
        puerto,
        puerto_libre,
        receptor_cancelacion,
    )
    .await;
    match resultado {
        Ok(uso) => {
            // M3: si se pidió parar mientras el túnel se levantaba, se deshace
            // lo levantado (listener y reenvío) en vez de dejarlo huérfano.
            if *activo.cancelacion.borrow() {
                if let Ok(mut parada) = activo.parada.lock() {
                    if let Some(parada) = parada.take() {
                        let _ = parada.send(());
                    }
                }
                if let Some((direccion, puerto_reenvio)) = activo
                    .reenvio
                    .lock()
                    .ok()
                    .and_then(|reenvio| reenvio.clone())
                {
                    let _ = uso
                        .handle
                        .cancel_tcpip_forward(direccion, puerto_reenvio)
                        .await;
                }
                if let Ok(mut activos) = estado.tuneles.lock() {
                    if activos
                        .get(uuid)
                        .map(|existente| Arc::ptr_eq(existente, &activo))
                        .unwrap_or(false)
                    {
                        activos.remove(uuid);
                    }
                }
                drop(uso);
                emitir_tuneles(estado);
                return Ok(());
            }
            activo.fijar_estado(EstadoTunelVivo::Activo);
            if let Ok(mut guardado) = activo.uso.lock() {
                *guardado = Some(uso);
            }
            let detalle = format!(
                "{} · {} · {} → {}",
                tunel.nombre,
                tunel.tipo.etiqueta(),
                activo
                    .escucha_efectiva
                    .lock()
                    .map(|escucha| escucha.clone())
                    .unwrap_or_default(),
                tunel.destino.as_deref().unwrap_or("(socks5)")
            );
            let host_id = host.id;
            let _ = estado.escritor.con_almacen(move |almacen| {
                registro::anotar(
                    almacen.conexion(),
                    registro::TUNEL_ABIERTO,
                    Some(host_id),
                    None,
                    &detalle,
                    ResultadoRegistro::Ok,
                )
            });
            emitir_tuneles(estado);
            Ok(())
        }
        Err(motivo) => {
            // Si el usuario paró mientras se levantaba, no es un fallo: la
            // parada ya quitó el túnel del mapa y no hay nada que marcar.
            if *activo.cancelacion.borrow() {
                if let Ok(mut activos) = estado.tuneles.lock() {
                    if activos
                        .get(uuid)
                        .map(|existente| Arc::ptr_eq(existente, &activo))
                        .unwrap_or(false)
                    {
                        activos.remove(uuid);
                    }
                }
                emitir_tuneles(estado);
                return Ok(());
            }
            activo.fijar_estado(EstadoTunelVivo::Caido(motivo.clone()));
            let detalle = format!("{}: {motivo}", tunel.nombre);
            let host_id = host.id;
            let _ = estado.escritor.con_almacen(move |almacen| {
                registro::anotar(
                    almacen.conexion(),
                    registro::TUNEL_FALLIDO,
                    Some(host_id),
                    None,
                    &detalle,
                    ResultadoRegistro::Error,
                )
            });
            emitir_tuneles(estado);
            Err(ErrorNucleo::General { detalle: motivo })
        }
    }
}

async fn levantar_tunel(
    estado: &Arc<EstadoNucleo>,
    activo: &Arc<TunelActivo>,
    host: &Host,
    tunel: &magi_nucleo::modelo::Tunel,
    puerto: u16,
    puerto_libre: bool,
    cancelacion: watch::Receiver<bool>,
) -> Result<UsoConexion, String> {
    let uso = match conexiones::conexion_para_host(estado, &activo.host_uuid, Politica::Interactiva)
        .await
    {
        Ok(uso) => uso,
        Err(error) => return Err(error.to_string()),
    };
    match tunel.tipo {
        TipoTunel::Local | TipoTunel::Dinamico => {
            let (listener, efectiva) =
                abrir_escucha_movil(&activo.escucha.direccion, puerto).await?;
            if let Ok(mut escucha) = activo.escucha_efectiva.lock() {
                *escucha = efectiva.clone();
            }
            if puerto_libre {
                if let Ok((_, puerto)) = partir_escucha(&efectiva) {
                    if let Ok(mut guardado) = activo.puerto_efectivo.lock() {
                        *guardado = Some(puerto);
                    }
                }
            }
            let parada = if tunel.tipo == TipoTunel::Dinamico {
                servir_socks(
                    listener,
                    uso.handle.clone(),
                    activo.contadores.clone(),
                    cancelacion,
                )
            } else {
                let destino = tunel.destino.clone().unwrap_or_default();
                servir_local(
                    listener,
                    uso.handle.clone(),
                    destino,
                    activo.contadores.clone(),
                    cancelacion,
                )
            };
            if let Ok(mut guardado) = activo.parada.lock() {
                *guardado = Some(parada);
            }
            Ok(uso)
        }
        TipoTunel::Remoto => {
            let (direccion, puerto_pedido) = partir_escucha(&tunel.escucha)?;
            let respuesta = tokio::time::timeout(
                PLAZO,
                uso.handle
                    .tcpip_forward(direccion.clone(), u32::from(puerto_pedido)),
            )
            .await
            .map_err(|_| "se agotó el plazo pidiendo el reenvío".to_string())?
            .map_err(|error| match error {
                russh::Error::RequestDenied => {
                    format!("el host rechazó el reenvío de {}", tunel.escucha)
                }
                otro => format!("no se pudo pedir el reenvío: {otro}"),
            })?;
            let efectivo = if puerto_pedido == 0 {
                respuesta
            } else {
                u32::from(puerto_pedido)
            };
            let efectiva = magi_nucleo::modelo::juntar_direccion_puerto(
                &direccion,
                efectivo.min(u32::from(u16::MAX)) as u16,
            );
            if let Ok(mut guardado) = activo.escucha_efectiva.lock() {
                *guardado = efectiva.clone();
            }
            if puerto_libre {
                if let Ok((_, puerto)) = partir_escucha(&efectiva) {
                    if let Ok(mut guardado) = activo.puerto_efectivo.lock() {
                        *guardado = Some(puerto);
                    }
                }
            }
            let reenvio = Arc::new(Reenvio {
                tunel_id: activo.id_numerico,
                destino: tunel.destino.clone().unwrap_or_default(),
                contadores: activo.contadores.clone(),
                cancelacion,
            });
            uso.reenvios
                .registrar(host.id, &direccion, efectivo, reenvio);
            if let Ok(mut guardado) = activo.reenvio.lock() {
                *guardado = Some((direccion, efectivo));
            }
            Ok(uso)
        }
    }
}

/// Para un túnel activo y libera sus recursos.
pub async fn parar_tunel(estado: &Arc<EstadoNucleo>, uuid: &str) -> Result<(), ErrorNucleo> {
    let activo = {
        let mut activos = estado.tuneles.lock().map_err(|_| ErrorNucleo::General {
            detalle: "estado de túneles envenenado".to_string(),
        })?;
        activos.remove(uuid)
    };
    let Some(activo) = activo else {
        return Ok(());
    };
    if let Ok(mut parada) = activo.parada.lock() {
        if let Some(parada) = parada.take() {
            let _ = parada.send(());
        }
    }
    let _ = activo.cancelacion.send(true);
    // El uso del túnel se suelta al terminar (RAII), después de deshacer el
    // reenvío: así el cierre por gracia no se lleva la conexión por delante.
    let uso = activo.uso.lock().ok().and_then(|mut uso| uso.take());
    let reenvio = activo
        .reenvio
        .lock()
        .ok()
        .and_then(|reenvio| reenvio.clone());
    if let Some((direccion, puerto)) = reenvio {
        let host_id = con_almacen(estado, {
            let uuid = activo.host_uuid.clone();
            move |almacen| {
                movil_bd::host_por_uuid(almacen.conexion(), &uuid)
                    .ok()
                    .flatten()
                    .map(|host| host.id)
            }
        })
        .ok()
        .flatten();
        let conexion = uso
            .as_ref()
            .map(|uso| uso.conexion().clone())
            .or_else(|| estado.conexiones.viva(&activo.host_uuid));
        if let Some(conexion) = conexion {
            let _ = conexion
                .handle
                .cancel_tcpip_forward(direccion.clone(), puerto)
                .await;
            if let Some(host_id) = host_id {
                conexion.reenvios.quitar(host_id, &direccion, puerto);
            }
        }
    }
    let (conexiones, _aceptadas, subidos, bajados) = activo.contadores.instantanea();
    let detalle = format!(
        "{} · {conexiones} conexiones · ↑{subidos} B ↓{bajados} B",
        activo.nombre
    );
    let _ = estado.escritor.con_almacen(move |almacen| {
        registro::anotar(
            almacen.conexion(),
            registro::TUNEL_CERRADO,
            None,
            None,
            &detalle,
            ResultadoRegistro::Ok,
        )
    });
    drop(uso);
    emitir_tuneles(estado);
    Ok(())
}

/// Relanza un túnel caído.
pub async fn relanzar_tunel(estado: &Arc<EstadoNucleo>, uuid: &str) -> Result<(), ErrorNucleo> {
    parar_tunel(estado, uuid).await?;
    activar_tunel(estado, uuid, false).await
}

/// Activa o para los túneles automáticos del host según sus sesiones.
pub fn actualizar_automaticos(estado: &Arc<EstadoNucleo>, host_uuid: &str) {
    let (abiertas, _, _) = estado.recuento_sesiones(host_uuid);
    let tuneles = match con_almacen(estado, {
        let host_uuid = host_uuid.to_string();
        move |almacen| {
            let conexion = almacen.conexion();
            let todos = almacen.listar_tuneles()?;
            let uuids =
                movil_bd::uuid_por_id(conexion, magi_nucleo::almacen::versiones::Tabla::Hosts)?;
            Ok::<_, anyhow::Error>(
                todos
                    .into_iter()
                    .filter(|tunel| {
                        uuids.get(&tunel.host_id).map(String::as_str) == Some(host_uuid.as_str())
                    })
                    .collect::<Vec<_>>(),
            )
        }
    }) {
        Ok(Ok(tuneles)) => tuneles,
        _ => return,
    };
    for tunel in tuneles {
        if !tunel.automatico {
            continue;
        }
        let uuid = match con_almacen(estado, {
            let id = tunel.id;
            move |almacen| {
                movil_bd::uuid_por_id(
                    almacen.conexion(),
                    magi_nucleo::almacen::versiones::Tabla::Tuneles,
                )
                .ok()
                .and_then(|mapa| mapa.get(&id).cloned())
            }
        }) {
            Ok(Some(uuid)) => uuid,
            _ => continue,
        };
        let vivo = estado
            .tuneles
            .lock()
            .ok()
            .and_then(|tuneles| tuneles.get(&uuid).cloned());
        if abiertas > 0 {
            let ya_activo = matches!(
                vivo.as_ref().map(|activo| activo.estado()),
                Some(EstadoTunelVivo::Activo) | Some(EstadoTunelVivo::Activando)
            );
            if !ya_activo {
                let estado_tarea = estado.clone();
                let manejador = estado.runtime.handle().clone();
                manejador.spawn(async move {
                    let _ = activar_tunel(&estado_tarea, &uuid, false).await;
                });
            }
        } else if vivo.is_some() {
            let estado_tarea = estado.clone();
            let manejador = estado.runtime.handle().clone();
            manejador.spawn(async move {
                let _ = parar_tunel(&estado_tarea, &uuid).await;
            });
        }
    }
}

// ------------------------------------------------------- instalar mi clave

fn clave_publica_de_fila(
    clave: &magi_nucleo::almacen::claves_movil::ClaveMovil,
) -> crate::api::ClavePublicaMovil {
    crate::api::ClavePublicaMovil {
        linea_openssh: clave.publica.clone(),
        huella_sha256: clave.huella.clone(),
    }
}

async fn instalar_clave_con(
    estado: &Arc<EstadoNucleo>,
    host_uuid: &str,
    clave_elegida: Option<&magi_nucleo::almacen::claves_movil::ClaveMovil>,
) -> Result<(ResultadoInstalacionClave, String, String, String), ErrorNucleo> {
    let (host, otros) = con_almacen(estado, {
        let host_uuid = host_uuid.to_string();
        move |almacen| {
            let conexion = almacen.conexion();
            Ok::<_, anyhow::Error>((
                movil_bd::host_por_uuid(conexion, &host_uuid)?,
                hosts_bd::listar(conexion)?,
            ))
        }
    })
    .map_err(|error| ErrorNucleo::General {
        detalle: error.to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("leyendo el host: {error:#}"),
    })?;
    let Some(host) = host else {
        return Err(ErrorNucleo::NoEncontrado {
            detalle: format!("el host {host_uuid}"),
        });
    };
    if !host.tipo.es_ssh() {
        return Err(ErrorNucleo::EstadoInvalido {
            detalle: format!(
                "«{}» es un escritorio {}: la clave del móvil solo se instala en hosts SSH",
                host.nombre,
                host.tipo.etiqueta()
            ),
        });
    }
    let clave = match clave_elegida {
        Some(clave) => clave.clone(),
        None => crate::claves::clave_de_host_efectiva(estado, host_uuid)?
            .map(|(clave, _)| clave)
            .ok_or_else(|| ErrorNucleo::Firmante {
                detalle: "no hay ninguna clave del móvil válida para instalar".to_string(),
            })?,
    };
    if clave.esta_invalidada() {
        return Err(ErrorNucleo::Firmante {
            detalle: format!("la clave «{}» está invalidada por Android", clave.nombre),
        });
    }
    let publica = clave_publica_de_fila(&clave);
    let clave_nucleo = crate::claves::clave_para_autenticar(estado, &clave);
    let linea = publica.linea_openssh.clone();
    magi_nucleo::instalar_clave::validar_linea_publica(&linea)
        .map_err(|detalle| ErrorNucleo::Firmante { detalle })?;
    let comando = magi_nucleo::instalar_clave::comando_instalar_clave(&linea)
        .map_err(|detalle| ErrorNucleo::General { detalle })?;
    let mapa: HashMap<i64, Host> = otros.into_iter().map(|host| (host.id, host)).collect();
    let cadena: Vec<Host> = construir_cadena(&host, &mapa)
        .map_err(|error| ErrorNucleo::General {
            detalle: error.to_string(),
        })?
        .into_iter()
        .map(|mut salto| {
            salto.identidad_ref = magi_nucleo::modelo::IdentidadRef::ContrasenaLlavero;
            salto
        })
        .collect();
    let transporte =
        conexiones::conectar_efimera(estado, &cadena, &host, Politica::Interactiva, None).await?;
    let mut canal = tokio::time::timeout(
        Duration::from_secs(10),
        transporte.handle.channel_open_session(),
    )
    .await
    .map_err(|_| ErrorNucleo::General {
        detalle: "se agotó el plazo abriendo el canal (10 s)".to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("no se pudo abrir el canal: {error}"),
    })?;
    tokio::time::timeout(
        Duration::from_secs(10),
        canal.exec(true, comando.into_bytes()),
    )
    .await
    .map_err(|_| ErrorNucleo::General {
        detalle: "se agotó el plazo lanzando el script (10 s)".to_string(),
    })?
    .map_err(|error| ErrorNucleo::General {
        detalle: format!("no se pudo ejecutar el script: {error}"),
    })?;
    let mut salida = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(30), async {
        while let Some(mensaje) = canal.wait().await {
            match mensaje {
                ChannelMsg::Data { data } => salida.extend_from_slice(&data),
                ChannelMsg::Close | ChannelMsg::Eof => break,
                _ => {}
            }
        }
    })
    .await;
    let _ = tokio::time::timeout(Duration::from_secs(5), canal.close()).await;
    let texto = String::from_utf8_lossy(&salida);
    let ya_estaba = texto.contains("YA_ESTABA");
    let instalada = texto.contains("INSTALADA");
    if !ya_estaba && !instalada {
        let motivo = texto.trim();
        let motivo = if motivo.is_empty() {
            "el script no pudo instalar la clave".to_string()
        } else {
            motivo.to_string()
        };
        return Err(ErrorNucleo::General { detalle: motivo });
    }
    if instalada {
        let nombre = host.nombre.clone();
        let host_id = host.id;
        let nombre_clave = clave.nombre.clone();
        let _ = estado.escritor.con_almacen(move |almacen| {
            registro::anotar(
                almacen.conexion(),
                registro::CLAVE_INSTALADA,
                Some(host_id),
                None,
                &format!("clave «{nombre_clave}» instalada en «{nombre}»"),
                ResultadoRegistro::Ok,
            )
        });
    }
    let aceptada = comprobar_clave_movil(estado, &host, &mapa, &clave_nucleo).await;
    let resultado = match (ya_estaba, aceptada) {
        (true, true) => ResultadoInstalacionClave::YaEstaba,
        (false, true) => ResultadoInstalacionClave::InstaladaYAceptada,
        _ => ResultadoInstalacionClave::InstaladaPeroNoAceptada,
    };
    Ok((resultado, host.nombre, clave.nombre, clave.alias))
}

/// Instala la clave del móvil elegida para el host (o la de por defecto) en el
/// host (flujo §4.4): entra con contraseña, ejecuta el script embebido y
/// comprueba que la clave entra.
pub async fn instalar_clave_en_host(
    estado: &Arc<EstadoNucleo>,
    host_uuid: &str,
) -> Result<ResultadoInstalacionClave, ErrorNucleo> {
    let (resultado, _, _, _) = instalar_clave_con(estado, host_uuid, None).await?;
    Ok(resultado)
}

/// «Probar e instalar mi clave» (Fase 26): conecta con contraseña, instala la
/// clave elegida y comprueba que la segunda conexión entra solo con ella. Un
/// fallo no deshace el alta del host.
pub async fn probar_e_instalar(
    estado: &Arc<EstadoNucleo>,
    host_uuid: &str,
    clave_ref: Option<String>,
) -> Result<crate::api::ResultadoProbarInstalar, ErrorNucleo> {
    let clave = match clave_ref.as_deref().filter(|texto| !texto.is_empty()) {
        Some(referencia) => Some(crate::claves::clave_por_id_o_nombre(estado, referencia)?),
        None => None,
    };
    match instalar_clave_con(estado, host_uuid, clave.as_ref()).await {
        Ok((resultado, host_nombre, clave_nombre, _alias)) => {
            let (aceptada, mensaje) = match resultado {
                ResultadoInstalacionClave::YaEstaba
                | ResultadoInstalacionClave::InstaladaYAceptada => (
                    true,
                    format!("listo: {host_nombre} entra con la clave «{clave_nombre}»"),
                ),
                ResultadoInstalacionClave::InstaladaPeroNoAceptada => (
                    false,
                    "la clave no se aceptó (por ejemplo, sshd sin claves públicas)".to_string(),
                ),
            };
            Ok(crate::api::ResultadoProbarInstalar {
                conectado: true,
                instalada: true,
                aceptada,
                mensaje,
            })
        }
        Err(error) => Err(error),
    }
}

async fn comprobar_clave_movil(
    estado: &Arc<EstadoNucleo>,
    host: &Host,
    mapa: &HashMap<i64, Host>,
    clave: &magi_nucleo::conexion::cliente::ClaveMovil,
) -> bool {
    let Ok(cadena) = construir_cadena(host, mapa) else {
        return false;
    };
    match conexiones::conectar_efimera(estado, &cadena, host, Politica::Interactiva, Some(clave))
        .await
    {
        Ok(transporte) => {
            let con_clave =
                transporte.identidad.descripcion == magi_nucleo::conexion::DESCRIPCION_CLAVE_MOVIL;
            let handle = transporte.handle.clone();
            let _ = tokio::time::timeout(
                Duration::from_secs(5),
                handle.disconnect(russh::Disconnect::ByApplication, "", ""),
            )
            .await;
            con_clave
        }
        Err(_) => false,
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use magi_nucleo::snippets::Snippet;

    fn snippet(comando: &str, critico: bool) -> Snippet {
        Snippet {
            id: 1,
            nombre: "al conectar".to_string(),
            comando: comando.to_string(),
            descripcion: String::new(),
            etiquetas: Vec::new(),
            critico,
            timeout_seg: 60,
            parar_al_fallo: false,
            usado_veces: 0,
            ultimo_uso_en: None,
            creado_en: String::new(),
            actualizado_en: String::new(),
            destinos: Vec::new(),
        }
    }

    #[test]
    fn sin_snippet_no_se_escribe_nada() {
        assert_eq!(decidir_al_conectar(None), AlConectar::Nada);
    }

    #[test]
    fn un_snippet_valido_se_escribe_con_su_salto() {
        assert_eq!(
            decidir_al_conectar(Some(&snippet("uptime", false))),
            AlConectar::Comando("uptime\n".to_string())
        );
    }

    #[test]
    fn un_snippet_critico_o_con_variables_se_ignora_con_aviso() {
        assert_eq!(
            decidir_al_conectar(Some(&snippet("uptime", true))),
            AlConectar::Invalido("al conectar".to_string())
        );
        assert_eq!(
            decidir_al_conectar(Some(&snippet("cd {{ruta}}", false))),
            AlConectar::Invalido("al conectar".to_string())
        );
        let aviso = aviso_al_conectar("al conectar");
        assert!(aviso.contains("no válido"));
        assert!(aviso.contains("edítalo en el escritorio"));
    }
}
