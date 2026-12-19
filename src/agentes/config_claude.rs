//! Los bloques de configuración que MAGI da para conectar un agente (informe de
//! la Fase 18, §7.11, D473 y R210, y de la 18b, §7.10): el de Claude Code y el
//! genérico (`mcpServers`). MAGI no escribe la configuración de Claude Code ni
//! la de otras aplicaciones: da el bloque y la persona lo aplica.
//!
//! Desde la 18b hay una sola clave por equipo, que `magi mcp` lee de
//! `agentes.clave` (la carpeta de datos de MAGI, que el sandbox ya niega): **el
//! bloque de Linux y el genérico no llevan la clave**, y sí el nombre del agente
//! (`MAGI_AGENTE_NOMBRE`). El de macOS la lleva solo en el `env` del sandbox,
//! para que `magi agente` funcione dentro (desde el sandbox no se lee el
//! fichero): es el único que la lleva.
//!
//! # El bloque de Claude Code
//!
//! Tres pasos, con las rutas ya resueltas: absolutas, o con `~/`, que el
//! sandbox entiende como el home (D506); las variables no las expande.
//!
//! 1. La orden `claude mcp add --env MAGI_AGENTE_NOMBRE=… --scope user
//!    --transport stdio magi -- magi mcp`, en dos líneas con `\`. Los `--env`
//!    van primero: `--env` admite varios pares y, si el nombre fuera justo
//!    detrás del último, `claude mcp add` lo leería como otro par y rechazaría
//!    la orden; entre los dos va siempre `--scope user --transport stdio`
//!    (D506). En Linux lleva además `--env XDG_DATA_HOME=<padre de la carpeta
//!    de datos de MAGI>` si esa carpeta no es la de por defecto
//!    (`~/.local/share/magi`): `magi mcp` busca ahí `agentes.clave`, y un
//!    anfitrión MCP que no pasa el entorno no la encontraría. Y `--env
//!    XDG_RUNTIME_DIR=<padre del directorio de ejecución de MAGI>`: un
//!    anfitrión MCP que no la pasa calcula `/tmp/magi-agentes-<uid>`, no
//!    encuentra la puerta del servidor que sí corre y arranca un segundo
//!    servidor sobre la misma `magi.db` (decisión del sprint 1 de la F18, que
//!    el ejemplo del informe no recoge). Solo se pone cuando el directorio de
//!    ejecución sale de ella (`<XDG_RUNTIME_DIR>/magi`); con el de reserva
//!    (`/tmp/magi-<uid>`) el agente calcula el mismo sin ayuda, y en macOS
//!    MAGI no la lee. El nombre va normalizado (`nombre::normalizar`), como lo
//!    guardará el servidor.
//! 2. El JSON de ajustes para `~/.claude/settings.json`: el sandbox activado y
//!    sin arrancar sin él ni reintentar fuera, `~/.ssh` negado como credencial
//!    y `filesystem.denyRead` con las carpetas de MAGI (datos, con
//!    `agentes.clave` dentro, configuración, estado y ejecución), el bus de
//!    sesión (de `DBUS_SESSION_BUS_ADDRESS`, solo si es `unix:path=`, y el de
//!    por defecto, `<XDG_RUNTIME_DIR>/bus`, si existe, esté o no la variable:
//!    es donde lo buscan GDBus y `sd-bus`), las carpetas de control del llavero
//!    (`keyring` y `gcr`, solo si existen) y el agente SSH (`SSH_AUTH_SOCK`, si
//!    está, y `ssh-agent.socket` del mismo directorio, si existe, esté o no la
//!    variable: como el bus, sigue ahí aunque la variable apunte a otro
//!    agente). Sin duplicados y siempre en ese orden. Si el bloque se genera
//!    sin `DBUS_SESSION_BUS_ADDRESS`, [`avisos_del_bloque`] lo dice: el bus
//!    podría estar en otra ruta que no se ve desde ahí.
//! 3. Reiniciar Claude Code y pedir al agente que ejecute `magi agente
//!    comprobar`.
//!
//! **Linux no abre sockets Unix al sandbox** (D473): con el filtro seccomp de
//! Claude Code no se llega a ninguno, y `allowAllUnixSockets` reabriría el
//! socket de siempre. El agente usa MCP. Ese filtro es opcional y Claude Code
//! arranca sin él, pero entonces los sockets Unix no se bloquean y la frontera
//! queda en lo que esconda `denyRead` (R217): por eso el bloque de Linux lleva,
//! entre los pasos 2 y 3, una línea que recomienda instalarlo (`npm install -g
//! @anthropic-ai/sandbox-runtime`). **macOS** sí tiene lista por ruta:
//! el bloque añade `sandbox.network.allowUnixSockets` con el socket de la
//! puerta y `env.MAGI_AGENTE_CLAVE`, para que `magi agente` funcione dentro, y
//! las rutas de macOS salen de `Rutas` (`ProjectDirs`).
//!
//! # El bloque genérico
//!
//! Solo el JSON `mcpServers`, con el nombre y, en Linux, la carpeta de datos
//! (si no es la de por defecto) y el directorio de ejecución en `env` (la vista
//! lo copia tal cual); los consejos de aislamiento
//! los escribe la orden `magi agentes config generica` por la salida de errores
//! ([`CONSEJO_GENERICO`]).
//!
//! # Lo puro y lo del proceso
//!
//! Las funciones `*_con` son puras: la plataforma y el entorno (bus de sesión,
//! agente SSH y qué carpetas del llavero existen) entran en un
//! [`EntornoConfig`], y la clave, ya leída, para probar los dos sistemas desde
//! Linux. [`bloque`] (el que usan la vista Agentes, `c`, y `magi agentes
//! config`) lo toma del proceso con [`EntornoConfig::del_proceso`] y lee
//! `agentes.clave` solo si el bloque la lleva ([`lleva_clave`]).
//!
//! Las claves de ajustes son las de la documentación de Claude Code de
//! diciembre de 2026. Si Claude Code las cambia (R210), el cambio va aquí, con
//! su instantánea (`tests/agentes_config.rs`), y en el manual.

use std::path::{Path, PathBuf};

use serde::Serialize;
use zeroize::Zeroizing;

use crate::protocolo::Secreto;
use crate::rutas::Rutas;

use super::clave::MotivoSinClave;

/// El nombre con que el bloque registra el servidor MCP en el agente.
pub const NOMBRE_SERVIDOR_MCP: &str = "magi";

/// La variable de entorno con la clave del agente (solo en el `env` del
/// sandbox del bloque de macOS).
pub const VARIABLE_CLAVE: &str = "MAGI_AGENTE_CLAVE";

/// La variable de entorno con el nombre que declara el agente.
pub const VARIABLE_NOMBRE: &str = super::nombre::VARIABLE_NOMBRE;

/// Para qué cliente es el bloque (la vista Agentes, `c`, y `magi agentes config
/// claude|generica`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClienteBloque {
    /// Claude Code: la orden `claude mcp add` y los ajustes del sandbox.
    Claude,
    /// Otro cliente MCP: el bloque `mcpServers`.
    Generico,
}

impl ClienteBloque {
    /// El nombre del agente cuando no se elige otro (informe de la 18b, §4.1):
    /// `claude` para Claude Code y `agente` para otro cliente.
    #[must_use]
    pub const fn nombre_por_defecto(self) -> &'static str {
        match self {
            Self::Claude => "claude",
            Self::Generico => super::nombre::POR_DEFECTO,
        }
    }
}

/// ¿Lleva la clave el bloque? Solo el de Claude Code en macOS, en el `env` del
/// sandbox (§7.10): los demás no, porque `magi mcp` la lee de `agentes.clave`.
#[must_use]
pub fn lleva_clave(cliente: ClienteBloque, plataforma: Plataforma) -> bool {
    cliente == ClienteBloque::Claude && plataforma == Plataforma::MacOs
}

/// El bloque de configuración de un agente con lo del proceso (la plataforma,
/// su entorno y las carpetas que existen): el que copia la vista Agentes (`c`)
/// y el que escribe `magi agentes config`. Lee `agentes.clave` solo si el bloque
/// la lleva ([`lleva_clave`]); si no se puede usar, el motivo. Va en
/// `Zeroizing`: en macOS lleva la clave.
pub fn bloque(
    cliente: ClienteBloque,
    nombre: &str,
    rutas: &Rutas,
) -> Result<Zeroizing<String>, MotivoSinClave> {
    bloque_con(
        cliente,
        nombre,
        rutas,
        &EntornoConfig::del_proceso(rutas),
        &super::clave::leer,
    )
}

/// El bloque de Claude Code con lo del proceso ([`bloque`] con
/// `ClienteBloque::Claude`): en macOS lee `agentes.clave`, y si no se puede
/// usar, el motivo.
pub fn bloque_claude(nombre: &str, rutas: &Rutas) -> Result<Zeroizing<String>, MotivoSinClave> {
    bloque(ClienteBloque::Claude, nombre, rutas)
}

/// El bloque genérico con lo del proceso: nunca lleva la clave, así que no lee
/// nada ni puede fallar.
#[must_use]
pub fn bloque_generico(nombre: &str, rutas: &Rutas) -> String {
    bloque_generico_con(nombre, rutas, &EntornoConfig::del_proceso(rutas))
}

/// [`bloque`] con el entorno y el lector de `agentes.clave` dados (las pruebas).
pub fn bloque_con(
    cliente: ClienteBloque,
    nombre: &str,
    rutas: &Rutas,
    entorno: &EntornoConfig,
    lector: &dyn Fn(&Path) -> Result<Secreto, MotivoSinClave>,
) -> Result<Zeroizing<String>, MotivoSinClave> {
    Ok(match cliente {
        ClienteBloque::Generico => Zeroizing::new(bloque_generico_con(nombre, rutas, entorno)),
        ClienteBloque::Claude => {
            let clave = if lleva_clave(cliente, entorno.plataforma) {
                Some(lector(&super::clave::ruta(rutas))?)
            } else {
                None
            };
            bloque_claude_con(
                nombre,
                clave.as_ref().map(Secreto::como_str),
                rutas,
                entorno,
            )
        }
    })
}

/// Los consejos del bloque genérico (informe, §7.11): `magi agentes config
/// generica` los escribe por la salida de errores, para que la estándar siga
/// siendo JSON puro y se pueda redirigir a un fichero.
pub const CONSEJO_GENERICO: [&str; 3] = [
    "Aísla al agente para que no pueda leer ~/.ssh ni las carpetas de MAGI",
    "(datos, configuración, estado y ejecución) ni llegar al socket de siempre (servidor.sock).",
    "Compruébalo desde dentro, en el terminal del agente, con «magi agente comprobar».",
];

/// Lo más largo que se acepta de una dirección del bus o de una ruta que llega
/// del entorno: lo que pase de aquí no es una ruta de verdad.
const TOPE_TEXTO_DE_ENTORNO: usize = 4096;

/// El sistema para el que se genera el bloque.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Plataforma {
    /// Linux (también Termux y WSL2): el sandbox no filtra sockets Unix por
    /// ruta.
    Linux,
    /// macOS: Seatbelt sí admite una lista de sockets por ruta.
    MacOs,
}

impl Plataforma {
    /// La de este binario.
    #[must_use]
    pub const fn actual() -> Self {
        if cfg!(target_os = "macos") {
            Self::MacOs
        } else {
            Self::Linux
        }
    }
}

/// Lo que el bloque necesita saber del equipo además de las [`Rutas`]: la
/// plataforma y lo que dice el entorno. Es un dato, no un acceso: así las
/// funciones `*_con` son puras.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntornoConfig {
    pub plataforma: Plataforma,
    /// `DBUS_SESSION_BUS_ADDRESS`, tal cual está en el entorno.
    pub bus_sesion: Option<String>,
    /// `SSH_AUTH_SOCK`, tal cual está en el entorno.
    pub agente_ssh: Option<String>,
    /// Las carpetas de control del llavero que existen (de las candidatas de
    /// [`carpetas_de_llavero`]); una que no está aquí no se deniega.
    pub carpetas_llavero: Vec<PathBuf>,
    /// Los sockets de uso habitual del directorio de ejecución del usuario que
    /// existen (de los candidatos de [`sockets_de_usuario`]: el bus de sesión
    /// por defecto y `ssh-agent.socket`); uno que no está aquí no se deniega.
    pub sockets_usuario: Vec<PathBuf>,
}

impl EntornoConfig {
    /// Un entorno sin nada: sin bus, sin agente SSH y sin carpetas del
    /// llavero.
    #[must_use]
    pub fn vacio(plataforma: Plataforma) -> Self {
        Self {
            plataforma,
            bus_sesion: None,
            agente_ssh: None,
            carpetas_llavero: Vec::new(),
            sockets_usuario: Vec::new(),
        }
    }

    /// El de este proceso: la plataforma del binario, las variables del
    /// entorno y las carpetas del llavero que existen de verdad.
    #[must_use]
    pub fn del_proceso(rutas: &Rutas) -> Self {
        let plataforma = Plataforma::actual();
        Self {
            plataforma,
            bus_sesion: variable_de_entorno("DBUS_SESSION_BUS_ADDRESS"),
            agente_ssh: variable_de_entorno("SSH_AUTH_SOCK"),
            carpetas_llavero: carpetas_de_llavero(rutas, plataforma)
                .into_iter()
                .filter(|carpeta| carpeta.is_dir())
                .collect(),
            sockets_usuario: sockets_de_usuario(rutas, plataforma)
                .into_iter()
                .filter(|socket| socket.exists())
                .collect(),
        }
    }
}

/// Una variable de entorno como texto, o `None` si falta, está vacía o no es
/// UTF-8 (no cabe en un JSON).
fn variable_de_entorno(nombre: &str) -> Option<String> {
    std::env::var_os(nombre)
        .and_then(|valor| valor.into_string().ok())
        .filter(|valor| !valor.is_empty())
}

// ------------------------------------------------------------------ las rutas

/// El directorio de ejecución del usuario (`XDG_RUNTIME_DIR`), si el de MAGI
/// sale de él (`<XDG_RUNTIME_DIR>/magi`). Con el de reserva
/// (`/tmp/magi-<uid>`) no hay tal cosa: su padre es `/tmp` y no es de nadie.
fn runtime_del_usuario(rutas: &Rutas) -> Option<PathBuf> {
    let runtime = rutas.dir_runtime();
    if runtime.file_name() != Some(std::ffi::OsStr::new("magi")) {
        return None;
    }
    runtime
        .parent()
        .filter(|padre| !padre.as_os_str().is_empty())
        .map(Path::to_path_buf)
}

/// Las carpetas por donde se llega al llavero del sistema (`gnome-keyring`,
/// `gcr`), junto al directorio de ejecución del usuario. Son las candidatas:
/// solo se deniegan las que existen. En macOS no hay ninguna (Seatbelt no
/// llega al Llavero de macOS).
#[must_use]
pub fn carpetas_de_llavero(rutas: &Rutas, plataforma: Plataforma) -> Vec<PathBuf> {
    match (plataforma, runtime_del_usuario(rutas)) {
        (Plataforma::Linux, Some(usuario)) => {
            vec![usuario.join("keyring"), usuario.join("gcr")]
        }
        _ => Vec::new(),
    }
}

/// Los sockets de uso habitual por donde se llega a algo que el agente no debe
/// tocar, junto al directorio de ejecución del usuario: el bus de sesión por
/// defecto (`bus`, por donde se llega al llavero del sistema) y
/// `ssh-agent.socket` (el agente SSH de systemd). Son los candidatos: solo se
/// deniegan los que existen. Sin la variable `DBUS_SESSION_BUS_ADDRESS`,
/// GDBus y `sd-bus` usan justo `<XDG_RUNTIME_DIR>/bus`. En macOS no hay ninguno.
#[must_use]
pub fn sockets_de_usuario(rutas: &Rutas, plataforma: Plataforma) -> Vec<PathBuf> {
    match (plataforma, runtime_del_usuario(rutas)) {
        (Plataforma::Linux, Some(usuario)) => {
            vec![usuario.join("bus"), usuario.join("ssh-agent.socket")]
        }
        _ => Vec::new(),
    }
}

/// Lo que se pasa como `XDG_RUNTIME_DIR` al servidor MCP: el directorio de
/// ejecución del usuario, solo en Linux y solo si el de MAGI sale de él.
fn runtime_para_el_agente(rutas: &Rutas, plataforma: Plataforma) -> Option<String> {
    if plataforma == Plataforma::MacOs {
        return None;
    }
    runtime_del_usuario(rutas).map(|ruta| ruta.display().to_string())
}

/// Lo que se pasa como `XDG_DATA_HOME` al servidor MCP: solo en Linux, y solo
/// si la carpeta de datos de MAGI sale de esa variable (`<XDG_DATA_HOME>/magi`)
/// y no es la de por defecto (`~/.local/share/magi`). `magi mcp` busca ahí
/// `agentes.clave`, y un anfitrión MCP que lo arranca con un entorno mínimo no
/// le pasaría la variable. En macOS MAGI no la lee.
fn datos_para_el_agente(rutas: &Rutas, plataforma: Plataforma) -> Option<String> {
    if plataforma == Plataforma::MacOs
        || rutas.datos == rutas.hogar.join(".local").join("share").join("magi")
        || rutas.datos.file_name() != Some(std::ffi::OsStr::new("magi"))
    {
        return None;
    }
    rutas
        .datos
        .parent()
        .filter(|padre| !padre.as_os_str().is_empty())
        .map(|padre| padre.display().to_string())
}

/// ¿Es un texto que puede ser una ruta absoluta de verdad? Empieza por `/`,
/// sin caracteres de control (un salto de línea en el entorno no entra en el
/// bloque) y con tope.
fn ruta_absoluta_valida(texto: &str) -> Option<String> {
    (texto.starts_with('/')
        && texto.len() <= TOPE_TEXTO_DE_ENTORNO
        && !texto.chars().any(char::is_control))
    .then(|| texto.to_string())
}

/// Deshace los `%hh` de un valor de dirección de D-Bus. `None` si un `%` no va
/// seguido de dos cifras hexadecimales o si el resultado no es UTF-8.
fn desescapar_dbus(valor: &str) -> Option<String> {
    let bytes = valor.as_bytes();
    let mut resultado = Vec::with_capacity(bytes.len());
    let mut indice = 0;
    while indice < bytes.len() {
        if bytes[indice] == b'%' {
            let cifras = bytes.get(indice + 1..indice + 3)?;
            let alto = char::from(cifras[0]).to_digit(16)?;
            let bajo = char::from(cifras[1]).to_digit(16)?;
            resultado.push(u8::try_from(alto * 16 + bajo).ok()?);
            indice += 3;
        } else {
            resultado.push(bytes[indice]);
            indice += 1;
        }
    }
    String::from_utf8(resultado).ok()
}

/// Los sockets del bus de sesión que dice una `DBUS_SESSION_BUS_ADDRESS`: solo
/// los de `unix:path=` (sin la parte `,guid=…` ni ninguna otra). Un socket
/// abstracto (`unix:abstract=`), `unix:runtime=yes` o cualquier otro
/// transporte no tienen ruta que negar y no salen.
fn rutas_del_bus(direccion: &str) -> Vec<String> {
    if direccion.len() > TOPE_TEXTO_DE_ENTORNO {
        return Vec::new();
    }
    let mut rutas = Vec::new();
    for una in direccion.split(';') {
        let Some(parametros) = una.strip_prefix("unix:") else {
            continue;
        };
        let ruta = parametros
            .split(',')
            .find_map(|par| par.strip_prefix("path="))
            .and_then(desescapar_dbus)
            .and_then(|ruta| ruta_absoluta_valida(&ruta));
        if let Some(ruta) = ruta {
            rutas.push(ruta);
        }
    }
    rutas
}

/// Todo lo que el sandbox no debe poder leer (`filesystem.denyRead`), en este
/// orden y sin duplicados: las carpetas de MAGI (datos, configuración, estado
/// y ejecución), el bus de sesión (el de `DBUS_SESSION_BUS_ADDRESS` y el de por
/// defecto del usuario, si existe, aunque la variable falte o apunte a otro
/// sitio), las carpetas de control del llavero que existen y el agente SSH
/// (`SSH_AUTH_SOCK`, si está, y `ssh-agent.socket`, si existe, aunque la
/// variable apunte a otro sitio).
#[must_use]
pub fn rutas_denegadas(rutas: &Rutas, entorno: &EntornoConfig) -> Vec<String> {
    let mut lista: Vec<String> = Vec::new();
    let mut anadir = |ruta: String| {
        if !ruta.is_empty() && !lista.contains(&ruta) {
            lista.push(ruta);
        }
    };
    for ruta in [&rutas.datos, &rutas.config, &rutas.estado] {
        anadir(ruta.display().to_string());
    }
    anadir(rutas.dir_runtime().display().to_string());
    if let Some(direccion) = &entorno.bus_sesion {
        for ruta in rutas_del_bus(direccion) {
            anadir(ruta);
        }
    }
    // El bus de por defecto, esté o no la variable (y apunte donde apunte): sin
    // ella es el que usan GDBus y `sd-bus`, y con otra sigue ahí para quien lo
    // pida por su ruta. Lo mismo el agente SSH de systemd, más abajo: con
    // `SSH_AUTH_SOCK` en otro sitio (el de gcr), sigue escuchando, y `magi
    // agente comprobar` lo mira siempre (§7.11, D506).
    let candidatos = sockets_de_usuario(rutas, entorno.plataforma);
    let existe = |socket: &PathBuf| entorno.sockets_usuario.contains(socket);
    if let Some(bus) = candidatos.first().filter(|socket| existe(socket)) {
        anadir(bus.display().to_string());
    }
    for carpeta in carpetas_de_llavero(rutas, entorno.plataforma) {
        if entorno.carpetas_llavero.contains(&carpeta) {
            anadir(carpeta.display().to_string());
        }
    }
    if let Some(ruta) = entorno.agente_ssh.as_deref().and_then(ruta_absoluta_valida) {
        anadir(ruta);
    }
    if let Some(agente) = candidatos.get(1).filter(|socket| existe(socket)) {
        anadir(agente.display().to_string());
    }
    lista
}

/// Lo que hay que decir a la persona sobre el bloque que se acaba de generar:
/// hoy, que se generó sin `DBUS_SESSION_BUS_ADDRESS` (una shell de `ssh`, de
/// `su`, de un servicio o de un `tmux` antiguo no la tiene) y que por eso el
/// bus de sesión podría estar en una ruta que no se ve desde aquí, así que el
/// bloque puede estar incompleto: el agente alcanzaría el llavero del sistema.
/// Solo en Linux (macOS no usa D-Bus). Va por la salida de errores de `magi
/// agentes config`.
#[must_use]
pub fn avisos_del_bloque(rutas: &Rutas, entorno: &EntornoConfig) -> Vec<String> {
    if entorno.plataforma != Plataforma::Linux || entorno.bus_sesion.is_some() {
        return Vec::new();
    }
    let negado = sockets_de_usuario(rutas, entorno.plataforma)
        .into_iter()
        .next()
        .filter(|bus| entorno.sockets_usuario.contains(bus))
        .map(|bus| bus.display().to_string());
    let cubierto = match negado {
        Some(bus) => format!("Se ha negado el bus por defecto ({bus}), pero "),
        None => "No hay bus por defecto que negar y ".to_string(),
    };
    vec![format!(
        "AVISO: DBUS_SESSION_BUS_ADDRESS no está definida en este shell, así que el bloque \
         puede estar incompleto. {cubierto}si el bus de sesión está en otra ruta no se ha \
         podido negar y el agente llegaría al llavero del sistema. Genera el bloque desde una \
         terminal de tu sesión (donde esa variable exista) y compruébalo con «magi agente \
         comprobar» desde dentro del sandbox."
    )]
}

// --------------------------------------------------------- los ajustes (JSON)

/// El JSON para `~/.claude/settings.json`. Los campos van en el orden en que
/// se serializan: el bloque es estable, y su instantánea lo vigila.
#[derive(Serialize)]
struct Ajustes<'a> {
    sandbox: AjustesSandbox,
    #[serde(skip_serializing_if = "Option::is_none")]
    env: Option<EntornoDeAjustes<'a>>,
}

#[derive(Serialize)]
struct AjustesSandbox {
    #[serde(rename = "enabled")]
    activado: bool,
    #[serde(rename = "failIfUnavailable")]
    fallar_si_no_hay: bool,
    #[serde(rename = "allowUnsandboxedCommands")]
    permitir_fuera_del_sandbox: bool,
    credentials: Credenciales,
    filesystem: SistemaDeFicheros,
    #[serde(skip_serializing_if = "Option::is_none")]
    network: Option<Red>,
}

#[derive(Serialize)]
struct Credenciales {
    files: Vec<FicheroDeCredencial>,
}

#[derive(Serialize)]
struct FicheroDeCredencial {
    path: &'static str,
    mode: &'static str,
}

#[derive(Serialize)]
struct SistemaDeFicheros {
    #[serde(rename = "denyRead")]
    denegar_lectura: Vec<String>,
}

#[derive(Serialize)]
struct Red {
    #[serde(rename = "allowUnixSockets")]
    sockets_unix_permitidos: Vec<String>,
}

/// El `env` de los ajustes de macOS. La clave va prestada: no se copia a otro
/// `String` que no se borraría al soltarlo.
#[derive(Serialize)]
struct EntornoDeAjustes<'a> {
    #[serde(rename = "MAGI_AGENTE_CLAVE")]
    clave: &'a str,
}

/// Lo que puede ocupar el `env` de los ajustes, además de la clave escapada: la
/// coma, los saltos de línea, la sangría, las llaves y el nombre de la
/// variable entre comillas (unos 45 bytes).
const HOLGURA_DEL_ENTORNO: usize = 64;

/// Lo más que puede crecer un byte de la clave al escaparlo en JSON
/// (`\u00XX`).
const ESCAPE_MAXIMO: usize = 6;

/// Los ajustes del sandbox para `~/.claude/settings.json`, como JSON con
/// sangría y un salto de línea al final. La clave va en `env` solo en macOS (y
/// solo si se da): en Linux no se usa. Van en `Zeroizing` y sin copias
/// sueltas de la clave: se serializan sin `String` intermedios sobre un búfer
/// con la capacidad de sobra reservada (no se realoja) y se copian a otro con
/// la capacidad exacta; los dos se borran al soltarlos.
#[must_use]
pub fn ajustes_de_claude(
    clave: Option<&str>,
    rutas: &Rutas,
    entorno: &EntornoConfig,
) -> Zeroizing<String> {
    let macos = entorno.plataforma == Plataforma::MacOs;
    let mut ajustes = Ajustes {
        sandbox: AjustesSandbox {
            activado: true,
            fallar_si_no_hay: true,
            permitir_fuera_del_sandbox: false,
            credentials: Credenciales {
                // Con `~`, como el ejemplo del informe (§7.11).
                files: vec![FicheroDeCredencial {
                    path: "~/.ssh",
                    mode: "deny",
                }],
            },
            filesystem: SistemaDeFicheros {
                denegar_lectura: rutas_denegadas(rutas, entorno),
            },
            // Solo macOS: en Linux no se abre ningún socket Unix (D473).
            network: macos.then(|| Red {
                sockets_unix_permitidos: vec![crate::servidor::puerta::ruta_puerta(rutas)
                    .display()
                    .to_string()],
            }),
        },
        env: None,
    };
    let Some(clave) = clave.filter(|_| macos) else {
        return Zeroizing::new(en_json(&ajustes));
    };
    // Lo que ocupa sin la clave (no es secreto) más lo más que puede ocupar el
    // `env` con ella: el búfer no se realoja y no deja copias en memoria.
    let sin_clave = serde_json::to_vec_pretty(&ajustes)
        .unwrap_or_default()
        .len();
    ajustes.env = Some(EntornoDeAjustes { clave });
    let capacidad = sin_clave + HOLGURA_DEL_ENTORNO + ESCAPE_MAXIMO * clave.len() + 1;
    let json = serializar_sin_realojar(&ajustes, capacidad);
    let texto = std::str::from_utf8(&json).unwrap_or_default();
    let mut ajustes_en_texto = Zeroizing::new(String::with_capacity(texto.len() + 1));
    ajustes_en_texto.push_str(texto);
    ajustes_en_texto.push('\n');
    ajustes_en_texto
}

/// Serializa con sangría en un búfer `Zeroizing` con `capacidad` reservada, sin
/// `String` intermedios. Si no cupiera, se vacía en vez de realojarlo (el
/// bloque saldría sin ajustes, como si fallara la serialización): nunca queda
/// una copia de lo serializado en memoria que no se borre.
fn serializar_sin_realojar(valor: &impl Serialize, capacidad: usize) -> Zeroizing<Vec<u8>> {
    let mut bufer = Zeroizing::new(Vec::with_capacity(capacidad));
    let mut acotado = EscrituraAcotada(&mut bufer);
    if serde_json::to_writer_pretty(&mut acotado, valor).is_err() {
        bufer.clear();
    }
    bufer
}

/// Un `Write` sobre un `Vec` que no pasa de la capacidad que ya tiene: lo que
/// no cabe es un error, nunca un realojo.
struct EscrituraAcotada<'a>(&'a mut Vec<u8>);

impl std::io::Write for EscrituraAcotada<'_> {
    fn write(&mut self, datos: &[u8]) -> std::io::Result<usize> {
        if datos.len() > self.0.capacity() - self.0.len() {
            return Err(std::io::Error::other(
                "el búfer de los ajustes se ha llenado",
            ));
        }
        self.0.extend_from_slice(datos);
        Ok(datos.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Serializa con sangría y un salto de línea al final. Estas estructuras no
/// pueden fallar al serializarse; si algún día fallaran, el bloque saldría
/// vacío y la orden lo diría antes de dar la clave por buena.
fn en_json(valor: &impl Serialize) -> String {
    let mut texto = serde_json::to_string_pretty(valor).unwrap_or_default();
    texto.push('\n');
    texto
}

// ------------------------------------------------------------- el bloque de Claude

/// Una palabra de la orden de shell: tal cual si es segura, y entre comillas
/// si no (una ruta con espacios o una clave con algo raro no rompe la orden).
fn palabra_de_shell(texto: &str) -> String {
    shell_escape::unix::escape(texto.into()).into_owned()
}

/// Lo que va entre el último `--env` y el nombre del servidor: `--env` admite
/// varios pares y, si el nombre va justo detrás, `claude mcp add` lo lee como
/// otro par y rechaza la orden (D506).
const OPCIONES_DE_REGISTRO: &str = "--scope user --transport stdio";

/// La orden `claude mcp add …`, en dos líneas con `\` como el ejemplo del
/// informe (§7.10 de la 18b): primero todos los `--env` (el nombre y, en Linux,
/// la carpeta de datos si no es la de por defecto y el directorio de
/// ejecución), y luego `--scope` y `--transport`, el nombre del servidor y
/// `-- magi mcp`. Nunca lleva la clave.
fn orden_de_registro(nombre: &str, rutas: &Rutas, entorno: &EntornoConfig) -> String {
    let mut variables = vec![format!("{VARIABLE_NOMBRE}={}", nombre_del_bloque(nombre))];
    if let Some(datos) = datos_para_el_agente(rutas, entorno.plataforma) {
        variables.push(format!("XDG_DATA_HOME={datos}"));
    }
    if let Some(runtime) = runtime_para_el_agente(rutas, entorno.plataforma) {
        variables.push(format!("XDG_RUNTIME_DIR={runtime}"));
    }
    let mut texto = String::from("claude mcp add");
    for variable in variables {
        texto.push_str(&format!(" --env {}", palabra_de_shell(&variable)));
    }
    texto.push_str(&format!(
        " \\\n  {OPCIONES_DE_REGISTRO} {NOMBRE_SERVIDOR_MCP} -- magi mcp\n"
    ));
    texto
}

/// El nombre del agente tal como lo guardará el servidor
/// (`nombre::normalizar`): «Claude Code» queda `claude-code`, y lo que no deja
/// nada, `agente`. Así el bloque dice lo que se verá en MAGI.
fn nombre_del_bloque(nombre: &str) -> String {
    super::nombre::normalizar(nombre)
}

/// La recomendación del filtro seccomp, solo en Linux (D506): el sandbox
/// arranca sin él, pero sin él no bloquea los sockets Unix y la frontera queda
/// en lo que `denyRead` esconda (R217).
const RECOMENDACION_SECCOMP: &str = "# En Linux, el filtro seccomp del sandbox es opcional y es \
     el que bloquea los sockets Unix:\n#   npm install -g @anthropic-ai/sandbox-runtime\n";

/// El paso 1 del bloque de Claude Code, antes de la orden.
const PASO_1: &str = "# 1) El servidor MCP de MAGI en Claude Code, para todos tus proyectos.\n\
                      #    La clave no va aquí: magi mcp la lee de la carpeta de MAGI.\n";

/// El paso 2, antes de los ajustes.
const PASO_2: &str = "\n# 2) Fusiona esto con tu ~/.claude/settings.json:\n";

/// El paso 3, al final.
const PASO_3: &str = "\n# 3) Reinicia Claude Code: /mcp debe enseñar «magi». Pide al agente que \
                      ejecute\n#    «magi agente comprobar» en su terminal y que te diga lo \
                      que sale.\n";

/// El bloque de Claude Code con el entorno dado (puro): la orden `claude mcp
/// add`, los ajustes del sandbox, en Linux la recomendación del filtro seccomp
/// y el paso de reiniciar y comprobar (§7.10 de la 18b). En Linux no lleva la
/// clave (`clave` se ignora); en macOS va una vez, en el `env` del sandbox, si
/// se da ([`bloque`] la lee de `agentes.clave`). Va en `Zeroizing`, armado con
/// su capacidad exacta: no se realoja y no deja copias de la clave.
#[must_use]
pub fn bloque_claude_con(
    nombre: &str,
    clave: Option<&str>,
    rutas: &Rutas,
    entorno: &EntornoConfig,
) -> Zeroizing<String> {
    let orden = orden_de_registro(nombre, rutas, entorno);
    let ajustes = ajustes_de_claude(clave, rutas, entorno);
    let seccomp = if entorno.plataforma == Plataforma::Linux {
        RECOMENDACION_SECCOMP
    } else {
        ""
    };
    let separador = if seccomp.is_empty() { "" } else { "\n" };
    let partes = [
        PASO_1,
        orden.as_str(),
        PASO_2,
        ajustes.as_str(),
        separador,
        seccomp,
        PASO_3,
    ];
    let mut texto = Zeroizing::new(String::with_capacity(
        partes.iter().map(|parte| parte.len()).sum(),
    ));
    for parte in partes {
        texto.push_str(parte);
    }
    texto
}

// ------------------------------------------------------------- el bloque genérico

#[derive(Serialize)]
struct DocumentoMcp {
    #[serde(rename = "mcpServers")]
    servidores: ServidoresMcp,
}

#[derive(Serialize)]
struct ServidoresMcp {
    magi: ServidorMcp,
}

#[derive(Serialize)]
struct ServidorMcp {
    #[serde(rename = "command")]
    comando: &'static str,
    #[serde(rename = "args")]
    argumentos: [&'static str; 1],
    env: EntornoMcp,
}

#[derive(Serialize)]
struct EntornoMcp {
    #[serde(rename = "MAGI_AGENTE_NOMBRE")]
    nombre: String,
    #[serde(rename = "XDG_DATA_HOME", skip_serializing_if = "Option::is_none")]
    datos: Option<String>,
    #[serde(rename = "XDG_RUNTIME_DIR", skip_serializing_if = "Option::is_none")]
    runtime: Option<String>,
}

/// El bloque genérico con el entorno dado (puro): solo JSON válido, que la
/// vista copia tal cual. `command` y `args` ven `magi` en el `PATH` del cliente
/// MCP; `env` lleva el nombre del agente y, en Linux, la carpeta de datos si no
/// es la de por defecto y el directorio de ejecución del usuario (como la orden
/// de Claude Code). Nunca lleva la clave: `magi mcp` la lee de
/// `agentes.clave`.
#[must_use]
pub fn bloque_generico_con(nombre: &str, rutas: &Rutas, entorno: &EntornoConfig) -> String {
    en_json(&DocumentoMcp {
        servidores: ServidoresMcp {
            magi: ServidorMcp {
                comando: "magi",
                argumentos: ["mcp"],
                env: EntornoMcp {
                    nombre: nombre_del_bloque(nombre),
                    datos: datos_para_el_agente(rutas, entorno.plataforma),
                    runtime: runtime_para_el_agente(rutas, entorno.plataforma),
                },
            },
        },
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use serde_json::Value;

    /// Una clave de ejemplo, por concatenación: no es una clave de nadie.
    fn clave() -> String {
        format!(
            "{}{}",
            "magi_ag_", "EjemploDeClaveDePruebas0123456789abcdefghij"
        )
    }

    /// [`bloque_claude_con`] como texto: en las pruebas, que la clave de
    /// ejemplo quede en memoria no importa.
    fn claude_en_texto(
        nombre: &str,
        clave: Option<&str>,
        rutas: &Rutas,
        entorno: &EntornoConfig,
    ) -> String {
        bloque_claude_con(nombre, clave, rutas, entorno).to_string()
    }

    fn rutas() -> Rutas {
        Rutas {
            datos: "/home/usuario/.local/share/magi".into(),
            config: "/home/usuario/.config/magi".into(),
            estado: "/home/usuario/.local/state/magi".into(),
            hogar: "/home/usuario".into(),
            runtime: "/run/user/1000/magi".into(),
        }
    }

    fn rutas_de_macos() -> Rutas {
        let datos = "/Users/usuario/Library/Application Support/org.4d3.magi";
        Rutas {
            datos: datos.into(),
            config: datos.into(),
            estado: datos.into(),
            hogar: "/Users/usuario".into(),
            runtime: "/Users/usuario/Library/Caches/org.4d3.magi/magi".into(),
        }
    }

    fn entorno_linux() -> EntornoConfig {
        EntornoConfig {
            plataforma: Plataforma::Linux,
            bus_sesion: Some("unix:path=/run/user/1000/bus".into()),
            agente_ssh: Some("/run/user/1000/ssh-agent.socket".into()),
            carpetas_llavero: vec!["/run/user/1000/keyring".into()],
            sockets_usuario: Vec::new(),
        }
    }

    /// Los ajustes de un bloque de Claude Code, ya como JSON: del encabezado
    /// del paso 2 a la siguiente línea de comentario (la del filtro seccomp en
    /// Linux, o el paso 3).
    fn ajustes_del_bloque(bloque: &str) -> Value {
        let desde = bloque.find("settings.json:\n").expect("paso 2") + "settings.json:\n".len();
        let hasta = desde + bloque[desde..].find("\n#").expect("lo que sigue al paso 2");
        serde_json::from_str(&bloque[desde..hasta]).expect("ajustes en JSON válido")
    }

    // ------------------------------------------------------------ las rutas

    #[test]
    fn el_bus_de_sesion_solo_sale_si_es_unix_path_y_sin_el_guid() {
        let casos: &[(&str, &[&str])] = &[
            ("unix:path=/run/user/1000/bus", &["/run/user/1000/bus"]),
            (
                "unix:path=/run/user/1000/bus,guid=0123456789abcdef",
                &["/run/user/1000/bus"],
            ),
            (
                "unix:guid=0123456789abcdef,path=/run/user/1000/bus",
                &["/run/user/1000/bus"],
            ),
            (
                "unix:path=/run/user/1000/bus,runtime=yes",
                &["/run/user/1000/bus"],
            ),
            // Dos direcciones: las dos de `unix:path=`.
            (
                "unix:path=/run/user/1000/bus;unix:path=/tmp/otro-bus,guid=ab",
                &["/run/user/1000/bus", "/tmp/otro-bus"],
            ),
            // Escapes de D-Bus.
            (
                "unix:path=/run/user/1000/mi%20bus",
                &["/run/user/1000/mi bus"],
            ),
            ("unix:path=/tmp/%C3%B1andu", &["/tmp/ñandu"]),
            // Sin ruta que negar.
            ("unix:abstract=/tmp/dbus-AbCdEf,guid=0123", &[]),
            ("unix:runtime=yes", &[]),
            ("unix:tmpdir=/tmp", &[]),
            ("tcp:host=192.0.2.10,port=4000", &[]),
            ("unixexec:path=/usr/bin/dbus-daemon", &[]),
            ("autolaunch:", &[]),
            // Lo que no es una ruta de verdad.
            ("unix:path=relativa/bus", &[]),
            ("unix:path=", &[]),
            ("unix:path=%zz", &[]),
            ("unix:path=%4", &[]),
            ("unix:path=/tmp/%FF%FE", &[]),
            ("unix:path=/tmp/a%0Ab", &[]),
            ("unix:path=/tmp/a\nb", &[]),
            ("", &[]),
            (";;;", &[]),
        ];
        for (direccion, esperadas) in casos {
            assert_eq!(
                rutas_del_bus(direccion),
                *esperadas,
                "dirección {direccion:?}"
            );
        }
        // Una dirección enorme no es una dirección.
        let enorme = format!("unix:path=/{}", "a".repeat(TOPE_TEXTO_DE_ENTORNO));
        assert!(rutas_del_bus(&enorme).is_empty());
    }

    #[test]
    fn la_lista_de_rutas_denegadas_va_en_el_orden_del_informe() {
        assert_eq!(
            rutas_denegadas(&rutas(), &entorno_linux()),
            [
                "/home/usuario/.local/share/magi",
                "/home/usuario/.config/magi",
                "/home/usuario/.local/state/magi",
                "/run/user/1000/magi",
                "/run/user/1000/bus",
                "/run/user/1000/keyring",
                "/run/user/1000/ssh-agent.socket",
            ]
        );
    }

    #[test]
    fn sin_bus_ni_agente_ni_llavero_solo_quedan_las_carpetas_de_magi() {
        let solo_magi = rutas_denegadas(&rutas(), &EntornoConfig::vacio(Plataforma::Linux));
        assert_eq!(solo_magi.len(), 4, "{solo_magi:?}");
        // Un bus abstracto no añade nada.
        let abstracto = EntornoConfig {
            bus_sesion: Some("unix:abstract=/tmp/dbus-AbCdEf,guid=0123".into()),
            ..EntornoConfig::vacio(Plataforma::Linux)
        };
        assert_eq!(rutas_denegadas(&rutas(), &abstracto), solo_magi);
    }

    #[test]
    fn el_llavero_solo_se_deniega_si_la_carpeta_existe() {
        let sin = |carpetas: &[&str]| {
            let entorno = EntornoConfig {
                carpetas_llavero: carpetas.iter().map(PathBuf::from).collect(),
                ..EntornoConfig::vacio(Plataforma::Linux)
            };
            rutas_denegadas(&rutas(), &entorno)
        };
        assert!(!sin(&[]).iter().any(|r| r.contains("keyring")));
        assert!(sin(&["/run/user/1000/keyring"]).contains(&"/run/user/1000/keyring".to_string()));
        let las_dos = sin(&["/run/user/1000/gcr", "/run/user/1000/keyring"]);
        // En el orden de las candidatas (keyring y luego gcr), no en el de entrada.
        let posicion = |trozo: &str| las_dos.iter().position(|r| r.ends_with(trozo)).unwrap();
        assert!(posicion("keyring") < posicion("gcr"), "{las_dos:?}");
        // Una carpeta que no es candidata no se cuela.
        assert_eq!(sin(&["/etc"]).len(), 4);
        // Con el directorio de ejecución de reserva no hay candidatas.
        let reserva = Rutas {
            runtime: "/tmp/magi-1000".into(),
            ..rutas()
        };
        assert!(carpetas_de_llavero(&reserva, Plataforma::Linux).is_empty());
        assert!(carpetas_de_llavero(&rutas(), Plataforma::MacOs).is_empty());
    }

    /// Regresión (revisión de cierre, cliente[3]): sin `DBUS_SESSION_BUS_ADDRESS`
    /// en el entorno de quien genera el bloque, el bus por defecto del usuario
    /// (`<XDG_RUNTIME_DIR>/bus`) también se niega si existe, y con él el agente
    /// SSH de systemd, esté o no `SSH_AUTH_SOCK`.
    #[test]
    fn sin_la_variable_del_bus_se_niega_el_bus_por_defecto_si_existe() {
        let sin_variable = EntornoConfig {
            sockets_usuario: vec![
                "/run/user/1000/bus".into(),
                "/run/user/1000/ssh-agent.socket".into(),
            ],
            ..EntornoConfig::vacio(Plataforma::Linux)
        };
        let lista = rutas_denegadas(&rutas(), &sin_variable);
        assert_eq!(
            lista,
            [
                "/home/usuario/.local/share/magi",
                "/home/usuario/.config/magi",
                "/home/usuario/.local/state/magi",
                "/run/user/1000/magi",
                "/run/user/1000/bus",
                "/run/user/1000/ssh-agent.socket",
            ]
        );
        // Lo que no existe no se niega (no está en `sockets_usuario`).
        let sin_nada = rutas_denegadas(&rutas(), &EntornoConfig::vacio(Plataforma::Linux));
        assert_eq!(sin_nada.len(), 4, "{sin_nada:?}");
        // Con la variable apuntando a otro bus, el de por defecto sigue negado.
        let otro_bus = EntornoConfig {
            bus_sesion: Some("unix:path=/tmp/dbus-AbCdEf,guid=0123".into()),
            sockets_usuario: vec!["/run/user/1000/bus".into()],
            ..EntornoConfig::vacio(Plataforma::Linux)
        };
        let lista = rutas_denegadas(&rutas(), &otro_bus);
        assert!(lista.contains(&"/tmp/dbus-AbCdEf".to_string()), "{lista:?}");
        assert!(
            lista.contains(&"/run/user/1000/bus".to_string()),
            "{lista:?}"
        );
        // Regresión (revisión del Sprint 0, D506): con `SSH_AUTH_SOCK` en otro
        // sitio (el agente de gcr), `ssh-agent.socket` no se negaba aunque
        // existiera, y `magi agente comprobar` daba ✕ con el bloque que generó
        // MAGI. Ahora se niega si existe, como el bus por defecto, detrás del
        // de la variable.
        let con_agente = EntornoConfig {
            agente_ssh: Some("/run/user/1000/gcr/ssh".into()),
            sockets_usuario: vec![
                "/run/user/1000/bus".into(),
                "/run/user/1000/ssh-agent.socket".into(),
            ],
            ..EntornoConfig::vacio(Plataforma::Linux)
        };
        let lista = rutas_denegadas(&rutas(), &con_agente);
        assert_eq!(
            lista[4..],
            [
                "/run/user/1000/bus",
                "/run/user/1000/gcr/ssh",
                "/run/user/1000/ssh-agent.socket",
            ],
            "{lista:?}"
        );
        // Con la variable apuntando justo a él, sale una sola vez.
        let el_mismo = EntornoConfig {
            agente_ssh: Some("/run/user/1000/ssh-agent.socket".into()),
            ..con_agente.clone()
        };
        let lista = rutas_denegadas(&rutas(), &el_mismo);
        assert_eq!(
            lista
                .iter()
                .filter(|ruta| ruta.ends_with("ssh-agent.socket"))
                .count(),
            1,
            "{lista:?}"
        );
        // Y si no existe, no se niega aunque falte la variable.
        let sin_socket = EntornoConfig {
            sockets_usuario: vec!["/run/user/1000/bus".into()],
            ..con_agente
        };
        let lista = rutas_denegadas(&rutas(), &sin_socket);
        assert!(!lista.iter().any(|ruta| ruta.ends_with("ssh-agent.socket")));
        // Con el directorio de ejecución de reserva o en macOS no hay candidatos.
        let reserva = Rutas {
            runtime: "/tmp/magi-1000".into(),
            ..rutas()
        };
        assert!(sockets_de_usuario(&reserva, Plataforma::Linux).is_empty());
        assert!(sockets_de_usuario(&rutas(), Plataforma::MacOs).is_empty());
    }

    #[test]
    fn el_aviso_del_bloque_solo_sale_en_linux_y_sin_la_variable_del_bus() {
        let con_variable = EntornoConfig {
            bus_sesion: Some("unix:path=/run/user/1000/bus".into()),
            ..EntornoConfig::vacio(Plataforma::Linux)
        };
        assert!(avisos_del_bloque(&rutas(), &con_variable).is_empty());
        // macOS no usa D-Bus.
        assert!(
            avisos_del_bloque(&rutas_de_macos(), &EntornoConfig::vacio(Plataforma::MacOs))
                .is_empty()
        );
        // Sin la variable, y con el bus por defecto a la vista: se dice cuál se negó.
        let con_bus = EntornoConfig {
            sockets_usuario: vec!["/run/user/1000/bus".into()],
            ..EntornoConfig::vacio(Plataforma::Linux)
        };
        let avisos = avisos_del_bloque(&rutas(), &con_bus);
        assert_eq!(avisos.len(), 1);
        assert!(avisos[0].contains("DBUS_SESSION_BUS_ADDRESS"), "{avisos:?}");
        assert!(avisos[0].contains("puede estar incompleto"), "{avisos:?}");
        assert!(
            avisos[0].contains("Se ha negado el bus por defecto (/run/user/1000/bus)"),
            "{avisos:?}"
        );
        // Sin bus por defecto, el aviso lo dice.
        let sin_bus = avisos_del_bloque(&rutas(), &EntornoConfig::vacio(Plataforma::Linux));
        assert!(
            sin_bus[0].contains("No hay bus por defecto que negar"),
            "{sin_bus:?}"
        );
        // Ninguno lleva una clave ni cosa parecida.
        assert!(!avisos.concat().contains("magi_ag_"));
    }

    #[test]
    fn las_rutas_repetidas_salen_una_sola_vez() {
        let entorno = EntornoConfig {
            // El mismo socket por el bus y por el agente SSH.
            bus_sesion: Some("unix:path=/run/user/1000/agente".into()),
            agente_ssh: Some("/run/user/1000/agente".into()),
            ..EntornoConfig::vacio(Plataforma::Linux)
        };
        let lista = rutas_denegadas(&rutas(), &entorno);
        assert_eq!(
            lista
                .iter()
                .filter(|ruta| *ruta == "/run/user/1000/agente")
                .count(),
            1
        );
        // En macOS datos, configuración y estado son la misma carpeta.
        let lista = rutas_denegadas(&rutas_de_macos(), &EntornoConfig::vacio(Plataforma::MacOs));
        assert_eq!(
            lista,
            [
                "/Users/usuario/Library/Application Support/org.4d3.magi",
                "/Users/usuario/Library/Caches/org.4d3.magi/magi"
            ]
        );
    }

    #[test]
    fn un_agente_ssh_que_no_es_una_ruta_absoluta_no_se_cuela() {
        for malo in ["", "relativo/agente", "/tmp/a\nb", "/tmp/a\u{1b}[2J"] {
            let entorno = EntornoConfig {
                agente_ssh: Some(malo.into()),
                ..EntornoConfig::vacio(Plataforma::Linux)
            };
            assert_eq!(
                rutas_denegadas(&rutas(), &entorno).len(),
                4,
                "agente SSH {malo:?}"
            );
        }
    }

    #[test]
    fn unas_rutas_vacias_no_dejan_entradas_vacias() {
        // El móvil no tiene directorio de ejecución.
        let sin_runtime = Rutas {
            runtime: PathBuf::new(),
            ..rutas()
        };
        let lista = rutas_denegadas(&sin_runtime, &EntornoConfig::vacio(Plataforma::Linux));
        assert!(lista.iter().all(|ruta| !ruta.is_empty()), "{lista:?}");
        assert_eq!(lista.len(), 3);
    }

    #[test]
    fn el_entorno_del_proceso_mira_que_carpetas_del_llavero_existen() {
        let temporal = tempfile::tempdir().unwrap();
        let usuario = temporal.path().join("run");
        let magi = usuario.join("magi");
        std::fs::create_dir_all(usuario.join("keyring")).unwrap();
        // `gcr` no existe; `keyring` es un directorio.
        let rutas = Rutas {
            runtime: magi,
            ..rutas()
        };
        // En macOS no hay carpetas de llavero que negar.
        let esperadas: Vec<PathBuf> = if Plataforma::actual() == Plataforma::Linux {
            vec![usuario.join("keyring")]
        } else {
            Vec::new()
        };
        let entorno = EntornoConfig::del_proceso(&rutas);
        assert_eq!(entorno.carpetas_llavero, esperadas);
        // Un fichero con ese nombre no es una carpeta.
        std::fs::write(usuario.join("gcr"), b"").unwrap();
        let entorno = EntornoConfig::del_proceso(&rutas);
        assert_eq!(entorno.carpetas_llavero, esperadas);
    }

    // -------------------------------------------------- el bloque de Claude Code

    #[test]
    fn el_bloque_de_macos_se_arma_en_zeroizing_sin_realojos() {
        let macos = EntornoConfig::vacio(Plataforma::MacOs);
        let clave = clave();
        let ajustes = ajustes_de_claude(Some(&clave), &rutas_de_macos(), &macos);
        // Con la capacidad justa: no hubo realojos que dejaran copias.
        assert_eq!(ajustes.capacity(), ajustes.len());
        assert_eq!(ajustes.matches(clave.as_str()).count(), 1, "{}", *ajustes);
        let bloque = bloque_claude_con("claude", Some(&clave), &rutas_de_macos(), &macos);
        assert_eq!(bloque.capacity(), bloque.len());
        assert_eq!(bloque.matches(clave.as_str()).count(), 1);
        // Que es lo mismo, byte a byte, lo vigila la instantánea `claude_macos`
        // de `tests/agentes_config.rs`.
        // Una clave que hubiera que escapar entera también cabe.
        let rara = "\u{1}".repeat(51);
        let ajustes = ajustes_de_claude(Some(&rara), &rutas_de_macos(), &macos);
        let valor: serde_json::Value = serde_json::from_str(&ajustes).unwrap();
        assert_eq!(valor["env"]["MAGI_AGENTE_CLAVE"], rara.as_str());
    }

    #[test]
    fn serializar_sin_realojar_no_crece_y_si_no_cabe_se_vacia() {
        let valor = serde_json::json!({ "clave": "x".repeat(100) });
        let justo = serde_json::to_vec_pretty(&valor).unwrap().len();
        let entero = serializar_sin_realojar(&valor, justo);
        assert_eq!(entero.len(), justo);
        assert_eq!(entero.capacity(), justo, "no se realojó");
        let corto = serializar_sin_realojar(&valor, justo - 1);
        assert!(corto.is_empty(), "lo que no cabe no se deja a medias");
        assert!(corto.capacity() < justo, "no creció para que cupiera");
    }

    #[test]
    fn la_orden_de_registro_es_la_del_informe_con_el_runtime_del_usuario() {
        let bloque = claude_en_texto("claude", Some(clave().as_str()), &rutas(), &entorno_linux());
        // Como el ejemplo del informe (§7.10 de la 18b, D506): los `--env`
        // primero (el nombre, sin la clave) y, entre el último y el nombre,
        // `--scope` y `--transport`.
        let orden = "claude mcp add --env MAGI_AGENTE_NOMBRE=claude --env \
             XDG_RUNTIME_DIR=/run/user/1000 \\\n  --scope user --transport stdio magi -- magi mcp\n";
        assert!(bloque.contains(orden), "{bloque}");
        assert!(
            bloque.starts_with(
                "# 1) El servidor MCP de MAGI en Claude Code, para todos tus proyectos.\n\
                 #    La clave no va aquí: magi mcp la lee de la carpeta de MAGI.\n"
            ),
            "{bloque}"
        );
        // En Linux, la clave no sale en ningún sitio aunque se dé.
        assert!(!bloque.contains(&clave()), "{bloque}");
        assert!(!bloque.contains("magi_ag_"), "{bloque}");
        assert!(!bloque.contains("MAGI_AGENTE_CLAVE"), "{bloque}");
    }

    /// Lo que hay entre el último `--env` de la orden y el nombre del
    /// servidor, sin el valor de ese `--env` (que puede llevar espacios entre
    /// comillas, o `'\''`) ni los saltos de línea con `\`.
    fn entre_el_ultimo_env_y_el_nombre(bloque: &str) -> Vec<String> {
        let orden = &bloque[bloque.find("claude mcp add").expect("la orden")..];
        let orden = &orden[..orden.find(" -- magi mcp\n").expect("el final de la orden")];
        let tras_env = &orden[orden.rfind("--env ").expect("algún --env") + "--env ".len()..];
        // El valor del `--env`: hasta el primer espacio fuera de comillas
        // simples y que no va escapado, como lo parte el shell.
        let mut en_comillas = false;
        let mut escapada = false;
        let mut fin_del_valor = tras_env.len();
        for (sitio, letra) in tras_env.char_indices() {
            match letra {
                _ if escapada => escapada = false,
                '\\' if !en_comillas => escapada = true,
                '\'' => en_comillas = !en_comillas,
                ' ' if !en_comillas => {
                    fin_del_valor = sitio;
                    break;
                }
                _ => {}
            }
        }
        tras_env[fin_del_valor..]
            .split_whitespace()
            .filter(|palabra| *palabra != "\\")
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn el_nombre_nunca_va_justo_detras_de_un_env() {
        // `--env` admite varios pares: el nombre justo detrás del último sería
        // otro par y `claude mcp add` rechazaría la orden (D506). Con y sin el
        // `XDG_RUNTIME_DIR`, con una ruta con espacios y en macOS.
        let rara = Rutas {
            runtime: "/run/user/mi usuario/it's/magi".into(),
            ..rutas()
        };
        let reserva = Rutas {
            runtime: "/tmp/magi-1000".into(),
            ..rutas()
        };
        let bloques = [
            claude_en_texto("c", Some(clave().as_str()), &rutas(), &entorno_linux()),
            claude_en_texto("c", Some(clave().as_str()), &rara, &entorno_linux()),
            claude_en_texto("c", Some(clave().as_str()), &reserva, &entorno_linux()),
            claude_en_texto(
                "c",
                Some(clave().as_str()),
                &rutas_de_macos(),
                &EntornoConfig::vacio(Plataforma::MacOs),
            ),
        ];
        for bloque in &bloques {
            assert_eq!(
                entre_el_ultimo_env_y_el_nombre(bloque),
                ["--scope", "user", "--transport", "stdio", "magi"],
                "{bloque}"
            );
            // Y ninguna opción antes de los `--env`.
            assert!(bloque.contains("claude mcp add --env "), "{bloque}");
        }
    }

    #[test]
    fn el_filtro_seccomp_se_recomienda_solo_en_linux_entre_los_pasos_2_y_3() {
        let linux = claude_en_texto("c", Some(clave().as_str()), &rutas(), &entorno_linux());
        let recomendacion = "\n# En Linux, el filtro seccomp del sandbox es opcional y es el que \
             bloquea los sockets Unix:\n#   npm install -g @anthropic-ai/sandbox-runtime\n\n# 3) ";
        assert!(linux.contains(recomendacion), "{linux}");
        // Tras el JSON de los ajustes, con su línea en blanco.
        assert!(
            linux.contains("}\n\n# En Linux, el filtro seccomp"),
            "{linux}"
        );
        let macos = claude_en_texto(
            "c",
            Some(clave().as_str()),
            &rutas_de_macos(),
            &EntornoConfig::vacio(Plataforma::MacOs),
        );
        assert!(!macos.contains("seccomp"), "{macos}");
        assert!(!macos.contains("sandbox-runtime"), "{macos}");
        assert!(macos.contains("}\n\n# 3) "), "{macos}");
    }

    #[test]
    fn el_runtime_solo_va_cuando_sale_de_xdg_runtime_dir_y_en_linux() {
        let con = |rutas: &Rutas, plataforma| {
            claude_en_texto(
                "c",
                Some(clave().as_str()),
                rutas,
                &EntornoConfig::vacio(plataforma),
            )
        };
        assert!(con(&rutas(), Plataforma::Linux).contains("XDG_RUNTIME_DIR=/run/user/1000 "));
        // Con el directorio de reserva, el agente calcula el mismo sin ayuda:
        // `XDG_RUNTIME_DIR=/tmp` lo estropearía.
        let reserva = Rutas {
            runtime: "/tmp/magi-1000".into(),
            ..rutas()
        };
        assert!(!con(&reserva, Plataforma::Linux).contains("XDG_RUNTIME_DIR"));
        // macOS no lee `XDG_RUNTIME_DIR`.
        assert!(!con(&rutas_de_macos(), Plataforma::MacOs).contains("XDG_RUNTIME_DIR"));
        let generico = bloque_generico_con(
            "c",
            &rutas_de_macos(),
            &EntornoConfig::vacio(Plataforma::MacOs),
        );
        assert!(!generico.contains("XDG_RUNTIME_DIR"), "{generico}");
    }

    #[test]
    fn una_ruta_con_espacios_o_comillas_no_rompe_la_orden() {
        let rara = Rutas {
            runtime: "/run/user/mi usuario/it's/magi".into(),
            ..rutas()
        };
        let bloque = claude_en_texto(
            "c",
            Some(clave().as_str()),
            &rara,
            &EntornoConfig::vacio(Plataforma::Linux),
        );
        assert!(
            bloque.contains("--env 'XDG_RUNTIME_DIR=/run/user/mi usuario/it'\\''s' \\\n"),
            "{bloque}"
        );
        // Un nombre con algo que el shell interpretaría sale normalizado: solo
        // minúsculas, cifras y guiones.
        let bloque = claude_en_texto(
            "$(reboot);x 'Claude Code'",
            None,
            &rutas(),
            &EntornoConfig::vacio(Plataforma::Linux),
        );
        assert!(
            bloque.contains(
                "--env MAGI_AGENTE_NOMBRE=reboot-x-claude-code --env XDG_RUNTIME_DIR=/run/user/1000 \\\n"
            ),
            "{bloque}"
        );
    }

    #[test]
    fn un_directorio_de_ejecucion_con_saltos_de_linea_no_parte_la_orden() {
        // Una ruta de pesadilla: el salto de línea queda dentro de las comillas
        // y no abre una orden nueva ni una línea de comentario.
        let rara = Rutas {
            runtime: "/run/user/a\n# 9) otra cosa\nb/magi".into(),
            ..rutas()
        };
        let entorno = EntornoConfig::vacio(Plataforma::Linux);
        let bloque = claude_en_texto("c", Some(clave().as_str()), &rara, &entorno);
        assert!(
            bloque.contains("--env 'XDG_RUNTIME_DIR=/run/user/a\n# 9) otra cosa\nb' \\\n"),
            "{bloque}"
        );
        // Y los ajustes siguen siendo un JSON válido con la ruta escapada.
        let ajustes = ajustes_del_bloque(&bloque);
        let denegadas = ajustes["sandbox"]["filesystem"]["denyRead"]
            .as_array()
            .unwrap();
        assert!(denegadas.contains(&Value::String("/run/user/a\n# 9) otra cosa\nb/magi".into())));
    }

    #[test]
    fn los_ajustes_de_linux_son_un_json_valido_con_las_claves_del_informe() {
        let bloque = claude_en_texto("claude", Some(clave().as_str()), &rutas(), &entorno_linux());
        let ajustes = ajustes_del_bloque(&bloque);
        let sandbox = &ajustes["sandbox"];
        assert_eq!(sandbox["enabled"], true);
        assert_eq!(sandbox["failIfUnavailable"], true);
        assert_eq!(sandbox["allowUnsandboxedCommands"], false);
        assert_eq!(
            sandbox["credentials"]["files"],
            serde_json::json!([{ "path": "~/.ssh", "mode": "deny" }])
        );
        let denegadas: Vec<&str> = sandbox["filesystem"]["denyRead"]
            .as_array()
            .unwrap()
            .iter()
            .map(|ruta| ruta.as_str().unwrap())
            .collect();
        assert_eq!(denegadas, rutas_denegadas(&rutas(), &entorno_linux()));
        assert!(denegadas.iter().all(|ruta| ruta.starts_with('/')));
        // Solo `sandbox`: en Linux no hay ni `env` ni `network`.
        assert_eq!(ajustes.as_object().unwrap().len(), 1);
        assert!(sandbox.get("network").is_none());
        assert!(ajustes.get("env").is_none());
    }

    #[test]
    fn en_linux_no_se_abre_ningun_socket_unix_ni_todos() {
        let bloque = claude_en_texto("claude", Some(clave().as_str()), &rutas(), &entorno_linux());
        for prohibido in ["allowUnixSockets", "allowAllUnixSockets", "agentes.sock"] {
            assert!(!bloque.contains(prohibido), "{prohibido} en {bloque}");
        }
    }

    #[test]
    fn los_ajustes_salen_con_sus_claves_en_el_orden_fijo() {
        let orden_en = |texto: &str, claves: &[&str]| {
            let mut desde = 0;
            for clave in claves {
                let buscada = format!("\"{clave}\"");
                let sitio = texto[desde..]
                    .find(&buscada)
                    .unwrap_or_else(|| panic!("falta {buscada} tras la posición {desde}"));
                desde += sitio + buscada.len();
            }
        };
        let linux = claude_en_texto("c", Some(clave().as_str()), &rutas(), &entorno_linux());
        orden_en(
            &linux,
            &[
                "sandbox",
                "enabled",
                "failIfUnavailable",
                "allowUnsandboxedCommands",
                "credentials",
                "files",
                "path",
                "mode",
                "filesystem",
                "denyRead",
            ],
        );
        let macos = claude_en_texto(
            "c",
            Some(clave().as_str()),
            &rutas_de_macos(),
            &EntornoConfig::vacio(Plataforma::MacOs),
        );
        orden_en(
            &macos,
            &[
                "sandbox",
                "enabled",
                "failIfUnavailable",
                "allowUnsandboxedCommands",
                "credentials",
                "filesystem",
                "denyRead",
                "network",
                "allowUnixSockets",
                "env",
                "MAGI_AGENTE_CLAVE",
            ],
        );
    }

    #[test]
    fn en_macos_la_puerta_va_en_allow_unix_sockets_y_la_clave_solo_en_env() {
        let entorno = EntornoConfig::vacio(Plataforma::MacOs);
        let bloque = claude_en_texto(
            "claude",
            Some(clave().as_str()),
            &rutas_de_macos(),
            &entorno,
        );
        let ajustes = ajustes_del_bloque(&bloque);
        assert_eq!(
            ajustes["sandbox"]["network"]["allowUnixSockets"],
            serde_json::json!([
                "/Users/usuario/Library/Caches/org.4d3.magi/magi-agentes/agentes.sock"
            ])
        );
        assert_eq!(ajustes["env"]["MAGI_AGENTE_CLAVE"], clave());
        assert!(!bloque.contains("allowAllUnixSockets"), "{bloque}");
        // La clave sale una vez en macOS (`env`), nunca en la orden, y ninguna
        // en Linux.
        assert_eq!(bloque.matches(&clave()).count(), 1);
        let orden = &bloque[..bloque.find("# 2) ").unwrap()];
        assert!(!orden.contains("MAGI_AGENTE_CLAVE"), "{orden}");
        assert!(
            orden.contains("--env MAGI_AGENTE_NOMBRE=claude \\\n"),
            "{orden}"
        );
        let linux = claude_en_texto("claude", Some(clave().as_str()), &rutas(), &entorno_linux());
        assert_eq!(linux.matches(&clave()).count(), 0);
        // Sin clave, macOS sale sin `env`.
        let sin = ajustes_del_bloque(&claude_en_texto(
            "claude",
            None,
            &rutas_de_macos(),
            &entorno,
        ));
        assert!(sin.get("env").is_none(), "{sin}");
        // Las carpetas de MAGI son las de `ProjectDirs`, sin repetirse.
        let denegadas = &ajustes["sandbox"]["filesystem"]["denyRead"];
        assert_eq!(denegadas.as_array().unwrap().len(), 2, "{denegadas}");
    }

    #[test]
    fn el_pie_manda_reiniciar_y_comprobar() {
        let bloque = claude_en_texto("c", Some(clave().as_str()), &rutas(), &entorno_linux());
        assert!(
            bloque.ends_with(
                "# 3) Reinicia Claude Code: /mcp debe enseñar «magi». Pide al agente que ejecute\n#    «magi agente comprobar» en su terminal y que te diga lo que sale.\n"
            ),
            "{bloque}"
        );
        assert!(bloque.contains("# 2) Fusiona esto con tu ~/.claude/settings.json:\n"));
    }

    #[test]
    fn un_entorno_hostil_no_rompe_el_json_de_los_ajustes() {
        let hostil = EntornoConfig {
            plataforma: Plataforma::Linux,
            bus_sesion: Some("unix:path=/tmp/a\"b\\c,guid=1".into()),
            agente_ssh: Some("/tmp/\"],\"allowUnsandboxedCommands\":true,\"x\":[\"".into()),
            carpetas_llavero: Vec::new(),
            sockets_usuario: Vec::new(),
        };
        let bloque = claude_en_texto("c", Some(clave().as_str()), &rutas(), &hostil);
        let ajustes = ajustes_del_bloque(&bloque);
        assert_eq!(ajustes["sandbox"]["allowUnsandboxedCommands"], false);
        let denegadas = ajustes["sandbox"]["filesystem"]["denyRead"]
            .as_array()
            .unwrap();
        assert!(denegadas.contains(&Value::String("/tmp/a\"b\\c".into())));
        assert_eq!(denegadas.len(), 6);
    }

    #[test]
    fn el_nombre_del_agente_entra_normalizado_y_no_puede_colar_nada() {
        // Un nombre raro sale como lo guardará el servidor: ni comillas, ni
        // espacios, ni barras.
        let raro = "\"; rm -rf /";
        let bloque = claude_en_texto(raro, None, &rutas(), &entorno_linux());
        assert!(
            bloque.contains("--env MAGI_AGENTE_NOMBRE=rm-rf "),
            "{bloque}"
        );
        assert!(!bloque.contains("rm -rf"), "{bloque}");
        let generico = bloque_generico_con(raro, &rutas(), &entorno_linux());
        let valor: Value = serde_json::from_str(&generico).unwrap();
        assert_eq!(
            valor["mcpServers"]["magi"]["env"]["MAGI_AGENTE_NOMBRE"],
            "rm-rf"
        );
        // «Claude Code» queda `claude-code`, y lo que no deja nada, `agente`.
        let claude = claude_en_texto("Claude Code", None, &rutas(), &entorno_linux());
        assert!(
            claude.contains("MAGI_AGENTE_NOMBRE=claude-code "),
            "{claude}"
        );
        let vacio = bloque_generico_con("···", &rutas(), &entorno_linux());
        assert!(
            vacio.contains("\"MAGI_AGENTE_NOMBRE\": \"agente\""),
            "{vacio}"
        );
    }

    // ------------------------------------------------------------ el genérico

    #[test]
    fn el_bloque_generico_es_solo_json_con_el_servidor_magi() {
        let bloque = bloque_generico_con("agente", &rutas(), &entorno_linux());
        assert!(bloque.starts_with("{\n"), "{bloque}");
        assert!(bloque.ends_with("}\n"), "{bloque}");
        assert!(!bloque.contains('#'), "ni comentarios: {bloque}");
        let valor: Value = serde_json::from_str(&bloque).unwrap();
        assert_eq!(valor.as_object().unwrap().len(), 1);
        let magi = &valor["mcpServers"]["magi"];
        assert_eq!(magi["command"], "magi");
        assert_eq!(magi["args"], serde_json::json!(["mcp"]));
        assert_eq!(magi["env"]["MAGI_AGENTE_NOMBRE"], "agente");
        assert_eq!(magi["env"]["XDG_RUNTIME_DIR"], "/run/user/1000");
        assert_eq!(magi["env"].as_object().unwrap().len(), 2);
        // Sin clave: `magi mcp` la lee de `agentes.clave`.
        assert!(!bloque.contains("magi_ag_"), "{bloque}");
        assert!(!bloque.contains("MAGI_AGENTE_CLAVE"), "{bloque}");
        // El orden del informe: command, args y env.
        let (c, a, e) = (
            bloque.find("\"command\"").unwrap(),
            bloque.find("\"args\"").unwrap(),
            bloque.find("\"env\"").unwrap(),
        );
        assert!(c < a && a < e, "{bloque}");
        assert!(bloque.find("MAGI_AGENTE_NOMBRE") < bloque.find("XDG_RUNTIME_DIR"));
    }

    #[test]
    fn las_tres_lineas_de_consejo_dicen_lo_del_informe() {
        let consejo = CONSEJO_GENERICO.join("\n");
        assert!(consejo.contains("~/.ssh"));
        assert!(consejo.contains("carpetas de MAGI"));
        assert!(consejo.contains("servidor.sock"));
        assert!(consejo.contains("magi agente comprobar"));
        assert_eq!(CONSEJO_GENERICO.len(), 3);
    }

    #[test]
    fn las_funciones_del_proceso_dan_los_bloques_sin_leer_la_clave_en_linux() {
        // Las de la vista Agentes (`c`) y `magi agentes config`: en Linux no
        // leen `agentes.clave` (aquí no existe) y no fallan.
        let rutas = Rutas {
            datos: "/no/existe/magi".into(),
            ..rutas()
        };
        if Plataforma::actual() == Plataforma::Linux {
            let claude = bloque_claude("claude", &rutas).expect("en Linux no lee la clave");
            assert!(claude.contains("claude mcp add --env MAGI_AGENTE_NOMBRE=claude"));
            assert!(claude.contains(" \\\n  --scope user --transport stdio magi -- magi mcp\n"));
            assert!(!claude.contains("MAGI_AGENTE_CLAVE"));
            let igual = bloque(ClienteBloque::Claude, "claude", &rutas).unwrap();
            assert_eq!(*igual, *claude);
        }
        let generico = bloque_generico("agente", &rutas);
        let valor: Value = serde_json::from_str(&generico).unwrap();
        assert_eq!(
            valor["mcpServers"]["magi"]["env"]["MAGI_AGENTE_NOMBRE"],
            "agente"
        );
        assert_eq!(
            *bloque(ClienteBloque::Generico, "agente", &rutas).unwrap(),
            generico
        );
    }

    #[test]
    fn solo_el_bloque_de_claude_en_macos_lleva_la_clave_y_la_lee_del_fichero() {
        assert!(lleva_clave(ClienteBloque::Claude, Plataforma::MacOs));
        assert!(!lleva_clave(ClienteBloque::Claude, Plataforma::Linux));
        assert!(!lleva_clave(ClienteBloque::Generico, Plataforma::MacOs));
        assert!(!lleva_clave(ClienteBloque::Generico, Plataforma::Linux));
        assert_eq!(ClienteBloque::Claude.nombre_por_defecto(), "claude");
        assert_eq!(ClienteBloque::Generico.nombre_por_defecto(), "agente");

        let leidas = std::cell::Cell::new(0);
        let lector = |ruta: &Path| {
            leidas.set(leidas.get() + 1);
            assert_eq!(
                ruta,
                Path::new("/Users/usuario/Library/Application Support/org.4d3.magi/agentes.clave")
            );
            Ok(Secreto::nuevo(clave()))
        };
        let macos = EntornoConfig::vacio(Plataforma::MacOs);
        let bloque_mac = bloque_con(
            ClienteBloque::Claude,
            "claude",
            &rutas_de_macos(),
            &macos,
            &lector,
        )
        .unwrap();
        assert_eq!(leidas.get(), 1);
        assert_eq!(
            ajustes_del_bloque(&bloque_mac)["env"]["MAGI_AGENTE_CLAVE"],
            clave()
        );
        // El genérico de macOS y los de Linux no la leen.
        let _ = bloque_con(
            ClienteBloque::Generico,
            "agente",
            &rutas_de_macos(),
            &macos,
            &lector,
        )
        .unwrap();
        let _ = bloque_con(
            ClienteBloque::Claude,
            "claude",
            &rutas(),
            &entorno_linux(),
            &lector,
        )
        .unwrap();
        let _ = bloque_con(
            ClienteBloque::Generico,
            "agente",
            &rutas(),
            &entorno_linux(),
            &lector,
        )
        .unwrap();
        assert_eq!(leidas.get(), 1);
        // Un fichero que no se puede usar da su motivo, sin bloque.
        let mal = |_: &Path| Err(MotivoSinClave::PermisosAbiertos);
        assert_eq!(
            bloque_con(
                ClienteBloque::Claude,
                "claude",
                &rutas_de_macos(),
                &macos,
                &mal
            )
            .unwrap_err(),
            MotivoSinClave::PermisosAbiertos
        );
    }
}
