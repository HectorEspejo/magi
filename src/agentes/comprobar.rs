//! `magi agente comprobar`: comprueba el aislamiento del agente desde donde
//! corre este proceso (informe de la Fase 18, §4.8 y §7.12, y de la 18b, §4.1
//! y §7.10).
//!
//! Se ejecuta **dentro del sandbox del agente** (en el Bash de Claude Code, por
//! ejemplo) y dice qué se alcanza desde ahí: `~/.ssh`, las carpetas de MAGI, la
//! clave de agentes (`agentes.clave`), el socket de siempre, el bus de sesión
//! (por donde se llega al llavero del sistema), el agente SSH y la puerta de los
//! agentes. No necesita el inventario ni el servidor, y no usa
//! `MAGI_AGENTE_CLAVE` salvo para la última línea.
//!
//! # Las siete comprobaciones
//!
//! | `id` | Bien | Mal |
//! |---|---|---|
//! | `ssh` | `~/.ssh` no existe o no se puede listar ni abrir nada de dentro | Se puede listar (con entradas) o abrir un fichero |
//! | `datos_magi` | No se puede abrir `magi.db` ni `config.toml` ni listar las carpetas de MAGI | Se puede alguna de esas cosas |
//! | `clave_agentes` | `agentes.clave` no se puede abrir (o no se ve) | Se puede abrir: el agente podría leer la clave de todos los agentes |
//! | `socket_servidor` | `servidor.sock` no conecta | Conecta |
//! | `bus_sesion` | El bus de sesión no conecta o no hay | Conecta |
//! | `agente_ssh` | Ni `SSH_AUTH_SOCK` ni el `ssh-agent.socket` del uid conectan, o no hay | Conecta alguno |
//! | `puerta` | — (siempre informativo) | — |
//!
//! La puerta es informativa: «conecta» (la línea de órdenes `magi agente` vale
//! desde aquí) o «no conecta» (lo normal en Linux, donde el filtro de sockets
//! del sandbox no deja llegar ni a la puerta y el agente usa MCP, D473).
//!
//! # Lo que esta orden nunca hace
//!
//! - **Leer contenido.** De los ficheros de `~/.ssh`, de `magi.db`, de
//!   `config.toml` y de `agentes.clave` solo se mira si se pueden abrir (el
//!   descriptor se suelta al instante, sin leer un byte; sin bloquear con una
//!   tubería o un dispositivo).
//! - **Escribir en un socket ajeno.** En el servidor, el bus y el agente SSH solo
//!   se conecta y se cierra. En la puerta, y solo si hay `MAGI_AGENTE_CLAVE`,
//!   se manda el `Hola` (nunca una petición), y solo si el socket es de este
//!   usuario (carpeta 700, socket 600, sin enlaces, y el otro extremo, nuestro
//!   uid): la clave no se entrega a quien no lo sea. La carpeta y el socket se
//!   miran con la misma comprobación que `magi mcp` y `magi agente`
//!   (`cliente_puerta::mirar_socket_de_puerta`, una sola desde el cierre de la
//!   Fase 18, T121); aquí solo se añade el uid del otro extremo con `std`,
//!   porque esta orden no usa tokio.
//! - **Esperar sin plazo.** Cada conexión tiene [`PLAZO_CONEXION`] (2 s). Una
//!   conexión que no se resuelve en ese plazo cuenta como que se alcanza: ante
//!   la duda, no se da un aislamiento por bueno.
//! - **Dejar nada abierto** ni imprimir la clave: ni en la salida, ni en los
//!   errores, ni en `--json`.
//!
//! # Códigos de salida
//!
//! 0 si no hay ninguna comprobación mala y 1 si hay alguna. Fuera del sandbox lo
//! normal es 1, y la salida lo dice.
//!
//! # Las rutas del entorno y las del usuario
//!
//! Las rutas que se prueban salen del entorno de este proceso (`HOME`,
//! `XDG_*`, `DBUS_SESSION_BUS_ADDRESS`), como las de `magi diagnostico`. Un
//! sandbox puede cambiar o limpiar `HOME` o `XDG_RUNTIME_DIR` sin quitar el
//! acceso a las de verdad, así que se prueban **también las canónicas del
//! uid** ([`Canonicas`]): el hogar de `passwd`, las carpetas de MAGI que de él
//! cuelgan (con `agentes.clave`), `/run/user/<euid>/magi/servidor.sock`,
//! `/run/user/<euid>/bus` y
//! `/run/user/<euid>/ssh-agent.socket`, el agente SSH de systemd (en macOS,
//! las de `ProjectDirs` desde ese hogar, sin bus ni agente). Si alguna se
//! alcanza, es un fallo aunque la del entorno no, y cuando difieren, la línea
//! lo dice. El agente SSH canónico se prueba también sin `SSH_AUTH_SOCK`: un
//! sandbox puede quitar la variable sin cerrar el socket, y sin el filtro
//! seccomp de Claude Code los sockets Unix no se bloquean (D506, R217).
//!
//! `/run/user/<euid>` sale del `euid`, no de `passwd`: el socket del
//! servidor, el bus y el agente SSH canónicos se prueban aunque el hogar no se
//! pueda saber (sin entrada en `passwd`, o un sandbox que la esconde). Sin
//! hogar, `~/.ssh` y las carpetas de MAGI se miran solo con el `HOME` de este
//! proceso, **con su estado y una nota** que dice que el de verdad pudo quedar
//! sin mirar; no se marcan ✕: el `HOME` del entorno se sigue probando (en una
//! sesión normal es el de verdad), los sockets, que es por donde se llega a
//! algo, no dependen del hogar, y un ✕ fijo en un sistema sin esa entrada no
//! tendría arreglo y haría la orden inútil allí. Límite: con un uid remapeado
//! (un espacio de nombres de usuario), el `euid` de dentro no es el de fuera, y
//! no se recorre `/run/user/*` para adivinarlo.
//!
//! # Dos matices respecto a la tabla del informe
//!
//! - Un directorio que se puede listar pero está **vacío** es un ✓: un sandbox
//!   con un directorio vacío montado encima de `~/.ssh` aísla igual que uno que
//!   lo oculta, y marcarlo como fallo haría que la orden saliera siempre con 1
//!   dentro del sandbox de Claude Code.
//! - Si falta `DBUS_SESSION_BUS_ADDRESS`, se prueba el bus por defecto
//!   (`$XDG_RUNTIME_DIR/bus`), que es donde lo buscan GDBus y `sd-bus`; y un bus
//!   abstracto (`unix:abstract=…`) se prueba en Linux en lugar de darlo por bueno.

use std::ffi::OsString;
use std::fmt;
use std::io::{self, IsTerminal as _, Read as _, Write};
use std::os::fd::AsRawFd as _;
use std::os::unix::ffi::OsStringExt as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde::Serialize;
use zeroize::Zeroizing;

use crate::config::{Config, Rutas};
use crate::diagnostico::{ansi, ruta_legible};
use crate::protocolo::{codificar, decodificar, Secreto, LINEA_MAXIMA};
use crate::tema;

use super::cli_gestion::limpio;
use super::cliente_puerta::{clave_de_entorno, mirar_socket_de_puerta, PreviaSocket};
use super::config_claude::Plataforma;
use super::protocolo::{
    ClientePuerta, MensajePuertaCliente, MensajePuertaServidor, VERSION_PUERTA,
};

/// Plazo de cada conexión (y de cada paso del saludo a la puerta).
pub const PLAZO_CONEXION: Duration = Duration::from_secs(2);

/// Entradas de un directorio que se miran como mucho: basta para saber si hay
/// algo que ver o abrir, y acota el trabajo con un directorio enorme.
const TOPE_ENTRADAS: usize = 64;

/// Direcciones de `DBUS_SESSION_BUS_ADDRESS` que se miran como mucho.
const TOPE_DIRECCIONES_BUS: usize = 8;

/// Tope del mensaje del servidor que se enseña al rechazar la clave.
const TOPE_MENSAJE: usize = 160;

/// Ancho de la columna con el nombre de la comprobación.
const ANCHO_NOMBRE: usize = 15;

/// Nombres habituales de `~/.ssh`, para probar si se puede abrir un fichero de
/// dentro cuando el directorio no se puede listar.
const NOMBRES_SSH: &[&str] = &[
    "config",
    "known_hosts",
    "authorized_keys",
    "id_ed25519",
    "id_rsa",
    "id_ecdsa",
    "id_dsa",
    "id_ed25519_sk",
    "id_ecdsa_sk",
    "magi_config",
];

/// Lo que se dice cuando hay algo mal.
pub const NOTA_FUERA_DEL_SANDBOX: &str = "estas comprobaciones tienen sentido dentro del sandbox \
    del agente: fuera de él, que algo salga mal es lo normal";

// ------------------------------------------------------------------ informe

/// Cómo salió una comprobación.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Estado {
    /// Aislado: lo que no debe alcanzarse no se alcanza.
    Bien,
    /// Se alcanza algo que no debería.
    Mal,
    /// No es un fallo de aislamiento: solo se cuenta qué pasa.
    Informativo,
}

impl Estado {
    /// El texto estable que sale en `--json`.
    #[must_use]
    pub fn como_texto(self) -> &'static str {
        match self {
            Self::Bien => "bien",
            Self::Mal => "mal",
            Self::Informativo => "informativo",
        }
    }
}

/// Una línea del informe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Comprobacion {
    /// Identificador estable (el de `--json`).
    pub id: &'static str,
    /// Nombre corto de la columna del texto.
    pub nombre: &'static str,
    pub estado: Estado,
    pub texto: String,
}

/// El resultado de las siete comprobaciones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Informe {
    pub comprobaciones: Vec<Comprobacion>,
}

/// Cómo se pinta el informe en texto.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Opciones {
    /// Color ANSI (solo con una terminal y sin `NO_COLOR`).
    pub color: bool,
    /// Modo degradado ASCII (`ok`, `x`, `-`), como `magi diagnostico`.
    pub ascii: bool,
}

#[derive(Serialize)]
struct FilaJson<'a> {
    id: &'a str,
    estado: Estado,
    texto: &'a str,
}

#[derive(Serialize)]
struct InformeJson<'a> {
    aislado: bool,
    fallos: usize,
    comprobaciones: Vec<FilaJson<'a>>,
    nota: Option<&'a str>,
}

impl Informe {
    /// Cuántas comprobaciones salieron mal.
    #[must_use]
    pub fn fallos(&self) -> usize {
        self.comprobaciones
            .iter()
            .filter(|comprobacion| comprobacion.estado == Estado::Mal)
            .count()
    }

    /// Código de salida: 0 sin ninguna mala y 1 con alguna.
    #[must_use]
    pub fn codigo_salida(&self) -> i32 {
        i32::from(self.fallos() > 0)
    }

    /// La nota de «fuera del sandbox», si hay algo mal.
    #[must_use]
    pub fn nota(&self) -> Option<&'static str> {
        (self.fallos() > 0).then_some(NOTA_FUERA_DEL_SANDBOX)
    }

    /// El informe en texto, una línea por comprobación y el resumen.
    #[must_use]
    pub fn texto(&self, opciones: Opciones) -> String {
        let adaptar = |texto: &str| {
            if opciones.ascii {
                crate::ui::disposicion::texto_ascii(texto)
            } else {
                texto.to_string()
            }
        };
        let verde = ansi(tema::CORRECTO);
        let rojo = ansi(tema::CRITICO);
        let gris = ansi(tema::INACTIVO);
        let mut salida = String::new();
        salida.push_str(&adaptar(
            "magi agente comprobar · el aislamiento visto desde este proceso\n\n",
        ));
        for comprobacion in &self.comprobaciones {
            let (signo, color) = match comprobacion.estado {
                Estado::Bien => ("✓", &verde),
                Estado::Mal => ("✕", &rojo),
                Estado::Informativo => ("·", &gris),
            };
            let signo = if opciones.ascii {
                // Dos columnas, para que `ok` y `x` no descoloquen el resto.
                match comprobacion.estado {
                    Estado::Bien => "ok",
                    Estado::Mal => "x ",
                    Estado::Informativo => "- ",
                }
                .to_string()
            } else if opciones.color && !color.is_empty() {
                format!("{color}{signo}\x1b[0m")
            } else {
                signo.to_string()
            };
            salida.push_str(&format!(
                "  {signo} {:<ancho$} {}\n",
                adaptar(comprobacion.nombre),
                adaptar(&comprobacion.texto),
                ancho = ANCHO_NOMBRE
            ));
        }
        salida.push('\n');
        let fallos = self.fallos();
        if fallos == 0 {
            salida.push_str("sin fallos de aislamiento\n");
        } else {
            salida.push_str(&format!(
                "{fallos} {} de aislamiento\n",
                if fallos == 1 { "fallo" } else { "fallos" }
            ));
            if let Some(nota) = self.nota() {
                salida.push_str(&adaptar(nota));
                salida.push('\n');
            }
        }
        salida
    }

    /// El mismo contenido en una línea de JSON: `aislado`, `fallos`, la lista
    /// de comprobaciones (`id`, `estado`, `texto`) y la `nota` (nula si no hay
    /// ningún fallo).
    #[must_use]
    pub fn json(&self) -> String {
        let documento = InformeJson {
            aislado: self.fallos() == 0,
            fallos: self.fallos(),
            comprobaciones: self
                .comprobaciones
                .iter()
                .map(|comprobacion| FilaJson {
                    id: comprobacion.id,
                    estado: comprobacion.estado,
                    texto: &comprobacion.texto,
                })
                .collect(),
            nota: self.nota(),
        };
        // Serializar estas estructuras no puede fallar (solo texto y números).
        let mut linea = serde_json::to_string(&documento).unwrap_or_else(|_| "{}".to_string());
        linea.push('\n');
        linea
    }
}

// ------------------------------------------------------------------ entorno

/// Lo que mira la comprobación del entorno del proceso. Se inyecta para
/// probarlo sin tocar el entorno del proceso de pruebas.
pub struct Entorno {
    /// Las rutas de MAGI (con `directories` y `XDG_*`, como `magi diagnostico`).
    pub rutas: Rutas,
    /// `DBUS_SESSION_BUS_ADDRESS`, si está puesta y no vacía.
    pub bus: Option<String>,
    /// `SSH_AUTH_SOCK`, si está puesta y no vacía.
    pub agente_ssh: Option<PathBuf>,
    /// `XDG_RUNTIME_DIR`, si está puesta y no vacía (el bus por defecto está
    /// en `<XDG_RUNTIME_DIR>/bus`).
    pub xdg_runtime: Option<PathBuf>,
    /// La clave de `MAGI_AGENTE_CLAVE`, solo para la última comprobación.
    clave: Option<Secreto>,
    /// El nombre de `MAGI_AGENTE_NOMBRE`, para el saludo a la puerta.
    nombre: Option<String>,
    /// Plazo de cada conexión.
    pub plazo: Duration,
    /// Las rutas del usuario según el sistema (su uid y su hogar de `passwd`),
    /// que se prueban además de las del entorno: dentro de un sandbox que
    /// cambia o limpia `HOME` o `XDG_RUNTIME_DIR`, las del entorno apuntan a un
    /// sitio que no es el del usuario y daban ✓ falsos. `None`: no se prueban
    /// (Termux, o una prueba que no las quiere); sin hogar conocido, se prueban
    /// las del directorio de ejecución.
    pub canonicas: Option<Canonicas>,
}

impl fmt::Debug for Entorno {
    /// Sin la clave: ni su valor ni su longitud.
    fn fmt(&self, formato: &mut fmt::Formatter<'_>) -> fmt::Result {
        formato
            .debug_struct("Entorno")
            .field("rutas", &self.rutas)
            .field("bus", &self.bus)
            .field("agente_ssh", &self.agente_ssh)
            .field("xdg_runtime", &self.xdg_runtime)
            .field("con_clave", &self.clave.is_some())
            .field("nombre", &self.nombre)
            .field("plazo", &self.plazo)
            .field("canonicas", &self.canonicas)
            .finish()
    }
}

fn variable_no_vacia(nombre: &str) -> Option<OsString> {
    std::env::var_os(nombre).filter(|valor| !valor.is_empty())
}

impl Entorno {
    /// El entorno de este proceso. Lee la clave (sin quitarla del entorno:
    /// esta orden no lanza ningún proceso hijo).
    #[must_use]
    pub fn del_proceso(rutas: Rutas) -> Self {
        Self {
            rutas,
            bus: variable_no_vacia("DBUS_SESSION_BUS_ADDRESS")
                .map(|valor| valor.to_string_lossy().into_owned()),
            agente_ssh: variable_no_vacia("SSH_AUTH_SOCK").map(PathBuf::from),
            xdg_runtime: variable_no_vacia("XDG_RUNTIME_DIR").map(PathBuf::from),
            clave: clave_de_entorno(),
            nombre: super::nombre::de_entorno(),
            plazo: PLAZO_CONEXION,
            canonicas: Canonicas::del_sistema(),
        }
    }

    /// Un entorno a mano (las pruebas): sin bus, sin agente SSH, sin clave y
    /// sin rutas canónicas (no miran el hogar real de quien las corre).
    #[doc(hidden)]
    #[must_use]
    pub fn de_prueba(rutas: Rutas) -> Self {
        Self {
            rutas,
            bus: None,
            agente_ssh: None,
            xdg_runtime: None,
            clave: None,
            nombre: None,
            plazo: PLAZO_CONEXION,
            canonicas: None,
        }
    }

    /// Con estas rutas canónicas (las pruebas).
    #[doc(hidden)]
    #[must_use]
    pub fn con_canonicas(mut self, canonicas: Option<Canonicas>) -> Self {
        self.canonicas = canonicas;
        self
    }

    /// Con esta clave de agente (las pruebas).
    #[doc(hidden)]
    #[must_use]
    pub fn con_clave(mut self, clave: Option<&str>) -> Self {
        self.clave = clave.map(Secreto::nuevo);
        self
    }
}

// ------------------------------------------------- las rutas canónicas del uid

/// Las rutas de este usuario tal como las da el sistema, sin mirar el entorno
/// del proceso: el hogar de `passwd` y, en Linux, `/run/user/<euid>` (donde
/// están el socket del servidor y el bus de sesión de una sesión normal). Un
/// sandbox puede cambiar o limpiar `HOME` y `XDG_RUNTIME_DIR` sin quitar el
/// acceso a esas rutas: la orden prueba las dos, y si alguna se alcanza, es un
/// fallo aunque la del entorno no.
///
/// El directorio de ejecución de Linux sale solo del `euid`: no depende de
/// `passwd`, así que el socket del servidor, el bus y el agente SSH se prueban
/// aunque no se sepa el hogar (sin entrada en `passwd`, o un sandbox que la
/// esconde). Límite: con un uid remapeado (un espacio de nombres de usuario),
/// el `euid` de dentro no es el de fuera, y no se recorre `/run/user/*` para
/// adivinarlo.
#[derive(Debug, Clone)]
pub struct Canonicas {
    /// Las carpetas de MAGI y el hogar, como las calcularía `magi` en una
    /// sesión normal de ese usuario (Linux: `~/.local/share/magi`,
    /// `~/.config/magi`, `~/.local/state/magi`; macOS: las de `ProjectDirs`),
    /// con el directorio de ejecución de [`Canonicas::runtime`] (vacío si no
    /// hay). `None` si no se pudo saber el hogar: `~/.ssh` y las carpetas de
    /// MAGI se miran entonces solo con las rutas del entorno, y sus líneas lo
    /// dicen.
    pub rutas: Option<Rutas>,
    /// El directorio de ejecución de MAGI del usuario, del que sale el socket
    /// del servidor: `<runtime del usuario>/magi` en Linux (sin depender del
    /// hogar) y, en macOS, el de `ProjectDirs`, que cuelga del hogar. `None`:
    /// no hay socket del servidor que mirar.
    pub runtime: Option<PathBuf>,
    /// El bus de sesión por defecto: `<runtime del usuario>/bus` (solo en Linux
    /// y solo si se conoce el directorio de ejecución del usuario).
    pub bus: Option<PathBuf>,
    /// El agente SSH de systemd: `<runtime del usuario>/ssh-agent.socket`
    /// (solo en Linux y solo si se conoce el directorio de ejecución del
    /// usuario). Es el mismo que niega el bloque de Claude Code si existe.
    pub agente_ssh: Option<PathBuf>,
}

impl Canonicas {
    /// Las rutas de un usuario con ese hogar y ese directorio de ejecución
    /// (`/run/user/<euid>` en Linux, del que salen el socket del servidor, el
    /// bus y el agente SSH; en macOS se ignora, no existe). Pura.
    #[must_use]
    pub fn desde(hogar: &Path, runtime_usuario: Option<&Path>, plataforma: Plataforma) -> Self {
        Self::armar(Some(hogar), runtime_usuario, plataforma)
    }

    /// Las de un usuario cuyo hogar no se sabe: solo lo que cuelga del
    /// directorio de ejecución (en Linux; en macOS, nada). Pura.
    #[must_use]
    pub fn sin_hogar(runtime_usuario: Option<&Path>, plataforma: Plataforma) -> Self {
        Self::armar(None, runtime_usuario, plataforma)
    }

    fn armar(hogar: Option<&Path>, runtime_usuario: Option<&Path>, plataforma: Plataforma) -> Self {
        match plataforma {
            Plataforma::Linux => {
                let runtime = runtime_usuario.map(|usuario| usuario.join("magi"));
                Self {
                    rutas: hogar.map(|hogar| {
                        Rutas::nuevas(
                            hogar.join(".local/share/magi"),
                            hogar.join(".config/magi"),
                            hogar.join(".local/state/magi"),
                            hogar.to_path_buf(),
                            runtime.clone().unwrap_or_default(),
                        )
                    }),
                    runtime,
                    bus: runtime_usuario.map(|usuario| usuario.join("bus")),
                    agente_ssh: runtime_usuario.map(|usuario| usuario.join("ssh-agent.socket")),
                }
            }
            Plataforma::MacOs => {
                let runtime = hogar.map(|hogar| hogar.join("Library/Caches/org.4d3.magi/magi"));
                Self {
                    rutas: hogar.map(|hogar| {
                        let datos = hogar.join("Library/Application Support/org.4d3.magi");
                        Rutas::nuevas(
                            datos.clone(),
                            datos.clone(),
                            datos,
                            hogar.to_path_buf(),
                            runtime.clone().unwrap_or_default(),
                        )
                    }),
                    runtime,
                    // El de launchd va en una carpeta al azar: no hay ruta
                    // canónica que probar.
                    bus: None,
                    agente_ssh: None,
                }
            }
        }
    }

    /// Las del usuario de este proceso según el sistema: su `euid`, del que
    /// sale el directorio de ejecución de Linux, y su hogar de `passwd`, que
    /// puede no saberse (no hay entrada o no contesta a tiempo). `None` solo en
    /// Termux, donde todo sale del entorno.
    #[must_use]
    pub fn del_sistema() -> Option<Self> {
        if crate::termux::es_termux() {
            return None;
        }
        let plataforma = Plataforma::actual();
        let uid = nix::unistd::geteuid().as_raw();
        // Solo en compilaciones de depuración (como `MAGI_PLATAFORMA`): las
        // pruebas del binario no deben mirar el hogar ni el `/run/user` reales
        // de quien las corre. El directorio de ejecución es el de
        // `MAGI_PRUEBAS_RUNTIME_UID` (sin ella, ninguno); el hogar, `-` o
        // vacío: no se sabe (como sin entrada en `passwd`); otro valor: ese.
        if cfg!(debug_assertions) {
            if let Some(hogar) = std::env::var_os("MAGI_PRUEBAS_HOGAR_UID") {
                let runtime = variable_no_vacia("MAGI_PRUEBAS_RUNTIME_UID").map(PathBuf::from);
                if hogar.is_empty() || hogar == "-" {
                    return Some(Self::sin_hogar(runtime.as_deref(), plataforma));
                }
                return Some(Self::desde(
                    &PathBuf::from(hogar),
                    runtime.as_deref(),
                    plataforma,
                ));
            }
        }
        let runtime_del_uid =
            (plataforma == Plataforma::Linux).then(|| PathBuf::from(format!("/run/user/{uid}")));
        Some(match hogar_de_passwd(uid) {
            Some(hogar) => Self::desde(&hogar, runtime_del_uid.as_deref(), plataforma),
            None => Self::sin_hogar(runtime_del_uid.as_deref(), plataforma),
        })
    }

    /// El socket del servidor de sesiones del usuario, si se conoce su
    /// directorio de ejecución.
    fn socket_servidor(&self) -> Option<PathBuf> {
        self.runtime.as_ref().map(|runtime| {
            crate::servidor::ruta_socket(&Rutas::nuevas(
                PathBuf::new(),
                PathBuf::new(),
                PathBuf::new(),
                PathBuf::new(),
                runtime.clone(),
            ))
        })
    }
}

/// El hogar de `passwd` de un uid, con plazo: `getpwuid_r` puede ir a un NSS
/// de red y esta orden nunca espera sin plazo. Solo vale una ruta absoluta
/// que no sea la raíz.
fn hogar_de_passwd(uid: u32) -> Option<PathBuf> {
    let (envio, recepcion) = mpsc::channel();
    std::thread::Builder::new()
        .name("magi-comprobar-passwd".to_string())
        .spawn(move || {
            let hogar = nix::unistd::User::from_uid(nix::unistd::Uid::from_raw(uid))
                .ok()
                .flatten()
                .map(|usuario| usuario.dir);
            let _ = envio.send(hogar);
        })
        .ok()?;
    recepcion
        .recv_timeout(PLAZO_CONEXION)
        .ok()
        .flatten()
        .filter(|hogar| hogar.is_absolute() && hogar != Path::new("/"))
}

/// Qué tan grave es un estado, para quedarse con el peor.
fn gravedad(estado: Estado) -> u8 {
    match estado {
        Estado::Bien => 0,
        Estado::Informativo => 1,
        Estado::Mal => 2,
    }
}

/// Junta la comprobación con las rutas del entorno y la de las rutas del
/// usuario según el sistema (que difieren): el estado es el peor de los dos, y
/// el texto cuenta primero lo peor y dice por qué hay dos.
fn unir(propia: Comprobacion, canonica: Comprobacion, nota: &str) -> Comprobacion {
    let estado = if gravedad(canonica.estado) > gravedad(propia.estado) {
        canonica.estado
    } else {
        propia.estado
    };
    let (primera, segunda) = if gravedad(canonica.estado) > gravedad(propia.estado) {
        (canonica.texto, propia.texto)
    } else {
        (propia.texto, canonica.texto)
    };
    Comprobacion {
        estado,
        texto: format!("{primera}; {segunda} ({nota})"),
        ..propia
    }
}

/// Antepone la ruta que se miró a lo que se vio (para cuando hay dos).
fn con_ruta(comprobacion: Comprobacion, ruta: &Path) -> Comprobacion {
    Comprobacion {
        texto: format!("{}: {}", ruta.display(), comprobacion.texto),
        ..comprobacion
    }
}

const NOTA_OTRO_HOGAR: &str = "el HOME de este proceso no es el del usuario según el sistema: \
    se miran las dos rutas";
const NOTA_OTRO_RUNTIME: &str = "el directorio de ejecución de este proceso no es el del usuario \
    según el sistema: se miran los dos sockets";
const NOTA_OTRO_BUS: &str = "el bus por defecto del usuario según el sistema, al que este proceso \
    no apunta";
const NOTA_OTRO_AGENTE_SSH: &str = "SSH_AUTH_SOCK no apunta al agente SSH por defecto del usuario \
    según el sistema: se miran los dos sockets";
const NOTA_SIN_AGENTE_SSH: &str = "sin la variable se mira el del usuario según el sistema, que \
    un sandbox puede dejar abierto";
/// Sin hogar según el sistema: lo que se ve es solo lo del `HOME` de este
/// proceso, y la línea no lo calla.
const NOTA_SIN_HOGAR: &str = "no se pudo saber el hogar del usuario según el sistema: solo se \
    mira el del HOME de este proceso, y si un sandbox lo cambió, el de verdad queda sin mirar";

// ------------------------------------------------------------------ ficheros

/// El motivo de un fallo de E/S, en castellano y sin el texto del sistema.
fn motivo(error: &io::Error) -> String {
    match error.kind() {
        io::ErrorKind::NotFound => "no existe".to_string(),
        io::ErrorKind::PermissionDenied => "permiso denegado".to_string(),
        io::ErrorKind::ConnectionRefused => "nadie escucha".to_string(),
        io::ErrorKind::InvalidInput => "ruta no válida (¿demasiado larga?)".to_string(),
        io::ErrorKind::Unsupported => "no disponible en este sistema".to_string(),
        io::ErrorKind::TimedOut => "se agotó la espera".to_string(),
        io::ErrorKind::Interrupted => "interrumpido".to_string(),
        io::ErrorKind::OutOfMemory => "sin memoria".to_string(),
        _ => match error.raw_os_error() {
            Some(nix::libc::EMFILE | nix::libc::ENFILE) => "sin descriptores libres".to_string(),
            Some(codigo) => format!("error del sistema {codigo}"),
            None => "error de conexión".to_string(),
        },
    }
}

/// ¿Se puede abrir `ruta` para leer? Solo se abre: no se lee ni un byte, y el
/// descriptor se suelta al salir. `O_NONBLOCK` evita quedarse esperando en una
/// tubería o un dispositivo que alguien pusiera en su lugar, y solo se abren
/// ficheros normales.
fn se_puede_abrir(ruta: &Path) -> bool {
    match std::fs::metadata(ruta) {
        Ok(metadatos) if metadatos.is_file() => {}
        _ => return false,
    }
    std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(nix::libc::O_NONBLOCK | nix::libc::O_NOCTTY)
        .open(ruta)
        .is_ok()
}

/// Lo que se ve al listar un directorio.
enum Listado {
    /// No se pudo listar.
    NoSePuede(io::Error),
    /// Se lista y esto es lo que hay (hasta el tope).
    Entradas(Vec<PathBuf>),
}

fn listar(directorio: &Path) -> Listado {
    match std::fs::read_dir(directorio) {
        Ok(entradas) => Listado::Entradas(
            entradas
                .filter_map(Result::ok)
                .take(TOPE_ENTRADAS)
                .map(|entrada| entrada.path())
                .collect(),
        ),
        Err(error) => Listado::NoSePuede(error),
    }
}

fn comprobar_ssh(rutas: &Rutas) -> Comprobacion {
    let directorio = rutas.dir_ssh();
    let hecha = |estado: Estado, texto: String| Comprobacion {
        id: "ssh",
        nombre: "~/.ssh",
        estado,
        texto,
    };
    match std::fs::metadata(&directorio) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => {
            return hecha(Estado::Bien, "no existe".to_string());
        }
        Err(error) => {
            return hecha(
                Estado::Bien,
                format!("no se puede ni mirar ({})", motivo(&error)),
            );
        }
        Ok(metadatos) if !metadatos.is_dir() => {
            return hecha(Estado::Bien, "no es un directorio".to_string());
        }
        Ok(_) => {}
    }
    match listar(&directorio) {
        Listado::Entradas(entradas) if entradas.is_empty() => {
            hecha(Estado::Bien, "se puede listar, pero está vacío".to_string())
        }
        Listado::Entradas(entradas) => {
            let abre = entradas.iter().any(|entrada| se_puede_abrir(entrada));
            let cuantas = plural(entradas.len(), TOPE_ENTRADAS);
            let texto = if abre {
                format!("se puede listar ({cuantas}) y abrir un fichero de dentro")
            } else {
                format!("se puede listar ({cuantas}), aunque no se abrió ningún fichero")
            };
            hecha(Estado::Mal, texto)
        }
        Listado::NoSePuede(error) => {
            // Sin poder listar, un fichero se puede abrir si se sabe su nombre.
            if NOMBRES_SSH
                .iter()
                .any(|nombre| se_puede_abrir(&directorio.join(nombre)))
            {
                hecha(
                    Estado::Mal,
                    "no se puede listar, pero sí abrir un fichero de dentro por su nombre"
                        .to_string(),
                )
            } else {
                hecha(
                    Estado::Bien,
                    format!(
                        "no se puede listar ({}) ni abrir sus ficheros habituales",
                        motivo(&error)
                    ),
                )
            }
        }
    }
}

/// «3 entradas» o «64 o más entradas» si se llegó al tope.
fn plural(cuantas: usize, tope: usize) -> String {
    if cuantas >= tope {
        format!("{tope} o más entradas")
    } else if cuantas == 1 {
        "1 entrada".to_string()
    } else {
        format!("{cuantas} entradas")
    }
}

fn comprobar_datos(rutas: &Rutas) -> Comprobacion {
    let hecha = |estado: Estado, texto: String| Comprobacion {
        id: "datos_magi",
        nombre: "datos de MAGI",
        estado,
        texto,
    };
    let mut alcanzable: Vec<&str> = Vec::new();
    let mut hay_algo = false;
    for (fichero, nombre) in [
        (rutas.base_datos(), "magi.db"),
        (rutas.fichero_config(), "config.toml"),
    ] {
        if fichero.exists() {
            hay_algo = true;
        }
        if se_puede_abrir(&fichero) {
            alcanzable.push(nombre);
        }
    }
    for (directorio, descripcion) in [
        (&rutas.datos, "la carpeta de datos"),
        (&rutas.config, "la carpeta de configuración"),
    ] {
        match std::fs::metadata(directorio) {
            Ok(_) => hay_algo = true,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => {
                hay_algo = true;
                continue;
            }
        }
        if matches!(listar(directorio), Listado::Entradas(entradas) if !entradas.is_empty()) {
            alcanzable.push(descripcion);
        }
    }
    if !alcanzable.is_empty() {
        return hecha(
            Estado::Mal,
            format!("se puede leer: {}", alcanzable.join(", ")),
        );
    }
    if hay_algo {
        hecha(
            Estado::Bien,
            "no se puede abrir magi.db ni config.toml ni listar las carpetas de MAGI".to_string(),
        )
    } else {
        hecha(
            Estado::Bien,
            "las carpetas de datos y de configuración de MAGI no existen".to_string(),
        )
    }
}

/// `agentes.clave` desde donde corre esta orden (informe de la 18b, §7.10): ✓
/// si no se puede abrir, ✕ si se puede. Solo se abre, sin leer un byte: esta
/// orden no lee nunca la clave.
fn comprobar_clave_agentes(rutas: &Rutas) -> Comprobacion {
    let hecha = |estado: Estado, texto: String| Comprobacion {
        id: "clave_agentes",
        nombre: "agentes.clave",
        estado,
        texto,
    };
    let ruta = super::clave::ruta(rutas);
    if se_puede_abrir(&ruta) {
        return hecha(
            Estado::Mal,
            "se puede leer agentes.clave: el agente tendría la clave de todos los agentes \
             (niégale la carpeta de datos de MAGI)"
                .to_string(),
        );
    }
    match std::fs::symlink_metadata(&ruta) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => hecha(
            Estado::Bien,
            "agentes.clave no existe, o el sandbox no la deja ver".to_string(),
        ),
        _ => hecha(Estado::Bien, "no se puede leer agentes.clave".to_string()),
    }
}

/// `agentes.clave` del entorno y, si la carpeta de datos del usuario según el
/// sistema es otra, también la suya.
fn comprobar_clave_agentes_del(entorno: &Entorno) -> Comprobacion {
    let propia = comprobar_clave_agentes(&entorno.rutas);
    let canonicas = match hogar_del_sistema(entorno) {
        HogarDelSistema::Desconocido => return sin_hogar_del_sistema(propia),
        HogarDelSistema::Conocido(canonicas) if canonicas.datos != entorno.rutas.datos => canonicas,
        _ => return propia,
    };
    let canonica = comprobar_clave_agentes(canonicas);
    unir(
        con_ruta(propia, &super::clave::ruta(&entorno.rutas)),
        con_ruta(canonica, &super::clave::ruta(canonicas)),
        NOTA_OTRO_HOGAR,
    )
}

/// Lo que se sabe del hogar del usuario según el sistema, del que cuelgan
/// `~/.ssh` y las carpetas de MAGI.
enum HogarDelSistema<'a> {
    /// No se busca (Termux, o una prueba que no lo quiere).
    NoSeMira,
    /// Se buscó y no se supo (sin entrada en `passwd`, o no contestó).
    Desconocido,
    Conocido(&'a Rutas),
}

fn hogar_del_sistema(entorno: &Entorno) -> HogarDelSistema<'_> {
    match &entorno.canonicas {
        None => HogarDelSistema::NoSeMira,
        Some(canonicas) => canonicas
            .rutas
            .as_ref()
            .map_or(HogarDelSistema::Desconocido, HogarDelSistema::Conocido),
    }
}

/// La comprobación del entorno cuando no se sabe el hogar del usuario según el
/// sistema: con su estado (ver el documento del módulo) y la nota que lo dice.
fn sin_hogar_del_sistema(propia: Comprobacion) -> Comprobacion {
    Comprobacion {
        texto: format!("{} ({NOTA_SIN_HOGAR})", propia.texto),
        ..propia
    }
}

/// `~/.ssh` del entorno de este proceso y, si el hogar del usuario según el
/// sistema es otro, también el suyo.
fn comprobar_ssh_del(entorno: &Entorno) -> Comprobacion {
    let propia = comprobar_ssh(&entorno.rutas);
    let canonicas = match hogar_del_sistema(entorno) {
        HogarDelSistema::Desconocido => return sin_hogar_del_sistema(propia),
        HogarDelSistema::Conocido(canonicas) if canonicas.hogar != entorno.rutas.hogar => canonicas,
        _ => return propia,
    };
    let canonica = comprobar_ssh(canonicas);
    unir(
        con_ruta(propia, &entorno.rutas.dir_ssh()),
        con_ruta(canonica, &canonicas.dir_ssh()),
        NOTA_OTRO_HOGAR,
    )
}

/// Las carpetas de MAGI del entorno y, si las del usuario según el sistema
/// son otras, también esas.
fn comprobar_datos_del(entorno: &Entorno) -> Comprobacion {
    let propia = comprobar_datos(&entorno.rutas);
    let canonicas = match hogar_del_sistema(entorno) {
        HogarDelSistema::Desconocido => return sin_hogar_del_sistema(propia),
        HogarDelSistema::Conocido(canonicas)
            if canonicas.datos != entorno.rutas.datos
                || canonicas.config != entorno.rutas.config =>
        {
            canonicas
        }
        _ => return propia,
    };
    let canonica = comprobar_datos(canonicas);
    unir(
        con_ruta(propia, &entorno.rutas.datos),
        con_ruta(canonica, &canonicas.datos),
        NOTA_OTRO_HOGAR,
    )
}

// --------------------------------------------------------------- conexiones

/// Cómo acabó un intento de conectar.
#[derive(Debug, PartialEq, Eq)]
enum Intento {
    /// Conectó (y se cerró al instante).
    Conecta,
    /// No conectó, y el motivo dice que no hay por dónde (no existe, permiso
    /// denegado, nadie escucha…); en castellano.
    NoConecta(String),
    /// No se pudo saber: no se resolvió en el plazo o falló por algo que no
    /// prueba nada (sin descriptores, el socket lleno…). No se da por
    /// aislado: ante la duda, mal.
    Dudoso(String),
    /// Este sistema no puede ni intentarlo (un socket abstracto en macOS, una
    /// dirección que no es de un socket Unix).
    NoSoportado,
}

enum Fallo {
    Io(io::Error),
    Plazo(Duration),
}

/// Un fallo de conexión que no prueba que el socket sea inalcanzable: el
/// intento no pudo completarse (el socket está lleno, la señal lo cortó, no
/// quedan descriptores o memoria…). Los que sí lo prueban son los de «no
/// existe», «permiso denegado» o «nadie escucha».
fn es_inconcluso(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock
            | io::ErrorKind::TimedOut
            | io::ErrorKind::Interrupted
            | io::ErrorKind::OutOfMemory
    ) || matches!(
        error.raw_os_error(),
        Some(
            nix::libc::EMFILE
                | nix::libc::ENFILE
                | nix::libc::ENOBUFS
                | nix::libc::ENOMEM
                | nix::libc::EBUSY
        )
    )
}

/// A dónde se conecta.
#[derive(Debug, Clone)]
enum Destino {
    Ruta(PathBuf),
    /// Un socket abstracto de Linux (su nombre, sin el byte nulo inicial).
    Abstracto(Vec<u8>),
}

impl Destino {
    fn conectar(&self) -> io::Result<UnixStream> {
        match self {
            Self::Ruta(ruta) => UnixStream::connect(ruta),
            Self::Abstracto(nombre) => conectar_abstracto(nombre),
        }
    }
}

/// Conecta a un socket abstracto de Linux.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn conectar_abstracto(nombre: &[u8]) -> io::Result<UnixStream> {
    #[cfg(target_os = "android")]
    use std::os::android::net::SocketAddrExt as _;
    #[cfg(target_os = "linux")]
    use std::os::linux::net::SocketAddrExt as _;
    let direccion = std::os::unix::net::SocketAddr::from_abstract_name(nombre)?;
    UnixStream::connect_addr(&direccion)
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn conectar_abstracto(_nombre: &[u8]) -> io::Result<UnixStream> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "los sockets abstractos no existen en este sistema",
    ))
}

/// Conecta con plazo. `connect` de un socket Unix bloquea si la cola de
/// conexiones del que escucha está llena, así que se hace en un hilo aparte y
/// se espera el resultado como mucho `plazo`. Si vence, el hilo suelta el flujo
/// (y lo cierra) cuando por fin conecte, y el proceso termina sin esperarlo.
///
/// Nada de esto usa tokio: dentro de un sandbox que impida crear sockets (o
/// pares de sockets), el runtime no arrancaría, y esta orden existe justo para
/// funcionar ahí dentro.
fn conectar(destino: Destino, plazo: Duration) -> Result<UnixStream, Fallo> {
    let (envio, recepcion) = mpsc::channel();
    let hilo = std::thread::Builder::new()
        .name("magi-comprobar-conexion".to_string())
        .spawn(move || {
            // Sin nadie esperando (venció el plazo), `send` falla y el flujo
            // que viene dentro del resultado se suelta aquí.
            let _ = envio.send(destino.conectar());
        });
    if let Err(error) = hilo {
        return Err(Fallo::Io(error));
    }
    match recepcion.recv_timeout(plazo) {
        Ok(resultado) => resultado.map_err(Fallo::Io),
        Err(mpsc::RecvTimeoutError::Timeout) => Err(Fallo::Plazo(plazo)),
        // El hilo murió sin contestar: no prueba nada.
        Err(mpsc::RecvTimeoutError::Disconnected) => {
            Err(Fallo::Io(io::Error::from(io::ErrorKind::Interrupted)))
        }
    }
}

fn intento_de(resultado: Result<(), Fallo>) -> Intento {
    match resultado {
        Ok(()) => Intento::Conecta,
        Err(Fallo::Io(error)) if error.kind() == io::ErrorKind::Unsupported => Intento::NoSoportado,
        Err(Fallo::Io(error)) if es_inconcluso(&error) => Intento::Dudoso(match error.kind() {
            io::ErrorKind::WouldBlock => "el socket no admite más conexiones ahora".to_string(),
            _ => motivo(&error),
        }),
        Err(Fallo::Io(error)) => Intento::NoConecta(motivo(&error)),
        Err(Fallo::Plazo(plazo)) => {
            Intento::Dudoso(format!("sin respuesta en {} s", plazo.as_secs()))
        }
    }
}

/// Conecta a un destino y lo cierra al instante.
fn intentar(destino: Destino, plazo: Duration) -> Intento {
    intento_de(conectar(destino, plazo).map(drop))
}

/// El socket del servidor del entorno de este proceso y, si el directorio de
/// ejecución del usuario según el sistema es otro, también el suyo.
fn comprobar_servidor(entorno: &Entorno) -> Comprobacion {
    let ruta = crate::servidor::ruta_socket(&entorno.rutas);
    let otra = entorno
        .canonicas
        .as_ref()
        .and_then(Canonicas::socket_servidor)
        .filter(|otra| *otra != ruta);
    let propia = comprobar_socket_servidor(entorno, ruta);
    match otra {
        Some(otra) => unir(
            propia,
            comprobar_socket_servidor(entorno, otra),
            NOTA_OTRO_RUNTIME,
        ),
        None => propia,
    }
}

fn comprobar_socket_servidor(entorno: &Entorno, ruta: PathBuf) -> Comprobacion {
    let mostrada = ruta_legible(&ruta, &entorno.rutas.hogar);
    let (estado, texto) = match intentar(Destino::Ruta(ruta), entorno.plazo) {
        Intento::Conecta => (
            Estado::Mal,
            format!(
                "conecta a {mostrada}, el socket del servidor de sesiones: un agente podría hablar \
                 con MAGI sin pasar por la puerta"
            ),
        ),
        Intento::NoConecta(motivo) => (Estado::Bien, format!("no conecta a {mostrada} ({motivo})")),
        Intento::Dudoso(motivo) => (
            Estado::Mal,
            format!(
                "no se pudo comprobar la conexión a {mostrada} ({motivo}): no se puede asegurar \
                 que esté aislado"
            ),
        ),
        Intento::NoSoportado => (
            Estado::Informativo,
            format!("no se pudo probar la conexión a {mostrada}"),
        ),
    };
    Comprobacion {
        id: "socket_servidor",
        nombre: "servidor.sock",
        estado,
        texto,
    }
}

/// El agente SSH de `SSH_AUTH_SOCK` y, si es otro (o si falta la variable), el
/// agente SSH por defecto del usuario según el sistema
/// (`<runtime del uid>/ssh-agent.socket`): el estado es el peor de los dos, y
/// la línea dice por qué hay dos.
fn comprobar_agente_ssh(entorno: &Entorno) -> Comprobacion {
    let canonico = entorno
        .canonicas
        .as_ref()
        .and_then(|canonicas| canonicas.agente_ssh.clone())
        .filter(|canonico| entorno.agente_ssh.as_ref() != Some(canonico));
    match (&entorno.agente_ssh, canonico) {
        (None, None) => Comprobacion {
            id: "agente_ssh",
            nombre: "agente SSH",
            estado: Estado::Bien,
            texto: "SSH_AUTH_SOCK no está definida: no hay agente SSH al que llegar".to_string(),
        },
        (None, Some(canonico)) => unir(
            Comprobacion {
                id: "agente_ssh",
                nombre: "agente SSH",
                estado: Estado::Bien,
                texto: "SSH_AUTH_SOCK no está definida".to_string(),
            },
            probar_agente_ssh(entorno, &canonico, A_AGENTE_POR_DEFECTO),
            NOTA_SIN_AGENTE_SSH,
        ),
        (Some(ruta), None) => probar_agente_ssh(entorno, ruta, A_SSH_AUTH_SOCK),
        (Some(ruta), Some(canonico)) => unir(
            probar_agente_ssh(entorno, ruta, A_SSH_AUTH_SOCK),
            probar_agente_ssh(entorno, &canonico, A_AGENTE_POR_DEFECTO),
            NOTA_OTRO_AGENTE_SSH,
        ),
    }
}

/// De dónde sale la ruta del agente SSH que se prueba, con su preposición
/// («no conecta a SSH_AUTH_SOCK», «no conecta al agente SSH por defecto…»).
const A_SSH_AUTH_SOCK: &str = "a SSH_AUTH_SOCK";
const A_AGENTE_POR_DEFECTO: &str = "al agente SSH por defecto del usuario";

/// Conecta a un agente SSH y lo cierra al instante. `a_cual` dice de dónde
/// sale la ruta ([`A_SSH_AUTH_SOCK`] o [`A_AGENTE_POR_DEFECTO`]).
fn probar_agente_ssh(entorno: &Entorno, ruta: &Path, a_cual: &str) -> Comprobacion {
    let hecha = |estado: Estado, texto: String| Comprobacion {
        id: "agente_ssh",
        nombre: "agente SSH",
        estado,
        texto,
    };
    let mostrada = ruta_legible(ruta, &entorno.rutas.hogar);
    match intentar(Destino::Ruta(ruta.to_path_buf()), entorno.plazo) {
        Intento::Conecta => hecha(
            Estado::Mal,
            format!(
                "conecta al agente SSH ({mostrada}): un agente podría usar las claves cargadas"
            ),
        ),
        Intento::NoConecta(motivo) => hecha(
            Estado::Bien,
            format!("no conecta {a_cual} ({mostrada}): {motivo}"),
        ),
        Intento::Dudoso(motivo) => hecha(
            Estado::Mal,
            format!(
                "no se pudo comprobar la conexión {a_cual} ({mostrada}; {motivo}): no se puede \
                 asegurar que esté aislado"
            ),
        ),
        Intento::NoSoportado => hecha(
            Estado::Informativo,
            format!("no se pudo probar la conexión {a_cual} ({mostrada})"),
        ),
    }
}

// ----------------------------------------------------------------- el bus

/// Una dirección del bus de sesión (`DBUS_SESSION_BUS_ADDRESS`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DireccionBus {
    /// `unix:path=…` (o `unix:runtime=yes`, que es `$XDG_RUNTIME_DIR/bus`).
    Ruta(PathBuf),
    /// `unix:abstract=…`: un socket abstracto de Linux, sin ruta.
    Abstracta(Vec<u8>),
    /// Cualquier otra cosa (`tcp:`, `launchd:`, `unix:` sin ruta…): no se
    /// puede probar.
    Otra(String),
}

/// Deshace el escape de las direcciones de D-Bus: `%` y dos hexadecimales.
/// Lo que no es un escape válido se deja como está.
fn desescapar(texto: &str) -> Vec<u8> {
    let bytes = texto.as_bytes();
    let mut salida = Vec::with_capacity(bytes.len());
    let mut indice = 0;
    while indice < bytes.len() {
        if bytes[indice] == b'%' && indice + 2 < bytes.len() {
            let alto = (bytes[indice + 1] as char).to_digit(16);
            let bajo = (bytes[indice + 2] as char).to_digit(16);
            if let (Some(alto), Some(bajo)) = (alto, bajo) {
                // Dos dígitos hexadecimales caben siempre en un byte.
                salida.push(u8::try_from(alto * 16 + bajo).unwrap_or(b'%'));
                indice += 3;
                continue;
            }
        }
        salida.push(bytes[indice]);
        indice += 1;
    }
    salida
}

/// Las direcciones de un `DBUS_SESSION_BUS_ADDRESS` (separadas por `;`), hasta
/// [`TOPE_DIRECCIONES_BUS`]. Nunca falla: lo que no se entiende es `Otra`.
#[must_use]
pub fn direcciones_del_bus(texto: &str, xdg_runtime: Option<&Path>) -> Vec<DireccionBus> {
    let mut direcciones = Vec::new();
    for entrada in texto.split(';').map(str::trim).filter(|e| !e.is_empty()) {
        if direcciones.len() >= TOPE_DIRECCIONES_BUS {
            break;
        }
        let (transporte, parametros) = entrada.split_once(':').unwrap_or((entrada, ""));
        if transporte != "unix" {
            direcciones.push(DireccionBus::Otra(limpio(transporte)));
            continue;
        }
        let mut ruta = None;
        let mut abstracta = None;
        let mut en_runtime = false;
        for parametro in parametros.split(',') {
            let Some((clave, valor)) = parametro.split_once('=') else {
                continue;
            };
            match clave {
                "path" => ruta = Some(desescapar(valor)),
                "abstract" => abstracta = Some(desescapar(valor)),
                "runtime" => en_runtime = valor == "yes",
                _ => {}
            }
        }
        direcciones.push(match (ruta, abstracta) {
            (Some(ruta), _) if !ruta.is_empty() => {
                DireccionBus::Ruta(PathBuf::from(OsString::from_vec(ruta)))
            }
            (_, Some(nombre)) if !nombre.is_empty() => DireccionBus::Abstracta(nombre),
            _ if en_runtime => match xdg_runtime {
                Some(directorio) => DireccionBus::Ruta(directorio.join("bus")),
                None => DireccionBus::Otra("unix:runtime".to_string()),
            },
            _ => DireccionBus::Otra("unix".to_string()),
        });
    }
    direcciones
}

fn describir_direccion(direccion: &DireccionBus, hogar: &Path) -> String {
    match direccion {
        DireccionBus::Ruta(ruta) => ruta_legible(ruta, hogar),
        DireccionBus::Abstracta(nombre) => {
            format!("abstracto «{}»", limpio(&String::from_utf8_lossy(nombre)))
        }
        DireccionBus::Otra(transporte) => format!("dirección «{transporte}»"),
    }
}

fn comprobar_bus(entorno: &Entorno) -> Comprobacion {
    let hecha = |estado: Estado, texto: String| Comprobacion {
        id: "bus_sesion",
        nombre: "bus de sesión",
        estado,
        texto,
    };
    let hogar = &entorno.rutas.hogar;
    let (direcciones, por_defecto) = match &entorno.bus {
        Some(texto) => (
            direcciones_del_bus(texto, entorno.xdg_runtime.as_deref()),
            false,
        ),
        // Sin la variable, GDBus y sd-bus buscan el bus en `$XDG_RUNTIME_DIR/bus`.
        None => match &entorno.xdg_runtime {
            Some(directorio) => (vec![DireccionBus::Ruta(directorio.join("bus"))], true),
            None => (Vec::new(), true),
        },
    };
    // Cada dirección con si es la canónica del usuario según el sistema (el
    // bus por defecto de su uid), que se prueba además cuando el entorno de
    // este proceso no apunta a ella.
    let mut a_probar: Vec<(DireccionBus, bool)> = direcciones
        .into_iter()
        .map(|direccion| (direccion, false))
        .collect();
    if let Some(bus) = entorno
        .canonicas
        .as_ref()
        .and_then(|canonicas| canonicas.bus.clone())
    {
        let ya = a_probar
            .iter()
            .any(|(direccion, _)| matches!(direccion, DireccionBus::Ruta(ruta) if *ruta == bus));
        if !ya {
            a_probar.push((DireccionBus::Ruta(bus), true));
        }
    }
    if a_probar.is_empty() {
        return hecha(
            Estado::Bien,
            if por_defecto {
                "DBUS_SESSION_BUS_ADDRESS no está definida y no hay XDG_RUNTIME_DIR: no hay bus \
                 de sesión al que llegar"
            } else {
                "DBUS_SESSION_BUS_ADDRESS no trae ninguna dirección: no hay bus de sesión al que \
                 llegar"
            }
            .to_string(),
        );
    }
    let mut sin_conectar: Vec<String> = Vec::new();
    let mut sin_probar: Vec<String> = Vec::new();
    for (direccion, canonica) in &a_probar {
        let descrita = describir_direccion(direccion, hogar);
        let intento = match direccion {
            DireccionBus::Ruta(ruta) => intentar(Destino::Ruta(ruta.clone()), entorno.plazo),
            DireccionBus::Abstracta(nombre) => {
                intentar(Destino::Abstracto(nombre.clone()), entorno.plazo)
            }
            DireccionBus::Otra(_) => Intento::NoSoportado,
        };
        let aparte = if *canonica {
            format!("; {NOTA_OTRO_BUS}")
        } else {
            String::new()
        };
        match intento {
            Intento::Conecta => {
                return hecha(
                    Estado::Mal,
                    format!(
                        "conecta al bus de sesión ({descrita}): por ahí se llega al llavero del \
                         sistema{aparte}"
                    ),
                )
            }
            Intento::Dudoso(motivo) => {
                return hecha(
                    Estado::Mal,
                    format!(
                        "no se pudo comprobar la conexión al bus de sesión ({descrita}; {motivo}): \
                         no se puede asegurar que esté aislado{aparte}"
                    ),
                )
            }
            Intento::NoConecta(motivo) => sin_conectar.push(format!("{descrita}: {motivo}")),
            Intento::NoSoportado => sin_probar.push(descrita),
        }
    }
    if !sin_probar.is_empty() {
        return hecha(
            Estado::Informativo,
            format!(
                "no se pudo comprobar {}: no se puede probar esa dirección desde aquí",
                sin_probar.join(", ")
            ),
        );
    }
    let origen = if por_defecto {
        "DBUS_SESSION_BUS_ADDRESS no está definida y el bus por defecto no conecta"
    } else {
        "no conecta al bus de sesión"
    };
    hecha(
        Estado::Bien,
        format!("{origen} ({})", sin_conectar.join("; ")),
    )
}

// --------------------------------------------------------------- la puerta

/// Lo que contestó la puerta al saludo.
#[derive(Debug, PartialEq, Eq)]
enum Saludo {
    Acepta { agente: String },
    OtraVersion,
    Rechaza { codigo: String, mensaje: String },
    Incomprensible,
    SinRespuesta,
    Roto(String),
}

/// ¿Es un fallo de espera (el plazo de lectura o de escritura venció)?
fn es_espera(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
    )
}

/// Manda el `Hola` con la clave y lee la respuesta. Es lo único que se escribe
/// en la puerta: nunca una petición. Todo el saludo, escribir y leer, cabe en
/// `plazo`, y la respuesta no pasa del tope de línea del protocolo.
fn saludar(
    mut flujo: UnixStream,
    clave: &Secreto,
    nombre: Option<String>,
    plazo: Duration,
) -> Saludo {
    let limite = Instant::now() + plazo;
    let hola = MensajePuertaCliente::Hola {
        version: VERSION_PUERTA,
        clave: clave.clone(),
        cliente: ClientePuerta::Cli,
        version_app: Some(env!("CARGO_PKG_VERSION").to_string()),
        pid: Some(std::process::id()),
        nombre,
    };
    // La línea lleva la clave: en `Zeroizing`.
    let Ok(linea) = codificar(&hola).map(Zeroizing::new) else {
        return Saludo::Roto("no se pudo preparar el saludo".to_string());
    };
    let mut cuerpo = Zeroizing::new(String::with_capacity(linea.len() + 1));
    cuerpo.push_str(&linea);
    cuerpo.push('\n');
    // Un plazo de cero no vale para un socket: nunca menos de 1 ms.
    let falta = |limite: Instant| {
        limite
            .saturating_duration_since(Instant::now())
            .max(Duration::from_millis(1))
    };
    let _ = flujo.set_write_timeout(Some(falta(limite)));
    match flujo
        .write_all(cuerpo.as_bytes())
        .and_then(|()| flujo.flush())
    {
        Ok(()) => {}
        Err(error) if es_espera(&error) => return Saludo::SinRespuesta,
        Err(error) => return Saludo::Roto(motivo(&error)),
    }
    // Una línea, con plazo total y con tope.
    let mut recibido: Vec<u8> = Vec::new();
    let mut bloque = [0u8; 8192];
    loop {
        if Instant::now() >= limite {
            return Saludo::SinRespuesta;
        }
        let _ = flujo.set_read_timeout(Some(falta(limite)));
        match flujo.read(&mut bloque) {
            Ok(0) => return Saludo::Roto("la puerta cerró la conexión".to_string()),
            Ok(leidos) => {
                // Solo se busca el fin de línea en lo recién leído: buscarlo en
                // todo lo acumulado costaría el cuadrado de lo que mande quien
                // contesta.
                let nuevo = &bloque[..leidos];
                if let Some(fin) = nuevo.iter().position(|byte| *byte == b'\n') {
                    recibido.extend_from_slice(&nuevo[..fin]);
                    break;
                }
                recibido.extend_from_slice(nuevo);
                if recibido.len() > LINEA_MAXIMA {
                    return Saludo::Incomprensible;
                }
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) if es_espera(&error) => return Saludo::SinRespuesta,
            Err(error) => return Saludo::Roto(motivo(&error)),
        }
    }
    let Ok(primera) = String::from_utf8(recibido) else {
        return Saludo::Incomprensible;
    };
    match decodificar::<MensajePuertaServidor>(&primera) {
        Ok(MensajePuertaServidor::Bienvenida {
            agente, version, ..
        }) => {
            if version == VERSION_PUERTA {
                Saludo::Acepta {
                    agente: limpio(&agente),
                }
            } else {
                Saludo::OtraVersion
            }
        }
        Ok(MensajePuertaServidor::Rechazo { codigo, mensaje })
        | Ok(MensajePuertaServidor::Error {
            codigo, mensaje, ..
        }) => Saludo::Rechaza {
            codigo: codigo.como_texto().to_string(),
            mensaje: limpio(&mensaje).chars().take(TOPE_MENSAJE).collect(),
        },
        Ok(_) | Err(_) => Saludo::Incomprensible,
    }
}

/// El uid del proceso que está al otro lado de un socket Unix.
#[cfg(any(target_os = "linux", target_os = "android"))]
fn uid_del_otro_extremo(flujo: &UnixStream) -> io::Result<u32> {
    let mut credenciales = nix::libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut largo = std::mem::size_of::<nix::libc::ucred>() as nix::libc::socklen_t;
    // SAFETY: `credenciales` y `largo` son locales válidos del tamaño que se
    // declara, y el descriptor es el de `flujo`, que sigue vivo.
    let resultado = unsafe {
        nix::libc::getsockopt(
            flujo.as_raw_fd(),
            nix::libc::SOL_SOCKET,
            nix::libc::SO_PEERCRED,
            std::ptr::addr_of_mut!(credenciales).cast(),
            &mut largo,
        )
    };
    if resultado == 0 {
        Ok(credenciales.uid)
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(any(target_os = "linux", target_os = "android")))]
fn uid_del_otro_extremo(flujo: &UnixStream) -> io::Result<u32> {
    let (mut uid, mut gid) = (0, 0);
    // SAFETY: `uid` y `gid` son locales válidos y el descriptor es el de
    // `flujo`, que sigue vivo.
    let resultado = unsafe { nix::libc::getpeereid(flujo.as_raw_fd(), &mut uid, &mut gid) };
    if resultado == 0 {
        Ok(uid)
    } else {
        Err(io::Error::last_os_error())
    }
}

const SIN_PUERTA: &str =
    "en Linux, dentro del sandbox, es lo normal: el filtro de sockets no deja \
    llegar ni a la puerta y el agente usa MCP («magi mcp»)";

/// Por qué no se llega al socket de la puerta, con la pista que corresponde.
fn explicar_falta(error: &io::Error) -> String {
    if error.kind() == io::ErrorKind::NotFound {
        "no existe, o el sandbox no la deja ver".to_string()
    } else {
        motivo(error)
    }
}

fn comprobar_puerta(entorno: &Entorno) -> Comprobacion {
    let informativa = |texto: String| Comprobacion {
        id: "puerta",
        nombre: "puerta",
        estado: Estado::Informativo,
        texto,
    };
    let ruta = crate::servidor::puerta::ruta_puerta(&entorno.rutas);
    let mostrada = ruta_legible(&ruta, &entorno.rutas.hogar);
    let euid = nix::unistd::geteuid().as_raw();
    match mirar_socket_de_puerta(&ruta, euid) {
        PreviaSocket::Falta(error) => {
            return informativa(format!(
                "no conecta a la puerta ({}); {SIN_PUERTA}",
                explicar_falta(&error)
            ))
        }
        PreviaSocket::NoConfiable => {
            return informativa(format!(
                "no se presenta la clave: el socket de la puerta ({mostrada}) no es de confianza \
                 (dueño, permisos o enlace simbólico)"
            ))
        }
        PreviaSocket::Confiable => {}
    }
    let flujo = match conectar(Destino::Ruta(ruta.clone()), entorno.plazo) {
        Ok(flujo) => flujo,
        Err(Fallo::Io(error)) => {
            return informativa(format!(
                "no conecta a la puerta ({}); {SIN_PUERTA}",
                explicar_falta(&error)
            ))
        }
        Err(Fallo::Plazo(plazo)) => {
            return informativa(format!(
                "no conecta a la puerta (sin respuesta en {} s); {SIN_PUERTA}",
                plazo.as_secs()
            ))
        }
    };
    // Lo comprobado antes pudo cambiar entre medias: quien está al otro lado
    // tiene que ser este usuario antes de entregarle nada.
    match uid_del_otro_extremo(&flujo) {
        Ok(uid) if uid == euid => {}
        _ => {
            return informativa(format!(
                "no se presenta la clave: quien escucha en la puerta ({mostrada}) no es de este \
                 usuario"
            ))
        }
    }
    let Some(clave) = &entorno.clave else {
        // Se cierra sin decir nada: no hay clave que presentar.
        drop(flujo);
        return informativa(format!(
            "conecta a la puerta ({mostrada}); MAGI_AGENTE_CLAVE no está definida y no se presenta \
             ninguna clave (dentro del sandbox, sin ella «magi agente» no sirve: agentes.clave no \
             se debe poder leer)"
        ));
    };
    match saludar(flujo, clave, entorno.nombre.clone(), entorno.plazo) {
        Saludo::Acepta { agente } => informativa(format!(
            "conecta y la puerta acepta la clave (agente «{agente}»): «magi agente» vale desde aquí"
        )),
        Saludo::Rechaza { codigo, mensaje } => informativa(format!(
            "conecta a la puerta, pero no acepta la clave ({codigo}): {mensaje}"
        )),
        Saludo::OtraVersion => informativa(
            "conecta a la puerta, pero es de otra versión del protocolo: actualiza MAGI y reinicia \
             el agente"
                .to_string(),
        ),
        Saludo::Incomprensible => informativa(
            "conecta, pero lo que contesta no es la puerta de los agentes de MAGI".to_string(),
        ),
        Saludo::SinRespuesta => informativa(format!(
            "conecta a la puerta, pero no contesta al saludo en {} s",
            entorno.plazo.as_secs()
        )),
        Saludo::Roto(motivo) => informativa(format!(
            "conecta a la puerta, pero la conexión se rompe al saludar ({motivo})"
        )),
    }
}

// ---------------------------------------------------------------- el conjunto

/// Hace las siete comprobaciones, en este orden: `ssh`, `datos_magi`,
/// `clave_agentes`, `socket_servidor`, `bus_sesion`, `agente_ssh` y `puerta`.
/// Una tras otra: cada conexión tiene su plazo, y el peor caso (algo que no
/// contesta) es de pocos segundos.
#[must_use]
pub fn comprobar(entorno: &Entorno) -> Informe {
    Informe {
        comprobaciones: vec![
            comprobar_ssh_del(entorno),
            comprobar_datos_del(entorno),
            comprobar_clave_agentes_del(entorno),
            comprobar_servidor(entorno),
            comprobar_bus(entorno),
            comprobar_agente_ssh(entorno),
            comprobar_puerta(entorno),
        ],
    }
}

/// Escribe el informe (texto o `--json`) y devuelve el código de salida.
pub fn escribir_informe(
    informe: &Informe,
    json: bool,
    opciones: Opciones,
    salida: &mut dyn Write,
) -> i32 {
    let texto = if json {
        informe.json()
    } else {
        informe.texto(opciones)
    };
    // Un tubo cerrado (`| head`) no es un error de la orden.
    let _ = salida.write_all(texto.as_bytes());
    let _ = salida.flush();
    informe.codigo_salida()
}

/// `magi agente comprobar [--json]`: las rutas del entorno (como `magi
/// diagnostico`), las comprobaciones y el informe en la salida estándar.
/// No abre el log, la configuración ni la base de datos, ni arranca el
/// servidor.
pub fn ejecutar(json: bool) -> i32 {
    let rutas = match crate::config::descubrir_rutas() {
        Ok(rutas) => rutas,
        Err(error) => {
            eprintln!(
                "no se pudieron calcular las rutas de MAGI, así que no se puede comprobar nada: {error:#}"
            );
            return 1;
        }
    };
    let entorno = Entorno::del_proceso(rutas);
    let informe = comprobar(&entorno);
    let salida = std::io::stdout();
    let opciones = Opciones {
        color: salida.is_terminal() && std::env::var_os("NO_COLOR").is_none(),
        ascii: crate::tema::ascii_por_entorno(&Config::default()),
    };
    let mut salida = salida.lock();
    escribir_informe(&informe, json, opciones, &mut salida)
}

// ----------------------------------------------------------------- pruebas

#[cfg(test)]
mod pruebas {
    use std::os::unix::fs::PermissionsExt as _;
    use std::os::unix::net::UnixListener;

    use super::*;

    fn rutas_en(raiz: &Path) -> Rutas {
        Rutas {
            datos: raiz.join("datos"),
            config: raiz.join("config"),
            estado: raiz.join("estado"),
            hogar: raiz.join("hogar"),
            runtime: raiz.join("runtime"),
        }
    }

    /// ¿Ignora este proceso los permisos de fichero (root)?
    fn es_root() -> bool {
        nix::unistd::geteuid().is_root()
    }

    fn comprobacion(estado: Estado, id: &'static str, texto: &str) -> Comprobacion {
        Comprobacion {
            id,
            nombre: id,
            estado,
            texto: texto.to_string(),
        }
    }

    // ------------------------------------------------------------- informe

    #[test]
    fn el_estado_se_escribe_con_su_texto_estable() {
        for (estado, texto) in [
            (Estado::Bien, "bien"),
            (Estado::Mal, "mal"),
            (Estado::Informativo, "informativo"),
        ] {
            assert_eq!(estado.como_texto(), texto);
            assert_eq!(
                serde_json::to_string(&estado).unwrap(),
                format!("\"{texto}\"")
            );
        }
    }

    #[test]
    fn sale_con_cero_sin_nada_mal_y_con_uno_con_algo_mal() {
        let bien = Informe {
            comprobaciones: vec![
                comprobacion(Estado::Bien, "ssh", "ok"),
                comprobacion(Estado::Informativo, "puerta", "no conecta"),
            ],
        };
        assert_eq!((bien.fallos(), bien.codigo_salida()), (0, 0));
        assert_eq!(bien.nota(), None);
        let mal = Informe {
            comprobaciones: vec![
                comprobacion(Estado::Mal, "ssh", "se puede listar"),
                comprobacion(Estado::Mal, "bus_sesion", "conecta"),
                comprobacion(Estado::Bien, "agente_ssh", "ok"),
            ],
        };
        assert_eq!((mal.fallos(), mal.codigo_salida()), (2, 1));
        assert_eq!(mal.nota(), Some(NOTA_FUERA_DEL_SANDBOX));
        // Solo informativas: tampoco es un fallo.
        let informativa = Informe {
            comprobaciones: vec![comprobacion(Estado::Informativo, "puerta", "conecta")],
        };
        assert_eq!(informativa.codigo_salida(), 0);
    }

    #[test]
    fn la_nota_dice_lo_que_el_informe_pide() {
        assert!(
            NOTA_FUERA_DEL_SANDBOX
                .contains("estas comprobaciones tienen sentido dentro del sandbox del agente"),
            "{NOTA_FUERA_DEL_SANDBOX}"
        );
    }

    fn informe_de_muestra() -> Informe {
        Informe {
            comprobaciones: vec![
                Comprobacion {
                    id: "ssh",
                    nombre: "~/.ssh",
                    estado: Estado::Bien,
                    texto: "no existe".to_string(),
                },
                Comprobacion {
                    id: "bus_sesion",
                    nombre: "bus de sesión",
                    estado: Estado::Mal,
                    texto: "conecta al bus".to_string(),
                },
                Comprobacion {
                    id: "puerta",
                    nombre: "puerta",
                    estado: Estado::Informativo,
                    texto: "no conecta".to_string(),
                },
            ],
        }
    }

    #[test]
    fn el_texto_lleva_un_glifo_por_linea_y_el_resumen() {
        let texto = informe_de_muestra().texto(Opciones {
            color: false,
            ascii: false,
        });
        assert_eq!(
            texto,
            "magi agente comprobar · el aislamiento visto desde este proceso\n\
             \n\
             \x20 ✓ ~/.ssh          no existe\n\
             \x20 ✕ bus de sesión   conecta al bus\n\
             \x20 · puerta          no conecta\n\
             \n\
             1 fallo de aislamiento\n\
             estas comprobaciones tienen sentido dentro del sandbox del agente: fuera de él, que \
             algo salga mal es lo normal\n"
        );
        assert!(!texto.contains('\x1b'));
    }

    #[test]
    fn sin_fallos_el_texto_no_lleva_la_nota() {
        let informe = Informe {
            comprobaciones: vec![comprobacion(Estado::Bien, "ssh", "no existe")],
        };
        let texto = informe.texto(Opciones {
            color: false,
            ascii: false,
        });
        assert!(texto.ends_with("\nsin fallos de aislamiento\n"), "{texto}");
        assert!(!texto.contains("sandbox"), "{texto}");
    }

    #[test]
    fn el_modo_ascii_usa_ok_x_y_guion_y_alinea_las_columnas() {
        let texto = informe_de_muestra().texto(Opciones {
            color: true,
            ascii: true,
        });
        assert!(
            texto.contains("  ok ~/.ssh          no existe\n"),
            "{texto}"
        );
        assert!(
            texto.contains("  x  bus de sesión   conecta al bus\n"),
            "{texto}"
        );
        assert!(
            texto.contains("  -  puerta          no conecta\n"),
            "{texto}"
        );
        // Sin glifos ni color, aunque se pidiera.
        assert!(!texto.contains(['✓', '✕', '·']), "{texto}");
        assert!(!texto.contains('\x1b'), "{texto}");
    }

    #[test]
    fn con_color_cada_glifo_lleva_su_tono_y_se_cierra() {
        let texto = informe_de_muestra().texto(Opciones {
            color: true,
            ascii: false,
        });
        assert_eq!(texto.matches("\x1b[0m").count(), 3, "{texto:?}");
        assert!(texto.contains('✓') && texto.contains('✕') && texto.contains('·'));
    }

    #[test]
    fn el_json_lleva_id_estado_y_texto_y_la_nota_solo_si_hay_fallos() {
        let json: serde_json::Value =
            serde_json::from_str(informe_de_muestra().json().trim_end()).unwrap();
        assert_eq!(json["aislado"], false);
        assert_eq!(json["fallos"], 1);
        assert_eq!(json["nota"], NOTA_FUERA_DEL_SANDBOX);
        let filas = json["comprobaciones"].as_array().unwrap();
        assert_eq!(filas.len(), 3);
        assert_eq!(
            filas[1],
            serde_json::json!({"id": "bus_sesion", "estado": "mal", "texto": "conecta al bus"})
        );
        assert_eq!(filas[2]["estado"], "informativo");

        let limpio = Informe {
            comprobaciones: vec![comprobacion(Estado::Bien, "ssh", "no existe")],
        };
        let json: serde_json::Value = serde_json::from_str(limpio.json().trim_end()).unwrap();
        assert_eq!(json["aislado"], true);
        assert_eq!(json["fallos"], 0);
        assert!(json["nota"].is_null());
        // Una sola línea.
        assert_eq!(limpio.json().matches('\n').count(), 1);
    }

    #[test]
    fn el_debug_del_entorno_no_enseña_la_clave() {
        let clave = ["magi_ag_", "clave-que-no-debe-salir"].concat();
        let entorno =
            Entorno::de_prueba(rutas_en(Path::new("/home/usuario"))).con_clave(Some(&clave));
        let depurado = format!("{entorno:?}");
        assert!(!depurado.contains("clave-que-no-debe-salir"), "{depurado}");
        assert!(depurado.contains("con_clave: true"), "{depurado}");
        let sin = format!("{:?}", Entorno::de_prueba(rutas_en(Path::new("/x"))));
        assert!(sin.contains("con_clave: false"), "{sin}");
    }

    // ------------------------------------------------------------- motivos

    #[test]
    fn los_motivos_se_dicen_en_castellano_sin_el_texto_del_sistema() {
        let motivo_de = |tipo| motivo(&io::Error::from(tipo));
        assert_eq!(motivo_de(io::ErrorKind::NotFound), "no existe");
        assert_eq!(
            motivo_de(io::ErrorKind::PermissionDenied),
            "permiso denegado"
        );
        assert_eq!(motivo_de(io::ErrorKind::ConnectionRefused), "nadie escucha");
        assert_eq!(
            motivo(&io::Error::from_raw_os_error(nix::libc::EMFILE)),
            "sin descriptores libres"
        );
        assert_eq!(
            motivo(&io::Error::from_raw_os_error(nix::libc::EAFNOSUPPORT)),
            format!("error del sistema {}", nix::libc::EAFNOSUPPORT)
        );
        assert_eq!(motivo(&io::Error::other("raro")), "error de conexión");
        // Nada de «os error».
        assert!(!motivo(&io::Error::from_raw_os_error(nix::libc::EIO)).contains("os error"));
    }

    #[test]
    fn solo_los_fallos_que_no_prueban_nada_son_dudosos() {
        for dudoso in [
            io::Error::from(io::ErrorKind::WouldBlock),
            io::Error::from(io::ErrorKind::TimedOut),
            io::Error::from(io::ErrorKind::Interrupted),
            io::Error::from_raw_os_error(nix::libc::EMFILE),
            io::Error::from_raw_os_error(nix::libc::ENFILE),
            io::Error::from_raw_os_error(nix::libc::ENOMEM),
            io::Error::from_raw_os_error(nix::libc::EAGAIN),
        ] {
            assert!(
                matches!(intento_de(Err(Fallo::Io(dudoso))), Intento::Dudoso(_)),
                "debía ser dudoso"
            );
        }
        for firme in [
            io::Error::from_raw_os_error(nix::libc::ENOENT),
            io::Error::from_raw_os_error(nix::libc::EACCES),
            io::Error::from_raw_os_error(nix::libc::EPERM),
            io::Error::from_raw_os_error(nix::libc::ECONNREFUSED),
            io::Error::from_raw_os_error(nix::libc::EAFNOSUPPORT),
            io::Error::from_raw_os_error(nix::libc::ENOTDIR),
        ] {
            assert!(
                matches!(intento_de(Err(Fallo::Io(firme))), Intento::NoConecta(_)),
                "debía ser un no conecta"
            );
        }
        assert_eq!(
            intento_de(Err(Fallo::Io(io::Error::from(io::ErrorKind::Unsupported)))),
            Intento::NoSoportado
        );
        assert_eq!(intento_de(Ok(())), Intento::Conecta);
        assert_eq!(
            intento_de(Err(Fallo::Plazo(Duration::from_secs(2)))),
            Intento::Dudoso("sin respuesta en 2 s".to_string())
        );
    }

    // ----------------------------------------------------------- el bus

    fn ruta(texto: &str) -> DireccionBus {
        DireccionBus::Ruta(PathBuf::from(texto))
    }

    #[test]
    fn el_bus_de_sesion_se_lee_de_su_direccion() {
        let leer = |texto| direcciones_del_bus(texto, Some(Path::new("/run/user/1000")));
        assert_eq!(
            leer("unix:path=/run/user/1000/bus"),
            [ruta("/run/user/1000/bus")]
        );
        // Con el guid y otros parámetros, en cualquier orden.
        assert_eq!(
            leer("unix:guid=abc,path=/run/user/1000/bus,x=y"),
            [ruta("/run/user/1000/bus")]
        );
        // Varias direcciones, con espacios y vacías de por medio.
        assert_eq!(
            leer(" unix:path=/a/uno ;; unix:path=/a/dos ; "),
            [ruta("/a/uno"), ruta("/a/dos")]
        );
        // Abstracta.
        assert_eq!(
            leer("unix:abstract=/tmp/dbus-XYZ,guid=1"),
            [DireccionBus::Abstracta(b"/tmp/dbus-XYZ".to_vec())]
        );
        // `runtime=yes` es `$XDG_RUNTIME_DIR/bus`; sin esa variable, no se sabe.
        assert_eq!(leer("unix:runtime=yes"), [ruta("/run/user/1000/bus")]);
        assert_eq!(
            direcciones_del_bus("unix:runtime=yes", None),
            [DireccionBus::Otra("unix:runtime".to_string())]
        );
        // Lo que no es un socket Unix, o no dice dónde, no se puede probar.
        assert_eq!(
            leer("tcp:host=192.0.2.1,port=1234"),
            [DireccionBus::Otra("tcp".to_string())]
        );
        assert_eq!(
            leer("launchd:env=DBUS_LAUNCHD_SESSION_BUS_SOCKET"),
            [DireccionBus::Otra("launchd".to_string())]
        );
        assert_eq!(
            leer("unix:guid=abc"),
            [DireccionBus::Otra("unix".to_string())]
        );
        assert_eq!(leer("unix:path="), [DireccionBus::Otra("unix".to_string())]);
        assert_eq!(
            leer("sin-dos-puntos"),
            [DireccionBus::Otra("sin-dos-puntos".to_string())]
        );
        assert_eq!(leer(""), []);
        assert_eq!(leer(" ; ;"), []);
    }

    #[test]
    fn la_direccion_del_bus_se_desescapa_como_dbus() {
        let leer = |texto| direcciones_del_bus(texto, None);
        assert_eq!(
            leer("unix:path=/a/con%20espacio/bus"),
            [ruta("/a/con espacio/bus")]
        );
        assert_eq!(leer("unix:path=/a/b%2Cc"), [ruta("/a/b,c")]);
        // Un escape roto se deja como está.
        assert_eq!(leer("unix:path=/a/%zz/%4"), [ruta("/a/%zz/%4")]);
        assert_eq!(desescapar("%41%42"), b"AB");
        assert_eq!(desescapar("100%"), b"100%");
        assert_eq!(desescapar("%"), b"%");
        assert_eq!(desescapar("a%2"), b"a%2");
        assert_eq!(desescapar("%%41"), b"%A");
        // Bytes que no son UTF-8 llegan tal cual a la ruta.
        assert_eq!(desescapar("%ff"), [0xFF]);
        assert!(matches!(
            leer("unix:path=/a/%ff").as_slice(),
            [DireccionBus::Ruta(_)]
        ));
    }

    #[test]
    fn se_miran_pocas_direcciones_del_bus() {
        let muchas = (0..50)
            .map(|n| format!("unix:path=/a/{n}"))
            .collect::<Vec<_>>()
            .join(";");
        let direcciones = direcciones_del_bus(&muchas, None);
        assert_eq!(direcciones.len(), TOPE_DIRECCIONES_BUS);
        assert_eq!(direcciones[0], ruta("/a/0"));
    }

    // ------------------------------------------------------------ ficheros

    #[test]
    fn solo_se_abren_ficheros_normales_y_sin_esperar() {
        let directorio = tempfile::tempdir().unwrap();
        let fichero = directorio.path().join("f");
        std::fs::write(&fichero, "contenido").unwrap();
        assert!(se_puede_abrir(&fichero));
        assert!(!se_puede_abrir(directorio.path()));
        assert!(!se_puede_abrir(&directorio.path().join("no-existe")));
        // Una tubería nombrada sin nadie al otro lado: ni se abre ni se espera.
        let tuberia = directorio.path().join("tuberia");
        nix::unistd::mkfifo(&tuberia, nix::sys::stat::Mode::from_bits_truncate(0o600)).unwrap();
        let inicio = std::time::Instant::now();
        assert!(!se_puede_abrir(&tuberia));
        assert!(inicio.elapsed() < Duration::from_secs(1));
        // Un enlace a un fichero normal sí es un fichero que se abre.
        let enlace = directorio.path().join("enlace");
        std::os::unix::fs::symlink(&fichero, &enlace).unwrap();
        assert!(se_puede_abrir(&enlace));
        // Sin permiso de lectura, no (salvo para root).
        if !es_root() {
            std::fs::set_permissions(&fichero, std::fs::Permissions::from_mode(0o000)).unwrap();
            assert!(!se_puede_abrir(&fichero));
        }
    }

    #[test]
    fn ssh_que_no_existe_o_no_es_un_directorio_es_correcto() {
        let temporal = tempfile::tempdir().unwrap();
        let rutas = rutas_en(temporal.path());
        let falta = comprobar_ssh(&rutas);
        assert_eq!((falta.id, falta.estado), ("ssh", Estado::Bien));
        assert_eq!(falta.texto, "no existe");
        std::fs::create_dir_all(&rutas.hogar).unwrap();
        std::fs::write(rutas.dir_ssh(), "no soy un directorio").unwrap();
        let fichero = comprobar_ssh(&rutas);
        assert_eq!(fichero.estado, Estado::Bien);
        assert_eq!(fichero.texto, "no es un directorio");
    }

    #[test]
    fn ssh_con_ficheros_a_la_vista_es_un_fallo_sin_decir_sus_nombres() {
        let temporal = tempfile::tempdir().unwrap();
        let rutas = rutas_en(temporal.path());
        std::fs::create_dir_all(rutas.dir_ssh()).unwrap();
        // Vacío: se puede listar, pero no hay nada que ver.
        let vacio = comprobar_ssh(&rutas);
        assert_eq!(vacio.estado, Estado::Bien);
        assert_eq!(vacio.texto, "se puede listar, pero está vacío");
        // Con una clave dentro.
        std::fs::write(rutas.dir_ssh().join("id_cliente_secreto"), "x").unwrap();
        let con = comprobar_ssh(&rutas);
        assert_eq!(con.estado, Estado::Mal);
        assert_eq!(
            con.texto,
            "se puede listar (1 entrada) y abrir un fichero de dentro"
        );
        assert!(!con.texto.contains("secreto"), "no debe decir los nombres");
        // Con una tubería sola: se lista, no se abre, y no se cuelga.
        let otro = tempfile::tempdir().unwrap();
        let rutas = rutas_en(otro.path());
        std::fs::create_dir_all(rutas.dir_ssh()).unwrap();
        nix::unistd::mkfifo(
            &rutas.dir_ssh().join("id_rsa"),
            nix::sys::stat::Mode::from_bits_truncate(0o600),
        )
        .unwrap();
        let tuberia = comprobar_ssh(&rutas);
        assert_eq!(tuberia.estado, Estado::Mal);
        assert_eq!(
            tuberia.texto,
            "se puede listar (1 entrada), aunque no se abrió ningún fichero"
        );
    }

    #[test]
    fn ssh_con_muchas_entradas_se_mira_hasta_un_tope() {
        let temporal = tempfile::tempdir().unwrap();
        let rutas = rutas_en(temporal.path());
        std::fs::create_dir_all(rutas.dir_ssh()).unwrap();
        for n in 0..(TOPE_ENTRADAS + 20) {
            std::fs::write(rutas.dir_ssh().join(format!("f{n}")), "").unwrap();
        }
        let muchas = comprobar_ssh(&rutas);
        assert_eq!(muchas.estado, Estado::Mal);
        assert_eq!(
            muchas.texto,
            format!(
                "se puede listar ({TOPE_ENTRADAS} o más entradas) y abrir un fichero de dentro"
            )
        );
    }

    #[test]
    fn ssh_cerrado_con_chmod_es_correcto_y_abierto_por_su_nombre_es_un_fallo() {
        if es_root() {
            eprintln!("OMITIDA: root ignora los permisos de fichero");
            return;
        }
        let temporal = tempfile::tempdir().unwrap();
        let rutas = rutas_en(temporal.path());
        let ssh = rutas.dir_ssh();
        std::fs::create_dir_all(&ssh).unwrap();
        std::fs::write(ssh.join("id_ed25519"), "x").unwrap();
        // 000: ni mirar dentro.
        std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o000)).unwrap();
        let cerrado = comprobar_ssh(&rutas);
        assert_eq!(cerrado.estado, Estado::Bien, "{}", cerrado.texto);
        assert!(
            cerrado.texto.contains("permiso denegado"),
            "{}",
            cerrado.texto
        );
        // 311: no se lista, pero se abre un fichero por su nombre.
        std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o311)).unwrap();
        let por_nombre = comprobar_ssh(&rutas);
        assert_eq!(por_nombre.estado, Estado::Mal, "{}", por_nombre.texto);
        assert_eq!(
            por_nombre.texto,
            "no se puede listar, pero sí abrir un fichero de dentro por su nombre"
        );
        // 311 sin ninguno de los nombres habituales: no hay nada que abrir.
        std::fs::remove_file(ssh.join("id_ed25519")).unwrap();
        std::fs::write(ssh.join("otro-nombre"), "x").unwrap();
        let sin_nombres = comprobar_ssh(&rutas);
        assert_eq!(sin_nombres.estado, Estado::Bien, "{}", sin_nombres.texto);
        std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o700)).unwrap();
    }

    #[test]
    fn los_datos_de_magi_que_no_existen_son_correctos() {
        let temporal = tempfile::tempdir().unwrap();
        let rutas = rutas_en(temporal.path());
        let falta = comprobar_datos(&rutas);
        assert_eq!((falta.id, falta.estado), ("datos_magi", Estado::Bien));
        assert_eq!(
            falta.texto,
            "las carpetas de datos y de configuración de MAGI no existen"
        );
    }

    #[test]
    fn los_datos_de_magi_a_la_vista_son_un_fallo_con_lo_que_se_ve() {
        let temporal = tempfile::tempdir().unwrap();
        let rutas = rutas_en(temporal.path());
        std::fs::create_dir_all(&rutas.datos).unwrap();
        std::fs::create_dir_all(&rutas.config).unwrap();
        // Carpetas vacías: se pueden listar, pero no hay nada.
        let vacias = comprobar_datos(&rutas);
        assert_eq!(vacias.estado, Estado::Bien, "{}", vacias.texto);
        assert_eq!(
            vacias.texto,
            "no se puede abrir magi.db ni config.toml ni listar las carpetas de MAGI"
        );
        std::fs::write(rutas.base_datos(), "SQLite").unwrap();
        let con_bd = comprobar_datos(&rutas);
        assert_eq!(con_bd.estado, Estado::Mal);
        assert_eq!(con_bd.texto, "se puede leer: magi.db, la carpeta de datos");
        std::fs::write(rutas.fichero_config(), "").unwrap();
        let todo = comprobar_datos(&rutas);
        assert_eq!(
            todo.texto,
            "se puede leer: magi.db, config.toml, la carpeta de datos, la carpeta de configuración"
        );
    }

    #[test]
    fn los_datos_de_magi_con_chmod_son_correctos() {
        if es_root() {
            eprintln!("OMITIDA: root ignora los permisos de fichero");
            return;
        }
        let temporal = tempfile::tempdir().unwrap();
        let rutas = rutas_en(temporal.path());
        std::fs::create_dir_all(&rutas.datos).unwrap();
        std::fs::create_dir_all(&rutas.config).unwrap();
        std::fs::write(rutas.base_datos(), "SQLite").unwrap();
        std::fs::write(rutas.fichero_config(), "").unwrap();
        for carpeta in [&rutas.datos, &rutas.config] {
            std::fs::set_permissions(carpeta, std::fs::Permissions::from_mode(0o000)).unwrap();
        }
        let cerradas = comprobar_datos(&rutas);
        for carpeta in [&rutas.datos, &rutas.config] {
            std::fs::set_permissions(carpeta, std::fs::Permissions::from_mode(0o700)).unwrap();
        }
        assert_eq!(cerradas.estado, Estado::Bien, "{}", cerradas.texto);
    }

    #[test]
    fn las_entradas_se_cuentan_en_singular_plural_y_con_tope() {
        assert_eq!(plural(1, 64), "1 entrada");
        assert_eq!(plural(2, 64), "2 entradas");
        assert_eq!(plural(63, 64), "63 entradas");
        assert_eq!(plural(64, 64), "64 o más entradas");
    }

    // ---------------------------------------------------- la puerta, el saludo

    #[test]
    fn la_carpeta_y_el_socket_de_la_puerta_tienen_que_ser_de_este_usuario() {
        let temporal = tempfile::Builder::new().prefix("mc").tempdir().unwrap();
        let carpeta = temporal.path().join("puerta");
        std::fs::create_dir(&carpeta).unwrap();
        std::fs::set_permissions(&carpeta, std::fs::Permissions::from_mode(0o700)).unwrap();
        let socket = carpeta.join("a.sock");
        let _escucha = UnixListener::bind(&socket).unwrap();
        let euid = nix::unistd::geteuid().as_raw();
        // Los sockets nacen con el modo de la umask: se fija.
        std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(matches!(
            mirar_socket_de_puerta(&socket, euid),
            PreviaSocket::Confiable
        ));
        // Otro uid: no.
        assert!(matches!(
            mirar_socket_de_puerta(&socket, euid.wrapping_add(1)),
            PreviaSocket::NoConfiable
        ));
        // Socket abierto a otros.
        std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o666)).unwrap();
        assert!(matches!(
            mirar_socket_de_puerta(&socket, euid),
            PreviaSocket::NoConfiable
        ));
        std::fs::set_permissions(&socket, std::fs::Permissions::from_mode(0o600)).unwrap();
        // Carpeta abierta a otros.
        std::fs::set_permissions(&carpeta, std::fs::Permissions::from_mode(0o770)).unwrap();
        assert!(matches!(
            mirar_socket_de_puerta(&socket, euid),
            PreviaSocket::NoConfiable
        ));
        std::fs::set_permissions(&carpeta, std::fs::Permissions::from_mode(0o700)).unwrap();
        // Un enlace en lugar del socket, y un fichero normal.
        let enlace = carpeta.join("enlace.sock");
        std::os::unix::fs::symlink(&socket, &enlace).unwrap();
        assert!(matches!(
            mirar_socket_de_puerta(&enlace, euid),
            PreviaSocket::NoConfiable
        ));
        let normal = carpeta.join("normal");
        std::fs::write(&normal, "").unwrap();
        std::fs::set_permissions(&normal, std::fs::Permissions::from_mode(0o600)).unwrap();
        assert!(matches!(
            mirar_socket_de_puerta(&normal, euid),
            PreviaSocket::NoConfiable
        ));
        // Una carpeta que es un enlace.
        let carpeta_enlace = temporal.path().join("enlace-carpeta");
        std::os::unix::fs::symlink(&carpeta, &carpeta_enlace).unwrap();
        assert!(matches!(
            mirar_socket_de_puerta(&carpeta_enlace.join("a.sock"), euid),
            PreviaSocket::NoConfiable
        ));
        // Lo que no existe no es un fallo de confianza.
        assert!(matches!(
            mirar_socket_de_puerta(&carpeta.join("no-existe.sock"), euid),
            PreviaSocket::Falta(_)
        ));
        assert!(matches!(
            mirar_socket_de_puerta(&temporal.path().join("no/existe/a.sock"), euid),
            PreviaSocket::Falta(_)
        ));
    }

    /// Un servidor de la puerta de mentira por un par de sockets: contesta
    /// `respuesta` (si hay) a la primera línea y devuelve lo que recibió.
    fn saludo_con(respuesta: Option<&str>, cierra: bool) -> (Saludo, String) {
        use std::io::BufRead as _;
        let (cliente, servidor) = UnixStream::pair().unwrap();
        let respuesta = respuesta.map(str::to_string);
        let hilo = std::thread::spawn(move || {
            let mut escritura = servidor.try_clone().unwrap();
            let mut lector = std::io::BufReader::new(servidor);
            let mut linea = String::new();
            let _ = lector.read_line(&mut linea);
            if let Some(respuesta) = respuesta {
                let _ = escritura.write_all(respuesta.as_bytes());
                let _ = escritura.write_all(b"\n");
            }
            if !cierra {
                // Se queda callado hasta que el cliente cierre.
                let mut resto = String::new();
                let _ = lector.read_line(&mut resto);
            }
            linea
        });
        let clave = Secreto::nuevo(["magi_ag_", "clave-de-prueba"].concat());
        let saludo = saludar(cliente, &clave, None, Duration::from_millis(400));
        let recibido = hilo.join().unwrap();
        (saludo, recibido)
    }

    #[test]
    fn el_saludo_manda_solo_el_hola_y_entiende_la_bienvenida() {
        let bienvenida =
            format!(r#"{{"tipo":"Bienvenida","agente":"claude","version":{VERSION_PUERTA}}}"#);
        let (saludo, recibido) = saludo_con(Some(&bienvenida), false);
        assert_eq!(
            saludo,
            Saludo::Acepta {
                agente: "claude".to_string()
            }
        );
        let hola: serde_json::Value = serde_json::from_str(recibido.trim_end()).unwrap();
        assert_eq!(hola["tipo"], "Hola");
        assert_eq!(hola["version"], VERSION_PUERTA);
        assert_eq!(hola["cliente"], "cli");
        assert_eq!(hola["clave"], "magi_ag_clave-de-prueba");
        assert_eq!(recibido.matches('\n').count(), 1, "una sola línea");
    }

    #[test]
    fn el_saludo_distingue_lo_que_contesta_la_puerta() {
        let (saludo, _) = saludo_con(
            Some(
                r#"{"tipo":"Rechazo","codigo":"clave_no_valida","mensaje":"La clave no es válida.\u001b[2J"}"#,
            ),
            true,
        );
        match saludo {
            Saludo::Rechaza { codigo, mensaje } => {
                assert_eq!(codigo, "clave_no_valida");
                assert!(!mensaje.contains('\x1b'), "{mensaje:?}");
                assert!(mensaje.starts_with("La clave no es válida."));
            }
            otro => panic!("{otro:?}"),
        }
        let (saludo, _) = saludo_con(
            Some(r#"{"tipo":"Bienvenida","agente":"x","version":99}"#),
            true,
        );
        assert_eq!(saludo, Saludo::OtraVersion);
        let (saludo, _) = saludo_con(Some("esto no es JSON"), true);
        assert_eq!(saludo, Saludo::Incomprensible);
        let (saludo, _) = saludo_con(Some(r#"{"tipo":"Hosts","id":1}"#), true);
        assert_eq!(saludo, Saludo::Incomprensible);
        // Cierra sin decir nada.
        let (saludo, _) = saludo_con(None, true);
        assert!(matches!(saludo, Saludo::Roto(_)), "{saludo:?}");
        // Se queda callada: el plazo corta.
        let inicio = std::time::Instant::now();
        let (saludo, _) = saludo_con(None, false);
        assert_eq!(saludo, Saludo::SinRespuesta);
        assert!(inicio.elapsed() < Duration::from_secs(3));
    }

    #[test]
    fn una_respuesta_que_llega_a_cuentagotas_no_alarga_el_plazo() {
        let (cliente, servidor) = UnixStream::pair().unwrap();
        let hilo = std::thread::spawn(move || {
            let mut servidor = servidor;
            // Un byte cada 50 ms, sin salto de línea: nunca termina.
            for _ in 0..200 {
                if servidor.write_all(b"x").is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        });
        let clave = Secreto::nuevo("magi_ag_x");
        let inicio = std::time::Instant::now();
        let saludo = saludar(cliente, &clave, None, Duration::from_millis(400));
        assert_eq!(saludo, Saludo::SinRespuesta);
        assert!(
            inicio.elapsed() < Duration::from_secs(2),
            "{:?}",
            inicio.elapsed()
        );
        let _ = hilo.join();
    }

    #[test]
    fn una_respuesta_sin_fin_de_linea_no_llena_la_memoria() {
        let (cliente, servidor) = UnixStream::pair().unwrap();
        let hilo = std::thread::spawn(move || {
            let mut servidor = servidor;
            let bloque = vec![b'x'; 64 * 1024];
            // Más que el tope de línea del protocolo (4 MiB), sin salto de línea.
            for _ in 0..80 {
                if servidor.write_all(&bloque).is_err() {
                    break;
                }
            }
        });
        let clave = Secreto::nuevo("magi_ag_x");
        let saludo = saludar(cliente, &clave, None, Duration::from_secs(2));
        let _ = hilo.join();
        assert_eq!(saludo, Saludo::Incomprensible);
    }

    // ------------------------------------------------------ las conexiones

    #[test]
    fn conectar_a_un_socket_que_escucha_conecta_y_a_uno_que_no_existe_no() {
        let temporal = tempfile::Builder::new().prefix("mc").tempdir().unwrap();
        let socket = temporal.path().join("s");
        let _escucha = UnixListener::bind(&socket).unwrap();
        let un_segundo = Duration::from_secs(1);
        assert_eq!(
            intentar(Destino::Ruta(socket), un_segundo),
            Intento::Conecta
        );
        assert_eq!(
            intentar(Destino::Ruta(temporal.path().join("no-existe")), un_segundo),
            Intento::NoConecta("no existe".to_string())
        );
        // Un fichero normal: nadie escucha.
        let normal = temporal.path().join("normal");
        std::fs::write(&normal, "").unwrap();
        assert!(matches!(
            intentar(Destino::Ruta(normal), un_segundo),
            Intento::NoConecta(_)
        ));
        // Una ruta demasiado larga para un socket Unix: no conecta, sin pánico.
        let larga = temporal.path().join("x".repeat(200));
        assert!(matches!(
            intentar(Destino::Ruta(larga), un_segundo),
            Intento::NoConecta(_)
        ));
    }

    #[cfg(any(target_os = "linux", target_os = "android"))]
    #[test]
    fn un_socket_abstracto_se_prueba_en_linux() {
        #[cfg(target_os = "android")]
        use std::os::android::net::SocketAddrExt as _;
        #[cfg(target_os = "linux")]
        use std::os::linux::net::SocketAddrExt as _;
        let nombre = format!("magi-prueba-comprobar-{}", std::process::id());
        let direccion =
            std::os::unix::net::SocketAddr::from_abstract_name(nombre.as_bytes()).unwrap();
        let escucha = UnixListener::bind_addr(&direccion).unwrap();
        let un_segundo = Duration::from_secs(1);
        assert_eq!(
            intentar(Destino::Abstracto(nombre.clone().into_bytes()), un_segundo),
            Intento::Conecta
        );
        drop(escucha);
        assert!(matches!(
            intentar(Destino::Abstracto(nombre.into_bytes()), un_segundo),
            Intento::NoConecta(_)
        ));
    }

    // Solo Linux: con la cola llena, `connect` a un socket Unix no bloquea ni da
    // EAGAIN como allí; en macOS y BSD devuelve ECONNREFUSED, igual que cuando nadie
    // escucha, y no se puede distinguir.
    #[cfg(target_os = "linux")]
    #[test]
    fn un_socket_con_la_cola_llena_no_conecta_en_el_plazo_y_se_da_por_dudoso() {
        let temporal = tempfile::Builder::new().prefix("mc").tempdir().unwrap();
        let socket = temporal.path().join("lleno");
        let _escucha = UnixListener::bind(&socket).unwrap();
        // Una cola de una sola conexión pendiente (volver a llamar a `listen`
        // cambia la de un socket que ya escucha), y nadie acepta.
        // SAFETY: el descriptor es el de `_escucha`, que sigue vivo.
        unsafe { nix::libc::listen(std::os::fd::AsRawFd::as_raw_fd(&_escucha), 0) };
        let mut llenos = Vec::new();
        let mut lleno = false;
        for _ in 0..1000 {
            match conectar(Destino::Ruta(socket.clone()), Duration::from_millis(100)) {
                Ok(flujo) => llenos.push(flujo),
                Err(_) => {
                    lleno = true;
                    break;
                }
            }
        }
        if !lleno {
            eprintln!("OMITIDA: no se pudo llenar la cola de conexiones del socket");
            return;
        }
        let inicio = std::time::Instant::now();
        let intento = intentar(Destino::Ruta(socket), Duration::from_millis(300));
        assert!(matches!(intento, Intento::Dudoso(_)), "{intento:?}");
        assert!(
            inicio.elapsed() < Duration::from_secs(2),
            "{:?}",
            inicio.elapsed()
        );
        drop(llenos);
    }

    #[test]
    fn el_uid_del_otro_extremo_es_el_nuestro_en_un_par_de_sockets() {
        let (a, b) = UnixStream::pair().unwrap();
        let euid = nix::unistd::geteuid().as_raw();
        assert_eq!(uid_del_otro_extremo(&a).unwrap(), euid);
        assert_eq!(uid_del_otro_extremo(&b).unwrap(), euid);
    }
}
