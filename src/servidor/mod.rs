//! Servidor de sesiones (`magi --servidor`): custodia sesiones SSH y el pool
//! de conexiones, hablante por un socket Unix con el protocolo JSON por
//! líneas. No dialoga: reenvía huellas, frases y contraseñas al cliente
//! solicitante. Escribe en SQLite solo `REGISTRO` y `HOSTS.ultimo_estado` /
//! `ultima_conexion_en`.

pub mod android;
pub mod cliente_remoto;
pub mod conexiones;
pub mod difusion;
pub mod ejecuciones;
pub mod escritorios;
pub mod escritura_varios;
pub mod historial;
mod limpiezas;
pub mod marcas_sudo;
pub mod puerta;
pub mod puerta_acciones;
pub mod puerta_escritura;
pub mod puerta_exec;
pub mod puerta_herramientas;
pub mod puerta_libre;
pub mod puerta_orden;
pub mod puerta_peticiones;
pub mod puerta_servicio;
pub mod puerta_sftp;
pub mod servicios;
pub mod sesiones;
pub mod sesiones_persistentes;
pub mod sftp;
pub mod tmux;
pub mod transferencias;
pub mod tuneles;
pub mod tuneles_temporales;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{bail, Context as _, Result};
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::mpsc;
use tokio_stream::StreamExt as _;
use tokio_util::codec::{FramedRead, LinesCodec};
use tracing::{info, warn};

use crate::almacen::Almacen;
use crate::config::{Config, Rutas};
use crate::modelo::{ResultadoRegistro, UltimoEstado};
use crate::protocolo::{
    codificar, decodificar, MensajeCliente, MensajeServidor, VERSION_PROTOCOLO,
};
use russh::ChannelMsg;

use cliente_remoto::{ClienteRemoto, Tamano};
use conexiones::Pool;
use sesiones::difundir_lista;
use sesiones::{ComandoSesion, DecisionDialogo, Pendiente, Sesion};

/// Órdenes de escritura para el hilo con la base de datos: el único escritor
/// de SQLite dentro del proceso servidor. Se ejecutan en orden, así que una
/// `Barrera` confirmada garantiza que lo anterior ya está escrito.
pub enum OrdenBd {
    Anotar {
        tipo: String,
        host_id: Option<i64>,
        identidad_id: Option<i64>,
        detalle: String,
        resultado: ResultadoRegistro,
    },
    MarcarConexion {
        host_id: i64,
    },
    MarcarEstado {
        host_id: i64,
        estado: Option<UltimoEstado>,
    },
    /// Contesta cuando todo lo encolado antes está escrito (T21: un `Hecho`
    /// de una operación que anota se envía con la fila ya en `REGISTRO`).
    Barrera(tokio::sync::oneshot::Sender<()>),
    /// Cierra la base de datos (checkpoint del WAL) y contesta: al apagarse no
    /// se pierde ninguna anotación.
    Terminar(tokio::sync::oneshot::Sender<()>),
    /// Rellena `DELIBERACIONES.ejecucion_resultado` al terminar una ejecución
    /// deliberada (una sola vez; excepción documentada a T18).
    ResultadoDeliberacion {
        deliberacion_id: i64,
        resultado: crate::deliberacion::EjecucionResultado,
    },
    /// Escribe `SINCRONIZACIONES_DIR.ultimo_resultado` al terminar una
    /// sincronización guardada (Fase 8, D101: amplía la excepción de T18).
    ResultadoSincronizacion {
        sincronizacion_id: i64,
        resultado: crate::modelo::ResultadoSincronizacion,
    },
}

/// Plazo para que el escritor confirme una barrera (el doble del
/// `busy_timeout` de SQLite).
const PLAZO_ESCRITURA: Duration = Duration::from_secs(10);

/// Plazo total del apagado limpio: nada del remoto puede colgarlo.
const PLAZO_APAGADO: Duration = Duration::from_secs(10);

/// Plazo de un `Ejecutar` (el sondeo de Flota sobre la conexión viva). Por
/// debajo del del cliente (`flota::TIMEOUT_SEG`): el servidor contesta antes
/// de que el cliente se rinda, y así este aún puede caer a su conexión
/// efímera.
const PLAZO_EJECUTAR: Duration = Duration::from_secs(4);

/// Parte del plazo anterior para abrir el canal `exec`.
const PLAZO_CANAL_EJECUTAR: Duration = Duration::from_secs(2);

/// Estado compartido del servidor, siempre bajo `Mutex`.
pub struct EstadoServidor {
    pub rutas: Rutas,
    pub config: Config,
    /// Segundos de gracia antes de apagarse sin clientes ni sesiones.
    pub gracia: u64,
    pub bd: std::sync::mpsc::Sender<OrdenBd>,
    /// Almacén de solo lectura para las fichas (la escritura va por `bd`).
    pub lectura: Arc<std::sync::Mutex<Almacen>>,
    pub sesiones: HashMap<u32, Sesion>,
    pub clientes: HashMap<u32, ClienteRemoto>,
    pub pool: Pool,
    pub pendientes: HashMap<u32, Pendiente>,
    pub siguiente_sesion_id: u32,
    pub siguiente_cliente_id: u32,
    pub vacio_desde: Option<std::time::Instant>,
    pub tx_apagar: Option<mpsc::UnboundedSender<()>>,
    /// Cerrojo por host de `conexion_para_canal` (corrección 3b): cubre
    /// «mirar el pool / conectar / guardar» para todos los subsistemas.
    pub cerrojos_conexion: HashMap<i64, Arc<tokio::sync::Mutex<()>>>,
    /// El servidor se está apagando: no se admite trabajo nuevo.
    pub apagando: bool,
    /// Pasa a `true` cuando el apagado limpio termina: quien lo pida mientras
    /// está en curso (otro `Parar`, un `SIGTERM`) espera a que acabe.
    pub apagado: tokio::sync::watch::Sender<bool>,
    /// Canales SFTP abiertos, uno por host y compartidos por todas las ventanas.
    pub sftp: HashMap<i64, sftp::SftpHost>,
    /// Cerrojo de apertura del canal SFTP por host: dos ventanas que pidan el
    /// mismo host a la vez comparten un único canal.
    pub sftp_cerrojos: HashMap<i64, Arc<tokio::sync::Mutex<()>>>,
    /// Cola de transferencias, lo único de la vista Archivos que sobrevive a la
    /// ventana.
    pub transferencias: transferencias::Cola,
    /// Marca sucia de la difusión de la cola: el progreso se coalesce a 4/s.
    pub difusion_cola: difusion::DifusionCola,
    /// Aviso al supervisor de la cola de que hay algo que despachar.
    pub tx_cola: Option<mpsc::UnboundedSender<()>>,
    /// Túneles levantados, por id de `TUNELES`.
    pub tuneles: HashMap<i64, tuneles::TunelActivo>,
    /// Ejecuciones de snippets (Fase 6), en curso y terminadas de la última
    /// hora.
    pub ejecuciones: ejecuciones::Ejecuciones,
    /// Reenvíos remotos registrados, compartidos con los handlers de russh.
    pub reenvios: Arc<crate::conexion::reenvios::Reenvios>,
    /// Túneles automáticos que el usuario paró a mano: no se vuelven a levantar
    /// hasta que el host se quede sin pestañas ni SFTP (el siguiente ciclo).
    pub tuneles_parados: std::collections::HashSet<(i64, i64)>,
    /// Sesiones de escritorio remoto (Fase 12) y el servidor del visor.
    pub escritorios: escritorios::Escritorios,
    /// Acciones y suscripciones de log de la vista Servicios (Fase 13): las
    /// acciones son trabajo del servidor y las suscripciones no.
    pub servicios: servicios::Servicios,
    /// Escrituras en varios concedidas (Fase 15): mueren con su ventana y no
    /// son trabajo custodiado.
    pub escrituras: escritura_varios::Escrituras,
    /// Túneles temporales abiertos (Fase 15), uno por enlace local de una
    /// pestaña.
    pub tuneles_temporales: tuneles_temporales::Temporales,
    /// Capturas de historial en vuelo, por (ventana, pestaña): una a la vez,
    /// para que una petición repetida no acumule capturas de 10 000 líneas.
    pub capturas_en_vuelo: std::collections::HashSet<(u32, u32)>,
    /// Difusión cosmética de la lista de sesiones (título o aviso), coalescida
    /// a una por segundo para no hacer tormenta de listas completas.
    pub difusion_sesiones: difusion::DifusionSesiones,
    /// Cola serial por cliente de los mensajes de la vista Servicios. Cada
    /// ventana tiene su worker y los procesa en orden: sin esto, dos mensajes
    /// del mismo cliente podían ejecutarse a la vez y dejar una suscripción de
    /// log huérfana (M1 de la revisión adversarial).
    pub servicios_tx: HashMap<u32, mpsc::UnboundedSender<MensajeCliente>>,
    /// Vigilante de las sesiones persistentes (Fase 16): lo que se sabe de
    /// cada host y la lista que se difunde. Solo memoria.
    pub persistentes: sesiones_persistentes::Persistentes,
    /// Lo propio de Termux (Fase 17): el wake lock, los avisos de Android y lo
    /// que se le dice a la barra del cliente. `None` fuera de Termux: el
    /// servidor del escritorio no cambia en nada.
    pub termux: Option<Arc<android::TermuxServidor>>,
    /// Conexiones a la puerta para agentes de IA (Fase 18). Su id sale del
    /// mismo contador que el de las ventanas (`siguiente_cliente_id`), pero no
    /// están en `clientes`: no cuentan como ventana, no reciben difusiones y,
    /// abiertas sin más, no mantienen vivo al servidor (sí lo hacen una llamada
    /// en vuelo o un resultado guardado para `Esperar`: `puerta_ocupada`).
    pub puertas: HashMap<u32, puerta::ConexionPuerta>,
    /// Lo que la puerta lleva cuenta de todo el servidor (Fase 18): las
    /// conexiones que aún no saludaron, el ritmo de las filas de REGISTRO de
    /// las denegaciones de cada agente y el de los rechazos de clave (una
    /// ranura por motivo). Sustituye al antiguo instante del último rechazo.
    pub puerta_control: Arc<puerta::ControlPuerta>,
    /// El último fallo de conexión de la puerta por host (id de host, cuándo
    /// y qué error vio el agente): para no reintentar durante unos segundos un
    /// host que acaba de fallar y no dejar a un agente que insista ocupando el
    /// cerrojo de conexión del host (30 s por intento). Lo usa
    /// `puerta_herramientas::tomar_conexion`.
    pub puerta_fallos: HashMap<
        i64,
        (
            std::time::Instant,
            crate::agentes::herramientas::ErrorPuerta,
        ),
    >,
    /// Las peticiones de agente (Fase 18): pendientes y en curso, lo que se
    /// guarda de las terminadas para `esperar` y la actividad. Todo en memoria.
    /// Las pendientes y las en curso son trabajo del servidor
    /// (`TrabajoServidor.agentes`).
    pub peticiones_agentes: puerta_peticiones::Peticiones,
    /// Los modos de agentes tal como se leyeron la última vez (Fase 18b): para
    /// la vía libre, que los rearma con cada `ModosCambiados`. La evaluación de
    /// cada petición no la usa: lee las tablas en el momento.
    pub modos_agentes: puerta::InstantaneaModos,
    /// Las vías libres de los agentes (Fase 18b): por modo y por host, con su
    /// preparación, su permiso de sudo, sus fotos y los resúmenes que esperan a
    /// una ventana. Solo memoria (más el fichero de estado de cada host con
    /// foto, que escribe `puerta_libre`).
    pub libres_agentes: puerta_libre::Libres,
    /// Shell de acceso no soportado (csh o tcsh) recordado por host una hora o
    /// hasta que cambien sus datos de conexión (Fase 18c).
    pub shell_no_soportado: HashMap<i64, (conexiones::HuellaConexion, std::time::Instant, String)>,
    /// Última lista de `MarcasSudo` difundida (Fase 25).
    pub marcas_sudo_ultima: Option<Vec<crate::protocolo::InfoMarcaSudo>>,
    /// Firma de las marcas propias la última vez que se miró (Fase 25).
    pub marcas_propias_ultima:
        Option<Vec<magi_nucleo::sincronizacion::formato::MarcaSudoDocumento>>,
    /// Cambio de marcas pendiente de pasar a la sincronización (agrupado 10 s).
    pub marcas_sync_desde: Option<std::time::Instant>,
    /// Hay una pasada de sincronización de marcas en curso.
    pub marcas_sync_en_curso: bool,
    /// Aviso de `formato_nuevo` por la primera marca ya dado.
    pub aviso_formato_nuevo_dado: bool,
}

impl EstadoServidor {
    /// Lo que custodia el servidor, para el rechazo a un cliente de otra
    /// versión (Fase 9, §5.2): sesiones custodiadas, transferencias en cola o
    /// en curso, túneles activos y ejecuciones en curso. Las ventanas
    /// adjuntas las cuenta `tarea_conexion`, que es quien pregunta.
    pub fn trabajo(&self) -> crate::protocolo::TrabajoServidor {
        self.trabajo_con_sesiones(self.sesiones.len() as u32, true)
    }

    /// Pestañas en estado `Caida` (reconexión agotada, reconexión desactivada
    /// o sesión soltada por otro equipo): se conservan hasta que el usuario las
    /// cierra, pero no hacen nada.
    pub fn sesiones_caidas(&self) -> usize {
        self.sesiones
            .values()
            .filter(|sesion| sesion.estado == crate::protocolo::EstadoSesionRemota::Caida)
            .count()
    }

    /// Como [`Self::trabajo`], sin contar las pestañas caídas (Fase 17,
    /// corrección de cierre A1). Una pestaña muerta sigue siendo custodia del
    /// servidor, y por eso el servidor no se apaga ni un cliente anterior lo
    /// sustituye sin preguntar, pero no es trabajo que mantenga despierto el
    /// móvil: una reconexión en curso (`Abriendo` con `reconectando`) sí
    /// cuenta. Solo lo usan el wake lock y el vigilante sin ventanas de
    /// Termux; `trabajo` y `TrabajoServidor` no cambian. Lo mismo vale para los
    /// resultados de la línea de órdenes sin recoger: son custodia, pero ya no
    /// corre nada.
    pub fn trabajo_vivo(&self) -> crate::protocolo::TrabajoServidor {
        self.trabajo_con_sesiones((self.sesiones.len() - self.sesiones_caidas()) as u32, false)
    }

    /// ¿Lo único que mantiene vivo al servidor son pestañas caídas? Hay al
    /// menos una y no queda trabajo vivo de ninguna clase.
    pub fn solo_mantienen_pestanas_caidas(&self) -> bool {
        self.sesiones_caidas() > 0 && self.trabajo_vivo().vacio()
    }

    fn trabajo_con_sesiones(
        &self,
        sesiones: u32,
        con_retenidas: bool,
    ) -> crate::protocolo::TrabajoServidor {
        crate::protocolo::TrabajoServidor {
            sesiones,
            transferencias: self
                .transferencias
                .info()
                .iter()
                .filter(|transferencia| !transferencia.estado.terminada())
                .count() as u32,
            tuneles: tuneles::lista(self)
                .iter()
                .filter(|tunel| tunel.estado.en_marcha())
                .count() as u32,
            ejecuciones: self
                .ejecuciones
                .info()
                .iter()
                .filter(|ejecucion| ejecucion.estado == crate::protocolo::EstadoEjecucion::EnCurso)
                .count() as u32,
            escritorios: self.escritorios.cuenta(),
            acciones_servicio: self.servicios.cuantas_acciones(),
            tuneles_temporales: tuneles_temporales::cuenta(self),
            // Peticiones de agente pendientes o en curso, lo que va en vuelo
            // por la puerta sin estar en ese registro (Fase 18) y los
            // resultados de la línea de órdenes sin recoger (D502).
            agentes: self.agentes_en_trabajo(con_retenidas),
        }
    }

    /// Lo que el servidor custodia de los agentes, para `TrabajoServidor.agentes`:
    /// las peticiones pendientes o en curso del registro y, si son más, las
    /// llamadas en trámite de las conexiones de la puerta (`tareas`: las
    /// lecturas de `estado_host`, `logs`, `leer_fichero`… que no pasan por el
    /// registro). Es una cota inferior, no una suma: una llamada que espera a
    /// una petición del registro está en las dos cuentas. Sin ella, `magi
    /// servidor parar`, `estado` y la sustitución por un servidor nuevo veían
    /// `agentes = 0` con una lectura en vuelo y no preguntaban. Con
    /// `con_retenidas`, suma los resultados de la línea de órdenes que nadie ha
    /// recogido (`Peticiones::retenidas`): sostienen al servidor sin ninguna
    /// conexión, y un servidor nuevo los perdería.
    fn agentes_en_trabajo(&self, con_retenidas: bool) -> u32 {
        let en_transito: usize = self
            .puertas
            .values()
            .map(|conexion| conexion.tareas.load(std::sync::atomic::Ordering::SeqCst))
            .sum();
        let retenidas = if con_retenidas {
            self.peticiones_agentes.retenidas()
        } else {
            0
        };
        self.peticiones_agentes
            .cuenta()
            .saturating_add(retenidas)
            .max(u32::try_from(en_transito).unwrap_or(u32::MAX))
            // Y las vías libres con actividad o cerrándose (Fase 18b): un
            // servidor con una no se sustituye sin preguntar (T67).
            .saturating_add(self.libres_agentes.con_actividad())
    }

    /// ¿Tiene la puerta de agentes algo que el apagado por inactividad no debe
    /// perder? (a) Llamadas en trámite de alguna conexión (lecturas, la primera
    /// conexión en frío a un host, una espera): se pierden con el servidor. (b)
    /// Resultados terminados que `Esperar` aún puede pedir (se guardan 10
    /// minutos) de un agente que sigue conectado: el servidor nuevo no los
    /// conoce y el agente no sabría si una orden se ejecutó. Una conexión
    /// abierta sin nada de eso no mantiene vivo al servidor.
    pub fn puerta_ocupada(&self) -> bool {
        self.puertas
            .values()
            .any(|conexion| conexion.tareas.load(std::sync::atomic::Ordering::SeqCst) > 0)
            || self
                .peticiones_agentes
                .hay_guardadas_de(self.puertas.values().map(|conexion| conexion.clave))
    }
}

/// Ruta del socket del servidor.
pub fn ruta_socket(rutas: &Rutas) -> PathBuf {
    rutas.dir_runtime().join("servidor.sock")
}

/// Ruta del fichero de bloqueo del servidor.
pub fn ruta_lock(rutas: &Rutas) -> PathBuf {
    rutas.dir_runtime().join("servidor.lock")
}

// ---------------------------------------------------------------- arranque

/// Punto de entrada de `magi --servidor`: prepara directorio, lock y socket,
/// sirve a los clientes y se apaga cuando no quedan sesiones ni clientes
/// durante la gracia.
pub async fn arrancar(rutas: Rutas, config: Config) -> Result<()> {
    arrancar_con(rutas, config, android::OpcionesTermux::del_proceso()).await
}

/// Como [`arrancar`], con lo de Termux dado: `None` es el servidor del
/// escritorio; con `Some`, el wake lock, los avisos de Android y el vigilante
/// sin ventanas (Fase 17). `arrancar` le pasa lo del proceso, que solo existe
/// en Termux; las pruebas lo inyectan con unos dobles de `termux-*`, porque
/// `es_termux()` se decide una sola vez por proceso.
pub async fn arrancar_con(
    rutas: Rutas,
    config: Config,
    termux: Option<android::OpcionesTermux>,
) -> Result<()> {
    let directorio = rutas.dir_runtime();
    std::fs::create_dir_all(&directorio)
        .with_context(|| format!("creando {}", directorio.display()))?;
    std::fs::set_permissions(&directorio, std::fs::Permissions::from_mode(0o700))
        .with_context(|| "poniendo los permisos 700 del directorio de ejecución")?;

    // SIGTERM es un `Parar`: apagado limpio con sus anotaciones (3b). Se
    // registra antes de crear el socket: si la señal llegara en la ventana
    // entre el bind y el bucle, mataría el proceso con la acción por defecto
    // (el test `sigterm_para_el_servidor_limpio` lo reproduce).
    let mut terminar =
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(senal) => Some(senal),
            Err(error) => {
                warn!("no se pudo atender SIGTERM: {error}");
                None
            }
        };

    // Bloqueo exclusivo: un segundo servidor termina sin tocar el socket.
    // El `Flock` se conserva vivo hasta la salida; al caer, libera el lock.
    let fichero_lock = std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(ruta_lock(&rutas))
        .context("abriendo servidor.lock")?;
    let _bloqueo = match nix::fcntl::Flock::lock(fichero_lock, nix::fcntl::FlockArg::LockExclusiveNonblock)
    {
        Ok(bloqueo) => bloqueo,
        Err((_fichero, error)) => bail!(
            "ya hay un servidor de sesiones en marcha ({error}); usa «magi servidor estado» para verlo"
        ),
    };

    // La base de datos se abre antes de crear el socket: si es de una versión
    // más nueva de MAGI, el servidor se niega sin dejar un socket huérfano
    // (Fase 9). Con el lock en la mano no hay dos servidores migrando a la vez.
    let almacen = crate::almacen::abrir(&rutas.base_datos())
        .context("abriendo la base de datos del servidor")?;
    let lectura = Arc::new(std::sync::Mutex::new(crate::almacen::abrir(
        &rutas.base_datos(),
    )?));
    // Los temporales de una ejecución anterior interrumpida no se heredan (los
    // de edición sí: pueden tener cambios sin subir).
    sftp::preparar_temporales(&rutas);
    sftp::vaciar_temporales(&rutas);

    // Lo de Termux, antes de crear el socket: escribe para la barra el
    // `arranque` de este servidor (y sin avisos), así que un cliente que se
    // conecta en cuanto el socket existe nunca lee lo que dejó un servidor
    // anterior que murió sin borrarlo (el cliente mira ese fichero nada más
    // conectar y no sabe de quién es). Con el lock en la mano, el que hubiera
    // es de un servidor muerto.
    let termux = termux.map(|opciones| android::TermuxServidor::nuevo(opciones, &config, &rutas));

    // El socket se crea con umask 077 para que solo el usuario pueda abrirlo.
    let ruta_socket = ruta_socket(&rutas);
    let anterior = nix::sys::stat::umask(nix::sys::stat::Mode::from_bits_truncate(0o077));
    if ruta_socket.exists() {
        // Con el lock en la mano, un socket que queda es huérfano.
        std::fs::remove_file(&ruta_socket).ok();
    }
    let enlazado = UnixListener::bind(&ruta_socket);
    nix::sys::stat::umask(anterior);
    let listener = match enlazado {
        Ok(listener) => listener,
        Err(error) => {
            // Este servidor no llega a existir: lo que escribió para la barra
            // no puede quedarse diciendo que sí.
            if let Some(termux) = &termux {
                termux.barra.quitar();
            }
            return Err(error)
                .with_context(|| format!("abriendo el socket {}", ruta_socket.display()));
        }
    };
    let estado = Arc::new(tokio::sync::Mutex::new(EstadoServidor {
        rutas: rutas.clone(),
        gracia: config.servidor.gracia_apagado_seg,
        config,
        bd: lanzar_escritor_bd(almacen),
        lectura,
        sesiones: HashMap::new(),
        clientes: HashMap::new(),
        pool: Pool::default(),
        pendientes: HashMap::new(),
        siguiente_sesion_id: 1,
        siguiente_cliente_id: 1,
        vacio_desde: None,
        tx_apagar: None,
        cerrojos_conexion: HashMap::new(),
        apagando: false,
        apagado: tokio::sync::watch::channel(false).0,
        sftp: HashMap::new(),
        sftp_cerrojos: HashMap::new(),
        transferencias: transferencias::Cola::default(),
        difusion_cola: difusion::DifusionCola::default(),
        tx_cola: None,
        tuneles: HashMap::new(),
        ejecuciones: ejecuciones::Ejecuciones::default(),
        reenvios: Arc::new(crate::conexion::reenvios::Reenvios::default()),
        tuneles_parados: std::collections::HashSet::new(),
        escritorios: escritorios::Escritorios::nuevo(),
        servicios: servicios::Servicios::default(),
        servicios_tx: HashMap::new(),
        escrituras: escritura_varios::Escrituras::default(),
        tuneles_temporales: tuneles_temporales::Temporales::default(),
        capturas_en_vuelo: std::collections::HashSet::new(),
        difusion_sesiones: difusion::DifusionSesiones::default(),
        persistentes: sesiones_persistentes::Persistentes::default(),
        termux: termux.clone(),
        puertas: HashMap::new(),
        puerta_control: Arc::new(puerta::ControlPuerta::default()),
        puerta_fallos: HashMap::new(),
        peticiones_agentes: puerta_peticiones::Peticiones::default(),
        modos_agentes: puerta::InstantaneaModos::default(),
        libres_agentes: puerta_libre::Libres::default(),
        shell_no_soportado: HashMap::new(),
        marcas_sudo_ultima: Some(Vec::new()),
        marcas_propias_ultima: None,
        marcas_sync_desde: None,
        marcas_sync_en_curso: false,
        aviso_formato_nuevo_dado: false,
    }));

    // La puerta para agentes (Fase 18): su socket propio, después del de
    // siempre. Si no puede crearse, el servidor sigue sin ella.
    let listener_puerta = puerta::preparar(&rutas);

    let (tx_cola, rx_cola) = mpsc::unbounded_channel::<()>();
    estado.lock().await.tx_cola = Some(tx_cola);

    let (tx_apagar, mut rx_apagar) = mpsc::unbounded_channel::<()>();
    estado.lock().await.tx_apagar = Some(tx_apagar);

    // Registro de arranque con la BD ya abierta.
    if let Err(error) = anotar(
        &estado,
        crate::registro::SERVIDOR_ARRANCADO,
        "servidor de sesiones en marcha",
    )
    .await
    {
        warn!("no se pudo anotar el arranque: {error}");
    }
    info!(socket = %ruta_socket.display(), "servidor arrancado");

    // Los ficheros de estado de la vía libre y las retenciones se leen antes
    // de aceptar clientes: una ventana que conecta justo al arrancar ya los ve
    // en su `Bienvenida` (Fase 18c).
    puerta_libre::recuperar_al_arrancar(&estado).await;
    // Revisoras de inactividad (servidor) y de vencimiento (pool y canales SFTP).
    tokio::spawn(revisar_inactividad(estado.clone()));
    tokio::spawn(revisar_pool(estado.clone()));
    tokio::spawn(sftp::revisar(estado.clone()));
    tokio::spawn(revisar_cola(estado.clone()));
    tokio::spawn(transferencias::supervisor(estado.clone(), rx_cola));
    tokio::spawn(tuneles::revisar(estado.clone()));
    tokio::spawn(sesiones_persistentes::revisar(estado.clone()));
    tokio::spawn(escritura_varios::revisar(estado.clone()));
    tokio::spawn(tuneles_temporales::revisar(estado.clone()));
    tokio::spawn(revisar_sesiones(estado.clone()));
    tokio::spawn(ejecuciones::revisar(estado.clone()));
    tokio::spawn(escritorios::revisar(estado.clone()));
    tokio::spawn(puerta_peticiones::revisar(estado.clone()));
    // La puerta (Fase 18b): `AgentesConectados` agrupado y la relectura de los
    // modos cada 30 s.
    tokio::spawn(puerta::revisar(estado.clone()));
    // La vía libre (Fase 18b): la recuperación de los ficheros de estado, los
    // temporizadores, la conciliación y la difusión de `LibreAgentes`.
    tokio::spawn(puerta_libre::revisar(estado.clone()));
    // Marcas de sudo (Fase 25): difusión a las ventanas y pasada de
    // sincronización sin ventanas cuando cambian las propias.
    tokio::spawn(marcas_sudo::revisar(estado.clone()));
    if termux.is_some() {
        tokio::spawn(android::reconciliar(estado.clone()));
        // Los avisos de Android de las peticiones de agente (Fase 18).
        tokio::spawn(puerta_peticiones::revisar_termux(estado.clone()));
    }
    if let Some(avisos) = estado.lock().await.escritorios.tomar_avisos() {
        tokio::spawn(escritorios::bucle_avisos(estado.clone(), avisos));
    }

    loop {
        tokio::select! {
            _ = rx_apagar.recv() => break,
            _ = esperar_senal(&mut terminar) => {
                info!("SIGTERM recibido: apagado limpio");
                apagar_limpio(&estado).await;
                break;
            }
            aceptado = listener.accept() => match aceptado {
                Ok((stream, _)) => {
                    let estado_tarea = estado.clone();
                    tokio::spawn(tarea_conexion(stream, estado_tarea));
                }
                Err(error) => {
                    warn!("error aceptando un cliente: {error}");
                    // Sin descriptores (EMFILE) `accept` falla al instante y
                    // sin esta espera el bucle giraría en caliente.
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            },
            aceptado = puerta::aceptar(&listener_puerta) => match aceptado {
                Ok((stream, _)) => {
                    tokio::spawn(puerta::tarea_conexion(stream, estado.clone()));
                }
                Err(error) => warn!("error aceptando una conexión de la puerta: {error}"),
            },
        }
    }

    // Salida: socket y lock fuera, aviso anotado y la base de datos cerrada
    // con todo lo pendiente escrito.
    //
    // Termux: el fichero de estado de la barra se quita ANTES que el socket y el
    // lock (corrección de cierre A4). Quitar el lock deja entrar a un servidor
    // nuevo, que escribe su propio fichero `servidor`: si el viejo lo quitara
    // después, borraría el del nuevo y la barra perdería su `arranque`.
    if let Some(termux) = &termux {
        termux.barra.quitar();
    }
    let _ = std::fs::remove_file(&ruta_socket);
    // La puerta de los agentes: sus conexiones, su socket y su directorio, con
    // el lock todavía en la mano (un servidor nuevo no puede haberlos creado).
    puerta::cerrar(&estado, &rutas).await;
    let _ = std::fs::remove_file(ruta_lock(&rutas));
    let detalle = "servidor detenido";
    if let Err(error) = anotar(&estado, crate::registro::SERVIDOR_DETENIDO, detalle).await {
        warn!("no se pudo anotar la parada: {error}");
    }
    cerrar_escritor(&estado).await;
    info!("{detalle}");
    Ok(())
}

/// Espera a la señal si se pudo registrar; si no, nunca termina.
async fn esperar_senal(senal: &mut Option<tokio::signal::unix::Signal>) {
    match senal {
        Some(senal) => {
            senal.recv().await;
        }
        None => std::future::pending::<()>().await,
    }
}

/// Anota un evento del servidor en `REGISTRO` a través del escritor.
async fn anotar(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    tipo: &str,
    detalle: &str,
) -> Result<(), String> {
    // Se usa el canal; el hilo de la BD valida el tipo igual que `registro::anotar`.
    let bd = estado.lock().await.bd.clone();
    bd.send(OrdenBd::Anotar {
        tipo: tipo.to_string(),
        host_id: None,
        identidad_id: None,
        detalle: detalle.to_string(),
        resultado: ResultadoRegistro::Ok,
    })
    .map_err(|_| "el escritor de la base de datos no está".to_string())
}

/// Espera a que el escritor confirme todo lo encolado hasta ahora. Se llama
/// **sin** el mutex del estado tomado. Si no contesta en plazo se sigue igual
/// (el efecto remoto ya se ha producido) avisando en el log.
pub(crate) async fn confirmar_escritura(estado: &Arc<tokio::sync::Mutex<EstadoServidor>>) -> bool {
    let bd = estado.lock().await.bd.clone();
    let (tx, rx) = tokio::sync::oneshot::channel();
    if bd.send(OrdenBd::Barrera(tx)).is_err() {
        return false;
    }
    match tokio::time::timeout(PLAZO_ESCRITURA, rx).await {
        Ok(Ok(())) => true,
        _ => {
            warn!("el escritor de la base de datos no confirmó a tiempo");
            false
        }
    }
}

/// Cierra la base de datos del escritor esperando a que vacíe su cola.
async fn cerrar_escritor(estado: &Arc<tokio::sync::Mutex<EstadoServidor>>) {
    let bd = estado.lock().await.bd.clone();
    let (tx, rx) = tokio::sync::oneshot::channel();
    if bd.send(OrdenBd::Terminar(tx)).is_err() {
        return;
    }
    if tokio::time::timeout(Duration::from_secs(5), rx)
        .await
        .is_err()
    {
        warn!("la base de datos del servidor no se cerró a tiempo");
    }
}

/// Hilo con la única `Connection` de escritura del proceso servidor.
fn lanzar_escritor_bd(almacen: Almacen) -> std::sync::mpsc::Sender<OrdenBd> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut confirmar_cierre = None;
        while let Ok(orden) = rx.recv() {
            match orden {
                OrdenBd::Barrera(listo) => {
                    let _ = listo.send(());
                }
                OrdenBd::Terminar(listo) => {
                    confirmar_cierre = Some(listo);
                    break;
                }
                orden => {
                    if let Err(error) = ejecutar_orden_bd(almacen.conexion(), orden) {
                        warn!("no se pudo escribir en la base de datos: {error}");
                    }
                }
            }
        }
        if let Err(error) = almacen.cerrar() {
            warn!("no se pudo cerrar la base de datos del servidor: {error}");
        }
        if let Some(listo) = confirmar_cierre {
            let _ = listo.send(());
        }
    });
    tx
}

fn ejecutar_orden_bd(conexion: &rusqlite::Connection, orden: OrdenBd) -> Result<()> {
    match orden {
        OrdenBd::Anotar {
            tipo,
            host_id,
            identidad_id,
            detalle,
            resultado,
        } => {
            match crate::registro::anotar(
                conexion,
                &tipo,
                host_id,
                identidad_id,
                &detalle,
                resultado,
            ) {
                // El host se borró mientras tanto (una ejecución en curso, una
                // sesión que se cierra): la fila se guarda sin host, con el
                // nombre en el detalle, en vez de perderse.
                Err(error) if host_id.is_some() && es_fallo_de_clave_ajena(&error) => {
                    crate::registro::anotar(
                        conexion,
                        &tipo,
                        None,
                        identidad_id,
                        &detalle,
                        resultado,
                    )
                }
                otro => otro,
            }
        }
        OrdenBd::MarcarConexion { host_id } => {
            crate::almacen::hosts::marcar_conexion(conexion, host_id)
        }
        OrdenBd::MarcarEstado { host_id, estado } => {
            crate::almacen::hosts::marcar_estado(conexion, host_id, estado)
        }
        OrdenBd::ResultadoDeliberacion {
            deliberacion_id,
            resultado,
        } => crate::almacen::deliberaciones::fijar_resultado_ejecucion(
            conexion,
            deliberacion_id,
            resultado,
        )
        .map(|_| ()),
        OrdenBd::ResultadoSincronizacion {
            sincronizacion_id,
            resultado,
        } => crate::almacen::sincronizaciones::fijar_resultado(
            conexion,
            sincronizacion_id,
            resultado,
        ),
        OrdenBd::Barrera(listo) | OrdenBd::Terminar(listo) => {
            let _ = listo.send(());
            Ok(())
        }
    }
}

/// ¿Falló la escritura por una clave ajena (una fila que ya no existe)?
fn es_fallo_de_clave_ajena(error: &anyhow::Error) -> bool {
    error
        .downcast_ref::<rusqlite::Error>()
        .is_some_and(|error| {
            matches!(
                error,
                rusqlite::Error::SqliteFailure(fallo, _)
                    if fallo.extended_code == rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY
            )
        })
}

/// Apaga el servidor si no hay clientes ni sesiones durante la gracia. Las
/// transferencias en curso cuentan: cerrar la última ventana no puede dejar a
/// medias una copia que el usuario encargó. Y un túnel levantado también:
/// apagarse lo tiraría sin que nadie lo haya pedido. Y la puerta de agentes: una
/// llamada suya en vuelo o un resultado que un agente conectado aún puede pedir
/// con `Esperar` (`EstadoServidor::puerta_ocupada`); una conexión abierta sin más
/// no cuenta.
async fn revisar_inactividad(estado: Arc<tokio::sync::Mutex<EstadoServidor>>) {
    let gracia = Duration::from_secs(estado.lock().await.gracia);
    loop {
        tokio::time::sleep(Duration::from_secs(1)).await;
        // Termux: el conductor del wake lock quiere saber si hay trabajo, que
        // no es lo mismo que `ocupado` (cuenta ventanas): `TrabajoServidor` no
        // vacío, sin contar las pestañas caídas (una pestaña muerta que el
        // usuario no ha cerrado no puede tener el móvil despierto para
        // siempre). Solo informa; cuándo se apaga el servidor no cambia.
        let mut wake_lock = None;
        let apagar = {
            let mut estado_bloqueado = estado.lock().await;
            if let Some(termux) = &estado_bloqueado.termux {
                wake_lock = Some((
                    Arc::clone(&termux.wake_lock),
                    !estado_bloqueado.trabajo_vivo().vacio(),
                ));
            }
            let ocupado = !estado_bloqueado.clientes.is_empty()
                || !estado_bloqueado.sesiones.is_empty()
                || estado_bloqueado.escritorios.cuenta() > 0
                || estado_bloqueado.transferencias.hay_vivas()
                || tuneles::hay_activos(&estado_bloqueado)
                || estado_bloqueado.ejecuciones.hay_en_curso()
                || estado_bloqueado.servicios.hay_acciones()
                // Una petición de agente pendiente o en curso no se pierde por
                // inactividad (caduca sola o la resuelve la persona).
                || estado_bloqueado.peticiones_agentes.hay_vivas()
                // Tampoco una llamada de la puerta en vuelo ni un resultado que
                // un agente conectado aún puede pedir con `Esperar`.
                || estado_bloqueado.puerta_ocupada()
                // Ni una vía libre con actividad o cerrándose (Fase 18b): su
                // foto de después y su resumen.
                || estado_bloqueado.libres_agentes.mantiene_vivo();
            if !ocupado {
                match estado_bloqueado.vacio_desde {
                    None => {
                        estado_bloqueado.vacio_desde = Some(std::time::Instant::now());
                        false
                    }
                    Some(desde) => desde.elapsed() >= gracia,
                }
            } else {
                estado_bloqueado.vacio_desde = None;
                false
            }
        };
        if let Some((wake_lock, hay_trabajo)) = wake_lock {
            wake_lock.alimentar(hay_trabajo);
        }
        if apagar {
            apagar_limpio(&estado).await;
            return;
        }
    }
}

/// Difunde la cola cuando toca (como mucho cuatro veces por segundo para el
/// progreso, de inmediato en cada cambio de estado) y purga las terminadas que
/// ya han cumplido su hora.
async fn revisar_cola(estado: Arc<tokio::sync::Mutex<EstadoServidor>>) {
    loop {
        // Un cambio de estado no espera al ritmo: se mira enseguida. El
        // progreso, en cambio, sale como mucho cuatro veces por segundo.
        let espera = {
            let estado_bloqueado = estado.lock().await;
            if estado_bloqueado.difusion_cola.inmediato {
                difusion::ESPERA_INMEDIATA
            } else {
                difusion::RITMO_COLA
            }
        };
        tokio::time::sleep(espera).await;
        let mut estado_bloqueado = estado.lock().await;
        if estado_bloqueado
            .transferencias
            .purgar_caducadas(crate::modelo::fecha_ahora_epoca())
            > 0
        {
            // Lo que desaparece de la cola también hay que decirlo: si no, las
            // ventanas seguirían enseñando lo purgado.
            estado_bloqueado.difusion_cola.marcar(false);
        }
        if !estado_bloqueado
            .difusion_cola
            .toca(std::time::Instant::now())
        {
            continue;
        }
        let lista = estado_bloqueado.transferencias.info();
        difusion::difundir(
            &estado_bloqueado.clientes,
            MensajeServidor::Transferencias { lista },
        );
    }
}

/// Difunde la lista de sesiones cuando hay cambios cosméticos pendientes
/// (título o aviso), como mucho una vez por segundo: un programa que cambia el
/// título a menudo no puede provocar una tormenta de listas completas.
async fn revisar_sesiones(estado: Arc<tokio::sync::Mutex<EstadoServidor>>) {
    loop {
        tokio::time::sleep(difusion::RITMO_SESIONES / 4).await;
        let mut estado_bloqueado = estado.lock().await;
        if estado_bloqueado
            .difusion_sesiones
            .toca(std::time::Instant::now())
        {
            sesiones::difundir_lista(&mut estado_bloqueado);
        }
    }
}

/// Cierra las conexiones del pool que agotaron su gracia sin canales.
async fn revisar_pool(estado: Arc<tokio::sync::Mutex<EstadoServidor>>) {
    loop {
        tokio::time::sleep(Duration::from_secs(5)).await;
        let vencidas = estado.lock().await.pool.recoger_vencidas();
        for (_, handle, saltos) in vencidas {
            conexiones::desconectar(handle, saltos).await;
        }
    }
}

/// Apagado con limpieza (por `Parar`, `SIGTERM` o inactividad). Primero todo
/// lo que anota o marca, sin tocar la red: túneles retirados con su cierre,
/// sesiones cerradas con el suyo, transferencias abortadas. Luego, hasta
/// `PLAZO_LIMPIEZAS`, las limpiezas remotas que acaba de soltar lo cancelado
/// (D505), y el pool vaciado. Después, con plazo y en paralelo, lo que habla
/// con los hosts. Quien lo pida con otro ya en curso espera a que ese termine.
async fn apagar_limpio(estado: &Arc<tokio::sync::Mutex<EstadoServidor>>) {
    let en_curso = {
        let mut estado_bloqueado = estado.lock().await;
        if estado_bloqueado.apagando {
            Some(estado_bloqueado.apagado.subscribe())
        } else {
            estado_bloqueado.apagando = true;
            None
        }
    };
    if let Some(mut terminado) = en_curso {
        let _ = tokio::time::timeout(
            PLAZO_APAGADO + limpiezas::PLAZO_LIMPIEZAS + Duration::from_secs(2),
            terminado.wait_for(|listo| *listo),
        )
        .await;
        return;
    }

    // Fase 1: anotaciones y estado, sin red.
    ejecuciones::cancelar_todas_al_apagar(estado).await;
    servicios::apagar(estado).await;
    // La escritura en varios muere con las ventanas; los túneles temporales,
    // con el servidor (§3.7). Los dos se anotan antes de soltar la red.
    escritura_varios::apagar(estado).await;
    tuneles_temporales::apagar(estado).await;
    // Las peticiones de agentes que quedan (pendientes y en curso) se cancelan
    // y se anotan antes de soltar la red. Después, la vía libre: suelta las
    // contraseñas y vuelca sus ficheros (no cierra las vías vigentes, §7.12).
    puerta_peticiones::apagar(&mut *estado.lock().await);
    puerta_libre::apagar(&mut *estado.lock().await);
    let tuneles = tuneles::retirar_todos(estado, "el servidor se apaga").await;
    let (rutas, recursos_escritorios) = {
        let mut estado_bloqueado = estado.lock().await;
        let bd = estado_bloqueado.bd.clone();
        for (_, sesion) in estado_bloqueado.sesiones.drain() {
            // Cada sesión anota su cierre aquí: su tarea ya no la encontrará.
            sesion.cancelar_apertura.cancel();
            let abriendo = sesion.estado == crate::protocolo::EstadoSesionRemota::Abriendo;
            let _ = bd.send(OrdenBd::Anotar {
                tipo: if abriendo {
                    crate::registro::CONEXION_FALLIDA.to_string()
                } else {
                    crate::registro::SESION_CERRADA.to_string()
                },
                host_id: Some(sesion.host_id),
                identidad_id: None,
                detalle: "el servidor se apaga".to_string(),
                resultado: if abriendo {
                    ResultadoRegistro::Error
                } else {
                    ResultadoRegistro::Ok
                },
            });
            let _ = sesion.tx_comandos.send(ComandoSesion::Cerrar);
        }
        // Una transferencia en curso se queda sin canal: pasa a error y el
        // motor borra su parcial. Su cierre (REGISTRO, `ultimo_resultado`,
        // deliberación) sale aquí: el motor ya no llegará a hacerlo.
        for cierre in estado_bloqueado
            .transferencias
            .abortar_todas("servidor detenido")
        {
            transferencias::emitir_cierre(&bd, cierre);
        }
        estado_bloqueado.pendientes.clear();
        // Primero las sesiones de escritorio (con su difusión de lista vacía)
        // y después se sueltan las ventanas.
        let bd_escritorios = estado_bloqueado.bd.clone();
        let recursos_escritorios = estado_bloqueado
            .escritorios
            .preparar_apagado(&bd_escritorios);
        escritorios::difundir_lista(&mut estado_bloqueado);
        estado_bloqueado.clientes.clear();
        estado_bloqueado.servicios_tx.clear();
        // Las conexiones de la puerta (Fase 18): se cancelan sus peticiones en
        // vuelo y se cierran, como las de las ventanas.
        puerta::cerrar_conexiones(&mut estado_bloqueado);
        (estado_bloqueado.rutas.clone(), recursos_escritorios)
    };
    // Lo que se acaba de cancelar suelta sus guardas, y las limpiezas que
    // lanzan (el temporal de una escritura de agente, un canal, una conexión
    // tomada) necesitan el pool y los canales SFTP: se esperan, como mucho
    // `PLAZO_LIMPIEZAS`, antes de vaciarlo y cerrarlos. Sin el estado bloqueado:
    // alguna lo necesita para soltar su conexión.
    if !limpiezas::esperar(limpiezas::PLAZO_LIMPIEZAS).await {
        warn!("el apagado no esperó a todas las limpiezas remotas pendientes");
    }
    let conexiones = estado.lock().await.pool.vaciar();

    // Fase 2: la red, en paralelo y con plazo total. Lo de Termux (retirar los
    // avisos de Android y soltar el wake lock) corre a la vez, cada cosa con
    // el plazo de su orden más 3 s: no alarga el apagado más que eso.
    let cierre_termux = {
        let estado = estado.clone();
        tokio::spawn(async move {
            // Los avisos de Android de las peticiones de agente (ya canceladas)
            // se retiran a la vez que los de las sesiones.
            tokio::join!(
                android::terminar(&estado),
                puerta_peticiones::retirar_avisos_al_apagar(&estado)
            );
        })
    };
    let red = async {
        let mut tareas: Vec<tokio::task::JoinHandle<()>> = tuneles
            .into_iter()
            .map(|tunel| tokio::spawn(tuneles::cerrar_retirado(tunel)))
            .collect();
        tareas.push(tokio::spawn(escritorios::cerrar_recursos(
            recursos_escritorios,
        )));
        sftp::cerrar_todos(estado).await;
        tareas.extend(
            conexiones
                .into_iter()
                .map(|(handle, saltos)| tokio::spawn(conexiones::desconectar(handle, saltos))),
        );
        for tarea in tareas {
            let _ = tarea.await;
        }
    };
    if tokio::time::timeout(PLAZO_APAGADO, red).await.is_err() {
        warn!("el apagado no cerró todas las conexiones en plazo; se sale igualmente");
    }
    let _ = cierre_termux.await;
    // Los temporales no sobreviven al servidor.
    sftp::vaciar_temporales(&rutas);
    let mut estado_bloqueado = estado.lock().await;
    let _ = estado_bloqueado.apagado.send(true);
    if let Some(tx_apagar) = estado_bloqueado.tx_apagar.take() {
        let _ = tx_apagar.send(());
    }
}

// ---------------------------------------------------------------- clientes

/// Vida de una conexión de cliente: saludo versionado, bucle de lectura y
/// limpieza al desconectar.
async fn tarea_conexion(stream: UnixStream, estado: Arc<tokio::sync::Mutex<EstadoServidor>>) {
    let (lectura, escritura) = stream.into_split();
    let mut entrada = FramedRead::new(lectura, crate::protocolo::codec());
    let (tx_escritura, pendientes) = cliente_remoto::lanzar_escritura(escritura);

    // Saludo: el primer mensaje debe ser `Hola` con la versión correcta.
    let saludo = match tokio::time::timeout(Duration::from_secs(10), entrada.next()).await {
        Ok(Some(Ok(linea))) => decodificar::<MensajeCliente>(&linea),
        _ => return,
    };
    // `interactiva` (v12) decide a quién se entrega un resumen de la vía libre
    // guardado: solo a una ventana de la TUI.
    let (pid_cliente, interactiva) = match saludo {
        Ok(MensajeCliente::Hola {
            version,
            pid,
            interactiva,
        }) if version == VERSION_PROTOCOLO => (pid, interactiva),
        Ok(MensajeCliente::Hola { version, .. }) => {
            info!("un cliente v{version} no coopera con este servidor v{VERSION_PROTOCOLO}");
            // El cliente recibe la versión del servidor (protocolo y app): es
            // lo que le permite decir si el que se quedó atrás es él o el
            // servidor. También lo que custodia ahora mismo, contado del
            // estado real, para que decida si puede sustituirlo sin perder
            // nada (Fase 9, §5.2). `clientes` son las ventanas adjuntas además
            // de la que pregunta: esta todavía no está registrada.
            let (clientes, trabajo) = {
                let estado_bloqueado = estado.lock().await;
                (
                    estado_bloqueado.clientes.len() as u32,
                    estado_bloqueado.trabajo(),
                )
            };
            let _ = enviar_linea(
                &tx_escritura,
                MensajeServidor::VersionIncompatible {
                    version: VERSION_PROTOCOLO,
                    pid: Some(std::process::id()),
                    version_app: Some(env!("CARGO_PKG_VERSION").to_string()),
                    clientes: Some(clientes),
                    trabajo: Some(trabajo),
                },
            );
            return;
        }
        _ => {
            let _ = enviar_linea(
                &tx_escritura,
                MensajeServidor::Error {
                    mensaje: "se esperaba el saludo Hola".to_string(),
                    peticion_id: None,
                },
            );
            return;
        }
    };

    // Cliente admitido: registro y bienvenida con el estado del servidor, en
    // el mismo bloqueo. Si la `Bienvenida` saliera en otro, una difusión de
    // lista completa (otra ventana que se cierra, el vigilante...) podría
    // colarse entre el registro y ella, y el cliente la tomaría por una
    // respuesta inesperada al saludo. La cola hacia el socket no está acotada:
    // enviar con el bloqueo tomado no espera nunca.
    let cliente_id = {
        let mut estado_bloqueado = estado.lock().await;
        let cliente_id = estado_bloqueado.siguiente_cliente_id;
        estado_bloqueado.siguiente_cliente_id += 1;
        estado_bloqueado.clientes.insert(
            cliente_id,
            ClienteRemoto::nuevo(
                cliente_id,
                VERSION_PROTOCOLO,
                pid_cliente,
                interactiva,
                tx_escritura.clone(),
                pendientes,
            ),
        );
        enviar_bienvenida(&mut estado_bloqueado, cliente_id);
        cliente_id
    };
    info!(cliente = cliente_id, pid = pid_cliente, "cliente conectado");

    // Bucle de mensajes: un mensaje desconocido o mal formado cierra solo a
    // este cliente, nunca el servidor.
    let mut seguir = true;
    while seguir {
        let linea = match entrada.next().await {
            Some(Ok(linea)) => linea,
            _ => break,
        };
        match decodificar::<MensajeCliente>(&linea) {
            Ok(mensaje) => {
                seguir = manejar_mensaje(&estado, cliente_id, mensaje).await;
            }
            Err(motivo) => {
                let _ = enviar_linea(
                    &tx_escritura,
                    MensajeServidor::Error {
                        mensaje: format!("mensaje no válido: {motivo}"),
                        peticion_id: None,
                    },
                );
                break;
            }
        }
    }
    info!(cliente = cliente_id, "cliente desconectado");
    limpiar_cliente(&estado, cliente_id).await;
}

fn enviar_linea(tx: &mpsc::UnboundedSender<MensajeServidor>, mensaje: MensajeServidor) -> bool {
    tx.send(mensaje).is_ok()
}

/// Encola un mensaje de la vista Servicios en la cola serial de su cliente,
/// creando el worker de esa ventana si es el primero. El worker procesa en
/// orden y para en cuanto la ventana deja de estar conectada (M1).
async fn encolar_servicios(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    mensaje: MensajeCliente,
) {
    let (tx, nueva) = {
        let mut estado_bloqueado = estado.lock().await;
        match estado_bloqueado.servicios_tx.get(&cliente_id) {
            Some(tx) => (tx.clone(), None),
            None => {
                let (tx, rx) = mpsc::unbounded_channel();
                estado_bloqueado.servicios_tx.insert(cliente_id, tx.clone());
                (tx, Some(rx))
            }
        }
    };
    if let Some(mut rx) = nueva {
        let estado_worker = estado.clone();
        tokio::spawn(async move {
            while let Some(mensaje) = rx.recv().await {
                let conectado = estado_worker
                    .lock()
                    .await
                    .clientes
                    .contains_key(&cliente_id);
                if !conectado {
                    break;
                }
                servicios::manejar(&estado_worker, cliente_id, mensaje).await;
            }
        });
    }
    let _ = tx.send(mensaje);
}

/// `Bienvenida` con la versión, el pid del servidor, las sesiones vivas y la
/// cola de transferencias (para que una ventana nueva la vea entera). Se manda
/// con el mismo bloqueo del estado que registra al cliente: ninguna difusión
/// puede adelantarla, y es síncrona a propósito para que no pueda volver a
/// separarse del registro con un `await`.
fn enviar_bienvenida(estado_bloqueado: &mut EstadoServidor, cliente_id: u32) {
    // La actividad de los agentes (Fase 18) se calcula antes de tomar al
    // cliente: poda lo que pasó su hora.
    let actividad_agentes = estado_bloqueado.peticiones_agentes.lista_actividad();
    let conectados = puerta::conectados(estado_bloqueado);
    // Las vías libres (Fase 18b) y, solo para una ventana de la TUI, los
    // resúmenes guardados, que se le entregan a ella (dejan de estar
    // pendientes). Se toman antes que al cliente: los resúmenes se sacan de la
    // memoria del servidor.
    let interactiva = estado_bloqueado
        .clientes
        .get(&cliente_id)
        .is_some_and(|cliente| cliente.interactiva);
    let (libres, resumenes) = estado_bloqueado
        .libres_agentes
        .para_ventana_nueva(interactiva);
    let retenciones = estado_bloqueado.libres_agentes.retenciones_para_ventana();
    let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) else {
        return;
    };
    let mensaje = MensajeServidor::Bienvenida {
        version: VERSION_PROTOCOLO,
        version_app: env!("CARGO_PKG_VERSION").to_string(),
        pid: std::process::id(),
        cliente_id,
        clientes: estado_bloqueado.clientes.len() as u32,
        sesiones: sesiones::lista(&estado_bloqueado.sesiones),
        transferencias: estado_bloqueado.transferencias.info(),
        tuneles: tuneles::lista(estado_bloqueado),
        ejecuciones: estado_bloqueado.ejecuciones.info(),
        acciones_servicio: estado_bloqueado.servicios.acciones(),
        tuneles_temporales: tuneles_temporales::lista(estado_bloqueado),
        peticiones_agente: estado_bloqueado.peticiones_agentes.lista(),
    };
    difusion::enviar(cliente, mensaje);
    // Las vías libres (v12), si hay alguna, van ANTES que los conectados y a
    // toda ventana, también a las órdenes de línea de órdenes: `magi agentes`
    // deja de leer al llegar `AgentesConectados`, así que lo que llegue antes es
    // lo que sabe (sin `LibreAgentes` antes, no hay ninguna).
    if let Some(lista) = libres {
        difusion::enviar(cliente, MensajeServidor::LibreAgentes { lista });
    }
    // Las retenciones de sudo (v13): lista completa, también vacía, antes de
    // los conectados para que `magi agentes` las lea al llegar a ese mensaje.
    difusion::enviar(
        cliente,
        MensajeServidor::RetencionesSudo { lista: retenciones },
    );
    // Las marcas de sudo de otros equipos (v14): lista completa, antes de los
    // conectados, como las retenciones.
    difusion::enviar(
        cliente,
        MensajeServidor::MarcasSudo {
            lista: marcas_sudo::listar_info(estado_bloqueado),
        },
    );
    // Las conexiones de la puerta (v12) van siempre detrás de la Bienvenida
    // (y de las vías libres), aunque no haya ninguna, en este mismo bloqueo:
    // quien las espera (la vista Agentes, `magi agentes`) sabe que llegan y no
    // tiene que adivinar cuándo.
    difusion::enviar(
        cliente,
        MensajeServidor::AgentesConectados { lista: conectados },
    );
    // Los resúmenes de la vía libre guardados, detrás (solo a una ventana de la
    // TUI: `para_ventana_nueva` no los da a las demás).
    for resumen in resumenes {
        difusion::enviar(cliente, MensajeServidor::ResumenLibre(resumen));
    }
    // La actividad de los agentes va detrás de la Bienvenida, en el mismo
    // bloqueo, cuando hay alguna (otra difusión completa, T27).
    if !actividad_agentes.is_empty() {
        difusion::enviar(
            cliente,
            MensajeServidor::ActividadAgentes {
                lista: actividad_agentes,
            },
        );
    }
    // La lista de escritorios va detrás de la Bienvenida cuando hay alguna
    // sesión: es una difusión completa más, como la de sesiones (T27). Sin
    // escritorios no se manda nada: la ventana arranca con la lista vacía.
    let lista = estado_bloqueado.escritorios.lista();
    if !lista.is_empty() {
        difusion::enviar(cliente, MensajeServidor::Escritorios { lista });
    }
    // Y la de sesiones persistentes (Fase 16), si el vigilante ya sabe algo:
    // otra difusión completa (T27), detrás de la de escritorios.
    if let Some(lista) = sesiones_persistentes::lista_para_ventana_nueva(estado_bloqueado) {
        difusion::enviar(cliente, MensajeServidor::SesionesPersistentes { lista });
    }
    // La lista guardada puede ser de hace horas (la de cuando se fue la última
    // ventana): el vigilante la renueva enseguida y la difunde aunque no cambie
    // nada, y el cliente no avisa con lo anterior a su conexión (D368).
    sesiones_persistentes::ventana_conectada(estado_bloqueado);
}

/// Despacha un mensaje de un cliente; devuelve si la conexión continúa.
async fn manejar_mensaje(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    mensaje: MensajeCliente,
) -> bool {
    match mensaje {
        MensajeCliente::AbrirSesion {
            host_id,
            cols,
            filas,
            comandos_iniciales,
            orden,
            tmux,
        } => {
            abrir_sesion(
                estado,
                cliente_id,
                host_id,
                cols,
                filas,
                comandos_iniciales,
                orden,
                tmux,
            )
            .await;
        }
        MensajeCliente::Adjuntar {
            sesion_id,
            cols,
            filas,
            colores,
        } => {
            adjuntar(
                estado,
                cliente_id,
                sesion_id,
                Tamano { cols, filas },
                colores,
            )
            .await;
        }
        MensajeCliente::Desadjuntar { sesion_id } => {
            desadjuntar(estado, cliente_id, sesion_id).await;
        }
        MensajeCliente::Teclas { sesion_id, bytes } => {
            let mut estado_bloqueado = estado.lock().await;
            let termux = estado_bloqueado.termux.clone();
            if let Some(sesion) = estado_bloqueado.sesiones.get_mut(&sesion_id) {
                if sesion.adjuntos.contains_key(&cliente_id) {
                    let _ = sesion.tx_comandos.send(ComandoSesion::Teclas(bytes));
                    // Escribir en la pestaña es atenderla: el aviso de Android
                    // se retira (D379, y con el foco poco fiable es lo único
                    // que lo quita).
                    if sesion.atendida() {
                        if let Some(termux) = termux {
                            termux.despertar_avisos();
                        }
                    }
                } else {
                    warn!(sesion = sesion_id, "teclas de un cliente no adjunto");
                }
            }
        }
        MensajeCliente::Redimensionar {
            sesion_id,
            cols,
            filas,
        } => {
            redimensionar_adjunto(estado, cliente_id, sesion_id, Tamano { cols, filas }).await;
        }
        MensajeCliente::Cerrar { sesion_id } => {
            cerrar_sesion(estado, cliente_id, sesion_id).await;
        }
        // `compartir`: volver a una pestaña de tmux soltada sin soltar a los
        // demás (Fase 16).
        MensajeCliente::Reconectar {
            sesion_id,
            compartir,
        } => {
            reconectar(estado, cliente_id, sesion_id, compartir).await;
        }
        MensajeCliente::DecisionHuella {
            sesion_id,
            decision,
        } => {
            sesiones::resolver_decision(
                estado,
                sesion_id,
                cliente_id,
                DecisionDialogo::Huella(decision),
            )
            .await;
        }
        MensajeCliente::Frase { sesion_id, frase } => {
            sesiones::resolver_decision(
                estado,
                sesion_id,
                cliente_id,
                DecisionDialogo::Frase(frase),
            )
            .await;
        }
        MensajeCliente::Contrasena {
            sesion_id,
            contrasena,
            recordar,
        } => {
            sesiones::resolver_decision(
                estado,
                sesion_id,
                cliente_id,
                DecisionDialogo::Contrasena(contrasena, recordar),
            )
            .await;
        }
        // El sondeo por la conexión viva va a su propia tarea: un host lento
        // no puede parar el bucle de lectura de este cliente.
        MensajeCliente::Ejecutar {
            host_id,
            comando,
            peticion_id,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                ejecutar(&estado_tarea, cliente_id, host_id, &comando, peticion_id).await;
            });
        }
        // Un túnel puede tardar en levantarse (abrir la conexión, pedir el
        // reenvío, los diálogos de siempre), así que va a una tarea propia: el
        // bucle de lectura de este cliente no puede quedarse esperando.
        MensajeCliente::ActivarTunel {
            tunel_id,
            peticion_id,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                activar_tunel(&estado_tarea, cliente_id, tunel_id, peticion_id).await;
            });
        }
        MensajeCliente::PararTunel {
            tunel_id,
            peticion_id,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                parar_tunel(&estado_tarea, cliente_id, tunel_id, peticion_id).await;
            });
        }
        MensajeCliente::RelanzarTunel {
            tunel_id,
            peticion_id,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                relanzar_tunel(&estado_tarea, cliente_id, tunel_id, peticion_id).await;
            });
        }
        MensajeCliente::RecargarTuneles { host_id } => {
            // Parar túneles habla con el host (cancelar reenvíos) y espera a las
            // copias: mejor en su tarea que en el bucle de lectura de este
            // cliente.
            let estado_tarea = estado.clone();
            tokio::spawn(async move { tuneles::recargar(&estado_tarea, host_id).await });
        }
        // Las operaciones de archivos van a una tarea propia: la apertura de
        // un canal puede tardar (diálogos, red) y el bucle de lectura de este
        // cliente no puede quedarse esperando o su respuesta no llegaría
        // nunca.
        MensajeCliente::AbrirSftp {
            host_id,
            peticion_id,
            no_interactivo,
        } => {
            let estado_tarea = estado.clone();
            let modo = if no_interactivo {
                sftp::ModoSftp::Comprobacion
            } else {
                sftp::ModoSftp::Archivos
            };
            tokio::spawn(async move {
                abrir_sftp(&estado_tarea, cliente_id, host_id, peticion_id, modo).await
            });
        }
        MensajeCliente::ListarDir {
            host_id,
            ruta,
            peticion_id,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                listar_dir(&estado_tarea, cliente_id, host_id, ruta, peticion_id).await;
            });
        }
        MensajeCliente::Transferir {
            host_id,
            direccion,
            elementos,
            politica,
            borrar_origen,
            peticion_id,
            borrar_al_terminar,
            deliberacion,
            sincronizacion,
            etiqueta,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                let peticion = transferencias::PeticionTransferir {
                    host_id,
                    direccion,
                    elementos,
                    politica,
                    borrar_origen,
                    peticion_id,
                    borrar_al_terminar,
                    deliberacion,
                    sincronizacion,
                    etiqueta,
                };
                transferir(&estado_tarea, cliente_id, peticion).await;
            });
        }
        MensajeCliente::CancelarTransferencia { id } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move { cancelar_transferencia(&estado_tarea, id).await });
        }
        MensajeCliente::LimpiarTransferencias => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move { limpiar_transferencias(&estado_tarea).await });
        }
        MensajeCliente::BorrarRemoto {
            host_id,
            rutas,
            peticion_id,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                borrar_remoto(&estado_tarea, cliente_id, host_id, rutas, peticion_id).await;
            });
        }
        MensajeCliente::RenombrarRemoto {
            host_id,
            de,
            a,
            peticion_id,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                renombrar_remoto(&estado_tarea, cliente_id, host_id, de, a, peticion_id).await;
            });
        }
        MensajeCliente::CrearDirRemoto {
            host_id,
            ruta,
            peticion_id,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                crear_dir_remoto(&estado_tarea, cliente_id, host_id, ruta, peticion_id).await;
            });
        }
        MensajeCliente::DescargarTemporal {
            host_id,
            ruta,
            peticion_id,
            edicion,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                descargar_temporal(
                    &estado_tarea,
                    cliente_id,
                    host_id,
                    ruta,
                    peticion_id,
                    edicion,
                )
                .await;
            });
        }
        MensajeCliente::BorrarTemporal { ruta } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move { borrar_temporal(&estado_tarea, cliente_id, ruta).await });
        }
        MensajeCliente::StatRemoto {
            peticion_id,
            host_id,
            ruta,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                stat_remoto(&estado_tarea, cliente_id, host_id, ruta, peticion_id).await;
            });
        }
        MensajeCliente::CambiarPermisos {
            peticion_id,
            host_id,
            rutas,
            modo,
            mascara,
            alcance,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                let peticion = sftp::PeticionPermisos {
                    rutas,
                    modo,
                    mascara,
                    alcance,
                };
                cambiar_permisos(&estado_tarea, cliente_id, host_id, peticion, peticion_id).await;
            });
        }
        MensajeCliente::ListarArbol {
            peticion_id,
            host_id,
            ruta,
            exclusiones,
            usar_magiignore,
            exclusiones_extra,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                let peticion = sftp::PeticionArbol {
                    ruta,
                    exclusiones,
                    usar_magiignore,
                    exclusiones_extra,
                };
                listar_arbol(&estado_tarea, cliente_id, host_id, peticion, peticion_id).await;
            });
        }
        // Una ejecución abre conexiones y espera a los hosts: en su tarea.
        MensajeCliente::LanzarEjecucion {
            peticion_id,
            snippet_id,
            nombre,
            comando,
            host_ids,
            timeout_seg,
            parar_al_fallo,
            deliberacion,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                let peticion = ejecuciones::PeticionLanzar {
                    peticion_id,
                    snippet_id,
                    nombre,
                    comando,
                    host_ids,
                    timeout_seg,
                    parar_al_fallo,
                    deliberacion,
                };
                match ejecuciones::lanzar(&estado_tarea, cliente_id, peticion).await {
                    Ok(_) => {
                        responder(
                            &estado_tarea,
                            cliente_id,
                            MensajeServidor::Hecho {
                                peticion_id,
                                detalle: None,
                            },
                        )
                        .await;
                    }
                    Err(motivo) => {
                        responder_error(&estado_tarea, cliente_id, motivo, Some(peticion_id)).await;
                    }
                }
            });
        }
        MensajeCliente::CancelarEjecucion { id } => {
            ejecuciones::cancelar(estado, id).await;
        }
        MensajeCliente::LimpiarEjecuciones => {
            ejecuciones::limpiar(estado).await;
        }
        MensajeCliente::PedirSalida {
            ejecucion_id,
            host_id,
        } => {
            ejecuciones::pedir_salida(estado, cliente_id, ejecucion_id, host_id).await;
        }
        MensajeCliente::Listar => {
            let lista = sesiones::lista(&estado.lock().await.sesiones);
            let estado_bloqueado = estado.lock().await;
            if let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) {
                difusion::enviar(cliente, MensajeServidor::Sesiones { lista });
            }
        }
        MensajeCliente::Parar => {
            info!(cliente = cliente_id, "parando el servidor por orden");
            apagar_limpio(estado).await;
            return false;
        }
        MensajeCliente::Adios => {
            return false;
        }
        // Fase 12: escritorios remotos. Abrir, reconectar y pedir enlace
        // pueden tardar (red, diálogos): van a su propia tarea para no parar
        // el bucle de lectura de esta ventana.
        MensajeCliente::AbrirEscritorio {
            peticion_id,
            host_id,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                escritorios::abrir(&estado_tarea, cliente_id, peticion_id, host_id).await;
            });
        }
        MensajeCliente::PedirEnlace {
            peticion_id,
            escritorio_id,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                escritorios::pedir_enlace(&estado_tarea, cliente_id, peticion_id, escritorio_id)
                    .await;
            });
        }
        MensajeCliente::ReconectarEscritorio {
            peticion_id,
            escritorio_id,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                escritorios::reconectar(&estado_tarea, cliente_id, peticion_id, escritorio_id)
                    .await;
            });
        }
        MensajeCliente::CerrarEscritorio { escritorio_id } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                escritorios::cerrar(&estado_tarea, cliente_id, escritorio_id).await;
            });
        }
        MensajeCliente::RespuestaHuellaEscritorio {
            peticion_id,
            aceptada,
        } => {
            let mut estado_bloqueado = estado.lock().await;
            estado_bloqueado
                .escritorios
                .resolver_huella(cliente_id, peticion_id, aceptada);
        }
        MensajeCliente::Credenciales {
            peticion_id,
            usuario,
            dominio,
            contrasena,
            recordar,
        } => {
            let credenciales = crate::escritorio::CredencialesEscritorio {
                usuario,
                dominio,
                contrasena: contrasena.0,
                recordar,
            };
            let mut estado_bloqueado = estado.lock().await;
            estado_bloqueado.escritorios.resolver_credenciales(
                cliente_id,
                peticion_id,
                credenciales,
            );
        }
        // ------------------------------------------------------- servicios (v8)
        // Cada ventana tiene su cola serial: los mensajes de servicios se
        // procesan en orden (M1 de la revisión adversarial). El bucle de
        // lectura del cliente no espera a que hablen con el host.
        MensajeCliente::ListarServicios { .. }
        | MensajeCliente::PedirConsumo { .. }
        | MensajeCliente::DetalleServicio { .. }
        | MensajeCliente::ComprobarSudo { .. }
        | MensajeCliente::AccionServicio { .. }
        | MensajeCliente::SeguirLog { .. }
        | MensajeCliente::PararLog { .. } => {
            encolar_servicios(estado, cliente_id, mensaje).await;
        }
        // ------------------------------------------------------- terminal (v9)
        // Las capturas y lo que habla con el host van a su propia tarea: el
        // bucle de lectura de este cliente no puede quedarse esperando.
        MensajeCliente::CapturarHistorial {
            peticion_id,
            sesion_id,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                historial::manejar(&estado_tarea, cliente_id, peticion_id, sesion_id).await;
            });
        }
        MensajeCliente::Foco {
            sesion_id,
            enfocada,
        } => {
            sesiones::foco(estado, cliente_id, sesion_id, enfocada).await;
        }
        MensajeCliente::IniciarEscrituraVarios {
            peticion_id,
            sesiones: sesiones_pedidas,
            deliberacion_id,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                escritura_varios::iniciar(
                    &estado_tarea,
                    cliente_id,
                    peticion_id,
                    sesiones_pedidas,
                    deliberacion_id,
                )
                .await;
            });
        }
        MensajeCliente::EscribirVarios { id, pestanas } => {
            escritura_varios::escribir(estado, cliente_id, id, pestanas).await;
        }
        MensajeCliente::TerminarEscrituraVarios { id, motivo } => {
            escritura_varios::terminar_cliente(estado, cliente_id, id, &motivo).await;
        }
        MensajeCliente::AbrirTunelTemporal {
            peticion_id,
            sesion_id,
            destino,
            puerto,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                tuneles_temporales::manejar_abrir(
                    &estado_tarea,
                    cliente_id,
                    peticion_id,
                    sesion_id,
                    destino,
                    puerto,
                )
                .await;
            });
        }
        MensajeCliente::CerrarTunelTemporal { id } => {
            tuneles_temporales::cerrar(estado, cliente_id, id).await;
        }
        MensajeCliente::ListarTmux {
            peticion_id,
            host_id,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                tmux::manejar_listar(&estado_tarea, cliente_id, peticion_id, host_id).await;
            });
        }
        // Terminar una sesión de cualquiera de los dos servidores, siempre por
        // el nombre exacto (Fase 16).
        MensajeCliente::TerminarTmux {
            peticion_id,
            host_id,
            servidor,
            nombre,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                tmux::manejar_terminar(
                    &estado_tarea,
                    cliente_id,
                    peticion_id,
                    host_id,
                    servidor,
                    &nombre,
                )
                .await;
            });
        }
        // Sesiones persistentes (Fase 16): la consulta despierta al vigilante;
        // la vista previa y el renombrado hablan con el host y van en su
        // propia tarea (los atiende `sesiones_persistentes`).
        MensajeCliente::ConsultarSesionesPersistentes {
            peticion_id: _,
            host_id,
        } => {
            sesiones_persistentes::consultar(estado, cliente_id, host_id).await;
        }
        MensajeCliente::PedirVistaPrevia {
            peticion_id,
            host_id,
            servidor,
            nombre,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                sesiones_persistentes::pedir_vista_previa(
                    &estado_tarea,
                    cliente_id,
                    peticion_id,
                    host_id,
                    servidor,
                    nombre,
                )
                .await;
            });
        }
        MensajeCliente::RenombrarTmux {
            peticion_id,
            host_id,
            nombre,
            nuevo,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                sesiones_persistentes::renombrar(
                    &estado_tarea,
                    cliente_id,
                    peticion_id,
                    host_id,
                    nombre,
                    nuevo,
                )
                .await;
            });
        }
        MensajeCliente::PortapapelesPermitido { sesion_id } => {
            sesiones::permitir_portapapeles(estado, cliente_id, sesion_id).await;
        }
        MensajeCliente::RenombrarSesion { sesion_id, nombre } => {
            sesiones::renombrar(estado, sesion_id, &nombre).await;
        }
        MensajeCliente::MoverSesion {
            sesion_id,
            posicion,
        } => {
            sesiones::mover(estado, sesion_id, posicion).await;
        }
        // ------------------------------------------------- agentes de IA (v11)
        MensajeCliente::PedirDetallePeticion {
            peticion_id,
            peticion,
        } => {
            let estado_bloqueado = estado.lock().await;
            let detalle = puerta_peticiones::detalle(&estado_bloqueado, peticion);
            if let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) {
                difusion::enviar(
                    cliente,
                    MensajeServidor::DetallePeticion {
                        peticion_id,
                        detalle,
                    },
                );
            }
        }
        MensajeCliente::PedirSalidaAgente {
            peticion_id,
            peticion,
        } => {
            let mut estado_bloqueado = estado.lock().await;
            let (texto, truncado, tapados) =
                puerta_peticiones::salida_vista(&mut estado_bloqueado, peticion);
            if let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) {
                difusion::enviar(
                    cliente,
                    MensajeServidor::SalidaAgente {
                        peticion_id,
                        peticion,
                        texto,
                        truncado,
                        tapados,
                    },
                );
            }
        }
        MensajeCliente::CortarAgentes { peticion_id } => {
            // Lo pendiente y lo que corre, y las vías libres (Fase 18b), en el
            // mismo bloqueo: lo que corre por la vía libre se corta al momento.
            let (pendientes, en_curso, libres) = {
                let mut estado_bloqueado = estado.lock().await;
                let (pendientes, en_curso) = puerta_peticiones::cortar(&mut estado_bloqueado);
                let libres = puerta_libre::cortar(&mut estado_bloqueado);
                (pendientes, en_curso, libres)
            };
            // Las filas de lo cortado ya están encoladas: con la barrera, quien
            // lea REGISTRO al recibir la respuesta las encuentra.
            confirmar_escritura(estado).await;
            let estado_bloqueado = estado.lock().await;
            if let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) {
                difusion::enviar(
                    cliente,
                    MensajeServidor::AgentesCortados {
                        peticion_id,
                        pendientes,
                        en_curso,
                        libres,
                    },
                );
            }
        }
        // Resolver puede esperar a otra ventana que resuelve la misma petición,
        // leer la base de datos y validar la deliberación: va en su propia
        // tarea, para no parar los mensajes de esta ventana (la petición tiene
        // su propio cerrojo, así que el orden entre ventanas no importa).
        MensajeCliente::ResolverPeticionAgente {
            peticion_id,
            peticion,
            decision,
            motivo,
            sudo,
            deliberacion,
            sudo_hasta_fin,
            aviso_n,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                let resolucion = puerta_peticiones::resolver(
                    &estado_tarea,
                    puerta_peticiones::Resolucion {
                        peticion,
                        decision,
                        motivo,
                        sudo,
                        deliberacion,
                        sudo_hasta_fin,
                        aviso_n,
                    },
                )
                .await;
                let estado_bloqueado = estado_tarea.lock().await;
                let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) else {
                    // La ventana ya no está: lo resuelto, resuelto queda.
                    return;
                };
                let mensaje = match resolucion {
                    Some(resolucion) => MensajeServidor::PeticionAgenteResuelta {
                        peticion_id,
                        peticion,
                        resolucion,
                    },
                    None => MensajeServidor::Error {
                        mensaje: "esa petición de agente ya no existe".to_string(),
                        peticion_id: Some(peticion_id),
                    },
                };
                difusion::enviar(cliente, mensaje);
            });
        }
        // La ventana escribió MODOS_AGENTES (v12): el servidor relee en una tarea
        // aparte, por la lectura propia de la puerta (nunca aquí, en el bucle de
        // mensajes de la ventana). No tiene respuesta.
        MensajeCliente::ModosCambiados => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                puerta::modos_cambiados(&estado_tarea).await;
            });
        }
        // La vía libre (v12). Preparar y reintentar tocan los hosts (10 s y
        // 15 s por host): van en su propia tarea, para no parar los mensajes de
        // esta ventana. Aceptar y olvidar el sudo son de memoria y se atienden
        // en orden (aceptar va justo detrás del `ModosCambiados` que abre la vía
        // libre: `puerta_libre::aceptar` espera a su relectura).
        MensajeCliente::PrepararLibre { peticion_id, hosts } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                puerta_libre::preparar_libre(&estado_tarea, cliente_id, peticion_id, hosts).await;
            });
        }
        MensajeCliente::AceptarLibre {
            peticion_id,
            host_id,
        } => {
            puerta_libre::aceptar(estado, cliente_id, peticion_id, host_id).await;
        }
        MensajeCliente::ReintentarComprobacion {
            peticion_id,
            modo_id,
            host_id,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                puerta_libre::reintentar(&estado_tarea, cliente_id, peticion_id, modo_id, host_id)
                    .await;
            });
        }
        MensajeCliente::OlvidarSudoLibre {
            peticion_id,
            host_id,
        } => {
            puerta_libre::olvidar_sudo(estado, cliente_id, peticion_id, host_id).await;
        }
        MensajeCliente::PedirAvisoRetencion {
            peticion_id,
            host_id,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                puerta_libre::pedir_aviso_retencion(
                    &estado_tarea,
                    cliente_id,
                    peticion_id,
                    host_id,
                )
                .await;
            });
        }
        MensajeCliente::LiberarRetencion {
            peticion_id,
            host_id,
            aviso_n,
        } => {
            let estado_tarea = estado.clone();
            tokio::spawn(async move {
                puerta_libre::liberar_retencion(
                    &estado_tarea,
                    cliente_id,
                    peticion_id,
                    host_id,
                    aviso_n,
                )
                .await;
            });
        }
        // El saludo ya se consumió en `tarea_conexion`.
        MensajeCliente::Hola { .. } => {
            let estado_bloqueado = estado.lock().await;
            if let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) {
                difusion::enviar(
                    cliente,
                    MensajeServidor::Error {
                        mensaje: "saludo duplicado".to_string(),
                        peticion_id: None,
                    },
                );
            }
        }
    }
    true
}

/// Limpieza al caer o despedirse un cliente: desadjuntar, cancelar aperturas
/// que solicitó y difundir el cambio.
async fn limpiar_cliente(estado: &Arc<tokio::sync::Mutex<EstadoServidor>>, cliente_id: u32) {
    let mut estado_bloqueado = estado.lock().await;
    // Las pestañas a las que estaba adjunta recalculan su tamaño: si imponía
    // el mínimo, el remoto vuelve al de las ventanas que quedan.
    let adjuntas: Vec<u32> = estado_bloqueado
        .sesiones
        .iter_mut()
        .filter_map(|(sesion_id, sesion)| sesion.adjuntos.remove(&cliente_id).map(|_| *sesion_id))
        .collect();
    for sesion_id in adjuntas {
        aplicar_tamano(&mut estado_bloqueado, sesion_id, None).await;
    }
    // Diálogos que solo esta ventana podía contestar (sesiones, SFTP,
    // túneles, ejecuciones): se sueltan y sus aperturas fallan enseguida en
    // vez de retener el cerrojo del host hasta el plazo.
    estado_bloqueado
        .pendientes
        .retain(|_, pendiente| pendiente.solicitante != cliente_id);
    // Aperturas que este cliente solicitó: se cancelan («ventana cerrada»).
    let caidas: Vec<u32> = estado_bloqueado
        .sesiones
        .iter()
        .filter(|(_, sesion)| {
            sesion.solicitante == cliente_id
                && sesion.estado == crate::protocolo::EstadoSesionRemota::Abriendo
                && !sesion.reconectando
        })
        .map(|(id, _)| *id)
        .collect();
    let mut hosts_sin_canal: Vec<i64> = Vec::new();
    for sesion_id in caidas {
        estado_bloqueado.pendientes.remove(&sesion_id);
        if let Some(sesion) = estado_bloqueado.sesiones.remove(&sesion_id) {
            sesion.cancelar_apertura.cancel();
            hosts_sin_canal.push(sesion.host_id);
            let bd = estado_bloqueado.bd.clone();
            let _ = bd.send(OrdenBd::Anotar {
                tipo: crate::registro::CONEXION_FALLIDA.to_string(),
                host_id: Some(sesion.host_id),
                identidad_id: None,
                detalle: "ventana cerrada".to_string(),
                resultado: ResultadoRegistro::Error,
            });
        }
    }
    // Túneles que esta ventana estaba levantando: sin ella no hay quien
    // conteste a los diálogos, así que se cancelan en vez de quedarse en
    // «activando» hasta que venza el plazo.
    let activando: Vec<i64> = estado_bloqueado
        .tuneles
        .values()
        .filter(|activo| {
            activo.solicitante == cliente_id
                && activo.estado == crate::protocolo::EstadoTunelRemoto::Activando
        })
        .map(|activo| activo.tunel_id)
        .collect();
    // Su cola de servicios deja de admitir mensajes: el worker termina al
    // vaciarse y, si aún procesa alguno, ya no encontrará la ventana.
    estado_bloqueado.servicios_tx.remove(&cliente_id);
    estado_bloqueado.clientes.remove(&cliente_id);
    difundir_lista(&mut estado_bloqueado);
    drop(estado_bloqueado);
    // Su foco deja de contar en las pestañas (y se avisa al remoto si el foco
    // agregado cambia) y sus escrituras en varios terminan: son suyas.
    sesiones::olvidar_foco(estado, cliente_id).await;
    escritura_varios::cliente_acabo(estado, cliente_id).await;
    // Los diálogos de escritorio que solo podía contestar esta ventana se
    // sueltan y sus aperturas fallan en vez de esperar al plazo.
    escritorios::cliente_desconectado(estado, cliente_id).await;
    // Las suscripciones de log de esta ventana se cortan; las acciones de
    // servicio siguen: son trabajo del servidor (§3.3, §3.4).
    servicios::cliente_desconectado(estado, cliente_id).await;
    for tunel_id in activando {
        tuneles::caido_por_solicitante(estado, tunel_id, "la ventana que lo pidió se cerró").await;
    }
    // Las pestañas de la ventana que se va sueltan su canal: si eran el último
    // del host, sus túneles automáticos se paran.
    for host_id in hosts_sin_canal {
        let estado_tuneles = estado.clone();
        tokio::spawn(async move { tuneles::canales_cambiaron(&estado_tuneles, host_id).await });
    }
}

// ---------------------------------------------------------------- sesiones

/// Crea la sesión en estado «abriendo» y lanza su tarea de conexión.
#[allow(clippy::too_many_arguments)]
async fn abrir_sesion(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    host_id: i64,
    cols: u16,
    filas: u16,
    comandos_iniciales: Vec<crate::protocolo::ComandoInicial>,
    orden: Option<crate::protocolo::OrdenPestana>,
    tmux: Option<crate::protocolo::PeticionTmux>,
) {
    // La sesión de tmux que se pide se valida antes de crear nada (repite lo
    // que valida el cliente): un nombre, una carpeta o un comando raros no
    // llegan ni a la shell ni al script (§7.10). Un fallo no deja pestaña y el
    // solicitante lo recibe tipado.
    let tmux = match tmux {
        None => None,
        Some(peticion) => match sesiones::validar_peticion_tmux(peticion) {
            Ok(peticion) => Some(peticion),
            Err((nombre, mensaje)) => {
                let estado_bloqueado = estado.lock().await;
                if let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) {
                    difusion::enviar(
                        cliente,
                        MensajeServidor::AperturaTmuxFallida {
                            host_id,
                            nombre,
                            causa: crate::protocolo::CausaAperturaTmux::Otra,
                            mensaje,
                        },
                    );
                }
                return;
            }
        },
    };
    // Lo que se escribe en la shell viene del cliente: se acota.
    let comandos_iniciales: Vec<crate::protocolo::ComandoInicial> = comandos_iniciales
        .into_iter()
        .filter(|comando| {
            !comando.texto.is_empty()
                && comando.texto.len() <= sesiones::TOPE_COMANDO_INICIAL
                && !comando.texto.contains('\0')
        })
        .collect();
    let (host, todos_los_hosts, rutas) = {
        let estado_bloqueado = estado.lock().await;
        let Ok(lectura) = estado_bloqueado.lectura.lock() else {
            return;
        };
        let todos_los_hosts: HashMap<i64, crate::modelo::Host> = lectura
            .listar_hosts()
            .unwrap_or_default()
            .into_iter()
            .map(|host| (host.id, host))
            .collect();
        (
            lectura.obtener_host(host_id),
            todos_los_hosts,
            estado_bloqueado.rutas.clone(),
        )
    };
    let Ok(host) = host else {
        let estado_bloqueado = estado.lock().await;
        if let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) {
            difusion::enviar(
                cliente,
                MensajeServidor::Error {
                    mensaje: "el host ya no existe".to_string(),
                    peticion_id: None,
                },
            );
        }
        return;
    };

    // Pestaña con orden (D248): el servidor arma el comando a partir del tipo
    // cerrado `OrdenPestana`; el cliente nunca manda texto para ejecutar. Sin
    // privilegios (p. ej. una shell de contenedor que exige sudo) no se abre.
    let comandos_iniciales = match orden {
        Some(orden) => {
            let privilegio = estado.lock().await.servicios.privilegio(host_id);
            match magi_nucleo::servicios::orden::comando_pestana(&orden, privilegio) {
                Some(texto) => {
                    let mut comandos = comandos_iniciales;
                    comandos.push(crate::protocolo::ComandoInicial {
                        texto: if texto.ends_with('\n') {
                            texto
                        } else {
                            format!("{texto}\n")
                        },
                        // Se reescribe al reconectar, como el snippet al
                        // conectar: la pestaña sigue siendo la misma orden.
                        repetir: true,
                    });
                    comandos
                }
                None => {
                    let estado_bloqueado = estado.lock().await;
                    if let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) {
                        difusion::enviar(
                            cliente,
                            MensajeServidor::Error {
                                mensaje: "no se pudo armar la orden de la pestaña: el nombre del contenedor o de la unidad no es válido para acciones".to_string(),
                                peticion_id: None,
                            },
                        );
                    }
                    return;
                }
            }
        }
        None => comandos_iniciales,
    };

    let mut estado_bloqueado = estado.lock().await;
    if estado_bloqueado.apagando {
        return;
    }
    let sesion_id = estado_bloqueado.siguiente_sesion_id;
    estado_bloqueado.siguiente_sesion_id += 1;
    let nombre = sesiones::nombre_de_pestaña(&estado_bloqueado.sesiones, &host);
    // El nombre que sale de la regla puede repetir el de una pestaña
    // renombrada a mano: se hace único con « (n)».
    let nombre = sesiones::nombre_renombrado(&estado_bloqueado.sesiones, sesion_id, &nombre)
        .unwrap_or(nombre);
    let (tx_comandos, rx_comandos) = mpsc::unbounded_channel();
    // Tamaños degenerados (un terminal sin tamaño aún) paniquean al parser y
    // uno desmedido hincharía el historial y el códec: se sanean aquí.
    let tamano = sesiones::sanear_tamano(Tamano { cols, filas });
    let (cols, filas) = (tamano.cols, tamano.filas);
    let config_terminal = estado_bloqueado.config.terminal.clone();
    let historial_lineas = config_terminal.historial_lineas_efectivo() as u64;
    let historial_mib = config_terminal.historial_mib_efectivo();
    let historial = sesiones::tope_historial(historial_lineas, historial_mib, cols);
    let pantalla = sesiones::pantalla_nueva(filas, cols, historial);
    let orden = estado_bloqueado
        .sesiones
        .values()
        .map(|sesion| sesion.orden)
        .max()
        .unwrap_or(0)
        .saturating_add(1);
    let cancelar = tokio_util::sync::CancellationToken::new();
    estado_bloqueado.sesiones.insert(
        sesion_id,
        Sesion {
            id: sesion_id,
            host_id,
            host_nombre: host.nombre.clone(),
            nombre,
            estado: crate::protocolo::EstadoSesionRemota::Abriendo,
            motivo: Some("abriendo".to_string()),
            identidad: String::new(),
            orden,
            adjuntos: HashMap::new(),
            solicitante: cliente_id,
            abierta_en: chrono::Utc::now().timestamp(),
            ultima_actividad: chrono::Utc::now().timestamp(),
            actividad_no_vista: false,
            handle: None,
            cancelar_apertura: cancelar.clone(),
            reconectando: false,
            comandos_iniciales: comandos_iniciales.clone(),
            tamano,
            ventana_minima: HashMap::new(),
            pantalla: pantalla.clone(),
            tx_comandos,
            titulo: None,
            aviso: None,
            ultimo_aviso_en: 0,
            tmux: None,
            tmux_servidor: crate::protocolo::ServidorTmux::Habitual,
            tmux_version: None,
            tmux_identidad: None,
            tmux_creada: false,
            tmux_compartir: false,
            soltada: None,
            reconexion: None,
            enfocadas: std::collections::HashSet::new(),
            ventana_enfocada: None,
            colores: None,
            portapapeles_pendiente: None,
            adelantar: None,
            escritura_varios: false,
            atencion_remota: false,
        },
    );
    estado_bloqueado.vacio_desde = None;
    let datos = sesiones::DatosApertura {
        host,
        todos_los_hosts,
        rutas,
        pantalla: pantalla.clone(),
        cols,
        filas,
        historial_lineas,
        historial_mib,
        sesion_id,
        solicitante: cliente_id,
        reconexion: false,
        tmux,
        cancelar,
        comandos: comandos_iniciales,
    };
    // Los túneles automáticos del host se levantan cuando la pestaña queda
    // abierta (lo hace su tarea), no mientras sus diálogos esperan.
    sesiones::lanzar(estado.clone(), datos, rx_comandos);
    sesiones::difundir_lista(&mut estado_bloqueado);
}

/// Recalcula el tamaño de la sesión con el mínimo de sus adjuntos. Si cambia,
/// lo aplica al remoto (`window-change` y parser) y lo difunde a todos los
/// adjuntos; si solo cambia la ventana que lo impone, lo difunde también.
/// `avisar_a` recibe `Redimensionada` aunque nada cambie: la ventana que se
/// acaba de adjuntar necesita saber el tamaño vigente y quién lo impone.
async fn aplicar_tamano(
    estado_bloqueado: &mut EstadoServidor,
    sesion_id: u32,
    avisar_a: Option<u32>,
) {
    let config_terminal = estado_bloqueado.config.terminal.clone();
    let Some(sesion) = estado_bloqueado.sesiones.get_mut(&sesion_id) else {
        return;
    };
    let nuevo = sesiones::tamano_minimo(&sesion.adjuntos, sesion.tamano);
    let cambia_tamano = nuevo != sesion.tamano;
    if cambia_tamano {
        sesion.tamano = nuevo;
        // El tope de historial se recalcula con las columnas nuevas (§7.1); si
        // baja, el parser se rehace y se pierden las líneas más viejas.
        let historial = sesiones::tope_historial(
            config_terminal.historial_lineas_efectivo() as u64,
            config_terminal.historial_mib_efectivo(),
            nuevo.cols,
        );
        let _ = sesion.tx_comandos.send(ComandoSesion::AplicarTamano {
            cols: nuevo.cols,
            filas: nuevo.filas,
            historial,
        });
    }
    // Cada adjunto recibe quién explica su relleno: con el tamaño nuevo todos;
    // si no, los que cambian de ventana mínima y la que se acaba de adjuntar.
    let mut envios: Vec<(u32, Option<u32>)> = Vec::new();
    for cliente_id in sesion.adjuntos.keys().copied() {
        let minima = sesiones::ventana_minima_para(&sesion.adjuntos, nuevo, cliente_id);
        let anterior = sesion.ventana_minima.insert(cliente_id, minima);
        if cambia_tamano || anterior != Some(minima) || avisar_a == Some(cliente_id) {
            envios.push((cliente_id, minima));
        }
    }
    sesion
        .ventana_minima
        .retain(|cliente_id, _| sesion.adjuntos.contains_key(cliente_id));
    for (cliente_id, minima) in envios {
        if let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) {
            difusion::enviar(
                cliente,
                MensajeServidor::Redimensionada {
                    sesion_id,
                    cols: nuevo.cols,
                    filas: nuevo.filas,
                    ventana_minima: minima,
                },
            );
        }
    }
}

async fn adjuntar(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    sesion_id: u32,
    tamano: Tamano,
    colores: Option<crate::protocolo::ColoresTema>,
) {
    let tamano = sesiones::sanear_tamano(tamano);
    let mut estado_bloqueado = estado.lock().await;
    let volcado = {
        let Some(sesion) = estado_bloqueado.sesiones.get_mut(&sesion_id) else {
            return;
        };
        sesion.adjuntos.insert(cliente_id, tamano);
        sesion.actividad_no_vista = false;
        // Una ventana que se adjunta la va a enseñar: el aviso (campana, OSC 9…)
        // que hubiera ya está atendido. Los que lleguen después, con la ventana
        // sin el foco, se guardan. La lista se difunde al final.
        sesion.aviso = None;
        // El primer adjunto que manda los colores del tema los fija: el
        // emulador los usa para responder a OSC 10, 11 y 12.
        if sesion.colores.is_none() {
            if let Some(colores) = colores {
                sesion.colores = Some(colores);
                if let Ok(mut pantalla) = sesion.pantalla.lock() {
                    pantalla.emulador_mut().fijar_colores(colores);
                }
            }
        }
        // El volcado declara el tamaño del parser del que sale, no el de la
        // sesión: pueden diferir (sesión caída, o un AplicarTamano aún en
        // cola) y el cliente partiría las líneas. El Redimensionada que va
        // detrás lo lleva después al tamaño vigente.
        let tamano_sesion = (sesion.tamano.cols, sesion.tamano.filas);
        sesion
            .pantalla
            .lock()
            .map(|pantalla| {
                let (filas, cols) = pantalla.screen().size();
                let alternativa = pantalla.screen().alternate_screen();
                let mut bytes = Vec::new();
                // `state_formatted` es el contenido visible más los modos de
                // entrada (2004, ratón, cursor de aplicación…), que
                // `contents_formatted` no lleva. Si la pestaña está en la
                // pantalla alternativa hay que cambiarse a ella ANTES de
                // volcar el contenido: el parser nuevo del cliente está en la
                // principal y, al revés, lo pintado se perdería.
                if alternativa {
                    bytes.extend_from_slice(b"\x1b[?1049h");
                }
                bytes.extend_from_slice(&pantalla.screen().state_formatted());
                // La bandera del teclado de kitty no va dentro del volcado de
                // vt100 (vive en los callbacks del emulador): si está puesta,
                // se le da al emulador del cliente un push sintético para que
                // codifique igual las teclas. 2026 no se manda: su pintado no
                // debe esperar a un cierre que ya pasó.
                let banderas = pantalla.emulador().banderas_kitty(alternativa);
                if banderas != 0 {
                    bytes.extend_from_slice(format!("\x1b[>{banderas}u").as_bytes());
                }
                // `modifyOtherKeys` (Fase 16) tampoco va en el volcado de vt100:
                // se reinyecta con su petición, detrás de lo anterior, para que
                // la ventana que se adjunta ahora codifique igual las teclas.
                // Se manda siempre, también con nivel 0: la ventana puede
                // conservar el emulador de una adjunción anterior (el cliente
                // reutiliza el parser de la pestaña) con un nivel que el
                // remoto apagó mientras estaba soltada, y sin el `CSI > 4 ; 0
                // m` seguiría codificando las teclas con él en el shell.
                let modify_other_keys = pantalla.emulador().modify_other_keys();
                bytes.extend_from_slice(format!("\x1b[>4;{modify_other_keys}m").as_bytes());
                (bytes, (cols, filas))
            })
            .unwrap_or((Vec::new(), tamano_sesion))
    };
    let (volcado, (cols, filas)) = volcado;
    if let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) {
        difusion::enviar(
            cliente,
            MensajeServidor::PantallaCompleta {
                sesion_id,
                bytes: volcado,
                cols,
                filas,
            },
        );
    }
    aplicar_tamano(&mut estado_bloqueado, sesion_id, Some(cliente_id)).await;
    sesiones::difundir_lista(&mut estado_bloqueado);
}

async fn desadjuntar(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    sesion_id: u32,
) {
    let mut estado_bloqueado = estado.lock().await;
    if let Some(sesion) = estado_bloqueado.sesiones.get_mut(&sesion_id) {
        sesion.adjuntos.remove(&cliente_id);
    }
    aplicar_tamano(&mut estado_bloqueado, sesion_id, None).await;
    sesiones::difundir_lista(&mut estado_bloqueado);
}

async fn redimensionar_adjunto(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    sesion_id: u32,
    tamano: Tamano,
) {
    let tamano = sesiones::sanear_tamano(tamano);
    let mut estado_bloqueado = estado.lock().await;
    if let Some(sesion) = estado_bloqueado.sesiones.get_mut(&sesion_id) {
        if sesion.adjuntos.contains_key(&cliente_id) {
            sesion.adjuntos.insert(cliente_id, tamano);
        }
    }
    aplicar_tamano(&mut estado_bloqueado, sesion_id, None).await;
}

/// Cierra una sesión: si abría, cancela; si está caída, se elimina; si está
/// abierta, el bucle hace el trabajo al recibir `Cerrar`. Un id que no es de
/// sesión es el de una apertura de SFTP, túnel o ejecución cuyo diálogo el
/// solicitante rechaza: se suelta para que falle enseguida.
async fn cerrar_sesion(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    sesion_id: u32,
) {
    let mut estado_bloqueado = estado.lock().await;
    let Some(sesion) = estado_bloqueado.sesiones.get(&sesion_id) else {
        drop(estado_bloqueado);
        sesiones::cancelar_dialogo(estado, sesion_id, cliente_id).await;
        return;
    };
    match sesion.estado {
        crate::protocolo::EstadoSesionRemota::Abriendo if sesion.reconectando => {
            // Estaba reconectando: es un cierre normal, no una apertura
            // fallida. Cancelar la espera saca a su tarea.
            let host_id = sesion.host_id;
            sesion.cancelar_apertura.cancel();
            estado_bloqueado.pendientes.remove(&sesion_id);
            estado_bloqueado.sesiones.remove(&sesion_id);
            let bd = estado_bloqueado.bd.clone();
            let _ = bd.send(OrdenBd::Anotar {
                tipo: crate::registro::SESION_CERRADA.to_string(),
                host_id: Some(host_id),
                identidad_id: None,
                detalle: "cerrada desde la ventana (reconectando)".to_string(),
                resultado: ResultadoRegistro::Ok,
            });
            sesiones::difundir_lista(&mut estado_bloqueado);
            drop(estado_bloqueado);
            cerrar_recursos_de_pestana(estado, sesion_id, host_id).await;
        }
        crate::protocolo::EstadoSesionRemota::Abriendo => {
            let host_id = sesion.host_id;
            // La apertura en curso se abandona: suelta el cerrojo del host.
            sesion.cancelar_apertura.cancel();
            estado_bloqueado.pendientes.remove(&sesion_id);
            estado_bloqueado.sesiones.remove(&sesion_id);
            let bd = estado_bloqueado.bd.clone();
            let _ = bd.send(OrdenBd::Anotar {
                tipo: crate::registro::CONEXION_FALLIDA.to_string(),
                host_id: Some(host_id),
                identidad_id: None,
                detalle: "ventana cerrada".to_string(),
                resultado: ResultadoRegistro::Error,
            });
            sesiones::difundir_lista(&mut estado_bloqueado);
            drop(estado_bloqueado);
            cerrar_recursos_de_pestana(estado, sesion_id, host_id).await;
        }
        crate::protocolo::EstadoSesionRemota::Caida => {
            let host_id = sesion.host_id;
            sesion.cancelar_apertura.cancel();
            estado_bloqueado.pendientes.remove(&sesion_id);
            estado_bloqueado.sesiones.remove(&sesion_id);
            let bd = estado_bloqueado.bd.clone();
            let _ = bd.send(OrdenBd::Anotar {
                tipo: crate::registro::SESION_CERRADA.to_string(),
                host_id: Some(host_id),
                identidad_id: None,
                detalle: "cerrada desde la ventana".to_string(),
                resultado: ResultadoRegistro::Ok,
            });
            sesiones::difundir_lista(&mut estado_bloqueado);
            drop(estado_bloqueado);
            cerrar_recursos_de_pestana(estado, sesion_id, host_id).await;
        }
        crate::protocolo::EstadoSesionRemota::Abierta => {
            let _ = sesion.tx_comandos.send(ComandoSesion::Cerrar);
        }
        crate::protocolo::EstadoSesionRemota::Cerrada => {}
    }
}

/// Al quitar una pestaña desde el estado: termina su escritura en varios, sus
/// túneles temporales y, si era la última del host, sus túneles automáticos.
async fn cerrar_recursos_de_pestana(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    sesion_id: u32,
    host_id: i64,
) {
    escritura_varios::sesion_acabo(estado, sesion_id, "la pestaña se cerró").await;
    tuneles_temporales::sesion_acabo(estado, sesion_id, "la pestaña se cerró").await;
    tuneles::canales_cambiaron(estado, host_id).await;
}

/// Reconecta una sesión caída: conexión nueva, mismo id y nombre. Si el host
/// ya no existe, se rechaza y la pestaña solo puede cerrarse. En una pestaña de
/// tmux (también la soltada), el usuario vuelve a engancharse soltando a los
/// demás salvo que `compartir`.
async fn reconectar(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    sesion_id: u32,
    compartir: bool,
) {
    let (nombre_host, estado_actual, reconectando_auto, rutas) = {
        let estado_bloqueado = estado.lock().await;
        match estado_bloqueado.sesiones.get(&sesion_id) {
            Some(sesion) => (
                sesion.host_nombre.clone(),
                sesion.estado,
                sesion.reconectando,
                estado_bloqueado.rutas.clone(),
            ),
            None => return,
        }
    };
    // Durante una reconexión automática, prefijo r adelanta el intento ya y
    // con diálogos al solicitante (§3.7).
    if estado_actual == crate::protocolo::EstadoSesionRemota::Abriendo && reconectando_auto {
        let mut estado_bloqueado = estado.lock().await;
        if let Some(sesion) = estado_bloqueado.sesiones.get_mut(&sesion_id) {
            sesion.solicitante = cliente_id;
            sesion.tmux_compartir = compartir;
            if let Some(adelanto) = &sesion.adelantar {
                let siguiente = adelanto.borrow().wrapping_add(1);
                let _ = adelanto.send(siguiente);
            }
        }
        return;
    }
    if estado_actual != crate::protocolo::EstadoSesionRemota::Caida {
        let estado_bloqueado = estado.lock().await;
        if let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) {
            difusion::enviar(
                cliente,
                MensajeServidor::Error {
                    mensaje: format!("«{nombre_host}» ya está abierta"),
                    peticion_id: None,
                },
            );
        }
        return;
    }
    let (host, todos_los_hosts) = {
        let estado_bloqueado = estado.lock().await;
        let Ok(lectura) = estado_bloqueado.lectura.lock() else {
            return;
        };
        let todos: HashMap<i64, crate::modelo::Host> = lectura
            .listar_hosts()
            .unwrap_or_default()
            .into_iter()
            .map(|host| (host.id, host))
            .collect();
        (
            lectura.obtener_host(host_id_de(&estado_bloqueado, sesion_id)),
            todos,
        )
    };
    let Ok(host) = host else {
        // Host borrado: la sesión sigue caída y solo puede cerrarse.
        let estado_bloqueado = estado.lock().await;
        if let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) {
            difusion::enviar(
                cliente,
                MensajeServidor::Estado {
                    sesion_id,
                    estado: crate::protocolo::EstadoSesionRemota::Caida,
                    motivo: Some("el host ya no existe en el inventario".to_string()),
                },
            );
        }
        return;
    };

    // Comprobar que sigue caída y marcarla «abriendo» en el mismo bloqueo: dos
    // `Reconectar` seguidos no pueden lanzar dos aperturas.
    let (tx_comandos, rx_comandos) = mpsc::unbounded_channel();
    let cancelar = tokio_util::sync::CancellationToken::new();
    let (cols, filas, pantalla, comandos, historial_lineas, historial_mib) = {
        let mut estado_bloqueado = estado.lock().await;
        if estado_bloqueado.apagando {
            return;
        }
        let config_terminal = estado_bloqueado.config.terminal.clone();
        let Some(sesion) = estado_bloqueado.sesiones.get_mut(&sesion_id) else {
            return;
        };
        if sesion.estado != crate::protocolo::EstadoSesionRemota::Caida {
            return;
        }
        let (cols, filas) = (sesion.tamano.cols, sesion.tamano.filas);
        // El historial y los modos se conservan al reconectar (§7.1): no se
        // rehace la pantalla, solo se reabre el canal.
        let pantalla = sesion.pantalla.clone();
        sesion.estado = crate::protocolo::EstadoSesionRemota::Abriendo;
        sesion.reconectando = true;
        sesion.cancelar_apertura = cancelar.clone();
        sesion.motivo = Some("reconectando".to_string());
        sesion.handle = None;
        sesion.solicitante = cliente_id;
        sesion.tx_comandos = tx_comandos;
        // Al volver a una sesión de tmux es el usuario quien decide si suelta a
        // los demás (la reconexión automática respeta lo que se pidió aquí).
        sesion.tmux_compartir = compartir;
        // Deja de estar soltada: si este intento falla, la pestaña queda caída
        // por otra razón y no puede seguir enseñando la marca de antes.
        sesion.soltada = None;
        (
            cols,
            filas,
            pantalla,
            sesion.comandos_iniciales.clone(),
            config_terminal.historial_lineas_efectivo() as u64,
            config_terminal.historial_mib_efectivo(),
        )
    };
    let datos = sesiones::DatosApertura {
        host,
        todos_los_hosts,
        rutas,
        pantalla,
        cols,
        filas,
        historial_lineas,
        historial_mib,
        sesion_id,
        solicitante: cliente_id,
        reconexion: true,
        // Una reconexión no lleva petición: manda el estado vivo de la
        // pestaña (`Sesion.tmux`).
        tmux: None,
        cancelar,
        comandos,
    };
    sesiones::lanzar(estado.clone(), datos, rx_comandos);
    sesiones::difundir_lista(&mut *estado.lock().await);
}

fn host_id_de(estado: &EstadoServidor, sesion_id: u32) -> i64 {
    estado
        .sesiones
        .get(&sesion_id)
        .map(|sesion| sesion.host_id)
        .unwrap_or(0)
}

/// `Ejecutar` (el sondeo de Flota): un canal `exec` sobre la conexión viva del
/// host, tomada por la vía única (`SoloViva`: la del pool o, si no, la de una
/// pestaña abierta; nunca conecta). Contesta `Ejecutado` o `SinSesion` con el
/// mismo `peticion_id`; sin conexión viva el cliente cae a su efímera.
async fn ejecutar(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    host_id: i64,
    comando: &str,
    peticion_id: u64,
) {
    let (host, rutas) = {
        let estado_bloqueado = estado.lock().await;
        let host = estado_bloqueado
            .lectura
            .lock()
            .ok()
            .and_then(|lectura| lectura.obtener_host(host_id).ok());
        (host, estado_bloqueado.rutas.clone())
    };
    let tomada = match host.clone() {
        Some(host) => {
            conexiones::conexion_para_canal(
                estado,
                &host,
                &HashMap::new(),
                &rutas,
                conexiones::PoliticaConexion::SoloViva,
                conexiones::UsoCanal::Subsistema,
            )
            .await
        }
        None => Err("el host ya no existe".to_string()),
    };
    let respuesta = match tomada {
        Ok(tomada) => {
            let resultado = ejecutar_en_handle(&tomada.handle, comando, PLAZO_EJECUTAR).await;
            let resultado = match resultado {
                Ok((salida, codigo)) if puerta_exec::pistas_csh(salida.as_bytes()) => {
                    // El shell de acceso es csh o tcsh: se confirma por SFTP y
                    // se dice claro (Fase 18c).
                    if let Some(host) = host.as_ref() {
                        if let Some(mensaje) =
                            puerta_exec::detectar_shell_no_soportado(estado, host, &tomada.handle)
                                .await
                        {
                            Ok((mensaje, 1))
                        } else {
                            Ok((salida, codigo))
                        }
                    } else {
                        Ok((salida, codigo))
                    }
                }
                otro => otro,
            };
            tomada.soltar().await;
            match resultado {
                Ok((salida, codigo)) => MensajeServidor::Ejecutado {
                    host_id,
                    peticion_id,
                    salida,
                    codigo,
                },
                // Una conexión que se está cerrando hace caer el exec: el
                // cliente repite con su conexión efímera.
                Err(motivo) => {
                    warn!(host_id, "el exec del sondeo falló: {motivo}");
                    MensajeServidor::SinSesion {
                        host_id,
                        peticion_id,
                    }
                }
            }
        }
        Err(_) => MensajeServidor::SinSesion {
            host_id,
            peticion_id,
        },
    };
    responder(estado, cliente_id, respuesta).await;
}

/// Canal `exec` sobre una conexión viva, con plazo; devuelve la salida
/// (stdout y stderr juntos) y el código de salida. Se lee hasta el cierre del
/// canal: el `exit-status` llega después del EOF. El canal se cierra siempre.
async fn ejecutar_en_handle(
    handle: &Arc<russh::client::Handle<crate::conexion::cliente::Cliente>>,
    comando: &str,
    plazo: Duration,
) -> Result<(String, i32), String> {
    /// Tope de lo que se guarda de la salida del sondeo.
    const TOPE: usize = 4 * 1024 * 1024;
    let limite = tokio::time::Instant::now() + plazo;
    // Una conexión medio muerta se delata al abrir el canal: plazo corto, y
    // el cliente cae a su conexión efímera antes de rendirse.
    let apertura = handle.clone();
    let mut canal = conexiones::abrir_con_plazo(PLAZO_CANAL_EJECUTAR, async move {
        apertura.channel_open_session().await
    })
    .await?;
    let mut salida = Vec::new();
    let mut codigo = None;
    let trabajo = async {
        canal
            .exec(true, comando.as_bytes().to_vec())
            .await
            .map_err(|error| error.to_string())?;
        let _ = canal.eof().await;
        loop {
            match canal.wait().await {
                Some(ChannelMsg::Data { data }) | Some(ChannelMsg::ExtendedData { data, .. }) => {
                    if salida.len() < TOPE {
                        salida.extend_from_slice(&data);
                    }
                }
                Some(ChannelMsg::ExitStatus { exit_status }) => codigo = Some(exit_status as i32),
                Some(ChannelMsg::Close) | None => break,
                _ => {}
            }
        }
        Ok::<(), String>(())
    };
    let resultado = tokio::time::timeout_at(limite, trabajo).await;
    let _ = canal.close().await;
    match resultado {
        Err(_) => Err("se agotó el plazo del comando".to_string()),
        Ok(Err(motivo)) => Err(motivo),
        Ok(Ok(())) => Ok((
            String::from_utf8_lossy(&salida).to_string(),
            codigo.unwrap_or(-1),
        )),
    }
}

// ---------------------------------------------------------------- archivos

/// Responde a un cliente concreto (si sigue conectado).
async fn responder(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    mensaje: MensajeServidor,
) {
    let estado_bloqueado = estado.lock().await;
    if let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) {
        difusion::enviar(cliente, mensaje);
    }
}

async fn responder_error(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    mensaje: String,
    peticion_id: Option<u64>,
) {
    responder(
        estado,
        cliente_id,
        MensajeServidor::Error {
            mensaje,
            peticion_id,
        },
    )
    .await;
}

// ---------------------------------------------------------------- túneles

/// `ActivarTunel`: levanta el túnel y contesta `Hecho` o `Error`. El estado va
/// aparte, por la difusión `Tuneles`.
async fn activar_tunel(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    tunel_id: i64,
    peticion_id: u64,
) {
    let resultado = tuneles::activar(
        estado,
        tunel_id,
        crate::protocolo::OrigenTunel::Manual,
        Some(cliente_id),
    )
    .await;
    // La respuesta sale con la anotación ya escrita (T21).
    confirmar_escritura(estado).await;
    match resultado {
        Ok(()) => {
            responder(
                estado,
                cliente_id,
                MensajeServidor::Hecho {
                    peticion_id,
                    detalle: None,
                },
            )
            .await
        }
        Err(motivo) => responder_error(estado, cliente_id, motivo, Some(peticion_id)).await,
    }
}

/// `PararTunel`: para el túnel. Sobre uno caído, descarta el error.
async fn parar_tunel(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    tunel_id: i64,
    peticion_id: u64,
) {
    let caido = {
        let estado_bloqueado = estado.lock().await;
        estado_bloqueado
            .tuneles
            .get(&tunel_id)
            .is_some_and(|activo| activo.estado == crate::protocolo::EstadoTunelRemoto::Caido)
    };
    if caido {
        tuneles::descartar(estado, tunel_id).await;
    } else {
        tuneles::parar(estado, tunel_id, "parado a mano", true)
            .await
            .ok();
    }
    confirmar_escritura(estado).await;
    responder(
        estado,
        cliente_id,
        MensajeServidor::Hecho {
            peticion_id,
            detalle: None,
        },
    )
    .await;
}

/// `RelanzarTunel`: vuelve a levantar un túnel caído, con los contadores a cero.
async fn relanzar_tunel(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    tunel_id: i64,
    peticion_id: u64,
) {
    let resultado = tuneles::relanzar(estado, tunel_id, cliente_id).await;
    confirmar_escritura(estado).await;
    match resultado {
        Ok(()) => {
            responder(
                estado,
                cliente_id,
                MensajeServidor::Hecho {
                    peticion_id,
                    detalle: None,
                },
            )
            .await
        }
        Err(motivo) => responder_error(estado, cliente_id, motivo, Some(peticion_id)).await,
    }
}

/// `AbrirSftp`: deja el canal listo y contesta con el directorio de inicio del
/// usuario remoto.
async fn abrir_sftp(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    host_id: i64,
    peticion_id: Option<u64>,
    modo: sftp::ModoSftp,
) {
    match sftp::asegurar(estado, host_id, cliente_id, modo).await {
        Ok((_, dir_inicio)) => {
            let (usuario_conexion, uid_conexion) = sftp::datos_conexion(estado, host_id).await;
            responder(
                estado,
                cliente_id,
                MensajeServidor::SftpAbierto {
                    host_id,
                    dir_inicio,
                    peticion_id,
                    usuario_conexion,
                    uid_conexion,
                },
            )
            .await;
        }
        Err(motivo) => responder_error(estado, cliente_id, motivo, peticion_id).await,
    }
}

/// Sesión del canal del host, o el error que hay que contestar.
async fn sesion_o_error(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    host_id: i64,
    peticion_id: u64,
) -> Option<Arc<russh_sftp::client::SftpSession>> {
    match sftp::canal_abierto(estado, host_id).await {
        Some(sesion) => Some(sesion),
        None => {
            responder_error(
                estado,
                cliente_id,
                "no hay canal SFTP abierto para ese host".to_string(),
                Some(peticion_id),
            )
            .await;
            None
        }
    }
}

/// Traduce el fallo de una operación SFTP y, si el canal se perdió, lo cierra
/// y marca en error sus transferencias.
async fn fallo_sftp(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    host_id: i64,
    motivo: String,
) -> String {
    if motivo.contains("se cayó la conexión") {
        sftp::perdido(estado, host_id).await;
    }
    motivo
}

async fn listar_dir(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    host_id: i64,
    ruta: String,
    peticion_id: u64,
) {
    let Some(sesion) = sesion_o_error(estado, cliente_id, host_id, peticion_id).await else {
        return;
    };
    match sftp::listar(&sesion, &ruta).await {
        Ok(mut entradas) => {
            sftp::nombres(estado, host_id)
                .await
                .nombrar_entradas(&mut entradas);
            responder(
                estado,
                cliente_id,
                MensajeServidor::DirListado {
                    host_id,
                    ruta,
                    entradas,
                    peticion_id,
                },
            )
            .await;
        }
        Err(motivo) => {
            let motivo = fallo_sftp(estado, host_id, motivo).await;
            responder_error(estado, cliente_id, motivo, Some(peticion_id)).await;
        }
    }
}

async fn borrar_remoto(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    host_id: i64,
    rutas: Vec<String>,
    peticion_id: u64,
) {
    let Some(sesion) = sesion_o_error(estado, cliente_id, host_id, peticion_id).await else {
        return;
    };
    for ruta in &rutas {
        if let Err(motivo) = sftp::borrar(&sesion, ruta).await {
            let motivo = fallo_sftp(estado, host_id, motivo).await;
            responder_error(estado, cliente_id, motivo, Some(peticion_id)).await;
            return;
        }
    }
    // El efecto ya se ha producido: se anota ahora.
    let estado_bloqueado = estado.lock().await;
    let _ = estado_bloqueado.bd.send(OrdenBd::Anotar {
        tipo: crate::registro::BORRADO_REMOTO.to_string(),
        host_id: Some(host_id),
        identidad_id: None,
        detalle: format!(
            "borrado remoto de {} ruta(s) · {}",
            rutas.len(),
            rutas.join(", ")
        ),
        resultado: ResultadoRegistro::Ok,
    });
    drop(estado_bloqueado);
    // `Hecho` sale con la fila ya escrita (T21): quien lo reciba puede leer
    // `REGISTRO` y encontrarla.
    confirmar_escritura(estado).await;
    responder(
        estado,
        cliente_id,
        MensajeServidor::Hecho {
            peticion_id,
            detalle: None,
        },
    )
    .await;
}

async fn renombrar_remoto(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    host_id: i64,
    de: String,
    a: String,
    peticion_id: u64,
) {
    let Some(sesion) = sesion_o_error(estado, cliente_id, host_id, peticion_id).await else {
        return;
    };
    match sftp::renombrar(&sesion, &de, &a).await {
        Ok(()) => {
            responder(
                estado,
                cliente_id,
                MensajeServidor::Hecho {
                    peticion_id,
                    detalle: None,
                },
            )
            .await;
        }
        Err(motivo) => {
            let motivo = fallo_sftp(estado, host_id, motivo).await;
            responder_error(estado, cliente_id, motivo, Some(peticion_id)).await;
        }
    }
}

async fn crear_dir_remoto(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    host_id: i64,
    ruta: String,
    peticion_id: u64,
) {
    let Some(sesion) = sesion_o_error(estado, cliente_id, host_id, peticion_id).await else {
        return;
    };
    match sftp::crear_dir(&sesion, &ruta).await {
        Ok(()) => {
            responder(
                estado,
                cliente_id,
                MensajeServidor::Hecho {
                    peticion_id,
                    detalle: None,
                },
            )
            .await;
        }
        Err(motivo) => {
            let motivo = fallo_sftp(estado, host_id, motivo).await;
            responder_error(estado, cliente_id, motivo, Some(peticion_id)).await;
        }
    }
}

async fn descargar_temporal(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    host_id: i64,
    ruta: String,
    peticion_id: u64,
    edicion: bool,
) {
    let Some(sesion) = sesion_o_error(estado, cliente_id, host_id, peticion_id).await else {
        return;
    };
    let rutas = estado.lock().await.rutas.clone();
    match sftp::copia_temporal(&rutas, &sesion, &ruta, edicion).await {
        Ok(temporal) => {
            responder(
                estado,
                cliente_id,
                MensajeServidor::RutaTemporal {
                    ruta: temporal,
                    peticion_id,
                },
            )
            .await;
        }
        Err(motivo) => {
            let motivo = fallo_sftp(estado, host_id, motivo).await;
            responder_error(estado, cliente_id, motivo, Some(peticion_id)).await;
        }
    }
}

/// `StatRemoto`: metadatos de una ruta sin seguir enlaces; sin entrada si no
/// existe.
async fn stat_remoto(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    host_id: i64,
    ruta: String,
    peticion_id: u64,
) {
    let Some(sesion) = sesion_o_error(estado, cliente_id, host_id, peticion_id).await else {
        return;
    };
    match sftp::stat(&sesion, &ruta).await {
        Ok(mut entrada) => {
            if let Some(entrada) = entrada.as_mut() {
                let nombres = sftp::nombres(estado, host_id).await;
                entrada.propietario = nombres.nombrar(entrada.propietario.take());
            }
            responder(
                estado,
                cliente_id,
                MensajeServidor::Stat {
                    peticion_id,
                    entrada,
                },
            )
            .await;
        }
        Err(motivo) => {
            let motivo = fallo_sftp(estado, host_id, motivo).await;
            responder_error(estado, cliente_id, motivo, Some(peticion_id)).await;
        }
    }
}

/// `CambiarPermisos`: aplica el modo con su máscara, anota `permisos_cambiados`
/// cuando el efecto se ha producido y contesta `Hecho` con afectados y errores
/// tras la barrera del hilo escritor.
async fn cambiar_permisos(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    host_id: i64,
    peticion: sftp::PeticionPermisos,
    peticion_id: u64,
) {
    if peticion.rutas.is_empty() {
        let motivo = "no hay rutas a las que cambiar los permisos".to_string();
        responder_error(estado, cliente_id, motivo, Some(peticion_id)).await;
        return;
    }
    let Some(sesion) = sesion_o_error(estado, cliente_id, host_id, peticion_id).await else {
        return;
    };
    let resultado = sftp::cambiar_permisos(&sesion, &peticion).await;
    // Se anota si hubo efecto (aunque la conexión se cayera a medias) o si se
    // intentó y falló: el registro dice lo que pasó de verdad.
    if resultado.afectados > 0 || resultado.caida.is_none() {
        let estado_bloqueado = estado.lock().await;
        let _ = estado_bloqueado.bd.send(OrdenBd::Anotar {
            tipo: crate::registro::PERMISOS_CAMBIADOS.to_string(),
            host_id: Some(host_id),
            identidad_id: None,
            detalle: resultado.detalle_registro(&peticion),
            resultado: if resultado.errores.is_empty() && resultado.caida.is_none() {
                ResultadoRegistro::Ok
            } else {
                ResultadoRegistro::Error
            },
        });
    }
    // `Hecho` (o el error) sale con la fila ya escrita (T21).
    confirmar_escritura(estado).await;
    if let Some(motivo) = resultado.caida.clone() {
        let motivo = fallo_sftp(estado, host_id, motivo).await;
        let motivo = format!("{motivo} ({} antes de caer)", resultado.detalle());
        responder_error(estado, cliente_id, motivo, Some(peticion_id)).await;
        return;
    }
    responder(
        estado,
        cliente_id,
        MensajeServidor::Hecho {
            peticion_id,
            detalle: Some(resultado.detalle()),
        },
    )
    .await;
}

/// `ListarArbol`: recorre el directorio remoto y contesta por bloques. Abre el
/// canal si hace falta (como `Transferir`): una sincronización guardada se
/// puede planificar sin haber pasado por Archivos.
async fn listar_arbol(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    host_id: i64,
    peticion: sftp::PeticionArbol,
    peticion_id: u64,
) {
    // Una ruta vacía sería la raíz del host entero: nunca es lo que se quiso.
    if peticion.ruta.trim().is_empty() {
        let motivo = "falta la ruta del directorio".to_string();
        responder_error(estado, cliente_id, motivo, Some(peticion_id)).await;
        return;
    }
    let sesion = match sftp::asegurar(estado, host_id, cliente_id, sftp::ModoSftp::Archivos).await {
        Ok((sesion, _)) => sesion,
        Err(motivo) => {
            responder_error(estado, cliente_id, motivo, Some(peticion_id)).await;
            return;
        }
    };
    let nombres = sftp::nombres(estado, host_id).await;
    let (mut recorrido, mut magiignore) =
        match sftp::RecorridoArbol::abrir(&sesion, &peticion, nombres).await {
            Ok(abierto) => abierto,
            Err(motivo) => {
                let motivo = fallo_sftp(estado, host_id, motivo).await;
                responder_error(estado, cliente_id, motivo, Some(peticion_id)).await;
                return;
            }
        };
    loop {
        let (entradas, fin) = match recorrido.siguiente(&sesion).await {
            Ok(bloque) => bloque,
            Err(motivo) => {
                let motivo = fallo_sftp(estado, host_id, motivo).await;
                responder_error(estado, cliente_id, motivo, Some(peticion_id)).await;
                return;
            }
        };
        let mensaje = MensajeServidor::Arbol {
            peticion_id,
            entradas,
            magiignore: magiignore.take(),
            excluidos: if fin { recorrido.excluidos() } else { 0 },
            fin,
        };
        // Si la ventana que lo pidió ya no está, no se sigue leyendo el host
        // para nadie.
        {
            let estado_bloqueado = estado.lock().await;
            let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) else {
                return;
            };
            difusion::enviar(cliente, mensaje);
        }
        if fin {
            return;
        }
    }
}

async fn borrar_temporal(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    ruta: String,
) {
    let rutas = estado.lock().await.rutas.clone();
    if let Err(motivo) = sftp::borrar_temporal(&rutas, &ruta) {
        responder_error(estado, cliente_id, motivo, None).await;
    }
}

async fn transferir(
    estado: &Arc<tokio::sync::Mutex<EstadoServidor>>,
    cliente_id: u32,
    peticion: transferencias::PeticionTransferir,
) {
    let host_id = peticion.host_id;
    let peticion_id = peticion.peticion_id;
    // Una petición mal formada (rutas de borrado fuera de la raíz…) se
    // rechaza antes de abrir nada.
    if let Err(motivo) = transferencias::validar_peticion(&peticion) {
        responder_error(estado, cliente_id, motivo, peticion_id).await;
        return;
    }
    // El canal debe estar abierto: la vista Archivos lo pide al entrar.
    if sftp::canal_abierto(estado, host_id).await.is_none() {
        if let Err(motivo) =
            sftp::asegurar(estado, host_id, cliente_id, sftp::ModoSftp::Archivos).await
        {
            responder_error(estado, cliente_id, motivo, peticion_id).await;
            return;
        }
    }
    match transferencias::encolar(estado, cliente_id, peticion).await {
        Ok(_) => {
            if let Some(peticion_id) = peticion_id {
                responder(
                    estado,
                    cliente_id,
                    MensajeServidor::Hecho {
                        peticion_id,
                        detalle: None,
                    },
                )
                .await;
            }
        }
        Err(motivo) => responder_error(estado, cliente_id, motivo, peticion_id).await,
    }
}

async fn cancelar_transferencia(estado: &Arc<tokio::sync::Mutex<EstadoServidor>>, id: u32) {
    transferencias::cancelar(estado, id).await;
}

async fn limpiar_transferencias(estado: &Arc<tokio::sync::Mutex<EstadoServidor>>) {
    let mut estado_bloqueado = estado.lock().await;
    if estado_bloqueado.transferencias.limpiar() > 0 {
        estado_bloqueado.difusion_cola.marcar(true);
    }
}

// ---------------------------------------------------------------- CLI

/// Imprime la cola de transferencias: en curso y en cola, por host.
fn imprime_cola(transferencias: &[crate::protocolo::InfoTransferencia]) {
    let vivas: Vec<&crate::protocolo::InfoTransferencia> = transferencias
        .iter()
        .filter(|fila| !fila.estado.terminada())
        .collect();
    if vivas.is_empty() {
        println!("Sin transferencias en curso ni en cola.");
        return;
    }
    let en_curso = vivas
        .iter()
        .filter(|fila| fila.estado == crate::protocolo::EstadoTransferencia::EnCurso)
        .count();
    let en_cola = vivas.len() - en_curso;
    println!(
        "Cola de transferencias: {en_curso} en curso · {en_cola} en cola · {} terminada(s) conservada(s)",
        transferencias.len() - vivas.len()
    );
    println!(
        "{:<5} {:<10} {:<9} {:<22} {:<22} PROGRESO",
        "ID", "ESTADO", "DIRECCIÓN", "HOST", "ORIGEN → DESTINO"
    );
    for fila in vivas {
        println!(
            "{:<5} {:<10} {:<9} {:<22} {:<22} {} % · {} B de {} B",
            fila.id,
            fila.estado.texto(),
            fila.direccion.texto(),
            recortar_texto(&fila.host_nombre, 22),
            recortar_texto(&format!("{} → {}", fila.origen, fila.destino), 22),
            fila.porcentaje(),
            fila.bytes_hechos,
            fila.bytes_total,
        );
    }
}

/// Túneles activos con su escucha, destino, host, conexiones y tráfico.
fn imprime_tuneles(tuneles: &[crate::protocolo::InfoTunel]) {
    let activos: Vec<crate::protocolo::InfoTunel> = tuneles
        .iter()
        .filter(|tunel| tunel.estado != crate::protocolo::EstadoTunelRemoto::Inactivo)
        .cloned()
        .collect();
    if activos.is_empty() {
        println!("Sin túneles activos.");
        return;
    }
    println!("Túneles activos: {}", activos.len());
    println!(
        "{:<8} {:<10} {:<7} {:<22} {:<22} {:<8} {:<9} TRÁFICO",
        "ID", "ESTADO", "TIPO", "ESCUCHA", "DESTINO", "HOST", "CONEX."
    );
    for tunel in &activos {
        let destino = tunel
            .destino
            .clone()
            .unwrap_or_else(|| "(socks5)".to_string());
        println!(
            "{:<8} {:<10} {:<7} {:<22} {:<22} {:<8} {:<9} ↓ {} ↑ {}",
            tunel.tunel_id,
            tunel.estado.texto(),
            tunel.tipo,
            recortar_texto(tunel.escucha_mostrada(), 22),
            recortar_texto(&destino, 22),
            recortar_texto(&tunel.host_nombre, 8),
            format!("{} ({})", tunel.conexiones, tunel.aceptadas),
            crate::archivos::tamano_legible(tunel.bytes_bajados),
            crate::archivos::tamano_legible(tunel.bytes_subidos),
        );
    }
    if let Some(caido) = activos
        .iter()
        .find(|tunel| tunel.estado == crate::protocolo::EstadoTunelRemoto::Caido)
    {
        if let Some(error) = &caido.ultimo_error {
            println!("Último fallo: {} · {error}", caido.nombre);
        }
    }
}

/// Ejecuciones de snippets en curso: snippet, hosts y progreso.
fn imprime_ejecuciones(ejecuciones: &[crate::protocolo::InfoEjecucion]) {
    let en_curso: Vec<&crate::protocolo::InfoEjecucion> = ejecuciones
        .iter()
        .filter(|ejecucion| ejecucion.estado == crate::protocolo::EstadoEjecucion::EnCurso)
        .collect();
    if en_curso.is_empty() {
        println!("Sin ejecuciones de snippets en curso.");
        return;
    }
    println!("Ejecuciones en curso: {}", en_curso.len());
    println!(
        "{:<5} {:<28} {:<7} {:<8} {:<8} PROGRESO",
        "ID", "SNIPPET", "HOSTS", "OK", "FALLO"
    );
    for ejecucion in en_curso {
        let cuenta = |estados: &[crate::protocolo::EstadoHostEjecucion]| {
            ejecucion
                .hosts
                .iter()
                .filter(|host| estados.contains(&host.estado))
                .count()
        };
        use crate::protocolo::EstadoHostEjecucion as E;
        let terminados = ejecucion
            .hosts
            .iter()
            .filter(|host| host.estado.es_final())
            .count();
        println!(
            "{:<5} {:<28} {:<7} {:<8} {:<8} {terminados}/{} terminados",
            ejecucion.id,
            recortar_texto(&ejecucion.nombre, 28),
            ejecucion.hosts.len(),
            cuenta(&[E::Ok]),
            cuenta(&[E::Fallo, E::Error]),
            ejecucion.hosts.len(),
        );
    }
}

/// Recorta un texto a un ancho, con puntos suspensivos si sobra.
fn recortar_texto(texto: &str, ancho: usize) -> String {
    if texto.chars().count() <= ancho {
        return texto.to_string();
    }
    let recortado: String = texto.chars().take(ancho.saturating_sub(1)).collect();
    format!("{recortado}…")
}

/// Las líneas de la cabecera de `magi servidor estado` (Fase 9, §6.3): versión
/// de la app del servidor, protocolo y pid; aviso si no es la versión de este
/// binario; y el recuento de lo que custodia, si el servidor lo informa (un
/// servidor anterior a la v6 no sabe decirlo). El recuento acaba con las
/// peticiones de agente pendientes o en curso (Fase 18): se añade al final, sin
/// tocar lo que ya había.
fn lineas_cabecera_servidor(
    version_app: Option<&str>,
    version: u32,
    pid: Option<u32>,
    clientes: Option<u32>,
    trabajo: Option<&crate::protocolo::TrabajoServidor>,
) -> Vec<String> {
    let mut lineas = Vec::new();
    let version_app = version_app.unwrap_or("desconocida");
    let pid = pid.map(|pid| format!(" · pid {pid}")).unwrap_or_default();
    lineas.push(format!("servidor {version_app} · protocolo {version}{pid}"));
    let actual = env!("CARGO_PKG_VERSION");
    if version > VERSION_PROTOCOLO {
        lineas.push(format!(
            "! el servidor es más nuevo que este magi ({actual}); actualiza MAGI: este binario no puede ni debe pararlo"
        ));
    } else if version_app != actual || version != VERSION_PROTOCOLO {
        lineas.push(format!(
            "! el servidor es de otra versión que este magi ({actual}); al abrir magi se sustituirá o te preguntará"
        ));
    }
    lineas.push(match trabajo {
        Some(trabajo) => format!(
            "sesiones {} · clientes {} · transferencias {} · túneles {} · túneles temporales {} · ejecuciones {} · acciones de servicio {} · agentes {}",
            trabajo.sesiones,
            clientes.unwrap_or(0),
            trabajo.transferencias,
            trabajo.tuneles,
            trabajo.tuneles_temporales,
            trabajo.ejecuciones,
            trabajo.acciones_servicio,
            trabajo.agentes,
        ),
        None => "la versión anterior no informa de lo que custodia".to_string(),
    });
    lineas
}

fn imprime_cabecera_servidor(
    version_app: Option<&str>,
    version: u32,
    pid: Option<u32>,
    clientes: Option<u32>,
    trabajo: Option<&crate::protocolo::TrabajoServidor>,
) {
    for linea in lineas_cabecera_servidor(version_app, version, pid, clientes, trabajo) {
        println!("{linea}");
    }
}

/// Lo que el servidor manda pegado a la `Bienvenida` y que `magi servidor estado`
/// y `magi servidor parar` necesitan: la lista de escritorios (solo si hay
/// alguno) y la actividad de los agentes (solo si hay algo, y trae lo que corre
/// aunque no salga en la lista de peticiones).
#[derive(Default)]
struct AnexosBienvenida {
    escritorios: Vec<crate::protocolo::InfoEscritorio>,
    actividad_agentes: Vec<crate::agentes::peticiones::InfoActividadAgente>,
}

/// Peticiones de agente pendientes o en curso que el servidor custodia, con lo
/// que dice la `Bienvenida` (las que esperan aprobación y las aprobadas en
/// curso, con su host) y la actividad (que trae además las que corren sin pedir
/// aprobación: lecturas largas y snippets no críticos, solo con el nombre del
/// host).
fn peticiones_de_agente_vivas(
    visibles: &[crate::agentes::peticiones::InfoPeticionAgente],
    actividad: &[crate::agentes::peticiones::InfoActividadAgente],
) -> usize {
    visibles.len() + peticiones_de_agente_ocultas(visibles, actividad)
}

/// Las peticiones en curso que no salen en la lista de las que esperan
/// aprobación (no pasan por ella): solo se las conoce por la actividad.
fn peticiones_de_agente_ocultas(
    visibles: &[crate::agentes::peticiones::InfoPeticionAgente],
    actividad: &[crate::agentes::peticiones::InfoActividadAgente],
) -> usize {
    let conocidas: std::collections::HashSet<u64> =
        visibles.iter().map(|peticion| peticion.id).collect();
    actividad
        .iter()
        .filter(|fila| {
            fila.estado == crate::agentes::protocolo::EstadoPeticion::EnCurso
                && !conocidas.contains(&fila.id)
        })
        .count()
}

/// Lee la respuesta al saludo (Bienvenida o rechazo) y, si es una Bienvenida, lo
/// que el servidor manda justo detrás: la actividad de los agentes y la lista de
/// escritorios (en ese orden; cada una solo si hay algo). No hay marca de fin: se
/// pide `Listar` y se lee hasta su respuesta, que llega detrás de todo lo que ya
/// estaba en cola (como hace `consultar_trabajo`), sin esperar un tiempo fijo. Si
/// el servidor no contesta en 3 s, se sigue con lo que haya llegado.
async fn leer_bienvenida(stream: &mut UnixStream) -> Result<(MensajeServidor, AnexosBienvenida)> {
    let futura = async {
        let (lectura, mut escritura) = stream.split();
        let mut lector = FramedRead::new(
            lectura,
            LinesCodec::new_with_max_length(crate::protocolo::LINEA_MAXIMA),
        );
        let Some(Ok(linea)) = lector.next().await else {
            bail!("el servidor cerró la conexión");
        };
        let mensaje = decodificar::<MensajeServidor>(&linea).map_err(anyhow::Error::msg)?;
        let mut anexos = AnexosBienvenida::default();
        if matches!(mensaje, MensajeServidor::Bienvenida { .. }) {
            let listar = codificar(&MensajeCliente::Listar).context("serializando Listar")?;
            if escritura
                .write_all(format!("{listar}\n").as_bytes())
                .await
                .is_ok()
            {
                let fin = tokio::time::Instant::now() + Duration::from_secs(3);
                while let Ok(Some(Ok(linea))) = tokio::time::timeout_at(fin, lector.next()).await {
                    match decodificar::<MensajeServidor>(&linea) {
                        Ok(MensajeServidor::ActividadAgentes { lista }) => {
                            anexos.actividad_agentes = lista;
                        }
                        Ok(MensajeServidor::Escritorios { lista }) => anexos.escritorios = lista,
                        Ok(MensajeServidor::Sesiones { .. }) => break,
                        _ => {}
                    }
                }
            }
        }
        Ok((mensaje, anexos))
    };
    tokio::time::timeout(Duration::from_secs(5), futura)
        .await
        .map_err(|_| anyhow::anyhow!("el servidor no respondió en 5 s"))?
}

/// `magi servidor estado`: pid, versión de protocolo, sesiones, clientes y la
/// cola de transferencias (en curso y en cola por host).
pub async fn estado_cli(rutas: &Rutas) -> Result<i32> {
    let ruta = ruta_socket(rutas);
    let mut stream = match UnixStream::connect(&ruta).await {
        Ok(stream) => stream,
        Err(_) => {
            println!(
                "No hay servidor de sesiones en marcha ({}).",
                ruta.display()
            );
            return Ok(1);
        }
    };
    let pid_par = pid_del_par(&stream);
    saludo_y_envio(&mut stream).await?;
    let (respuesta, anexos) = leer_bienvenida(&mut stream).await?;
    let escritorios = anexos.escritorios;
    match respuesta {
        MensajeServidor::Bienvenida {
            version,
            version_app,
            pid,
            clientes,
            sesiones,
            transferencias,
            tuneles,
            tuneles_temporales,
            ejecuciones,
            acciones_servicio,
            peticiones_agente,
            ..
        } => {
            let trabajo = crate::protocolo::TrabajoServidor {
                agentes: peticiones_de_agente_vivas(&peticiones_agente, &anexos.actividad_agentes)
                    as u32,
                sesiones: sesiones.len() as u32,
                transferencias: transferencias
                    .iter()
                    .filter(|transferencia| !transferencia.estado.terminada())
                    .count() as u32,
                tuneles: tuneles
                    .iter()
                    .filter(|tunel| tunel.estado.en_marcha())
                    .count() as u32,
                escritorios: escritorios.len() as u32,
                tuneles_temporales: tuneles_temporales.len() as u32,
                ejecuciones: ejecuciones
                    .iter()
                    .filter(|ejecucion| {
                        ejecucion.estado == crate::protocolo::EstadoEjecucion::EnCurso
                    })
                    .count() as u32,
                acciones_servicio: acciones_servicio.len() as u32,
            };
            imprime_cabecera_servidor(
                Some(&version_app),
                version,
                Some(pid),
                Some(clientes),
                Some(&trabajo),
            );
            if sesiones.is_empty() {
                println!("Sin sesiones abiertas.");
            } else {
                println!(
                    "{:<6} {:<10} {:<24} {:<12} {:<8} IDENTIDAD",
                    "ID", "ESTADO", "PESTAÑA", "DESDE", "VENT."
                );
                for sesion in sesiones {
                    let desde = chrono::DateTime::from_timestamp(sesion.abierta_en, 0)
                        .map(|fecha| fecha.format("%H:%M").to_string())
                        .unwrap_or_default();
                    println!(
                        "{:<6} {:<10} {:<24} {:<12} {:<8} {}",
                        sesion.id,
                        formato_estado(&sesion.estado),
                        sesion.nombre,
                        desde,
                        sesion.ventanas,
                        sesion.identidad,
                    );
                }
            }
            if escritorios.is_empty() {
                println!("Sin escritorios abiertos.");
            } else {
                println!(
                    "{:<6} {:<10} {:<12} {:<24} TIPO",
                    "ID", "ESTADO", "DESDE", "PESTAÑA"
                );
                for escritorio in &escritorios {
                    let desde = chrono::DateTime::from_timestamp(escritorio.desde, 0)
                        .map(|fecha| fecha.format("%H:%M").to_string())
                        .unwrap_or_default();
                    println!(
                        "{:<6} {:<10} {:<12} {:<24} {}",
                        escritorio.id,
                        escritorio.estado.como_texto(),
                        desde,
                        escritorio.nombre,
                        escritorio.tipo.etiqueta(),
                    );
                }
            }
            imprime_cola(&transferencias);
            imprime_tuneles(&tuneles);
            imprime_ejecuciones(&ejecuciones);
            Ok(0)
        }
        MensajeServidor::VersionIncompatible {
            version,
            pid,
            version_app,
            clientes,
            trabajo,
        } => {
            // El pid del kernel antes que el que dice el propio servidor.
            let pid = pid_par.or(pid);
            imprime_cabecera_servidor(
                version_app.as_deref(),
                version,
                pid,
                clientes,
                trabajo.as_ref(),
            );
            println!(
                "El servidor{} habla la versión de protocolo {version} y este MAGI la {VERSION_PROTOCOLO}: ciérralo con «magi servidor parar» y vuelve a abrir.",
                pid.map(|pid| format!(" (pid {pid})")).unwrap_or_default()
            );
            Ok(1)
        }
        MensajeServidor::Error { mensaje, .. } => {
            println!("Error del servidor: {mensaje}");
            Ok(1)
        }
        _ => {
            println!("Respuesta inesperada del servidor.");
            Ok(1)
        }
    }
}

// --------------------------------------------- consulta de `magi sincronizar`

/// Plazo con el que `magi sincronizar` pregunta al servidor de sesiones antes de
/// aplicar borrados de hosts y túneles (R83): cubre conectar, saludar y leer la
/// respuesta.
pub const PLAZO_CONSULTA_SERVIDOR: Duration = Duration::from_secs(5);

/// Lo que el servidor de sesiones tiene en marcha en un host: lo que impide
/// borrarlo desde la sincronización.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrabajoDeHost {
    /// Pestañas abiertas o abriéndose.
    pub sesiones: u32,
    /// Transferencias en cola o en curso.
    pub transferencias: u32,
    /// Túneles levantados (o a punto) y túneles temporales.
    pub tuneles: u32,
    pub ejecuciones: u32,
    pub acciones_servicio: u32,
    pub escritorios: u32,
    /// Peticiones de agentes de IA pendientes o en curso (Fase 18).
    pub agentes: u32,
}

impl TrabajoDeHost {
    /// ¿Hay algo en marcha?
    pub fn hay(&self) -> bool {
        *self != TrabajoDeHost::default()
    }

    /// Lo que hay, en una línea («1 sesión(es), 2 transferencia(s)»).
    pub fn describir(&self) -> String {
        let partes: Vec<String> = [
            (self.sesiones, "sesión(es)"),
            (self.escritorios, "escritorio(s)"),
            (self.transferencias, "transferencia(s)"),
            (self.tuneles, "túnel(es)"),
            (self.ejecuciones, "ejecución(es)"),
            (self.acciones_servicio, "acción(es) de servicio"),
            (self.agentes, "petición(es) de agente"),
        ]
        .into_iter()
        .filter(|(cuantas, _)| *cuantas > 0)
        .map(|(cuantas, nombre)| format!("{cuantas} {nombre}"))
        .collect();
        partes.join(", ")
    }
}

/// Respuesta de `consultar_trabajo`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConsultaServidor {
    /// No hay servidor de sesiones (el socket no existe o nadie lo atiende):
    /// sin servidor no hay trabajo vivo.
    Sin,
    /// Hay algo al otro lado, pero no se sabe qué custodia: es de otra
    /// versión, no respondió en el plazo o habló mal. Con esto, la
    /// sincronización aplaza todos los borrados de hosts y túneles: «sin
    /// respuesta» no es «sin trabajo».
    Fallo(String),
    /// El servidor de esta versión respondió: el trabajo vivo de cada host
    /// (los hosts sin trabajo no aparecen).
    Trabajo(std::collections::BTreeMap<i64, TrabajoDeHost>),
}

/// Agrupa por host lo que el servidor custodia, con el mismo criterio que la
/// TUI para decidir si un host tiene trabajo vivo: sesiones abiertas o
/// abriéndose, transferencias sin terminar, túneles en marcha (también
/// parándose: siguen escuchando), ejecuciones en curso, acciones de servicio,
/// túneles temporales, escritorios y peticiones de agente pendientes o en curso
/// (las que la lista de la `Bienvenida` lleva, con su host; las que corren sin
/// pedir aprobación no salen en ella: ver [`consultar_trabajo`]).
#[allow(clippy::too_many_arguments)] // una lista por cada tipo de trabajo que custodia el servidor
pub fn trabajo_por_host(
    sesiones: &[crate::protocolo::InfoSesion],
    transferencias: &[crate::protocolo::InfoTransferencia],
    tuneles: &[crate::protocolo::InfoTunel],
    ejecuciones: &[crate::protocolo::InfoEjecucion],
    acciones_servicio: &[magi_nucleo::servicios::InfoAccion],
    tuneles_temporales: &[crate::protocolo::InfoTunelTemporal],
    escritorios: &[crate::protocolo::InfoEscritorio],
    peticiones_agente: &[crate::agentes::peticiones::InfoPeticionAgente],
) -> std::collections::BTreeMap<i64, TrabajoDeHost> {
    use crate::protocolo::{EstadoEjecucion, EstadoSesionRemota, EstadoTunelRemoto};
    let mut hosts: std::collections::BTreeMap<i64, TrabajoDeHost> =
        std::collections::BTreeMap::new();
    for sesion in sesiones {
        if matches!(
            sesion.estado,
            EstadoSesionRemota::Abierta | EstadoSesionRemota::Abriendo
        ) {
            hosts.entry(sesion.host_id).or_default().sesiones += 1;
        }
    }
    for transferencia in transferencias {
        if !transferencia.estado.terminada() {
            hosts
                .entry(transferencia.host_id)
                .or_default()
                .transferencias += 1;
        }
    }
    for tunel in tuneles {
        if tunel.estado.en_marcha() || tunel.estado == EstadoTunelRemoto::Parando {
            hosts.entry(tunel.host_id).or_default().tuneles += 1;
        }
    }
    for ejecucion in ejecuciones {
        if ejecucion.estado != EstadoEjecucion::EnCurso {
            continue;
        }
        let mut vistos: Vec<i64> = Vec::new();
        for host in &ejecucion.hosts {
            if !vistos.contains(&host.host_id) {
                vistos.push(host.host_id);
                hosts.entry(host.host_id).or_default().ejecuciones += 1;
            }
        }
    }
    for accion in acciones_servicio {
        hosts.entry(accion.host_id).or_default().acciones_servicio += 1;
    }
    for temporal in tuneles_temporales {
        hosts.entry(temporal.host_id).or_default().tuneles += 1;
    }
    for escritorio in escritorios {
        hosts.entry(escritorio.host_id).or_default().escritorios += 1;
    }
    // Todas las de la lista están pendientes o en curso.
    for peticion in peticiones_agente {
        hosts.entry(peticion.host_id).or_default().agentes += 1;
    }
    hosts
}

/// Texto de un plazo para los mensajes («5 s», «300 ms»).
fn texto_plazo(plazo: Duration) -> String {
    if plazo.as_millis() >= 1000 && plazo.subsec_millis() == 0 {
        format!("{} s", plazo.as_secs())
    } else {
        format!("{} ms", plazo.as_millis())
    }
}

/// Pregunta al servidor de sesiones qué tiene en marcha, para decidir si un
/// borrado de host o de túnel que llega por la sincronización puede aplicarse
/// (R83). Usa el mismo saludo que `magi servidor estado`, con un plazo para todo
/// (conectar, saludar y leer) y **nunca arranca el servidor**.
///
/// - Socket ausente o conexión rechazada: `Sin` (no hay quien tenga trabajo).
/// - Servidor de otra versión, error, respuesta que no se entiende o plazo
///   agotado: `Fallo` (no se sabe, y no se confunde con «sin trabajo»).
/// - Servidor de esta versión: `Trabajo`, por host.
///
/// Tras la `Bienvenida` pide `Listar` y lee hasta su respuesta: la lista de
/// escritorios, que el servidor solo manda si hay alguno, llega siempre antes,
/// así que se sabe cuándo ya no puede llegar sin esperar un tiempo fijo.
///
/// Las peticiones de agente pendientes o en curso que esperan aprobación cuentan
/// por su host. Las que corren sin pedirla (órdenes de lectura largas, snippets
/// no críticos) no salen en esa lista y la actividad solo trae el nombre de su
/// host, no su id: si hay alguna en marcha, la consulta es un `Fallo` (se
/// aplazan todos los borrados), nunca un «sin trabajo».
pub async fn consultar_trabajo(rutas: &Rutas, plazo: Duration) -> ConsultaServidor {
    match tokio::time::timeout(plazo, consultar_trabajo_sin_plazo(rutas)).await {
        Ok(consulta) => consulta,
        Err(_) => ConsultaServidor::Fallo(format!(
            "el servidor no respondió en {}",
            texto_plazo(plazo)
        )),
    }
}

async fn consultar_trabajo_sin_plazo(rutas: &Rutas) -> ConsultaServidor {
    use std::io::ErrorKind;
    let mut stream = match UnixStream::connect(ruta_socket(rutas)).await {
        Ok(stream) => stream,
        Err(error)
            if matches!(
                error.kind(),
                ErrorKind::NotFound | ErrorKind::ConnectionRefused
            ) =>
        {
            return ConsultaServidor::Sin;
        }
        Err(error) => {
            return ConsultaServidor::Fallo(format!(
                "no se pudo conectar con el servidor de sesiones: {error}"
            ));
        }
    };
    if let Err(error) = saludo_y_envio(&mut stream).await {
        return ConsultaServidor::Fallo(format!("no se pudo saludar al servidor: {error:#}"));
    }
    let (lectura, mut escritura) = stream.into_split();
    let mut lector = FramedRead::new(
        lectura,
        LinesCodec::new_with_max_length(crate::protocolo::LINEA_MAXIMA),
    );
    let Some(primera) = siguiente_mensaje(&mut lector).await else {
        return ConsultaServidor::Fallo("el servidor cerró la conexión sin responder".to_string());
    };
    let (transferencias, tuneles, ejecuciones, acciones, temporales, mut agentes) = match primera {
        Ok(MensajeServidor::Bienvenida {
            version,
            version_app,
            transferencias,
            tuneles,
            ejecuciones,
            acciones_servicio,
            tuneles_temporales,
            peticiones_agente,
            ..
        }) => {
            let propia = env!("CARGO_PKG_VERSION");
            if version != VERSION_PROTOCOLO || version_app != propia {
                return ConsultaServidor::Fallo(format!(
                    "el servidor es de otra versión ({}) que este magi ({propia})",
                    if version_app.is_empty() {
                        "desconocida"
                    } else {
                        &version_app
                    }
                ));
            }
            (
                transferencias,
                tuneles,
                ejecuciones,
                acciones_servicio,
                tuneles_temporales,
                peticiones_agente,
            )
        }
        Ok(MensajeServidor::VersionIncompatible {
            version,
            version_app,
            ..
        }) => {
            return ConsultaServidor::Fallo(format!(
                "el servidor es de otra versión ({}, protocolo {version}) que este magi ({}, protocolo {VERSION_PROTOCOLO})",
                version_app.as_deref().unwrap_or("desconocida"),
                env!("CARGO_PKG_VERSION"),
            ));
        }
        Ok(MensajeServidor::Error { mensaje, .. }) => {
            return ConsultaServidor::Fallo(format!("error del servidor: {mensaje}"));
        }
        Ok(_) => {
            return ConsultaServidor::Fallo("respuesta inesperada del servidor".to_string());
        }
        Err(motivo) => return ConsultaServidor::Fallo(motivo),
    };
    // La lista de escritorios solo se manda si hay alguno y va justo detrás de
    // la Bienvenida: se pide la lista de sesiones y se lee hasta su respuesta,
    // que llega después de todo lo que ya estaba en cola.
    let listar = match codificar(&MensajeCliente::Listar) {
        Ok(linea) => linea,
        Err(error) => {
            return ConsultaServidor::Fallo(format!("no se pudo preguntar al servidor: {error}"))
        }
    };
    if let Err(error) = escritura.write_all(format!("{listar}\n").as_bytes()).await {
        return ConsultaServidor::Fallo(format!("no se pudo preguntar al servidor: {error}"));
    }
    let mut escritorios = Vec::new();
    let mut actividad_agentes = Vec::new();
    // Las sesiones de la respuesta a `Listar` son las más recientes: sustituyen
    // a las de la Bienvenida.
    let sesiones = loop {
        let Some(mensaje) = siguiente_mensaje(&mut lector).await else {
            return ConsultaServidor::Fallo(
                "el servidor cerró la conexión sin responder".to_string(),
            );
        };
        match mensaje {
            Ok(MensajeServidor::Escritorios { lista }) => escritorios = lista,
            // Las listas completas de los agentes: la última que llega es la
            // más reciente.
            Ok(MensajeServidor::PeticionesAgente { lista }) => agentes = lista,
            Ok(MensajeServidor::ActividadAgentes { lista }) => actividad_agentes = lista,
            Ok(MensajeServidor::Sesiones { lista }) => break lista,
            Ok(MensajeServidor::Error { mensaje, .. }) => {
                return ConsultaServidor::Fallo(format!("error del servidor: {mensaje}"));
            }
            // El resto de difusiones (túneles, transferencias, avisos...) no
            // cambian lo que ya se sabe: la Bienvenida lo traía todo.
            Ok(_) => {}
            Err(motivo) => return ConsultaServidor::Fallo(motivo),
        }
    };
    // Lo que corre sin pedir aprobación solo se conoce por la actividad, sin el
    // id de su host: sin poder decir en qué host está, no se dice que no hay.
    let ocultas = peticiones_de_agente_ocultas(&agentes, &actividad_agentes);
    if ocultas > 0 {
        return ConsultaServidor::Fallo(format!(
            "hay {ocultas} petición(es) de agente en curso (lecturas largas o snippets) sin host conocido"
        ));
    }
    ConsultaServidor::Trabajo(trabajo_por_host(
        &sesiones,
        &transferencias,
        &tuneles,
        &ejecuciones,
        &acciones,
        &temporales,
        &escritorios,
        &agentes,
    ))
}

/// Siguiente mensaje del servidor: `None` si cerró la conexión; `Err` con el
/// motivo si habló mal (línea demasiado larga, JSON que no se entiende).
async fn siguiente_mensaje(
    lector: &mut FramedRead<tokio::net::unix::OwnedReadHalf, LinesCodec>,
) -> Option<std::result::Result<MensajeServidor, String>> {
    match lector.next().await? {
        Ok(linea) => Some(
            decodificar::<MensajeServidor>(&linea)
                .map_err(|error| format!("respuesta del servidor no válida: {error}")),
        ),
        Err(error) => Some(Err(format!("respuesta del servidor no válida: {error}"))),
    }
}

/// Trabajo que se perdería al parar el servidor, para el aviso de
/// `magi servidor parar`. `None` si no hay nada que perder. Incluye las
/// transferencias en curso o en cola (parar aborta la cola y se pierden), las
/// ejecuciones en curso y las peticiones de agente pendientes o en curso (el
/// apagado las cancela: lo pendiente se pierde y lo aprobado que corre se corta a
/// medias), además de sesiones y túneles.
#[allow(clippy::too_many_arguments)] // una cuenta por cada tipo de trabajo que custodia el servidor
fn trabajo_que_se_pierde(
    sesiones: usize,
    escritorios: usize,
    transferencias: usize,
    tuneles: usize,
    tuneles_temporales: usize,
    ejecuciones: usize,
    acciones_servicio: usize,
    agentes: usize,
) -> Option<String> {
    if sesiones == 0
        && escritorios == 0
        && transferencias == 0
        && tuneles == 0
        && tuneles_temporales == 0
        && ejecuciones == 0
        && acciones_servicio == 0
        && agentes == 0
    {
        return None;
    }
    let mut partes = Vec::new();
    if sesiones > 0 {
        partes.push(format!("{sesiones} sesión(es) abierta(s)"));
    }
    if escritorios > 0 {
        partes.push(format!("{escritorios} escritorio(s) abierto(s)"));
    }
    if transferencias > 0 {
        partes.push(format!(
            "{transferencias} transferencia(s) en curso o en cola (se cancelarán)"
        ));
    }
    if tuneles > 0 {
        partes.push(format!("{tuneles} túnel(es) levantado(s)"));
    }
    if tuneles_temporales > 0 {
        partes.push(format!(
            "{tuneles_temporales} túnel(es) temporal(es) abierto(s)"
        ));
    }
    if ejecuciones > 0 {
        partes.push(format!(
            "{ejecuciones} ejecución(es) de snippets en curso (se cancelarán)"
        ));
    }
    if acciones_servicio > 0 {
        partes.push(format!(
            "{acciones_servicio} acción(es) de servicio en curso (seguirán en el host y no se anotarán)"
        ));
    }
    if agentes > 0 {
        partes.push(format!(
            "{agentes} petición(es) de agente pendientes o en curso (se cancelarán)"
        ));
    }
    Some(format!("Hay {}", unir_con_y(&partes)))
}

fn unir_con_y(partes: &[String]) -> String {
    match partes {
        [] => String::new(),
        [una] => una.clone(),
        [primera, segunda] => format!("{primera} y {segunda}"),
        _ => {
            let (ultima, resto) = partes.split_last().expect("no está vacía");
            format!("{} y {ultima}", resto.join(", "))
        }
    }
}

/// `magi servidor parar`: cierra las sesiones y apaga el servidor, con
/// confirmación si hay trabajo vivo (salvo `--si`). Ante un servidor de
/// otra versión, muestra su pid y le envía `SIGTERM` tras confirmar.
pub async fn parar_cli(rutas: &Rutas, si: bool) -> Result<i32> {
    let ruta = ruta_socket(rutas);
    let mut stream = match UnixStream::connect(&ruta).await {
        Ok(stream) => stream,
        Err(_) => {
            println!(
                "No hay servidor de sesiones en marcha ({}).",
                ruta.display()
            );
            return Ok(1);
        }
    };
    // El pid del otro extremo del socket, por si no habla nuestro protocolo.
    let pid_par = pid_del_par(&stream);
    saludo_y_envio(&mut stream).await?;
    let (respuesta, anexos) = leer_bienvenida(&mut stream).await?;
    let (
        cuantas,
        escritorios_vivos,
        transferencias_vivas,
        tuneles_vivos,
        tuneles_temporales_vivos,
        ejecuciones_vivas,
        acciones_vivas,
        agentes_vivos,
    ) = match respuesta {
        MensajeServidor::Bienvenida {
            sesiones,
            transferencias,
            tuneles,
            tuneles_temporales,
            ejecuciones,
            acciones_servicio,
            peticiones_agente,
            ..
        } => (
            sesiones.len(),
            anexos.escritorios.len(),
            transferencias
                .iter()
                .filter(|transferencia| !transferencia.estado.terminada())
                .count(),
            tuneles
                .iter()
                .filter(|tunel| tunel.estado != crate::protocolo::EstadoTunelRemoto::Inactivo)
                .count(),
            tuneles_temporales.len(),
            ejecuciones
                .iter()
                .filter(|ejecucion| ejecucion.estado == crate::protocolo::EstadoEjecucion::EnCurso)
                .count(),
            acciones_servicio.len(),
            peticiones_de_agente_vivas(&peticiones_agente, &anexos.actividad_agentes),
        ),
        MensajeServidor::VersionIncompatible {
            version,
            pid,
            version_app,
            ..
        } => {
            drop(stream);
            // Un servidor más nuevo que este binario no se para nunca desde
            // aquí: podría custodiar trabajo que esta versión no entiende.
            if version > VERSION_PROTOCOLO {
                let app = version_app.map(|app| format!(" {app}")).unwrap_or_default();
                println!(
                    "El servidor{app} habla la versión de protocolo {version}, más nueva que la {VERSION_PROTOCOLO} de este MAGI: no se para desde un binario más antiguo. Actualiza MAGI."
                );
                return Ok(1);
            }
            // El pid del kernel antes que el que dice el propio servidor.
            return parar_otra_version(rutas, version, pid_par.or(pid), si).await;
        }
        _ => {
            println!("Respuesta inesperada del servidor.");
            return Ok(1);
        }
    };
    if !si {
        if let Some(aviso) = trabajo_que_se_pierde(
            cuantas,
            escritorios_vivos,
            transferencias_vivas,
            tuneles_vivos,
            tuneles_temporales_vivos,
            ejecuciones_vivas,
            acciones_vivas,
            agentes_vivos,
        ) {
            print!("{aviso}. ¿Cerrarlas y apagar el servidor? [s/N] ");
            use std::io::Write as _;
            std::io::stdout().flush().ok();
            let mut respuesta = String::new();
            if std::io::stdin().read_line(&mut respuesta).is_err()
                || !respuesta.trim().eq_ignore_ascii_case("s")
            {
                println!("No se ha parado el servidor.");
                return Ok(0);
            }
        }
    }
    let linea = codificar(&MensajeCliente::Parar).context("serializando Parar")?;
    stream.write_all(linea.as_bytes()).await?;
    stream.write_all(b"\n").await?;
    stream.flush().await?;
    // El servidor cierra el socket al terminar: se lee hasta el fin.
    let mut resto = Vec::new();
    let _ = stream.read_to_end(&mut resto).await;
    println!("Servidor detenido.");
    Ok(0)
}

/// Un servidor de otra versión no entiende `Parar`: se le manda `SIGTERM`
/// (con confirmación salvo `--si`) y se espera a que suelte el lock.
async fn parar_otra_version(
    rutas: &Rutas,
    version: u32,
    pid: Option<u32>,
    si: bool,
) -> Result<i32> {
    // Defensa en profundidad: nunca se manda SIGTERM a un servidor más nuevo
    // que este binario (podría custodiar trabajo que esta versión no entiende).
    if version > VERSION_PROTOCOLO {
        println!(
            "El servidor habla la versión de protocolo {version}, más nueva que la {VERSION_PROTOCOLO} de este MAGI: no se para desde un binario más antiguo. Actualiza MAGI."
        );
        return Ok(1);
    }
    let Some(pid) = pid else {
        println!(
            "El servidor en marcha habla la versión de protocolo {version} y este MAGI la {VERSION_PROTOCOLO}, y no se pudo averiguar su pid. Búscalo con «pgrep -f 'magi --servidor'» y páralo con «kill <pid>»."
        );
        return Ok(1);
    };
    println!(
        "El servidor en marcha (pid {pid}) habla la versión de protocolo {version} y este MAGI la {VERSION_PROTOCOLO}."
    );
    if !si {
        print!(
            "¿Enviarle SIGTERM? Sus sesiones se cerrarán{}. [s/N] ",
            if version < VERSION_PROTOCOLO {
                " (un servidor de una versión anterior no las anota al cerrarlas)"
            } else {
                ""
            }
        );
        use std::io::Write as _;
        std::io::stdout().flush().ok();
        let mut respuesta = String::new();
        if std::io::stdin().read_line(&mut respuesta).is_err()
            || !respuesta.trim().eq_ignore_ascii_case("s")
        {
            println!("No se ha parado el servidor.");
            return Ok(0);
        }
    }
    // La pregunta no tiene plazo: el servidor pudo pararse solo mientras
    // tanto (y su pid, reutilizarse). Si el lock ya está libre, no se manda
    // nada a nadie.
    if crate::cliente::lock_libre(&ruta_lock(rutas)) {
        let _ = std::fs::remove_file(ruta_socket(rutas));
        println!("El servidor ya se había detenido (pid {pid}).");
        return Ok(0);
    }
    if parar_por_senal(rutas, pid).await? {
        println!("Servidor detenido (pid {pid}).");
        Ok(0)
    } else {
        println!("El servidor no se detuvo en 10 s; prueba «kill -9 {pid}».");
        Ok(1)
    }
}

/// Pid del proceso al otro lado del socket (`SO_PEERCRED` en Linux,
/// `LOCAL_PEERPID` en macOS), solo si es del mismo usuario y no somos
/// nosotros: es el servidor al que se le podría mandar una señal.
pub fn pid_del_par(stream: &UnixStream) -> Option<u32> {
    let credencial = stream.peer_cred().ok()?;
    let pid = credencial.pid()?;
    if pid <= 1 || pid as u32 == std::process::id() {
        return None;
    }
    if credencial.uid() != nix::unistd::getuid().as_raw() {
        return None;
    }
    Some(pid as u32)
}

/// Plazo de `magi servidor parar` para que el servidor termine.
const PLAZO_PARAR: Duration = Duration::from_secs(10);

/// Manda `SIGTERM` al servidor y espera (hasta 10 s) a que el proceso
/// termine y el lock quede libre. Si murió sin limpiar (una versión anterior
/// no atiende la señal), se borra su socket huérfano. Devuelve si se detuvo.
pub async fn parar_por_senal(rutas: &Rutas, pid: u32) -> Result<bool> {
    parar_por_senal_en(rutas, pid, PLAZO_PARAR).await
}

/// Como `parar_por_senal`, con un plazo propio: lo usa la sustitución del
/// servidor anterior (Fase 9, §7.2), que espera como mucho 5 s y no lanza
/// nada si el socket o el lock siguen ocupados. La condición de parada es
/// que el proceso muera, el lock quede libre y el socket deje de atender.
pub async fn parar_por_senal_en(rutas: &Rutas, pid: u32, plazo: Duration) -> Result<bool> {
    // Defensa: nunca se manda una señal a pid 0/-1 (grupo de procesos) ni a un
    // número que no cabe en un pid de Unix ni a nosotros mismos.
    if pid <= 1 || pid > i32::MAX as u32 || pid == std::process::id() {
        anyhow::bail!("pid inválido para parar el servidor: {pid}");
    }
    let pid_nix = nix::unistd::Pid::from_raw(pid as i32);
    match nix::sys::signal::kill(pid_nix, nix::sys::signal::Signal::SIGTERM) {
        Ok(()) => {}
        // Ya no existe: se paró solo entretanto.
        Err(nix::errno::Errno::ESRCH) => {}
        Err(error) => {
            return Err(anyhow::anyhow!("enviando SIGTERM al pid {pid}: {error}"));
        }
    }
    // La condición de liberación son los recursos, no la existencia del
    // proceso: un servidor que murió puede quedar zombi si lo lanzó otra
    // ventana de MAGI viva y esta no lo recolecta, y un zombi no custodia nada.
    // Libre = nadie tiene el lock y nadie atiende el socket; así no se lanza un
    // segundo servidor mientras haya quien escuche.
    let ruta = ruta_socket(rutas);
    let inicio = std::time::Instant::now();
    loop {
        let libre = crate::cliente::lock_libre(&ruta_lock(rutas))
            && UnixStream::connect(&ruta).await.is_err();
        if libre {
            // No se borra el socket aquí: entre el fallo del connect y el
            // remove_file otro servidor podría haberlo bindeado. Lo limpia
            // con el lock en la mano quien arranque el servidor nuevo.
            return Ok(true);
        }
        if inicio.elapsed() >= plazo {
            return Ok(false);
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn saludo_y_envio(stream: &mut UnixStream) -> Result<()> {
    let saludo = MensajeCliente::Hola {
        version: VERSION_PROTOCOLO,
        pid: std::process::id(),
        interactiva: false,
    };
    let linea = codificar(&saludo).context("serializando el saludo")?;
    stream.write_all(linea.as_bytes()).await?;
    stream.write_all(b"\n").await?;
    stream.flush().await?;
    Ok(())
}

fn formato_estado(estado: &crate::protocolo::EstadoSesionRemota) -> &'static str {
    use crate::protocolo::EstadoSesionRemota::*;
    match estado {
        Abriendo => "abriendo",
        Abierta => "abierta",
        Caida => "caída",
        Cerrada => "cerrada",
    }
}

use std::os::unix::fs::PermissionsExt as _;

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_aviso_de_parada_cuenta_las_transferencias() {
        // Solo transferencias: es trabajo que se pierde y hay que preguntar.
        let aviso = trabajo_que_se_pierde(0, 0, 2, 0, 0, 0, 0, 0).expect("hay trabajo");
        assert!(aviso.contains("2 transferencia(s)"), "{aviso}");
        assert!(aviso.contains("se cancelarán"), "{aviso}");
        // Un escritorio abierto también es trabajo que se pierde.
        let aviso = trabajo_que_se_pierde(0, 1, 0, 0, 0, 0, 0, 0).expect("hay trabajo");
        assert!(aviso.contains("1 escritorio(s)"), "{aviso}");
        // Sin trabajo no hay aviso.
        assert_eq!(trabajo_que_se_pierde(0, 0, 0, 0, 0, 0, 0, 0), None);
        // Un túnel temporal también cuenta.
        let aviso = trabajo_que_se_pierde(0, 0, 0, 0, 1, 0, 0, 0).expect("hay trabajo");
        assert!(aviso.contains("túnel(es) temporal(es)"), "{aviso}");
        // Todo junto se une con comas y «y».
        let aviso = trabajo_que_se_pierde(1, 1, 1, 1, 1, 1, 1, 1).expect("hay trabajo");
        assert!(aviso.contains("1 sesión(es)"), "{aviso}");
        assert!(aviso.contains("1 escritorio(s)"), "{aviso}");
        assert!(aviso.contains("1 transferencia(s)"), "{aviso}");
        assert!(aviso.contains("1 túnel(es)"), "{aviso}");
        assert!(aviso.contains("1 ejecución(es)"), "{aviso}");
        assert!(aviso.contains("1 acción(es) de servicio"), "{aviso}");
        assert!(aviso.contains("1 petición(es) de agente"), "{aviso}");
        assert!(aviso.contains(" y "), "{aviso}");
    }

    /// [ciclo 0] Las peticiones de agente pendientes o en curso son trabajo que se
    /// pierde: `magi servidor parar` tiene que preguntar.
    #[test]
    fn el_aviso_de_parada_cuenta_las_peticiones_de_agente() {
        let aviso = trabajo_que_se_pierde(0, 0, 0, 0, 0, 0, 0, 3).expect("hay trabajo");
        assert_eq!(
            aviso,
            "Hay 3 petición(es) de agente pendientes o en curso (se cancelarán)"
        );
    }

    fn peticion_visible(id: u64, host_id: i64) -> crate::agentes::peticiones::InfoPeticionAgente {
        crate::agentes::peticiones::InfoPeticionAgente {
            id,
            agente: "claude".into(),
            host_id,
            host: "web-01".into(),
            herramienta: "ejecutar".into(),
            modo: "shell".into(),
            resumen: "systemctl restart nginx".into(),
            creada_epoca: 0,
            caduca_epoca: 600,
            delibera: false,
            sudo: crate::agentes::peticiones::NecesidadSudo::No,
            estado: crate::agentes::protocolo::EstadoPeticion::Pendiente,
            libre: false,
            sudo_libre: false,
            aviso_arranque: None,
        }
    }

    fn fila_de_actividad(
        id: u64,
        estado: crate::agentes::protocolo::EstadoPeticion,
    ) -> crate::agentes::peticiones::InfoActividadAgente {
        crate::agentes::peticiones::InfoActividadAgente {
            id,
            epoca: 0,
            agente: "claude".into(),
            host: "web-01".into(),
            herramienta: "ejecutar".into(),
            objetivo: "uptime".into(),
            estado,
            duracion_ms: None,
            resumen: String::new(),
            libre: false,
        }
    }

    /// [ciclo 0 y 4] Lo que corre sin pedir aprobación no sale en la lista de
    /// peticiones: se cuenta por la actividad, sin contar dos veces lo que ya está
    /// en la lista ni lo que ya terminó.
    #[test]
    fn las_peticiones_de_agente_vivas_suman_la_lista_y_lo_oculto_de_la_actividad() {
        use crate::agentes::protocolo::EstadoPeticion as E;
        let visibles = [peticion_visible(1, 7), peticion_visible(2, 7)];
        let actividad = [
            // Aprobada y en curso: ya está en la lista.
            fila_de_actividad(2, E::EnCurso),
            // Una lectura larga: solo está en la actividad.
            fila_de_actividad(3, E::EnCurso),
            // Terminadas: no cuentan.
            fila_de_actividad(4, E::Hecha),
            fila_de_actividad(5, E::Cancelada),
        ];
        assert_eq!(peticiones_de_agente_ocultas(&visibles, &actividad), 1);
        assert_eq!(peticiones_de_agente_vivas(&visibles, &actividad), 3);
        assert_eq!(peticiones_de_agente_vivas(&[], &[]), 0);
    }

    /// [ciclo 4] La sincronización agrupa por host las peticiones de agente.
    #[test]
    fn el_trabajo_por_host_cuenta_las_peticiones_de_agente() {
        let agentes = [
            peticion_visible(1, 7),
            peticion_visible(2, 7),
            peticion_visible(3, 9),
        ];
        let hosts = trabajo_por_host(&[], &[], &[], &[], &[], &[], &[], &agentes);
        assert_eq!(hosts.len(), 2, "{hosts:?}");
        assert_eq!(hosts[&7].agentes, 2);
        assert_eq!(hosts[&9].agentes, 1);
        assert!(hosts[&7].hay());
        assert_eq!(hosts[&7].describir(), "2 petición(es) de agente");
        assert!(trabajo_por_host(&[], &[], &[], &[], &[], &[], &[], &[]).is_empty());
    }

    /// [ciclo 0] `magi servidor estado` enseña las peticiones de agente al final
    /// del recuento, sin cambiar lo que ya decía.
    #[test]
    fn la_cabecera_del_estado_cuenta_las_peticiones_de_agente_al_final() {
        let trabajo = crate::protocolo::TrabajoServidor {
            sesiones: 1,
            transferencias: 2,
            tuneles: 3,
            ejecuciones: 4,
            escritorios: 0,
            acciones_servicio: 5,
            tuneles_temporales: 6,
            agentes: 7,
        };
        let lineas = lineas_cabecera_servidor(
            Some(env!("CARGO_PKG_VERSION")),
            VERSION_PROTOCOLO,
            Some(4242),
            Some(2),
            Some(&trabajo),
        );
        assert_eq!(
            lineas[0],
            format!(
                "servidor {} · protocolo {VERSION_PROTOCOLO} · pid 4242",
                env!("CARGO_PKG_VERSION")
            )
        );
        assert_eq!(
            lineas[1],
            "sesiones 1 · clientes 2 · transferencias 2 · túneles 3 · túneles temporales 6 · ejecuciones 4 · acciones de servicio 5 · agentes 7"
        );
        assert_eq!(lineas.len(), 2);
        // Un servidor anterior no sabe decirlo.
        let lineas = lineas_cabecera_servidor(None, 5, None, None, None);
        assert_eq!(
            lineas.last().map(String::as_str),
            Some("la versión anterior no informa de lo que custodia")
        );
    }
}
