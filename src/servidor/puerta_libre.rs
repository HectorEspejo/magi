//! La vía libre de los agentes (Fase 18b, informe §4.5 a §4.9, §7.4 a §7.8 y
//! §7.12): el estado en memoria de cada vía libre abierta (por modo y por host),
//! su preparación, el permiso de sudo por host, la foto de antes y de después,
//! el cierre con su resumen, el fichero de estado y la recuperación al arrancar.
//!
//! # La base de datos manda
//!
//! Las vías libres salen de MODOS_AGENTES. Cada relectura de los modos
//! (`puerta::releer_turno`: `ModosCambiados`, la periódica de 30 s o la que pide
//! este módulo) llama a [`modos_releidos`], que concilia la memoria con lo leído
//! ([`Libres::conciliar`]): crea la vía de un modo libre vigente, adopta los
//! hosts que cubre (`ssh`, sin `sin-agentes`, sin verificaciones previas y nunca
//! por «todos»), cierra la parte de un host que deja de estar cubierto y la vía
//! entera de un modo que caduca o se quita. Un host va con **una** vía a la vez
//! (la primera que lo adoptó, mientras siga vigente y lo cubra). La regla de
//! continuidad: una fila renovada **antes** de caducar es la misma vía (conserva
//! foto, recuentos y sudo); renovada después (el servidor estaba parado), se
//! cierra la vieja y se abre otra. El temporizador de caducidad no cierra con lo
//! que tiene en memoria: pide otra relectura y la conciliación decide. La
//! evaluación de cada petición sigue leyendo las tablas en el momento: nada
//! libre corre con un modo vencido aunque esta memoria vaya con retraso.
//!
//! # Preparar y adoptar
//!
//! Lo preparado (`PrepararLibre` o la primera acción de un host sin preparar)
//! vale [`VALIDEZ_PREPARADO`] por host: al adoptar un host, un verde o un
//! amarillo quedan abiertos y un rojo, suspendido (cuenta como *con
//! aprobación*) hasta que alguien lo acepta (`AceptarLibre`). Sin nada fresco,
//! el host queda «sin preparar» y se prepara en su primera acción
//! ([`asegurar_host`]): **nunca se corre una orden libre sin conocer su
//! bloqueo**. Las preparaciones de un host en vuelo se comparten (y van en su
//! propia tarea: una petición cancelada no las aborta).
//!
//! # sudo
//!
//! El permiso de sudo es por host: «pide permiso» o «permitido» («hasta que
//! acabe la ventana»), con la contraseña en `Zeroizing` en la memoria del
//! servidor. La contraseña solo sale de este módulo dentro de un [`PaseSudo`],
//! que solo crea [`preparar_sudo`] después de comparar el arranque del host
//! (grupos A y B de la foto, y los procesos vivos) con la base: si cambió, o
//! no hay base, no sale.
//! Se suelta con `s`, con `X`, al acabar la vía, si el host la rechaza, si
//! cambia el arranque, si se pierde el bloqueo y al apagar (y con un reinicio
//! se pierde). Un cierre la lee justo antes de usarla: tras una `X` o una `s`
//! ya no está. El permiso «hasta que acabe la ventana» solo se guarda con una
//! contraseña que sudo ya aceptó (la foto E con ella, o `sudo_validar` al
//! aprobar: [`fijar_permiso_hasta_fin`]); una sin probar nunca sustituye a la
//! guardada (revisión de cierre, P-1).
//!
//! Cada host tiene un cerrojo de sudo: toda ejecución libre lo tiene de
//! lectura mientras corre ([`turno_libre`]), y también las órdenes de lectura
//! de un host con vía libre, que corren con su bloqueo
//! ([`lectura_con_bloqueo`]); lo que usa la contraseña, de escritura, desde
//! antes de la foto rápida hasta que acaba la orden (el [`PaseSudo`], la
//! [`GuardaSudo`] y la foto E de después de un cierre): nada libre cambia el
//! arranque entre la comparación y la contraseña. Fuera de la vía abierta (al
//! aprobar con la vía suspendida tras correr algo libre, cerrándose o acabada
//! «sin comprobar»), la contraseña tampoco sale sin comparar el arranque con la
//! foto de antes de esa vía ([`comprobar_fuera_de_via`]), y Servicios la
//! retiene ([`contrasena_retenida`]). Desde la revisión de cierre (L2, L3 y
//! L7) eso sigue **después del resumen** si el cierre no salió limpio (algún
//! proceso de la vía vivo, cambios en A, B o C, «sin comprobar», sin foto de
//! antes, otra conexión o fuera del inventario): una retención suelta por host,
//! sin tope que la expulse ni caducidad, hasta que una foto rápida con los
//! procesos salga limpia o la persona apruebe con el aviso a la vista; una vía
//! nueva del host la hereda (no empieza de cero). Lo recuperado de los ficheros
//! de estado retiene desde el arranque. Un cierre limpio deja la contraseña
//! como en la F18.
//!
//! Lo que corre ya no es lo único: un proceso que una orden libre dejó vivo
//! (`nohup`, `setsid`) es del mismo uid y puede leer la contraseña de un `exec`
//! por `/proc/<pid>/fd`. Por eso la foto rápida de antes de la contraseña lleva
//! también lo programado (C: revisión de cierre, R5) y los procesos (F) desde
//! el inicio de la vía libre, y los que la
//! persona no ha visto cuentan como un cambio del arranque: la petición vuelve a
//! pendiente con la lista en el aviso (decisión de Hector del 19 dic 2026). En
//! el cierre, con algún proceso vivo de la vía, la foto E de después va sin la
//! contraseña (`sudo -n`).
//!
//! # Cierre
//!
//! Al caducar o quitarse una vía libre (o dejar un host de estar cubierto), **lo
//! que ya corre termina dentro de su plazo** y la foto de después y el resumen
//! lo esperan (decisión de Hector, 18 dic); `X` y `magi agentes cortar` lo
//! cortan todo al momento (lo corta `puerta_peticiones::cortar`) y el cierre no
//! espera ni usa la contraseña. En cada host con actividad: foto de después (A a
//! D y los procesos desde la época del host de la foto de antes menos 2 s; E si
//! la hubo antes), un reintento al minuto y, si tampoco, «sin comprobar» (con
//! `r` durante una hora; la retención de la contraseña no depende de eso). Lo
//! que no sale limpio deja su retención suelta. Después: el resumen
//! (`foto::resumen_host`), REGISTRO
//! `agente_libre_cerrado` (tras la barrera), los ficheros borrados y
//! `ResumenLibre` a las ventanas de la TUI o guardado hasta que llegue una.
//!
//! # El fichero de estado
//!
//! `agentes/foto-<modo>-<host>.tsv` en la carpeta de estado (600, carpeta 700),
//! con `foto::EstadoGuardado`: se escribe al tomar la foto de antes (antes de
//! la primera acción), al tomar la E y, con los recuentos cambiados, como mucho
//! cada [`VOLCADO_MINIMO`]; y al apagar. Al arrancar se leen como entrada no
//! fiable (nombre comprobado carácter a carácter, `lstat`, del usuario, 600,
//! `O_NOFOLLOW` y con tope) y la primera conciliación decide: la vía sigue (sin
//! preparación ni sudo) o se cierra con el motivo «arranque». Nunca se borra
//! en bloque: solo el fichero de cada host al acabar su cierre.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::fs;
use std::io::Read as _;
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::fs::{DirBuilderExt as _, MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex as MutexSincrono, PoisonError};
use std::time::{Duration, Instant};

use tokio::sync::{watch, Notify, OwnedRwLockReadGuard, OwnedRwLockWriteGuard, RwLock, Semaphore};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;
use tracing::warn;

use crate::agentes::foto::{
    self, Calculadora, Comparacion, DatosResumen, EstadoGrupo, EstadoGuardado, Foto, FotoGuardada,
    Grupo, Grupos, Procesos, ProcesosVistos, ResultadoCierre,
};
use crate::agentes::herramientas::{CausaError, ErrorPuerta};
use crate::agentes::modos;
use crate::agentes::peticiones::{
    motivo_retencion_largo, AvisoArranque, Bloqueo, ClasePreparado, Comprobacion, EstadoLibre,
    HostPreparado, InfoLibreHost, InfoRetencionSudo, MotivoFin, NecesidadSudo, Ptrace,
    RecuentosLibre, ResumenHostLibre, ResumenLibre, SudoLibre, SudoRegistro,
};
use crate::agentes::protocolo::{ClientePuerta, CodigoError};
use crate::almacen::agentes::{DestinoModo, ModoAgente, ModoDado};
use crate::config::Rutas;
use crate::modelo::{Host, ResultadoRegistro};
use crate::protocolo::{MensajeServidor, Secreto};

use super::puerta_exec::{self, DestinoLibre};
use super::puerta_herramientas::Estado;
use super::{difusion, EstadoServidor, OrdenBd};

/// Una vía libre concreta: el modo libre y el host por el que va una petición.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RefLibre {
    pub modo_id: i64,
    pub host_id: i64,
}

// ---------------------------------------------------------------- límites

/// Lo que vale lo preparado de un host para adoptarlo (informe §7.4).
const VALIDEZ_PREPARADO: Duration = Duration::from_secs(10 * 60);
/// Hosts que se preparan a la vez, en todo el servidor.
const PREPARAR_A_LA_VEZ: usize = 16;
/// Hosts que se preparan por apertura: los demás, en su primera acción.
const MAX_PREPARAR: usize = 32;
/// Lo más que se espera a una preparación compartida (la cola del semáforo
/// incluida: 32 hosts de 16 en 16 con 10 s cada uno, y margen).
const ESPERA_PREPARACION: Duration = Duration::from_secs(60);
/// Cierres (fotos de después) a la vez.
const CIERRES_A_LA_VEZ: usize = 8;
/// El reintento de la foto de después de un host que no respondió.
const REINTENTO_CIERRE: Duration = Duration::from_secs(60);
/// Lo que se guarda la foto de antes de un host «sin comprobar» para `r`.
const GUARDA_REINTENTABLE: Duration = Duration::from_secs(60 * 60);
const MAX_REINTENTABLES: usize = 16;
/// Retenciones sueltas por host (revisión de cierre, L3): al llenarse se
/// funden en una sin base, que retiene la contraseña (nunca la suelta).
const MAX_SUELTAS_POR_HOST: usize = 8;
/// Resúmenes que esperan a una ventana de la TUI.
const MAX_RESUMENES: usize = 16;
/// Entre dos difusiones de `LibreAgentes`, al menos esto (4 por segundo).
const RITMO_LIBRES: Duration = Duration::from_millis(250);
/// Lo más que duerme la revisión sin que nada la despierte.
const REVISION_MAXIMA: Duration = Duration::from_secs(30);
/// Lo menos que duerme la revisión (nunca un bucle sin espera).
const REVISION_MINIMA: Duration = Duration::from_millis(20);
/// Un fichero de estado con los recuentos cambiados se reescribe como mucho
/// cada tanto.
const VOLCADO_MINIMO: Duration = Duration::from_secs(5);
/// Cada cuánto mira un cierre si lo que corre en su host ya terminó.
const ESPERA_CORRIENDO: Duration = Duration::from_secs(1);
/// Lo más que espera un cierre a lo que corre: el plazo más largo de una
/// orden libre (los snippets, 1200 s) y margen.
const MAX_ESPERA_CORRIENDO: Duration = Duration::from_secs(1200 + 60);
/// Lo más que espera `AceptarLibre` a que la vía libre recién abierta adopte
/// el host (el `ModosCambiados` que la abre va justo delante).
const PLAZO_ACEPTAR: Duration = Duration::from_secs(5);
/// Lo más que espera una acción a la conciliación de una vía que aún no está
/// en memoria.
const PLAZO_CONCILIAR: Duration = Duration::from_secs(5);
/// Una vía que pasó su hora pide otra relectura como mucho cada tanto.
const RELEER_CADUCADA: Duration = Duration::from_secs(5);
/// Lo que espera el apagado a los ficheros de estado.
const PLAZO_VOLCADO_APAGAR: Duration = Duration::from_secs(2);
/// Agentes por host (por su nombre declarado) y por resumen.
const MAX_AGENTES: usize = 8;
const MAX_AGENTES_RESUMEN: usize = 16;
const MAX_NOMBRE_AGENTE: usize = 64;
/// Avisos por host (el motivo de la suspensión, el bloqueo perdido).
const MAX_AVISOS: usize = 4;
/// Lo que se mira de la carpeta de estado al arrancar.
const MAX_ENTRADAS_DIR: usize = 1024;
const MAX_RECUPERADOS: usize = 256;
/// La carpeta de los ficheros de estado, dentro de la de estado de MAGI.
const DIR_FICHEROS: &str = "agentes";
/// El tope de un fichero de estado (el de la salida del host).
const MAX_FICHERO: u64 = foto::MAX_SALIDA as u64;
/// Los procesos cuentan desde la foto de antes menos esto (reloj del host).
const MARGEN_PROCESOS: i64 = 2;
/// Lo más que espera una aprobación (o una petición con el permiso «hasta que
/// acabe la ventana») al cerrojo de sudo de un host, que tienen de lectura las
/// ejecuciones libres que corren en él: si no lo consigue, la contraseña no sale
/// y la petición sigue pendiente (o el agente lo vuelve a pedir).
pub(super) const PLAZO_CERROJO_SUDO: Duration = Duration::from_secs(10);
/// Lo más que espera una ejecución libre a que acabe lo que usa la contraseña
/// de sudo en su host (el cerrojo de escritura).
const PLAZO_CERROJO_LIBRE: Duration = Duration::from_secs(60);
/// Lo más que espera el cierre al cerrojo de escritura antes de usar la
/// contraseña en la foto E de después; si no, va sin ella (`sudo -n`).
const PLAZO_CERROJO_CIERRE: Duration = Duration::from_secs(30);

const MOTIVO_ACABANDO: &str = "la vía libre de este host está acabando";
const MOTIVO_OTRA_VIA: &str = "este host va por otra vía libre";
const MOTIVO_SIN_VIA: &str = "la vía libre aún no está abierta en MAGI";
/// El motivo de la suspensión de un host que perdió el bloqueo (revisión de
/// cierre, L8): no se reabre solo.
const MOTIVO_BLOQUEO_PERDIDO: &str = "el bloqueo de sudo ya no estaba: queda suspendida hasta que \
                                      la aceptes; entonces se prepara otra vez en su siguiente \
                                      acción (y puede quedar sin bloqueo)";
/// Lo que queda en los avisos del host cuando la persona acepta seguir tras
/// perder el bloqueo.
const AVISO_BLOQUEO_PERDIDO: &str =
    "el bloqueo de sudo se perdió: se prepara otra vez en su siguiente acción";
/// Se dice junto al anterior cuando el host tenía el permiso de sudo «hasta que
/// acabe la ventana»: se suelta con el bloqueo (hallazgo 21 de la revisión).
const AVISO_SUDO_SOLTADO: &str =
    "sin el bloqueo, el permiso de sudo vuelve a «pide permiso» (y la contraseña se olvida)";
const SIN_INVENTARIO: &str = "el host ya no está en el inventario";
const OTRA_CONEXION: &str = "la conexión del host cambió con la vía libre abierta: la foto de \
                             después sería de otra cuenta";
/// Por qué la contraseña de sudo no sale por un camino que no compara el
/// arranque (Servicios, `F9`) hacia un host con vía libre, que acaba de tenerla
/// o que tuvo una que no acabó limpia ([`contrasena_retenida`]).
const MOTIVO_RETENIDA: &str = "este host tiene una vía libre (o tuvo una que no acabó limpia): \
                               la contraseña de sudo solo sale por la aprobación de agentes, que \
                               antes compara su arranque y lo programado";
use crate::agentes::peticiones::SHELL_NO_SOPORTADO;
/// La línea de ptrace abierto en PREPARADO y en la aprobación de sudo (Fase
/// 18c).
pub(super) const LINEA_PTRACE_PREPARADO: &str = "ptrace abierto: con vía libre, el agente puede \
     colarse en otros procesos tuyos de este host. Ciérralo: kernel.yama.ptrace_scope=1";
/// La línea de ptrace en el diálogo SUDO RETENIDO.
const LINEA_PTRACE_RETENIDA: &str = "⚠ ptrace abierto en este host: un proceso tuyo que ya \
     existía pudo quedar tomado y leer lo que escribas. Ciérralo con kernel.yama.ptrace_scope=1.";
const PLAZO_CERROJO_SERVICIOS: Duration = Duration::from_secs(60);
const MENSAJE_PLAZO_ESPERA: &str = "hay algo de la vía libre corriendo: espera";

/// Lo que se dice cuando la contraseña no sale porque algo corre por la vía
/// libre del host (el cerrojo de sudo no se consiguió a tiempo).
fn mensaje_espera_libre(host: &str) -> String {
    format!(
        "Espera a que acabe lo que corre por la vía libre en {host}: MAGI no manda la contraseña \
         de sudo mientras tanto, y no se ejecutó nada. Vuelve a intentarlo cuando termine."
    )
}

/// Con qué se conecta MAGI a un host (dirección, puerto, usuario, identidad,
/// salto y opciones extra): la preparación de la vía libre vale para esa
/// conexión. Si cambia con la vía abierta, la parte de ese host se cierra y se
/// vuelve a preparar (hallazgo 3 de la revisión).
#[derive(Debug, Clone, PartialEq, Eq)]
struct HuellaConexion {
    direccion: String,
    puerto: u16,
    usuario: Option<String>,
    identidad: crate::modelo::IdentidadRef,
    salto: Option<i64>,
    opciones_extra: String,
}

impl HuellaConexion {
    fn de(host: &Host) -> Self {
        Self {
            direccion: host.direccion.clone(),
            puerto: host.puerto,
            usuario: host.usuario.clone(),
            identidad: host.identidad_ref.clone(),
            salto: host.salto_host_id,
            opciones_extra: host.opciones_extra.clone(),
        }
    }
}

// ------------------------------------------------------------------- estado

/// La firma de un modo libre: con ella se sabe si una fila sigue siendo la
/// misma vía (renovada a tiempo o no) y si una vía cortada con `X` se
/// reabriría.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Firma {
    caduca_en: String,
    renovado_en: Option<String>,
}

impl Firma {
    fn de(modo: &ModoDado) -> Self {
        Self {
            caduca_en: modo.caduca_en.clone(),
            renovado_en: modo.renovado_en.clone(),
        }
    }
}

/// Una fecha guardada (ISO 8601) en segundos desde la época.
fn epoca_de_fecha(fecha: &str) -> Option<i64> {
    chrono::DateTime::parse_from_rfc3339(fecha)
        .ok()
        .map(|fecha| fecha.timestamp())
}

/// ¿Se renovó la vía antes de caducar? La renovación de la nueva no pasa de la
/// caducidad que se conocía (informe §7.12). Una fecha que no se entiende no
/// cuenta como renovación a tiempo: se cierra y se abre otra.
fn renovada_a_tiempo(vieja: &Firma, nueva: &Firma) -> bool {
    let renovada = nueva.renovado_en.as_deref().and_then(epoca_de_fecha);
    match (renovada, epoca_de_fecha(&vieja.caduca_en)) {
        (Some(renovada), Some(caducaba)) => renovada <= caducaba,
        _ => false,
    }
}

/// Lo preparado de un host, con cuándo.
#[derive(Debug, Clone)]
struct Preparado {
    preparacion: Result<Preparacion, String>,
    /// La fila de PREPARADO (con `verificaciones` a `false`).
    fila: HostPreparado,
    instante: Instant,
    /// El host (con su conexión) tal como estaba al prepararlo: con otra
    /// conexión, lo preparado no vale.
    conexion: Host,
}

impl Preparado {
    fn fresco(&self, ahora: Instant) -> bool {
        ahora.saturating_duration_since(self.instante) <= VALIDEZ_PREPARADO
    }

    /// ¿Vale para el host tal como está ahora (fresco y con la misma conexión)?
    fn vale_para(&self, host: &Host, ahora: Instant) -> bool {
        self.fresco(ahora) && HuellaConexion::de(&self.conexion) == HuellaConexion::de(host)
    }

    /// Lo que se contesta de un host al que no se pudo preparar.
    fn fallido(host: &Host, motivo: &str) -> Self {
        let preparacion = Err(motivo.to_string());
        Self {
            fila: clasificar_preparacion(host.id, &host.nombre, false, &preparacion),
            preparacion,
            instante: Instant::now(),
            conexion: host.clone(),
        }
    }
}

/// La fase de la vía libre en un host. La actividad no es una fase: se deriva
/// de la foto de antes y de los recuentos ([`HostLibre::actividad`]).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Fase {
    /// Se prepara en su primera acción.
    SinPreparar,
    /// Preparada (verde, amarillo o un rojo aceptado).
    Abierta,
    /// Un rojo sin aceptar: cuenta como *con aprobación*.
    Suspendida { motivo: String },
    /// Su vía acabó: se espera a lo que corre y se toma la foto de después.
    Cerrando,
}

/// La foto de antes de un host.
#[derive(Debug, Clone)]
enum FotoAntes {
    NoTomada,
    Fallida,
    Tomada(Arc<Foto>),
}

/// El permiso de sudo de un host con vía libre (informe §7.6). La contraseña,
/// en `Zeroizing` (dentro de `Secreto`), solo con «permitido».
enum PermisoSudo {
    PidePermiso,
    Permitido { clave: Option<Secreto> },
}

impl std::fmt::Debug for PermisoSudo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PidePermiso => f.write_str("PidePermiso"),
            Self::Permitido { clave } => f
                .debug_struct("Permitido")
                .field("clave", &clave.as_ref().map(|_| "***"))
                .finish(),
        }
    }
}

/// Lo que se sabe de un host con vía libre.
#[derive(Debug)]
struct HostLibre {
    host_id: i64,
    nombre: String,
    fase: Fase,
    /// Lo que dijo `preparar_libre` (con él se adoptó o se preparó después).
    preparacion: Option<Preparacion>,
    /// El host tal como estaba al prepararlo (con `preparacion`): su conexión
    /// es la de la vía libre en él, también para la foto de después.
    conexion: Option<Host>,
    /// Un rojo que alguien aceptó con `Ctrl+K`.
    aceptada: bool,
    foto_antes: FotoAntes,
    /// La E de antes (con sudo), si se tomó; se intenta una vez.
    foto_e: Option<Arc<Foto>>,
    foto_e_intentada: bool,
    /// A y B aceptados: al principio, los de la foto de antes; después, la
    /// última foto rápida que salió igual (o la que vio la persona).
    base_arranque: Option<Arc<Foto>>,
    /// Los procesos vivos de la vía libre que ya vio y aprobó la persona (con
    /// la base): antes de mandar la contraseña, los demás son un cambio
    /// (decisión de Hector del 19 dic 2026). Se mueven con `base_arranque`.
    procesos_aceptados: ProcesosVistos,
    /// Desde cuándo cuentan los procesos (época del host): la de la foto de
    /// antes (la de la primera acción) menos [`MARGEN_PROCESOS`]. No se mueve
    /// cuando la base pasa a ser otra foto: los procesos de la foto rápida
    /// antes de la contraseña y los del cierre cuentan desde aquí.
    procesos_desde: Option<i64>,
    /// Ordena las fotos de un host (dos primeras acciones a la vez no toman
    /// dos fotos de antes).
    cerrojo_foto: Arc<tokio::sync::Mutex<()>>,
    sudo: PermisoSudo,
    /// Hubo permiso «hasta que acabe la ventana».
    sudo_ventana: bool,
    /// La base, los procesos aceptados y `procesos_desde` vienen de la
    /// retención de una vía anterior del host que no acabó limpia (revisión de
    /// cierre, L2): la foto de antes de esta vía no los sustituye (la base
    /// sigue siendo la de antes de aquella, y los procesos cuentan desde el
    /// inicio de la más vieja).
    heredada: bool,
    /// El bloqueo con el que se preparó el host, si lo perdió (salida 90) y
    /// está suspendido hasta que la persona lo acepte (revisión de cierre,
    /// L8): mientras tanto, las lecturas siguen con él (dan 90 en vez de
    /// correr sin bloqueo).
    bloqueo_perdido: Option<Bloqueo>,
    /// ptrace estaba abierto cuando se preparó (Fase 18c): se conserva aunque
    /// la preparación se pierda, para retener al cerrar.
    ptrace_abierto: bool,
    recuentos: RecuentosLibre,
    rutas_escritas: Vec<String>,
    acciones: Vec<String>,
    snippets: Vec<String>,
    agentes: BTreeSet<String>,
    avisos: Vec<String>,
    /// Tiene (o tendrá) fichero de estado.
    con_fichero: bool,
    /// Hay que reescribir el fichero.
    sucio: bool,
    volcado: Option<Instant>,
}

impl HostLibre {
    fn nuevo(host_id: i64, nombre: String) -> Self {
        Self {
            host_id,
            nombre,
            fase: Fase::SinPreparar,
            preparacion: None,
            conexion: None,
            aceptada: false,
            foto_antes: FotoAntes::NoTomada,
            foto_e: None,
            foto_e_intentada: false,
            base_arranque: None,
            procesos_aceptados: ProcesosVistos::default(),
            procesos_desde: None,
            cerrojo_foto: Arc::new(tokio::sync::Mutex::new(())),
            sudo: PermisoSudo::PidePermiso,
            sudo_ventana: false,
            heredada: false,
            bloqueo_perdido: None,
            ptrace_abierto: false,
            recuentos: RecuentosLibre::default(),
            rutas_escritas: Vec::new(),
            acciones: Vec::new(),
            snippets: Vec::new(),
            agentes: BTreeSet::new(),
            avisos: Vec::new(),
            con_fichero: false,
            sucio: false,
            volcado: None,
        }
    }

    /// Lo que se recupera del fichero de estado: la preparación y el sudo se
    /// pierden con el reinicio (§7.12).
    fn de_guardado(guardado: &EstadoGuardado, nombre: String) -> Self {
        let mut host = Self::nuevo(guardado.host_id, nombre);
        match &guardado.foto_antes {
            FotoGuardada::NoTomada => {}
            FotoGuardada::Fallida => host.foto_antes = FotoAntes::Fallida,
            FotoGuardada::Tomada(foto) => {
                let foto = Arc::new(foto.clone());
                host.base_arranque = Some(Arc::clone(&foto));
                host.foto_antes = FotoAntes::Tomada(foto);
            }
        }
        host.foto_e = guardado.foto_e.clone().map(Arc::new);
        host.foto_e_intentada = host.foto_e.is_some();
        host.procesos_desde = guardado.procesos_desde;
        host.recuentos = guardado.recuentos;
        host.sudo_ventana = guardado.sudo_ventana;
        for ruta in &guardado.rutas_escritas {
            anadir_unico(&mut host.rutas_escritas, ruta, foto::MAX_RUTA);
        }
        for accion in &guardado.acciones {
            anadir_unico(&mut host.acciones, accion, foto::MAX_NOMBRE_RESUMEN);
        }
        for snippet in &guardado.snippets {
            anadir_unico(&mut host.snippets, snippet, foto::MAX_NOMBRE_RESUMEN);
        }
        for agente in &guardado.agentes {
            host.anotar_agente(agente);
        }
        host.con_fichero = true;
        host
    }

    /// Un fichero de estado que no se pudo leer: se cierra igual, como «sin
    /// foto de antes».
    fn sin_datos(host_id: i64, nombre: String) -> Self {
        let mut host = Self::nuevo(host_id, nombre);
        host.foto_antes = FotoAntes::Fallida;
        host.con_fichero = true;
        host
    }

    /// ¿Hizo algo que puede cambiar el host? Una orden libre, una escritura,
    /// una acción, un snippet o sudo; o pidió la foto de antes (una acción
    /// estaba a punto de correr).
    fn actividad(&self) -> bool {
        let r = &self.recuentos;
        !matches!(self.foto_antes, FotoAntes::NoTomada)
            || r.ordenes > 0
            || r.ordenes_libres > 0
            || r.escrituras > 0
            || r.acciones > 0
            || r.snippets > 0
            || r.sudo > 0
    }

    /// La contraseña guardada con el permiso, si la hay.
    fn clave(&self) -> Option<Secreto> {
        match &self.sudo {
            PermisoSudo::Permitido { clave } => clave.clone(),
            PermisoSudo::PidePermiso => None,
        }
    }

    /// El permiso vuelve a «pide permiso» y la contraseña se suelta (se borra
    /// de la memoria al soltarla). `true` si había permiso.
    fn soltar_clave(&mut self) -> bool {
        let habia = matches!(self.sudo, PermisoSudo::Permitido { .. });
        self.sudo = PermisoSudo::PidePermiso;
        habia
    }

    /// Hereda la retención de una vía anterior del host que no acabó limpia
    /// (revisión de cierre, L2): su base, sus procesos aceptados y desde cuándo
    /// cuentan los procesos. La vía nueva no empieza de cero.
    fn heredar(&mut self, retenida: &RetenidaSuelta) {
        self.base_arranque.clone_from(&retenida.base);
        self.procesos_aceptados = retenida.aceptados.clone();
        self.procesos_desde = retenida.procesos_desde;
        self.heredada = true;
    }

    /// Desde cuándo cuentan los procesos con una foto de antes (o una
    /// preparación) de época `epoca`: esa menos [`MARGEN_PROCESOS`] o, con una
    /// retención heredada, la más vieja de las dos.
    fn fijar_procesos_desde(&mut self, epoca: Option<i64>) {
        let nuevo = epoca.map(|epoca| epoca.saturating_sub(MARGEN_PROCESOS).max(0));
        self.procesos_desde = match (
            self.heredada.then_some(self.procesos_desde).flatten(),
            nuevo,
        ) {
            (Some(heredado), Some(nuevo)) => Some(heredado.min(nuevo)),
            (heredado, nuevo) => heredado.or(nuevo),
        };
    }

    fn anotar_aviso(&mut self, aviso: &str) {
        if !self.avisos.iter().any(|propio| propio == aviso) {
            if self.avisos.len() >= MAX_AVISOS {
                self.avisos.remove(0);
            }
            self.avisos.push(aviso.to_string());
        }
    }

    fn anotar_agente(&mut self, agente: &str) {
        let agente = nombre_agente(agente);
        if !agente.is_empty()
            && (self.agentes.len() < MAX_AGENTES || self.agentes.contains(&agente))
        {
            self.agentes.insert(agente);
        }
    }

    /// Aplica lo preparado: verde y amarillo, abierta; rojo, suspendido (o
    /// abierto si alguien ya lo aceptó); sin respuesta, sin preparar.
    fn aplicar_preparado(&mut self, preparado: &Preparado, aceptada: bool) {
        if preparado.preparacion.is_ok() {
            self.bloqueo_perdido = None;
            self.ptrace_abierto = preparado.fila.ptrace.es_abierto();
        }
        match (&preparado.preparacion, preparado.fila.clase) {
            (Ok(preparacion), ClasePreparado::Verde | ClasePreparado::Amarillo) => {
                self.preparacion = Some(preparacion.clone());
                self.conexion = Some(preparado.conexion.clone());
                self.fase = Fase::Abierta;
            }
            (Ok(preparacion), ClasePreparado::Rojo) => {
                self.preparacion = Some(preparacion.clone());
                self.conexion = Some(preparado.conexion.clone());
                self.anotar_aviso(&preparado.fila.texto);
                if aceptada {
                    self.fase = Fase::Abierta;
                    self.aceptada = true;
                } else {
                    self.fase = Fase::Suspendida {
                        motivo: preparado.fila.texto.clone(),
                    };
                }
            }
            _ => {
                self.preparacion = None;
                self.fase = Fase::SinPreparar;
            }
        }
    }

    /// El host tal como lo ven las ventanas (`LibreAgentes`).
    fn info(&self, via: &ViaLibre, cerrando: bool) -> InfoLibreHost {
        let estado = match &self.fase {
            _ if cerrando => EstadoLibre::Cerrando,
            Fase::Cerrando => EstadoLibre::Cerrando,
            Fase::Suspendida { .. } => EstadoLibre::Suspendida,
            Fase::SinPreparar | Fase::Abierta => EstadoLibre::Abierta,
        };
        // El motivo de la suspensión va primero: lo enseñan ACEPTAR LA VÍA
        // LIBRE y la línea de MODOS.
        let mut avisos = Vec::new();
        if let Fase::Suspendida { motivo } = &self.fase {
            avisos.push(motivo.clone());
        }
        for aviso in &self.avisos {
            if !avisos.contains(aviso) {
                avisos.push(aviso.clone());
            }
        }
        InfoLibreHost {
            modo_id: via.modo_id,
            host_id: self.host_id,
            host: self.nombre.clone(),
            hasta_epoca: via.hasta_epoca,
            estado,
            preparado: self.preparacion.is_some(),
            aviso_fin: via.aviso_fin && !cerrando,
            bloqueo: self
                .preparacion
                .as_ref()
                .map(|preparacion| preparacion.bloqueo),
            sudo: match self.sudo {
                PermisoSudo::Permitido { .. } => SudoLibre::Permitido,
                PermisoSudo::PidePermiso => SudoLibre::PidePermiso,
            },
            avisos,
            recuentos: self.recuentos,
            agentes: self.agentes.iter().cloned().collect(),
            ptrace: self.ptrace_abierto
                || self
                    .preparacion
                    .as_ref()
                    .is_some_and(|preparacion| preparacion.ptrace.es_abierto()),
        }
    }

    /// Lo que va al fichero de estado (sin contraseñas ni contenido).
    fn guardado(&self, via: &ViaLibre) -> EstadoGuardado {
        EstadoGuardado {
            modo_id: via.modo_id,
            host_id: self.host_id,
            host: self.nombre.clone(),
            desde_epoca: via.desde_epoca,
            caduca_en: via.firma.caduca_en.clone(),
            renovado_en: via.firma.renovado_en.clone(),
            foto_antes: match &self.foto_antes {
                FotoAntes::NoTomada => FotoGuardada::NoTomada,
                FotoAntes::Fallida => FotoGuardada::Fallida,
                FotoAntes::Tomada(foto) => FotoGuardada::Tomada(Foto::clone(foto)),
            },
            foto_e: self.foto_e.as_deref().cloned(),
            procesos_desde: self.procesos_desde,
            recuentos: self.recuentos,
            sudo_ventana: self.sudo_ventana,
            rutas_escritas: self.rutas_escritas.clone(),
            acciones: self.acciones.clone(),
            snippets: self.snippets.clone(),
            agentes: self.agentes.iter().cloned().collect(),
        }
    }
}

/// Añade un texto a una lista guardada si no está, con el tope de la lista y
/// del texto (el fichero de estado los vuelve a acotar).
fn anadir_unico(lista: &mut Vec<String>, texto: &str, max: usize) {
    let texto = recortar_bytes(texto, max);
    if !texto.is_empty() && lista.len() < foto::MAX_LISTA_GUARDADA && !lista.contains(&texto) {
        lista.push(texto);
    }
}

/// El principio de un texto de hasta `max` bytes, sin partir un carácter.
fn recortar_bytes(texto: &str, max: usize) -> String {
    if texto.len() <= max {
        return texto.to_string();
    }
    let mut fin = max;
    while !texto.is_char_boundary(fin) {
        fin -= 1;
    }
    texto[..fin].to_string()
}

/// El nombre declarado de un agente tal como se guarda: limpio (sin controles
/// ni marcas invisibles) y acotado.
fn nombre_agente(agente: &str) -> String {
    let limpio = crate::app::agentes::limpiar(&recortar_bytes(agente, MAX_NOMBRE_AGENTE * 2));
    recortar_bytes(limpio.trim(), MAX_NOMBRE_AGENTE)
}

/// Una vía libre abierta: un modo libre vigente y los hosts que lleva.
#[derive(Debug)]
struct ViaLibre {
    modo_id: i64,
    desde_epoca: i64,
    hasta_epoca: i64,
    firma: Firma,
    hosts: BTreeMap<i64, HostLibre>,
    /// Ya pasó el aviso de `aviso_libre_min`.
    aviso_fin: bool,
    /// Pasó su hora y se pidió una relectura (el temporizador no cierra con lo
    /// que tiene en memoria).
    releer_pedido: Option<Instant>,
}

impl ViaLibre {
    fn nueva(modo: &ModoDado, ahora_epoca: i64) -> Self {
        let desde = modo
            .renovado_en
            .as_deref()
            .and_then(epoca_de_fecha)
            .or_else(|| epoca_de_fecha(&modo.creado_en))
            .unwrap_or(ahora_epoca);
        Self {
            modo_id: modo.id,
            desde_epoca: desde,
            hasta_epoca: epoca_de_fecha(&modo.caduca_en).unwrap_or(ahora_epoca),
            firma: Firma::de(modo),
            hosts: BTreeMap::new(),
            aviso_fin: false,
            releer_pedido: None,
        }
    }

    /// Los datos de la vía sin sus hosts (para el cierre de un host suelto).
    fn sin_hosts(&self) -> Self {
        Self {
            modo_id: self.modo_id,
            desde_epoca: self.desde_epoca,
            hasta_epoca: self.hasta_epoca,
            firma: self.firma.clone(),
            hosts: BTreeMap::new(),
            aviso_fin: false,
            releer_pedido: None,
        }
    }
}

/// Una vía libre (o la parte de un host) que se está cerrando.
#[derive(Debug)]
struct Cierre {
    via: ViaLibre,
    motivo: MotivoFin,
    /// Con `X`: no se espera a lo que corre ni se usa la contraseña.
    cortado: bool,
    /// La vía entera (si no, un host que dejó de estar cubierto).
    toda_la_via: bool,
    /// Ya tiene su tarea.
    lanzado: bool,
    /// Cuándo acabó (para el resumen: la hora prevista o antes).
    fin_epoca: i64,
    resumenes: BTreeMap<i64, ResumenHostLibre>,
    /// Ya tiene todos sus resúmenes y se está terminando (REGISTRO, ficheros):
    /// sus ficheros ya no se reescriben.
    terminando: bool,
}

/// Lo que se guarda de un host «sin comprobar» para `r` (una hora).
#[derive(Debug, Clone)]
struct Reintentable {
    nombre: String,
    desde_epoca: i64,
    hasta_epoca: i64,
    motivo: MotivoFin,
    agentes: Vec<String>,
    foto_antes: FotoAntes,
    foto_e: Option<Arc<Foto>>,
    procesos_desde: Option<i64>,
    recuentos: RecuentosLibre,
    sudo_ventana: bool,
    rutas_escritas: Vec<String>,
    acciones: Vec<String>,
    snippets: Vec<String>,
    expira: Instant,
    en_curso: bool,
}

/// Un fichero de estado leído al arrancar (`None`: no se pudo leer; se cierra
/// igual, como «sin foto de antes»).
#[derive(Debug)]
struct Recuperado {
    modo_id: i64,
    host_id: i64,
    guardado: Option<EstadoGuardado>,
}

/// El último aviso de retención de un host (Fase 18c): su número y lo que se
/// comparó, para saber si cambió entre pintarlo y liberar.
#[derive(Debug, Clone, PartialEq, Eq)]
struct AvisoGuardado {
    n: u64,
    motivo: String,
    lineas: Vec<String>,
    sin_respuesta: bool,
}

/// Lo que concilia la memoria con la base de datos.
struct Leido<'a> {
    modos: &'a [ModoDado],
    hosts: &'a [Host],
    con_verificaciones: &'a HashSet<i64>,
    ahora: &'a str,
    ahora_epoca: i64,
    instante: Instant,
}

/// Las vías libres del servidor, en `EstadoServidor.libres_agentes`. Solo
/// memoria (más el fichero de estado de cada host con actividad).
pub struct Libres {
    /// Las vías abiertas, por modo.
    vias: BTreeMap<i64, ViaLibre>,
    /// Con qué vía abierta va cada host (una a la vez).
    asignacion: HashMap<i64, i64>,
    /// Las vías (o partes) que se están cerrando, por un id propio.
    cierres: BTreeMap<u64, Cierre>,
    siguiente_cierre: u64,
    /// Lo preparado de cada host (vale [`VALIDEZ_PREPARADO`]).
    preparados: HashMap<i64, Preparado>,
    /// Las preparaciones en vuelo, compartidas por host.
    preparando: HashMap<i64, watch::Receiver<Option<Preparado>>>,
    /// El cerrojo de sudo de cada host (hallazgo 16 de la revisión): toda
    /// ejecución libre en el host lo tiene **de lectura** mientras corre, y lo
    /// que manda la contraseña de sudo (la comparación del arranque, la foto E
    /// y la orden que la usa) **de escritura**, desde antes de la foto rápida
    /// hasta que esa orden acaba. Así nada libre cambia el arranque entre la
    /// comparación y la contraseña. Por host, no por vía: sigue valiendo
    /// mientras la vía se cierra. Orden de cerrojos: este, después el de fotos
    /// del host y, por último, el estado (sin esperar nada con él tomado).
    cerrojos_sudo: HashMap<i64, Arc<RwLock<()>>>,
    /// Vías cortadas con `X` cuya fila aún está vigente: no se reabren con la
    /// misma firma.
    cerradas: HashMap<i64, Firma>,
    /// Los resúmenes que esperan a una ventana de la TUI.
    resumenes: VecDeque<ResumenLibre>,
    /// Los hosts «sin comprobar», por (modo, host): solo para `r` (tope y una
    /// hora). La retención de la contraseña no depende de esto: va en
    /// `sueltas`.
    reintentables: HashMap<(i64, i64), Reintentable>,
    /// La retención de seguridad de los hosts cuya vía libre acabó sin salir
    /// limpia (procesos de la vía vivos, cambios en A, B o C, «sin comprobar»
    /// o sin foto de antes; revisión de cierre, L2 y L3), por host: la
    /// contraseña no sale hacia ellos sin comparar su arranque hasta que una
    /// foto rápida con los procesos salga limpia o la persona apruebe con el
    /// aviso a la vista. Sin tope de número ni caducidad (su tamaño lo acotan
    /// los hosts); por host, [`MAX_SUELTAS_POR_HOST`] como mucho, y al llenarse
    /// se funden en una sin base (que retiene más, nunca menos).
    sueltas: HashMap<i64, Vec<RetenidaSuelta>>,
    /// `AceptarLibre` de hosts que aún no adoptó ninguna vía (hasta su
    /// plazo): la adopción de un rojo con lo preparado lo deja abierto.
    aceptaciones: HashMap<i64, Instant>,
    /// Los ficheros de estado leídos al arrancar, hasta la primera
    /// conciliación.
    recuperados: Vec<Recuperado>,
    /// Hosts con un fichero de retención que no se pudo leer (Fase 18c): si el
    /// nombre dice un host del inventario, queda retenido sin base.
    retenciones_sospechosas: Vec<i64>,
    /// Último aviso de retención servido a una ventana, por host.
    avisos_retencion: HashMap<i64, AvisoGuardado>,
    /// Último número de aviso usado por host (crece siempre, Fase 18c).
    siguiente_aviso_retencion: HashMap<i64, u64>,
    /// La última lista de `RetencionesSudo` difundida.
    ultima_lista_retenciones: Option<Vec<InfoRetencionSudo>>,
    /// Retenciones que la conciliación quiere borrar/reescribir (hosts que
    /// salieron del inventario o ficheros malos recuperados sin base).
    retenciones_por_borrar: Vec<i64>,
    retenciones_por_guardar: Vec<i64>,
    /// El inventario de la última conciliación (para los cierres).
    inventario: Arc<HashMap<i64, Host>>,
    despertar: Arc<Notify>,
    /// Sube con cada conciliación (lo esperan `aceptar` y `asegurar_host`).
    conciliado: watch::Sender<u64>,
    difusion_sucia: bool,
    ultima_difusion: Option<Instant>,
    ultima_lista: Option<Vec<InfoLibreHost>>,
    /// Se cancela al apagar: los cierres en vuelo se dejan (sus ficheros se
    /// rehacen al arrancar).
    cancelar: CancellationToken,
    semaforo_preparar: Arc<Semaphore>,
    semaforo_cierres: Arc<Semaphore>,
    /// La última versión escrita (o borrada) de cada fichero de estado: una
    /// escritura vieja nunca pisa a una nueva.
    escritos: Arc<MutexSincrono<HashMap<PathBuf, u64>>>,
    version_ficheros: u64,
    apagado: bool,
}

impl Default for Libres {
    fn default() -> Self {
        Self {
            vias: BTreeMap::new(),
            asignacion: HashMap::new(),
            cierres: BTreeMap::new(),
            siguiente_cierre: 1,
            preparados: HashMap::new(),
            preparando: HashMap::new(),
            cerrojos_sudo: HashMap::new(),
            cerradas: HashMap::new(),
            resumenes: VecDeque::new(),
            reintentables: HashMap::new(),
            sueltas: HashMap::new(),
            aceptaciones: HashMap::new(),
            recuperados: Vec::new(),
            retenciones_sospechosas: Vec::new(),
            avisos_retencion: HashMap::new(),
            siguiente_aviso_retencion: HashMap::new(),
            ultima_lista_retenciones: Some(Vec::new()),
            retenciones_por_borrar: Vec::new(),
            retenciones_por_guardar: Vec::new(),
            inventario: Arc::new(HashMap::new()),
            despertar: Arc::new(Notify::new()),
            conciliado: watch::channel(0).0,
            difusion_sucia: false,
            ultima_difusion: None,
            // Sin vías, nada que decir: la primera lista vacía no se difunde.
            ultima_lista: Some(Vec::new()),
            cancelar: CancellationToken::new(),
            semaforo_preparar: Arc::new(Semaphore::new(PREPARAR_A_LA_VEZ)),
            semaforo_cierres: Arc::new(Semaphore::new(CIERRES_A_LA_VEZ)),
            escritos: Arc::new(MutexSincrono::new(HashMap::new())),
            version_ficheros: 0,
            apagado: false,
        }
    }
}

/// `Debug` a mano: un resumen (ni contraseñas ni fotos).
impl std::fmt::Debug for Libres {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Libres")
            .field("vias", &self.vias.keys().collect::<Vec<_>>())
            .field("cierres", &self.cierres.len())
            .field("resumenes", &self.resumenes.len())
            .finish_non_exhaustive()
    }
}

/// Qué pasa con un `AceptarLibre`.
#[derive(Debug, PartialEq, Eq)]
enum Aceptacion {
    Aceptada,
    YaAbierta,
    NoSuspendida(&'static str),
    /// Ninguna vía tiene aún el host: se espera a la conciliación.
    Pendiente,
}

/// Cómo está un host para una acción que cambia algo ([`asegurar_host`]).
#[derive(Debug, PartialEq, Eq)]
enum Situacion {
    Abierta(Bloqueo),
    Suspendida(String),
    Preparar,
    /// La vía de ese modo aún no está en memoria.
    SinVia,
}

impl Libres {
    /// Lo que la evaluación de una petición necesita saber de las vías libres,
    /// copiado con el estado bloqueado justo antes de evaluar (en la petición y
    /// al aprobarla).
    #[must_use]
    pub fn vista(&self) -> VistaLibres {
        let mut hosts = HashMap::new();
        for via in self.vias.values() {
            for host in via.hosts.values() {
                hosts.insert(
                    host.host_id,
                    VistaHost {
                        modo_id: via.modo_id,
                        suspendido: !matches!(host.fase, Fase::Abierta | Fase::SinPreparar),
                        sudo_permitido: matches!(host.sudo, PermisoSudo::Permitido { .. }),
                        bloqueo: host
                            .preparacion
                            .as_ref()
                            .map(|preparacion| preparacion.bloqueo),
                    },
                );
            }
        }
        // Un host que se está cerrando cuenta como suspendido (gana a una vía
        // abierta del mismo host, que no puede tenerlo hasta que acabe).
        for cierre in self.cierres.values() {
            for host in cierre.via.hosts.values() {
                hosts.insert(
                    host.host_id,
                    VistaHost {
                        modo_id: cierre.via.modo_id,
                        suspendido: true,
                        sudo_permitido: false,
                        bloqueo: None,
                    },
                );
            }
        }
        let mut modos_cerrados: HashSet<i64> = self.cerradas.keys().copied().collect();
        modos_cerrados.extend(
            self.cierres
                .values()
                .filter(|cierre| cierre.toda_la_via)
                .map(|cierre| cierre.via.modo_id),
        );
        // Un modo renovado después de caducar tiene otra vía abierta: esa no
        // está cerrada.
        modos_cerrados.retain(|modo_id| !self.vias.contains_key(modo_id));
        VistaLibres {
            hosts,
            modos_cerrados,
        }
    }

    /// ¿Hay algo que el apagado por inactividad no deba perder? Una vía libre
    /// con actividad o cerrándose (su foto de después y su resumen).
    #[must_use]
    pub fn mantiene_vivo(&self) -> bool {
        self.con_actividad() > 0
    }

    /// Las vías libres con algún host con actividad, las que se están cerrando
    /// y las recuperadas del fichero de estado sin conciliar aún: se suman a
    /// `TrabajoServidor.agentes` (un servidor con una no se sustituye sin
    /// preguntar, T67).
    #[must_use]
    pub fn con_actividad(&self) -> u32 {
        let vias = self
            .vias
            .values()
            .filter(|via| via.hosts.values().any(HostLibre::actividad))
            .count();
        u32::try_from(vias + self.cierres.len() + self.recuperados.len()).unwrap_or(u32::MAX)
    }

    /// Las marcas de sudo que este equipo publica en su fichero de
    /// sincronización (Fase 25): una `via_libre` por host con vía viva
    /// (abierta, suspendida o cerrándose) y una `retenida` por host con la
    /// contraseña retenida y sin vía. El motivo nunca lleva rutas ni salidas.
    #[must_use]
    pub fn marcas_sudo_propias(&self) -> Vec<MarcaSudoPropia> {
        let mut por_host: BTreeMap<i64, MarcaSudoPropia> = BTreeMap::new();
        let ptrace_de = |host_id: i64| self.ptrace_abierto(host_id);
        for via in self.vias.values() {
            for host in via.hosts.values() {
                let agente = host
                    .agentes
                    .iter()
                    .next()
                    .cloned()
                    .unwrap_or_else(|| "agente".to_string());
                por_host.entry(host.host_id).or_insert(MarcaSudoPropia {
                    host_id: host.host_id,
                    tipo: "via_libre".to_string(),
                    motivo: format!("{agente} · libre"),
                    desde: via.desde_epoca,
                    ptrace: host.ptrace_abierto || ptrace_de(host.host_id),
                });
            }
        }
        for cierre in self.cierres.values() {
            for host in cierre.via.hosts.values() {
                let agente = host
                    .agentes
                    .iter()
                    .next()
                    .cloned()
                    .unwrap_or_else(|| "agente".to_string());
                por_host.entry(host.host_id).or_insert(MarcaSudoPropia {
                    host_id: host.host_id,
                    tipo: "via_libre".to_string(),
                    motivo: format!("{agente} · libre"),
                    desde: cierre.via.desde_epoca,
                    ptrace: host.ptrace_abierto || ptrace_de(host.host_id),
                });
            }
        }
        for host_id in self.sueltas.keys() {
            if por_host.contains_key(host_id) || self.hay_via(*host_id) {
                continue;
            }
            let Some((motivo, desde, ptrace)) = self.retencion_corta(*host_id) else {
                continue;
            };
            por_host.insert(
                *host_id,
                MarcaSudoPropia {
                    host_id: *host_id,
                    tipo: "retenida".to_string(),
                    motivo,
                    desde,
                    ptrace: ptrace || ptrace_de(*host_id),
                },
            );
        }
        por_host.into_values().collect()
    }

    /// La lista completa de `LibreAgentes`: un `InfoLibreHost` por host con vía
    /// libre (abierta, suspendida o cerrándose), por nombre de host.
    #[must_use]
    pub fn lista(&self) -> Vec<InfoLibreHost> {
        let mut lista: Vec<InfoLibreHost> = self
            .vias
            .values()
            .flat_map(|via| via.hosts.values().map(move |host| host.info(via, false)))
            .collect();
        lista.extend(self.cierres.values().flat_map(|cierre| {
            cierre
                .via
                .hosts
                .values()
                .map(move |host| host.info(&cierre.via, true))
        }));
        lista.sort_by(|a, b| {
            a.host
                .cmp(&b.host)
                .then(a.host_id.cmp(&b.host_id))
                .then(a.modo_id.cmp(&b.modo_id))
        });
        lista
    }

    /// La lista de `RetencionesSudo` para una ventana nueva (Fase 18c).
    #[must_use]
    pub fn retenciones_para_ventana(&self) -> Vec<InfoRetencionSudo> {
        self.lista_retenciones()
    }

    /// Lo que recibe una ventana nueva detrás de su `Bienvenida`: la lista de
    /// `LibreAgentes` si hay alguna vía libre (`None` si no hay ninguna: no se
    /// manda), y, solo si la ventana es interactiva (`Hola.interactiva`, la TUI),
    /// los resúmenes guardados, que **se le entregan a ella y dejan de estar
    /// pendientes**. Una orden de línea de órdenes nunca se los lleva.
    pub fn para_ventana_nueva(
        &mut self,
        interactiva: bool,
    ) -> (Option<Vec<InfoLibreHost>>, Vec<ResumenLibre>) {
        let lista = self.lista();
        let resumenes = if interactiva {
            self.resumenes.drain(..).collect()
        } else {
            Vec::new()
        };
        ((!lista.is_empty()).then_some(lista), resumenes)
    }

    /// Hay que difundir la lista y la revisión tiene trabajo.
    fn marcar(&mut self) {
        self.difusion_sucia = true;
        self.despertar.notify_one();
    }

    fn en_cierre(&self, host_id: i64) -> bool {
        self.cierres
            .values()
            .any(|cierre| cierre.via.hosts.contains_key(&host_id))
    }

    /// El host de una vía libre: el de su vía abierta o, si ya se está
    /// cerrando, el del último cierre que lo tiene (lo que corre termina y se
    /// anota durante el cierre).
    fn buscar_mut(&mut self, libre: RefLibre) -> Option<&mut HostLibre> {
        let abierta = self
            .vias
            .get(&libre.modo_id)
            .is_some_and(|via| via.hosts.contains_key(&libre.host_id));
        if abierta {
            return self
                .vias
                .get_mut(&libre.modo_id)
                .and_then(|via| via.hosts.get_mut(&libre.host_id));
        }
        self.cierres
            .values_mut()
            .rev()
            .filter(|cierre| cierre.via.modo_id == libre.modo_id)
            .find_map(|cierre| cierre.via.hosts.get_mut(&libre.host_id))
    }

    /// El host de una vía abierta y preparada, para una acción que cambia algo;
    /// si no, el error para el agente.
    fn host_para_actuar(&mut self, libre: RefLibre) -> Result<&mut HostLibre, ErrorPuerta> {
        let Some(host) = self
            .vias
            .get_mut(&libre.modo_id)
            .and_then(|via| via.hosts.get_mut(&libre.host_id))
        else {
            return Err(error_via_acabada());
        };
        if matches!(host.fase, Fase::Abierta) {
            return Ok(host);
        }
        Err(match host.fase {
            Fase::Suspendida { .. } => ErrorPuerta::nuevo(
                CodigoError::NivelInsuficiente,
                "La vía libre de este host está suspendida: no se ejecutó nada. Vuelve a pedirlo: \
                 irá con la aprobación de la persona.",
            ),
            Fase::SinPreparar => ErrorPuerta::nuevo(
                CodigoError::NivelInsuficiente,
                "La vía libre de este host tiene que prepararse otra vez: no se ejecutó nada. \
                 Vuelve a pedirlo.",
            ),
            Fase::Abierta | Fase::Cerrando => error_via_acabada(),
        })
    }

    fn nuevo_cierre(&mut self, cierre: Cierre) -> u64 {
        let id = self.siguiente_cierre;
        self.siguiente_cierre += 1;
        self.cierres.insert(id, cierre);
        self.marcar();
        id
    }

    /// Cierra una vía entera: sus hosts pasan a cerrándose y quedan libres
    /// para otra vía cuando acabe su cierre. Con `X` (`cortado`), las
    /// contraseñas se sueltan ya y la firma va a `cerradas` (no se reabre antes
    /// de que la ventana quite el modo).
    fn cerrar_via(&mut self, modo_id: i64, motivo: MotivoFin, cortado: bool, ahora_epoca: i64) {
        let Some(mut via) = self.vias.remove(&modo_id) else {
            return;
        };
        for host in via.hosts.values_mut() {
            host.fase = Fase::Cerrando;
            if cortado {
                host.soltar_clave();
            }
            self.asignacion.remove(&host.host_id);
        }
        if cortado {
            self.cerradas.insert(modo_id, via.firma.clone());
        }
        let fin_epoca = via.hasta_epoca.min(ahora_epoca);
        self.nuevo_cierre(Cierre {
            via,
            motivo,
            cortado,
            toda_la_via: true,
            lanzado: false,
            fin_epoca,
            resumenes: BTreeMap::new(),
            terminando: false,
        });
    }

    /// Cierra la parte de un host de una vía que sigue (dejó de estar
    /// cubierto).
    fn cerrar_host(&mut self, modo_id: i64, host_id: i64, motivo: MotivoFin, ahora_epoca: i64) {
        let Some(via) = self.vias.get_mut(&modo_id) else {
            return;
        };
        let Some(mut host) = via.hosts.remove(&host_id) else {
            return;
        };
        host.fase = Fase::Cerrando;
        let mut parte = via.sin_hosts();
        parte.hosts.insert(host_id, host);
        self.asignacion.remove(&host_id);
        let fin_epoca = parte.hasta_epoca.min(ahora_epoca);
        self.nuevo_cierre(Cierre {
            via: parte,
            motivo,
            cortado: false,
            toda_la_via: false,
            lanzado: false,
            fin_epoca,
            resumenes: BTreeMap::new(),
            terminando: false,
        });
    }

    /// Adopta un host en una vía, con lo preparado fresco si lo hay (y una
    /// aceptación pendiente, si la hay y sale rojo). Si una vía anterior del
    /// host no acabó limpia, la nueva hereda su retención (revisión de cierre,
    /// L2): no empieza de cero.
    fn adoptar(&mut self, modo_id: i64, host: &Host, instante: Instant) {
        let mut nuevo = HostLibre::nuevo(host.id, host.nombre.clone());
        if let Some(herencia) = self.herencia(host.id) {
            nuevo.heredar(&herencia);
        }
        if let Some(preparado) = self
            .preparados
            .get(&host.id)
            .filter(|preparado| preparado.vale_para(host, instante))
        {
            let aceptada = self
                .aceptaciones
                .get(&host.id)
                .is_some_and(|limite| *limite > instante);
            nuevo.aplicar_preparado(preparado, aceptada);
        }
        if nuevo.aceptada {
            self.aceptaciones.remove(&host.id);
        }
        if let Some(via) = self.vias.get_mut(&modo_id) {
            via.hosts.insert(host.id, nuevo);
            self.asignacion.insert(host.id, modo_id);
            self.difusion_sucia = true;
        }
    }

    /// Concilia la memoria con lo leído de la base de datos (ver el módulo):
    /// cierra lo que acabó, aplica la regla de continuidad, reparte lo
    /// recuperado del fichero de estado, crea las vías nuevas y adopta o suelta
    /// hosts. Lo lento (cierres) lo lanza la revisión.
    fn conciliar(&mut self, leido: &Leido<'_>) {
        let libres: BTreeMap<i64, &ModoDado> = leido
            .modos
            .iter()
            .filter(|modo| modo.modo == ModoAgente::Libre && modo.vigente(leido.ahora))
            .map(|modo| (modo.id, modo))
            .collect();
        // El inventario se refresca siempre: las retenciones y los avisos
        // pueden nombrar hosts aunque no haya ningún modo libre vigente.
        self.inventario = Arc::new(
            leido
                .hosts
                .iter()
                .map(|host| (host.id, host.clone()))
                .collect(),
        );
        // 0. Las retenciones (Fase 18c): un host que ya no está en el
        // inventario pierde su fichero; un fichero de retención que no se pudo
        // leer deja retenido sin base al host si existe.
        let ahora_epoca = leido.ahora_epoca;
        let inventario_ids: HashSet<i64> = leido.hosts.iter().map(|host| host.id).collect();
        let sobran: Vec<i64> = self
            .sueltas
            .keys()
            .copied()
            .filter(|host_id| !inventario_ids.contains(host_id))
            .collect();
        for host_id in sobran {
            self.sueltas.remove(&host_id);
            self.avisos_retencion.remove(&host_id);
            self.retenciones_por_borrar.push(host_id);
            self.difusion_sucia = true;
        }
        for host_id in std::mem::take(&mut self.retenciones_sospechosas) {
            if inventario_ids.contains(&host_id) {
                if !self.tiene_retencion(host_id) {
                    self.anadir_retencion(
                        host_id,
                        RetenidaSuelta {
                            base: None,
                            procesos_desde: None,
                            aceptados: ProcesosVistos::default(),
                            ptrace: false,
                            motivo: "recuperada".to_string(),
                            desde_epoca: ahora_epoca,
                            por_r: None,
                        },
                    );
                    self.retenciones_por_guardar.push(host_id);
                    self.difusion_sucia = true;
                }
            } else {
                self.retenciones_por_borrar.push(host_id);
            }
        }
        // 1. Las vías cuyo modo ya no está vigente se cierran enteras.
        let acabadas: Vec<i64> = self
            .vias
            .keys()
            .filter(|modo_id| !libres.contains_key(modo_id))
            .copied()
            .collect();
        for modo_id in acabadas {
            let caducada = self
                .vias
                .get(&modo_id)
                .is_some_and(|via| via.hasta_epoca <= leido.ahora_epoca);
            let motivo = if caducada {
                MotivoFin::Caducado
            } else {
                MotivoFin::Quitado
            };
            self.cerrar_via(modo_id, motivo, false, leido.ahora_epoca);
        }
        // 2. La regla de continuidad de las que siguen.
        for (modo_id, modo) in &libres {
            let nueva = Firma::de(modo);
            let Some(via) = self.vias.get_mut(modo_id) else {
                continue;
            };
            if via.firma == nueva {
                continue;
            }
            if renovada_a_tiempo(&via.firma, &nueva) {
                via.hasta_epoca = epoca_de_fecha(&nueva.caduca_en).unwrap_or(via.hasta_epoca);
                via.firma = nueva;
                via.aviso_fin = false;
                via.releer_pedido = None;
                self.difusion_sucia = true;
            } else {
                self.cerrar_via(*modo_id, MotivoFin::Caducado, false, leido.ahora_epoca);
            }
        }
        // 3. Lo recuperado del fichero de estado al arrancar.
        if !self.recuperados.is_empty() {
            self.repartir_recuperados(&libres, leido);
        }
        // 4. Las vías de cada modo libre: crear, soltar y adoptar.
        for (modo_id, modo) in &libres {
            let cubiertos = cubiertos_por(modo, leido.hosts, leido.con_verificaciones);
            if !self.vias.contains_key(modo_id) {
                if self.cerradas.get(modo_id) == Some(&Firma::de(modo)) {
                    continue;
                }
                self.cerradas.remove(modo_id);
                self.vias
                    .insert(*modo_id, ViaLibre::nueva(modo, leido.ahora_epoca));
                self.difusion_sucia = true;
            }
            let fuera: Vec<i64> = self
                .vias
                .get(modo_id)
                .map(|via| {
                    via.hosts
                        .keys()
                        .filter(|host_id| !cubiertos.contains_key(host_id))
                        .copied()
                        .collect()
                })
                .unwrap_or_default();
            for host_id in fuera {
                self.cerrar_host(*modo_id, host_id, MotivoFin::Descubierto, leido.ahora_epoca);
            }
            let mut otra_conexion = Vec::new();
            for (host_id, host) in &cubiertos {
                if let Some(propio) = self
                    .vias
                    .get_mut(modo_id)
                    .and_then(|via| via.hosts.get_mut(host_id))
                {
                    if propio.nombre != host.nombre {
                        propio.nombre.clone_from(&host.nombre);
                        self.difusion_sucia = true;
                    }
                    // Se preparó para otra conexión (otro usuario, dirección,
                    // puerto, identidad o salto): lo preparado no vale.
                    if propio.conexion.as_ref().is_some_and(|conexion| {
                        HuellaConexion::de(conexion) != HuellaConexion::de(host)
                    }) {
                        otra_conexion.push(*host_id);
                    }
                    continue;
                }
                // Con otra vía (abierta o cerrándose): se queda donde está.
                if self.asignacion.contains_key(host_id) || self.en_cierre(*host_id) {
                    continue;
                }
                self.adoptar(*modo_id, host, leido.instante);
            }
            // Su parte se cierra (con su foto de después, si hizo algo) y,
            // cuando acabe, se vuelve a adoptar sin preparar, sin sudo y sin lo
            // preparado para la conexión vieja.
            for host_id in otra_conexion {
                self.preparados.remove(&host_id);
                self.cerrar_host(*modo_id, host_id, MotivoFin::Descubierto, leido.ahora_epoca);
            }
        }
        // 5. Lo que ya no hace falta recordar.
        self.cerradas.retain(|modo_id, firma| {
            libres
                .get(modo_id)
                .is_some_and(|modo| Firma::de(modo) == *firma)
        });
        self.aceptaciones
            .retain(|_, limite| *limite > leido.instante);
        self.conciliado
            .send_modify(|vuelta| *vuelta = vuelta.wrapping_add(1));
        self.marcar();
    }

    /// Reparte los ficheros de estado recuperados: un host que sigue cubierto
    /// por su modo (con la misma firma, o renovado antes de caducar) continúa
    /// su vía con lo guardado; los demás se cierran con el motivo «arranque»,
    /// un cierre por modo.
    fn repartir_recuperados(&mut self, libres: &BTreeMap<i64, &ModoDado>, leido: &Leido<'_>) {
        let mut cierres_de_arranque: HashMap<i64, u64> = HashMap::new();
        for recuperado in std::mem::take(&mut self.recuperados) {
            let host = leido
                .hosts
                .iter()
                .find(|host| host.id == recuperado.host_id && host.tipo.es_ssh());
            let nombre = host
                .map(|host| host.nombre.clone())
                .or_else(|| {
                    recuperado
                        .guardado
                        .as_ref()
                        .map(|guardado| guardado.host.clone())
                })
                .unwrap_or_else(|| format!("host {}", recuperado.host_id));
            let host_libre = match &recuperado.guardado {
                Some(guardado) => HostLibre::de_guardado(guardado, nombre),
                None => HostLibre::sin_datos(recuperado.host_id, nombre),
            };
            let continua = recuperado.guardado.as_ref().and_then(|guardado| {
                let modo = libres.get(&guardado.modo_id)?;
                let host = host?;
                let guardada = Firma {
                    caduca_en: guardado.caduca_en.clone(),
                    renovado_en: guardado.renovado_en.clone(),
                };
                let actual = Firma::de(modo);
                let misma = guardada == actual || renovada_a_tiempo(&guardada, &actual);
                let cubierto =
                    cubiertos_por(modo, std::slice::from_ref(host), leido.con_verificaciones)
                        .contains_key(&host.id);
                (misma && cubierto).then_some((*modo, guardado.desde_epoca))
            });
            let host_libre = match continua {
                Some((modo, desde)) => match self.reanudar(modo, desde, host_libre, leido) {
                    Ok(()) => continue,
                    Err(devuelto) => *devuelto,
                },
                None => host_libre,
            };
            // Se cierra: un cierre por modo, con los datos de la vía guardados.
            let modo_id = recuperado.modo_id;
            let cierre_id = match cierres_de_arranque.get(&modo_id) {
                Some(id) => *id,
                None => {
                    let guardado = recuperado.guardado.as_ref();
                    let caduca_en = guardado.map(|g| g.caduca_en.clone()).unwrap_or_default();
                    let hasta = epoca_de_fecha(&caduca_en).unwrap_or(leido.ahora_epoca);
                    let via = ViaLibre {
                        modo_id,
                        desde_epoca: guardado.map_or(hasta, |g| g.desde_epoca),
                        hasta_epoca: hasta,
                        firma: Firma {
                            caduca_en,
                            renovado_en: guardado.and_then(|g| g.renovado_en.clone()),
                        },
                        hosts: BTreeMap::new(),
                        aviso_fin: false,
                        releer_pedido: None,
                    };
                    let id = self.nuevo_cierre(Cierre {
                        fin_epoca: via.hasta_epoca.min(leido.ahora_epoca),
                        via,
                        motivo: MotivoFin::Arranque,
                        cortado: false,
                        toda_la_via: true,
                        lanzado: false,
                        resumenes: BTreeMap::new(),
                        terminando: false,
                    });
                    cierres_de_arranque.insert(modo_id, id);
                    id
                }
            };
            if let Some(cierre) = self.cierres.get_mut(&cierre_id) {
                let mut host_libre = host_libre;
                host_libre.fase = Fase::Cerrando;
                cierre.via.hosts.insert(host_libre.host_id, host_libre);
            }
        }
    }

    /// Un host recuperado continúa en la vía de su modo (creándola si hace
    /// falta). Si no puede (otra vía lo tiene, se está cerrando o ya tiene
    /// actividad en esta vida del servidor), se devuelve para cerrarlo.
    fn reanudar(
        &mut self,
        modo: &ModoDado,
        desde_epoca: i64,
        mut recuperado: HostLibre,
        leido: &Leido<'_>,
    ) -> Result<(), Box<HostLibre>> {
        let host_id = recuperado.host_id;
        if self.en_cierre(host_id)
            || self
                .asignacion
                .get(&host_id)
                .is_some_and(|otro| *otro != modo.id)
            || self.cerradas.get(&modo.id) == Some(&Firma::de(modo))
        {
            return Err(Box::new(recuperado));
        }
        let via = self.vias.entry(modo.id).or_insert_with(|| {
            let mut via = ViaLibre::nueva(modo, leido.ahora_epoca);
            via.desde_epoca = desde_epoca;
            via
        });
        if let Some(existente) = via.hosts.get(&host_id) {
            if existente.actividad() {
                return Err(Box::new(recuperado));
            }
            // Lo preparado en esta vida del servidor se queda.
            recuperado.fase = existente.fase.clone();
            recuperado.preparacion.clone_from(&existente.preparacion);
            recuperado.conexion.clone_from(&existente.conexion);
            recuperado.aceptada = existente.aceptada;
            recuperado.bloqueo_perdido = existente.bloqueo_perdido;
            for aviso in existente.avisos.clone() {
                recuperado.anotar_aviso(&aviso);
            }
        }
        via.hosts.insert(host_id, recuperado);
        self.asignacion.insert(host_id, modo.id);
        self.difusion_sucia = true;
        Ok(())
    }

    /// `X`: todas las vías abiertas se cierran cortadas (las contraseñas se
    /// sueltan ya) y los cierres en curso dejan de esperar a lo que corre y de
    /// usar la contraseña. Devuelve las vías cortadas (por su modo): las
    /// abiertas y las que se estaban cerrando.
    fn cortar_todo(&mut self, ahora_epoca: i64) -> u32 {
        // Las vías (por su modo) que corta: las abiertas y las que se estaban
        // cerrando y aún no habían terminado (hallazgo 25).
        let mut cortadas: BTreeSet<i64> = self
            .cierres
            .values()
            .filter(|cierre| !cierre.cortado && !cierre.terminando)
            .map(|cierre| cierre.via.modo_id)
            .collect();
        let modos: Vec<i64> = self.vias.keys().copied().collect();
        for modo_id in &modos {
            self.cerrar_via(*modo_id, MotivoFin::Cortado, true, ahora_epoca);
            cortadas.insert(*modo_id);
        }
        for cierre in self.cierres.values_mut() {
            cierre.cortado = true;
            for host in cierre.via.hosts.values_mut() {
                host.soltar_clave();
            }
        }
        self.aceptaciones.clear();
        self.marcar();
        u32::try_from(cortadas.len()).unwrap_or(u32::MAX)
    }

    /// Lo que hizo una petición por la vía libre (ver [`anotar`]).
    fn anotar(&mut self, libre: RefLibre, hecho: Hecho, sudo: SudoRegistro, agente: &str) {
        let Some(host) = self.buscar_mut(libre) else {
            return;
        };
        let r = &mut host.recuentos;
        match hecho {
            Hecho::Lectura => r.lecturas = r.lecturas.saturating_add(1),
            Hecho::Orden => r.ordenes = r.ordenes.saturating_add(1),
            Hecho::OrdenLibre => r.ordenes_libres = r.ordenes_libres.saturating_add(1),
            Hecho::Escritura(ruta) => {
                r.escrituras = r.escrituras.saturating_add(1);
                anadir_unico(&mut host.rutas_escritas, &ruta, foto::MAX_RUTA);
            }
            Hecho::Accion(accion) => {
                r.acciones = r.acciones.saturating_add(1);
                anadir_unico(&mut host.acciones, &accion, foto::MAX_NOMBRE_RESUMEN);
            }
            Hecho::Snippet(nombre) => {
                r.snippets = r.snippets.saturating_add(1);
                anadir_unico(&mut host.snippets, &nombre, foto::MAX_NOMBRE_RESUMEN);
            }
        }
        if sudo != SudoRegistro::No {
            host.recuentos.sudo = host.recuentos.sudo.saturating_add(1);
        }
        if sudo == SudoRegistro::SiVentana {
            host.sudo_ventana = true;
        }
        host.anotar_agente(agente);
        if host.actividad() {
            host.sucio = true;
        }
        self.marcar();
    }

    /// Olvida el permiso y la contraseña de sudo de un host, en su vía y en
    /// sus cierres. `true` si tenía permiso.
    fn olvidar_clave(&mut self, host_id: i64) -> bool {
        let mut habia = false;
        for via in self.vias.values_mut() {
            if let Some(host) = via.hosts.get_mut(&host_id) {
                habia |= host.soltar_clave();
            }
        }
        for cierre in self.cierres.values_mut() {
            if let Some(host) = cierre.via.hosts.get_mut(&host_id) {
                habia |= host.soltar_clave();
            }
        }
        if habia {
            self.marcar();
        }
        habia
    }

    /// El bloqueo de sudo ya no está (una orden libre o una lectura con él
    /// dieron 90): el host queda **suspendido** (*con aprobación*) con el
    /// motivo hasta que la persona lo acepte (revisión de cierre, L8: un
    /// bloqueo perdido, que el agente puede provocar, no reabre el host en
    /// silencio sin bloqueo), lo preparado se olvida, las lecturas siguen con el
    /// bloqueo que tenía (dan 90 en vez de correr sin él) y su permiso de sudo
    /// vuelve a «pide permiso» (con un aviso si lo tenía).
    fn bloqueo_perdido(&mut self, host_id: i64) {
        self.preparados.remove(&host_id);
        let Some(modo_id) = self.asignacion.get(&host_id).copied() else {
            return;
        };
        if let Some(host) = self
            .vias
            .get_mut(&modo_id)
            .and_then(|via| via.hosts.get_mut(&host_id))
        {
            if host.fase != Fase::Cerrando {
                let tenia = host
                    .preparacion
                    .as_ref()
                    .map(|preparacion| preparacion.bloqueo)
                    .filter(|bloqueo| *bloqueo != Bloqueo::No)
                    .or(host.bloqueo_perdido);
                host.fase = Fase::Suspendida {
                    motivo: MOTIVO_BLOQUEO_PERDIDO.to_string(),
                };
                host.preparacion = None;
                host.bloqueo_perdido = tenia;
                host.aceptada = false;
                // El permiso «hasta que acabe la ventana» se dio para un host
                // con bloqueo: vuelve a «pide permiso» (hallazgo 21).
                if host.soltar_clave() {
                    host.anotar_aviso(AVISO_SUDO_SOLTADO);
                }
            }
        }
        self.marcar();
    }

    /// `AceptarLibre` sobre el estado (ver [`aceptar`]).
    fn aceptar_host(&mut self, host_id: i64, limite: Instant) -> Aceptacion {
        if let Some(modo_id) = self.asignacion.get(&host_id).copied() {
            let Some(host) = self
                .vias
                .get_mut(&modo_id)
                .and_then(|via| via.hosts.get_mut(&host_id))
            else {
                return Aceptacion::NoSuspendida(MOTIVO_ACABANDO);
            };
            let resultado = match host.fase {
                // Tras perder el bloqueo (L8), aceptarlo es volver a prepararlo
                // en su siguiente acción: lo que salga (sin bloqueo, amarillo,
                // lo ha aceptado la persona; un rojo, suspendido otra vez).
                Fase::Suspendida { .. }
                    if host.bloqueo_perdido.is_some() || host.preparacion.is_none() =>
                {
                    host.fase = Fase::SinPreparar;
                    host.bloqueo_perdido = None;
                    host.aceptada = false;
                    host.anotar_aviso(AVISO_BLOQUEO_PERDIDO);
                    Aceptacion::Aceptada
                }
                Fase::Suspendida { .. } => {
                    host.fase = Fase::Abierta;
                    host.aceptada = true;
                    Aceptacion::Aceptada
                }
                Fase::Abierta => Aceptacion::YaAbierta,
                Fase::SinPreparar => Aceptacion::NoSuspendida(
                    "ese host no está suspendido: se prepara en su primera acción",
                ),
                Fase::Cerrando => Aceptacion::NoSuspendida(MOTIVO_ACABANDO),
            };
            self.aceptaciones.remove(&host_id);
            if resultado == Aceptacion::Aceptada {
                self.marcar();
            }
            return resultado;
        }
        if self.en_cierre(host_id) {
            return Aceptacion::NoSuspendida(MOTIVO_ACABANDO);
        }
        self.aceptaciones.insert(host_id, limite);
        Aceptacion::Pendiente
    }

    /// Cómo está un host para una acción que cambia algo por la vía del modo
    /// `modo_id`: lo adopta si la vía lo cubre y aún no lo tiene (la
    /// evaluación acaba de leer que lo cubre), y aplica lo preparado fresco.
    fn situacion(&mut self, modo_id: i64, host: &Host, instante: Instant) -> Situacion {
        let acabando = self.cerradas.contains_key(&modo_id)
            || self.en_cierre(host.id)
            || (!self.vias.contains_key(&modo_id)
                && self
                    .cierres
                    .values()
                    .any(|cierre| cierre.toda_la_via && cierre.via.modo_id == modo_id));
        if acabando {
            return Situacion::Suspendida(MOTIVO_ACABANDO.to_string());
        }
        if !self.vias.contains_key(&modo_id) {
            return Situacion::SinVia;
        }
        if self
            .asignacion
            .get(&host.id)
            .is_some_and(|otro| *otro != modo_id)
        {
            return Situacion::Suspendida(MOTIVO_OTRA_VIA.to_string());
        }
        let adoptado = self
            .vias
            .get(&modo_id)
            .is_some_and(|via| via.hosts.contains_key(&host.id));
        if !adoptado {
            self.adoptar(modo_id, host, instante);
        }
        let fresco = self
            .preparados
            .get(&host.id)
            .filter(|preparado| preparado.vale_para(host, instante))
            .cloned();
        let Some(propio) = self
            .vias
            .get_mut(&modo_id)
            .and_then(|via| via.hosts.get_mut(&host.id))
        else {
            return Situacion::SinVia;
        };
        if propio.fase == Fase::SinPreparar {
            if let Some(preparado) = &fresco {
                propio.aplicar_preparado(preparado, false);
            }
        }
        let situacion = match &propio.fase {
            Fase::Abierta => propio
                .preparacion
                .as_ref()
                .map_or(Situacion::Preparar, |preparacion| {
                    Situacion::Abierta(preparacion.bloqueo)
                }),
            Fase::Suspendida { motivo } => Situacion::Suspendida(motivo.clone()),
            Fase::SinPreparar => Situacion::Preparar,
            Fase::Cerrando => Situacion::Suspendida(MOTIVO_ACABANDO.to_string()),
        };
        self.marcar();
        situacion
    }

    /// Aplica una preparación hecha para una acción (ver [`asegurar_host`]).
    fn aplicar_preparacion(
        &mut self,
        modo_id: i64,
        host_id: i64,
        preparado: &Preparado,
    ) -> Result<Acceso, ErrorPuerta> {
        let Some(propio) = self
            .vias
            .get_mut(&modo_id)
            .and_then(|via| via.hosts.get_mut(&host_id))
        else {
            return Ok(Acceso::Suspendida {
                motivo: MOTIVO_ACABANDO.to_string(),
            });
        };
        if propio.fase == Fase::SinPreparar {
            if let Err(motivo) = &preparado.preparacion {
                if preparado.fila.error.as_deref() == Some(SHELL_NO_SOPORTADO) {
                    return Err(ErrorPuerta::nuevo(
                        CodigoError::FalloRemoto,
                        crate::agentes::peticiones::MENSAJE_CSH_AGENTE,
                    ));
                }
                return Err(ErrorPuerta::nuevo(
                    CodigoError::HostInalcanzable,
                    format!(
                        "No se pudo preparar la vía libre en este host, así que no se ejecutó \
                         nada. {motivo}"
                    ),
                ));
            }
            propio.aplicar_preparado(preparado, false);
        }
        let acceso = match &propio.fase {
            Fase::Abierta => match &propio.preparacion {
                Some(preparacion) => Ok(Acceso::Abierta {
                    bloqueo: preparacion.bloqueo,
                }),
                None => Err(ErrorPuerta::nuevo(
                    CodigoError::HostInalcanzable,
                    "No se pudo preparar la vía libre en este host, así que no se ejecutó nada.",
                )),
            },
            Fase::Suspendida { motivo } => Ok(Acceso::Suspendida {
                motivo: motivo.clone(),
            }),
            Fase::SinPreparar => Err(ErrorPuerta::nuevo(
                CodigoError::HostInalcanzable,
                "No se pudo preparar la vía libre en este host, así que no se ejecutó nada.",
            )),
            Fase::Cerrando => Ok(Acceso::Suspendida {
                motivo: MOTIVO_ACABANDO.to_string(),
            }),
        };
        self.marcar();
        acceso
    }

    /// Guarda un resumen hasta que llegue una ventana de la TUI (los más
    /// viejos se van con el tope: siempre quedan en REGISTRO).
    fn guardar_resumen(&mut self, resumen: ResumenLibre) {
        while self.resumenes.len() >= MAX_RESUMENES {
            self.resumenes.pop_front();
        }
        self.resumenes.push_back(resumen);
    }

    /// Guarda la foto de antes de un host «sin comprobar» para `r`.
    fn guardar_reintentable(&mut self, clave: (i64, i64), reintentable: Reintentable) {
        if !self.reintentables.contains_key(&clave) && self.reintentables.len() >= MAX_REINTENTABLES
        {
            if let Some(vieja) = self
                .reintentables
                .iter()
                .filter(|(_, guardado)| !guardado.en_curso)
                .min_by_key(|(_, guardado)| guardado.expira)
                .map(|(clave, _)| *clave)
            {
                self.reintentables.remove(&vieja);
            } else {
                return;
            }
        }
        self.reintentables.insert(clave, reintentable);
    }

    /// El cerrojo de sudo de un host (lo crea si no está).
    fn cerrojo_sudo(&mut self, host_id: i64) -> Arc<RwLock<()>> {
        Arc::clone(
            self.cerrojos_sudo
                .entry(host_id)
                .or_insert_with(|| Arc::new(RwLock::new(()))),
        )
    }

    /// Lo que caduca solo.
    fn podar(&mut self, instante: Instant) {
        // Un cerrojo que nadie tiene ni espera se olvida.
        self.cerrojos_sudo
            .retain(|_, cerrojo| Arc::strong_count(cerrojo) > 1);
        self.preparados
            .retain(|_, preparado| preparado.fresco(instante));
        self.reintentables
            .retain(|_, guardado| guardado.en_curso || guardado.expira > instante);
        self.aceptaciones.retain(|_, limite| *limite > instante);
    }

    /// Lo que puede dormir la revisión antes de su siguiente vuelta.
    fn proxima_revision(&self, instante: Instant, epoca: i64, aviso: Option<Duration>) -> Duration {
        let segundos = |segundos: i64| Duration::from_secs(u64::try_from(segundos).unwrap_or(0));
        let mut espera = REVISION_MAXIMA;
        if self.cierres.values().any(|cierre| !cierre.lanzado) {
            return REVISION_MINIMA;
        }
        for via in self.vias.values() {
            let falta = via.hasta_epoca - epoca;
            if falta > 0 {
                espera = espera.min(segundos(falta));
            } else {
                let tras_pedir = via.releer_pedido.map_or(Duration::ZERO, |pedido| {
                    RELEER_CADUCADA.saturating_sub(instante.saturating_duration_since(pedido))
                });
                espera = espera.min(tras_pedir);
            }
            if let Some(aviso) = aviso {
                if !via.aviso_fin {
                    let aviso = i64::try_from(aviso.as_secs()).unwrap_or(i64::MAX);
                    espera = espera.min(segundos(falta.saturating_sub(aviso)));
                }
            }
        }
        let hosts = self.vias.values().flat_map(|via| via.hosts.values()).chain(
            self.cierres
                .values()
                .filter(|cierre| !cierre.terminando)
                .flat_map(|cierre| cierre.via.hosts.values()),
        );
        for host in hosts.filter(|host| host.sucio) {
            let pasado = host.volcado.map_or(VOLCADO_MINIMO, |volcado| {
                instante.saturating_duration_since(volcado)
            });
            espera = espera.min(VOLCADO_MINIMO.saturating_sub(pasado));
        }
        if self.difusion_sucia {
            let pasado = self.ultima_difusion.map_or(RITMO_LIBRES, |ultima| {
                instante.saturating_duration_since(ultima)
            });
            espera = espera.min(RITMO_LIBRES.saturating_sub(pasado));
        }
        espera.max(REVISION_MINIMA)
    }

    /// El host de una vía libre cuyo fichero de estado aún se escribe: el de su
    /// vía abierta o el de un cierre que no está terminando.
    fn para_volcar(&self, libre: RefLibre) -> Option<(&ViaLibre, &HostLibre)> {
        if let Some(host) = self
            .vias
            .get(&libre.modo_id)
            .and_then(|via| via.hosts.get(&libre.host_id).map(|host| (via, host)))
        {
            return Some(host);
        }
        self.cierres
            .values()
            .rev()
            .filter(|cierre| !cierre.terminando && cierre.via.modo_id == libre.modo_id)
            .find_map(|cierre| {
                cierre
                    .via
                    .hosts
                    .get(&libre.host_id)
                    .map(|host| (&cierre.via, host))
            })
    }

    fn para_volcar_mut(&mut self, libre: RefLibre) -> Option<&mut HostLibre> {
        let abierta = self
            .vias
            .get(&libre.modo_id)
            .is_some_and(|via| via.hosts.contains_key(&libre.host_id));
        if abierta {
            return self
                .vias
                .get_mut(&libre.modo_id)
                .and_then(|via| via.hosts.get_mut(&libre.host_id));
        }
        self.cierres
            .values_mut()
            .rev()
            .filter(|cierre| !cierre.terminando && cierre.via.modo_id == libre.modo_id)
            .find_map(|cierre| cierre.via.hosts.get_mut(&libre.host_id))
    }

    /// El fichero de estado de un host tal como está ahora, con su versión.
    ///
    /// Solo de una vía abierta o de un cierre que aún no termina: un cierre que
    /// ya está terminando (o que ya terminó) borra su fichero, y nada lo vuelve a
    /// escribir detrás (hallazgo 4).
    fn volcado(&mut self, libre: RefLibre, dir: &Path, instante: Instant) -> Option<Volcado> {
        let texto = {
            let (via, host) = self.para_volcar(libre)?;
            host.guardado(via).a_texto()
        };
        self.version_ficheros += 1;
        let version = self.version_ficheros;
        let host = self.para_volcar_mut(libre)?;
        host.con_fichero = true;
        host.sucio = false;
        host.volcado = Some(instante);
        Some(Volcado {
            dir: dir.to_path_buf(),
            ruta: ruta_fichero(dir, libre.modo_id, libre.host_id),
            texto,
            version,
        })
    }

    /// ¿Usa otra vía (abierta, o un cierre que no es `excepto`) el fichero de
    /// ese modo y host? Un modo renovado tarde o un host que volvió a su vía
    /// escriben el mismo nombre: el cierre viejo no se lo borra.
    fn fichero_en_uso(&self, libre: RefLibre, excepto: u64) -> bool {
        let abierta = self
            .vias
            .get(&libre.modo_id)
            .and_then(|via| via.hosts.get(&libre.host_id))
            .is_some_and(|host| host.con_fichero);
        abierta
            || self.cierres.iter().any(|(id, cierre)| {
                *id != excepto
                    && !cierre.terminando
                    && cierre.via.modo_id == libre.modo_id
                    && cierre
                        .via
                        .hosts
                        .get(&libre.host_id)
                        .is_some_and(|host| host.con_fichero)
            })
    }

    /// El borrado del fichero de estado de un host, con su versión (gana a
    /// toda escritura anterior).
    fn borrado(&mut self, libre: RefLibre, dir: &Path) -> Borrado {
        self.version_ficheros += 1;
        Borrado {
            ruta: ruta_fichero(dir, libre.modo_id, libre.host_id),
            version: self.version_ficheros,
        }
    }
}

/// Los hosts que cubre un modo libre: `ssh`, sin `sin-agentes`, sin
/// verificaciones previas (D515) y nunca por «todos» (no vale para la vía
/// libre: una fila así no abre nada).
fn cubiertos_por<'a>(
    modo: &ModoDado,
    hosts: &'a [Host],
    con_verificaciones: &HashSet<i64>,
) -> BTreeMap<i64, &'a Host> {
    hosts
        .iter()
        .filter(|host| modos::es_visible(host) && !con_verificaciones.contains(&host.id))
        .filter(|host| {
            modos::destinos_que_cubren(modo, host)
                .iter()
                .any(|destino| !matches!(destino, DestinoModo::Todos))
        })
        .map(|host| (host.id, host))
        .collect()
}

fn error_via_acabada() -> ErrorPuerta {
    ErrorPuerta::nuevo(
        CodigoError::NivelInsuficiente,
        "La vía libre de este host acabó: no se ejecutó nada. Si sigue haciendo falta, vuelve a \
         pedirlo: irá con la aprobación de la persona.",
    )
}

/// Lo que la evaluación sabe de un host con vía libre.
#[derive(Debug, Clone, Copy)]
struct VistaHost {
    modo_id: i64,
    suspendido: bool,
    sudo_permitido: bool,
    bloqueo: Option<Bloqueo>,
}

/// Lo que la evaluación de una petición sabe de las vías libres (una copia de
/// [`Libres`], [`Libres::vista`]). La usa `puerta::evaluar` para las
/// condiciones de cada host (`CondicionesHost.libre_suspendido`), el permiso de
/// sudo (`modos::requisito`) y el bloqueo de las órdenes libres.
#[derive(Debug, Clone, Default)]
pub struct VistaLibres {
    hosts: HashMap<i64, VistaHost>,
    /// Modos cuya vía se cortó con `X` (y la fila sigue vigente) o se está
    /// cerrando entera.
    modos_cerrados: HashSet<i64>,
}

impl VistaLibres {
    /// ¿Cuenta la vía libre del modo `modo_id` en el host como *con
    /// aprobación*? Sí si está suspendida (un rojo sin aceptar), cerrándose o
    /// cortada con `X` (con la fila aún vigente en la base), y si el host va
    /// por la vía de otro modo. Un host sin preparar **no** está suspendido: se
    /// prepara en su primera acción ([`asegurar_host`]).
    #[must_use]
    pub fn suspendido(&self, host_id: i64, modo_id: i64) -> bool {
        if self.modos_cerrados.contains(&modo_id) {
            return true;
        }
        self.hosts
            .get(&host_id)
            .is_some_and(|host| host.modo_id != modo_id || host.suspendido)
    }

    /// ¿Tiene el host el permiso de sudo «hasta que acabe la ventana»?
    #[must_use]
    pub fn sudo_permitido(&self, host_id: i64) -> bool {
        self.hosts
            .get(&host_id)
            .is_some_and(|host| host.sudo_permitido && !host.suspendido)
    }

    /// El bloqueo con el que se preparó el host, si se preparó (y no está
    /// suspendido).
    #[must_use]
    pub fn bloqueo(&self, host_id: i64) -> Option<Bloqueo> {
        self.hosts
            .get(&host_id)
            .filter(|host| !host.suspendido)
            .and_then(|host| host.bloqueo)
    }

    /// Por cuál de los modos libres que cubren el host va su vía libre: el que
    /// ya la lleva (un host no salta de una vía a otra mientras la suya siga
    /// vigente) o, si ninguno, el de id menor que no esté cerrado (o el menor).
    /// `None` si `libres` está vacía.
    #[must_use]
    pub fn modo_preferido(&self, host_id: i64, libres: &[i64]) -> Option<i64> {
        if let Some(host) = self.hosts.get(&host_id) {
            if libres.contains(&host.modo_id) {
                return Some(host.modo_id);
            }
        }
        libres
            .iter()
            .filter(|modo_id| !self.modos_cerrados.contains(modo_id))
            .min()
            .or_else(|| libres.iter().min())
            .copied()
    }
}

// ---------------------------------------------------------- lo que se usa

/// Cómo está la vía libre de un host para una acción que cambia algo
/// ([`asegurar_host`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Acceso {
    /// Abierta (✓, amarillo o un rojo aceptado), con el bloqueo con el que se
    /// preparó: las órdenes libres corren con él.
    Abierta { bloqueo: Bloqueo },
    /// Suspendida (un rojo sin aceptar): la petición va por el camino *con
    /// aprobación* y la barra dice «vía libre suspendida · motivo».
    Suspendida { motivo: String },
}

/// Lo que hizo una petición por la vía libre, para los recuentos y el resumen
/// ([`anotar`]). Si usó sudo va aparte (`SudoRegistro`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hecho {
    /// Una lectura: las herramientas de leer, las órdenes de lectura y
    /// `leer_fichero`.
    Lectura,
    /// `ejecutar` con `sudo` (una lista de argumentos).
    Orden,
    /// `ejecutar` con una orden libre (texto, con el bloqueo del host).
    OrdenLibre,
    /// `escribir_fichero`, con la ruta escrita.
    Escritura(String),
    /// `accion_servicio`, con la unidad y la acción («nginx.service
    /// restart»).
    Accion(String),
    /// `lanzar_snippet`, con el nombre del snippet.
    Snippet(String),
}

/// El permiso para una acción con sudo por la vía libre, con la contraseña si
/// hace falta. **Solo lo crea [`preparar_sudo`]** (su constructor es privado):
/// el trabajo de una petición libre recibe un `PaseSudo`, nunca una contraseña
/// suelta, así que ninguna contraseña sale hacia un host con vía libre sin que
/// antes se haya comparado su arranque (informe §7.6). Con contraseña lleva el
/// cerrojo de sudo del host **de escritura** (hallazgo 16): quien lo recibe lo
/// conserva hasta que acaba la orden que la usa, y nada libre corre en el host
/// mientras tanto.
pub struct PaseSudo {
    clave: Option<Secreto>,
    ventana: bool,
    /// La foto E con esta contraseña salió bien: sudo ya la aceptó.
    validada: bool,
    /// La persona pidió «hasta que acabe la ventana», pero la contraseña aún
    /// no se ha probado (la foto E ya se había tomado): el permiso no se ha
    /// guardado. Lo guarda [`fijar_permiso_hasta_fin`] cuando sudo la acepte
    /// (revisión de cierre, P-1): nunca se guarda, ni sustituye a una buena,
    /// una contraseña sin probar.
    hasta_fin_pendiente: bool,
    escritura: Option<OwnedRwLockWriteGuard<()>>,
}

impl PaseSudo {
    /// La contraseña (en `Zeroizing`), si hace falta (no con NOPASSWD ni root).
    #[must_use]
    pub fn clave(&self) -> Option<&Secreto> {
        self.clave.as_ref()
    }

    /// Viene del permiso «hasta que acabe la ventana» (la contraseña que usa
    /// es la guardada): si sudo la rechaza, se olvida.
    #[must_use]
    pub fn ventana(&self) -> bool {
        self.ventana
    }

    /// sudo ya aceptó esta contraseña al tomar la foto E (no hace falta
    /// probarla antes de pasar a en curso).
    #[must_use]
    pub fn validada(&self) -> bool {
        self.validada
    }

    /// Lleva el cerrojo de sudo del host de escritura (va con contraseña).
    #[must_use]
    pub fn con_cerrojo(&self) -> bool {
        self.escritura.is_some()
    }

    /// El permiso «hasta que acabe la ventana» espera a que sudo acepte la
    /// contraseña ([`fijar_permiso_hasta_fin`]).
    #[must_use]
    pub fn hasta_fin_pendiente(&self) -> bool {
        self.hasta_fin_pendiente
    }

    /// Lo que dice REGISTRO del sudo de la acción: `si` o `si_ventana`.
    #[must_use]
    pub fn registro(&self) -> SudoRegistro {
        if self.ventana {
            SudoRegistro::SiVentana
        } else {
            SudoRegistro::Si
        }
    }
}

impl std::fmt::Debug for PaseSudo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PaseSudo")
            .field("clave", &self.clave.as_ref().map(|_| "***"))
            .field("ventana", &self.ventana)
            .field("validada", &self.validada)
            .field("hasta_fin_pendiente", &self.hasta_fin_pendiente)
            .field("cerrojo", &self.escritura.is_some())
            .finish()
    }
}

/// El cerrojo de sudo de un host **de escritura**, fuera de la vía libre
/// abierta ([`comprobar_fuera_de_via`]): quien lo recibe lo conserva hasta que
/// acaba la orden que usa la contraseña.
pub struct GuardaSudo {
    _escritura: OwnedRwLockWriteGuard<()>,
}

impl std::fmt::Debug for GuardaSudo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GuardaSudo")
    }
}

/// El cerrojo de sudo de un host **de lectura**: lo tiene una ejecución libre
/// mientras corre ([`turno_libre`]).
pub struct TurnoLibre {
    _lectura: OwnedRwLockReadGuard<()>,
}

impl std::fmt::Debug for TurnoLibre {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("TurnoLibre")
    }
}

/// Lo que enseña un aviso del arranque y, por tanto, lo que vio la persona si
/// aprueba con él a la vista: la foto rápida (A y B) y los procesos vivos de la
/// vía libre que había entonces. Viaja con la petición y, al aprobar, se compara
/// contra ella en vez de contra la base; si no cambió nada más, pasa a ser la
/// base (por la vía abierta).
#[derive(Debug, Clone)]
pub struct ArranqueVisto {
    pub foto: Arc<Foto>,
    pub procesos: ProcesosVistos,
}

/// El arranque del host cambió desde la base (la foto de antes, o la que vio la
/// persona al aprobar con el aviso), o hay procesos vivos de la vía libre que
/// la persona no ha visto (decisión de Hector del 19 dic 2026): la contraseña
/// no se manda, la petición vuelve a pendiente con `aviso` y el permiso del
/// host, a «pide permiso». `visto` es lo que enseña ese aviso (la foto rápida
/// que se acaba de tomar y sus procesos).
#[derive(Debug, Clone)]
pub struct ArranqueCambiado {
    pub aviso: AvisoArranque,
    pub visto: ArranqueVisto,
}

/// Por qué [`preparar_sudo`] no da un [`PaseSudo`].
#[derive(Debug, Clone)]
pub enum SinPase {
    /// El arranque cambió: la petición vuelve a pendiente con el aviso.
    Arranque(ArranqueCambiado),
    /// Otro fallo (la vía libre acabó, el host no responde…), para el agente.
    Error(ErrorPuerta),
}

/// Lo que pide una acción con sudo a [`preparar_sudo`].
#[derive(Debug, Clone)]
pub struct PeticionSudo {
    /// Si hace falta contraseña (lo dijo `sudo_n` al prepararla). Sin ella
    /// (NOPASSWD, root o un snippet) no se compara el arranque.
    pub necesidad: NecesidadSudo,
    /// La contraseña que dio la persona al aprobar, si la dio.
    pub clave_nueva: Option<Secreto>,
    /// Lo que vio la persona en el aviso del arranque (la foto rápida y los
    /// procesos), si aprobó con él a la vista: se compara contra ello en vez
    /// de contra la base.
    pub visto: Option<ArranqueVisto>,
    /// La persona aprobó «hasta que acabe la ventana».
    pub hasta_fin: bool,
    /// Lo más que se espera al cerrojo de sudo del host (lo tienen las
    /// ejecuciones libres que corren en él) antes de dar `Ocupado`.
    pub espera: Duration,
}

/// Antes de mandar una contraseña de sudo: ¿sigue el arranque (A y B) como la
/// referencia y no hay procesos vivos de la vía libre que la persona no haya
/// visto (decisión de Hector del 19 dic 2026)? Si no, el aviso lleva los
/// cambios de A y B, como hasta ahora, y los procesos nuevos.
fn arranque_sin_cambios(
    referencia: Option<&Foto>,
    vistos: &ProcesosVistos,
    rapida: &Foto,
    procesos: Option<&Procesos>,
) -> Result<(), AvisoArranque> {
    let nuevos = foto::procesos_nuevos(vistos, procesos);
    match arranque_igual(referencia, rapida) {
        Ok(()) if !nuevos.hay() => Ok(()),
        Ok(()) => Err(foto::con_procesos(AvisoArranque::default(), &nuevos)),
        Err(aviso) => Err(foto::con_procesos(aviso, &nuevos)),
    }
}

/// Lo que se pide a la foto rápida antes de una contraseña: A y B, C (lo
/// programado: revisión de cierre, R5) y, si se sabe desde cuándo cuentan, los
/// procesos (F). Sin inicio, sin F: los procesos quedan «sin comprobar» (un
/// cambio hasta que la persona lo vea).
fn grupos_antes_de_la_clave(procesos_desde: Option<i64>) -> Grupos {
    if procesos_desde.is_some() {
        Grupos::ANTES_DE_LA_CLAVE.con_procesos()
    } else {
        Grupos::ANTES_DE_LA_CLAVE
    }
}

/// ¿Siguen el arranque (A y B) y lo programado (C, desde la revisión de cierre,
/// R5) como la referencia? Sin referencia, o con algún grupo que no se pudo
/// mirar en alguna de las dos, no se da por igual: el aviso dice por qué
/// (informe §7.6).
fn arranque_igual(referencia: Option<&Foto>, rapida: &Foto) -> Result<(), AvisoArranque> {
    let Some(referencia) = referencia else {
        return Err(foto::aviso_de_arranque(None));
    };
    let grupos = Grupos::ANTES_DE_LA_CLAVE;
    let comparacion = foto::comparar(&referencia.solo(grupos), &rapida.solo(grupos), grupos);
    if comparacion.cambios.is_empty() && comparacion.grupos_sin_comprobar.is_empty() {
        Ok(())
    } else {
        Err(foto::aviso_de_arranque(Some(&comparacion)))
    }
}

/// ¿Dice la foto E que sudo rechazó la contraseña (`G E no_disponible
/// rechazada`, con salida 0)?
fn e_rechazada(foto: &Foto) -> bool {
    matches!(
        foto.grupos.get(&Grupo::E),
        Some(EstadoGrupo::NoDisponible(motivo)) if motivo == "rechazada"
    )
}

/// El error de una contraseña de sudo rechazada en la foto E (como el de la
/// salida 80 de las subórdenes con sudo, con su causa para la vía libre).
fn error_clave_rechazada() -> ErrorPuerta {
    ErrorPuerta::nuevo(
        CodigoError::FalloRemoto,
        "sudo rechazó la contraseña que dio la persona. No se ejecutó nada y MAGI no reintenta: \
         avisa a la persona.",
    )
    .con_causa(CausaError::ClaveRechazada)
}

// ------------------------------------------------------------- preparación

/// Los grupos que equivalen a root en un host (informe §7.4), por su nombre
/// exacto en `id -Gn`.
pub const GRUPOS_ROOT: [&str; 5] = ["docker", "lxd", "incus", "libvirt", "disk"];

/// Lo que dice `sudo -n true` al preparar (línea `sudo` de `preparar_libre`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SudoPreparado {
    /// Vale sin contraseña (NOPASSWD o una credencial vigente).
    SinClave,
    /// Pide contraseña.
    ConClave,
    /// sudo no deja a ese usuario.
    NoPermitido,
    /// No hay sudo.
    SinSudo,
    /// No respondió en su plazo: **no se sabe** si pide contraseña.
    Plazo,
    /// Ya es root.
    Root,
    /// Falló con algo que el script no entiende: **no se sabe** si pide
    /// contraseña (hallazgo 9; ante la duda, hacia el rojo).
    Desconocido,
    /// NOPASSWD que necesita una terminal (`requiretty`): sin contraseña para
    /// quien se la dé (`script`, `ssh -t`).
    NecesitaTty,
    /// `sudo -n true` pide contraseña (o no deja), pero `sudo -n -l` lista sin
    /// ella: hay alguna regla NOPASSWD acotada a unas órdenes (revisión de
    /// cierre, L1). Puede ser root si esas órdenes escriben como root: va hacia
    /// el rojo con bloqueo y sin él ([`Self::quiza_sin_clave`]), pero no cuenta
    /// como «sudo sin contraseña» para el sudo que pasa por MAGI
    /// (`HostPreparado::sudo_sin_clave`), que sigue pidiéndola.
    Parcial,
}

impl SudoPreparado {
    #[must_use]
    pub const fn como_texto(self) -> &'static str {
        match self {
            SudoPreparado::SinClave => "sin_clave",
            SudoPreparado::ConClave => "con_clave",
            SudoPreparado::NoPermitido => "no_permitido",
            SudoPreparado::SinSudo => "sin_sudo",
            SudoPreparado::Plazo => "plazo",
            SudoPreparado::Root => "root",
            SudoPreparado::Desconocido => "desconocido",
            SudoPreparado::NecesitaTty => "necesita_tty",
            SudoPreparado::Parcial => "parcial",
        }
    }

    #[must_use]
    pub fn de_texto(texto: &str) -> Option<SudoPreparado> {
        Some(match texto {
            "sin_clave" => SudoPreparado::SinClave,
            "con_clave" => SudoPreparado::ConClave,
            "no_permitido" => SudoPreparado::NoPermitido,
            "sin_sudo" => SudoPreparado::SinSudo,
            "plazo" => SudoPreparado::Plazo,
            "root" => SudoPreparado::Root,
            "desconocido" => SudoPreparado::Desconocido,
            "necesita_tty" => SudoPreparado::NecesitaTty,
            "parcial" => SudoPreparado::Parcial,
            _ => return None,
        })
    }

    /// ¿Puede que sudo no pida contraseña? Sí con `sin_clave` y con
    /// `necesita_tty` (NOPASSWD), con `parcial` (NOPASSWD para algunas
    /// órdenes), y con `plazo` y `desconocido` (no se sabe: ante la duda, lo
    /// peor).
    #[must_use]
    pub const fn quiza_sin_clave(self) -> bool {
        matches!(
            self,
            SudoPreparado::SinClave
                | SudoPreparado::Plazo
                | SudoPreparado::Desconocido
                | SudoPreparado::NecesitaTty
                | SudoPreparado::Parcial
        )
    }
}

/// De dónde saca el host los procesos para la foto (línea `procesos`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FuenteProcesos {
    Proc,
    Ps,
    No,
}

impl FuenteProcesos {
    #[must_use]
    pub const fn como_texto(self) -> &'static str {
        match self {
            FuenteProcesos::Proc => "proc",
            FuenteProcesos::Ps => "ps",
            FuenteProcesos::No => "no",
        }
    }

    #[must_use]
    pub fn de_texto(texto: &str) -> Option<FuenteProcesos> {
        Some(match texto {
            "proc" => FuenteProcesos::Proc,
            "ps" => FuenteProcesos::Ps,
            "no" => FuenteProcesos::No,
            _ => return None,
        })
    }
}

/// Lo que dice `agentes.sh preparar_libre` de un host (diseño del Sprint 2,
/// §3.2), ya leído y validado (lo lee `puerta_exec::preparar_libre`, pista T3).
/// No cambia nada en el host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preparacion {
    /// La época del host (cabecera `MAGI-LIBRE`).
    pub epoca_host: i64,
    /// `id -u` es 0.
    pub root: bool,
    /// Los de [`GRUPOS_ROOT`] que tiene, en el orden en que los da el host.
    pub grupos_root: Vec<String>,
    pub bloqueo: Bloqueo,
    pub sudo: SudoPreparado,
    pub calculadora: Calculadora,
    pub procesos: FuenteProcesos,
    /// Las carpetas de `RUTA_SISTEMA` que el usuario puede escribir (revisión
    /// de cierre, R4): un `sudo` o un `sh` dejados ahí recibirían la
    /// contraseña. Con alguna, el host sale en rojo
    /// ([`clasificar_preparacion`]).
    pub escribibles: Vec<String>,
    /// ptrace del host (Fase 18c): abierto es amarillo y retiene tras una vía
    /// con actividad.
    pub ptrace: Ptrace,
}

/// El texto de un bloqueo en las filas de PREPARADO.
const fn texto_bloqueo(bloqueo: Bloqueo) -> &'static str {
    match bloqueo {
        Bloqueo::Setpriv => "setpriv",
        Bloqueo::Python3 => "python3",
        Bloqueo::No => "no",
    }
}

/// «docker», «docker y lxd», «docker, lxd y disk».
fn lista_y(nombres: &[String]) -> String {
    match nombres {
        [] => String::new(),
        [uno] => uno.clone(),
        [primeros @ .., ultimo] => format!("{} y {ultimo}", primeros.join(", ")),
    }
}

/// Lo más que se enseña de una carpeta escribible en la fila (la valida y la
/// acota también quien lee la preparación).
const MAX_CARPETA_FILA: usize = 256;

/// El texto rojo de las carpetas de `RUTA_SISTEMA` que el usuario puede
/// escribir (revisión de cierre, R4), si hay alguna: la primera y, si hay más,
/// «y N más». `None` sin ninguna.
fn texto_escribibles(escribibles: &[String]) -> Option<String> {
    let primera = escribibles.first()?;
    let primera = crate::app::agentes::limpiar(&recortar_bytes(primera, MAX_CARPETA_FILA));
    Some(match escribibles.len() - 1 {
        0 => format!(
            "{primera} la puede escribir tu usuario: un sudo o un sh dejados ahí recibirían la \
             contraseña"
        ),
        mas => format!(
            "{primera} y {mas} más las puede escribir tu usuario: un sudo o un sh dejados ahí \
             recibirían la contraseña"
        ),
    })
}

/// La clase de un host al preparar la vía libre y lo que dice su fila (informe
/// §7.4, con la decisión de Hector del 19 dic de 2026). En este orden:
///
/// 1. ✕ con verificaciones previas: queda *con aprobación*, sin casilla (aunque
///    no responda: no hace falta prepararlo);
/// 2. · sin respuesta (o un fallo al preparar, que va en `error`): se prepara en
///    su primera acción;
/// 3. rojo si entra como root;
/// 4. rojo si tiene un grupo que equivale a root;
/// 5. rojo sin bloqueo y con sudo sin contraseña (NOPASSWD, también el que
///    necesita una terminal) o sin saber si la pide (no respondió a tiempo, o
///    respondió algo que no se entiende: ante la duda, hacia el rojo);
/// 6. **rojo también con bloqueo y sudo que puede ir sin contraseña** (lo
///    mismo que en 5): sin marcar y suspendido hasta que alguien lo acepte con
///    el aviso a la vista. Con NOPASSWD, una orden libre llega a root pese al
///    bloqueo (`systemd-run --user … sudo -n`, un `tmux` o un `screen` ya
///    arrancados: sus procesos no heredan *no new privileges*). Sustituye al
///    amarillo marcado de la decisión del 18 dic. Desde la revisión de cierre
///    (L1), también con `parcial`: NOPASSWD para algunas órdenes (`sudo -n -l`
///    las lista sin contraseña), con y sin bloqueo;
/// 7. rojo si el usuario puede escribir alguna carpeta de `RUTA_SISTEMA`
///    (revisión de cierre, R4): un `sudo` o un `sh` que deje ahí una orden
///    libre recibirían la contraseña;
/// 8. amarillo sin bloqueo (sudo pide contraseña, no deja o no hay);
/// 9. ✓ el resto: con bloqueo y sin sudo sin contraseña.
///
/// Sin `sha256sum` ni `shasum`, la fila lo añade (la foto compara solo tamaño y
/// fecha). Pura: la usan la preparación y las pruebas de la interfaz (T4).
#[must_use]
pub fn clasificar_preparacion(
    host_id: i64,
    host: &str,
    verificaciones: bool,
    resultado: &Result<Preparacion, String>,
) -> HostPreparado {
    let mut fila = HostPreparado {
        host_id,
        host: host.to_string(),
        clase: ClasePreparado::SinRespuesta,
        texto: String::new(),
        alcanzable: false,
        root: false,
        bloqueo: None,
        sudo_sin_clave: false,
        grupos_root: Vec::new(),
        verificaciones,
        foto_posible: false,
        error: None,
        ptrace: Ptrace::Cerrado,
    };
    let preparacion = match resultado {
        Ok(preparacion) => {
            fila.alcanzable = true;
            fila.root = preparacion.root || preparacion.sudo == SudoPreparado::Root;
            fila.bloqueo = Some(preparacion.bloqueo);
            fila.sudo_sin_clave = matches!(
                preparacion.sudo,
                SudoPreparado::SinClave | SudoPreparado::Root | SudoPreparado::NecesitaTty
            );
            fila.grupos_root.clone_from(&preparacion.grupos_root);
            fila.foto_posible = preparacion.calculadora != Calculadora::No;
            fila.ptrace = preparacion.ptrace;
            Some(preparacion)
        }
        Err(motivo) => {
            fila.error = Some(motivo.clone());
            None
        }
    };
    if verificaciones {
        fila.clase = ClasePreparado::Verificaciones;
        fila.texto = "verificaciones previas: queda con aprobación".to_string();
        return fila;
    }
    let Some(preparacion) = preparacion else {
        fila.clase = ClasePreparado::SinRespuesta;
        fila.texto = "no responde: se prepara en su primera acción".to_string();
        return fila;
    };
    let bloqueo = preparacion.bloqueo;
    let bloqueado = bloqueo != Bloqueo::No;
    let sudo = preparacion.sudo;
    let (clase, texto) = if fila.root {
        (
            ClasePreparado::Rojo,
            "entras como root: aquí la vía libre es root".to_string(),
        )
    } else if !preparacion.grupos_root.is_empty() {
        let grupos = &preparacion.grupos_root;
        let nombre = if grupos.len() == 1 { "grupo" } else { "grupos" };
        (
            ClasePreparado::Rojo,
            format!("{nombre} {}: con vía libre puede ser root", lista_y(grupos)),
        )
    } else if !bloqueado && sudo.quiza_sin_clave() {
        let texto = match sudo {
            SudoPreparado::Plazo => {
                "sudo no respondió a tiempo y no se puede bloquear: aquí la vía libre puede ser root"
            }
            SudoPreparado::Desconocido => {
                "sudo respondió algo que MAGI no entiende y no se puede bloquear: aquí la vía libre \
                 puede ser root"
            }
            SudoPreparado::NecesitaTty => {
                "sudo sin contraseña con una terminal (requiretty) y no se puede bloquear: aquí la \
                 vía libre es root"
            }
            SudoPreparado::Parcial => {
                "sudo sin contraseña para algunas órdenes (sudo -l): aquí la vía libre puede ser \
                 root"
            }
            _ => "sudo sin contraseña y no se puede bloquear: aquí la vía libre es root",
        };
        (ClasePreparado::Rojo, texto.to_string())
    } else if bloqueado && sudo.quiza_sin_clave() {
        let bloqueo = texto_bloqueo(bloqueo);
        let texto = match sudo {
            SudoPreparado::NecesitaTty => format!(
                "sudo bloqueado ({bloqueo}) · sudo sin contraseña con una terminal (requiretty): \
                 con sudo sin contraseña, la vía libre puede ser root"
            ),
            SudoPreparado::Parcial => format!(
                "sudo bloqueado ({bloqueo}), pero con sudo sin contraseña para algunas órdenes, la \
                 vía libre puede ser root"
            ),
            SudoPreparado::Plazo => format!(
                "sudo bloqueado ({bloqueo}) · sudo no respondió a tiempo (puede que no pida \
                 contraseña): con sudo sin contraseña, la vía libre puede ser root"
            ),
            SudoPreparado::Desconocido => format!(
                "sudo bloqueado ({bloqueo}) · sudo respondió algo que MAGI no entiende (puede que \
                 no pida contraseña): con sudo sin contraseña, la vía libre puede ser root"
            ),
            _ => format!(
                "sudo bloqueado ({bloqueo}), pero con sudo sin contraseña, la vía libre puede ser \
                 root"
            ),
        };
        (ClasePreparado::Rojo, texto)
    } else if let Some(texto) = texto_escribibles(&preparacion.escribibles) {
        (ClasePreparado::Rojo, texto)
    } else if !bloqueado {
        let texto = match sudo {
            SudoPreparado::NoPermitido => "sin bloqueo de sudo, pero sudo no deja a este usuario",
            SudoPreparado::SinSudo => "sin bloqueo de sudo, pero el host no tiene sudo",
            _ => "sin bloqueo de sudo, pero sudo pide contraseña y el agente no la tiene",
        };
        (ClasePreparado::Amarillo, texto.to_string())
    } else {
        let sudo_texto = match sudo {
            SudoPreparado::NoPermitido => "sudo no deja a este usuario",
            SudoPreparado::SinSudo => "el host no tiene sudo",
            _ => "sudo pide contraseña",
        };
        (
            ClasePreparado::Verde,
            format!("sudo bloqueado ({}) · {sudo_texto}", texto_bloqueo(bloqueo)),
        )
    };
    let mut clase = clase;
    let mut texto = texto;
    if preparacion.ptrace.es_abierto() {
        if clase == ClasePreparado::Verde {
            clase = ClasePreparado::Amarillo;
        }
        texto.push_str(" · ");
        texto.push_str(LINEA_PTRACE_PREPARADO);
    }
    fila.clase = clase;
    fila.texto = texto;
    if !fila.foto_posible {
        fila.texto
            .push_str(" · sin sha256sum ni shasum: la foto compara solo tamaño y fecha");
    }
    fila
}

/// Prepara un host para la vía libre, compartiendo la preparación en vuelo del
/// mismo host. La preparación corre en su propia tarea (una petición cancelada
/// no la aborta), con el semáforo de [`PREPARAR_A_LA_VEZ`] y los 10 s de
/// `puerta_exec::preparar_libre` para todo; guarda el resultado en
/// `preparados` (solo lo que respondió) y lo devuelve.
async fn preparar_compartido(
    estado: &Estado,
    host: &Host,
    hosts: &HashMap<i64, Host>,
    solicitante: Option<u32>,
) -> Preparado {
    let mut receptor = {
        let mut estado_bloqueado = estado.lock().await;
        let libres = &mut estado_bloqueado.libres_agentes;
        if let Some(receptor) = libres.preparando.get(&host.id) {
            receptor.clone()
        } else {
            let (emisor, receptor) = watch::channel(None);
            libres.preparando.insert(host.id, receptor.clone());
            let semaforo = Arc::clone(&libres.semaforo_preparar);
            let destino = DestinoLibre {
                host: host.clone(),
                hosts: hosts.clone(),
                solicitante,
            };
            let estado_tarea = Arc::clone(estado);
            let propio = receptor.clone();
            tokio::spawn(async move {
                let (resultado, shell_no_soportado) = match semaforo.acquire_owned().await {
                    Ok(_permiso) => {
                        match puerta_exec::preparar_libre(&estado_tarea, &destino).await {
                            Ok(preparacion) => (Ok(preparacion), None),
                            Err(error) => {
                                let shell = error.causa == Some(CausaError::ShellNoSoportado);
                                (Err(error.mensaje.clone()), shell.then_some(error.mensaje))
                            }
                        }
                    }
                    Err(_) => (Err("MAGI no pudo preparar la vía libre.".to_string()), None),
                };
                let mut fila = clasificar_preparacion(
                    destino.host.id,
                    &destino.host.nombre,
                    false,
                    &resultado,
                );
                if let Some(mensaje) = shell_no_soportado {
                    fila.clase = ClasePreparado::SinRespuesta;
                    fila.alcanzable = false;
                    fila.error = Some(SHELL_NO_SOPORTADO.to_string());
                    fila.texto = format!("sin respuesta: {mensaje}");
                }
                let preparado = Preparado {
                    preparacion: resultado,
                    fila,
                    instante: Instant::now(),
                    conexion: destino.host.clone(),
                };
                let mut estado_bloqueado = estado_tarea.lock().await;
                let libres = &mut estado_bloqueado.libres_agentes;
                if libres
                    .preparando
                    .get(&destino.host.id)
                    .is_some_and(|guardado| guardado.same_channel(&propio))
                {
                    libres.preparando.remove(&destino.host.id);
                }
                if preparado.preparacion.is_ok() {
                    libres.preparados.insert(destino.host.id, preparado.clone());
                } else {
                    libres.preparados.remove(&destino.host.id);
                }
                let _ = emisor.send(Some(preparado));
            });
            receptor
        }
    };
    let esperado = tokio::time::timeout(ESPERA_PREPARACION, receptor.wait_for(Option::is_some))
        .await
        .map(|recibido| recibido.map(|valor| valor.clone()));
    match esperado {
        Ok(Ok(valor)) => {
            valor.unwrap_or_else(|| Preparado::fallido(host, "MAGI no pudo preparar la vía libre."))
        }
        Ok(Err(_)) => {
            // La tarea murió sin contestar: que la siguiente prepare de nuevo.
            let mut estado_bloqueado = estado.lock().await;
            let libres = &mut estado_bloqueado.libres_agentes;
            if libres
                .preparando
                .get(&host.id)
                .is_some_and(|guardado| guardado.same_channel(&receptor))
            {
                libres.preparando.remove(&host.id);
            }
            Preparado::fallido(host, "MAGI no pudo preparar la vía libre.")
        }
        Err(_) => Preparado::fallido(
            host,
            "El host no respondió a tiempo al preparar la vía libre.",
        ),
    }
}

// ---------------------------------------------- lo que usan las peticiones

/// Espera a una conciliación nueva (pide una relectura y espera a que se
/// aplique, con [`PLAZO_CONCILIAR`]).
async fn esperar_conciliacion(estado: &Estado) {
    let mut receptor = estado.lock().await.libres_agentes.conciliado.subscribe();
    receptor.borrow_and_update();
    pedir_relectura(estado);
    let _ = tokio::time::timeout(PLAZO_CONCILIAR, receptor.changed()).await;
}

/// Asegura que el host está preparado para una acción que cambia algo por la
/// vía libre del modo `modo_id`: si no se preparó, lo prepara (con lo preparado
/// fresco si lo hay o compartiendo la preparación en vuelo del host, en una
/// tarea propia que una petición cancelada no aborta). Un rojo queda suspendido
/// (la acción va *con aprobación*); sin respuesta, error al agente
/// (`host_inalcanzable`, «no se pudo preparar la vía libre»): **nunca se corre
/// una orden libre sin conocer su bloqueo**. Una vía que se está cerrando, o
/// que aún no está en memoria tras una relectura, cuenta como suspendida.
pub(super) async fn asegurar_host(
    estado: &Estado,
    modo_id: i64,
    destino: &DestinoLibre,
) -> Result<Acceso, ErrorPuerta> {
    let mut releido = false;
    loop {
        let situacion = {
            let mut estado_bloqueado = estado.lock().await;
            estado_bloqueado
                .libres_agentes
                .situacion(modo_id, &destino.host, Instant::now())
        };
        match situacion {
            Situacion::Abierta(bloqueo) => return Ok(Acceso::Abierta { bloqueo }),
            Situacion::Suspendida(motivo) => return Ok(Acceso::Suspendida { motivo }),
            Situacion::Preparar => break,
            Situacion::SinVia if !releido => {
                releido = true;
                esperar_conciliacion(estado).await;
            }
            Situacion::SinVia => {
                return Ok(Acceso::Suspendida {
                    motivo: MOTIVO_SIN_VIA.to_string(),
                })
            }
        }
    }
    let preparado =
        preparar_compartido(estado, &destino.host, &destino.hosts, destino.solicitante).await;
    let mut estado_bloqueado = estado.lock().await;
    estado_bloqueado
        .libres_agentes
        .aplicar_preparacion(modo_id, destino.host.id, &preparado)
}

/// La foto de antes (A a D) del host si aún no se intentó, con su fichero de
/// estado (600) y su fila `agente_libre_foto` (tras la barrera). Quien llama
/// tiene el cerrojo de fotos del host. Si la foto no se puede tomar, queda
/// «fallida» y la acción corre igual (el resumen dirá «sin foto de antes»).
async fn asegurar_foto_antes(
    estado: &Estado,
    libre: RefLibre,
    destino: &DestinoLibre,
) -> Result<(), ErrorPuerta> {
    let falta = {
        let mut estado_bloqueado = estado.lock().await;
        let host = estado_bloqueado.libres_agentes.host_para_actuar(libre)?;
        matches!(host.foto_antes, FotoAntes::NoTomada)
    };
    if !falta {
        return Ok(());
    }
    let resultado = puerta_exec::tomar_foto(estado, destino, Grupos::ANTES, None).await;
    let volcado = {
        let mut estado_bloqueado = estado.lock().await;
        let dir = dir_ficheros(&estado_bloqueado.rutas);
        let bd = estado_bloqueado.bd.clone();
        let libres = &mut estado_bloqueado.libres_agentes;
        let host = libres.host_para_actuar(libre)?;
        let (detalle, resultado_registro) = match resultado {
            Ok((foto, _)) => {
                let detalle = foto::detalle_registro_foto(&foto);
                host.fijar_procesos_desde(Some(foto.epoca_host));
                let foto = Arc::new(foto);
                // Con una retención heredada, la base sigue siendo la de antes
                // de la vía anterior (revisión de cierre, L2): la foto de antes
                // de esta solo sirve para su resumen.
                if !host.heredada {
                    host.base_arranque = Some(Arc::clone(&foto));
                }
                host.foto_antes = FotoAntes::Tomada(foto);
                (detalle, ResultadoRegistro::Ok)
            }
            Err(error) => {
                // Sin foto, los procesos cuentan desde la preparación.
                let epoca = host
                    .preparacion
                    .as_ref()
                    .map(|preparacion| preparacion.epoca_host);
                host.fijar_procesos_desde(epoca);
                host.foto_antes = FotoAntes::Fallida;
                (
                    format!(
                        "no se pudo tomar la foto de antes · {}",
                        recortar_bytes(&error.mensaje, 512)
                    ),
                    ResultadoRegistro::Error,
                )
            }
        };
        let _ = bd.send(OrdenBd::Anotar {
            tipo: crate::registro::AGENTE_LIBRE_FOTO.to_string(),
            host_id: Some(libre.host_id),
            identidad_id: None,
            detalle,
            resultado: resultado_registro,
        });
        let volcado = libres.volcado(libre, &dir, Instant::now());
        libres.marcar();
        (volcado, Arc::clone(&libres.escritos))
    };
    if let (Some(volcado), escritos) = volcado {
        let _ = tokio::task::spawn_blocking(move || escribir_volcado(&escritos, &volcado)).await;
    }
    super::confirmar_escritura(estado).await;
    Ok(())
}

/// Antes de la primera acción que puede cambiar algo en el host: comprueba que
/// la vía libre sigue viva (abierta y preparada; no cerrándose, ni cortada) y
/// toma la foto de antes (A a D) si aún no se intentó, con su fila
/// `agente_libre_foto` y el fichero de estado. Si la foto no se puede tomar, la
/// acción corre igual (el resumen dirá «sin foto de antes»).
pub(super) async fn antes_de_actuar(
    estado: &Estado,
    libre: RefLibre,
    destino: &DestinoLibre,
) -> Result<(), ErrorPuerta> {
    let cerrojo = {
        let mut estado_bloqueado = estado.lock().await;
        let host = estado_bloqueado.libres_agentes.host_para_actuar(libre)?;
        Arc::clone(&host.cerrojo_foto)
    };
    let _turno = cerrojo.lock().await;
    asegurar_foto_antes(estado, libre, destino).await
}

/// Prepara una acción con sudo por la vía libre (diseño §1.8), en este orden:
/// con contraseña, el cerrojo de sudo del host de escritura (con `espera`: si
/// algo libre corre en el host más que eso, `Ocupado` y no sale nada); la foto
/// de antes si falta; si hace falta contraseña, la foto rápida del arranque (A y
/// B, lo programado, C, y los procesos vivos que empezaron durante la vía
/// libre) comparada con la base y los procesos ya aceptados (o con lo que vio
/// la persona, `visto`): si cambió, hay procesos que no se vieron, o no hay
/// base, [`SinPase::Arranque`] (se suelta la contraseña guardada y el permiso
/// vuelve a «pide permiso»); si no, esa foto y sus procesos pasan a ser la base
/// (y, si salió limpia o la vio la persona, la retención heredada de una vía
/// anterior se quita); la foto E si falta (con la contraseña, o sin ella con
/// NOPASSWD; si falla, la acción corre igual; si sudo rechaza la contraseña, no
/// se manda otra vez y, si era la guardada, se olvida); con `hasta_fin`, guarda
/// el permiso (y la contraseña) solo si sudo ya la aceptó o no hace falta; si
/// no, el pase lo dice ([`PaseSudo::hasta_fin_pendiente`]) y lo guarda
/// [`fijar_permiso_hasta_fin`] tras probarla (revisión de cierre, P-1). Sin
/// contraseña no compara nada. El pase conserva el cerrojo hasta que acabe la
/// orden.
#[allow(clippy::result_large_err)]
pub(super) async fn preparar_sudo(
    estado: &Estado,
    libre: RefLibre,
    destino: &DestinoLibre,
    peticion: PeticionSudo,
) -> Result<PaseSudo, SinPase> {
    if let Some(marca) = super::marcas_sudo::bloqueo(estado, libre.host_id).await {
        let estado_bloqueado = estado.lock().await;
        super::marcas_sudo::anotar_respetada(
            &estado_bloqueado,
            libre.host_id,
            &marca.host_nombre,
            &marca,
        );
        return Err(SinPase::Error(ErrorPuerta::nuevo(
            CodigoError::SinPermiso,
            super::marcas_sudo::texto_bloqueo(&marca),
        )));
    }
    let PeticionSudo {
        necesidad,
        clave_nueva,
        visto,
        hasta_fin,
        espera,
    } = peticion;
    let con_clave = necesidad == NecesidadSudo::ConClave;
    let (cerrojo_sudo, cerrojo_foto, marca) = {
        let mut estado_bloqueado = estado.lock().await;
        let marca = marca_de_procesos_de_pruebas(&estado_bloqueado.rutas);
        let libres = &mut estado_bloqueado.libres_agentes;
        let cerrojo_foto = Arc::clone(
            &libres
                .host_para_actuar(libre)
                .map_err(SinPase::Error)?
                .cerrojo_foto,
        );
        (libres.cerrojo_sudo(libre.host_id), cerrojo_foto, marca)
    };
    // Con contraseña, el cerrojo de sudo antes de nada (antes que el de fotos:
    // las ejecuciones libres lo toman en ese orden). Lo que corre por la vía
    // libre termina antes, y nada libre empieza hasta que acabe la orden.
    let escritura = if con_clave {
        let Ok(guarda) = tokio::time::timeout(espera, cerrojo_sudo.write_owned()).await else {
            return Err(SinPase::Error(ErrorPuerta::nuevo(
                CodigoError::Ocupado,
                mensaje_espera_libre(&destino.host.nombre),
            )));
        };
        Some(guarda)
    } else {
        None
    };
    let _turno = cerrojo_foto.lock().await;
    asegurar_foto_antes(estado, libre, destino)
        .await
        .map_err(SinPase::Error)?;
    // Sin contraseña (NOPASSWD, root o un snippet) no hay nada que cazar. Con
    // ella, la guardada se lee ya con el cerrojo: si otra orden la vio
    // rechazar, ya no está (hallazgo 22).
    let clave = if con_clave {
        let (base, aceptados, desde, guardada) = {
            let mut estado_bloqueado = estado.lock().await;
            let host = estado_bloqueado
                .libres_agentes
                .host_para_actuar(libre)
                .map_err(SinPase::Error)?;
            (
                host.base_arranque.clone(),
                host.procesos_aceptados.clone(),
                host.procesos_desde,
                host.clave(),
            )
        };
        let Some(clave) = clave_nueva.clone().or(guardada) else {
            return Err(SinPase::Error(ErrorPuerta::nuevo(
                CodigoError::NecesitaSudo,
                "sudo pide una contraseña y la persona no la dio: no se ejecutó nada. Vuelve a \
                 pedirlo para que la persona lo apruebe con la contraseña.",
            )));
        };
        // La foto rápida: A y B y los procesos vivos que empezaron durante la
        // vía libre (desde su primera acción; decisión de Hector del 19 dic).
        let tomada =
            puerta_exec::tomar_foto(estado, destino, grupos_antes_de_la_clave(desde), desde).await;
        let (rapida, procesos) = match tomada {
            Ok((rapida, procesos)) => (
                rapida,
                filtrar_procesos_de_pruebas(marca.as_deref(), desde, procesos),
            ),
            Err(error) => {
                // Sin comprobar el arranque, la contraseña no sale.
                let mut estado_bloqueado = estado.lock().await;
                estado_bloqueado.libres_agentes.olvidar_clave(libre.host_id);
                return Err(SinPase::Error(ErrorPuerta::nuevo(
                    error.codigo,
                    format!(
                        "MAGI no pudo comprobar el arranque del host antes de mandar la contraseña \
                         de sudo, así que no se mandó ni se ejecutó nada. {}",
                        error.mensaje
                    ),
                )));
            }
        };
        let (referencia, vistos) = match &visto {
            Some(visto) => (Some(Arc::clone(&visto.foto)), visto.procesos.clone()),
            None => (base, aceptados),
        };
        let igual =
            arranque_sin_cambios(referencia.as_deref(), &vistos, &rapida, procesos.as_ref());
        let mut estado_bloqueado = estado.lock().await;
        let mut soltada: Option<(String, u32, bool)> = None;
        {
            let libres = &mut estado_bloqueado.libres_agentes;
            match igual {
                Ok(()) => {
                    // Con la base heredada de una vía anterior que no acabó limpia
                    // (L2), una foto rápida limpia o el aviso visto por la persona
                    // la dejan atrás, como fuera de la vía.
                    let limpia = visto.is_some() || !foto::quiza_procesos_vivos(procesos.as_ref());
                    let mut heredada = false;
                    if let Ok(host) = libres.host_para_actuar(libre) {
                        host.base_arranque = Some(Arc::new(rapida));
                        host.procesos_aceptados = ProcesosVistos::de(procesos.as_ref());
                        heredada = host.heredada;
                        if heredada && limpia {
                            host.heredada = false;
                        }
                    }
                    if heredada && limpia {
                        let (motivo, ptrace) = libres
                            .retencion_corta(libre.host_id)
                            .map(|(motivo, _, ptrace)| (motivo, ptrace))
                            .unwrap_or_else(|| ("recuperada".to_string(), false));
                        if libres.quitar_sueltas_limpias(libre.host_id, visto.is_some()) {
                            libres.marcar();
                            soltada = Some((
                                motivo,
                                u32::try_from(procesos.as_ref().map_or(0, |p| p.lista.len()))
                                    .unwrap_or(u32::MAX),
                                ptrace,
                            ));
                        }
                    }
                }
                Err(mut aviso) => {
                    aviso.ptrace_abierto = libres.ptrace_abierto(libre.host_id)
                        || libres.aviso_ptrace_abierto(libre.host_id);
                    if let Ok(host) = libres.host_para_actuar(libre) {
                        host.soltar_clave();
                    }
                    libres.marcar();
                    return Err(SinPase::Arranque(ArranqueCambiado {
                        aviso,
                        visto: ArranqueVisto {
                            foto: Arc::new(rapida),
                            procesos: ProcesosVistos::de(procesos.as_ref()),
                        },
                    }));
                }
            }
        }
        drop(estado_bloqueado);
        if let Some((motivo, procesos_n, ptrace)) = soltada {
            guardar_retenciones(estado, libre.host_id, &destino.host.nombre).await;
            let por = if visto.is_some() {
                "aprobacion"
            } else {
                "foto_limpia"
            };
            anotar_liberacion_simple(
                estado,
                libre.host_id,
                &destino.host.nombre,
                &motivo,
                0,
                procesos_n,
                ptrace,
                false,
                por,
            )
            .await;
        }
        Some(clave)
    } else {
        None
    };
    // La contraseña que se usa es la guardada (y, si sudo la rechaza, se
    // olvida) solo sin una nueva (hallazgo 29).
    let (ya_permitido, pedir_e) = {
        let mut estado_bloqueado = estado.lock().await;
        let libres = &mut estado_bloqueado.libres_agentes;
        let host = libres.host_para_actuar(libre).map_err(SinPase::Error)?;
        let ya_permitido = matches!(host.sudo, PermisoSudo::Permitido { .. });
        let pedir_e = !host.foto_e_intentada;
        host.foto_e_intentada = true;
        (ya_permitido, pedir_e)
    };
    let usa_la_guardada = clave_nueva.is_none() && ya_permitido;
    // La foto E de antes, una vez (con la contraseña: así sudo la prueba).
    let mut validada = false;
    if pedir_e {
        let resultado = puerta_exec::tomar_foto_sudo(estado, destino, clave.as_ref()).await;
        let (volcado, rechazada) = {
            let mut estado_bloqueado = estado.lock().await;
            let dir = dir_ficheros(&estado_bloqueado.rutas);
            let libres = &mut estado_bloqueado.libres_agentes;
            let mut rechazada = None;
            match resultado {
                Ok(foto_e) => {
                    if clave.is_some() && e_rechazada(&foto_e) {
                        rechazada = Some(error_clave_rechazada());
                    } else {
                        validada = clave.is_some()
                            && matches!(foto_e.grupos.get(&Grupo::E), Some(EstadoGrupo::Ok));
                    }
                    // Solo en la vía que sigue abierta: un cierre que ya tomó su
                    // foto de después (o terminó) no la quiere (hallazgo 4).
                    if let Ok(host) = libres.host_para_actuar(libre) {
                        host.foto_e = Some(Arc::new(foto_e));
                    }
                }
                Err(error) if error.causa == Some(CausaError::ClaveRechazada) => {
                    rechazada = Some(error);
                }
                Err(_) => {}
            }
            if rechazada.is_some() && usa_la_guardada {
                libres.olvidar_clave(libre.host_id);
            }
            let volcado = if libres.host_para_actuar(libre).is_ok() {
                libres.volcado(libre, &dir, Instant::now())
            } else {
                None
            };
            libres.marcar();
            (
                volcado.map(|v| (v, Arc::clone(&libres.escritos))),
                rechazada,
            )
        };
        if let Some((volcado, escritos)) = volcado {
            let _ =
                tokio::task::spawn_blocking(move || escribir_volcado(&escritos, &volcado)).await;
        }
        if let Some(error) = rechazada {
            return Err(SinPase::Error(error));
        }
    }
    // El permiso «hasta que acabe la ventana», solo con una contraseña que sudo
    // ya aceptó (la foto E con ella) o sin contraseña (NOPASSWD, root): una sin
    // probar ni se guarda ni sustituye a la guardada (revisión de cierre, P-1).
    // Si falta probarla, lo guarda quien la pruebe ([`fijar_permiso_hasta_fin`]).
    let guardar = hasta_fin && (clave.is_none() || validada);
    if guardar {
        let mut estado_bloqueado = estado.lock().await;
        let libres = &mut estado_bloqueado.libres_agentes;
        let host = libres.host_para_actuar(libre).map_err(SinPase::Error)?;
        host.sudo = PermisoSudo::Permitido {
            clave: clave.clone(),
        };
        host.sudo_ventana = true;
        libres.marcar();
    }
    Ok(PaseSudo {
        clave,
        ventana: guardar || usa_la_guardada,
        validada,
        hasta_fin_pendiente: hasta_fin && !guardar,
        escritura,
    })
}

/// El permiso «hasta que acabe la ventana» de un pase que lo esperaba
/// ([`PaseSudo::hasta_fin_pendiente`]), ahora que sudo aceptó su contraseña
/// (`sudo_validar` al aprobar; revisión de cierre, P-1). Con el cerrojo de
/// sudo del host aún en el pase (nada libre corre en medio). `false` si ya no
/// se puede (la vía acabó, se cortó o el host ya no está abierto): la orden
/// sigue como «solo esta orden».
pub(super) async fn fijar_permiso_hasta_fin(
    estado: &Estado,
    libre: RefLibre,
    pase: &mut PaseSudo,
) -> bool {
    if !pase.hasta_fin_pendiente {
        return false;
    }
    let mut estado_bloqueado = estado.lock().await;
    let libres = &mut estado_bloqueado.libres_agentes;
    let Ok(host) = libres.host_para_actuar(libre) else {
        return false;
    };
    host.sudo = PermisoSudo::Permitido {
        clave: pase.clave.clone(),
    };
    host.sudo_ventana = true;
    libres.marcar();
    pase.hasta_fin_pendiente = false;
    pase.validada = true;
    pase.ventana = true;
    true
}

/// El cerrojo de sudo del host **de lectura**, para una ejecución libre que
/// empieza (orden, snippet, escritura o acción por la vía libre sin la
/// contraseña de sudo): quien lo recibe lo conserva hasta que acaba (hallazgo
/// 16). Espera a que acabe lo que usa la contraseña en el host, con
/// [`PLAZO_CERROJO_LIBRE`]; si no, `Ocupado` y no se ejecuta nada.
pub(super) async fn turno_libre(
    estado: &Estado,
    host_id: i64,
    host: &str,
) -> Result<TurnoLibre, ErrorPuerta> {
    let cerrojo = estado.lock().await.libres_agentes.cerrojo_sudo(host_id);
    match tokio::time::timeout(PLAZO_CERROJO_LIBRE, cerrojo.read_owned()).await {
        Ok(lectura) => Ok(TurnoLibre { _lectura: lectura }),
        Err(_) => Err(ErrorPuerta::nuevo(
            CodigoError::Ocupado,
            format!(
                "MAGI está usando la contraseña de sudo de la persona en {host} y nada corre por \
                 la vía libre mientras tanto: no se ejecutó nada. Vuelve a pedirlo cuando termine."
            ),
        )),
    }
}

/// Para una orden de lectura en un host con vía libre (decisión de Hector del
/// 19 dic 2026: `docker info` ejecuta los plugins de `~/.docker/cli-plugins`,
/// que una orden libre puede dejar ahí): el bloqueo con el que debe correr y el
/// turno de lectura del cerrojo de sudo del host, que quien lo recibe conserva
/// hasta que acaba su `exec` (nada lee mientras se usa la contraseña, y la
/// contraseña espera a que acabe lo que lee). «Con vía libre» es cualquier vía
/// que tenga el host preparado con un bloqueo, abierta, suspendida o
/// cerrándose ([`Libres::bloqueo_de_lectura`]).
///
/// - `Ok(None)`: el host no tiene vía libre con bloqueo (sin vía, sin preparar
///   o preparada sin él) y la lectura va como siempre.
/// - `Ok(Some((bloqueo, turno)))`: la lectura corre con ese bloqueo.
/// - `Err`: el cerrojo no llegó a tiempo (`ocupado`, como [`turno_libre`]).
pub(super) async fn lectura_con_bloqueo(
    estado: &Estado,
    host_id: i64,
    host: &str,
) -> Result<Option<(Bloqueo, TurnoLibre)>, ErrorPuerta> {
    if estado
        .lock()
        .await
        .libres_agentes
        .bloqueo_de_lectura(host_id)
        .is_none()
    {
        return Ok(None);
    }
    let turno = turno_libre(estado, host_id, host).await?;
    // Con el turno, otra vez: la vía pudo acabar (o perder el bloqueo)
    // mientras se esperaba.
    let bloqueo = estado
        .lock()
        .await
        .libres_agentes
        .bloqueo_de_lectura(host_id);
    Ok(bloqueo.map(|bloqueo| (bloqueo, turno)))
}

/// Una marca de sudo del propio equipo, antes de resolver el uuid del host
/// (Fase 25).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarcaSudoPropia {
    pub host_id: i64,
    /// `via_libre` o `retenida`.
    pub tipo: String,
    pub motivo: String,
    pub desde: i64,
    pub ptrace: bool,
}

/// Lo que se compara antes de mandar la contraseña de sudo a un host por un
/// camino que no es su vía libre abierta, por cada vía libre del host que hizo
/// algo ([`Libres::retencion`]).
#[derive(Debug, Clone, PartialEq, Eq)]
struct Retenida {
    /// La base del arranque (`None`: sin foto de antes).
    base: Option<Arc<Foto>>,
    /// Desde cuándo cuentan sus procesos (época del host).
    procesos_desde: Option<i64>,
    /// Los procesos que ya vio y aprobó la persona con esa base.
    aceptados: ProcesosVistos,
}

/// La retención de seguridad de un host cuya vía libre acabó sin salir limpia
/// (revisión de cierre, L2 y L3), en [`Libres::sueltas`]: con qué comparar su
/// arranque antes de mandarle la contraseña de sudo después del resumen.
#[derive(Debug, Clone, PartialEq, Eq)]
struct RetenidaSuelta {
    /// La base del arranque de esa vía (`None`: sin foto de antes, o de otra
    /// conexión: la primera contraseña dará aviso).
    base: Option<Arc<Foto>>,
    /// Desde cuándo cuentan sus procesos (época del host).
    procesos_desde: Option<i64>,
    /// Los procesos que la persona ya vio y aprobó con esa base.
    aceptados: ProcesosVistos,
    /// La vía tenía ptrace abierto al prepararse: una foto limpia no la quita.
    ptrace: bool,
    /// Motivo canónico (el que va al fichero y a la ventana).
    motivo: String,
    /// Cuándo empezó la retención (segundos desde la época).
    desde_epoca: i64,
    /// La guardó el «sin comprobar» de la vía de ese modo, sin heredar otra:
    /// si `r` sale limpio, se quita.
    por_r: Option<i64>,
}

impl RetenidaSuelta {
    fn como_retenida(&self) -> Retenida {
        Retenida {
            base: self.base.clone(),
            procesos_desde: self.procesos_desde,
            aceptados: self.aceptados.clone(),
        }
    }
}

/// Desde cuándo cuentan los procesos de varias vías: desde la que empezó
/// antes; si de alguna no se sabe, no se sabe (`None`: los procesos quedan «sin
/// comprobar», un cambio hasta que se vea).
fn desde_el_mas_viejo(desde: impl IntoIterator<Item = Option<i64>>) -> Option<i64> {
    let mut minimo: Option<i64> = None;
    for uno in desde {
        let uno = uno?;
        minimo = Some(minimo.map_or(uno, |minimo| minimo.min(uno)));
    }
    minimo
}

/// ¿Salió limpio el cierre de un host (revisión de cierre, L2)? Con la foto de
/// antes comparada, sin cambios ni grupos sin comprobar en A, B y C, y sin
/// ningún proceso de la vía vivo (ni «y N más», ni sin poder darlos). Lo que
/// no es eso (también «sin comprobar» y «sin foto de antes») deja la
/// contraseña retenida después del resumen.
fn cierre_limpio(comprobado: &Comprobado) -> bool {
    let Ok((Some(comparacion), procesos)) = comprobado else {
        return false;
    };
    let grupos = Grupos::ANTES_DE_LA_CLAVE;
    !foto::quiza_procesos_vivos(procesos.as_ref())
        && comparacion
            .cambios
            .iter()
            .all(|cambio| !grupos.contiene(cambio.grupo))
        && comparacion
            .grupos_sin_comprobar
            .iter()
            .all(|grupo| !grupos.contiene(*grupo))
}

impl Libres {
    /// Con qué comparar el arranque de un host antes de mandarle la contraseña
    /// de sudo por un camino que no es el de su vía abierta: la base (o `None`
    /// si no hay foto de antes), el inicio de los procesos y los procesos ya
    /// vistos de cada vía libre del host con actividad (abierta, suspendida o
    /// sin preparar), de cada cierre suyo con actividad, de cada retención
    /// suelta suya (una vía que acabó sin salir limpia, también «sin
    /// comprobar»: revisión de cierre, L2 y L3) y de lo recuperado de los
    /// ficheros de estado al arrancar que aún no se ha repartido (L7). `None`:
    /// nada que comparar (ninguna vía libre hizo nada en él, o lo que hizo
    /// acabó limpio).
    fn retencion(&self, host_id: i64) -> Option<Vec<Retenida>> {
        let mut retenidas: Vec<Retenida> = self
            .vias
            .values()
            .filter_map(|via| via.hosts.get(&host_id))
            .chain(
                self.cierres
                    .values()
                    .filter_map(|cierre| cierre.via.hosts.get(&host_id)),
            )
            .filter(|host| host.actividad())
            .map(|host| Retenida {
                base: host.base_arranque.clone(),
                procesos_desde: host.procesos_desde,
                aceptados: host.procesos_aceptados.clone(),
            })
            .collect();
        if let Some(sueltas) = self.sueltas.get(&host_id) {
            retenidas.extend(sueltas.iter().map(RetenidaSuelta::como_retenida));
        }
        // Lo recuperado al arrancar retiene desde el arranque, antes de la
        // primera conciliación (y aunque no llegue: si la base no se puede
        // leer, lo recuperado no se reparte nunca).
        retenidas.extend(
            self.recuperados
                .iter()
                .filter(|recuperado| recuperado.host_id == host_id)
                .filter_map(|recuperado| match &recuperado.guardado {
                    Some(guardado) => {
                        let host = HostLibre::de_guardado(guardado, String::new());
                        host.actividad().then(|| Retenida {
                            base: host.base_arranque.clone(),
                            procesos_desde: host.procesos_desde,
                            aceptados: ProcesosVistos::default(),
                        })
                    }
                    None => Some(Retenida {
                        base: None,
                        procesos_desde: None,
                        aceptados: ProcesosVistos::default(),
                    }),
                }),
        );
        (!retenidas.is_empty()).then_some(retenidas)
    }

    /// Guarda la retención de un host cuya vía acabó sin salir limpia. Con
    /// `sustituir` (la vía había heredado las anteriores del host, y su base
    /// ya las incluye), en lugar de ellas. Por encima de
    /// [`MAX_SUELTAS_POR_HOST`], se funden en una sin base (retiene más).
    fn guardar_suelta(&mut self, host_id: i64, suelta: RetenidaSuelta, sustituir: bool) {
        self.avisos_retencion.remove(&host_id);
        let lista = self.sueltas.entry(host_id).or_default();
        if sustituir {
            lista.clear();
        }
        lista.push(suelta);
        if lista.len() > MAX_SUELTAS_POR_HOST {
            let fundida = RetenidaSuelta {
                base: None,
                procesos_desde: desde_el_mas_viejo(lista.iter().map(|una| una.procesos_desde)),
                aceptados: lista
                    .iter()
                    .fold(ProcesosVistos::default(), |mut todos, una| {
                        todos.unir(&una.aceptados);
                        todos
                    }),
                ptrace: lista.iter().any(|una| una.ptrace),
                motivo: lista
                    .first()
                    .map_or_else(|| "recuperada".to_string(), |una| una.motivo.clone()),
                desde_epoca: lista
                    .iter()
                    .map(|una| una.desde_epoca)
                    .min()
                    .unwrap_or_else(crate::modelo::fecha_ahora_epoca),
                por_r: None,
            };
            *lista = vec![fundida];
        }
    }

    /// Lo que hereda una vía nueva de las retenciones sueltas del host (L2):
    /// con una, la suya; con varias, sin base (la primera contraseña dará
    /// aviso), los procesos desde la más vieja y los aceptados de todas.
    fn herencia(&self, host_id: i64) -> Option<RetenidaSuelta> {
        let sueltas = self
            .sueltas
            .get(&host_id)
            .filter(|lista| !lista.is_empty())?;
        if let [una] = sueltas.as_slice() {
            return Some(RetenidaSuelta {
                por_r: None,
                ..una.clone()
            });
        }
        let mut aceptados = ProcesosVistos::default();
        for una in sueltas {
            aceptados.unir(&una.aceptados);
        }
        Some(RetenidaSuelta {
            base: None,
            procesos_desde: desde_el_mas_viejo(sueltas.iter().map(|una| una.procesos_desde)),
            aceptados,
            ptrace: sueltas.iter().any(|una| una.ptrace),
            motivo: sueltas
                .first()
                .map_or_else(|| "recuperada".to_string(), |una| una.motivo.clone()),
            desde_epoca: sueltas
                .iter()
                .map(|una| una.desde_epoca)
                .min()
                .unwrap_or_else(crate::modelo::fecha_ahora_epoca),
            por_r: None,
        })
    }

    /// Una foto rápida del host salió limpia, o la persona aprobó con el aviso
    /// a la vista: sus retenciones sueltas se quitan (L2). `true` si había.
    #[cfg(test)]
    fn quitar_sueltas(&mut self, host_id: i64) -> bool {
        self.sueltas.remove(&host_id).is_some()
    }

    /// Un aviso limpio quita las retenciones sueltas solo si ninguna es por
    /// ptrace (Fase 18c); con `visto` (la persona aprobó con el aviso a la
    /// vista) se quitan todas. `true` si quitó alguna.
    fn quitar_sueltas_limpias(&mut self, host_id: i64, visto: bool) -> bool {
        if let Some(lista) = self.sueltas.get(&host_id) {
            if !visto && lista.iter().any(|una| una.ptrace) {
                return false;
            }
        }
        let quitada = self.sueltas.remove(&host_id).is_some();
        if quitada {
            self.avisos_retencion.remove(&host_id);
        }
        quitada
    }

    /// El motivo y desde cuándo de la retención de un host, para la lista que
    /// ven las ventanas (`RetencionesSudo`) y el diálogo.
    fn retencion_corta(&self, host_id: i64) -> Option<(String, i64, bool)> {
        let lista = self.sueltas.get(&host_id)?;
        let primera = lista
            .iter()
            .min_by_key(|una| (una.desde_epoca, una.motivo.clone()))?;
        Some((
            primera.motivo.clone(),
            primera.desde_epoca,
            lista.iter().any(|una| una.ptrace),
        ))
    }

    /// La lista completa de `RetencionesSudo` (ordenada por host) con los
    /// nombres del inventario.
    fn lista_retenciones(&self) -> Vec<InfoRetencionSudo> {
        let mut lista: Vec<InfoRetencionSudo> = self
            .sueltas
            .iter()
            .filter(|(_, retenciones)| !retenciones.is_empty())
            .filter(|(host_id, _)| !self.hay_via(**host_id))
            .filter_map(|(host_id, _)| {
                let nombre = self
                    .inventario
                    .get(host_id)
                    .map(|host| host.nombre.clone())
                    .unwrap_or_else(|| format!("host #{host_id}"));
                let (motivo, desde_epoca, ptrace) = self.retencion_corta(*host_id)?;
                Some(InfoRetencionSudo {
                    host_id: *host_id,
                    host: nombre,
                    motivo,
                    desde_epoca,
                    ptrace,
                })
            })
            .collect();
        lista.sort_by(|a, b| a.host.cmp(&b.host).then(a.host_id.cmp(&b.host_id)));
        lista
    }

    /// ¿Tiene una retención suelta (o recuperada) este host? (No cuenta una vía
    /// abierta: eso es `hay_via`).
    fn tiene_retencion(&self, host_id: i64) -> bool {
        self.sueltas
            .get(&host_id)
            .is_some_and(|lista| !lista.is_empty())
    }

    /// ¿Tiene una vía libre abierta, suspendida o cerrándose este host?
    fn hay_via(&self, host_id: i64) -> bool {
        self.vias
            .values()
            .any(|via| via.hosts.contains_key(&host_id))
            || self
                .cierres
                .values()
                .any(|cierre| cierre.via.hosts.contains_key(&host_id))
    }

    pub(super) fn hay_via_o_retencion(&self, host_id: i64) -> bool {
        self.hay_via(host_id) || self.tiene_retencion(host_id)
    }

    /// Lo mismo para un aviso en una vía abierta: si el host tiene ptrace
    /// abierto en su preparación aunque no haya actividad.
    fn aviso_ptrace_abierto(&self, host_id: i64) -> bool {
        self.ptrace_abierto(host_id)
    }

    /// ¿Se preparó el host (en su vía o en una retención) con ptrace abierto?
    pub(super) fn ptrace_abierto(&self, host_id: i64) -> bool {
        self.sueltas
            .get(&host_id)
            .is_some_and(|lista| lista.iter().any(|una| una.ptrace))
            || self
                .vias
                .values()
                .filter_map(|via| via.hosts.get(&host_id))
                .chain(
                    self.cierres
                        .values()
                        .filter_map(|cierre| cierre.via.hosts.get(&host_id)),
                )
                .any(|host| {
                    host.ptrace_abierto
                        || host
                            .preparacion
                            .as_ref()
                            .is_some_and(|preparacion| preparacion.ptrace.es_abierto())
                })
    }

    /// Quita todas las retenciones de un host (liberación explícita o al
    /// borrarse del inventario). Devuelve si había alguna.
    fn quitar_retenciones(&mut self, host_id: i64) -> bool {
        self.avisos_retencion.remove(&host_id);
        self.sueltas.remove(&host_id).is_some()
    }

    /// Añade una retención suelta y olvida el aviso vigente (su número ya no
    /// vale). Devuelve si se añadió.
    fn anadir_retencion(&mut self, host_id: i64, suelta: RetenidaSuelta) -> bool {
        self.avisos_retencion.remove(&host_id);
        let lista = self.sueltas.entry(host_id).or_default();
        lista.push(suelta);
        if lista.len() > MAX_SUELTAS_POR_HOST {
            let fundida = RetenidaSuelta {
                base: None,
                procesos_desde: desde_el_mas_viejo(lista.iter().map(|una| una.procesos_desde)),
                aceptados: lista
                    .iter()
                    .fold(ProcesosVistos::default(), |mut todos, una| {
                        todos.unir(&una.aceptados);
                        todos
                    }),
                ptrace: lista.iter().any(|una| una.ptrace),
                motivo: lista
                    .first()
                    .map_or_else(|| "recuperada".to_string(), |una| una.motivo.clone()),
                desde_epoca: lista
                    .iter()
                    .map(|una| una.desde_epoca)
                    .min()
                    .unwrap_or_else(crate::modelo::fecha_ahora_epoca),
                por_r: None,
            };
            *lista = vec![fundida];
        }
        true
    }

    /// Guarda el número de aviso nuevo de un host: devuelve su número y lo
    /// apunta para validar después `LiberarRetencion`.
    fn nuevo_aviso_retencion(
        &mut self,
        host_id: i64,
        motivo: String,
        lineas: Vec<String>,
        sin_respuesta: bool,
    ) -> u64 {
        let n = self.siguiente_aviso_retencion.entry(host_id).or_insert(0);
        *n = n.saturating_add(1);
        let n = *n;
        self.avisos_retencion.insert(
            host_id,
            AvisoGuardado {
                n,
                motivo,
                lineas,
                sin_respuesta,
            },
        );
        n
    }

    /// El fichero de retenciones que toca escribir o borrar tras un cambio.
    fn cambio_retencion(&mut self, host_id: i64, dir: &Path) -> CambioRetencion {
        self.version_ficheros += 1;
        let version = self.version_ficheros;
        let ruta = ruta_retencion(dir, host_id);
        let texto = self
            .sueltas
            .get(&host_id)
            .filter(|lista| !lista.is_empty())
            .map(|lista| retencion_a_texto(host_id, lista));
        CambioRetencion {
            ruta,
            texto,
            version,
        }
    }
}

impl Libres {
    /// El bloqueo con el que corren las órdenes de lectura en el host
    /// ([`lectura_con_bloqueo`]): el de su preparación, si tiene uno, en
    /// cualquier vía libre (abierta o suspendida) o cierre en curso que lo
    /// lleve; o el que perdió, mientras está suspendido por eso (revisión de
    /// cierre, L8: la lectura da 90 en vez de correr sin él). `None` sin vía
    /// libre, sin preparar o preparado sin bloqueo.
    fn bloqueo_de_lectura(&self, host_id: i64) -> Option<Bloqueo> {
        self.vias
            .values()
            .filter_map(|via| via.hosts.get(&host_id))
            .chain(
                self.cierres
                    .values()
                    .filter_map(|cierre| cierre.via.hosts.get(&host_id)),
            )
            .filter_map(|host| {
                host.preparacion
                    .as_ref()
                    .map(|preparacion| preparacion.bloqueo)
                    .or(host.bloqueo_perdido)
            })
            .find(|bloqueo| *bloqueo != Bloqueo::No)
    }
}

/// ¿Debe quedarse en la ventana una contraseña de sudo para este host cuando
/// el camino que la usaría no compara su arranque (Servicios, `F9`)? `Some` con
/// el motivo, para la persona, si alguna vía libre hizo algo en el host y aún
/// está abierta, suspendida o cerrándose, si su cierre no salió limpio (con
/// procesos de la vía vivos, cambios en A, B o C, «sin comprobar» o sin foto
/// de antes: hasta que una foto rápida salga limpia o la persona apruebe con el
/// aviso a la vista; revisión de cierre, L2 y L3), o si viene de un fichero de
/// estado recuperado al arrancar (L7); `None` si la contraseña puede ir como
/// siempre (nada libre corrió ahí, o su cierre terminó limpio).
pub fn contrasena_retenida(estado: &EstadoServidor, host_id: i64) -> Option<String> {
    let libres = &estado.libres_agentes;
    // Mientras la vía del host siga abierta, suspendida o cerrándose vale la
    // regla de la 18b (aprobación de agentes); SUDO RETENIDO es para lo que
    // queda después de la vía.
    if libres.hay_via(host_id) {
        return libres
            .retencion(host_id)
            .map(|_| MOTIVO_RETENIDA.to_string());
    }
    if libres.tiene_retencion(host_id) {
        if let Some((motivo, _, ptrace)) = libres.retencion_corta(host_id) {
            let frase = if ptrace {
                "el host tiene ptrace abierto".to_string()
            } else {
                motivo_retencion_largo(&motivo).to_string()
            };
            let host = libres
                .inventario
                .get(&host_id)
                .map_or_else(|| format!("host #{host_id}"), |host| host.nombre.clone());
            return Some(format!(
                "sudo retenido en {host}: {frase} · L para ver y liberar"
            ));
        }
    }
    if libres.retencion(host_id).is_some() {
        return Some(MOTIVO_RETENIDA.to_string());
    }
    None
}

/// ¿Este host tiene una vía libre (abierta, suspendida o cerrándose) o una
/// retención de sudo? Las lecturas de Servicios lo comprueban para no llevar
/// contraseña y usar el bloqueo (Fase 18c).
pub fn hay_via_o_retencion(estado: &EstadoServidor, host_id: i64) -> bool {
    estado.libres_agentes.hay_via_o_retencion(host_id)
}

/// ¿Este host tiene una retención explícita (no solo una vía abierta)?
pub fn retencion_de_host(estado: &EstadoServidor, host_id: i64) -> Option<(String, i64, bool)> {
    estado.libres_agentes.retencion_corta(host_id)
}

/// El bloqueo con el que correr las lecturas de Servicios (Fase 18c): si hay
/// vía libre abierta, suspendida o cerrándose, o retención, prepara el host si
/// no hay una preparación fresca y devuelve su bloqueo (`None` si quedó
/// aceptado sin bloqueo). `Err` si no se pudo preparar (no responde, csh…).
pub(super) async fn bloqueo_para_servicios(
    estado: &Estado,
    cliente_id: u32,
    host: &Host,
) -> Result<Option<Bloqueo>, String> {
    let (necesita, preparado) = {
        let mut estado_bloqueado = estado.lock().await;
        let libres = &mut estado_bloqueado.libres_agentes;
        let necesita = libres.hay_via_o_retencion(host.id);
        if !necesita {
            return Ok(None);
        }
        let ahora = Instant::now();
        let preparado = libres
            .preparados
            .get(&host.id)
            .filter(|preparado| preparado.vale_para(host, ahora) && preparado.preparacion.is_ok())
            .cloned();
        (true, preparado)
    };
    if !necesita {
        return Ok(None);
    }
    let preparado = match preparado {
        Some(preparado) => preparado,
        None => {
            let hosts = todos_los_hosts_para(estado).await;
            preparar_compartido(estado, host, &hosts, Some(cliente_id)).await
        }
    };
    match &preparado.preparacion {
        Ok(preparacion) => Ok((preparacion.bloqueo != Bloqueo::No).then_some(preparacion.bloqueo)),
        Err(motivo) => {
            let texto = if preparado.fila.error.as_deref() == Some(SHELL_NO_SOPORTADO) {
                preparado
                    .fila
                    .texto
                    .strip_prefix("sin respuesta: ")
                    .unwrap_or(&preparado.fila.texto)
                    .to_string()
            } else {
                format!(
                    "no se pudo preparar la vía libre en {}: {motivo}",
                    host.nombre
                )
            };
            Err(texto)
        }
    }
}

/// Los hosts del inventario para preparar desde Servicios (cadena de saltos).
async fn todos_los_hosts_para(estado: &Estado) -> HashMap<i64, Host> {
    let lectura = estado.lock().await.lectura.clone();
    let Ok(lectura) = lectura.lock() else {
        return HashMap::new();
    };
    lectura
        .listar_hosts()
        .unwrap_or_default()
        .into_iter()
        .map(|host| (host.id, host))
        .collect()
}

/// Turno de lectura del cerrojo de sudo para una lectura corta de Servicios
/// (Fase 18c): espera hasta 60 s o da «ocupado».
pub(super) async fn turno_lectura_servicios(
    estado: &Estado,
    host_id: i64,
    host_nombre: &str,
) -> Result<TurnoLibre, String> {
    let cerrojo = {
        let mut estado_bloqueado = estado.lock().await;
        estado_bloqueado.libres_agentes.cerrojo_sudo(host_id)
    };
    match tokio::time::timeout(PLAZO_CERROJO_SERVICIOS, cerrojo.read_owned()).await {
        Ok(lectura) => Ok(TurnoLibre { _lectura: lectura }),
        Err(_) => Err(format!(
            "ocupado: hay un sudo en curso en {host_nombre}; prueba en un momento"
        )),
    }
}

/// Turno de escritura del cerrojo de sudo para lo que manda una contraseña por
/// Servicios (Fase 18c): espera hasta 60 s o da «ocupado».
pub(super) async fn turno_escritura_servicios(
    estado: &Estado,
    host_id: i64,
    host_nombre: &str,
) -> Result<GuardaSudo, String> {
    let cerrojo = {
        let mut estado_bloqueado = estado.lock().await;
        estado_bloqueado.libres_agentes.cerrojo_sudo(host_id)
    };
    match tokio::time::timeout(PLAZO_CERROJO_SERVICIOS, cerrojo.write_owned()).await {
        Ok(escritura) => Ok(GuardaSudo {
            _escritura: escritura,
        }),
        Err(_) => Err(format!(
            "ocupado: hay un sudo en curso en {host_nombre}; prueba en un momento"
        )),
    }
}

/// Antes de mandar la contraseña de sudo a un host por un camino que no es el
/// de su vía libre abierta (al aprobar con su vía suspendida tras correr algo
/// libre, cerrándose o acabada «sin comprobar»; hallazgos 1, 13 y 24): si el
/// host tiene algo que comparar ([`Libres::retencion`]), toma su cerrojo de
/// sudo **de escritura** (con `espera`: lo que corre por la vía libre termina
/// antes) y compara su arranque (A y B) con la foto de antes de cada una de
/// esas vías, o con lo que vio la persona (`visto`) si aprobó con el aviso a la
/// vista; y cuenta como cambio cualquier proceso vivo que empezó durante esas
/// vías y la persona no ha visto (decisión de Hector del 19 dic 2026).
///
/// - `Ok(None)`: nada que comparar; la contraseña va como siempre.
/// - `Ok(Some(guarda))`: el arranque sigue igual y no hay procesos nuevos;
///   quien la recibe conserva la guarda hasta que acaba la orden que usa la
///   contraseña.
/// - `Err(SinPase::Arranque)`: cambió, hay procesos nuevos, o no hay foto de
///   antes con la que compararlo; la petición sigue pendiente con el aviso.
/// - `Err(SinPase::Error)`: no se pudo comprobar (`Ocupado` si algo sigue
///   corriendo por la vía libre en el host).
///
/// No toca la base de esas vías: lo que ve la persona en el aviso vale solo
/// para esa petición. Sí quita las retenciones sueltas del host (revisión de
/// cierre, L2) si la foto rápida salió limpia (igual, con los procesos y sin
/// ninguno de la vía vivo) o si la persona aprobó con el aviso a la vista.
#[allow(clippy::result_large_err)]
pub(super) async fn comprobar_fuera_de_via(
    estado: &Estado,
    destino: &DestinoLibre,
    visto: Option<ArranqueVisto>,
    espera: Duration,
) -> Result<Option<GuardaSudo>, SinPase> {
    if let Some(marca) = super::marcas_sudo::bloqueo(estado, destino.host.id).await {
        let estado_bloqueado = estado.lock().await;
        super::marcas_sudo::anotar_respetada(
            &estado_bloqueado,
            destino.host.id,
            &marca.host_nombre,
            &marca,
        );
        return Err(SinPase::Error(ErrorPuerta::nuevo(
            CodigoError::SinPermiso,
            super::marcas_sudo::texto_bloqueo(&marca),
        )));
    }

    let host_id = destino.host.id;
    let cerrojo = {
        let mut estado_bloqueado = estado.lock().await;
        let libres = &mut estado_bloqueado.libres_agentes;
        if libres.retencion(host_id).is_none() {
            return Ok(None);
        }
        libres.cerrojo_sudo(host_id)
    };
    let Ok(escritura) = tokio::time::timeout(espera, cerrojo.write_owned()).await else {
        return Err(SinPase::Error(ErrorPuerta::nuevo(
            CodigoError::Ocupado,
            mensaje_espera_libre(&destino.host.nombre),
        )));
    };
    // Con el cerrojo, otra vez: lo que había pudo acabar mientras tanto.
    let (retenidas, marca) = {
        let estado_bloqueado = estado.lock().await;
        (
            estado_bloqueado.libres_agentes.retencion(host_id),
            marca_de_procesos_de_pruebas(&estado_bloqueado.rutas),
        )
    };
    let guarda = GuardaSudo {
        _escritura: escritura,
    };
    let Some(retenidas) = retenidas else {
        return Ok(Some(guarda));
    };
    // Los procesos cuentan desde la vía que empezó antes; si de alguna no se
    // sabe, no se piden (quedan «sin comprobar»: un cambio hasta que se vea).
    let desde = if retenidas
        .iter()
        .all(|retenida| retenida.procesos_desde.is_some())
    {
        retenidas
            .iter()
            .filter_map(|retenida| retenida.procesos_desde)
            .min()
    } else {
        None
    };
    let tomada =
        puerta_exec::tomar_foto(estado, destino, grupos_antes_de_la_clave(desde), desde).await;
    let (rapida, procesos) = match tomada {
        Ok((rapida, procesos)) => (
            rapida,
            filtrar_procesos_de_pruebas(marca.as_deref(), desde, procesos),
        ),
        Err(error) => {
            return Err(SinPase::Error(ErrorPuerta::nuevo(
                error.codigo,
                format!(
                    "MAGI no pudo comprobar el arranque del host antes de mandar la contraseña de \
                     sudo, así que no se mandó ni se ejecutó nada. {}",
                    error.mensaje
                ),
            )));
        }
    };
    let igual = match &visto {
        Some(visto) => arranque_sin_cambios(
            Some(&visto.foto),
            &visto.procesos,
            &rapida,
            procesos.as_ref(),
        ),
        None => {
            let mut aceptados = ProcesosVistos::default();
            for retenida in &retenidas {
                aceptados.unir(&retenida.aceptados);
            }
            retenidas.iter().try_for_each(|retenida| {
                arranque_sin_cambios(
                    retenida.base.as_deref(),
                    &aceptados,
                    &rapida,
                    procesos.as_ref(),
                )
            })
        }
    };
    match igual {
        Ok(()) => {
            let quitada = if visto.is_some() || !foto::quiza_procesos_vivos(procesos.as_ref()) {
                let mut estado_bloqueado = estado.lock().await;
                let (motivo, ptrace) = estado_bloqueado
                    .libres_agentes
                    .retencion_corta(host_id)
                    .map(|(motivo, _, ptrace)| (motivo, ptrace))
                    .unwrap_or_else(|| ("recuperada".to_string(), false));
                let quitada = estado_bloqueado
                    .libres_agentes
                    .quitar_sueltas_limpias(host_id, visto.is_some());
                if quitada {
                    estado_bloqueado.libres_agentes.marcar();
                }
                (quitada, Some((motivo, ptrace)))
            } else {
                (false, None)
            };
            if quitada.0 {
                guardar_retenciones(estado, host_id, &destino.host.nombre).await;
                let por = if visto.is_some() {
                    "aprobacion"
                } else {
                    "foto_limpia"
                };
                let procesos_n = procesos
                    .as_ref()
                    .map_or(0, |p| u32::try_from(p.lista.len()).unwrap_or(0));
                let (motivo, ptrace) = quitada
                    .1
                    .clone()
                    .unwrap_or_else(|| ("recuperada".to_string(), false));
                anotar_liberacion_simple(
                    estado,
                    host_id,
                    &destino.host.nombre,
                    &motivo,
                    0,
                    procesos_n,
                    ptrace,
                    false,
                    por,
                )
                .await;
                let mut estado_bloqueado = estado.lock().await;
                difundir_libres(&mut estado_bloqueado, true);
            }
            Ok(Some(guarda))
        }
        Err(mut aviso) => {
            aviso.ptrace_abierto = estado.lock().await.libres_agentes.ptrace_abierto(host_id);
            Err(SinPase::Arranque(ArranqueCambiado {
                aviso,
                visto: ArranqueVisto {
                    foto: Arc::new(rapida),
                    procesos: ProcesosVistos::de(procesos.as_ref()),
                },
            }))
        }
    }
}

// ------------------------------------------------- procesos en las pruebas

/// La variable del entorno que marca los procesos del «host» de una prueba
/// ([`fijar_procesos_de_pruebas`]).
#[doc(hidden)]
pub const VARIABLE_PROCESOS_DE_PRUEBAS: &str = "MAGI_PRUEBAS_HOST";

static HAY_PROCESOS_DE_PRUEBAS: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);
static PROCESOS_DE_PRUEBAS: std::sync::LazyLock<MutexSincrono<HashMap<PathBuf, String>>> =
    std::sync::LazyLock::new(|| MutexSincrono::new(HashMap::new()));

/// Gancho de pruebas (`#[doc(hidden)]`): en las pruebas el «host» es la máquina
/// que las corre, y sus procesos se mezclan con los de todo lo demás del mismo
/// usuario (otras pruebas en paralelo, el escritorio). Con el gancho, los
/// procesos de la vía libre (los de antes de la contraseña y los del cierre)
/// son solo los que llevan `MAGI_PRUEBAS_HOST=<valor>` en su entorno: los que
/// lanza el servidor SSH de prueba de ese banco, que se lo pone a todo. Los «y N
/// más» del host no se pueden atribuir: con el gancho, lo que el host no llegó
/// a mirar (con la máquina cargada, el tope o el plazo de F) se completa con los
/// procesos marcados de esta máquina que empezaron desde el inicio, y el «y N
/// más» no cuenta. Por servidor (por su carpeta de estado), como los demás
/// ganchos; sin él (siempre, fuera de las pruebas), no se filtra nada. Como el
/// de `RUTA_SISTEMA`, solo actúa en las compilaciones de depuración: en las de
/// release la vía libre mira siempre todos los procesos.
/// Gancho de pruebas (`#[doc(hidden)]`): fuerza el valor de `ptrace` en la
/// preparación de la vía libre de ese servidor (Fase 18c). Envuelve al de
/// [`super::puerta_exec::fijar_ptrace_de_pruebas`].
#[doc(hidden)]
pub fn fijar_ptrace_de_pruebas(rutas: &Rutas, valor: Option<&str>) {
    super::puerta_exec::fijar_ptrace_de_pruebas(rutas, valor);
}

#[doc(hidden)]
pub fn fijar_procesos_de_pruebas(rutas: &Rutas, valor: Option<&str>) {
    if !cfg!(debug_assertions) {
        return;
    }
    let mut ganchos = PROCESOS_DE_PRUEBAS
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    match valor {
        Some(valor) => {
            ganchos.insert(rutas.estado.clone(), valor.to_string());
            HAY_PROCESOS_DE_PRUEBAS.store(true, std::sync::atomic::Ordering::SeqCst);
        }
        None => {
            ganchos.remove(&rutas.estado);
        }
    }
}

/// Gancho de pruebas (`#[doc(hidden)]`): deja en el servidor de esas rutas una
/// retención suelta sin base para el host (como la de un cierre que no salió
/// limpio con otra conexión), para comprobar en un momento exacto (con un
/// diálogo de conexión esperando) que Servicios vuelve a mirarla antes del
/// `exec` (revisión de cierre, P-3). `false` si no hay servidor con gancho o
/// en una compilación de release (no hace nada).
#[doc(hidden)]
pub async fn retener_para_pruebas(rutas: &Rutas, host_id: i64) -> bool {
    if !cfg!(debug_assertions) {
        return false;
    }
    let Some(estado) = super::puerta::estado_de_pruebas(rutas) else {
        return false;
    };
    let nombre = {
        let mut estado_bloqueado = estado.lock().await;
        let libres = &mut estado_bloqueado.libres_agentes;
        libres.guardar_suelta(
            host_id,
            RetenidaSuelta {
                base: None,
                procesos_desde: None,
                aceptados: ProcesosVistos::default(),
                ptrace: false,
                motivo: "procesos_vivos".to_string(),
                desde_epoca: crate::modelo::fecha_ahora_epoca(),
                por_r: None,
            },
            false,
        );
        libres.marcar();
        libres
            .inventario
            .get(&host_id)
            .map(|host| host.nombre.clone())
            .unwrap_or_else(|| format!("host #{host_id}"))
    };
    guardar_retenciones(&estado, host_id, &nombre).await;
    true
}

/// La marca del gancho de [`fijar_procesos_de_pruebas`] para ese servidor
/// (`VARIABLE=valor`), si la hay (fuera de las pruebas, nunca).
fn marca_de_procesos_de_pruebas(rutas: &Rutas) -> Option<String> {
    if !HAY_PROCESOS_DE_PRUEBAS.load(std::sync::atomic::Ordering::Relaxed) {
        return None;
    }
    PROCESOS_DE_PRUEBAS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&rutas.estado)
        .map(|valor| format!("{VARIABLE_PROCESOS_DE_PRUEBAS}={valor}"))
}

/// Con la marca del gancho de pruebas, deja solo los procesos que la llevan en
/// su entorno (`/proc/<pid>/environ` de la máquina de las pruebas); si el host
/// dejó algunos sin mirar («y N más»), los completa con los marcados de esta
/// máquina que empezaron en `desde` o después, y olvida el «y N más». Sin
/// marca, los procesos tal cual.
fn filtrar_procesos_de_pruebas(
    marca: Option<&str>,
    desde: Option<i64>,
    procesos: Option<Procesos>,
) -> Option<Procesos> {
    let Some(marca) = marca else {
        return procesos;
    };
    procesos.map(|mut procesos| {
        procesos
            .lista
            .retain(|proceso| lleva_la_marca(proceso.pid, marca));
        if let Some(desde) = desde.filter(|_| procesos.mas > 0) {
            for proceso in procesos_marcados_desde(marca, desde) {
                if !procesos.lista.iter().any(|visto| visto.pid == proceso.pid) {
                    procesos.lista.push(proceso);
                }
            }
        }
        procesos.mas = 0;
        procesos
    })
}

/// ¿Lleva el proceso local `marca` (`VARIABLE=valor`) en su entorno?
fn lleva_la_marca(pid: u32, marca: &str) -> bool {
    fs::read(format!("/proc/{pid}/environ")).is_ok_and(|entorno| {
        entorno
            .split(|byte| *byte == 0)
            .any(|variable| variable == marca.as_bytes())
    })
}

/// Los procesos de esta máquina con `marca` en su entorno que empezaron en
/// `desde` (época) o después, como los da la foto (`/proc/<pid>/stat`, con
/// 100 ticks por segundo, los de Linux), 200 como mucho. Solo para el gancho
/// de pruebas.
fn procesos_marcados_desde(marca: &str, desde: i64) -> Vec<foto::Proceso> {
    let arranque = fs::read_to_string("/proc/stat").ok().and_then(|texto| {
        texto
            .lines()
            .find_map(|linea| linea.strip_prefix("btime ")?.trim().parse::<i64>().ok())
    });
    let (Some(arranque), Ok(entradas)) = (arranque, fs::read_dir("/proc")) else {
        return Vec::new();
    };
    entradas
        .flatten()
        .filter_map(|entrada| entrada.file_name().to_str()?.parse::<u32>().ok())
        .filter(|pid| lleva_la_marca(*pid, marca))
        .filter_map(|pid| {
            let stat = fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
            let (_, resto) = stat.rsplit_once(") ")?;
            let ticks: i64 = resto.split_whitespace().nth(19)?.parse().ok()?;
            let inicio_epoca = arranque + ticks / 100;
            let orden = fs::read(format!("/proc/{pid}/cmdline")).ok()?;
            let args = String::from_utf8_lossy(&orden)
                .replace('\0', " ")
                .trim_end()
                .to_string();
            (inicio_epoca >= desde).then_some(foto::Proceso {
                pid,
                inicio_epoca,
                args,
            })
        })
        .take(foto::MAX_PROCESOS)
        .collect()
}

/// Anota lo que hizo una petición por la vía libre (recuentos, rutas, acciones,
/// snippets y el agente), en memoria y con el estado bloqueado. Solo lo que
/// llegó a ejecutarse (hecha, fallida en el host o cortada en curso). Vale
/// también mientras la vía se cierra (lo que ya corría termina dentro de su
/// plazo y cuenta en el resumen).
pub fn anotar(
    estado: &mut EstadoServidor,
    libre: RefLibre,
    hecho: Hecho,
    sudo: SudoRegistro,
    agente: &str,
) {
    estado.libres_agentes.anotar(libre, hecho, sudo, agente);
}

/// sudo rechazó la contraseña guardada del host (salida 80, causa
/// `CausaError::ClaveRechazada`): se olvida y el permiso vuelve a «pide
/// permiso».
pub fn clave_rechazada(estado: &mut EstadoServidor, host_id: i64) {
    estado.libres_agentes.olvidar_clave(host_id);
}

/// El bloqueo de sudo del host ya no está (salida 90, causa
/// `CausaError::BloqueoPerdido`, de una orden libre o de una lectura con el
/// bloqueo): el host queda suspendido con el motivo hasta que la persona lo
/// acepte, y entonces se prepara otra vez en su siguiente acción (revisión de
/// cierre, L8). El permiso de sudo «hasta que acabe la ventana» se suelta con
/// la contraseña: se dio para un host con bloqueo.
pub fn bloqueo_perdido(estado: &mut EstadoServidor, host_id: i64) {
    estado.libres_agentes.bloqueo_perdido(host_id);
}

// ------------------------------------------------------- servidor y apagado

/// `X` o `magi agentes cortar` (`CortarAgentes`): suelta todas las contraseñas,
/// pasa cada vía libre a cerrándose (cortada, con su firma en `cerradas` para
/// que no se reabra antes de que el cliente quite el modo) y deja los cierres
/// a la revisión, sin esperarlos. **Lo que corre se corta al momento** (lo
/// corta `puerta_peticiones::cortar`). Devuelve cuántas vías libres cortó
/// (`AgentesCortados.libres`): las abiertas y las que se estaban cerrando.
pub fn cortar(estado: &mut EstadoServidor) -> u32 {
    let ahora = crate::modelo::fecha_ahora_epoca();
    estado.libres_agentes.cortar_todo(ahora)
}

/// El apagado limpio (fase 1, sin red): suelta las contraseñas, vuelca los
/// ficheros de estado (con [`PLAZO_VOLCADO_APAGAR`]) y cancela los cierres en
/// vuelo (sus ficheros se quedan y se rehacen al arrancar). **No cierra las
/// vías vigentes** (§7.12).
pub fn apagar(estado: &mut EstadoServidor) {
    let dir = dir_ficheros(&estado.rutas);
    let libres = &mut estado.libres_agentes;
    libres.apagado = true;
    libres.cancelar.cancel();
    let mut con_actividad = Vec::new();
    for via in libres.vias.values_mut() {
        for host in via.hosts.values_mut() {
            host.soltar_clave();
            if host.actividad() || host.con_fichero {
                con_actividad.push(RefLibre {
                    modo_id: via.modo_id,
                    host_id: host.host_id,
                });
            }
        }
    }
    // Los cierres en vuelo se rehacen al arrancar: sus ficheros, al día.
    for cierre in libres.cierres.values_mut() {
        for host in cierre.via.hosts.values_mut() {
            host.soltar_clave();
            if !cierre.terminando && host.con_fichero {
                con_actividad.push(RefLibre {
                    modo_id: cierre.via.modo_id,
                    host_id: host.host_id,
                });
            }
        }
    }
    let ahora = Instant::now();
    let volcados: Vec<Volcado> = con_actividad
        .into_iter()
        .filter_map(|libre| libres.volcado(libre, &dir, ahora))
        .collect();
    if volcados.is_empty() {
        return;
    }
    let escritos = Arc::clone(&libres.escritos);
    let (listo, esperar) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for volcado in &volcados {
            escribir_volcado(&escritos, volcado);
        }
        let _ = listo.send(());
    });
    if esperar.recv_timeout(PLAZO_VOLCADO_APAGAR).is_err() {
        warn!("la vía libre no terminó de guardar sus ficheros de estado al apagar");
    }
}

/// Pide una relectura de los modos (en otra tarea).
fn pedir_relectura(estado: &Estado) {
    let estado = Arc::clone(estado);
    tokio::spawn(async move {
        super::puerta::modos_cambiados(&estado).await;
    });
}

/// Difunde `LibreAgentes` si cambió (con `forzar`, sin esperar al ritmo).
fn difundir_libres(estado: &mut EstadoServidor, forzar: bool) {
    let instante = Instant::now();
    let libres = &mut estado.libres_agentes;
    let a_tiempo = libres
        .ultima_difusion
        .is_none_or(|ultima| instante.saturating_duration_since(ultima) >= RITMO_LIBRES);
    if !forzar && (!libres.difusion_sucia || !a_tiempo) {
        return;
    }
    libres.difusion_sucia = false;
    let lista = libres.lista();
    let retenciones = libres.lista_retenciones();
    let cambia_libre = libres.ultima_lista.as_ref() != Some(&lista);
    let cambia_retenciones = libres.ultima_lista_retenciones.as_ref() != Some(&retenciones);
    if !cambia_libre && !cambia_retenciones {
        return;
    }
    libres.ultima_difusion = Some(instante);
    if cambia_libre {
        libres.ultima_lista = Some(lista.clone());
        if !estado.clientes.is_empty() {
            difusion::difundir(&estado.clientes, MensajeServidor::LibreAgentes { lista });
        }
    }
    if cambia_retenciones {
        libres.ultima_lista_retenciones = Some(retenciones.clone());
        if !estado.clientes.is_empty() {
            difusion::difundir(
                &estado.clientes,
                MensajeServidor::RetencionesSudo { lista: retenciones },
            );
        }
    }
}

/// Lo que una vuelta de la revisión deja por hacer fuera del bloqueo.
#[derive(Default)]
struct Vuelta {
    cierres: Vec<u64>,
    volcados: Vec<Volcado>,
    cambios_retencion: Vec<CambioRetencion>,
    escritos: Option<Arc<MutexSincrono<HashMap<PathBuf, u64>>>>,
    releer: bool,
}

/// Una vuelta de la revisión, con el estado bloqueado: poda, temporizadores
/// (caducidad y aviso), cierres por lanzar, ficheros sucios y difusión.
fn revisar_vuelta(estado: &mut EstadoServidor) -> Vuelta {
    let instante = Instant::now();
    let epoca = crate::modelo::fecha_ahora_epoca();
    let aviso = estado.config.agentes.aviso_libre_efectivo();
    let dir = dir_ficheros(&estado.rutas);
    let libres = &mut estado.libres_agentes;
    let mut vuelta = Vuelta::default();
    libres.podar(instante);
    for via in libres.vias.values_mut() {
        let falta = via.hasta_epoca - epoca;
        // El temporizador de caducidad no cierra: relee la fila.
        if falta <= 0
            && via
                .releer_pedido
                .is_none_or(|pedido| instante.saturating_duration_since(pedido) >= RELEER_CADUCADA)
        {
            via.releer_pedido = Some(instante);
            vuelta.releer = true;
        }
        if let Some(aviso) = aviso {
            let aviso = i64::try_from(aviso.as_secs()).unwrap_or(i64::MAX);
            if !via.aviso_fin && falta <= aviso {
                via.aviso_fin = true;
                libres.difusion_sucia = true;
            }
        }
    }
    for (id, cierre) in &mut libres.cierres {
        if !cierre.lanzado {
            cierre.lanzado = true;
            vuelta.cierres.push(*id);
        }
    }
    let sucios: Vec<RefLibre> = libres
        .vias
        .values()
        .map(|via| (via.modo_id, &via.hosts))
        .chain(
            libres
                .cierres
                .values()
                .filter(|cierre| !cierre.terminando)
                .map(|cierre| (cierre.via.modo_id, &cierre.via.hosts)),
        )
        .flat_map(|(modo_id, hosts)| {
            hosts
                .values()
                .filter(|host| {
                    host.sucio
                        && host.volcado.is_none_or(|volcado| {
                            instante.saturating_duration_since(volcado) >= VOLCADO_MINIMO
                        })
                })
                .map(move |host| RefLibre {
                    modo_id,
                    host_id: host.host_id,
                })
        })
        .collect();
    for libre in sucios {
        if let Some(volcado) = libres.volcado(libre, &dir, instante) {
            vuelta.volcados.push(volcado);
        }
    }
    for host_id in std::mem::take(&mut libres.retenciones_por_borrar) {
        vuelta
            .cambios_retencion
            .push(libres.cambio_retencion(host_id, &dir));
    }
    for host_id in std::mem::take(&mut libres.retenciones_por_guardar) {
        vuelta
            .cambios_retencion
            .push(libres.cambio_retencion(host_id, &dir));
    }
    if !vuelta.volcados.is_empty() || !vuelta.cambios_retencion.is_empty() {
        vuelta.escritos = Some(Arc::clone(&libres.escritos));
    }
    difundir_libres(estado, false);
    vuelta
}

/// Recupera al arrancar los ficheros de estado de la vía libre y de las
/// retenciones (Fase 18b y 18c), antes de aceptar clientes. Así una ventana
/// que se conecta justo al arrancar ya recibe `RetencionesSudo` y las vías
/// recuperadas en su `Bienvenida`. La primera conciliación de los modos (con
/// el inventario) se hace aquí mismo, de forma síncrona con el arranque.
pub(super) async fn recuperar_al_arrancar(estado: &Estado) {
    let (rutas, despertar, cancelar) = {
        let estado_bloqueado = estado.lock().await;
        let libres = &estado_bloqueado.libres_agentes;
        (
            estado_bloqueado.rutas.clone(),
            Arc::clone(&libres.despertar),
            libres.cancelar.clone(),
        )
    };
    let _ = (despertar, cancelar);
    let dir = dir_ficheros(&rutas);
    let (recuperados, retenciones, sospechosas) = tokio::task::spawn_blocking(move || {
        let recuperados = recuperar(&dir);
        let (retenciones, sospechosas) = recuperar_retenciones(&dir);
        (recuperados, retenciones, sospechosas)
    })
    .await
    .unwrap_or_default();
    if !recuperados.is_empty() || !retenciones.is_empty() || !sospechosas.is_empty() {
        {
            let mut estado_bloqueado = estado.lock().await;
            if estado_bloqueado.apagando {
                return;
            }
            let libres = &mut estado_bloqueado.libres_agentes;
            libres.recuperados.extend(recuperados);
            for (host_id, lista) in retenciones {
                for suelta in lista {
                    libres.anadir_retencion(host_id, suelta);
                }
                libres.difusion_sucia = true;
            }
            libres.retenciones_sospechosas.extend(sospechosas);
        }
    }
    // La primera lectura de modos e inventario: deja `inventario` lleno para
    // nombrar las retenciones y reparte las vías recuperadas.
    super::puerta::modos_cambiados(estado).await;
    pedir_relectura(estado);
}

/// La tarea de la vía libre, desde que arranca el servidor: los
/// temporizadores (caducidad, aviso de `aviso_libre_min`), los cierres, los
/// ficheros y la difusión agrupada de `LibreAgentes` (4 por segundo como
/// mucho). Termina con el servidor.
pub(super) async fn revisar(estado: Estado) {
    let (despertar, cancelar) = {
        let estado_bloqueado = estado.lock().await;
        let libres = &estado_bloqueado.libres_agentes;
        (Arc::clone(&libres.despertar), libres.cancelar.clone())
    };
    loop {
        let espera = {
            let estado_bloqueado = estado.lock().await;
            if estado_bloqueado.apagando || estado_bloqueado.libres_agentes.apagado {
                return;
            }
            estado_bloqueado.libres_agentes.proxima_revision(
                Instant::now(),
                crate::modelo::fecha_ahora_epoca(),
                estado_bloqueado.config.agentes.aviso_libre_efectivo(),
            )
        };
        tokio::select! {
            () = tokio::time::sleep(espera) => {}
            () = despertar.notified() => {}
            () = cancelar.cancelled() => return,
        }
        let vuelta = {
            let mut estado_bloqueado = estado.lock().await;
            if estado_bloqueado.apagando || estado_bloqueado.libres_agentes.apagado {
                return;
            }
            revisar_vuelta(&mut estado_bloqueado)
        };
        for id in vuelta.cierres {
            tokio::spawn(tarea_cierre(Arc::clone(&estado), id));
        }
        if let Some(escritos) = vuelta.escritos {
            let volcados = vuelta.volcados;
            let cambios_retencion = vuelta.cambios_retencion;
            tokio::task::spawn_blocking(move || {
                for volcado in &volcados {
                    escribir_volcado(&escritos, volcado);
                }
                for cambio in &cambios_retencion {
                    if let Err(motivo) = aplicar_cambio_retencion(&escritos, cambio) {
                        warn!("no se pudo guardar o borrar un fichero de retención: {motivo}");
                    }
                }
            });
        }
        if vuelta.releer {
            pedir_relectura(&estado);
        }
    }
}

/// El servidor acaba de releer los modos (`ModosCambiados` o la relectura
/// periódica, `puerta::modos_cambiados`), ya en `estado.modos_agentes`, con los
/// hosts y los que tienen verificaciones previas (solo leídos si algún modo
/// vigente es libre): abre, cierra o rearma las vías libres (un host que deja de
/// estar cubierto, pasa a `sin-agentes` o gana verificaciones cierra su parte).
/// Con el estado bloqueado: lo lento (los cierres) lo lanza la revisión, a la
/// que despierta.
pub(super) fn modos_releidos(
    estado: &mut EstadoServidor,
    hosts: &[Host],
    con_verificaciones: &HashSet<i64>,
) {
    if estado.libres_agentes.apagado {
        return;
    }
    let ahora = crate::modelo::fecha_ahora();
    let leido = Leido {
        modos: &estado.modos_agentes.modos,
        hosts,
        con_verificaciones,
        ahora: &ahora,
        ahora_epoca: crate::modelo::fecha_ahora_epoca(),
        instante: Instant::now(),
    };
    estado.libres_agentes.conciliar(&leido);
}

// ------------------------------------------------------------------ cierre

/// Lo que hace falta para comprobar un host al cerrar su vía libre. Sin la
/// contraseña: se lee del estado justo antes de usarla ([`clave_del_cierre`]),
/// así una `X` o una `s` la sueltan también para un cierre que ya está
/// tomando su foto o esperando el reintento (hallazgos 2, 20 y 25).
struct DatosCierre {
    nombre: String,
    actividad: bool,
    /// `Err` con el motivo del «sin comprobar»: el host ya no está en el
    /// inventario, o su conexión cambió con la vía abierta.
    destino: Result<DestinoLibre, &'static str>,
    foto_antes: FotoAntes,
    foto_e: Option<Arc<Foto>>,
    base_arranque: Option<Arc<Foto>>,
    procesos_aceptados: ProcesosVistos,
    procesos_desde: Option<i64>,
    /// La vía había heredado la retención de una anterior (L2).
    heredada: bool,
    /// ptrace estaba abierto al preparar el host (Fase 18c).
    ptrace_abierto: bool,
}

/// Una conexión `magi mcp` viva, para que el llavero tenga a quién preguntar
/// en una foto de después (sin ella, solo el pool y las claves).
fn solicitante_mcp(estado: &EstadoServidor) -> Option<u32> {
    estado
        .puertas
        .iter()
        .filter(|(_, conexion)| {
            conexion.identidad.cliente == ClientePuerta::Mcp && !conexion.cancelar.is_cancelled()
        })
        .map(|(id, _)| *id)
        .min()
}

/// La contraseña del permiso «hasta que acabe la ventana» de un host que se
/// está cerrando, leída **ahora** (con el estado bloqueado): ninguna tras una
/// `X` (el cierre está cortado), una `s` o el apagado.
fn clave_del_cierre(estado: &EstadoServidor, id: u64, host_id: i64) -> Option<Secreto> {
    let libres = &estado.libres_agentes;
    let cierre = libres.cierres.get(&id)?;
    if cierre.cortado || libres.apagado || estado.apagando {
        return None;
    }
    cierre.via.hosts.get(&host_id)?.clave()
}

fn datos_de_cierre(estado: &EstadoServidor, id: u64, host_id: i64) -> Option<DatosCierre> {
    let libres = &estado.libres_agentes;
    let cierre = libres.cierres.get(&id)?;
    let host = cierre.via.hosts.get(&host_id)?;
    // Con otra conexión (otro usuario, dirección, puerto, identidad o salto),
    // la foto de después sería de otra cuenta: «sin comprobar», nunca una
    // comparación que no vale (hallazgo 3).
    let destino = match libres
        .inventario
        .get(&host_id)
        .filter(|host| host.tipo.es_ssh())
    {
        None => Err(SIN_INVENTARIO),
        Some(inventario)
            if host.conexion.as_ref().is_some_and(|conexion| {
                HuellaConexion::de(conexion) != HuellaConexion::de(inventario)
            }) =>
        {
            Err(OTRA_CONEXION)
        }
        Some(inventario) => Ok(DestinoLibre {
            host: inventario.clone(),
            hosts: HashMap::clone(&libres.inventario),
            solicitante: solicitante_mcp(estado),
        }),
    };
    Some(DatosCierre {
        nombre: host.nombre.clone(),
        actividad: host.actividad(),
        destino,
        foto_antes: host.foto_antes.clone(),
        foto_e: host.foto_e.clone(),
        base_arranque: host.base_arranque.clone(),
        procesos_aceptados: host.procesos_aceptados.clone(),
        procesos_desde: host.procesos_desde,
        heredada: host.heredada,
        ptrace_abierto: host
            .preparacion
            .as_ref()
            .is_some_and(|preparacion| preparacion.ptrace.es_abierto())
            || host.ptrace_abierto,
    })
}

/// La retención que deja el cierre de un host que no salió limpio (revisión
/// de cierre, L2 y L3), o `None` si salió limpio o no hizo nada (sin
/// comprobación). «Sin comprobar» retiene con la base de la vía (y `r` la
/// puede quitar si sale limpio, salvo que la vía heredara otra); con otra
/// conexión o sin inventario, sin base: la primera contraseña dará aviso.
fn motivo_del_cierre(datos: &DatosCierre, comprobado: &Comprobado) -> String {
    let motivo = match comprobado {
        Err(motivo) => {
            if datos.destino.is_err() {
                if *motivo == SIN_INVENTARIO {
                    "fuera_del_inventario"
                } else {
                    "otra_conexion"
                }
            } else {
                "sin_comprobar"
            }
        }
        Ok((None, _)) => "sin_foto",
        Ok((Some(comparacion), procesos)) => {
            let grupos = Grupos::ANTES_DE_LA_CLAVE;
            let vivos = foto::quiza_procesos_vivos(procesos.as_ref());
            let cambios = comparacion
                .cambios
                .iter()
                .any(|cambio| grupos.contiene(cambio.grupo));
            let sin_comprobar = comparacion
                .grupos_sin_comprobar
                .iter()
                .any(|grupo| grupos.contiene(*grupo));
            if vivos {
                "procesos_vivos"
            } else if cambios {
                "cambios"
            } else if sin_comprobar {
                "sin_comprobar"
            } else if datos.ptrace_abierto {
                "ptrace"
            } else {
                "recuperada"
            }
        }
    };
    motivo.to_string()
}

fn suelta_del_cierre(
    datos: &DatosCierre,
    comprobado: Option<&Comprobado>,
    modo_id: i64,
) -> Option<RetenidaSuelta> {
    let comprobado = comprobado?;
    // Con ptrace abierto, una vía con actividad retiene aunque el cierre salga
    // limpio (Fase 18c).
    if cierre_limpio(comprobado) && !datos.ptrace_abierto {
        return None;
    }
    let misma_conexion = datos.destino.is_ok();
    let motivo = motivo_del_cierre(datos, comprobado);
    let ptrace = datos.ptrace_abierto || motivo == "ptrace";
    Some(RetenidaSuelta {
        base: if misma_conexion {
            datos.base_arranque.clone()
        } else {
            None
        },
        procesos_desde: datos.procesos_desde,
        aceptados: if misma_conexion {
            datos.procesos_aceptados.clone()
        } else {
            ProcesosVistos::default()
        },
        ptrace,
        motivo,
        desde_epoca: crate::modelo::fecha_ahora_epoca(),
        por_r: (comprobado.is_err() && misma_conexion && !datos.heredada).then_some(modo_id),
    })
}

/// La foto de después y su comparación con la de antes. Sin foto de antes,
/// solo los procesos. La E de después, si hubo E antes: con la contraseña solo
/// en un cierre (`cierre`) que no se cortó, si el permiso sigue, el arranque
/// sigue como la base y la foto de después no lista ningún proceso vivo de la
/// vía libre (ni «y N más», ni sin poder darlos: decisión de Hector del 19 dic
/// 2026; el resumen ya los enseña); si no, sin ella (`sudo -n`). Con la
/// contraseña, el cerrojo de sudo del host de escritura desde antes de la foto
/// hasta la E (lo que siga corriendo por la vía libre no cambia el arranque
/// entre la comparación y la contraseña; hallazgo 16); si no se consigue a
/// tiempo, va sin ella. Un fallo del host es un error (nunca «sin cambios»).
async fn comprobar(
    estado: &Estado,
    destino: &DestinoLibre,
    foto_antes: &FotoAntes,
    foto_e: Option<&Arc<Foto>>,
    base_arranque: Option<&Arc<Foto>>,
    procesos_desde: Option<i64>,
    cierre: Option<u64>,
) -> Result<(Option<Comparacion>, Option<Procesos>), String> {
    let marca = marca_de_procesos_de_pruebas(&estado.lock().await.rutas);
    let FotoAntes::Tomada(antes) = foto_antes else {
        let (_, procesos) = puerta_exec::tomar_foto(
            estado,
            destino,
            Grupos::NINGUNO.con_procesos(),
            procesos_desde,
        )
        .await
        .map_err(|error| error.mensaje)?;
        return Ok((
            None,
            filtrar_procesos_de_pruebas(marca.as_deref(), procesos_desde, procesos),
        ));
    };
    let host_id = destino.host.id;
    let cerrojo = match (foto_e, cierre) {
        (Some(_), Some(id)) => {
            let mut estado_bloqueado = estado.lock().await;
            clave_del_cierre(&estado_bloqueado, id, host_id)
                .is_some()
                .then(|| estado_bloqueado.libres_agentes.cerrojo_sudo(host_id))
        }
        _ => None,
    };
    let escritura = match cerrojo {
        Some(cerrojo) => tokio::time::timeout(PLAZO_CERROJO_CIERRE, cerrojo.write_owned())
            .await
            .ok(),
        None => None,
    };
    let (mut despues, procesos) =
        puerta_exec::tomar_foto(estado, destino, Grupos::CIERRE, procesos_desde)
            .await
            .map_err(|error| error.mensaje)?;
    let procesos = filtrar_procesos_de_pruebas(marca.as_deref(), procesos_desde, procesos);
    let mut antes = Foto::clone(antes);
    let mut grupos = Grupos::ANTES;
    if let Some(e_antes) = foto_e {
        grupos = grupos.con(Grupo::E);
        antes.unir_e(Foto::clone(e_antes));
        // Con un proceso vivo de la vía libre (que podría leer la contraseña
        // por `/proc`), la E va sin ella: ya no hay quien apruebe viéndolo.
        let sin_cambios = base_arranque
            .is_some_and(|base| arranque_igual(Some(base), &despues).is_ok())
            && !foto::quiza_procesos_vivos(procesos.as_ref());
        // La contraseña se lee ahora, con el estado bloqueado: tras una `X` o
        // una `s` ya no está (hallazgos 2, 20 y 25).
        let clave = match cierre {
            Some(id) if sin_cambios && escritura.is_some() => {
                clave_del_cierre(&*estado.lock().await, id, host_id)
            }
            _ => None,
        };
        // Si no se puede, E queda sin comprobar (no está en la de después).
        if let Ok(e_despues) = puerta_exec::tomar_foto_sudo(estado, destino, clave.as_ref()).await {
            despues.unir_e(e_despues);
        }
    }
    drop(escritura);
    Ok((Some(foto::comparar(&antes, &despues, grupos)), procesos))
}

/// Lo que da la comprobación de un host.
type Comprobado = Result<(Option<Comparacion>, Option<Procesos>), String>;

/// La comprobación de un host con su reintento al minuto, con un hueco de
/// [`CIERRES_A_LA_VEZ`] por intento (la espera del reintento no lo ocupa).
/// `None` si se cancela (el servidor se apaga).
async fn comprobar_con_reintento(
    estado: &Estado,
    id: u64,
    datos: &DatosCierre,
    semaforo: &Arc<Semaphore>,
    cancelar: &CancellationToken,
) -> Option<Comprobado> {
    let destino = match &datos.destino {
        Ok(destino) => destino,
        Err(motivo) => return Some(Err((*motivo).to_string())),
    };
    let mut ultimo = String::new();
    for intento in 0..2 {
        if intento > 0 {
            tokio::select! {
                () = tokio::time::sleep(REINTENTO_CIERRE) => {}
                () = cancelar.cancelled() => return None,
            }
        }
        let _hueco = tokio::select! {
            hueco = Arc::clone(semaforo).acquire_owned() => hueco.ok(),
            () = cancelar.cancelled() => return None,
        };
        let resultado = tokio::select! {
            resultado = comprobar(
                estado,
                destino,
                &datos.foto_antes,
                datos.foto_e.as_ref(),
                datos.base_arranque.as_ref(),
                datos.procesos_desde,
                Some(id),
            ) => resultado,
            () = cancelar.cancelled() => return None,
        };
        match resultado {
            Ok(comprobado) => return Some(Ok(comprobado)),
            Err(motivo) => ultimo = motivo,
        }
    }
    Some(Err(ultimo))
}

/// El resumen de un host con lo que dio su comprobación.
fn resumen_de_host(host: &HostLibre, comprobado: Option<&Comprobado>) -> ResumenHostLibre {
    let resultado = match comprobado {
        None => ResultadoCierre::SinActividad,
        Some(Ok((Some(comparacion), procesos))) => ResultadoCierre::Comparada {
            comparacion,
            procesos: procesos.as_ref(),
        },
        Some(Ok((None, procesos))) => ResultadoCierre::SinFotoDeAntes {
            procesos: procesos.as_ref(),
        },
        Some(Err(motivo)) => ResultadoCierre::SinComprobar { motivo },
    };
    let mut resumen = foto::resumen_host(&DatosResumen {
        host_id: host.host_id,
        host: &host.nombre,
        recuentos: host.recuentos,
        sudo_ventana: host.sudo_ventana,
        rutas_escritas: &host.rutas_escritas,
        acciones: &host.acciones,
        snippets: &host.snippets,
        resultado,
    });
    resumen.ptrace = if host.ptrace_abierto {
        Ptrace::Abierto
    } else {
        host.preparacion
            .as_ref()
            .map_or(Ptrace::Cerrado, |preparacion| preparacion.ptrace)
    };
    resumen
}

/// El cierre de un host: espera a lo que ya corre (salvo con `X`), la foto de
/// después (con su reintento), el resumen y la contraseña soltada. Lo de un
/// host «sin comprobar» se guarda una hora para `r`; lo que no salió limpio
/// deja su retención suelta ([`suelta_del_cierre`]).
async fn cerrar_host_del_cierre(estado: Estado, id: u64, host_id: i64) {
    let (cancelar, semaforo) = {
        let estado_bloqueado = estado.lock().await;
        let libres = &estado_bloqueado.libres_agentes;
        (
            libres.cancelar.clone(),
            Arc::clone(&libres.semaforo_cierres),
        )
    };
    // Lo que ya corre termina dentro de su plazo (decisión del 18 dic).
    let limite = Instant::now() + MAX_ESPERA_CORRIENDO;
    loop {
        let sigue = {
            let estado_bloqueado = estado.lock().await;
            let Some(cierre) = estado_bloqueado.libres_agentes.cierres.get(&id) else {
                return;
            };
            if cierre.cortado {
                false
            } else {
                if !cierre.via.hosts.contains_key(&host_id) {
                    return;
                }
                // Por su vía (el host), no por el nombre: un host renombrado
                // mientras corre se espera igual (hallazgo 6).
                estado_bloqueado.peticiones_agentes.corre_libre_en(host_id)
            }
        };
        if !sigue || Instant::now() >= limite {
            break;
        }
        tokio::select! {
            () = tokio::time::sleep(ESPERA_CORRIENDO) => {}
            () = cancelar.cancelled() => return,
        }
    }
    let datos = {
        let estado_bloqueado = estado.lock().await;
        datos_de_cierre(&estado_bloqueado, id, host_id)
    };
    let Some(datos) = datos else {
        return;
    };
    let comprobado = if datos.actividad {
        match comprobar_con_reintento(&estado, id, &datos, &semaforo, &cancelar).await {
            Some(comprobado) => Some(comprobado),
            None => return,
        }
    } else {
        None
    };
    let mut estado_bloqueado = estado.lock().await;
    let libres = &mut estado_bloqueado.libres_agentes;
    let Some(cierre) = libres.cierres.get_mut(&id) else {
        return;
    };
    let (desde, hasta, motivo) = (cierre.via.desde_epoca, cierre.fin_epoca, cierre.motivo);
    let modo_id = cierre.via.modo_id;
    let Some(host) = cierre.via.hosts.get_mut(&host_id) else {
        return;
    };
    // La contraseña se suelta tras la foto E de después.
    host.soltar_clave();
    let suelta = suelta_del_cierre(&datos, comprobado.as_ref(), modo_id);
    let mut resumen = resumen_de_host(host, comprobado.as_ref());
    if suelta.is_some() {
        resumen.retenida = true;
        if suelta.as_ref().is_some_and(|suelta| suelta.ptrace) {
            resumen.ptrace = Ptrace::Abierto;
        }
    }
    let reintentable =
        matches!(comprobado, Some(Err(_)) if datos.destino.is_ok()).then(|| Reintentable {
            nombre: datos.nombre.clone(),
            desde_epoca: desde,
            hasta_epoca: hasta,
            motivo,
            agentes: host.agentes.iter().cloned().collect(),
            foto_antes: datos.foto_antes.clone(),
            foto_e: datos.foto_e.clone(),
            procesos_desde: datos.procesos_desde,
            recuentos: host.recuentos,
            sudo_ventana: host.sudo_ventana,
            rutas_escritas: host.rutas_escritas.clone(),
            acciones: host.acciones.clone(),
            snippets: host.snippets.clone(),
            expira: Instant::now() + GUARDA_REINTENTABLE,
            en_curso: false,
        });
    cierre.resumenes.insert(host_id, resumen);
    if let Some(reintentable) = reintentable {
        libres.guardar_reintentable((modo_id, host_id), reintentable);
    }
    // Lo que no salió limpio sigue reteniendo la contraseña después del
    // resumen (L2 y L3); lo limpio deja como estaban las retenciones que la vía
    // hubiera heredado (su foto de antes no las ve).
    let guardar_retencion = suelta.is_some();
    if let Some(suelta) = suelta {
        libres.guardar_suelta(host_id, suelta, datos.heredada);
    }
    libres.marcar();
    let nombre = datos.nombre.clone();
    drop(estado_bloqueado);
    if guardar_retencion {
        guardar_retenciones(&estado, host_id, &nombre).await;
    }
}

/// El cierre de una vía (o de la parte de un host): difunde el estado antes de
/// nada (T40), cierra sus hosts en paralelo y termina con REGISTRO, los
/// ficheros y el resumen.
async fn tarea_cierre(estado: Estado, id: u64) {
    let (hosts, cancelar) = {
        let mut estado_bloqueado = estado.lock().await;
        difundir_libres(&mut estado_bloqueado, true);
        let libres = &estado_bloqueado.libres_agentes;
        let Some(cierre) = libres.cierres.get(&id) else {
            return;
        };
        let hosts: Vec<i64> = cierre.via.hosts.keys().copied().collect();
        (hosts, libres.cancelar.clone())
    };
    let mut tareas = JoinSet::new();
    for host_id in hosts {
        tareas.spawn(cerrar_host_del_cierre(Arc::clone(&estado), id, host_id));
    }
    while tareas.join_next().await.is_some() {}
    if cancelar.is_cancelled() {
        return;
    }
    terminar_cierre(&estado, id).await;
}

/// El texto de `agente_libre_cerrado` de una vía que no hizo nada.
fn detalle_sin_actividad(hosts: usize) -> String {
    format!("sin actividad · {hosts} hosts")
}

/// ¿Se le enseña a la persona? Una vía entera con hosts, siempre; la parte de
/// un host que dejó de estar cubierto, solo si hizo algo.
fn merece_ventana(cierre: &Cierre) -> bool {
    !cierre.via.hosts.is_empty()
        && (cierre.toda_la_via
            || cierre
                .resumenes
                .values()
                .any(|resumen| resumen.comprobacion != Comprobacion::Nada))
}

/// El `ResumenLibre` de un cierre, por nombre de host.
fn resumen_de_cierre(cierre: &Cierre, generado_epoca: i64) -> ResumenLibre {
    let mut hosts: Vec<ResumenHostLibre> = cierre.resumenes.values().cloned().collect();
    hosts.sort_by(|a, b| a.host.cmp(&b.host).then(a.host_id.cmp(&b.host_id)));
    let agentes: BTreeSet<String> = cierre
        .via
        .hosts
        .values()
        .flat_map(|host| host.agentes.iter().cloned())
        .collect();
    ResumenLibre {
        modo_id: cierre.via.modo_id,
        desde_epoca: cierre.via.desde_epoca,
        hasta_epoca: cierre.fin_epoca,
        motivo: cierre.motivo,
        agentes: agentes.into_iter().take(MAX_AGENTES_RESUMEN).collect(),
        hosts,
        generado_epoca,
    }
}

/// Lo más que ocupa codificado un `ResumenLibre`, con margen bajo la línea
/// máxima del protocolo (lo que no cabe va en otro del mismo modo).
const MAX_RESUMEN_BYTES: usize = crate::protocolo::LINEA_MAXIMA - 512 * 1024;

/// Lo que ocupa algo codificado en JSON (lo que no se codifica, el máximo).
fn bytes_codificados<T: serde::Serialize>(valor: &T) -> usize {
    serde_json::to_vec(valor).map_or(usize::MAX, |bytes| bytes.len())
}

/// Un resumen de host que no cabe solo en `tope` (no pasa con los topes de
/// `foto.rs`, que dan unas decenas de KB por host): se quedan las cuentas y se
/// quitan las listas, que se suman a sus «y N más» donde los hay. REGISTRO ya
/// lo tiene entero.
fn recortar_host(mut host: ResumenHostLibre, tope: usize) -> ResumenHostLibre {
    if bytes_codificados(&host) <= tope {
        return host;
    }
    let cambios = u32::try_from(host.cambios.len()).unwrap_or(u32::MAX);
    host.cambios_mas = host.cambios_mas.saturating_add(cambios);
    host.cambios.clear();
    let procesos = u32::try_from(host.procesos.len()).unwrap_or(u32::MAX);
    host.procesos_mas = host.procesos_mas.saturating_add(procesos);
    host.procesos.clear();
    if bytes_codificados(&host) > tope {
        host.rutas_escritas.clear();
        host.acciones.clear();
        host.snippets.clear();
    }
    host
}

/// Reparte un resumen que no cabe en `tope` bytes codificado en varios del
/// mismo modo (hallazgo 5): los hosts en rojo primero, y cada parte con su
/// propia hora de armado (la anterior más uno: la ventana descarta uno ya
/// visto por modo y hora, y une los del mismo modo). Lo que cabe sale tal cual.
fn partes_de_resumen(resumen: ResumenLibre, tope: usize) -> Vec<ResumenLibre> {
    if bytes_codificados(&resumen) <= tope {
        return vec![resumen];
    }
    let mut hosts = resumen.hosts;
    hosts.sort_by_key(|host| !host.en_rojo);
    let base = ResumenLibre {
        hosts: Vec::new(),
        ..resumen
    };
    // Lo fijo de cada parte, y una coma por host.
    let fijo = bytes_codificados(&base);
    let mut partes: Vec<Vec<ResumenHostLibre>> = Vec::new();
    let mut actual = Vec::new();
    let mut ocupado = fijo;
    for host in hosts {
        let host = recortar_host(host, tope.saturating_sub(fijo + 1));
        let peso = bytes_codificados(&host).saturating_add(1);
        if !actual.is_empty() && ocupado.saturating_add(peso) > tope {
            partes.push(std::mem::take(&mut actual));
            ocupado = fijo;
        }
        ocupado = ocupado.saturating_add(peso);
        actual.push(host);
    }
    if !actual.is_empty() || partes.is_empty() {
        partes.push(actual);
    }
    partes
        .into_iter()
        .zip(0_i64..)
        .map(|(hosts, indice)| ResumenLibre {
            hosts,
            generado_epoca: base.generado_epoca.saturating_add(indice),
            ..base.clone()
        })
        .collect()
}

/// Manda un resumen a las ventanas de la TUI o, si no hay ninguna, lo guarda
/// hasta que llegue una (una orden de línea de órdenes no se lo lleva). Si no
/// cabe en un mensaje, en varios del mismo modo ([`partes_de_resumen`]).
fn entregar_resumen(estado: &mut EstadoServidor, resumen: ResumenLibre) {
    let partes = partes_de_resumen(resumen, MAX_RESUMEN_BYTES);
    let interactivas: Vec<_> = estado
        .clientes
        .values()
        .filter(|cliente| cliente.interactiva)
        .collect();
    if interactivas.is_empty() {
        for parte in partes {
            estado.libres_agentes.guardar_resumen(parte);
        }
        return;
    }
    for cliente in interactivas {
        for parte in &partes {
            difusion::enviar(cliente, MensajeServidor::ResumenLibre(parte.clone()));
        }
    }
}

/// Termina un cierre: REGISTRO (una fila por host con actividad o lecturas, o
/// una «sin actividad» si la vía no hizo nada), la barrera, los ficheros de sus
/// hosts borrados (uno a uno, nunca en bloque) y el resumen.
async fn terminar_cierre(estado: &Estado, id: u64) {
    let (borrados, escritos) = {
        let mut estado_bloqueado = estado.lock().await;
        let bd = estado_bloqueado.bd.clone();
        let dir = dir_ficheros(&estado_bloqueado.rutas);
        let libres = &mut estado_bloqueado.libres_agentes;
        let Some(cierre) = libres.cierres.get(&id) else {
            return;
        };
        let mut alguna = false;
        for (host_id, resumen) in &cierre.resumenes {
            if resumen.comprobacion == Comprobacion::Nada {
                continue;
            }
            alguna = true;
            let sin_comprobar = matches!(resumen.comprobacion, Comprobacion::SinComprobar { .. });
            let _ = bd.send(OrdenBd::Anotar {
                tipo: crate::registro::AGENTE_LIBRE_CERRADO.to_string(),
                host_id: libres.inventario.contains_key(host_id).then_some(*host_id),
                identidad_id: None,
                detalle: foto::detalle_registro_cerrado(resumen),
                resultado: if sin_comprobar {
                    ResultadoRegistro::Error
                } else {
                    ResultadoRegistro::Ok
                },
            });
        }
        if !alguna && cierre.toda_la_via {
            let _ = bd.send(OrdenBd::Anotar {
                tipo: crate::registro::AGENTE_LIBRE_CERRADO.to_string(),
                host_id: None,
                identidad_id: None,
                detalle: detalle_sin_actividad(cierre.via.hosts.len()),
                resultado: ResultadoRegistro::Ok,
            });
        }
        let con_fichero: Vec<RefLibre> = cierre
            .via
            .hosts
            .values()
            .filter(|host| host.con_fichero)
            .map(|host| RefLibre {
                modo_id: cierre.via.modo_id,
                host_id: host.host_id,
            })
            .collect();
        // Desde aquí sus ficheros ya no se reescriben (ni la revisión ni el
        // apagado): el borrado no puede quedar detrás de un volcado.
        if let Some(cierre) = libres.cierres.get_mut(&id) {
            cierre.terminando = true;
            for host in cierre.via.hosts.values_mut() {
                host.sucio = false;
            }
        }
        let libres_de_borrar: Vec<RefLibre> = con_fichero
            .into_iter()
            .filter(|libre| !libres.fichero_en_uso(*libre, id))
            .collect();
        let borrados: Vec<Borrado> = libres_de_borrar
            .into_iter()
            .map(|libre| libres.borrado(libre, &dir))
            .collect();
        (borrados, Arc::clone(&libres.escritos))
    };
    super::confirmar_escritura(estado).await;
    if !borrados.is_empty() {
        let _ = tokio::task::spawn_blocking(move || {
            for borrado in &borrados {
                borrar_fichero(&escritos, borrado);
            }
        })
        .await;
    }
    {
        let mut estado_bloqueado = estado.lock().await;
        let Some(cierre) = estado_bloqueado.libres_agentes.cierres.remove(&id) else {
            return;
        };
        if merece_ventana(&cierre) {
            let resumen = resumen_de_cierre(&cierre, crate::modelo::fecha_ahora_epoca());
            entregar_resumen(&mut estado_bloqueado, resumen);
        }
        estado_bloqueado.libres_agentes.marcar();
    }
    // Los hosts que se soltaron pueden volver a una vía.
    pedir_relectura(estado);
}

// ------------------------------------------- mensajes de las ventanas (v12)

/// Contesta a una ventana con un `Error` de su petición.
async fn contestar_error(estado: &Estado, cliente_id: u32, peticion_id: u64, mensaje: &str) {
    let estado_bloqueado = estado.lock().await;
    if let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) {
        difusion::enviar(
            cliente,
            MensajeServidor::Error {
                mensaje: mensaje.to_string(),
                peticion_id: Some(peticion_id),
            },
        );
    }
}

/// `PrepararLibre` (en su propia tarea): prepara los hosts (los 32 primeros, 16
/// a la vez y 10 s por host para todo, sin diálogos, con la ventana de
/// solicitante para el llavero), los clasifica con [`clasificar_preparacion`]
/// (con las verificaciones previas de la base: esos no se preparan), guarda lo
/// preparado 10 min por host y contesta `LibrePreparado` **solo a esa
/// ventana**. No cambia nada en los hosts.
pub(super) async fn preparar_libre(
    estado: &Estado,
    cliente_id: u32,
    peticion_id: u64,
    hosts: Vec<i64>,
) {
    let leido = super::puerta::leer_propia(estado, |almacen| {
        let hosts = almacen.listar_hosts()?;
        let con_verificaciones: HashSet<i64> = almacen
            .verificaciones_por_host()?
            .into_iter()
            .filter(|(_, verificaciones)| verificaciones.alguna_activa())
            .map(|(host_id, _)| host_id)
            .collect();
        Ok((hosts, con_verificaciones))
    })
    .await;
    let (inventario, con_verificaciones) = match leido {
        Ok(leido) => leido,
        Err(error) => {
            warn!("la vía libre no pudo leer el inventario para prepararse: {error:#}");
            contestar_error(
                estado,
                cliente_id,
                peticion_id,
                "MAGI no pudo leer su base de datos para preparar la vía libre.",
            )
            .await;
            return;
        }
    };
    let mapa: Arc<HashMap<i64, Host>> =
        Arc::new(inventario.into_iter().map(|host| (host.id, host)).collect());
    let ids = hosts_a_preparar(&hosts, &mapa);
    let mut filas: Vec<Option<HostPreparado>> = vec![None; ids.len()];
    let mut tareas = JoinSet::new();
    let mut a_preparar = 0;
    for (indice, host_id) in ids.iter().enumerate() {
        let Some(host) = mapa.get(host_id) else {
            continue;
        };
        if con_verificaciones.contains(host_id) {
            filas[indice] = Some(clasificar_preparacion(
                *host_id,
                &host.nombre,
                true,
                &Err("no se prepara: tiene verificaciones previas".to_string()),
            ));
            continue;
        }
        if a_preparar >= MAX_PREPARAR {
            let mut fila = clasificar_preparacion(
                *host_id,
                &host.nombre,
                false,
                &Err("más de 32 hosts: se prepara en su primera acción".to_string()),
            );
            fila.texto = "se prepara en su primera acción".to_string();
            filas[indice] = Some(fila);
            continue;
        }
        a_preparar += 1;
        let estado = Arc::clone(estado);
        let mapa = Arc::clone(&mapa);
        let host = host.clone();
        tareas.spawn(async move {
            let preparado = preparar_compartido(&estado, &host, &mapa, Some(cliente_id)).await;
            (indice, preparado.fila)
        });
    }
    while let Some(hecho) = tareas.join_next().await {
        if let Ok((indice, fila)) = hecho {
            filas[indice] = Some(fila);
        }
    }
    let filas: Vec<HostPreparado> = filas.into_iter().flatten().collect();
    let estado_bloqueado = estado.lock().await;
    if let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) {
        difusion::enviar(
            cliente,
            MensajeServidor::LibrePreparado {
                peticion_id,
                hosts: filas,
            },
        );
    }
}

/// `AceptarLibre`: acepta un host suspendido (un rojo) con `Ctrl+K`; pasa a
/// abierta. Las peticiones pendientes siguen pendientes (§7.12). Contesta
/// `LibreAceptada` (también si ya estaba abierta). Los rojos marcados al abrir
/// llegan justo detrás del `ModosCambiados` que abre la vía, que se relee en
/// otra tarea: si ninguna vía tiene aún el host, la aceptación queda pendiente
/// (la adopción de un rojo con lo preparado lo deja abierto) y se espera, sin
/// el estado bloqueado y con [`PLAZO_ACEPTAR`], a las conciliaciones (pide una
/// relectura propia, que ve lo que la ventana escribió).
pub(super) async fn aceptar(estado: &Estado, cliente_id: u32, peticion_id: u64, host_id: i64) {
    let limite = Instant::now() + PLAZO_ACEPTAR;
    let mut receptor = estado.lock().await.libres_agentes.conciliado.subscribe();
    receptor.borrow_and_update();
    let mut releido = false;
    let mensaje = loop {
        let paso = {
            let mut estado_bloqueado = estado.lock().await;
            estado_bloqueado
                .libres_agentes
                .aceptar_host(host_id, limite)
        };
        match paso {
            Aceptacion::Aceptada | Aceptacion::YaAbierta => {
                break MensajeServidor::LibreAceptada {
                    peticion_id,
                    host_id,
                };
            }
            Aceptacion::NoSuspendida(motivo) => {
                break MensajeServidor::Error {
                    mensaje: motivo.to_string(),
                    peticion_id: Some(peticion_id),
                };
            }
            Aceptacion::Pendiente => {
                if !releido {
                    releido = true;
                    pedir_relectura(estado);
                }
                let quedan = limite.saturating_duration_since(Instant::now());
                let cambio = tokio::time::timeout(quedan, receptor.changed()).await;
                if !matches!(cambio, Ok(Ok(()))) {
                    estado
                        .lock()
                        .await
                        .libres_agentes
                        .aceptaciones
                        .remove(&host_id);
                    break MensajeServidor::Error {
                        mensaje: "ese host no tiene una vía libre suspendida que aceptar"
                            .to_string(),
                        peticion_id: Some(peticion_id),
                    };
                }
            }
        }
    };
    let estado_bloqueado = estado.lock().await;
    if let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) {
        difusion::enviar(cliente, mensaje);
    }
}

/// `OlvidarSudoLibre` (`s` en el panel): olvida el permiso y la contraseña de
/// sudo del host y contesta `SudoLibreOlvidado` (también si no tenía).
pub(super) async fn olvidar_sudo(estado: &Estado, cliente_id: u32, peticion_id: u64, host_id: i64) {
    let mut estado_bloqueado = estado.lock().await;
    estado_bloqueado.libres_agentes.olvidar_clave(host_id);
    difundir_libres(&mut estado_bloqueado, true);
    if let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) {
        difusion::enviar(
            cliente,
            MensajeServidor::SudoLibreOlvidado {
                peticion_id,
                host_id,
            },
        );
    }
}

// ------------------------------------------------ retención de sudo (v13)

/// Lo que se calculó para el aviso SUDO RETENIDO de un host.
#[derive(Debug, Clone)]
struct AvisoCalculado {
    motivo: String,
    lineas: Vec<String>,
    sin_respuesta: bool,
    cambios: u32,
    procesos: u32,
    ptrace: bool,
    /// La foto salió limpia y nada es por ptrace: se puede liberar sola.
    limpia: bool,
}

/// Recoge las retenciones sueltas del host (clonadas) y su nombre.
async fn retenciones_de(estado: &Estado, host_id: i64) -> (String, Vec<RetenidaSuelta>, bool) {
    let estado_bloqueado = estado.lock().await;
    let libres = &estado_bloqueado.libres_agentes;
    let nombre = libres
        .inventario
        .get(&host_id)
        .map(|host| host.nombre.clone())
        .unwrap_or_else(|| format!("host #{host_id}"));
    let lista = libres.sueltas.get(&host_id).cloned().unwrap_or_default();
    let via_abierta = libres.hay_via(host_id);
    (nombre, lista, via_abierta)
}

fn error_via_sigue_abierta(host: &str) -> String {
    format!(
        "la vía libre de {host} sigue abierta o cerrándose: el sudo se libera desde la \
         aprobación de agentes, no con SUDO RETENIDO"
    )
}

fn clase_en_texto(clase: crate::agentes::foto::ClaseCambio) -> &'static str {
    match clase {
        crate::agentes::foto::ClaseCambio::Nuevo => "nuevo",
        crate::agentes::foto::ClaseCambio::Cambiado => "cambió",
        crate::agentes::foto::ClaseCambio::Borrado => "borrado",
    }
}

#[allow(clippy::too_many_arguments)]
async fn calcular_aviso_retencion(
    estado: &Estado,
    cliente_id: u32,
    host_id: i64,
    host_nombre: &str,
    retenciones: &[RetenidaSuelta],
) -> AvisoCalculado {
    let (host, hosts, solicitante, marca) = {
        let mut estado_bloqueado = estado.lock().await;
        let marca = marca_de_procesos_de_pruebas(&estado_bloqueado.rutas);
        let libres = &mut estado_bloqueado.libres_agentes;
        let host = libres.inventario.get(&host_id).cloned();
        let hosts = HashMap::clone(&libres.inventario);
        let solicitante = Some(cliente_id);
        (host, hosts, solicitante, marca)
    };
    let motivo = retenciones
        .iter()
        .min_by_key(|una| (una.desde_epoca, una.motivo.clone()))
        .map_or_else(|| "recuperada".to_string(), |una| una.motivo.clone());
    let ptrace = retenciones.iter().any(|una| una.ptrace);
    let Some(host) = host else {
        return AvisoCalculado {
            motivo,
            lineas: vec![format!(
                "No se pudo mirar {host_nombre} ahora: si liberas, lo haces sin saber qué cambió"
            )],
            sin_respuesta: true,
            cambios: 0,
            procesos: 0,
            ptrace,
            limpia: false,
        };
    };
    let destino = DestinoLibre {
        host,
        hosts,
        solicitante,
    };
    let desde = if retenciones
        .iter()
        .all(|retenida| retenida.procesos_desde.is_some())
    {
        retenciones
            .iter()
            .filter_map(|retenida| retenida.procesos_desde)
            .min()
    } else {
        None
    };
    let tomada =
        puerta_exec::tomar_foto(estado, &destino, grupos_antes_de_la_clave(desde), desde).await;
    let (rapida, procesos) = match tomada {
        Ok((rapida, procesos)) => (
            rapida,
            filtrar_procesos_de_pruebas(marca.as_deref(), desde, procesos),
        ),
        Err(_) => {
            return AvisoCalculado {
                motivo,
                lineas: vec![format!(
                    "No se pudo mirar {host_nombre} ahora: si liberas, lo haces sin saber qué cambió"
                )],
                sin_respuesta: true,
                cambios: 0,
                procesos: 0,
                ptrace,
                limpia: false,
            };
        }
    };
    let mut lineas: Vec<String> = Vec::new();
    let mut cambios = 0u32;
    let mut procesos_vistos: Vec<crate::agentes::foto::ProcesoVivo> = Vec::new();
    let mut procesos_mas = 0u32;
    let mut procesos_sin_comprobar = false;
    let mut cambios_vistos: std::collections::BTreeSet<(String, String)> =
        std::collections::BTreeSet::new();
    for retenida in retenciones {
        let aviso = match arranque_sin_cambios(
            retenida.base.as_deref(),
            &retenida.aceptados,
            &rapida,
            procesos.as_ref(),
        ) {
            Ok(()) => continue,
            Err(aviso) => aviso,
        };
        if aviso.sin_foto_de_antes {
            let linea = "⚠ sin foto de antes: no se pudo comparar".to_string();
            if !lineas.contains(&linea) {
                lineas.push(linea);
            }
        }
        if aviso.no_comprobado {
            let linea = "⚠ algún grupo de la foto quedó sin comprobar".to_string();
            if !lineas.contains(&linea) {
                lineas.push(linea);
            }
        }
        for cambio in &aviso.cambios {
            let clave = (format!("{:?}", cambio.clase), cambio.ruta.clone());
            if cambios_vistos.insert(clave) {
                lineas.push(format!(
                    "⚠ {}   {}",
                    clase_en_texto(cambio.clase),
                    cambio.ruta
                ));
                cambios = cambios.saturating_add(1);
            }
        }
        if aviso.mas > 0 {
            lineas.push(format!("y {} cambios más", aviso.mas));
            cambios = cambios.saturating_add(aviso.mas);
        }
        for proceso in &aviso.procesos {
            if !procesos_vistos.iter().any(|visto| visto.pid == proceso.pid) {
                procesos_vistos.push(proceso.clone());
            }
        }
        procesos_mas = procesos_mas.max(aviso.procesos_mas);
        procesos_sin_comprobar |= aviso.procesos_sin_comprobar;
    }
    let mostrados = procesos_vistos.len().min(foto::MAX_PROCESOS_RESUMEN);
    if mostrados > 0 {
        lineas.push("PROCESOS VIVOS DESDE LA VÍA LIBRE".to_string());
        for proceso in procesos_vistos.iter().take(mostrados) {
            let hora = proceso
                .inicio_epoca
                .and_then(|epoca| chrono::DateTime::from_timestamp(epoca, 0))
                .map(|fecha| {
                    fecha
                        .with_timezone(&chrono::Local)
                        .format("%H:%M")
                        .to_string()
                })
                .unwrap_or_else(|| "--:--".to_string());
            lineas.push(format!(
                "  {:>6}  {}  {}",
                proceso.pid, hora, proceso.argumentos
            ));
        }
    }
    let extra = u32::try_from(procesos_vistos.len().saturating_sub(mostrados)).unwrap_or(u32::MAX);
    procesos_mas = procesos_mas.saturating_add(extra);
    if procesos_mas > 0 {
        lineas.push(format!("y {procesos_mas} procesos más"));
    }
    if procesos_sin_comprobar {
        lineas.push("procesos sin comprobar".to_string());
    }
    if ptrace {
        lineas.push(LINEA_PTRACE_RETENIDA.to_string());
    }
    let limpia = !ptrace && lineas.is_empty();
    AvisoCalculado {
        motivo,
        lineas,
        sin_respuesta: false,
        cambios,
        procesos: u32::try_from(mostrados)
            .unwrap_or(u32::MAX)
            .saturating_add(procesos_mas),
        ptrace,
        limpia,
    }
}

#[allow(clippy::too_many_arguments)]
async fn enviar_aviso_retencion(
    estado: &Estado,
    cliente_id: u32,
    peticion_id: u64,
    host_id: i64,
    host: &str,
    aviso_n: u64,
    motivo: &str,
    lineas: Vec<String>,
    sin_respuesta: bool,
) {
    let estado_bloqueado = estado.lock().await;
    if let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) {
        difusion::enviar(
            cliente,
            MensajeServidor::AvisoRetencion {
                peticion_id,
                host_id,
                host: host.to_string(),
                aviso_n,
                motivo: motivo.to_string(),
                lineas,
                sin_respuesta,
            },
        );
    }
}

fn detalle_liberacion(host: &str, calculado: &AvisoCalculado, por: &str) -> String {
    format!(
        "motivo {} · {} cambios · {} procesos · ptrace {} · sin_respuesta {} · por {} · host «{}»",
        calculado.motivo,
        calculado.cambios,
        calculado.procesos,
        if calculado.ptrace { "si" } else { "no" },
        if calculado.sin_respuesta { "si" } else { "no" },
        por,
        host
    )
}

/// Anota la liberación de la retención en REGISTRO (Fase 18c).
async fn anotar_liberacion(estado: &Estado, host_id: i64, detalle: &str) {
    let bd = estado.lock().await.bd.clone();
    let _ = bd.send(OrdenBd::Anotar {
        tipo: crate::registro::SUDO_RETENCION_LIBERADA.to_string(),
        host_id: Some(host_id),
        identidad_id: None,
        detalle: detalle.to_string(),
        resultado: ResultadoRegistro::Ok,
    });
    super::confirmar_escritura(estado).await;
}

#[allow(clippy::too_many_arguments)]
async fn anotar_liberacion_simple(
    estado: &Estado,
    host_id: i64,
    host: &str,
    motivo: &str,
    cambios: u32,
    procesos: u32,
    ptrace: bool,
    sin_respuesta: bool,
    por: &str,
) {
    let detalle = format!(
        "motivo {} · {} cambios · {} procesos · ptrace {} · sin_respuesta {} · por {} · host «{}»",
        motivo,
        cambios,
        procesos,
        if ptrace { "si" } else { "no" },
        if sin_respuesta { "si" } else { "no" },
        por,
        host
    );
    anotar_liberacion(estado, host_id, &detalle).await;
}

async fn liberar_retencion_autorizada(
    estado: &Estado,
    host_id: i64,
    host_nombre: &str,
    calculado: AvisoCalculado,
    por: &str,
) {
    {
        let mut estado_bloqueado = estado.lock().await;
        estado_bloqueado.libres_agentes.quitar_retenciones(host_id);
        estado_bloqueado.libres_agentes.marcar();
    }
    guardar_retenciones(estado, host_id, host_nombre).await;
    anotar_liberacion(
        estado,
        host_id,
        &detalle_liberacion(host_nombre, &calculado, por),
    )
    .await;
    let mut estado_bloqueado = estado.lock().await;
    difundir_libres(&mut estado_bloqueado, true);
}

/// `PedirAvisoRetencion` (Fase 18c): con el cerrojo de sudo de escritura, mira
/// el host con una foto rápida con procesos, compara con la base de sus
/// retenciones y contesta `AvisoRetencion` (o `RetencionLiberada` si la foto
/// limpia la libera sola).
pub(super) async fn pedir_aviso_retencion(
    estado: &Estado,
    cliente_id: u32,
    peticion_id: u64,
    host_id: i64,
) {
    let (host_nombre, lista, via_abierta) = retenciones_de(estado, host_id).await;
    if via_abierta {
        contestar_error(
            estado,
            cliente_id,
            peticion_id,
            &error_via_sigue_abierta(&host_nombre),
        )
        .await;
        return;
    }
    if lista.is_empty() {
        contestar_error(
            estado,
            cliente_id,
            peticion_id,
            &format!("ya no hay sudo retenido en {host_nombre}"),
        )
        .await;
        return;
    }
    let guarda = match turno_escritura_servicios(estado, host_id, &host_nombre).await {
        Ok(guarda) => guarda,
        Err(_) => {
            enviar_aviso_retencion(
                estado,
                cliente_id,
                peticion_id,
                host_id,
                &host_nombre,
                0,
                "ocupado",
                vec![MENSAJE_PLAZO_ESPERA.to_string()],
                false,
            )
            .await;
            return;
        }
    };
    let (host_nombre, lista, via_abierta) = retenciones_de(estado, host_id).await;
    if via_abierta {
        drop(guarda);
        contestar_error(
            estado,
            cliente_id,
            peticion_id,
            &error_via_sigue_abierta(&host_nombre),
        )
        .await;
        return;
    }
    if lista.is_empty() {
        drop(guarda);
        contestar_error(
            estado,
            cliente_id,
            peticion_id,
            &format!("ya no hay sudo retenido en {host_nombre}"),
        )
        .await;
        return;
    }
    let calculado =
        calcular_aviso_retencion(estado, cliente_id, host_id, &host_nombre, &lista).await;
    if calculado.limpia {
        liberar_retencion_autorizada(estado, host_id, &host_nombre, calculado, "foto_limpia").await;
        drop(guarda);
        let estado_bloqueado = estado.lock().await;
        if let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) {
            difusion::enviar(
                cliente,
                MensajeServidor::RetencionLiberada {
                    peticion_id,
                    host_id,
                    host: host_nombre,
                },
            );
        }
        return;
    }
    let (n, motivo) = {
        let mut estado_bloqueado = estado.lock().await;
        let libres = &mut estado_bloqueado.libres_agentes;
        let n = libres.nuevo_aviso_retencion(
            host_id,
            calculado.motivo.clone(),
            calculado.lineas.clone(),
            calculado.sin_respuesta,
        );
        libres.marcar();
        (n, calculado.motivo.clone())
    };
    drop(guarda);
    enviar_aviso_retencion(
        estado,
        cliente_id,
        peticion_id,
        host_id,
        &host_nombre,
        n,
        &motivo,
        calculado.lineas,
        calculado.sin_respuesta,
    )
    .await;
}

/// `LiberarRetencion` (Fase 18c): solo libera si el `aviso_n` es el vigente y
/// la foto vuelve a dar lo mismo; si cambió algo, manda el aviso nuevo sin
/// liberar. La ventana ya vio el aviso entero (`Ctrl+K`).
pub(super) async fn liberar_retencion(
    estado: &Estado,
    cliente_id: u32,
    peticion_id: u64,
    host_id: i64,
    aviso_n: u64,
) {
    // El `por` de REGISTRO se deduce del rango de la petición: Servicios usa
    // el suyo (2^45), la vista el de la vista Agentes (2^50 + 2^44) y el panel
    // su subrango propio (Fase 18c); cualquier otro es la vista.
    let por = if (crate::protocolo::RANGO_SERVICIOS..crate::protocolo::RANGO_ESCRITORIOS)
        .contains(&peticion_id)
    {
        "servicios"
    } else if (crate::app::agentes::RANGO_PANEL_RETENCION
        ..crate::app::agentes::RANGO_PANEL_RETENCION + (1 << 43))
        .contains(&peticion_id)
    {
        "panel"
    } else {
        "vista"
    };
    let (host_nombre, lista, via_abierta) = retenciones_de(estado, host_id).await;
    if via_abierta {
        contestar_error(
            estado,
            cliente_id,
            peticion_id,
            &error_via_sigue_abierta(&host_nombre),
        )
        .await;
        return;
    }
    if lista.is_empty() {
        contestar_error(
            estado,
            cliente_id,
            peticion_id,
            &format!("ya no hay sudo retenido en {host_nombre}"),
        )
        .await;
        return;
    }
    let guarda = match turno_escritura_servicios(estado, host_id, &host_nombre).await {
        Ok(guarda) => guarda,
        Err(_) => {
            enviar_aviso_retencion(
                estado,
                cliente_id,
                peticion_id,
                host_id,
                &host_nombre,
                0,
                "ocupado",
                vec![MENSAJE_PLAZO_ESPERA.to_string()],
                false,
            )
            .await;
            return;
        }
    };
    let (host_nombre, lista, via_abierta, vigente) = {
        let estado_bloqueado = estado.lock().await;
        let libres = &estado_bloqueado.libres_agentes;
        (
            libres
                .inventario
                .get(&host_id)
                .map(|host| host.nombre.clone())
                .unwrap_or_else(|| host_nombre.clone()),
            libres.sueltas.get(&host_id).cloned().unwrap_or_default(),
            libres.hay_via(host_id),
            libres.avisos_retencion.get(&host_id).cloned(),
        )
    };
    if via_abierta {
        drop(guarda);
        contestar_error(
            estado,
            cliente_id,
            peticion_id,
            &error_via_sigue_abierta(&host_nombre),
        )
        .await;
        return;
    }
    if lista.is_empty() {
        drop(guarda);
        contestar_error(
            estado,
            cliente_id,
            peticion_id,
            &format!("ya no hay sudo retenido en {host_nombre}"),
        )
        .await;
        return;
    }
    let calculado =
        calcular_aviso_retencion(estado, cliente_id, host_id, &host_nombre, &lista).await;
    let mismo = vigente
        .as_ref()
        .is_some_and(|guardado| guardado.n == aviso_n);
    let sin_cambios = match &vigente {
        Some(guardado) => {
            guardado.motivo == calculado.motivo
                && guardado.lineas == calculado.lineas
                && guardado.sin_respuesta == calculado.sin_respuesta
        }
        None => false,
    };
    if mismo && sin_cambios {
        liberar_retencion_autorizada(estado, host_id, &host_nombre, calculado, por).await;
        drop(guarda);
        let estado_bloqueado = estado.lock().await;
        if let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) {
            difusion::enviar(
                cliente,
                MensajeServidor::RetencionLiberada {
                    peticion_id,
                    host_id,
                    host: host_nombre,
                },
            );
        }
        return;
    }
    if mismo && !sin_cambios && calculado.limpia {
        liberar_retencion_autorizada(estado, host_id, &host_nombre, calculado, "foto_limpia").await;
        drop(guarda);
        let estado_bloqueado = estado.lock().await;
        if let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) {
            difusion::enviar(
                cliente,
                MensajeServidor::RetencionLiberada {
                    peticion_id,
                    host_id,
                    host: host_nombre,
                },
            );
        }
        return;
    }
    // Cambió algo (o el aviso pedido no era el vigente): nuevo aviso, sin
    // liberar.
    let (n, motivo) = {
        let mut estado_bloqueado = estado.lock().await;
        let libres = &mut estado_bloqueado.libres_agentes;
        let n = libres.nuevo_aviso_retencion(
            host_id,
            calculado.motivo.clone(),
            calculado.lineas.clone(),
            calculado.sin_respuesta,
        );
        libres.marcar();
        (n, calculado.motivo.clone())
    };
    drop(guarda);
    enviar_aviso_retencion(
        estado,
        cliente_id,
        peticion_id,
        host_id,
        &host_nombre,
        n,
        &motivo,
        calculado.lineas,
        calculado.sin_respuesta,
    )
    .await;
}

/// `ReintentarComprobacion` (en su propia tarea): vuelve a mirar un host «sin
/// comprobar» de una vía libre acabada (con la foto de antes guardada una hora)
/// y, si sale, anota otra fila `agente_libre_cerrado` (REGISTRO no se edita) y
/// manda un `ResumenLibre` nuevo con ese host a las ventanas de la TUI. Si no,
/// `Error` a la ventana que lo pidió (y se puede volver a intentar).
pub(super) async fn reintentar(
    estado: &Estado,
    cliente_id: u32,
    peticion_id: u64,
    modo_id: i64,
    host_id: i64,
) {
    let clave = (modo_id, host_id);
    let preparado = {
        let mut estado_bloqueado = estado.lock().await;
        let solicitante = solicitante_mcp(&estado_bloqueado);
        let libres = &mut estado_bloqueado.libres_agentes;
        let inventario = Arc::clone(&libres.inventario);
        match libres.reintentables.get_mut(&clave) {
            Some(guardado) if !guardado.en_curso => {
                guardado.en_curso = true;
                let destino = inventario
                    .get(&host_id)
                    .filter(|host| host.tipo.es_ssh())
                    .map(|host| DestinoLibre {
                        host: host.clone(),
                        hosts: HashMap::clone(&inventario),
                        solicitante,
                    });
                Some((guardado.clone(), destino))
            }
            _ => None,
        }
    };
    let Some((guardado, destino)) = preparado else {
        contestar_error(
            estado,
            cliente_id,
            peticion_id,
            "No hay nada que volver a comprobar de ese host (ya se comprobó, ya pasó una hora o \
             se está comprobando).",
        )
        .await;
        return;
    };
    let resultado = match &destino {
        Some(destino) => {
            comprobar(
                estado,
                destino,
                &guardado.foto_antes,
                guardado.foto_e.as_ref(),
                None,
                guardado.procesos_desde,
                None,
            )
            .await
        }
        None => Err(SIN_INVENTARIO.to_string()),
    };
    let comprobado = match resultado {
        Ok(comprobado) => comprobado,
        Err(motivo) => {
            if let Some(guardado) = estado
                .lock()
                .await
                .libres_agentes
                .reintentables
                .get_mut(&clave)
            {
                guardado.en_curso = false;
            }
            contestar_error(
                estado,
                cliente_id,
                peticion_id,
                &format!(
                    "No se pudo volver a comprobar {}: {}",
                    guardado.nombre,
                    recortar_bytes(&motivo, 512)
                ),
            )
            .await;
            return;
        }
    };
    let mut host = HostLibre::nuevo(host_id, guardado.nombre.clone());
    host.recuentos = guardado.recuentos;
    host.sudo_ventana = guardado.sudo_ventana;
    host.rutas_escritas.clone_from(&guardado.rutas_escritas);
    host.acciones.clone_from(&guardado.acciones);
    host.snippets.clone_from(&guardado.snippets);
    let comprobado: Comprobado = Ok(comprobado);
    let limpio = cierre_limpio(&comprobado);
    let resumen_host = resumen_de_host(&host, Some(&comprobado));
    {
        let estado_bloqueado = estado.lock().await;
        let _ = estado_bloqueado.bd.send(OrdenBd::Anotar {
            tipo: crate::registro::AGENTE_LIBRE_CERRADO.to_string(),
            host_id: Some(host_id),
            identidad_id: None,
            detalle: foto::detalle_registro_cerrado(&resumen_host),
            resultado: ResultadoRegistro::Ok,
        });
    }
    super::confirmar_escritura(estado).await;
    let resumen = ResumenLibre {
        modo_id,
        desde_epoca: guardado.desde_epoca,
        hasta_epoca: guardado.hasta_epoca,
        motivo: guardado.motivo,
        agentes: guardado.agentes.clone(),
        hosts: vec![resumen_host],
        generado_epoca: crate::modelo::fecha_ahora_epoca(),
    };
    let mut estado_bloqueado = estado.lock().await;
    let libres = &mut estado_bloqueado.libres_agentes;
    libres.reintentables.remove(&clave);
    // Si salió limpio, la retención que dejó ese «sin comprobar» se quita
    // (L3); si no, sigue (con la base de antes de esa vía).
    let (quito_retencion, motivo_quitado) = if limpio {
        let motivo = libres
            .retencion_corta(host_id)
            .map(|(motivo, _, _)| motivo)
            .unwrap_or_else(|| "recuperada".to_string());
        let mut cambio = false;
        if let Some(lista) = libres.sueltas.get_mut(&host_id) {
            let antes_len = lista.len();
            lista.retain(|suelta| suelta.por_r != Some(modo_id) || suelta.ptrace);
            if lista.len() != antes_len {
                cambio = true;
                libres.avisos_retencion.remove(&host_id);
            }
            if lista.is_empty() {
                libres.sueltas.remove(&host_id);
            }
        }
        (cambio, motivo)
    } else {
        (false, String::new())
    };
    if quito_retencion {
        libres.marcar();
    }
    let pide_interactiva = estado_bloqueado
        .clientes
        .get(&cliente_id)
        .is_some_and(|cliente| cliente.interactiva);
    if !pide_interactiva {
        if let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) {
            difusion::enviar(cliente, MensajeServidor::ResumenLibre(resumen.clone()));
        }
    }
    entregar_resumen(&mut estado_bloqueado, resumen);
    let nombre = guardado.nombre.clone();
    drop(estado_bloqueado);
    if quito_retencion {
        guardar_retenciones(estado, host_id, &nombre).await;
        anotar_liberacion_simple(
            estado,
            host_id,
            &nombre,
            &motivo_quitado,
            0,
            0,
            false,
            false,
            "r",
        )
        .await;
    }
}

/// Los hosts de una lista que se pueden preparar (`ssh` y sin repetir), en su
/// orden: para `PrepararLibre`.
#[must_use]
pub fn hosts_a_preparar(pedidos: &[i64], hosts: &HashMap<i64, Host>) -> Vec<i64> {
    let mut vistos = HashSet::new();
    pedidos
        .iter()
        .copied()
        .filter(|id| hosts.get(id).is_some_and(|host| host.tipo.es_ssh()))
        .filter(|id| vistos.insert(*id))
        .collect()
}

// --------------------------------------------------------------- ficheros

/// Un fichero de estado por escribir.
#[derive(Debug)]
struct Volcado {
    dir: PathBuf,
    ruta: PathBuf,
    texto: String,
    version: u64,
}

/// Un fichero de estado por borrar.
#[derive(Debug)]
struct Borrado {
    ruta: PathBuf,
    version: u64,
}

/// Un fichero de retención por escribir (`Some`) o borrar (`None`).
#[derive(Debug)]
struct CambioRetencion {
    ruta: PathBuf,
    texto: Option<String>,
    version: u64,
}

/// La carpeta de los ficheros de estado de la vía libre.
fn dir_ficheros(rutas: &Rutas) -> PathBuf {
    rutas.estado.join(DIR_FICHEROS)
}

/// `foto-<modo>-<host>.tsv`.
fn ruta_fichero(dir: &Path, modo_id: i64, host_id: i64) -> PathBuf {
    dir.join(format!("foto-{modo_id}-{host_id}.tsv"))
}

/// Un id de un nombre de fichero: de 1 a 19 cifras ASCII, sin ceros delante
/// (la forma que escribe MAGI) y mayor que 0.
fn id_de_nombre(texto: &str) -> Option<i64> {
    let canonico = !texto.is_empty()
        && texto.len() <= 19
        && texto.bytes().all(|byte| byte.is_ascii_digit())
        && !texto.starts_with('0');
    canonico
        .then(|| texto.parse::<i64>().ok())
        .flatten()
        .filter(|id| *id > 0)
}

/// Los ids de un nombre `foto-<modo>-<host>.tsv`, comprobado carácter a
/// carácter; cualquier otro nombre, `None`.
fn ids_de_nombre(nombre: &str) -> Option<(i64, i64)> {
    let resto = nombre.strip_prefix("foto-")?.strip_suffix(".tsv")?;
    let (modo, host) = resto.split_once('-')?;
    Some((id_de_nombre(modo)?, id_de_nombre(host)?))
}

/// `retenida-<host>.tsv` (Fase 18c).
fn ruta_retencion(dir: &Path, host_id: i64) -> PathBuf {
    dir.join(format!("retenida-{host_id}.tsv"))
}

/// El host de un nombre `retenida-<host>.tsv`, comprobado carácter a carácter.
fn host_de_nombre_retencion(nombre: &str) -> Option<i64> {
    let resto = nombre.strip_prefix("retenida-")?.strip_suffix(".tsv")?;
    id_de_nombre(resto)
}

/// Una época tal como va en el fichero de retención: de 0 a `MAX_EPOCA`, sin
/// signo ni ceros a la izquierda.
fn leer_epoca_fecha(texto: &str) -> Option<i64> {
    if texto.is_empty()
        || texto.len() > 13
        || !texto.bytes().all(|byte| byte.is_ascii_digit())
        || (texto.len() > 1 && texto.starts_with('0'))
    {
        return None;
    }
    texto
        .parse::<i64>()
        .ok()
        .filter(|epoca| (0..=foto::MAX_EPOCA).contains(epoca))
}

/// Un motivo canónico de retención (Fase 18c).
fn motivo_retencion_valido(motivo: &str) -> bool {
    matches!(
        motivo,
        "procesos_vivos"
            | "cambios"
            | "sin_comprobar"
            | "sin_foto"
            | "otra_conexion"
            | "fuera_del_inventario"
            | "ptrace"
            | "recuperada"
    )
}

fn huella_retencion_valida(texto: &str) -> bool {
    !texto.is_empty()
        && texto.len() <= 128
        && texto
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// El texto de `agentes/retenida-<host>.tsv`: la versión 1, el host y sus
/// retenciones (base, procesos aceptados, ptrace y motivo), nunca la
/// contraseña. La foto de la base va con el formato de `foto::EstadoGuardado`,
/// cada línea precedida de `B\t`.
fn retencion_a_texto(host_id: i64, lista: &[RetenidaSuelta]) -> String {
    let mut cuerpo: Vec<String> = Vec::new();
    for r in lista.iter().take(MAX_SUELTAS_POR_HOST) {
        cuerpo.push(format!(
            "R\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            r.motivo,
            r.desde_epoca.clamp(0, foto::MAX_EPOCA),
            u8::from(r.ptrace),
            r.procesos_desde.map_or_else(
                || "-".to_string(),
                |e| e.clamp(0, foto::MAX_EPOCA).to_string()
            ),
            r.por_r.map_or_else(|| "-".to_string(), |id| id.to_string()),
            r.aceptados.mas,
            u8::from(r.aceptados.sin_comprobar),
            if r.aceptados.huella.is_empty() || !huella_retencion_valida(&r.aceptados.huella) {
                "-".to_string()
            } else {
                r.aceptados.huella.clone()
            }
        ));
        for (pid, inicio) in &r.aceptados.conocidos {
            cuerpo.push(format!("A\t{pid}\t{}", (*inicio).clamp(0, foto::MAX_EPOCA)));
        }
        if let Some(base) = &r.base {
            for linea in foto::foto_a_texto(base).lines() {
                cuerpo.push(format!("B\t{linea}"));
            }
        }
    }
    let mut texto = format!("MAGI-RETENIDA\t1\t{host_id}\n");
    for linea in &cuerpo {
        texto.push_str(linea);
        texto.push('\n');
    }
    texto.push_str(&format!("FIN\t{}\n", cuerpo.len()));
    texto
}

fn retenciones_de_texto(
    bytes: &[u8],
    host_id_esperado: i64,
) -> Result<Vec<RetenidaSuelta>, &'static str> {
    if bytes.len() as u64 > MAX_FICHERO {
        return Err("es demasiado grande");
    }
    let texto = std::str::from_utf8(bytes).map_err(|_| "no es UTF-8")?;
    if texto.contains('\r') {
        return Err("lleva retornos de carro");
    }
    let cuerpo = texto.strip_suffix('\n').ok_or("sin salto final")?;
    let mut lineas = cuerpo.split('\n');
    let cabecera = lineas.next().ok_or("vacío")?;
    let campos: Vec<&str> = cabecera.split('\t').collect();
    if campos.len() != 3 || campos[0] != "MAGI-RETENIDA" || campos[1] != "1" {
        return Err("cabecera no válida");
    }
    let host_id = id_de_nombre(campos[2]).ok_or("host_id no válido")?;
    if host_id != host_id_esperado {
        return Err("el host_id no coincide con el nombre");
    }
    let mut resultado: Vec<RetenidaSuelta> = Vec::new();
    let mut actual: Option<(RetenidaSuelta, Vec<u8>, bool)> = None;
    let mut cuantas = 0usize;
    let mut terminado = false;
    for linea in lineas {
        if terminado {
            return Err("algo detrás de FIN");
        }
        if let Some(resto) = linea.strip_prefix("FIN\t") {
            let n = resto.parse::<usize>().map_err(|_| "FIN no válido")?;
            if n != cuantas {
                return Err("el recuento de FIN no cuadra");
            }
            terminado = true;
            continue;
        }
        cuantas += 1;
        if cuantas > 20000 {
            return Err("demasiadas líneas");
        }
        let campos: Vec<&str> = linea.split('\t').collect();
        match campos.first().copied() {
            Some("R") => {
                if let Some((mut anterior, base_bytes, tiene_base)) = actual.take() {
                    if tiene_base {
                        anterior.base = Some(Arc::new(
                            foto::foto_de_texto(&base_bytes).map_err(|_| "base no válida")?,
                        ));
                    } else {
                        anterior.base = None;
                    }
                    resultado.push(anterior);
                }
                if resultado.len() >= MAX_SUELTAS_POR_HOST {
                    return Err("más retenciones de las que caben");
                }
                if campos.len() != 9 {
                    return Err("retención mal formada");
                }
                let motivo = campos[1];
                if !motivo_retencion_valido(motivo) {
                    return Err("motivo no válido");
                }
                let desde = leer_epoca_fecha(campos[2]).ok_or("desde no válido")?;
                let ptrace = match campos[3] {
                    "0" => false,
                    "1" => true,
                    _ => return Err("ptrace no válido"),
                };
                let procesos_desde = if campos[4] == "-" {
                    None
                } else {
                    Some(leer_epoca_fecha(campos[4]).ok_or("procesos_desde no válido")?)
                };
                let por_r = if campos[5] == "-" {
                    None
                } else {
                    Some(id_de_nombre(campos[5]).ok_or("por_r no válido")?)
                };
                let mas = campos[6].parse::<u32>().map_err(|_| "mas no válido")?;
                let sin_comprobar = match campos[7] {
                    "0" => false,
                    "1" => true,
                    _ => return Err("sin_comprobar no válido"),
                };
                let huella = if campos[8] == "-" {
                    String::new()
                } else if huella_retencion_valida(campos[8]) {
                    campos[8].to_string()
                } else {
                    return Err("huella no válida");
                };
                actual = Some((
                    RetenidaSuelta {
                        base: None,
                        procesos_desde,
                        aceptados: ProcesosVistos {
                            conocidos: std::collections::BTreeSet::new(),
                            mas,
                            sin_comprobar,
                            huella,
                        },
                        ptrace,
                        motivo: motivo.to_string(),
                        desde_epoca: desde,
                        por_r,
                    },
                    Vec::new(),
                    false,
                ));
            }
            Some("A") => {
                let Some((retenida, _, _)) = actual.as_mut() else {
                    return Err("aceptado antes de R");
                };
                if campos.len() != 3 {
                    return Err("aceptado mal formado");
                }
                let pid = campos[1].parse::<u32>().map_err(|_| "pid no válido")?;
                if pid == 0 {
                    return Err("pid no válido");
                }
                let inicio = leer_epoca_fecha(campos[2]).ok_or("inicio no válido")?;
                if retenida.aceptados.conocidos.len() >= 2048 {
                    return Err("demasiados aceptados");
                }
                retenida.aceptados.conocidos.insert((pid, inicio));
            }
            Some("B") => {
                let Some((_, base_bytes, tiene_base)) = actual.as_mut() else {
                    return Err("base antes de R");
                };
                if campos.len() < 2 {
                    return Err("línea de base mal formada");
                }
                let resto = linea.strip_prefix("B\t").ok_or("base mal formada")?;
                if !*tiene_base {
                    *tiene_base = true;
                    base_bytes.clear();
                }
                base_bytes.extend_from_slice(resto.as_bytes());
                base_bytes.push(b'\n');
                if base_bytes.len() > foto::MAX_SALIDA {
                    return Err("base demasiado grande");
                }
            }
            _ => return Err("línea desconocida"),
        }
    }
    if !terminado {
        return Err("sin FIN");
    }
    if let Some((mut ultima, base_bytes, tiene_base)) = actual.take() {
        if tiene_base {
            ultima.base = Some(Arc::new(
                foto::foto_de_texto(&base_bytes).map_err(|_| "base no válida")?,
            ));
        }
        resultado.push(ultima);
    }
    if resultado.is_empty() || resultado.len() > MAX_SUELTAS_POR_HOST {
        return Err("sin retenciones");
    }
    Ok(resultado)
}

/// Aplica un cambio de fichero de retención (con la versión que gana a
/// escrituras viejas). Devuelve el motivo del fallo para el log o el resumen.
fn aplicar_cambio_retencion(
    escritos: &MutexSincrono<HashMap<PathBuf, u64>>,
    cambio: &CambioRetencion,
) -> Result<(), String> {
    let mut hechos = escritos.lock().unwrap_or_else(PoisonError::into_inner);
    if hechos
        .get(&cambio.ruta)
        .is_some_and(|version| *version >= cambio.version)
    {
        return Ok(());
    }
    match &cambio.texto {
        Some(texto) => {
            let dir = cambio
                .ruta
                .parent()
                .ok_or_else(|| "la ruta no tiene carpeta".to_string())?;
            preparar_dir(dir).map_err(|error| format!("{error:#}"))?;
            crate::ficheros::escribir_atomico(&cambio.ruta, texto.as_bytes(), 0o600)
                .map_err(|error| format!("{error:#}"))?;
        }
        None => match fs::symlink_metadata(&cambio.ruta) {
            Ok(metadatos) if metadatos.is_file() => {
                fs::remove_file(&cambio.ruta).map_err(|error| error.to_string())?;
            }
            Ok(_) => return Err("no es un fichero suyo".to_string()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
        },
    }
    hechos.insert(cambio.ruta.clone(), cambio.version);
    Ok(())
}

/// Persiste el cambio de retenciones de un host tras mutar la memoria. Si falla,
/// lo dice el log (la retención sigue en memoria; Fase 18c).
async fn guardar_retenciones(estado: &Estado, host_id: i64, host_nombre: &str) {
    let (cambio, escritos) = {
        let mut estado_bloqueado = estado.lock().await;
        let dir = dir_ficheros(&estado_bloqueado.rutas);
        let escritos = Arc::clone(&estado_bloqueado.libres_agentes.escritos);
        let cambio = estado_bloqueado
            .libres_agentes
            .cambio_retencion(host_id, &dir);
        (cambio, escritos)
    };
    let nombre = host_nombre.to_string();
    let resultado =
        tokio::task::spawn_blocking(move || aplicar_cambio_retencion(&escritos, &cambio))
            .await
            .unwrap_or_else(|_| Err("la tarea de escritura falló".to_string()));
    if let Err(motivo) = resultado {
        warn!(
            host = %nombre,
            "no se pudo guardar la retención de {nombre}: un reinicio la perderá ({motivo})"
        );
    }
}

/// Prepara la carpeta: la crea con 700 si no está, y comprueba con `lstat` que
/// es una carpeta (no un enlace) del usuario; si tiene otros permisos, 700.
fn preparar_dir(dir: &Path) -> anyhow::Result<()> {
    if let Some(padre) = dir.parent() {
        fs::create_dir_all(padre)?;
    }
    match fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    let metadatos = fs::symlink_metadata(dir)?;
    if metadatos.file_type().is_symlink() || !metadatos.is_dir() {
        anyhow::bail!("{} no es una carpeta", dir.display());
    }
    if metadatos.uid() != nix::unistd::geteuid().as_raw() {
        anyhow::bail!("{} es de otro usuario", dir.display());
    }
    if metadatos.mode() & 0o777 != 0o700 {
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Escribe un fichero de estado (atómico, 600), salvo que ya se haya escrito o
/// borrado una versión más nueva.
fn escribir_volcado(escritos: &MutexSincrono<HashMap<PathBuf, u64>>, volcado: &Volcado) {
    let mut hechos = escritos.lock().unwrap_or_else(PoisonError::into_inner);
    if hechos
        .get(&volcado.ruta)
        .is_some_and(|version| *version >= volcado.version)
    {
        return;
    }
    let escrito = preparar_dir(&volcado.dir).and_then(|()| {
        crate::ficheros::escribir_atomico(&volcado.ruta, volcado.texto.as_bytes(), 0o600)
    });
    match escrito {
        Ok(()) => {
            hechos.insert(volcado.ruta.clone(), volcado.version);
        }
        Err(error) => warn!("la vía libre no pudo guardar su fichero de estado: {error:#}"),
    }
}

/// Borra un fichero de estado: solo ese, y solo si es un fichero regular (un
/// enlace o una carpeta con ese nombre no son de MAGI y no se tocan).
fn borrar_fichero(escritos: &MutexSincrono<HashMap<PathBuf, u64>>, borrado: &Borrado) {
    let mut hechos = escritos.lock().unwrap_or_else(PoisonError::into_inner);
    if hechos
        .get(&borrado.ruta)
        .is_some_and(|version| *version >= borrado.version)
    {
        return;
    }
    match fs::symlink_metadata(&borrado.ruta) {
        Ok(metadatos) if metadatos.is_file() => {
            if let Err(error) = fs::remove_file(&borrado.ruta) {
                warn!("la vía libre no pudo borrar su fichero de estado: {error}");
                return;
            }
        }
        Ok(_) => warn!("la vía libre no borra lo que no es un fichero suyo"),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            warn!("la vía libre no pudo mirar su fichero de estado: {error}");
            return;
        }
    }
    hechos.insert(borrado.ruta.clone(), borrado.version);
}

/// Lo que se exige a un fichero de estado (con los metadatos del `lstat` y los
/// del descriptor abierto): fichero regular, del usuario, 600 y con tope.
fn comprobar_metadatos(metadatos: &fs::Metadata, uid: u32) -> Result<(), &'static str> {
    if metadatos.file_type().is_symlink() || !metadatos.is_file() {
        return Err("no es un fichero regular");
    }
    if metadatos.uid() != uid {
        return Err("es de otro usuario");
    }
    if metadatos.mode() & 0o777 != 0o600 {
        return Err("no tiene permisos 600");
    }
    if metadatos.len() > MAX_FICHERO {
        return Err("es demasiado grande");
    }
    Ok(())
}

/// Lee un fichero de estado como entrada no fiable: `lstat`, apertura sin
/// seguir enlaces (y sin bloquear, por si es un FIFO), el mismo fichero que
/// miró el `lstat` y un tope de bytes.
fn leer_fichero_estado(ruta: &Path, uid: u32) -> Result<Vec<u8>, &'static str> {
    let antes = fs::symlink_metadata(ruta).map_err(|_| "no se pudo mirar")?;
    comprobar_metadatos(&antes, uid)?;
    let fichero = fs::OpenOptions::new()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK)
        .open(ruta)
        .map_err(|_| "no se pudo abrir")?;
    let despues = fichero.metadata().map_err(|_| "no se pudo mirar")?;
    if (despues.dev(), despues.ino()) != (antes.dev(), antes.ino()) {
        return Err("cambió mientras se abría");
    }
    comprobar_metadatos(&despues, uid)?;
    let mut bytes = Vec::new();
    fichero
        .take(MAX_FICHERO + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "no se pudo leer")?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_FICHERO {
        return Err("es demasiado grande");
    }
    Ok(bytes)
}

/// Los ficheros de estado que dejó un servidor anterior: solo los de nombre
/// `foto-<modo>-<host>.tsv` (con los ids en su forma canónica) que pasan las
/// comprobaciones de [`leer_fichero_estado`]; lo demás se ignora (y se dice en
/// el log) y nunca se borra. Un fichero que se lee pero no se entiende (o
/// cuyos ids no son los del nombre) vuelve sin datos: se cierra igual, como
/// «sin foto de antes válida», y después se borra.
fn recuperar(dir: &Path) -> Vec<Recuperado> {
    let uid = nix::unistd::geteuid().as_raw();
    let metadatos = match fs::symlink_metadata(dir) {
        Ok(metadatos) => metadatos,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(error) => {
            warn!("la vía libre no pudo mirar su carpeta de estado: {error}");
            return Vec::new();
        }
    };
    if metadatos.file_type().is_symlink() || !metadatos.is_dir() || metadatos.uid() != uid {
        warn!("la carpeta de estado de la vía libre no es una carpeta del usuario: no se lee");
        return Vec::new();
    }
    let entradas = match fs::read_dir(dir) {
        Ok(entradas) => entradas,
        Err(error) => {
            warn!("la vía libre no pudo leer su carpeta de estado: {error}");
            return Vec::new();
        }
    };
    let mut recuperados = Vec::new();
    for entrada in entradas.flatten().take(MAX_ENTRADAS_DIR) {
        let nombre = entrada.file_name();
        let Some((modo_id, host_id)) = nombre.to_str().and_then(ids_de_nombre) else {
            continue;
        };
        let ruta = ruta_fichero(dir, modo_id, host_id);
        let bytes = match leer_fichero_estado(&ruta, uid) {
            Ok(bytes) => bytes,
            Err(motivo) => {
                warn!(
                    modo_id,
                    host_id, "la vía libre ignora un fichero de estado: {motivo}"
                );
                continue;
            }
        };
        let guardado = EstadoGuardado::de_texto(&bytes)
            .ok()
            .filter(|guardado| guardado.modo_id == modo_id && guardado.host_id == host_id);
        if guardado.is_none() {
            warn!(
                modo_id,
                host_id, "un fichero de estado de la vía libre no se entiende"
            );
        }
        recuperados.push(Recuperado {
            modo_id,
            host_id,
            guardado,
        });
        if recuperados.len() >= MAX_RECUPERADOS {
            break;
        }
    }
    recuperados
}

/// Lee los ficheros `retenida-<host>.tsv` al arrancar como entrada no fiable
/// (Fase 18c). Devuelve las retenciones válidas y los hosts cuyo fichero no se
/// pudo leer o entender (si están en el inventario, quedan retenidos sin
/// base). Un nombre raro se ignora con aviso en el log.
fn recuperar_retenciones(dir: &Path) -> (Vec<(i64, Vec<RetenidaSuelta>)>, Vec<i64>) {
    let uid = nix::unistd::geteuid().as_raw();
    let metadatos = match fs::symlink_metadata(dir) {
        Ok(metadatos) => metadatos,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            return (Vec::new(), Vec::new())
        }
        Err(error) => {
            warn!("la vía libre no pudo mirar su carpeta de estado: {error}");
            return (Vec::new(), Vec::new());
        }
    };
    if metadatos.file_type().is_symlink() || !metadatos.is_dir() || metadatos.uid() != uid {
        warn!("la carpeta de estado de la vía libre no es una carpeta del usuario: no se lee");
        return (Vec::new(), Vec::new());
    }
    let entradas = match fs::read_dir(dir) {
        Ok(entradas) => entradas,
        Err(error) => {
            warn!("la vía libre no pudo leer su carpeta de estado: {error}");
            return (Vec::new(), Vec::new());
        }
    };
    let mut validas: Vec<(i64, Vec<RetenidaSuelta>)> = Vec::new();
    let mut sospechosas: Vec<i64> = Vec::new();
    for entrada in entradas.flatten().take(MAX_ENTRADAS_DIR) {
        let nombre = entrada.file_name();
        let Some(nombre) = nombre.to_str() else {
            continue;
        };
        if !nombre.starts_with("retenida-") {
            continue;
        }
        let Some(host_id) = host_de_nombre_retencion(nombre) else {
            warn!("la vía libre ignora un nombre raro de retención");
            continue;
        };
        let ruta = ruta_retencion(dir, host_id);
        let bytes = match leer_fichero_estado(&ruta, uid) {
            Ok(bytes) => bytes,
            Err(motivo) => {
                warn!(
                    host_id,
                    "la vía libre ignora un fichero de retención: {motivo}"
                );
                sospechosas.push(host_id);
                continue;
            }
        };
        match retenciones_de_texto(&bytes, host_id) {
            Ok(lista) => validas.push((host_id, lista)),
            Err(motivo) => {
                warn!(host_id, "un fichero de retención no se entiende: {motivo}");
                sospechosas.push(host_id);
            }
        }
        if validas.len() + sospechosas.len() >= MAX_RECUPERADOS {
            break;
        }
    }
    (validas, sospechosas)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::agentes::foto::{EntradaFoto, Tipo};
    use crate::escritorio::TipoHost;

    fn preparacion(bloqueo: Bloqueo, sudo: SudoPreparado) -> Preparacion {
        Preparacion {
            epoca_host: 1_700_000_000,
            root: false,
            grupos_root: Vec::new(),
            bloqueo,
            sudo,
            calculadora: Calculadora::Sha256sum,
            procesos: FuenteProcesos::Proc,
            escribibles: Vec::new(),
            ptrace: Ptrace::Cerrado,
        }
    }

    fn clase(resultado: &Result<Preparacion, String>) -> (ClasePreparado, String) {
        let fila = clasificar_preparacion(7, "web-01", false, resultado);
        (fila.clase, fila.texto)
    }

    #[test]
    fn las_verificaciones_ganan_a_todo_y_no_hacen_falta_respuestas() {
        for resultado in [
            Err("plazo".to_string()),
            Ok(Preparacion {
                root: true,
                ..preparacion(Bloqueo::No, SudoPreparado::SinClave)
            }),
        ] {
            let fila = clasificar_preparacion(7, "web-01", true, &resultado);
            assert_eq!(fila.clase, ClasePreparado::Verificaciones);
            assert_eq!(fila.texto, "verificaciones previas: queda con aprobación");
            assert!(fila.verificaciones);
        }
    }

    #[test]
    fn sin_respuesta_se_prepara_en_su_primera_accion_y_guarda_el_motivo() {
        let fila = clasificar_preparacion(7, "web-01", false, &Err("no responde".into()));
        assert_eq!(fila.clase, ClasePreparado::SinRespuesta);
        assert_eq!(fila.texto, "no responde: se prepara en su primera acción");
        assert!(!fila.alcanzable && fila.bloqueo.is_none());
        assert_eq!(fila.error.as_deref(), Some("no responde"));
    }

    #[test]
    fn los_rojos_van_en_su_orden_root_grupos_y_sin_bloqueo_con_nopasswd() {
        // Root gana a los grupos y al sudo.
        let root = Preparacion {
            root: true,
            grupos_root: vec!["docker".into()],
            ..preparacion(Bloqueo::Setpriv, SudoPreparado::Root)
        };
        assert_eq!(
            clase(&Ok(root)),
            (
                ClasePreparado::Rojo,
                "entras como root: aquí la vía libre es root".into()
            )
        );
        // El sudo «root» también es root aunque `root` no lo diga.
        let fila = clasificar_preparacion(
            7,
            "web-01",
            false,
            &Ok(preparacion(Bloqueo::Setpriv, SudoPreparado::Root)),
        );
        assert!(fila.root && fila.sudo_sin_clave);
        assert_eq!(fila.clase, ClasePreparado::Rojo);
        // Los grupos ganan al bloqueo.
        let grupos = Preparacion {
            grupos_root: vec!["docker".into()],
            ..preparacion(Bloqueo::Setpriv, SudoPreparado::ConClave)
        };
        assert_eq!(
            clase(&Ok(grupos)),
            (
                ClasePreparado::Rojo,
                "grupo docker: con vía libre puede ser root".into()
            )
        );
        let varios = Preparacion {
            grupos_root: vec!["docker".into(), "lxd".into(), "disk".into()],
            ..preparacion(Bloqueo::Setpriv, SudoPreparado::ConClave)
        };
        assert_eq!(
            clase(&Ok(varios)).1,
            "grupos docker, lxd y disk: con vía libre puede ser root"
        );
        // Sin bloqueo y con NOPASSWD (o sin saberlo).
        assert_eq!(
            clase(&Ok(preparacion(Bloqueo::No, SudoPreparado::SinClave))),
            (
                ClasePreparado::Rojo,
                "sudo sin contraseña y no se puede bloquear: aquí la vía libre es root".into()
            )
        );
        assert_eq!(
            clase(&Ok(preparacion(Bloqueo::No, SudoPreparado::Plazo))).0,
            ClasePreparado::Rojo
        );
    }

    /// Decisión de Hector (19 dic, sustituye a la del 18): con bloqueo pero con
    /// sudo que puede ir sin contraseña, el host sale en rojo (sin marcar y
    /// suspendido hasta aceptarlo), con estos textos exactos (la interfaz los
    /// usa tal cual en sus pruebas).
    #[test]
    fn con_bloqueo_y_sudo_que_puede_ir_sin_contrasena_sale_rojo_con_su_texto() {
        for bloqueo in [Bloqueo::Setpriv, Bloqueo::Python3] {
            let nombre = texto_bloqueo(bloqueo);
            for (sudo, texto) in [
                (
                    SudoPreparado::SinClave,
                    format!(
                        "sudo bloqueado ({nombre}), pero con sudo sin contraseña, la vía libre \
                         puede ser root"
                    ),
                ),
                (
                    SudoPreparado::NecesitaTty,
                    format!(
                        "sudo bloqueado ({nombre}) · sudo sin contraseña con una terminal \
                         (requiretty): con sudo sin contraseña, la vía libre puede ser root"
                    ),
                ),
                (
                    SudoPreparado::Plazo,
                    format!(
                        "sudo bloqueado ({nombre}) · sudo no respondió a tiempo (puede que no \
                         pida contraseña): con sudo sin contraseña, la vía libre puede ser root"
                    ),
                ),
                (
                    SudoPreparado::Desconocido,
                    format!(
                        "sudo bloqueado ({nombre}) · sudo respondió algo que MAGI no entiende \
                         (puede que no pida contraseña): con sudo sin contraseña, la vía libre \
                         puede ser root"
                    ),
                ),
                // Revisión de cierre (L1): NOPASSWD para algunas órdenes.
                (
                    SudoPreparado::Parcial,
                    format!(
                        "sudo bloqueado ({nombre}), pero con sudo sin contraseña para algunas \
                         órdenes, la vía libre puede ser root"
                    ),
                ),
            ] {
                assert_eq!(
                    clase(&Ok(preparacion(bloqueo, sudo))),
                    (ClasePreparado::Rojo, texto),
                    "{sudo:?}"
                );
            }
        }
        assert_eq!(
            clase(&Ok(preparacion(Bloqueo::Setpriv, SudoPreparado::SinClave))).1,
            "sudo bloqueado (setpriv), pero con sudo sin contraseña, la vía libre puede ser root"
        );
        // Un rojo así preparado tarde queda suspendido con su texto de motivo.
        let mut libre = HostLibre::nuevo(7, "web-01".into());
        let preparado = Preparado {
            preparacion: Ok(preparacion(Bloqueo::Setpriv, SudoPreparado::SinClave)),
            fila: clasificar_preparacion(
                7,
                "web-01",
                false,
                &Ok(preparacion(Bloqueo::Setpriv, SudoPreparado::SinClave)),
            ),
            instante: Instant::now(),
            conexion: host(7, "web-01"),
        };
        libre.aplicar_preparado(&preparado, false);
        assert_eq!(
            libre.fase,
            Fase::Suspendida {
                motivo: "sudo bloqueado (setpriv), pero con sudo sin contraseña, la vía libre \
                         puede ser root"
                    .into()
            }
        );
        // Aceptado, abierto y con su bloqueo.
        libre.aplicar_preparado(&preparado, true);
        assert_eq!(libre.fase, Fase::Abierta);
        assert_eq!(
            libre.preparacion.as_ref().map(|p| p.bloqueo),
            Some(Bloqueo::Setpriv)
        );
    }

    /// Revisión de cierre (L1): un NOPASSWD acotado a unas órdenes (`sudo -n
    /// -l` las lista sin contraseña) sale rojo sin marcar, con bloqueo y sin
    /// él, con su texto; y no cuenta como «sudo sin contraseña» para el sudo
    /// que pasa por MAGI (que la sigue pidiendo).
    #[test]
    fn sudo_sin_contrasena_para_algunas_ordenes_es_rojo_con_y_sin_bloqueo() {
        assert_eq!(
            SudoPreparado::de_texto("parcial"),
            Some(SudoPreparado::Parcial)
        );
        assert!(SudoPreparado::Parcial.quiza_sin_clave());
        assert_eq!(
            clase(&Ok(preparacion(Bloqueo::No, SudoPreparado::Parcial))),
            (
                ClasePreparado::Rojo,
                "sudo sin contraseña para algunas órdenes (sudo -l): aquí la vía libre puede ser \
                 root"
                    .into()
            )
        );
        for bloqueo in [Bloqueo::Setpriv, Bloqueo::Python3] {
            let fila = clasificar_preparacion(
                7,
                "web-01",
                false,
                &Ok(preparacion(bloqueo, SudoPreparado::Parcial)),
            );
            assert_eq!(fila.clase, ClasePreparado::Rojo);
            assert_eq!(
                fila.texto,
                format!(
                    "sudo bloqueado ({}), pero con sudo sin contraseña para algunas órdenes, la \
                     vía libre puede ser root",
                    texto_bloqueo(bloqueo)
                )
            );
            assert!(
                !fila.sudo_sin_clave,
                "el sudo de MAGI sigue pidiendo contraseña"
            );
        }
    }

    /// Revisión de cierre (R4): si el usuario puede escribir alguna carpeta de
    /// `RUTA_SISTEMA`, rojo sin marcar (también con bloqueo y sudo con
    /// contraseña, que si no sería verde), con la carpeta y cuántas más. Root y
    /// los grupos de root siguen delante.
    #[test]
    fn una_carpeta_del_sistema_que_el_usuario_puede_escribir_es_roja() {
        let con = |escribibles: &[&str], bloqueo: Bloqueo| Preparacion {
            escribibles: escribibles
                .iter()
                .map(|carpeta| (*carpeta).to_string())
                .collect(),
            ..preparacion(bloqueo, SudoPreparado::ConClave)
        };
        assert_eq!(
            clase(&Ok(con(&["/usr/local/bin"], Bloqueo::Setpriv))),
            (
                ClasePreparado::Rojo,
                "/usr/local/bin la puede escribir tu usuario: un sudo o un sh dejados ahí \
                 recibirían la contraseña"
                    .into()
            )
        );
        assert_eq!(
            clase(&Ok(con(
                &["/usr/local/sbin", "/usr/local/bin"],
                Bloqueo::No
            ))),
            (
                ClasePreparado::Rojo,
                "/usr/local/sbin y 1 más las puede escribir tu usuario: un sudo o un sh dejados \
                 ahí recibirían la contraseña"
                    .into()
            )
        );
        // Sin ninguna, lo de siempre.
        assert_eq!(
            clase(&Ok(con(&[], Bloqueo::Setpriv))).0,
            ClasePreparado::Verde
        );
        // Un rojo de antes gana con su texto.
        let root = Preparacion {
            root: true,
            ..con(&["/usr/local/bin"], Bloqueo::Setpriv)
        };
        assert_eq!(
            clase(&Ok(root)).1,
            "entras como root: aquí la vía libre es root"
        );
        // El texto sale limpio aunque la carpeta traiga controles.
        let rara = clase(&Ok(con(&["/opt/\u{1b}[31mbin"], Bloqueo::Setpriv))).1;
        assert!(!rara.contains('\u{1b}'), "{rara:?}");
    }

    #[test]
    fn sin_bloqueo_y_sin_nopasswd_es_amarillo_y_con_bloqueo_verde() {
        assert_eq!(
            clase(&Ok(preparacion(Bloqueo::No, SudoPreparado::ConClave))),
            (
                ClasePreparado::Amarillo,
                "sin bloqueo de sudo, pero sudo pide contraseña y el agente no la tiene".into()
            )
        );
        for sudo in [SudoPreparado::NoPermitido, SudoPreparado::SinSudo] {
            assert_eq!(
                clase(&Ok(preparacion(Bloqueo::No, sudo))).0,
                ClasePreparado::Amarillo
            );
            assert_eq!(
                clase(&Ok(preparacion(Bloqueo::Python3, sudo))).0,
                ClasePreparado::Verde
            );
        }
        let fila = clasificar_preparacion(
            7,
            "web-01",
            false,
            &Ok(preparacion(Bloqueo::Setpriv, SudoPreparado::ConClave)),
        );
        assert_eq!(fila.clase, ClasePreparado::Verde);
        assert_eq!(
            fila.texto,
            "sudo bloqueado (setpriv) · sudo pide contraseña"
        );
        assert!(fila.alcanzable && fila.foto_posible && !fila.sudo_sin_clave);
        assert_eq!(fila.bloqueo, Some(Bloqueo::Setpriv));
    }

    #[test]
    fn sin_calculadora_la_fila_lo_dice() {
        let sin_hash = Preparacion {
            calculadora: Calculadora::No,
            ..preparacion(Bloqueo::Setpriv, SudoPreparado::ConClave)
        };
        let fila = clasificar_preparacion(7, "web-01", false, &Ok(sin_hash));
        assert!(!fila.foto_posible);
        assert!(fila.texto.ends_with("la foto compara solo tamaño y fecha"));
    }

    #[test]
    fn los_textos_de_la_preparacion_hacen_ida_y_vuelta() {
        for sudo in [
            SudoPreparado::SinClave,
            SudoPreparado::ConClave,
            SudoPreparado::NoPermitido,
            SudoPreparado::SinSudo,
            SudoPreparado::Plazo,
            SudoPreparado::Root,
            SudoPreparado::Parcial,
        ] {
            assert_eq!(SudoPreparado::de_texto(sudo.como_texto()), Some(sudo));
        }
        for fuente in [FuenteProcesos::Proc, FuenteProcesos::Ps, FuenteProcesos::No] {
            assert_eq!(FuenteProcesos::de_texto(fuente.como_texto()), Some(fuente));
        }
        assert_eq!(SudoPreparado::de_texto("SIN_CLAVE"), None);
    }

    #[test]
    fn el_pase_de_sudo_no_ensena_la_contrasena() {
        let pase = PaseSudo {
            clave: Some(Secreto::nuevo("muy-secreta")),
            ventana: true,
            validada: false,
            hasta_fin_pendiente: false,
            escritura: None,
        };
        let depurado = format!("{pase:?}");
        assert!(!depurado.contains("muy-secreta"), "{depurado}");
        assert_eq!(pase.registro(), SudoRegistro::SiVentana);
        assert_eq!(pase.clave().map(Secreto::como_str), Some("muy-secreta"));
        let permiso = PermisoSudo::Permitido {
            clave: Some(Secreto::nuevo("muy-secreta")),
        };
        let depurado = format!("{permiso:?}");
        assert!(!depurado.contains("muy-secreta"), "{depurado}");
    }

    // ---------------------------------------------------------- utilidades

    const AHORA: &str = "2026-12-19T10:00:00+00:00";

    fn epoca(fecha: &str) -> i64 {
        epoca_de_fecha(fecha).expect("fecha de prueba")
    }

    fn host(id: i64, nombre: &str) -> Host {
        Host {
            id,
            nombre: nombre.to_string(),
            grupo_id: None,
            etiquetas: Vec::new(),
            grupo_nombre: None,
            ..crate::modelo::host_de_prueba()
        }
    }

    fn modo_libre(id: i64, destinos: Vec<DestinoModo>, caduca_en: &str) -> ModoDado {
        ModoDado {
            id,
            modo: ModoAgente::Libre,
            creado_en: "2026-12-19T09:30:00+00:00".to_string(),
            caduca_en: caduca_en.to_string(),
            renovado_en: None,
            quitado_en: None,
            quitado_por: None,
            destinos,
        }
    }

    fn conciliar(
        libres: &mut Libres,
        modos: &[ModoDado],
        hosts: &[Host],
        con_verificaciones: &HashSet<i64>,
        ahora: &str,
    ) {
        libres.conciliar(&Leido {
            modos,
            hosts,
            con_verificaciones,
            ahora,
            ahora_epoca: epoca(ahora),
            instante: Instant::now(),
        });
    }

    fn preparado(host: &Host, resultado: Result<Preparacion, String>) -> Preparado {
        Preparado {
            fila: clasificar_preparacion(host.id, &host.nombre, false, &resultado),
            preparacion: resultado,
            instante: Instant::now(),
            conexion: host.clone(),
        }
    }

    fn fase(libres: &Libres, modo_id: i64, host_id: i64) -> Option<Fase> {
        libres
            .vias
            .get(&modo_id)
            .and_then(|via| via.hosts.get(&host_id))
            .map(|host| host.fase.clone())
    }

    fn entrada(grupo: Grupo, tamano: u64) -> EntradaFoto {
        EntradaFoto {
            grupo,
            tipo: Tipo::Fichero,
            tamano: Some(tamano),
            mtime: Some(1_700_000_000),
            sha256: Some([7; 32]),
        }
    }

    fn foto_ab(bashrc: u64) -> Foto {
        let mut foto = Foto {
            epoca_host: 1_700_000_100,
            calculadora: Calculadora::Sha256sum,
            grupos: BTreeMap::new(),
            entradas: BTreeMap::new(),
            sin_mirar: BTreeMap::new(),
        };
        for grupo in Grupo::TODOS {
            if grupo != Grupo::E {
                foto.grupos.insert(grupo, EstadoGrupo::Ok);
            }
        }
        foto.entradas
            .insert("~/.ssh/authorized_keys".into(), entrada(Grupo::A, 100));
        let mut bashrc_entrada = entrada(Grupo::B, bashrc);
        bashrc_entrada.sha256 = Some([u8::try_from(bashrc % 200).unwrap_or(0); 32]);
        foto.entradas.insert("~/.bashrc".into(), bashrc_entrada);
        foto.entradas
            .insert("/etc/passwd".into(), entrada(Grupo::D, 2000));
        foto
    }

    fn abierta(libres: &mut Libres, modo_id: i64, host_id: i64) {
        let host = libres
            .vias
            .get_mut(&modo_id)
            .and_then(|via| via.hosts.get_mut(&host_id))
            .expect("host en la vía");
        host.fase = Fase::Abierta;
        host.preparacion = Some(preparacion(Bloqueo::Setpriv, SudoPreparado::ConClave));
    }

    // ------------------------------------------------------- conciliación

    #[test]
    fn un_modo_libre_vigente_abre_su_via_y_adopta_lo_que_cubre() {
        let mut libres = Libres::default();
        let mut web = host(1, "web-01");
        web.grupo_id = Some(10);
        let mut db = host(2, "db-01");
        db.grupo_id = Some(10);
        let mut fuera = host(3, "app-01");
        fuera.etiquetas = vec!["Sin-Agentes".into()];
        fuera.grupo_id = Some(10);
        let mut con_verificaciones_host = host(4, "db-02");
        con_verificaciones_host.grupo_id = Some(10);
        let mut rdp = host(5, "escritorio");
        rdp.tipo = TipoHost::Rdp;
        rdp.grupo_id = Some(10);
        let hosts = vec![web.clone(), db.clone(), fuera, con_verificaciones_host, rdp];
        // web-01 preparado en verde, db-01 en rojo (docker) y nada más.
        libres.preparados.insert(
            1,
            preparado(
                &web,
                Ok(preparacion(Bloqueo::Setpriv, SudoPreparado::ConClave)),
            ),
        );
        libres.preparados.insert(
            2,
            preparado(
                &db,
                Ok(Preparacion {
                    grupos_root: vec!["docker".into()],
                    ..preparacion(Bloqueo::Setpriv, SudoPreparado::ConClave)
                }),
            ),
        );
        let modos = [modo_libre(
            7,
            vec![DestinoModo::Grupo(10)],
            "2026-12-19T11:00:00+00:00",
        )];
        let verificaciones = HashSet::from([4]);
        conciliar(&mut libres, &modos, &hosts, &verificaciones, AHORA);
        let via = libres.vias.get(&7).expect("vía abierta");
        assert_eq!(via.hasta_epoca, epoca("2026-12-19T11:00:00+00:00"));
        assert_eq!(via.desde_epoca, epoca("2026-12-19T09:30:00+00:00"));
        assert_eq!(via.hosts.keys().copied().collect::<Vec<_>>(), [1, 2]);
        assert_eq!(fase(&libres, 7, 1), Some(Fase::Abierta));
        assert_eq!(
            fase(&libres, 7, 2),
            Some(Fase::Suspendida {
                motivo: "grupo docker: con vía libre puede ser root".into()
            })
        );
        let vista = libres.vista();
        assert!(!vista.suspendido(1, 7));
        assert!(vista.suspendido(2, 7));
        assert_eq!(vista.bloqueo(1), Some(Bloqueo::Setpriv));
        assert_eq!(vista.bloqueo(2), None);
        // Un host fuera de toda vía no está suspendido: se prepara al actuar.
        assert!(!vista.suspendido(9, 7));
        let lista = libres.lista();
        assert_eq!(lista.len(), 2);
        assert_eq!(lista[0].host, "db-01");
        assert_eq!(lista[0].estado, EstadoLibre::Suspendida);
        assert_eq!(
            lista[0].avisos,
            ["grupo docker: con vía libre puede ser root"]
        );
        assert_eq!(lista[1].estado, EstadoLibre::Abierta);
        assert!(lista[1].preparado);
        assert_eq!(libres.con_actividad(), 0, "sin actividad no mantiene vivo");
        assert!(!libres.mantiene_vivo());
    }

    #[test]
    fn sin_preparar_fresco_el_host_queda_sin_preparar_y_todos_no_abre_nada() {
        let mut libres = Libres::default();
        let web = host(1, "web-01");
        let mut viejo = preparado(
            &web,
            Ok(preparacion(Bloqueo::Setpriv, SudoPreparado::ConClave)),
        );
        viejo.instante = Instant::now() - VALIDEZ_PREPARADO - Duration::from_secs(1);
        libres.preparados.insert(1, viejo);
        let modos = [
            modo_libre(7, vec![DestinoModo::Host(1)], "2026-12-19T11:00:00+00:00"),
            modo_libre(8, vec![DestinoModo::Todos], "2026-12-19T11:00:00+00:00"),
        ];
        conciliar(&mut libres, &modos, &[web], &HashSet::new(), AHORA);
        assert_eq!(fase(&libres, 7, 1), Some(Fase::SinPreparar));
        let vista = libres.vista();
        assert!(!vista.suspendido(1, 7));
        assert_eq!(
            vista.bloqueo(1),
            None,
            "sin preparar no hay bloqueo conocido"
        );
        assert!(
            libres.vias.get(&8).is_some_and(|via| via.hosts.is_empty()),
            "«todos» nunca abre la vía libre en ningún host"
        );
    }

    #[test]
    fn un_host_va_con_una_sola_via_y_la_vista_prefiere_la_suya() {
        let mut libres = Libres::default();
        let web = host(1, "web-01");
        let hosts = [web];
        let modos = [modo_libre(
            9,
            vec![DestinoModo::Host(1)],
            "2026-12-19T11:00:00+00:00",
        )];
        conciliar(&mut libres, &modos, &hosts, &HashSet::new(), AHORA);
        // Llega otro modo libre de id menor que también lo cubre.
        let modos = [
            modo_libre(4, vec![DestinoModo::Host(1)], "2026-12-19T12:00:00+00:00"),
            modo_libre(9, vec![DestinoModo::Host(1)], "2026-12-19T11:00:00+00:00"),
        ];
        conciliar(&mut libres, &modos, &hosts, &HashSet::new(), AHORA);
        assert!(libres.vias.get(&4).is_some_and(|via| via.hosts.is_empty()));
        assert_eq!(libres.asignacion.get(&1), Some(&9));
        let vista = libres.vista();
        assert_eq!(vista.modo_preferido(1, &[4, 9]), Some(9));
        assert!(
            vista.suspendido(1, 4),
            "por otra vía cuenta como con aprobación"
        );
        assert!(!vista.suspendido(1, 9));
        assert_eq!(vista.modo_preferido(2, &[9, 4]), Some(4));
        assert_eq!(vista.modo_preferido(2, &[]), None);
    }

    #[test]
    fn renovar_antes_de_caducar_conserva_foto_recuentos_y_sudo() {
        let mut libres = Libres::default();
        let hosts = [host(1, "web-01")];
        let mut modo = modo_libre(7, vec![DestinoModo::Host(1)], "2026-12-19T11:00:00+00:00");
        conciliar(
            &mut libres,
            std::slice::from_ref(&modo),
            &hosts,
            &HashSet::new(),
            AHORA,
        );
        abierta(&mut libres, 7, 1);
        {
            let host = libres
                .vias
                .get_mut(&7)
                .and_then(|via| via.hosts.get_mut(&1))
                .unwrap();
            host.foto_antes = FotoAntes::Tomada(Arc::new(foto_ab(10)));
            host.sudo = PermisoSudo::Permitido {
                clave: Some(Secreto::nuevo("x")),
            };
        }
        libres.anotar(
            RefLibre {
                modo_id: 7,
                host_id: 1,
            },
            Hecho::OrdenLibre,
            SudoRegistro::No,
            "claude",
        );
        libres.vias.get_mut(&7).unwrap().aviso_fin = true;
        // Renovada a las 10:30, antes de las 11:00: la misma vía.
        modo.renovado_en = Some("2026-12-19T10:30:00+00:00".into());
        modo.caduca_en = "2026-12-19T11:30:00+00:00".into();
        conciliar(
            &mut libres,
            std::slice::from_ref(&modo),
            &hosts,
            &HashSet::new(),
            "2026-12-19T10:30:01+00:00",
        );
        assert!(libres.cierres.is_empty(), "no se cerró nada");
        let via = libres.vias.get(&7).unwrap();
        assert_eq!(via.hasta_epoca, epoca("2026-12-19T11:30:00+00:00"));
        assert!(!via.aviso_fin, "la renovación borra el aviso");
        let host = via.hosts.get(&1).unwrap();
        assert!(matches!(host.foto_antes, FotoAntes::Tomada(_)));
        assert_eq!(host.recuentos.ordenes_libres, 1);
        assert!(matches!(host.sudo, PermisoSudo::Permitido { .. }));
        assert_eq!(host.fase, Fase::Abierta);
    }

    #[test]
    fn renovar_despues_de_caducar_cierra_la_vieja_y_abre_otra() {
        let mut libres = Libres::default();
        let hosts = [host(1, "web-01")];
        let mut modo = modo_libre(7, vec![DestinoModo::Host(1)], "2026-12-19T11:00:00+00:00");
        conciliar(
            &mut libres,
            std::slice::from_ref(&modo),
            &hosts,
            &HashSet::new(),
            AHORA,
        );
        libres.anotar(
            RefLibre {
                modo_id: 7,
                host_id: 1,
            },
            Hecho::Escritura("/etc/hosts".into()),
            SudoRegistro::Si,
            "claude",
        );
        // Renovada a las 11:10, con el servidor parado a las 11:00.
        modo.renovado_en = Some("2026-12-19T11:10:00+00:00".into());
        modo.caduca_en = "2026-12-19T12:10:00+00:00".into();
        conciliar(
            &mut libres,
            &[modo],
            &hosts,
            &HashSet::new(),
            "2026-12-19T11:10:05+00:00",
        );
        assert_eq!(libres.cierres.len(), 1);
        let cierre = libres.cierres.values().next().unwrap();
        assert_eq!(cierre.motivo, MotivoFin::Caducado);
        assert!(cierre.toda_la_via);
        assert_eq!(cierre.via.hosts[&1].recuentos.escrituras, 1);
        assert_eq!(cierre.via.hosts[&1].fase, Fase::Cerrando);
        // La nueva vía existe pero no adopta el host hasta que acabe el cierre.
        let nueva = libres.vias.get(&7).expect("vía nueva");
        assert!(nueva.hosts.is_empty());
        assert_eq!(nueva.desde_epoca, epoca("2026-12-19T11:10:00+00:00"));
        let vista = libres.vista();
        assert!(vista.suspendido(1, 7), "mientras se cierra, con aprobación");
        assert!(!vista.modos_cerrados.contains(&7));
        assert_eq!(libres.con_actividad(), 1);
        assert!(libres.mantiene_vivo());
    }

    #[test]
    fn un_modo_que_desaparece_cierra_su_via_caducada_o_quitada() {
        for (ahora, motivo) in [
            ("2026-12-19T11:00:00+00:00", MotivoFin::Caducado),
            ("2026-12-19T10:20:00+00:00", MotivoFin::Quitado),
        ] {
            let mut libres = Libres::default();
            let hosts = [host(1, "web-01"), host(2, "db-01")];
            let modo = modo_libre(
                7,
                vec![DestinoModo::Host(1), DestinoModo::Host(2)],
                "2026-12-19T11:00:00+00:00",
            );
            conciliar(&mut libres, &[modo], &hosts, &HashSet::new(), AHORA);
            conciliar(&mut libres, &[], &hosts, &HashSet::new(), ahora);
            assert!(libres.vias.is_empty());
            assert!(libres.asignacion.is_empty());
            let cierre = libres.cierres.values().next().expect("cierre");
            assert_eq!(cierre.motivo, motivo);
            assert_eq!(cierre.via.hosts.len(), 2);
            assert_eq!(
                cierre.fin_epoca,
                epoca(ahora).min(epoca("2026-12-19T11:00:00+00:00"))
            );
            let lista = libres.lista();
            assert!(lista
                .iter()
                .all(|info| info.estado == EstadoLibre::Cerrando));
        }
    }

    #[test]
    fn un_host_que_deja_de_estar_cubierto_cierra_solo_su_parte() {
        let mut libres = Libres::default();
        let mut web = host(1, "web-01");
        web.etiquetas = vec!["web".into()];
        let mut otro = host(2, "web-02");
        otro.etiquetas = vec!["web".into()];
        let modo = modo_libre(
            7,
            vec![DestinoModo::Etiqueta("web".into())],
            "2026-12-19T11:00:00+00:00",
        );
        conciliar(
            &mut libres,
            std::slice::from_ref(&modo),
            &[web.clone(), otro.clone()],
            &HashSet::new(),
            AHORA,
        );
        assert_eq!(libres.vias[&7].hosts.len(), 2);
        // A web-01 le ponen `sin-agentes`; a web-02, verificaciones previas.
        web.etiquetas.push("sin-agentes".into());
        conciliar(
            &mut libres,
            std::slice::from_ref(&modo),
            &[web.clone(), otro.clone()],
            &HashSet::from([2]),
            AHORA,
        );
        assert!(libres.vias[&7].hosts.is_empty(), "la vía sigue, sin ellos");
        assert_eq!(libres.cierres.len(), 2);
        assert!(libres
            .cierres
            .values()
            .all(|cierre| cierre.motivo == MotivoFin::Descubierto && !cierre.toda_la_via));
        let vista = libres.vista();
        assert!(vista.suspendido(1, 7));
        assert!(!vista.modos_cerrados.contains(&7));
    }

    #[test]
    fn cortar_suelta_las_claves_y_no_reabre_con_la_misma_firma() {
        let mut libres = Libres::default();
        let hosts = [host(1, "web-01")];
        let modo = modo_libre(7, vec![DestinoModo::Host(1)], "2026-12-19T11:00:00+00:00");
        conciliar(
            &mut libres,
            std::slice::from_ref(&modo),
            &hosts,
            &HashSet::new(),
            AHORA,
        );
        abierta(&mut libres, 7, 1);
        libres
            .vias
            .get_mut(&7)
            .unwrap()
            .hosts
            .get_mut(&1)
            .unwrap()
            .sudo = PermisoSudo::Permitido {
            clave: Some(Secreto::nuevo("x")),
        };
        assert!(libres.vista().sudo_permitido(1));
        assert_eq!(libres.cortar_todo(epoca(AHORA)), 1);
        let cierre = libres.cierres.values().next().unwrap();
        assert!(cierre.cortado);
        assert_eq!(cierre.motivo, MotivoFin::Cortado);
        assert!(matches!(
            cierre.via.hosts[&1].sudo,
            PermisoSudo::PidePermiso
        ));
        let vista = libres.vista();
        assert!(vista.suspendido(1, 7));
        assert!(!vista.sudo_permitido(1));
        // La fila sigue vigente hasta que la ventana la quite: no se reabre.
        conciliar(
            &mut libres,
            std::slice::from_ref(&modo),
            &hosts,
            &HashSet::new(),
            AHORA,
        );
        assert!(!libres.vias.contains_key(&7));
        assert!(libres.vista().suspendido(1, 7));
        // Ya quitada, se olvida; otra fila con el mismo id y otra firma abre.
        conciliar(&mut libres, &[], &hosts, &HashSet::new(), AHORA);
        assert!(libres.cerradas.is_empty());
        assert_eq!(libres.cortar_todo(epoca(AHORA)), 0, "sin vías abiertas");
    }

    #[test]
    fn anotar_cuenta_acota_y_no_repite() {
        let mut libres = Libres::default();
        let hosts = [host(1, "web-01")];
        let modo = modo_libre(7, vec![DestinoModo::Host(1)], "2026-12-19T11:00:00+00:00");
        conciliar(&mut libres, &[modo], &hosts, &HashSet::new(), AHORA);
        let libre = RefLibre {
            modo_id: 7,
            host_id: 1,
        };
        libres.anotar(libre, Hecho::Lectura, SudoRegistro::No, "claude");
        assert!(
            !libres.vias[&7].hosts[&1].actividad(),
            "leer no es actividad"
        );
        for _ in 0..3 {
            libres.anotar(
                libre,
                Hecho::Escritura("/etc/nginx/conf.d/app.conf".into()),
                SudoRegistro::SiVentana,
                "claude",
            );
        }
        for indice in 0..60 {
            libres.anotar(
                libre,
                Hecho::Accion(format!("unidad-{indice}.service restart")),
                SudoRegistro::Si,
                &format!("agente-{indice}"),
            );
        }
        libres.anotar(
            libre,
            Hecho::Snippet("x".repeat(400)),
            SudoRegistro::No,
            "ag\u{202E}ente\u{0007}",
        );
        let host = &libres.vias[&7].hosts[&1];
        assert!(host.actividad());
        assert!(host.sucio);
        assert_eq!(host.recuentos.lecturas, 1);
        assert_eq!(host.recuentos.escrituras, 3);
        assert_eq!(host.rutas_escritas, ["/etc/nginx/conf.d/app.conf"]);
        assert_eq!(host.recuentos.acciones, 60);
        assert_eq!(host.acciones.len(), foto::MAX_LISTA_GUARDADA);
        assert_eq!(host.recuentos.sudo, 63);
        assert!(host.sudo_ventana);
        assert_eq!(host.snippets[0].len(), foto::MAX_NOMBRE_RESUMEN);
        assert_eq!(host.agentes.len(), MAX_AGENTES);
        assert!(host
            .agentes
            .iter()
            .all(|agente| !agente.contains('\u{202E}') && !agente.contains('\u{0007}')));
        // Lo que se anota de una vía que ya no existe se ignora.
        libres.anotar(
            RefLibre {
                modo_id: 99,
                host_id: 1,
            },
            Hecho::OrdenLibre,
            SudoRegistro::No,
            "claude",
        );
        assert_eq!(libres.vias[&7].hosts[&1].recuentos.ordenes_libres, 0);
    }

    #[test]
    fn lo_que_corre_se_anota_tambien_mientras_la_via_se_cierra() {
        let mut libres = Libres::default();
        let hosts = [host(1, "web-01")];
        let modo = modo_libre(7, vec![DestinoModo::Host(1)], "2026-12-19T11:00:00+00:00");
        conciliar(&mut libres, &[modo], &hosts, &HashSet::new(), AHORA);
        conciliar(
            &mut libres,
            &[],
            &hosts,
            &HashSet::new(),
            "2026-12-19T11:00:01+00:00",
        );
        libres.anotar(
            RefLibre {
                modo_id: 7,
                host_id: 1,
            },
            Hecho::OrdenLibre,
            SudoRegistro::No,
            "claude",
        );
        let cierre = libres.cierres.values().next().unwrap();
        assert_eq!(cierre.via.hosts[&1].recuentos.ordenes_libres, 1);
    }

    #[test]
    fn olvidar_rechazar_y_perder_el_bloqueo() {
        let mut libres = Libres::default();
        let hosts = [host(1, "web-01")];
        let modo = modo_libre(7, vec![DestinoModo::Host(1)], "2026-12-19T11:00:00+00:00");
        conciliar(&mut libres, &[modo], &hosts, &HashSet::new(), AHORA);
        abierta(&mut libres, 7, 1);
        libres
            .vias
            .get_mut(&7)
            .unwrap()
            .hosts
            .get_mut(&1)
            .unwrap()
            .sudo = PermisoSudo::Permitido {
            clave: Some(Secreto::nuevo("x")),
        };
        assert!(libres.olvidar_clave(1));
        assert!(!libres.olvidar_clave(1), "ya no tenía permiso");
        assert!(!libres.vista().sudo_permitido(1));
        libres.preparados.insert(
            1,
            preparado(
                &hosts[0],
                Ok(preparacion(Bloqueo::Setpriv, SudoPreparado::ConClave)),
            ),
        );
        // Con el permiso «hasta que acabe la ventana» (y su contraseña), perder
        // el bloqueo lo suelta y lo dice (hallazgo 21).
        libres
            .vias
            .get_mut(&7)
            .unwrap()
            .hosts
            .get_mut(&1)
            .unwrap()
            .sudo = PermisoSudo::Permitido {
            clave: Some(Secreto::nuevo("x")),
        };
        libres.bloqueo_perdido(1);
        // Revisión de cierre (L8): suspendido con su motivo, no «sin
        // preparar» (no se reabre solo sin bloqueo).
        let host = &libres.vias[&7].hosts[&1];
        assert_eq!(
            host.fase,
            Fase::Suspendida {
                motivo: MOTIVO_BLOQUEO_PERDIDO.into()
            }
        );
        assert!(host.preparacion.is_none());
        assert!(matches!(host.sudo, PermisoSudo::PidePermiso));
        assert!(host.clave().is_none());
        assert_eq!(host.avisos, [AVISO_SUDO_SOLTADO]);
        assert_eq!(
            host.info(&libres.vias[&7], false).avisos[0],
            MOTIVO_BLOQUEO_PERDIDO
        );
        assert!(!libres.vista().sudo_permitido(1));
        assert!(
            libres.vista().suspendido(1, 7),
            "cuenta como con aprobación"
        );
        assert!(
            !libres.preparados.contains_key(&1),
            "lo preparado ya no vale"
        );
        assert_eq!(libres.vista().bloqueo(1), None);
        // Las lecturas siguen con el bloqueo que tenía (darán 90), nunca sin él.
        assert_eq!(libres.bloqueo_de_lectura(1), Some(Bloqueo::Setpriv));
        // Otro 90 (una lectura) no lo olvida.
        libres.bloqueo_perdido(1);
        assert_eq!(libres.bloqueo_de_lectura(1), Some(Bloqueo::Setpriv));
    }

    /// Revisión de cierre (L8): un host que perdió el bloqueo solo vuelve a
    /// abrirse cuando la persona lo acepta, y entonces se prepara otra vez en
    /// su siguiente acción (sin bloqueo, amarillo, queda abierto: lo aceptó la
    /// persona; un rojo, suspendido otra vez).
    #[test]
    fn un_bloqueo_perdido_solo_se_reabre_cuando_la_persona_lo_acepta() {
        let mut libres = Libres::default();
        let hosts = [host(1, "web-01")];
        let modo = modo_libre(7, vec![DestinoModo::Host(1)], "2026-12-19T11:00:00+00:00");
        conciliar(&mut libres, &[modo], &hosts, &HashSet::new(), AHORA);
        abierta(&mut libres, 7, 1);
        libres.bloqueo_perdido(1);
        // Una preparación nueva (sin bloqueo) no lo abre sola.
        libres.preparados.insert(
            1,
            preparado(
                &hosts[0],
                Ok(preparacion(Bloqueo::No, SudoPreparado::ConClave)),
            ),
        );
        assert!(matches!(
            libres.situacion(7, &hosts[0], Instant::now()),
            Situacion::Suspendida(motivo) if motivo == MOTIVO_BLOQUEO_PERDIDO
        ));
        // Aceptado: sin preparar, y la siguiente acción lo prepara (aquí, con lo
        // preparado fresco y sin bloqueo: abierto, porque lo aceptó la persona).
        assert_eq!(libres.aceptar_host(1, Instant::now()), Aceptacion::Aceptada);
        let host = &libres.vias[&7].hosts[&1];
        assert_eq!(host.fase, Fase::SinPreparar);
        assert_eq!(host.bloqueo_perdido, None);
        assert!(host
            .avisos
            .iter()
            .any(|aviso| aviso == AVISO_BLOQUEO_PERDIDO));
        assert_eq!(
            libres.situacion(7, &hosts[0], Instant::now()),
            Situacion::Abierta(Bloqueo::No)
        );
        // Si al prepararlo otra vez sale rojo, suspendido con su motivo.
        libres.bloqueo_perdido(1);
        libres.aceptar_host(1, Instant::now());
        libres.preparados.insert(
            1,
            preparado(
                &hosts[0],
                Ok(preparacion(Bloqueo::Setpriv, SudoPreparado::Parcial)),
            ),
        );
        assert!(matches!(
            libres.situacion(7, &hosts[0], Instant::now()),
            Situacion::Suspendida(motivo) if motivo.contains("para algunas órdenes")
        ));
    }

    #[test]
    fn aceptar_solo_vale_para_un_suspendido_y_espera_a_la_adopcion() {
        let mut libres = Libres::default();
        let app = host(3, "app-01");
        let rojo = preparado(
            &app,
            Ok(Preparacion {
                grupos_root: vec!["docker".into()],
                ..preparacion(Bloqueo::Setpriv, SudoPreparado::ConClave)
            }),
        );
        libres.preparados.insert(3, rojo);
        let limite = Instant::now() + PLAZO_ACEPTAR;
        // Aún no hay vía: queda pendiente.
        assert_eq!(libres.aceptar_host(3, limite), Aceptacion::Pendiente);
        let modo = modo_libre(7, vec![DestinoModo::Host(3)], "2026-12-19T11:00:00+00:00");
        conciliar(
            &mut libres,
            std::slice::from_ref(&modo),
            std::slice::from_ref(&app),
            &HashSet::new(),
            AHORA,
        );
        assert_eq!(
            fase(&libres, 7, 3),
            Some(Fase::Abierta),
            "el rojo aceptado entra abierto"
        );
        assert!(libres.vias[&7].hosts[&3].aceptada);
        assert_eq!(libres.aceptar_host(3, limite), Aceptacion::YaAbierta);
        // Sin aceptación pendiente, el rojo entra suspendido y `a` lo abre.
        let mut otro = Libres::default();
        otro.preparados.insert(3, libres.preparados[&3].clone());
        conciliar(&mut otro, &[modo], &[app], &HashSet::new(), AHORA);
        assert!(matches!(fase(&otro, 7, 3), Some(Fase::Suspendida { .. })));
        assert_eq!(otro.aceptar_host(3, limite), Aceptacion::Aceptada);
        assert_eq!(fase(&otro, 7, 3), Some(Fase::Abierta));
        assert!(!otro.vista().suspendido(3, 7));
        // Un host sin preparar no se «acepta».
        otro.vias
            .get_mut(&7)
            .unwrap()
            .hosts
            .get_mut(&3)
            .unwrap()
            .fase = Fase::SinPreparar;
        assert!(matches!(
            otro.aceptar_host(3, limite),
            Aceptacion::NoSuspendida(_)
        ));
    }

    #[test]
    fn asegurar_adopta_y_aplica_lo_preparado_fresco() {
        let mut libres = Libres::default();
        let web = host(1, "web-01");
        let modo = modo_libre(7, vec![DestinoModo::Grupo(10)], "2026-12-19T11:00:00+00:00");
        conciliar(&mut libres, &[modo], &[], &HashSet::new(), AHORA);
        let ahora = Instant::now();
        // La evaluación dice que lo cubre (entró en el grupo después): se adopta.
        assert_eq!(libres.situacion(7, &web, ahora), Situacion::Preparar);
        assert_eq!(libres.asignacion.get(&1), Some(&7));
        assert_eq!(libres.situacion(99, &web, ahora), Situacion::SinVia);
        // Con una preparación hecha, sale verde.
        let hecho = preparado(
            &web,
            Ok(preparacion(Bloqueo::Python3, SudoPreparado::ConClave)),
        );
        assert_eq!(
            libres.aplicar_preparacion(7, 1, &hecho),
            Ok(Acceso::Abierta {
                bloqueo: Bloqueo::Python3
            })
        );
        assert_eq!(
            libres.situacion(7, &web, ahora),
            Situacion::Abierta(Bloqueo::Python3)
        );
        // Preparado tarde en rojo: suspendido. (Tras perder el bloqueo, la
        // persona lo acepta y se prepara otra vez: revisión de cierre, L8.)
        libres.bloqueo_perdido(1);
        assert_eq!(libres.aceptar_host(1, ahora), Aceptacion::Aceptada);
        let rojo = preparado(
            &web,
            Ok(Preparacion {
                root: true,
                ..preparacion(Bloqueo::Setpriv, SudoPreparado::Root)
            }),
        );
        assert_eq!(
            libres.aplicar_preparacion(7, 1, &rojo),
            Ok(Acceso::Suspendida {
                motivo: "entras como root: aquí la vía libre es root".into()
            })
        );
        // Sin respuesta: error y sigue sin preparar (nunca una orden libre sin
        // conocer su bloqueo).
        libres.bloqueo_perdido(1);
        assert_eq!(libres.aceptar_host(1, ahora), Aceptacion::Aceptada);
        let error = libres
            .aplicar_preparacion(7, 1, &Preparado::fallido(&web, "no respondió"))
            .unwrap_err();
        assert_eq!(error.codigo, CodigoError::HostInalcanzable);
        assert_eq!(fase(&libres, 7, 1), Some(Fase::SinPreparar));
        // Mientras se cierra, suspendida.
        libres.cortar_todo(epoca(AHORA));
        assert!(matches!(
            libres.situacion(7, &web, ahora),
            Situacion::Suspendida(_)
        ));
    }

    #[test]
    fn host_para_actuar_exige_la_via_abierta_y_preparada() {
        let mut libres = Libres::default();
        let hosts = [host(1, "web-01")];
        let modo = modo_libre(7, vec![DestinoModo::Host(1)], "2026-12-19T11:00:00+00:00");
        conciliar(&mut libres, &[modo], &hosts, &HashSet::new(), AHORA);
        let libre = RefLibre {
            modo_id: 7,
            host_id: 1,
        };
        assert!(libres.host_para_actuar(libre).is_err(), "sin preparar");
        abierta(&mut libres, 7, 1);
        assert!(libres.host_para_actuar(libre).is_ok());
        libres.cortar_todo(epoca(AHORA));
        let error = libres.host_para_actuar(libre).unwrap_err();
        assert_eq!(error.codigo, CodigoError::NivelInsuficiente);
    }

    // ------------------------------------------------------------ arranque

    #[test]
    fn el_arranque_igual_pasa_y_cualquier_cambio_o_la_falta_de_base_no() {
        let base = foto_ab(10);
        assert_eq!(arranque_igual(Some(&base), &foto_ab(10)), Ok(()));
        // Un cambio en ~/.bashrc.
        let aviso = arranque_igual(Some(&base), &foto_ab(11)).unwrap_err();
        assert_eq!(aviso.cambios.len(), 1);
        assert_eq!(aviso.cambios[0].ruta, "~/.bashrc");
        // Lo de D no cuenta para el arranque.
        let mut otra = foto_ab(10);
        otra.entradas.remove("/etc/passwd");
        assert_eq!(arranque_igual(Some(&base), &otra), Ok(()));
        // Sin base, el aviso dice que no hay foto de antes.
        assert!(arranque_igual(None, &base).unwrap_err().sin_foto_de_antes);
        // Un grupo que no se pudo mirar no se da por igual.
        let mut sin_b = foto_ab(10);
        sin_b
            .grupos
            .insert(Grupo::B, EstadoGrupo::NoDisponible("HOME".into()));
        assert!(
            arranque_igual(Some(&base), &sin_b)
                .unwrap_err()
                .no_comprobado
        );
    }

    /// Decisión de Hector (19 dic): antes de la contraseña, un proceso vivo de
    /// la vía que no se ha visto es un cambio aunque el arranque siga igual; el
    /// aviso lleva los cambios de A y B y los procesos; lo visto ya no cuenta.
    #[test]
    fn un_proceso_vivo_sin_ver_es_un_cambio_del_arranque_aunque_a_y_b_sigan() {
        let base = foto_ab(10);
        let nada = ProcesosVistos::default();
        let vivo = |pid: u32| foto::Proceso {
            pid,
            inicio_epoca: 1_700_000_200,
            args: "sleep 600".into(),
        };
        let procesos = |lista: Vec<foto::Proceso>| Procesos {
            disponible: true,
            lista,
            mas: 0,
            huella: String::new(),
        };
        // Sin procesos y A y B iguales: pasa.
        assert_eq!(
            arranque_sin_cambios(Some(&base), &nada, &foto_ab(10), Some(&procesos(vec![]))),
            Ok(())
        );
        // A y B iguales con un proceso nuevo: aviso solo con el proceso.
        let con_uno = procesos(vec![vivo(4242)]);
        let aviso =
            arranque_sin_cambios(Some(&base), &nada, &foto_ab(10), Some(&con_uno)).unwrap_err();
        assert!(aviso.cambios.is_empty() && !aviso.sin_foto_de_antes);
        assert_eq!(aviso.procesos.len(), 1);
        assert_eq!(aviso.procesos[0].pid, 4242);
        // Visto: ya no cuenta.
        let visto = ProcesosVistos::de(Some(&con_uno));
        assert_eq!(
            arranque_sin_cambios(Some(&base), &visto, &foto_ab(10), Some(&con_uno)),
            Ok(())
        );
        // A y B cambiados y un proceso: las dos cosas en el aviso.
        let aviso = arranque_sin_cambios(
            Some(&base),
            &nada,
            &foto_ab(11),
            Some(&procesos(vec![vivo(7)])),
        )
        .unwrap_err();
        assert_eq!(aviso.cambios.len(), 1);
        assert_eq!(aviso.procesos.len(), 1);
        // Sin los procesos (no se pidieron), un cambio hasta que se vea.
        let aviso = arranque_sin_cambios(Some(&base), &nada, &foto_ab(10), None).unwrap_err();
        assert!(aviso.procesos_sin_comprobar);
        // Revisión de cierre (R5): también lo programado (C).
        assert_eq!(grupos_antes_de_la_clave(None), Grupos::ANTES_DE_LA_CLAVE);
        assert_eq!(
            grupos_antes_de_la_clave(Some(1))
                .como_argumento()
                .as_deref(),
            Some("ABCF")
        );
    }

    #[test]
    fn la_e_rechazada_se_reconoce_por_su_motivo() {
        let mut foto = foto_ab(1);
        assert!(!e_rechazada(&foto));
        foto.grupos
            .insert(Grupo::E, EstadoGrupo::NoDisponible("rechazada".into()));
        assert!(e_rechazada(&foto));
        foto.grupos
            .insert(Grupo::E, EstadoGrupo::NoDisponible("pide_clave".into()));
        assert!(!e_rechazada(&foto));
        assert_eq!(
            error_clave_rechazada().causa,
            Some(CausaError::ClaveRechazada)
        );
    }

    #[test]
    fn la_renovacion_a_tiempo_compara_con_la_caducidad_conocida() {
        let vieja = Firma {
            caduca_en: "2026-12-19T11:00:00+00:00".into(),
            renovado_en: None,
        };
        let a_tiempo = Firma {
            caduca_en: "2026-12-19T12:00:00+00:00".into(),
            renovado_en: Some("2026-12-19T11:00:00+00:00".into()),
        };
        let tarde = Firma {
            renovado_en: Some("2026-12-19T11:00:01+00:00".into()),
            ..a_tiempo.clone()
        };
        let rara = Firma {
            renovado_en: Some("ayer".into()),
            ..a_tiempo.clone()
        };
        assert!(renovada_a_tiempo(&vieja, &a_tiempo));
        assert!(!renovada_a_tiempo(&vieja, &tarde));
        assert!(!renovada_a_tiempo(&vieja, &rara));
        assert!(
            !renovada_a_tiempo(&vieja, &vieja),
            "sin renovación no lo es"
        );
    }

    // ----------------------------------------------------- ventanas y resumen

    fn resumen(modo_id: i64) -> ResumenLibre {
        ResumenLibre {
            modo_id,
            desde_epoca: 1,
            hasta_epoca: 2,
            motivo: MotivoFin::Caducado,
            agentes: Vec::new(),
            hosts: Vec::new(),
            generado_epoca: 3,
        }
    }

    #[test]
    fn los_resumenes_solo_van_a_una_ventana_interactiva_y_tienen_tope() {
        let mut libres = Libres::default();
        for modo_id in 0..20 {
            libres.guardar_resumen(resumen(modo_id));
        }
        assert_eq!(libres.resumenes.len(), MAX_RESUMENES);
        let (lista, resumenes) = libres.para_ventana_nueva(false);
        assert!(lista.is_none(), "sin vías libres no se manda la lista");
        assert!(resumenes.is_empty(), "la línea de órdenes no se los lleva");
        let (_, resumenes) = libres.para_ventana_nueva(true);
        assert_eq!(resumenes.len(), MAX_RESUMENES);
        assert_eq!(resumenes[0].modo_id, 4, "se fueron los más viejos");
        assert!(libres.para_ventana_nueva(true).1.is_empty(), "una sola vez");
        // Con una vía libre, la lista va a todas.
        let modo = modo_libre(7, vec![DestinoModo::Host(1)], "2026-12-19T11:00:00+00:00");
        conciliar(
            &mut libres,
            &[modo],
            &[host(1, "web-01")],
            &HashSet::new(),
            AHORA,
        );
        assert_eq!(libres.para_ventana_nueva(false).0.map(|l| l.len()), Some(1));
    }

    #[test]
    fn el_resumen_de_un_cierre_va_por_host_y_solo_si_merece_ventana() {
        let mut libres = Libres::default();
        let hosts = [host(1, "web-01"), host(2, "app-01")];
        let modo = modo_libre(
            7,
            vec![DestinoModo::Host(1), DestinoModo::Host(2)],
            "2026-12-19T11:00:00+00:00",
        );
        conciliar(&mut libres, &[modo], &hosts, &HashSet::new(), AHORA);
        libres.anotar(
            RefLibre {
                modo_id: 7,
                host_id: 1,
            },
            Hecho::Lectura,
            SudoRegistro::No,
            "claude",
        );
        conciliar(
            &mut libres,
            &[],
            &hosts,
            &HashSet::new(),
            "2026-12-19T11:00:00+00:00",
        );
        let cierre = libres.cierres.values_mut().next().unwrap();
        for host in cierre.via.hosts.values() {
            let resumen = resumen_de_host(host, None);
            cierre.resumenes.insert(host.host_id, resumen);
        }
        let cierre = libres.cierres.values().next().unwrap();
        assert!(merece_ventana(cierre));
        let resumen = resumen_de_cierre(cierre, 99);
        assert_eq!(resumen.modo_id, 7);
        assert_eq!(resumen.agentes, ["claude"]);
        assert_eq!(
            resumen
                .hosts
                .iter()
                .map(|host| (host.host.as_str(), host.comprobacion.clone()))
                .collect::<Vec<_>>(),
            [
                ("app-01", Comprobacion::Nada),
                ("web-01", Comprobacion::SoloLectura)
            ]
        );
        assert_eq!(detalle_sin_actividad(2), "sin actividad · 2 hosts");
        // La parte de un host que no hizo nada no sale en una ventana.
        let parte = Cierre {
            via: {
                let mut via =
                    ViaLibre::nueva(&modo_libre(8, Vec::new(), "2026-12-19T11:00:00+00:00"), 0);
                via.hosts.insert(3, HostLibre::nuevo(3, "db-01".into()));
                via
            },
            motivo: MotivoFin::Descubierto,
            cortado: false,
            toda_la_via: false,
            lanzado: true,
            fin_epoca: 0,
            resumenes: BTreeMap::from([(
                3,
                resumen_de_host(&HostLibre::nuevo(3, "db-01".into()), None),
            )]),
            terminando: false,
        };
        assert!(!merece_ventana(&parte));
    }

    #[test]
    fn la_revision_nunca_duerme_de_mas_ni_en_bucle() {
        let mut libres = Libres::default();
        let ahora = Instant::now();
        let epoca_ahora = epoca(AHORA);
        assert_eq!(
            libres.proxima_revision(ahora, epoca_ahora, None),
            REVISION_MAXIMA
        );
        let modo = modo_libre(7, vec![DestinoModo::Host(1)], "2026-12-19T10:00:10+00:00");
        conciliar(
            &mut libres,
            &[modo],
            &[host(1, "web-01")],
            &HashSet::new(),
            AHORA,
        );
        libres.difusion_sucia = false;
        assert_eq!(
            libres.proxima_revision(ahora, epoca_ahora, None),
            Duration::from_secs(10)
        );
        // Con aviso a 5 min, ya toca.
        assert_eq!(
            libres.proxima_revision(ahora, epoca_ahora, Some(Duration::from_secs(300))),
            REVISION_MINIMA
        );
        // Pasada su hora y con la relectura pedida, espera a pedir otra.
        libres.vias.get_mut(&7).unwrap().releer_pedido = Some(ahora);
        let espera = libres.proxima_revision(ahora, epoca_ahora + 20, None);
        assert!(
            espera > Duration::from_secs(4) && espera <= RELEER_CADUCADA,
            "{espera:?}"
        );
    }

    // ------------------------------------------------- ficheros de estado

    #[test]
    fn solo_valen_los_nombres_canonicos() {
        assert_eq!(ids_de_nombre("foto-7-12.tsv"), Some((7, 12)));
        assert_eq!(
            ids_de_nombre("foto-9223372036854775807-1.tsv"),
            Some((i64::MAX, 1))
        );
        for nombre in [
            "foto-07-12.tsv",
            "foto-0-12.tsv",
            "foto-7-12.tsv.tmp",
            ".foto-7-12.tsv.123.456.tmp",
            "foto-7-12-3.tsv",
            "foto--12.tsv",
            "foto-7-.tsv",
            "foto-+7-12.tsv",
            "foto-٧-12.tsv",
            "foto-9223372036854775808-1.tsv",
            "foto-12345678901234567890-1.tsv",
            "Foto-7-12.tsv",
            "foto-7-12.TSV",
            "foto-7 -12.tsv",
            "otro.tsv",
        ] {
            assert_eq!(ids_de_nombre(nombre), None, "{nombre}");
        }
    }

    fn guardado_de_prueba(modo_id: i64, host_id: i64) -> EstadoGuardado {
        let via = ViaLibre::nueva(
            &modo_libre(modo_id, Vec::new(), "2026-12-19T11:00:00+00:00"),
            0,
        );
        let mut host = HostLibre::nuevo(host_id, "web-01".into());
        host.foto_antes = FotoAntes::Tomada(Arc::new(foto_ab(10)));
        host.procesos_desde = Some(1_700_000_098);
        host.recuentos.ordenes_libres = 3;
        host.rutas_escritas.push("/etc/hosts".into());
        host.agentes.insert("claude".into());
        host.guardado(&via)
    }

    #[test]
    fn el_fichero_se_escribe_600_y_una_version_vieja_no_pisa_a_la_nueva() {
        let temporal = tempfile::tempdir().unwrap();
        let dir = temporal.path().join("estado").join(DIR_FICHEROS);
        let escritos = MutexSincrono::new(HashMap::new());
        let ruta = ruta_fichero(&dir, 7, 1);
        let nueva = Volcado {
            dir: dir.clone(),
            ruta: ruta.clone(),
            texto: guardado_de_prueba(7, 1).a_texto(),
            version: 2,
        };
        escribir_volcado(&escritos, &nueva);
        let metadatos = fs::metadata(&ruta).unwrap();
        assert_eq!(metadatos.mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(&dir).unwrap().mode() & 0o777, 0o700);
        let vieja = Volcado {
            texto: "viejo".into(),
            version: 1,
            ..nueva
        };
        escribir_volcado(&escritos, &vieja);
        assert_ne!(fs::read_to_string(&ruta).unwrap(), "viejo");
        // El borrado gana a lo anterior y lo de antes ya no lo rehace.
        borrar_fichero(
            &escritos,
            &Borrado {
                ruta: ruta.clone(),
                version: 3,
            },
        );
        assert!(!ruta.exists());
        escribir_volcado(&escritos, &vieja);
        assert!(!ruta.exists());
    }

    #[test]
    fn borrar_nunca_toca_lo_que_no_es_un_fichero_suyo() {
        let temporal = tempfile::tempdir().unwrap();
        let dir = temporal.path().to_path_buf();
        let destino = dir.join("de-otro");
        fs::write(&destino, "no tocar").unwrap();
        let ruta = ruta_fichero(&dir, 7, 1);
        std::os::unix::fs::symlink(&destino, &ruta).unwrap();
        let escritos = MutexSincrono::new(HashMap::new());
        borrar_fichero(
            &escritos,
            &Borrado {
                ruta: ruta.clone(),
                version: 1,
            },
        );
        assert!(fs::symlink_metadata(&ruta).is_ok(), "el enlace se queda");
        assert_eq!(fs::read_to_string(&destino).unwrap(), "no tocar");
    }

    #[test]
    fn preparar_la_carpeta_rechaza_un_enlace() {
        let temporal = tempfile::tempdir().unwrap();
        let real = temporal.path().join("real");
        fs::create_dir(&real).unwrap();
        let enlace = temporal.path().join(DIR_FICHEROS);
        std::os::unix::fs::symlink(&real, &enlace).unwrap();
        assert!(preparar_dir(&enlace).is_err());
        let escritos = MutexSincrono::new(HashMap::new());
        escribir_volcado(
            &escritos,
            &Volcado {
                dir: enlace.clone(),
                ruta: ruta_fichero(&enlace, 7, 1),
                texto: "x".into(),
                version: 1,
            },
        );
        assert!(
            fs::read_dir(&real).unwrap().next().is_none(),
            "nada a través del enlace"
        );
    }

    fn escribir_con_modo(ruta: &Path, texto: &[u8], modo: u32) {
        fs::write(ruta, texto).unwrap();
        fs::set_permissions(ruta, fs::Permissions::from_mode(modo)).unwrap();
    }

    #[test]
    fn la_recuperacion_lee_lo_suyo_e_ignora_sin_borrar_los_ficheros_hostiles() {
        let temporal = tempfile::tempdir().unwrap();
        let dir = temporal.path().join(DIR_FICHEROS);
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        // Uno bueno, uno que no se entiende y uno con otros ids dentro.
        escribir_con_modo(
            &ruta_fichero(&dir, 7, 1),
            guardado_de_prueba(7, 1).a_texto().as_bytes(),
            0o600,
        );
        escribir_con_modo(
            &ruta_fichero(&dir, 7, 2),
            b"MAGI-FOTO-LIBRE\t1\nbasura\n",
            0o600,
        );
        escribir_con_modo(
            &ruta_fichero(&dir, 8, 3),
            guardado_de_prueba(9, 3).a_texto().as_bytes(),
            0o600,
        );
        // Hostiles: permisos abiertos, enlace, FIFO, demasiado grande, nombre
        // raro y una carpeta con el nombre.
        let abiertos = ruta_fichero(&dir, 10, 1);
        escribir_con_modo(
            &abiertos,
            guardado_de_prueba(10, 1).a_texto().as_bytes(),
            0o644,
        );
        let fuera = temporal.path().join("fuera.tsv");
        escribir_con_modo(
            &fuera,
            guardado_de_prueba(11, 1).a_texto().as_bytes(),
            0o600,
        );
        std::os::unix::fs::symlink(&fuera, ruta_fichero(&dir, 11, 1)).unwrap();
        nix::unistd::mkfifo(
            &ruta_fichero(&dir, 12, 1),
            nix::sys::stat::Mode::from_bits_truncate(0o600),
        )
        .unwrap();
        let grande = ruta_fichero(&dir, 13, 1);
        escribir_con_modo(
            &grande,
            &vec![b'x'; usize::try_from(MAX_FICHERO).unwrap() + 1],
            0o600,
        );
        let raro = dir.join("foto-014-1.tsv");
        escribir_con_modo(&raro, guardado_de_prueba(14, 1).a_texto().as_bytes(), 0o600);
        fs::create_dir(ruta_fichero(&dir, 15, 1)).unwrap();
        let mut recuperados = recuperar(&dir);
        recuperados.sort_by_key(|recuperado| (recuperado.modo_id, recuperado.host_id));
        let vistos: Vec<(i64, i64, bool)> = recuperados
            .iter()
            .map(|recuperado| {
                (
                    recuperado.modo_id,
                    recuperado.host_id,
                    recuperado.guardado.is_some(),
                )
            })
            .collect();
        assert_eq!(vistos, [(7, 1, true), (7, 2, false), (8, 3, false)]);
        let guardado = recuperados[0].guardado.as_ref().unwrap();
        assert_eq!(guardado.recuentos.ordenes_libres, 3);
        // Nada se borró.
        for ruta in [&abiertos, &grande, &raro, &fuera] {
            assert!(ruta.exists(), "{}", ruta.display());
        }
        assert!(fs::symlink_metadata(ruta_fichero(&dir, 11, 1)).is_ok());
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 9);
        // Una carpeta que es un enlace no se lee.
        let enlace = temporal.path().join("enlace");
        std::os::unix::fs::symlink(&dir, &enlace).unwrap();
        assert!(recuperar(&enlace).is_empty());
        assert!(recuperar(&temporal.path().join("no-existe")).is_empty());
    }

    #[test]
    fn al_arrancar_lo_que_sigue_continua_y_lo_demas_se_cierra_por_arranque() {
        let mut libres = Libres::default();
        let hosts = [host(1, "web-01"), host(2, "db-01")];
        let modo = modo_libre(
            7,
            vec![DestinoModo::Host(1), DestinoModo::Host(2)],
            "2026-12-19T11:00:00+00:00",
        );
        libres.recuperados = vec![
            // Sigue: misma firma y cubierto.
            Recuperado {
                modo_id: 7,
                host_id: 1,
                guardado: Some(guardado_de_prueba(7, 1)),
            },
            // Ilegible: se cierra igual.
            Recuperado {
                modo_id: 7,
                host_id: 2,
                guardado: None,
            },
            // De un modo que ya no está: se cierra.
            Recuperado {
                modo_id: 5,
                host_id: 2,
                guardado: Some(guardado_de_prueba(5, 2)),
            },
            // De un host que ya no está en el inventario: se cierra.
            Recuperado {
                modo_id: 7,
                host_id: 40,
                guardado: Some(guardado_de_prueba(7, 40)),
            },
        ];
        assert_eq!(libres.con_actividad(), 4, "lo recuperado mantiene vivo");
        conciliar(&mut libres, &[modo], &hosts, &HashSet::new(), AHORA);
        assert!(libres.recuperados.is_empty());
        let via = &libres.vias[&7];
        let web = &via.hosts[&1];
        assert_eq!(web.fase, Fase::SinPreparar, "la preparación se perdió");
        assert!(matches!(web.sudo, PermisoSudo::PidePermiso));
        assert!(matches!(web.foto_antes, FotoAntes::Tomada(_)));
        assert!(web.base_arranque.is_some());
        assert_eq!(web.recuentos.ordenes_libres, 3);
        assert_eq!(web.procesos_desde, Some(1_700_000_098));
        assert!(web.con_fichero);
        // db-01 (sin fichero válido) no continúa: se cierra; la vía lo adopta
        // de nuevo cuando acabe ese cierre.
        assert!(!via.hosts.contains_key(&2));
        let mut cierres: Vec<(i64, Vec<i64>)> = libres
            .cierres
            .values()
            .map(|cierre| {
                assert_eq!(cierre.motivo, MotivoFin::Arranque);
                (
                    cierre.via.modo_id,
                    cierre.via.hosts.keys().copied().collect(),
                )
            })
            .collect();
        cierres.sort();
        assert_eq!(cierres, [(5, vec![2]), (7, vec![2, 40])]);
        let sin_datos = &libres
            .cierres
            .values()
            .find(|cierre| cierre.via.modo_id == 7)
            .unwrap()
            .via
            .hosts[&2];
        assert!(matches!(sin_datos.foto_antes, FotoAntes::Fallida));
        assert!(sin_datos.actividad(), "se cierra con su foto de después");
    }

    #[test]
    fn un_cierre_viejo_no_borra_el_fichero_de_la_via_que_sigue() {
        let mut libres = Libres::default();
        let hosts = [host(1, "web-01")];
        let mut modo = modo_libre(7, vec![DestinoModo::Host(1)], "2026-12-19T11:00:00+00:00");
        conciliar(
            &mut libres,
            std::slice::from_ref(&modo),
            &hosts,
            &HashSet::new(),
            AHORA,
        );
        libres
            .vias
            .get_mut(&7)
            .unwrap()
            .hosts
            .get_mut(&1)
            .unwrap()
            .con_fichero = true;
        // Renovada tarde: la vieja se cierra y la nueva (mismo modo) sigue.
        modo.renovado_en = Some("2026-12-19T11:10:00+00:00".into());
        modo.caduca_en = "2026-12-19T12:10:00+00:00".into();
        conciliar(
            &mut libres,
            &[modo],
            &hosts,
            &HashSet::new(),
            "2026-12-19T11:10:05+00:00",
        );
        let cierre_id = *libres.cierres.keys().next().unwrap();
        let libre = RefLibre {
            modo_id: 7,
            host_id: 1,
        };
        assert!(!libres.fichero_en_uso(libre, cierre_id), "solo es suyo");
        // Si la vía que sigue ya escribe ese mismo fichero, el cierre no lo borra.
        let mut nuevo = HostLibre::nuevo(1, "web-01".into());
        nuevo.con_fichero = true;
        libres.vias.get_mut(&7).unwrap().hosts.insert(1, nuevo);
        assert!(libres.fichero_en_uso(libre, cierre_id));
        // Otro cierre del mismo host que aún no termina, tampoco.
        libres.vias.get_mut(&7).unwrap().hosts.clear();
        let mut otro = HostLibre::nuevo(1, "web-01".into());
        otro.con_fichero = true;
        let mut via = libres.cierres[&cierre_id].via.sin_hosts();
        via.hosts.insert(1, otro);
        let otro_id = libres.nuevo_cierre(Cierre {
            via,
            motivo: MotivoFin::Descubierto,
            cortado: false,
            toda_la_via: false,
            lanzado: true,
            fin_epoca: 0,
            resumenes: BTreeMap::new(),
            terminando: false,
        });
        assert!(libres.fichero_en_uso(libre, cierre_id));
        libres.cierres.get_mut(&otro_id).unwrap().terminando = true;
        assert!(!libres.fichero_en_uso(libre, cierre_id));
    }

    #[test]
    fn un_recuperado_de_una_via_renovada_tarde_se_cierra() {
        let mut libres = Libres::default();
        let hosts = [host(1, "web-01")];
        let mut modo = modo_libre(7, vec![DestinoModo::Host(1)], "2026-12-19T12:10:00+00:00");
        modo.renovado_en = Some("2026-12-19T11:10:00+00:00".into());
        libres.recuperados = vec![Recuperado {
            modo_id: 7,
            host_id: 1,
            guardado: Some(guardado_de_prueba(7, 1)),
        }];
        conciliar(
            &mut libres,
            &[modo],
            &hosts,
            &HashSet::new(),
            "2026-12-19T11:20:00+00:00",
        );
        assert!(libres.vias[&7].hosts.is_empty());
        assert_eq!(libres.cierres.len(), 1);
        assert_eq!(
            libres.cierres.values().next().unwrap().motivo,
            MotivoFin::Arranque
        );
    }

    // ------------------------------------- correcciones de la revisión (S2)

    #[test]
    fn un_fallo_de_sudo_que_no_se_entiende_o_que_pide_terminal_va_hacia_el_rojo() {
        for (sudo, texto) in [
            (SudoPreparado::Desconocido, "desconocido"),
            (SudoPreparado::NecesitaTty, "necesita_tty"),
        ] {
            assert_eq!(sudo.como_texto(), texto);
            assert_eq!(SudoPreparado::de_texto(texto), Some(sudo));
            assert!(sudo.quiza_sin_clave());
            // Sin bloqueo: rojo (requiretty con NOPASSWD lo salta una terminal).
            let (sin_bloqueo, fila) = clase(&Ok(preparacion(Bloqueo::No, sudo)));
            assert_eq!(sin_bloqueo, ClasePreparado::Rojo, "{fila}");
            // Con bloqueo, también rojo (decisión de Hector del 19 dic).
            let (con_bloqueo, fila) = clase(&Ok(preparacion(Bloqueo::Setpriv, sudo)));
            assert_eq!(con_bloqueo, ClasePreparado::Rojo, "{fila}");
            assert!(fila.ends_with("la vía libre puede ser root"), "{fila}");
        }
        let (_, fila) = clase(&Ok(preparacion(Bloqueo::No, SudoPreparado::Desconocido)));
        assert!(fila.contains("no entiende"), "{fila}");
        let (_, fila) = clase(&Ok(preparacion(Bloqueo::No, SudoPreparado::NecesitaTty)));
        assert!(fila.contains("requiretty"), "{fila}");
        let necesita_tty = clasificar_preparacion(
            1,
            "web-01",
            false,
            &Ok(preparacion(Bloqueo::Setpriv, SudoPreparado::NecesitaTty)),
        );
        assert!(necesita_tty.sudo_sin_clave, "es NOPASSWD");
        let desconocido = clasificar_preparacion(
            1,
            "web-01",
            false,
            &Ok(preparacion(Bloqueo::Setpriv, SudoPreparado::Desconocido)),
        );
        assert!(!desconocido.sudo_sin_clave, "no se sabe");
    }

    #[test]
    fn otra_conexion_con_la_via_abierta_cierra_su_parte_y_no_aprovecha_lo_preparado() {
        let mut libres = Libres::default();
        let mut hosts = [host(1, "web-01")];
        hosts[0].usuario = Some("usuario1".into());
        let modo = modo_libre(7, vec![DestinoModo::Host(1)], "2026-12-19T11:00:00+00:00");
        libres.preparados.insert(
            1,
            preparado(
                &hosts[0],
                Ok(preparacion(Bloqueo::Setpriv, SudoPreparado::ConClave)),
            ),
        );
        conciliar(
            &mut libres,
            std::slice::from_ref(&modo),
            &hosts,
            &HashSet::new(),
            AHORA,
        );
        assert_eq!(fase(&libres, 7, 1), Some(Fase::Abierta));
        {
            let host = libres.vias.get_mut(&7).unwrap().hosts.get_mut(&1).unwrap();
            host.sudo = PermisoSudo::Permitido {
                clave: Some(Secreto::nuevo("x")),
            };
        }
        // Renombrar no cambia la conexión: sigue abierta.
        hosts[0].nombre = "web-1".into();
        conciliar(
            &mut libres,
            std::slice::from_ref(&modo),
            &hosts,
            &HashSet::new(),
            AHORA,
        );
        assert_eq!(fase(&libres, 7, 1), Some(Fase::Abierta));
        assert!(libres.cierres.is_empty());
        // Otro usuario: su parte se cierra (como descubierto) y lo preparado
        // para el usuario de antes se olvida.
        hosts[0].usuario = Some("usuario9".into());
        conciliar(
            &mut libres,
            std::slice::from_ref(&modo),
            &hosts,
            &HashSet::new(),
            AHORA,
        );
        assert_eq!(fase(&libres, 7, 1), None);
        let cierre = libres.cierres.values().next().expect("su cierre");
        assert_eq!(cierre.motivo, MotivoFin::Descubierto);
        assert!(!libres.preparados.contains_key(&1));
        assert!(!libres.vista().sudo_permitido(1));
        // Lo preparado para otra conexión tampoco vale al adoptarlo de nuevo.
        libres.cierres.clear();
        let viejo = {
            let mut otro = hosts[0].clone();
            otro.usuario = Some("usuario1".into());
            otro
        };
        libres.preparados.insert(
            1,
            preparado(
                &viejo,
                Ok(preparacion(Bloqueo::Setpriv, SudoPreparado::ConClave)),
            ),
        );
        conciliar(
            &mut libres,
            std::slice::from_ref(&modo),
            &hosts,
            &HashSet::new(),
            AHORA,
        );
        assert_eq!(fase(&libres, 7, 1), Some(Fase::SinPreparar));
        let adoptado = &libres.vias[&7].hosts[&1];
        assert!(adoptado.preparacion.is_none());
        assert!(matches!(adoptado.sudo, PermisoSudo::PidePermiso));
    }

    #[test]
    fn un_cierre_que_ya_termina_no_vuelve_a_escribir_su_fichero() {
        let mut libres = Libres::default();
        let hosts = [host(1, "web-01")];
        let modo = modo_libre(7, vec![DestinoModo::Host(1)], "2026-12-19T11:00:00+00:00");
        conciliar(&mut libres, &[modo], &hosts, &HashSet::new(), AHORA);
        let libre = RefLibre {
            modo_id: 7,
            host_id: 1,
        };
        let dir = Path::new("/nunca");
        assert!(libres.volcado(libre, dir, Instant::now()).is_some());
        conciliar(&mut libres, &[], &hosts, &HashSet::new(), AHORA);
        assert!(
            libres.volcado(libre, dir, Instant::now()).is_some(),
            "mientras se cierra, sí"
        );
        for cierre in libres.cierres.values_mut() {
            cierre.terminando = true;
        }
        assert!(libres.volcado(libre, dir, Instant::now()).is_none());
        libres.cierres.clear();
        assert!(libres.volcado(libre, dir, Instant::now()).is_none());
    }

    fn resumen_host_de_prueba(host_id: i64, en_rojo: bool, relleno: usize) -> ResumenHostLibre {
        ResumenHostLibre {
            host_id,
            host: format!("web-{host_id:02}"),
            recuentos: RecuentosLibre::default(),
            sudo_ventana: false,
            rutas_escritas: (0..20)
                .map(|indice| format!("/srv/{indice}/{}", "x".repeat(relleno)))
                .collect(),
            acciones: Vec::new(),
            snippets: Vec::new(),
            comprobacion: Comprobacion::Nada,
            cambios: Vec::new(),
            cambios_mas: 0,
            procesos: Vec::new(),
            procesos_mas: 0,
            procesos_disponibles: false,
            sin_hash: false,
            sin_mirar: 0,
            grupos_sin_comprobar: Vec::new(),
            en_rojo,
            retenida: false,
            ptrace: Ptrace::Cerrado,
        }
    }

    #[test]
    fn un_resumen_que_no_cabe_va_en_varios_del_mismo_modo_con_los_rojos_primero() {
        // Lo que cabe sale tal cual.
        let mut pequeno = resumen(7);
        pequeno.hosts = vec![resumen_host_de_prueba(1, false, 10)];
        assert_eq!(partes_de_resumen(pequeno.clone(), 64 * 1024), [pequeno]);
        // 40 hosts de unos 4 KB en partes de 32 KB.
        let tope = 32 * 1024;
        let mut grande = resumen(7);
        grande.agentes = vec!["claude".into()];
        grande.hosts = (1..=40)
            .map(|host_id| resumen_host_de_prueba(host_id, host_id % 3 == 0, 200))
            .collect();
        let partes = partes_de_resumen(grande.clone(), tope);
        assert!(partes.len() > 1, "{}", partes.len());
        let mut vistos = Vec::new();
        let mut horas = HashSet::new();
        for parte in &partes {
            assert!(bytes_codificados(parte) <= tope);
            assert!(
                crate::protocolo::codificar(&MensajeServidor::ResumenLibre(parte.clone()))
                    .unwrap()
                    .len()
                    < crate::protocolo::LINEA_MAXIMA
            );
            assert_eq!(parte.modo_id, 7);
            assert_eq!(parte.agentes, ["claude"]);
            assert!(horas.insert(parte.generado_epoca), "cada parte, su hora");
            vistos.extend(parte.hosts.iter().map(|host| (host.host_id, host.en_rojo)));
        }
        assert_eq!(vistos.len(), 40, "ningún host se pierde");
        let primer_verde = vistos.iter().position(|(_, rojo)| !rojo).unwrap();
        assert!(
            vistos[..primer_verde].iter().all(|(_, rojo)| *rojo)
                && vistos[primer_verde..].iter().all(|(_, rojo)| !rojo),
            "los rojos primero: {vistos:?}"
        );
        // Un host que no cabe solo se recorta (con sus cuentas) en vez de
        // romper la línea.
        let mut enorme = resumen(8);
        enorme.hosts = vec![resumen_host_de_prueba(1, true, 4000)];
        let partes = partes_de_resumen(enorme, tope);
        assert_eq!(partes.len(), 1);
        assert!(bytes_codificados(&partes[0]) <= tope);
        assert_eq!(partes[0].hosts[0].host_id, 1);
    }

    #[test]
    fn la_x_tambien_cuenta_y_corta_los_cierres_en_curso() {
        let mut libres = Libres::default();
        let hosts = [host(1, "web-01"), host(2, "app-01")];
        let uno = modo_libre(7, vec![DestinoModo::Host(1)], "2026-12-19T11:00:00+00:00");
        let otro = modo_libre(8, vec![DestinoModo::Host(2)], "2026-12-19T11:00:00+00:00");
        conciliar(
            &mut libres,
            &[uno.clone(), otro],
            &hosts,
            &HashSet::new(),
            AHORA,
        );
        for (modo_id, host_id) in [(7, 1), (8, 2)] {
            abierta(&mut libres, modo_id, host_id);
            libres
                .vias
                .get_mut(&modo_id)
                .unwrap()
                .hosts
                .get_mut(&host_id)
                .unwrap()
                .sudo = PermisoSudo::Permitido {
                clave: Some(Secreto::nuevo("x")),
            };
        }
        // La 8 se quita: se está cerrando (con la contraseña aún, para su E).
        conciliar(&mut libres, &[uno], &hosts, &HashSet::new(), AHORA);
        let cerrando = libres.cierres.values().next().unwrap();
        assert!(!cerrando.cortado);
        assert!(cerrando.via.hosts[&2].clave().is_some());
        // La X corta la abierta y la que se cerraba, y las dos cuentan.
        assert_eq!(libres.cortar_todo(epoca(AHORA)), 2);
        for cierre in libres.cierres.values() {
            assert!(cierre.cortado);
            assert!(cierre.via.hosts.values().all(|host| host.clave().is_none()));
        }
        assert_eq!(libres.cortar_todo(epoca(AHORA)), 0, "ya cortadas");
    }

    #[test]
    fn la_contrasena_se_retiene_donde_una_via_libre_hizo_algo() {
        let mut libres = Libres::default();
        let hosts = [host(1, "web-01"), host(2, "app-01")];
        let modo = modo_libre(
            7,
            vec![DestinoModo::Host(1), DestinoModo::Host(2)],
            "2026-12-19T11:00:00+00:00",
        );
        conciliar(&mut libres, &[modo], &hosts, &HashSet::new(), AHORA);
        abierta(&mut libres, 7, 1);
        abierta(&mut libres, 7, 2);
        // Sin nada hecho, nada que comparar.
        assert!(libres.retencion(1).is_none());
        assert!(libres.retencion(2).is_none());
        // Con la foto de antes tomada (algo iba a correr), se compara con ella.
        let base = Arc::new(foto_ab(10));
        {
            let host = libres.vias.get_mut(&7).unwrap().hosts.get_mut(&1).unwrap();
            host.foto_antes = FotoAntes::Tomada(Arc::clone(&base));
            host.base_arranque = Some(Arc::clone(&base));
        }
        let bases = libres.retencion(1).expect("hizo algo");
        assert_eq!(bases.len(), 1);
        assert!(bases[0].base.as_ref().is_some_and(|foto| **foto == *base));
        // Suspendida (un rojo tras perder el bloqueo), igual.
        libres
            .vias
            .get_mut(&7)
            .unwrap()
            .hosts
            .get_mut(&1)
            .unwrap()
            .fase = Fase::Suspendida {
            motivo: "rojo".into(),
        };
        assert!(libres.retencion(1).is_some());
        // Cerrándose, igual; y una foto de antes fallida no da con qué comparar.
        {
            let host = libres.vias.get_mut(&7).unwrap().hosts.get_mut(&2).unwrap();
            host.foto_antes = FotoAntes::Fallida;
        }
        conciliar(&mut libres, &[], &hosts, &HashSet::new(), AHORA);
        assert!(libres.vias.is_empty());
        assert!(libres.retencion(1).is_some());
        assert_eq!(
            libres.retencion(2),
            Some(vec![Retenida {
                base: None,
                procesos_desde: None,
                aceptados: ProcesosVistos::default(),
            }])
        );
        // Acabado el cierre, se retiene solo lo que no salió limpio (revisión
        // de cierre, L2): su retención suelta.
        libres.cierres.clear();
        assert!(libres.retencion(1).is_none());
        libres.guardar_suelta(1, suelta(Some(&base), Some(5), None), false);
        assert!(libres.retencion(1).is_some());
        assert!(libres.retencion(2).is_none());
        // Un «sin comprobar» guardado para `r` ya no es lo que retiene: sin su
        // retención suelta, nada.
        libres.quitar_sueltas(1);
        libres.guardar_reintentable((7, 1), reintentable(Instant::now()));
        assert!(libres.retencion(1).is_none());
    }

    /// La retención suelta de prueba (sin `r`).
    fn suelta(base: Option<&Arc<Foto>>, desde: Option<i64>, por_r: Option<i64>) -> RetenidaSuelta {
        RetenidaSuelta {
            base: base.cloned(),
            procesos_desde: desde,
            aceptados: ProcesosVistos::default(),
            ptrace: false,
            motivo: "procesos_vivos".to_string(),
            desde_epoca: 1_700_000_000,
            por_r,
        }
    }

    /// Un «sin comprobar» guardado para `r`, que caduca en `expira`.
    fn reintentable(expira: Instant) -> Reintentable {
        Reintentable {
            nombre: "web-01".into(),
            desde_epoca: 1,
            hasta_epoca: 2,
            motivo: MotivoFin::Quitado,
            agentes: Vec::new(),
            foto_antes: FotoAntes::NoTomada,
            foto_e: None,
            procesos_desde: None,
            recuentos: RecuentosLibre::default(),
            sudo_ventana: false,
            rutas_escritas: Vec::new(),
            acciones: Vec::new(),
            snippets: Vec::new(),
            expira,
            en_curso: false,
        }
    }

    /// Revisión de cierre (L3): la retención de un «sin comprobar» no se pierde
    /// con el tope de los guardados para `r` ni con su hora, y por host tiene su
    /// propio tope, que al llenarse retiene más (una sin base), nunca menos.
    #[test]
    fn la_retencion_no_se_pierde_por_tope_ni_por_tiempo() {
        let mut libres = Libres::default();
        let base = Arc::new(foto_ab(10));
        let ahora = Instant::now();
        // 17 hosts «sin comprobar»: el 17.º expulsa de `r` al más viejo...
        for host_id in 1..=17 {
            libres.guardar_reintentable(
                (7, host_id),
                reintentable(ahora + Duration::from_secs(u64::try_from(host_id).unwrap())),
            );
            libres.guardar_suelta(host_id, suelta(Some(&base), Some(5), Some(7)), false);
        }
        assert_eq!(libres.reintentables.len(), MAX_REINTENTABLES);
        assert!(!libres.reintentables.contains_key(&(7, 1)));
        // ...pero no de la retención.
        for host_id in 1..=17 {
            assert!(libres.retencion(host_id).is_some(), "{host_id}");
        }
        // Pasada la hora de `r`, igual.
        libres.podar(ahora + GUARDA_REINTENTABLE + Duration::from_secs(60));
        assert!(libres.reintentables.is_empty());
        assert!((1..=17).all(|host_id| libres.retencion(host_id).is_some()));
        // Por host, al pasar del tope se funden en una sin base (la primera
        // contraseña dará aviso) con los procesos desde la más vieja.
        for desde in 0..i64::try_from(MAX_SUELTAS_POR_HOST).unwrap() {
            libres.guardar_suelta(1, suelta(Some(&base), Some(100 + desde), None), false);
        }
        let retenidas = libres.retencion(1).expect("retiene");
        assert_eq!(
            retenidas,
            [Retenida {
                base: None,
                procesos_desde: Some(5),
                aceptados: ProcesosVistos::default(),
            }]
        );
        // Con una de procesos sin saber, los procesos quedan sin saber.
        libres.guardar_suelta(2, suelta(Some(&base), None, None), false);
        assert_eq!(
            libres.herencia(2).map(|herencia| herencia.procesos_desde),
            Some(None)
        );
    }

    /// Revisión de cierre (L2 y L3): qué deja el cierre de un host. Limpio (la
    /// foto de antes comparada, sin cambios en A, B ni C y sin procesos de la
    /// vía): nada. Con un proceso, un «y N más», sin poder darlos, un cambio en
    /// A, B o C, un grupo de esos sin comprobar o sin foto de antes: su
    /// retención, con la base de la vía. «Sin comprobar»: también, y `r` la
    /// puede quitar; con otra conexión o fuera del inventario, sin base.
    #[test]
    fn lo_que_deja_el_cierre_de_un_host_que_no_sale_limpio() {
        let base = Arc::new(foto_ab(10));
        let datos = |destino: Result<(), &'static str>, heredada: bool| DatosCierre {
            nombre: "web-01".into(),
            actividad: true,
            destino: destino.map(|()| DestinoLibre {
                host: host(1, "web-01"),
                hosts: HashMap::new(),
                solicitante: None,
            }),
            foto_antes: FotoAntes::Tomada(Arc::clone(&base)),
            foto_e: None,
            base_arranque: Some(Arc::clone(&base)),
            procesos_aceptados: ProcesosVistos::default(),
            procesos_desde: Some(5),
            heredada,
            ptrace_abierto: false,
        };
        let sin_procesos = Procesos {
            disponible: true,
            lista: Vec::new(),
            mas: 0,
            huella: String::new(),
        };
        let con = |grupo: Grupo| Comparacion {
            cambios: vec![foto::CambioFoto {
                clase: foto::ClaseCambio::Nuevo,
                grupo,
                ruta: "~/x".into(),
                aspectos: foto::Aspectos::default(),
            }],
            ..Comparacion::default()
        };
        let limpio: Comprobado = Ok((Some(Comparacion::default()), Some(sin_procesos.clone())));
        assert!(cierre_limpio(&limpio));
        assert_eq!(
            suelta_del_cierre(&datos(Ok(()), false), Some(&limpio), 7),
            None
        );
        assert_eq!(
            suelta_del_cierre(&datos(Ok(()), false), None, 7),
            None,
            "sin actividad"
        );
        // Un cambio en D (el sistema, sin sudo) no retiene: no es el arranque.
        let en_d: Comprobado = Ok((Some(con(Grupo::D)), Some(sin_procesos.clone())));
        assert!(cierre_limpio(&en_d));
        let sucios: Vec<Comprobado> = vec![
            Ok((Some(con(Grupo::A)), Some(sin_procesos.clone()))),
            Ok((Some(con(Grupo::B)), Some(sin_procesos.clone()))),
            Ok((Some(con(Grupo::C)), Some(sin_procesos.clone()))),
            Ok((
                Some(Comparacion {
                    grupos_sin_comprobar: vec![Grupo::C],
                    ..Comparacion::default()
                }),
                Some(sin_procesos.clone()),
            )),
            Ok((
                Some(Comparacion::default()),
                Some(Procesos {
                    lista: vec![foto::Proceso {
                        pid: 77,
                        inicio_epoca: 9,
                        args: "sleep 600".into(),
                    }],
                    ..sin_procesos.clone()
                }),
            )),
            Ok((
                Some(Comparacion::default()),
                Some(Procesos {
                    mas: 3,
                    ..sin_procesos.clone()
                }),
            )),
            Ok((
                Some(Comparacion::default()),
                Some(Procesos {
                    disponible: false,
                    ..Procesos::default()
                }),
            )),
            Ok((Some(Comparacion::default()), None)),
            Ok((None, Some(sin_procesos.clone()))),
        ];
        for comprobado in &sucios {
            assert!(!cierre_limpio(comprobado), "{comprobado:?}");
            let dejada =
                suelta_del_cierre(&datos(Ok(()), false), Some(comprobado), 7).expect("retiene");
            assert_eq!(dejada.base, Some(Arc::clone(&base)));
            assert_eq!(dejada.procesos_desde, Some(5));
            assert_eq!(dejada.por_r, None);
            assert!(!dejada.ptrace);
        }
        // «Sin comprobar»: con la base y con `r` (si no heredó otra).
        let sin_comprobar: Comprobado = Err("no responde".into());
        let con_r =
            suelta_del_cierre(&datos(Ok(()), false), Some(&sin_comprobar), 7).expect("retiene");
        assert_eq!(con_r.base, Some(Arc::clone(&base)));
        assert_eq!(con_r.procesos_desde, Some(5));
        assert_eq!(con_r.por_r, Some(7));
        assert_eq!(con_r.motivo, "sin_comprobar");
        let sin_r =
            suelta_del_cierre(&datos(Ok(()), true), Some(&sin_comprobar), 7).expect("retiene");
        assert_eq!(sin_r.base, Some(Arc::clone(&base)));
        assert_eq!(sin_r.por_r, None);
        // Otra conexión o fuera del inventario: sin base, sin `r`.
        for motivo in [OTRA_CONEXION, SIN_INVENTARIO] {
            let otra: Comprobado = Err(motivo.into());
            let dejada =
                suelta_del_cierre(&datos(Err(motivo), false), Some(&otra), 7).expect("retiene");
            assert_eq!(dejada.base, None, "{motivo}");
            assert_eq!(dejada.procesos_desde, Some(5));
            assert_eq!(dejada.por_r, None);
        }
    }

    /// Revisión de cierre (L2): una vía nueva de un host cuya vía anterior no
    /// acabó limpia hereda su base y sus procesos (no empieza de cero), y la
    /// foto de antes de la nueva no la sustituye; la retención suelta sigue
    /// hasta que algo la quite.
    #[test]
    fn una_via_nueva_hereda_la_retencion_de_la_anterior() {
        let mut libres = Libres::default();
        let hosts = [host(1, "web-01")];
        let base = Arc::new(foto_ab(10));
        let mut aceptados = ProcesosVistos::default();
        aceptados.conocidos.insert((4242, 3));
        libres.guardar_suelta(
            1,
            RetenidaSuelta {
                aceptados: aceptados.clone(),
                ..suelta(Some(&base), Some(3), Some(7))
            },
            false,
        );
        let modo = modo_libre(8, vec![DestinoModo::Host(1)], "2026-12-19T11:00:00+00:00");
        conciliar(&mut libres, &[modo], &hosts, &HashSet::new(), AHORA);
        let host = libres.vias.get_mut(&8).unwrap().hosts.get_mut(&1).unwrap();
        assert!(host.heredada);
        assert!(host
            .base_arranque
            .as_ref()
            .is_some_and(|foto| **foto == *base));
        assert_eq!(host.procesos_desde, Some(3));
        assert_eq!(host.procesos_aceptados, aceptados);
        // La foto de antes de la vía nueva (más tarde) no mueve ni la base ni
        // el inicio de los procesos.
        host.fijar_procesos_desde(Some(1_700_000_000));
        assert_eq!(host.procesos_desde, Some(3));
        // Sin actividad en la vía nueva, la retención es la suelta.
        assert!(libres.retencion(1).is_some());
        assert!(libres.quitar_sueltas(1));
        assert!(libres.retencion(1).is_none());
        // Sin heredar, la foto de antes fija el inicio.
        let mut nuevo = HostLibre::nuevo(2, "app-01".into());
        nuevo.fijar_procesos_desde(Some(1_700_000_000));
        assert_eq!(nuevo.procesos_desde, Some(1_700_000_000 - MARGEN_PROCESOS));
    }

    /// Revisión de cierre (L7): lo recuperado de los ficheros de estado al
    /// arrancar retiene la contraseña antes de la primera conciliación (y
    /// aunque no llegue), con su foto de antes; un fichero ilegible, sin base.
    /// Lo que no hizo nada no retiene.
    #[test]
    fn lo_recuperado_al_arrancar_retiene_antes_de_conciliar() {
        let mut libres = Libres::default();
        let mut guardado = guardado_de_prueba(7, 1);
        guardado.foto_antes = FotoGuardada::Tomada(foto_ab(10));
        guardado.procesos_desde = Some(5);
        libres.recuperados.push(Recuperado {
            modo_id: 7,
            host_id: 1,
            guardado: Some(guardado),
        });
        libres.recuperados.push(Recuperado {
            modo_id: 7,
            host_id: 2,
            guardado: None,
        });
        let mut sin_nada = guardado_de_prueba(7, 3);
        sin_nada.foto_antes = FotoGuardada::NoTomada;
        sin_nada.recuentos = RecuentosLibre::default();
        libres.recuperados.push(Recuperado {
            modo_id: 7,
            host_id: 3,
            guardado: Some(sin_nada),
        });
        let uno = libres.retencion(1).expect("retiene el 1");
        assert!(uno[0]
            .base
            .as_ref()
            .is_some_and(|foto| **foto == foto_ab(10)));
        assert_eq!(uno[0].procesos_desde, Some(5));
        assert_eq!(
            libres.retencion(2),
            Some(vec![Retenida {
                base: None,
                procesos_desde: None,
                aceptados: ProcesosVistos::default(),
            }])
        );
        assert!(libres.retencion(3).is_none(), "no hizo nada");
        assert!(libres.retencion(4).is_none());
    }

    /// Decisión de Hector (19 dic): las órdenes de lectura de un host con vía
    /// libre corren con su bloqueo, abierta, suspendida o cerrándose; sin vía,
    /// sin preparar o preparada sin bloqueo, como siempre.
    #[test]
    fn las_lecturas_llevan_el_bloqueo_del_host_mientras_tenga_via_libre() {
        let mut libres = Libres::default();
        let hosts = [host(1, "web-01"), host(2, "app-01"), host(3, "db-01")];
        let modo = modo_libre(
            7,
            vec![
                DestinoModo::Host(1),
                DestinoModo::Host(2),
                DestinoModo::Host(3),
            ],
            "2026-12-19T11:00:00+00:00",
        );
        conciliar(&mut libres, &[modo], &hosts, &HashSet::new(), AHORA);
        // Sin preparar: sin bloqueo conocido, como siempre.
        assert_eq!(libres.bloqueo_de_lectura(1), None);
        assert_eq!(libres.bloqueo_de_lectura(9), None, "sin vía libre");
        let preparar = |libres: &mut Libres, id: i64, bloqueo: Bloqueo, sudo: SudoPreparado| {
            let host = libres.vias.get_mut(&7).unwrap().hosts.get_mut(&id).unwrap();
            let resultado = Ok(preparacion(bloqueo, sudo));
            host.aplicar_preparado(
                &Preparado {
                    fila: clasificar_preparacion(id, "x", false, &resultado),
                    preparacion: resultado,
                    instante: Instant::now(),
                    conexion: hosts[0].clone(),
                },
                false,
            );
        };
        preparar(&mut libres, 1, Bloqueo::Setpriv, SudoPreparado::ConClave);
        preparar(&mut libres, 2, Bloqueo::Python3, SudoPreparado::SinClave);
        preparar(&mut libres, 3, Bloqueo::No, SudoPreparado::ConClave);
        assert_eq!(libres.bloqueo_de_lectura(1), Some(Bloqueo::Setpriv));
        // Suspendida (el rojo con NOPASSWD), con su bloqueo.
        assert!(matches!(
            libres.vias[&7].hosts[&2].fase,
            Fase::Suspendida { .. }
        ));
        assert_eq!(libres.bloqueo_de_lectura(2), Some(Bloqueo::Python3));
        // Preparada sin bloqueo: como siempre.
        assert_eq!(libres.bloqueo_de_lectura(3), None);
        // Cerrándose, igual; acabado el cierre, como siempre.
        conciliar(&mut libres, &[], &hosts, &HashSet::new(), AHORA);
        assert!(libres.vias.is_empty());
        assert_eq!(libres.bloqueo_de_lectura(1), Some(Bloqueo::Setpriv));
        libres.cierres.clear();
        assert_eq!(libres.bloqueo_de_lectura(1), None);
    }

    #[test]
    fn el_cerrojo_de_sudo_es_uno_por_host_y_se_olvida_cuando_nadie_lo_tiene() {
        let mut libres = Libres::default();
        let uno = libres.cerrojo_sudo(1);
        let otra_vez = libres.cerrojo_sudo(1);
        assert!(Arc::ptr_eq(&uno, &otra_vez));
        assert!(!Arc::ptr_eq(&uno, &libres.cerrojo_sudo(2)));
        let lectura = Arc::clone(&uno).try_read_owned().expect("de lectura");
        assert!(
            Arc::clone(&uno).try_write_owned().is_err(),
            "con una ejecución libre, nada de contraseña"
        );
        drop(lectura);
        drop((uno, otra_vez));
        libres.podar(Instant::now());
        assert!(libres.cerrojos_sudo.is_empty());
    }
}
