//! Estado compartido del núcleo móvil: almacén, runtime de tokio, llavero,
//! firmante, sesiones, conexiones por host, túneles, sincronización y diálogos.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use magi_nucleo::almacen::Almacen;
use magi_nucleo::conexion::reenvios::Contadores;
use magi_nucleo::modelo::TipoTunel;
use magi_nucleo::rutas::{Equipo as EquipoNucleo, Rutas as RutasNucleo};
use magi_nucleo::servicios::Privilegio;
use magi_nucleo::terminal::historial::LineaHistorial;
use magi_nucleo::terminal::PantallaEmulada;
use magi_nucleo::trabajo_vivo::TrabajoVivo;
use magi_nucleo::tuneles::escucha::EscuchaMovil;
use tokio::sync::{mpsc, oneshot, watch};

use crate::api::ListadoServicios;
use crate::api::{
    ClavePublicaMovil, ErrorNucleo, EstadoSesion, PeticionDialogo, Retrollamadas, Sesion,
};
use crate::clave::{FirmanteNucleo, LlaveroNucleo};
use crate::conexiones::{GestorConexiones, OyenteConexion, UsoConexion};
use crate::deliberacion::DeliberacionViva;
use crate::dialogos::Dialogos;
use crate::ejecuciones::MotorEjecuciones;
use crate::escritor::Escritor;
use crate::logs::SuscripcionLog;
use crate::servicios::{AccionEnCurso, SolicitudListado, SudoEnMemoria};
use magi_nucleo::sesiones_persistentes::consulta::{Comprobacion, ListaPersistentes};
use magi_nucleo::sesiones_persistentes::{Ficha, ServidorTmux};

/// Una conexión viva de un host, compartida por todo lo que la usa (F14, D277).
/// La estructura y su contabilidad viven en el módulo de conexiones; se
/// reexporta aquí porque es el tipo que usan las sesiones y los túneles.
pub use crate::conexiones::{ConexionHost, Politica};

/// Órdenes de la app hacia una sesión viva.
pub enum ComandoSesion {
    Datos(Vec<u8>),
    Redimensionar(u16, u16),
    Desplazar(i32),
    /// El panel ganó o perdió el foco (modo 1004 del remoto).
    Foco(bool),
    Cerrar,
}

/// Estado de una pestaña persistente (Fase 27).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EstadoPestanaPersistente {
    /// Enganchada a su tmux con un canal vivo.
    Enganchada,
    /// Otro equipo se la llevó: la pestaña enseña su última pantalla.
    Soltada { por: Option<String> },
    /// Cerrada por el plazo de segundo plano; se reengancha al volver.
    EnPausa { motivo: String },
    /// Sesión terminada en el host (la pestaña se cierra).
    Terminada,
}

/// Lo propio de una pestaña persistente (Fase 27): la sesión del tmux de MAGI
/// a la que está enganchada. La ficha (si la hay) se resuelve por host y nombre.
#[derive(Debug, Clone)]
pub struct PersistenteViva {
    pub uuid: Option<String>,
    pub servidor: ServidorTmux,
    pub nombre: String,
    pub estado: EstadoPestanaPersistente,
    pub version_tmux: Option<String>,
    /// `@magi_equipo` / `@magi_ficha` que se pusieron al engancharse.
    pub con_ficha_guardada: bool,
    /// Si se creó con comando propio, no se escribe nada al abrir.
    pub con_comando_propio: bool,
    /// Identidad de la sesión para seguirla si la renombran.
    pub id: Option<String>,
    pub creada: Option<i64>,
    /// Última pantalla en texto plano para cuando queda soltada o en pausa.
    pub ultima_pantalla: Option<String>,
    /// El aviso de «soltada» ya se enseñó una vez.
    pub soltada_avisada: bool,
}

/// Sesión viva del móvil. El parser y los tramos viven en la tarea de la
/// sesión; aquí queda lo que la app necesita consultar en cualquier momento.
pub struct SesionViva {
    pub id: u64,
    pub host_uuid: String,
    pub host_nombre: String,
    pub estado: Mutex<EstadoSesion>,
    pub detalle: Mutex<Option<String>>,
    pub comandos: Mutex<mpsc::UnboundedSender<ComandoSesion>>,
    /// Receptor de comandos mientras la sesión aún está abriendo; la tarea lo
    /// toma al empezar el bucle para no perder teclas, cierres ni tamaños.
    pub receptor: Mutex<Option<mpsc::UnboundedReceiver<ComandoSesion>>>,
    /// Pantalla del emulador del núcleo (Fase 25): historial, modos, avisos,
    /// título, OSC 52 y respuestas.
    pub pantalla: Arc<Mutex<PantallaEmulada>>,
    pub abierta_en: Option<i64>,
    /// Título que puso el remoto (OSC 0/2).
    pub titulo_remoto: Mutex<Option<String>>,
    /// Nombre puesto por la persona; gana al del remoto.
    pub titulo_personalizado: Mutex<Option<String>>,
    /// Posición de la pestaña en la lista.
    pub orden: Mutex<u64>,
    /// Despierta la espera de la reconexión automática (red, app al frente o
    /// «Reconectar ahora»).
    pub reconexion: Arc<tokio::sync::Notify>,
    /// Intento de reconexión en curso.
    pub intento_reconexion: AtomicU32,
    /// La tarea de reconexión está viva.
    pub reconexion_activa: AtomicBool,
    /// Comando que se escribe al abrir el PTY en las sesiones ordenadas de
    /// Servicios (shell de un contenedor, seguimiento de logs; D286) o el
    /// snippet al conectar del host (F14, §7.9). También se reescribe al
    /// reconectar.
    pub comando_inicial: Option<String>,
    /// Aviso que se escribe en la pantalla al abrir la sesión cuando el snippet
    /// al conectar del host no se puede escribir (es crítico o tiene
    /// variables). Nunca va al host.
    pub aviso_al_conectar: Option<String>,
    /// Datos de la sesión persistente, si esta pestaña lo es (Fase 27).
    pub persistente: std::sync::Mutex<Option<PersistenteViva>>,
}

impl SesionViva {
    pub fn estado(&self) -> EstadoSesion {
        self.estado
            .lock()
            .map(|estado| *estado)
            .unwrap_or(EstadoSesion::Caida)
    }

    pub fn fijar_estado(&self, nuevo: EstadoSesion, detalle: Option<String>) {
        if let Ok(mut estado) = self.estado.lock() {
            *estado = nuevo;
        }
        if let Ok(mut actual) = self.detalle.lock() {
            *actual = detalle;
        }
    }

    /// Modo 2004 del terminal (pegado entre corchetes) según el parser.
    pub fn pegado_entre_corchetes(&self) -> bool {
        self.pantalla
            .lock()
            .map(|pantalla| pantalla.screen().bracketed_paste())
            .unwrap_or(false)
    }

    /// Título efectivo: el puesto por la persona, si no el del remoto.
    pub fn titulo(&self) -> Option<String> {
        self.titulo_personalizado
            .lock()
            .ok()
            .and_then(|titulo| titulo.clone())
            .or_else(|| {
                self.titulo_remoto
                    .lock()
                    .ok()
                    .and_then(|titulo| titulo.clone())
            })
    }

    pub fn intento_reconexion(&self) -> u32 {
        self.intento_reconexion.load(Ordering::Relaxed)
    }

    pub fn fijar_intento_reconexion(&self, intento: u32) {
        self.intento_reconexion.store(intento, Ordering::Relaxed);
    }

    pub fn despertar_reconexion(&self) {
        // `notify_one` deja un permiso si el aviso llega antes de que la tarea
        // empiece a esperar: la red o la app al frente no se pierden.
        self.reconexion.notify_one();
    }

    /// Envía una orden a la tarea de la sesión.
    pub fn ordenar(&self, comando: ComandoSesion) {
        if let Ok(comandos) = self.comandos.lock() {
            let _ = comandos.send(comando);
        }
    }

    /// Texto de una selección rectangular de celdas (base 0).
    pub fn texto_seleccion(&self, desde: (u16, u16), hasta: (u16, u16)) -> Option<String> {
        let pantalla = self.pantalla.lock().ok()?;
        let pantalla = pantalla.screen();
        let (filas, columnas) = pantalla.size();
        let (mut fila_a, mut col_a) = (desde.1, desde.0);
        let (mut fila_b, mut col_b) = (hasta.1, hasta.0);
        if (fila_a, col_a) > (fila_b, col_b) {
            std::mem::swap(&mut fila_a, &mut fila_b);
            std::mem::swap(&mut col_a, &mut col_b);
        }
        let mut lineas = Vec::new();
        for fila in fila_a..=fila_b.min(filas.saturating_sub(1)) {
            let inicio = if fila == fila_a { col_a } else { 0 };
            let fin = if fila == fila_b {
                col_b
            } else {
                columnas.saturating_sub(1)
            };
            let mut linea = String::new();
            for columna in inicio..=fin.min(columnas.saturating_sub(1)) {
                if let Some(celda) = pantalla.cell(fila, columna) {
                    linea.push_str(celda.contents());
                }
            }
            lineas.push(linea.trim_end().to_string());
        }
        Some(lineas.join("\n"))
    }
}

/// Estado vivo de un túnel en el móvil (diagrama de §3).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EstadoTunelVivo {
    Inactivo,
    Activando,
    Activo,
    Caido(String),
}

/// Un túnel que la app ha pedido activar; sigue en el mapa también cuando
/// está caído para enseñar su error y poder relanzarlo.
pub struct TunelActivo {
    pub uuid: String,
    pub host_uuid: String,
    pub host_nombre: String,
    pub nombre: String,
    pub tipo: TipoTunel,
    pub escucha: EscuchaMovil,
    pub escucha_efectiva: Mutex<String>,
    pub destino: Option<String>,
    pub automatico: bool,
    pub estado: Mutex<EstadoTunelVivo>,
    pub contadores: Arc<Contadores>,
    pub parada: Mutex<Option<oneshot::Sender<()>>>,
    pub cancelacion: watch::Sender<bool>,
    pub reenvio: Mutex<Option<(String, u32)>>,
    pub puerto_efectivo: Mutex<Option<u16>>,
    /// Identificador numérico para el registro de reenvíos del host.
    pub id_numerico: i64,
    /// Uso de la conexión del host mientras el túnel está activo o
    /// activándose (F14, D277): se suelta al pararse o caerse.
    pub uso: Mutex<Option<UsoConexion>>,
    /// Túnel temporal de un enlace (Fase 25): no está en el inventario.
    pub temporal: bool,
    /// Pestaña que lo abrió (solo temporal).
    pub sesion: Option<u64>,
}

impl TunelActivo {
    pub fn estado(&self) -> EstadoTunelVivo {
        self.estado
            .lock()
            .map(|estado| estado.clone())
            .unwrap_or(EstadoTunelVivo::Caido("estado no disponible".to_string()))
    }

    pub fn fijar_estado(&self, nuevo: EstadoTunelVivo) {
        if let Ok(mut estado) = self.estado.lock() {
            *estado = nuevo;
        }
    }
}

/// Fase de la sincronización en el móvil (diagrama de §3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaseSincro {
    SinConfigurar,
    SinClave,
    Activa,
    Sincronizando,
    EsperandoClave,
    ErrorCarpeta,
    ActivaSinEscritura,
    EnPausa,
    Quitado,
}

/// Borrados masivos que esperan decisión (Fase 26).
pub struct PendientesSincro {
    pub hosts: Vec<String>,
    pub total_hosts: usize,
    pub copia: std::path::PathBuf,
}

/// Estado en memoria de la sincronización del móvil.
pub struct EstadoSincro {
    pub carpeta_uri: Option<String>,
    pub carpeta_nombre: Option<String>,
    pub fase: FaseSincro,
    pub huella_clave: Option<String>,
    pub ultima_pasada: Option<i64>,
    pub avisos: Vec<String>,
    pub error: Option<String>,
    pub permiso_escritura: bool,
    pub en_pausa: bool,
    pub pendientes: Option<PendientesSincro>,
    pub quitado_por: Option<String>,
}

impl Default for EstadoSincro {
    fn default() -> Self {
        Self {
            carpeta_uri: None,
            carpeta_nombre: None,
            fase: FaseSincro::SinConfigurar,
            huella_clave: None,
            ultima_pasada: None,
            avisos: Vec::new(),
            error: None,
            permiso_escritura: false,
            en_pausa: false,
            pendientes: None,
            quitado_por: None,
        }
    }
}

/// Captura viva del modo historial: las líneas de la pestaña y la selección.
pub struct HistorialActivo {
    pub sesion: u64,
    pub lineas: Vec<LineaHistorial>,
    pub alterna: bool,
    pub seleccion: Option<((usize, usize), (usize, usize))>,
}

/// Estado de las sesiones persistentes en el móvil (Fase 27): la última
/// comprobación de cada host, las fichas leídas, la lista armada y los hosts
/// pedidos a mano que se recuerdan 10 min. Todo en memoria.
#[derive(Default)]
pub struct EstadoPersistentesMovil {
    pub fichas: Vec<Ficha>,
    pub comprobaciones: HashMap<i64, Comprobacion>,
    pub lista: ListaPersistentes,
    /// host_id → (uuid, nombre) de la última lectura, para armar la lista.
    pub hosts_info: HashMap<i64, (String, String)>,
    /// host_uuid → instante (segundos) hasta el que se comprueba aunque no
    /// tenga fichas ni marca.
    pub puntuales: HashMap<String, i64>,
    /// host_id → tiene `curl` según la última comprobación.
    pub curl_por_host: HashMap<i64, bool>,
    /// host_id → resultado del último aviso (`<segundos> <código>`).
    pub aviso_por_host: HashMap<i64, Option<(i64, String)>>,
    /// Última lista emitida a Kotlin (para emitir solo si cambia).
    pub emitida: ListaPersistentes,
}

/// Copia del remoto pendiente de permiso (OSC 52 sin permiso del host).
pub struct CopiaPendiente {
    pub texto: String,
    pub sesion: u64,
    pub host_nombre: String,
    pub instante: std::time::Instant,
}

/// Todo el estado del núcleo móvil, compartido por las llamadas de la app.
pub struct EstadoNucleo {
    pub retrollamadas: Retrollamadas,
    pub rutas: RutasNucleo,
    pub equipo: EquipoNucleo,
    pub app_version: String,
    pub runtime: tokio::runtime::Runtime,
    pub escritor: Escritor,
    pub llavero: Arc<LlaveroNucleo>,
    pub firmante: Arc<FirmanteNucleo>,
    pub dialogos: Dialogos,
    pub sesiones: Mutex<HashMap<u64, Arc<SesionViva>>>,
    /// Gestor de conexiones del móvil: una por host para todo (F14, D277).
    pub conexiones: Arc<GestorConexiones>,
    /// Oyentes a los que avisar de la caída de una conexión (acciones, logs y
    /// ejecuciones se suscriben; las sesiones y los túneles se marcan aparte).
    pub oyentes_conexion: Mutex<Vec<Arc<dyn OyenteConexion>>>,
    /// Ejecuciones de snippets del móvil (F14): en curso y terminadas, que se
    /// olvidan una hora después de terminar. Lo lleva el motor de ejecuciones.
    pub ejecuciones: Mutex<MotorEjecuciones>,
    /// Deliberaciones abiertas del móvil (F14): la tabla viva, el plan fijado al
    /// abrir y si ya se usaron. La lleva el módulo de deliberación.
    pub deliberaciones: Mutex<HashMap<u64, DeliberacionViva>>,
    // ------------------------------------------------------------------
    // Bloque de la Fase 14 a cargo de task-7 (Servicios y logs). No tocar
    // desde otras pistas sin avisar.
    // ------------------------------------------------------------------
    /// Contraseñas de sudo en memoria, por host (§7.5, Zeroizing).
    pub sudo_en_memoria: Mutex<SudoEnMemoria>,
    /// Privilegio ya averiguado de cada host (root, sudo con o sin clave...).
    pub privilegios_servicios: Mutex<HashMap<String, Privilegio>>,
    /// Último listado de servicios de cada host, para conservarlo si deja de
    /// responder y para pintarlo al volver.
    pub listados_servicios: Mutex<HashMap<String, ListadoServicios>>,
    /// Listados en vuelo por host: los refrescos que solapan esperan al mismo.
    pub solicitudes_listado: Mutex<HashMap<String, Arc<SolicitudListado>>>,
    /// Acciones de servicio en curso, para difundirlas y para no repetirlas.
    pub acciones_servicio_en_curso: Mutex<HashMap<u64, AccionEnCurso>>,
    /// Suscripciones de logs vivas del móvil: una por objetivo, con su anillo.
    pub suscripciones_logs: Mutex<HashMap<u64, Arc<SuscripcionLog>>>,
    // --------------------- fin del bloque de task-7 -------------------
    pub tuneles: Mutex<HashMap<String, Arc<TunelActivo>>>,
    pub sincro: tokio::sync::Mutex<EstadoSincro>,
    pub clave_publica: Mutex<Option<ClavePublicaMovil>>,
    /// Último error legible por host (solo para la lista; no va a magi.db).
    pub ultimo_error: Mutex<HashMap<String, String>>,
    /// Última lista de marcas de sudo publicada (para emitir solo si cambia).
    pub marcas_publicadas: Mutex<Vec<crate::api::MarcaSudoMovil>>,
    /// Captura abierta en el modo historial (Fase 25).
    pub historial_activo: Mutex<Option<HistorialActivo>>,
    /// Sesiones persistentes: última comprobación por host y lista (Fase 27).
    pub persistentes: Mutex<EstadoPersistentesMovil>,
    /// Avisos ya vistos en este proceso (tipo, ficha/nonce, hora) para no
    /// notificar dos veces el mismo (Fase 27).
    pub avisos_vistos: Mutex<Vec<(String, String, i64)>>,
    /// ¿El móvil está en segundo plano y hay plazo de pausa? Lo lleva la app;
    /// aquí solo se guarda si ya se soltaron las pestañas.
    pub pestanas_en_pausa: AtomicBool,
    /// Borrados pendientes con «Deshacer» (Fase 26).
    pub borrados_pendientes: Mutex<Vec<crate::inventario::PendienteBorrado>>,
    /// Ajustes de deliberación publicados por los equipos, para emitir solo si
    /// cambian (Fase 26).
    pub ajustes_publicados: Mutex<Vec<crate::api::AjustesEquipoMovil>>,
    /// Instante (ms epoch) en que vence la pasada programada tras un cambio
    /// local; 0 = ninguna (Fase 26).
    pub pasada_programada_ms: AtomicI64,
    /// Copias del remoto (OSC 52) pendientes de permiso, por host.
    pub copias_pendientes: Mutex<HashMap<String, CopiaPendiente>>,
    // ------------------------------------------------------------------
    // Bloque de la Fase 14 a cargo de task-6 (Flota y ajustes): ajustes del
    // móvil normalizados. No tocar desde otras pistas sin avisar.
    // ------------------------------------------------------------------
    /// Ajustes normalizados del móvil (informe §5.4). Los escribe
    /// `Nucleo::aplicar_ajustes`; el resto de la lógica los lee con
    /// `crate::ajustes::actuales`.
    pub ajustes: std::sync::RwLock<crate::ajustes::AjustesNucleo>,
    // --------------------- fin del bloque de task-6 -------------------
    pub siguiente_id: AtomicU64,
}

impl EstadoNucleo {
    /// Abre la base de datos, arranca el runtime y prepara los servicios.
    pub fn nuevo(
        rutas: RutasNucleo,
        equipo: EquipoNucleo,
        retrollamadas: Retrollamadas,
    ) -> Result<Arc<Self>, ErrorNucleo> {
        let app_version = env!("CARGO_PKG_VERSION").to_string();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("magi-tokio")
            .enable_all()
            .build()
            .map_err(|error| ErrorNucleo::General {
                detalle: format!("no se pudo arrancar el runtime: {error}"),
            })?;
        let escritor = Escritor::arrancar(&rutas.base_datos(), &equipo, &app_version)
            .map_err(|detalle| ErrorNucleo::General { detalle })?;
        let llavero = Arc::new(LlaveroNucleo::nuevo(
            retrollamadas.llavero.clone(),
            escritor.clone(),
        ));
        let firmante = Arc::new(FirmanteNucleo::nuevo(retrollamadas.firmante.clone()));
        let conexiones = Arc::new(GestorConexiones::nuevo(runtime.handle().clone()));
        Ok(Arc::new(Self {
            retrollamadas,
            rutas,
            equipo,
            app_version,
            runtime,
            escritor,
            llavero,
            firmante,
            dialogos: Dialogos::nuevo(),
            sesiones: Mutex::new(HashMap::new()),
            conexiones,
            oyentes_conexion: Mutex::new(Vec::new()),
            ejecuciones: Mutex::new(MotorEjecuciones::nuevo()),
            deliberaciones: Mutex::new(HashMap::new()),
            sudo_en_memoria: Mutex::new(SudoEnMemoria::nuevo()),
            privilegios_servicios: Mutex::new(HashMap::new()),
            listados_servicios: Mutex::new(HashMap::new()),
            solicitudes_listado: Mutex::new(HashMap::new()),
            acciones_servicio_en_curso: Mutex::new(HashMap::new()),
            suscripciones_logs: Mutex::new(HashMap::new()),
            tuneles: Mutex::new(HashMap::new()),
            sincro: tokio::sync::Mutex::new(EstadoSincro::default()),
            clave_publica: Mutex::new(None),
            ultimo_error: Mutex::new(HashMap::new()),
            marcas_publicadas: Mutex::new(Vec::new()),
            historial_activo: Mutex::new(None),
            persistentes: Mutex::new(EstadoPersistentesMovil::default()),
            avisos_vistos: Mutex::new(Vec::new()),
            pestanas_en_pausa: AtomicBool::new(false),
            borrados_pendientes: Mutex::new(Vec::new()),
            ajustes_publicados: Mutex::new(Vec::new()),
            pasada_programada_ms: AtomicI64::new(0),
            copias_pendientes: Mutex::new(HashMap::new()),
            ajustes: std::sync::RwLock::new(crate::ajustes::AjustesNucleo::por_defecto()),
            siguiente_id: AtomicU64::new(1),
        }))
    }

    /// Siguiente identificador de sesión o diálogo.
    pub fn siguiente_id(&self) -> u64 {
        self.siguiente_id.fetch_add(1, Ordering::Relaxed)
    }

    /// Suscribe un oyente a las caídas de conexión (pistas de servicios, logs
    /// y ejecuciones). Los avisos llegan desde el vigilante, sin bloquear.
    pub fn suscribir_oyente_conexion(&self, oyente: Arc<dyn OyenteConexion>) {
        if let Ok(mut oyentes) = self.oyentes_conexion.lock() {
            oyentes.push(oyente);
        }
    }

    /// Da de baja un oyente por identidad, en todas las ramas de salida de lo
    /// que lo suscribió.
    pub fn quitar_oyente_conexion(&self, oyente: &Arc<dyn OyenteConexion>) {
        if let Ok(mut oyentes) = self.oyentes_conexion.lock() {
            oyentes.retain(|registrado| !Arc::ptr_eq(registrado, oyente));
        }
    }

    /// Avisa a los oyentes de que la conexión del host ha caído.
    pub fn avisar_conexion_caida(&self, host_uuid: &str, motivo: &str) {
        let oyentes = match self.oyentes_conexion.lock() {
            Ok(oyentes) => oyentes.clone(),
            Err(_) => return,
        };
        for oyente in oyentes {
            oyente.conexion_caida(host_uuid, motivo);
        }
    }

    /// Clave pública del móvil, calculada una vez del Keystore.
    pub fn clave_publica(&self) -> Result<ClavePublicaMovil, ErrorNucleo> {
        if let Ok(cache) = self.clave_publica.lock() {
            if let Some(clave) = cache.as_ref() {
                return Ok(clave.clone());
            }
        }
        let clave = crate::clave::clave_publica_movil(self.firmante.as_ref(), &self.equipo)?;
        if let Ok(mut cache) = self.clave_publica.lock() {
            *cache = Some(clave.clone());
        }
        Ok(clave)
    }

    /// Sesiones del host: (abiertas, abriendo, caídas).
    pub fn recuento_sesiones(&self, host_uuid: &str) -> (usize, usize, usize) {
        let (mut abiertas, mut abriendo, mut caidas) = (0, 0, 0);
        if let Ok(sesiones) = self.sesiones.lock() {
            for sesion in sesiones.values() {
                if sesion.host_uuid != host_uuid {
                    continue;
                }
                match sesion.estado() {
                    EstadoSesion::Abierta => abiertas += 1,
                    EstadoSesion::Abriendo | EstadoSesion::Reconectando => abriendo += 1,
                    EstadoSesion::Caida | EstadoSesion::Soltada | EstadoSesion::EnPausa => {
                        caidas += 1
                    }
                }
            }
        }
        (abiertas, abriendo, caidas)
    }

    /// Publica la lista completa de sesiones al oyente.
    pub fn emitir_sesiones(&self) {
        let mut lista: Vec<(u64, Sesion)> = match self.sesiones.lock() {
            Ok(sesiones) => sesiones
                .values()
                .map(|sesion| {
                    let orden = sesion
                        .orden
                        .lock()
                        .ok()
                        .map(|orden| *orden)
                        .unwrap_or(sesion.id);
                    (
                        orden,
                        Sesion {
                            id: sesion.id,
                            host_uuid: sesion.host_uuid.clone(),
                            host_nombre: sesion.host_nombre.clone(),
                            estado: sesion.estado(),
                            detalle: sesion
                                .detalle
                                .lock()
                                .ok()
                                .and_then(|detalle| detalle.clone()),
                            abierta_en: sesion.abierta_en,
                            titulo_remoto: sesion
                                .titulo_remoto
                                .lock()
                                .ok()
                                .and_then(|titulo| titulo.clone()),
                            titulo_personalizado: sesion
                                .titulo_personalizado
                                .lock()
                                .ok()
                                .and_then(|titulo| titulo.clone()),
                            orden: orden.min(u64::from(u32::MAX)) as u32,
                            intento_reconexion: sesion.intento_reconexion(),
                            persistente: sesion.persistente.lock().ok().and_then(|p| {
                                p.as_ref().map(|p| crate::api::PestanaPersistenteMovil {
                                    uuid: p.uuid.clone(),
                                    servidor: p.servidor.texto().to_string(),
                                    nombre: p.nombre.clone(),
                                    estado: match &p.estado {
                                        crate::estado::EstadoPestanaPersistente::Enganchada => {
                                            "enganchada".to_string()
                                        }
                                        crate::estado::EstadoPestanaPersistente::Soltada {
                                            ..
                                        } => "soltada".to_string(),
                                        crate::estado::EstadoPestanaPersistente::EnPausa {
                                            ..
                                        } => "en_pausa".to_string(),
                                        crate::estado::EstadoPestanaPersistente::Terminada => {
                                            "terminada".to_string()
                                        }
                                    },
                                    soltada_por: match &p.estado {
                                        crate::estado::EstadoPestanaPersistente::Soltada {
                                            por,
                                        } => por.clone(),
                                        _ => None,
                                    },
                                    version_tmux: p.version_tmux.clone(),
                                    motivo: match &p.estado {
                                        crate::estado::EstadoPestanaPersistente::EnPausa {
                                            motivo,
                                        } => Some(motivo.clone()),
                                        _ => None,
                                    },
                                    ultima_pantalla: p.ultima_pantalla.clone(),
                                })
                            }),
                        },
                    )
                })
                .collect(),
            Err(_) => return,
        };
        lista.sort_by_key(|(orden, sesion)| (*orden, sesion.id));
        let lista: Vec<Sesion> = lista.into_iter().map(|(_, sesion)| sesion).collect();
        self.retrollamadas.oyente.sesiones(lista);
    }

    /// Publica el estado de la sincronización (lo pinta Ajustes y el ⇅).
    pub fn emitir_sincronizacion(&self) {
        if let Ok(estado) = crate::sincro::estado_publico(self) {
            self.retrollamadas.oyente.sincronizacion(estado);
        }
    }

    /// Emite la lista completa de sesiones persistentes si cambió o si se
    /// fuerza (Fase 27).
    pub fn emitir_persistentes(&self, forzar: bool) {
        let lista = match self.persistentes.lock() {
            Ok(mut persistentes) => {
                let clave =
                    magi_nucleo::sesiones_persistentes::consulta::sin_marcas(&persistentes.lista);
                let emitida =
                    magi_nucleo::sesiones_persistentes::consulta::sin_marcas(&persistentes.emitida);
                if !forzar && clave == emitida {
                    return;
                }
                persistentes.emitida = persistentes.lista.clone();
                persistentes.lista.clone()
            }
            Err(_) => return,
        };
        crate::persistentes::emitir_lista(self, &lista);
    }

    /// Guarda el último error legible de un host, para la lista.
    pub fn anotar_error(&self, host_uuid: &str, motivo: &str) {
        if let Ok(mut errores) = self.ultimo_error.lock() {
            errores.insert(host_uuid.to_string(), motivo.to_string());
        }
    }

    /// Borra el último error de un host (conexión correcta).
    pub fn limpiar_error(&self, host_uuid: &str) {
        if let Ok(mut errores) = self.ultimo_error.lock() {
            errores.remove(host_uuid);
        }
    }

    /// Instantánea del trabajo vivo para la pasada de sincronización (§7.4):
    /// hosts con sesión (también caída con pestaña), hosts con túnel activo o
    /// activándose y hosts usados como salto por una conexión viva.
    pub fn trabajo_vivo(&self) -> InstantaneaTrabajoVivo {
        let mut hosts = HashSet::new();
        let mut tuneles = HashSet::new();
        if let Ok(sesiones) = self.sesiones.lock() {
            for sesion in sesiones.values() {
                hosts.insert(sesion.host_uuid.clone());
            }
        }
        if let Ok(activos) = self.tuneles.lock() {
            for (uuid, tunel) in activos.iter() {
                if matches!(
                    tunel.estado(),
                    EstadoTunelVivo::Activo | EstadoTunelVivo::Activando
                ) {
                    hosts.insert(tunel.host_uuid.clone());
                    tuneles.insert(uuid.clone());
                }
            }
        }
        for (host_uuid, conexion) in self.conexiones.vivas() {
            hosts.insert(host_uuid);
            for salto in &conexion.saltos_uuids {
                hosts.insert(salto.clone());
            }
        }
        InstantaneaTrabajoVivo { hosts, tuneles }
    }

    /// ¿Hay sesiones vivas o túneles activos/activándose? Un túnel caído o una
    /// entrada inactiva no cuentan.
    pub fn hay_trabajo_activo(&self) -> bool {
        if self
            .sesiones
            .lock()
            .map(|sesiones| !sesiones.is_empty())
            .unwrap_or(false)
        {
            return true;
        }
        self.tuneles
            .lock()
            .map(|tuneles| {
                tuneles.iter().any(|(_, tunel)| {
                    matches!(
                        tunel.estado(),
                        EstadoTunelVivo::Activo | EstadoTunelVivo::Activando
                    )
                })
            })
            .unwrap_or(false)
    }
}

/// Trabajo vivo del móvil en un instante dado (sesiones abiertas y túneles
/// activos), para que la pasada de sincronización aplace sus borrados.
pub struct InstantaneaTrabajoVivo {
    pub hosts: HashSet<String>,
    pub tuneles: HashSet<String>,
}

impl TrabajoVivo for InstantaneaTrabajoVivo {
    fn tiene_trabajo(&self, tipo: &str, uuid: &str) -> bool {
        match tipo {
            "host" => self.hosts.contains(uuid),
            "tunel" => self.tuneles.contains(uuid),
            _ => false,
        }
    }
}

/// Registro rápido de la base de datos para consultas de la app.
pub fn con_almacen<T: Send + 'static>(
    estado: &EstadoNucleo,
    tarea: impl FnOnce(&mut Almacen) -> T + Send + 'static,
) -> Result<T, ErrorNucleo> {
    estado
        .escritor
        .con_almacen(tarea)
        .map_err(|detalle| ErrorNucleo::General { detalle })
}

/// Igual que con_almacen, desde una función async.
pub async fn con_almacen_async<T: Send + 'static>(
    estado: &EstadoNucleo,
    tarea: impl FnOnce(&mut Almacen) -> T + Send + 'static,
) -> Result<T, ErrorNucleo> {
    estado
        .escritor
        .con_almacen_async(tarea)
        .await
        .map_err(|detalle| ErrorNucleo::General { detalle })
}

/// Petición de diálogo pendiente: se envía al oyente y se espera la respuesta.
pub async fn pedir_dialogo(
    estado: &EstadoNucleo,
    construir: impl FnOnce(u64) -> PeticionDialogo,
) -> Option<crate::api::RespuestaDialogo> {
    let (id, receptor) = estado.dialogos.registrar();
    estado.retrollamadas.oyente.dialogo(construir(id));
    receptor.await.ok()
}
