//! Pruebas de `magi agentes config claude|generica [--nombre N] [--rehacer]
//! [--si]` y de los bloques de configuración (Fase 18, informe §4.1, §5.5,
//! §7.10 y §7.11, D473 y R210; Fase 18b, §4.1, §5.5, §7.9 y §7.10, D513, D514 y
//! D524): lo puro con sus instantáneas, el binario real contra un entorno
//! aislado, el flujo de la pregunta con la consola abstraída y con un terminal
//! de verdad (`script` de util-linux), y el servidor de sesiones en proceso
//! para comprobar que, al rehacer la clave, la anterior deja de valer.
//!
//! Desde la 18b hay una sola clave por equipo, en `agentes.clave`: el bloque de
//! Linux y el genérico no la llevan (sí el nombre del agente), y `config` la
//! crea si no hay y no la rehace salvo con `--rehacer`.
//!
//! Sin red externa, sin el llavero del sistema y sin tocar el HOME ni el
//! servidor reales: todo en un directorio temporal con `HOME`, `XDG_*` y un
//! directorio de ejecución propios. Los datos son de ejemplo (`web-01`,
//! `192.0.2.x`, el usuario `usuario`) y las claves se construyen por
//! concatenación o se generan en cada prueba.
//!
//! Instantáneas (`tests/snapshots/agentes_config__*.snap`): si Claude Code
//! cambia sus ajustes (R210), el cambio va en `config_claude.rs` y aquí se
//! regeneran con `INSTA_UPDATE=always cargo test --test agentes_config` y se
//! revisan con `git diff tests/snapshots`.

use std::collections::VecDeque;
use std::io::{Read as _, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Output, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::io::AsyncWriteExt as _;
use tokio::net::UnixStream;
use tokio_stream::StreamExt as _;
use tokio_util::codec::FramedRead;
use zeroize::Zeroizing;

use magi::agentes::clave;
use magi::agentes::claves;
use magi::agentes::cli_gestion::{config_con, ArgumentosConfig, ParaConfig};
use magi::agentes::config_claude::{self, EntornoConfig, Plataforma, CONSEJO_GENERICO};
use magi::agentes::protocolo::{
    ClientePuerta, CodigoError, MensajePuertaCliente, MensajePuertaServidor, VERSION_PUERTA,
};
use magi::almacen::agentes::{DestinoModo, ModoAgente};
use magi::config::{Config, Rutas};
use magi::llavero_cli::{Consola, ErrorEntrada};
use magi::protocolo::Secreto;
use magi::servidor::puerta;

// ------------------------------------------------------------------- apoyo

/// Un entorno de MAGI aislado en un directorio temporal, con las rutas que
/// resuelve el binario a partir de las variables `XDG_*`.
struct Aislado {
    _temporal: tempfile::TempDir,
    raiz: PathBuf,
    rutas: Rutas,
}

impl Aislado {
    fn nuevo() -> Self {
        // Un prefijo corto: el socket de la puerta no puede pasar de ~108
        // bytes.
        let temporal = tempfile::Builder::new()
            .prefix("mac")
            .tempdir()
            .expect("directorio temporal");
        let raiz = temporal.path().to_path_buf();
        for sub in ["datos", "config", "estado", "hogar", "runtime"] {
            std::fs::create_dir_all(raiz.join(sub)).unwrap();
        }
        // El runtime del servidor debe ser privado, como en un sistema real.
        std::fs::set_permissions(raiz.join("runtime"), std::fs::Permissions::from_mode(0o700))
            .unwrap();
        let rutas = Rutas {
            datos: raiz.join("datos").join("magi"),
            config: raiz.join("config").join("magi"),
            estado: raiz.join("estado").join("magi"),
            hogar: raiz.join("hogar"),
            runtime: raiz.join("runtime").join("magi"),
        };
        Self {
            _temporal: temporal,
            raiz,
            rutas,
        }
    }

    /// Las variables de entorno de este equipo y nada más.
    fn entorno(&self) -> Vec<(&'static str, String)> {
        let ruta = |sub: &str| self.raiz.join(sub).display().to_string();
        vec![
            ("HOME", ruta("hogar")),
            ("XDG_DATA_HOME", ruta("datos")),
            ("XDG_CONFIG_HOME", ruta("config")),
            ("XDG_STATE_HOME", ruta("estado")),
            ("XDG_RUNTIME_DIR", ruta("runtime")),
        ]
    }

    /// `magi <argumentos>` con este entorno y nada más (más lo que se añada).
    fn comando(&self, argumentos: &[&str], extra: &[(&str, &str)]) -> Command {
        let mut comando = Command::new(env!("CARGO_BIN_EXE_magi"));
        comando
            .args(argumentos)
            .env_clear()
            .envs(self.entorno())
            .stdin(Stdio::null());
        for (clave, valor) in extra {
            comando.env(clave, valor);
        }
        comando
    }

    fn ejecutar(&self, argumentos: &[&str]) -> Output {
        self.comando(argumentos, &[])
            .output()
            .expect("ejecutando el binario magi")
    }

    fn ejecutar_con(&self, argumentos: &[&str], extra: &[(&str, &str)]) -> Output {
        self.comando(argumentos, extra)
            .output()
            .expect("ejecutando el binario magi")
    }

    /// Lo mismo desde un runtime de tokio, sin bloquear el servidor en proceso.
    async fn ejecutar_async(&self, argumentos: &[&str]) -> Output {
        let mut comando = tokio::process::Command::new(env!("CARGO_BIN_EXE_magi"));
        comando
            .args(argumentos)
            .env_clear()
            .envs(self.entorno())
            .stdin(Stdio::null())
            .kill_on_drop(true);
        comando.output().await.expect("ejecutando el binario magi")
    }

    fn con_almacen<R>(&self, trabajo: impl FnOnce(&magi::almacen::Almacen) -> R) -> R {
        let almacen = magi::almacen::abrir(&self.rutas.base_datos()).expect("abriendo la base");
        let resultado = trabajo(&almacen);
        almacen.cerrar().expect("cerrando la base");
        resultado
    }

    /// Un host `ssh` del inventario (con direcciones de documentación).
    fn host(&self, nombre: &str) -> i64 {
        self.con_almacen(|almacen| {
            magi::almacen::hosts::crear(
                almacen.conexion(),
                &magi::modelo::DatosHost {
                    nombre: nombre.to_string(),
                    direccion: "192.0.2.10".to_string(),
                    puerto: 22,
                    usuario: Some("usuario".to_string()),
                    ..magi::modelo::DatosHost::default()
                },
                magi::modelo::Origen::Manual,
            )
            .expect("creando el host")
        })
    }

    /// *mirar* sobre un host, ocho horas.
    fn mirar(&self, host_id: i64) -> i64 {
        self.con_almacen(|almacen| {
            almacen
                .dar_modo_agentes(ModoAgente::Mirar, &[DestinoModo::Host(host_id)], 8 * 60)
                .expect("dando el modo")
        })
    }

    /// La huella y el prefijo que guarda la base, si hay clave.
    fn guardado(&self) -> Option<(String, String)> {
        if !self.rutas.base_datos().exists() {
            return None;
        }
        self.con_almacen(|almacen| {
            almacen
                .clave_agentes()
                .unwrap()
                .map(|clave| (clave.clave_hash, clave.clave_prefijo))
        })
    }

    /// La clave de `agentes.clave`, si se puede leer.
    fn fichero(&self) -> Option<String> {
        clave::leer(&clave::ruta(&self.rutas))
            .ok()
            .map(|secreto| secreto.como_str().to_string())
    }

    /// La clave que hay ahora, comprobando que el fichero y la base dicen lo
    /// mismo (600 y la huella de la base).
    fn clave_coherente(&self) -> String {
        let fichero = self.fichero().expect("agentes.clave se puede leer");
        let (hash, prefijo) = self.guardado().expect("la base tiene clave");
        assert_eq!(hash, claves::hash_de(&fichero), "el fichero y la base");
        assert_eq!(prefijo, fichero[..claves::LONGITUD_PREFIJO]);
        let modo = std::fs::metadata(clave::ruta(&self.rutas))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(modo & 0o777, 0o600, "agentes.clave, 600");
        fichero
    }

    /// Todo lo que cambiaría una orden que no debe tocar nada: la clave (su
    /// fila y su fichero), los modos y el recuento de REGISTRO.
    fn foto(&self) -> String {
        let fichero = std::fs::read_to_string(clave::ruta(&self.rutas)).ok();
        if !self.rutas.base_datos().exists() {
            return format!("sin base · {fichero:?}");
        }
        self.con_almacen(|almacen| {
            let conexion = almacen.conexion();
            let filas = |sql: &str| -> Vec<String> {
                conexion
                    .prepare(sql)
                    .unwrap()
                    .query_map([], |fila| fila.get::<_, String>(0))
                    .unwrap()
                    .collect::<rusqlite::Result<_>>()
                    .unwrap()
            };
            let clave = filas(
                "SELECT clave_hash || '|' || clave_prefijo || '|' || creada_en || '|' || \
                 cambiada_en FROM CLAVE_AGENTES",
            );
            let modos = filas(
                "SELECT id || '|' || modo || '|' || caduca_en || '|' || ifnull(quitado_en, '') \
                 FROM MODOS_AGENTES ORDER BY id",
            );
            let filas_de_registro: i64 = conexion
                .query_row("SELECT count(*) FROM REGISTRO", [], |fila| fila.get(0))
                .unwrap();
            format!("{clave:#?}\n{modos:#?}\nREGISTRO: {filas_de_registro}\n{fichero:?}")
        })
    }

    /// Las filas de REGISTRO de un tipo: detalle y resultado, en orden.
    fn registro(&self, tipo: &str) -> Vec<(String, String)> {
        self.con_almacen(|almacen| {
            let mut sentencia = almacen
                .conexion()
                .prepare("SELECT detalle, resultado FROM REGISTRO WHERE tipo = ?1 ORDER BY id")
                .unwrap();
            sentencia
                .query_map([tipo], |fila| Ok((fila.get(0)?, fila.get(1)?)))
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap()
        })
    }

    /// Todo el registro, de todos los tipos, como un solo texto.
    fn registro_entero(&self) -> String {
        self.con_almacen(|almacen| {
            let mut sentencia = almacen
                .conexion()
                .prepare(
                    "SELECT tipo || ' ' || detalle || ' ' || resultado FROM REGISTRO ORDER BY id",
                )
                .unwrap();
            sentencia
                .query_map([], |fila| fila.get::<_, String>(0))
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap()
                .join("\n")
        })
    }

    /// Todo lo que haya en el directorio de logs, como un solo texto.
    fn logs(&self) -> String {
        let mut todo = String::new();
        if let Ok(entradas) = std::fs::read_dir(self.rutas.dir_logs()) {
            for entrada in entradas.flatten() {
                if let Ok(texto) = std::fs::read_to_string(entrada.path()) {
                    todo.push_str(&texto);
                }
            }
        }
        todo
    }

    /// Los bytes de la base de datos y de sus ficheros laterales, para ver que
    /// ninguna clave está escrita en ellos.
    fn bytes_de_la_base(&self) -> Vec<u8> {
        let base = self.rutas.base_datos();
        let mut todo = Vec::new();
        for sufijo in ["", "-wal", "-shm"] {
            let mut ruta = base.clone().into_os_string();
            ruta.push(sufijo);
            if let Ok(bytes) = std::fs::read(PathBuf::from(ruta)) {
                todo.extend_from_slice(&bytes);
            }
        }
        todo
    }

    /// `magi agentes config claude` en este entorno: crea la clave si no hay.
    /// Devuelve la clave.
    fn configurar(&self) -> String {
        let salida = self.ejecutar(&["agentes", "config", "claude"]);
        assert_eq!(salida.status.code(), Some(0), "{salida:?}");
        self.clave_coherente()
    }
}

fn texto(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).to_string()
}

/// Un texto con todos los blancos (saltos de línea del ajuste de clap
/// incluidos) como un solo espacio: para buscar frases enteras en la ayuda.
fn plano(texto: &str) -> String {
    texto.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Las claves de agente completas (`magi_ag_` y 43 caracteres) que hay en un
/// texto. Un prefijo suelto («magi_ag_AbCd…») no cuenta.
fn claves_en(texto: &str) -> Vec<String> {
    texto
        .match_indices(claves::PREFIJO_CLAVE)
        .map(|(indice, _)| {
            texto[indice..]
                .chars()
                .take(claves::PREFIJO_CLAVE.len() + claves::LONGITUD_CUERPO)
                .collect::<String>()
        })
        .filter(|candidata| claves::tiene_formato(candidata))
        .collect()
}

/// Ninguna clave de agente, entera, en estos textos.
fn sin_claves(donde: &str, textos: &[&str]) {
    for texto in textos {
        assert!(
            claves_en(texto).is_empty(),
            "salió una clave de agente por {donde}: {texto}"
        );
    }
}

/// Ni la clave (entera) ni su huella en estos textos.
fn sin_la_clave(donde: &str, clave: &str, textos: &[&str]) {
    let hash = claves::hash_de(clave);
    for texto in textos {
        assert!(
            !texto.contains(clave),
            "la clave salió por {donde}: {texto}"
        );
        assert!(
            !texto.contains(&hash),
            "la huella de la clave salió por {donde}: {texto}"
        );
    }
}

/// Los ajustes de un bloque de Claude Code, ya como JSON: entre el paso 2 y el
/// paso 3.
fn ajustes_de(bloque: &str) -> Value {
    let desde = bloque.find("settings.json:\n").expect("paso 2") + "settings.json:\n".len();
    // Hasta la siguiente línea de comentario: la del filtro seccomp en Linux, o
    // el paso 3.
    let hasta = desde + bloque[desde..].find("\n#").expect("lo que sigue al paso 2");
    serde_json::from_str(&bloque[desde..hasta])
        .unwrap_or_else(|error| panic!("los ajustes no son JSON ({error}):\n{bloque}"))
}

/// Espera a que un hijo termine, con plazo: una orden que se queda esperando
/// (una confirmación) hace fallar la prueba en vez de colgarla.
fn esperar_hijo(mut hijo: Child, plazo: Duration) -> Output {
    let fin = Instant::now() + plazo;
    loop {
        if hijo.try_wait().expect("esperando al hijo").is_some() {
            return hijo.wait_with_output().expect("recogiendo la salida");
        }
        if Instant::now() > fin {
            let _ = hijo.kill();
            panic!("la orden no terminó en {plazo:?}: se quedó esperando algo");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

// ------------------------------------------------- lo puro, con sus instantáneas

/// `config_claude::bloque_claude_con` como texto: en las pruebas, que la clave
/// de ejemplo quede en memoria no importa.
fn bloque_claude(
    nombre: &str,
    clave: Option<&str>,
    rutas: &Rutas,
    entorno: &EntornoConfig,
) -> String {
    config_claude::bloque_claude_con(nombre, clave, rutas, entorno).to_string()
}

/// Una clave de ejemplo, por concatenación: no es una clave de nadie.
fn clave_de_ejemplo() -> String {
    ["magi_ag_", "EjemploDeClaveDePruebas0123456789abcdefghij"].concat()
}

fn rutas_de_linux() -> Rutas {
    Rutas {
        datos: "/home/usuario/.local/share/magi".into(),
        config: "/home/usuario/.config/magi".into(),
        estado: "/home/usuario/.local/state/magi".into(),
        hogar: "/home/usuario".into(),
        runtime: "/run/user/1000/magi".into(),
    }
}

fn entorno_de_linux() -> EntornoConfig {
    EntornoConfig {
        plataforma: Plataforma::Linux,
        bus_sesion: Some(
            "unix:path=/run/user/1000/bus,guid=0123456789abcdef0123456789abcdef".into(),
        ),
        agente_ssh: Some("/run/user/1000/ssh-agent.socket".into()),
        carpetas_llavero: vec!["/run/user/1000/keyring".into()],
        sockets_usuario: Vec::new(),
    }
}

/// Las rutas que da `ProjectDirs` en macOS: datos, configuración y estado son
/// la misma carpeta (no hay carpeta de estado), y el directorio de ejecución
/// sale de la caché.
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

fn entorno_de_macos() -> EntornoConfig {
    EntornoConfig {
        plataforma: Plataforma::MacOs,
        // Un agente SSH de launchd, que sí hay en macOS.
        agente_ssh: Some("/private/tmp/com.apple.launchd.AbCdEf/Listeners".into()),
        ..EntornoConfig::vacio(Plataforma::MacOs)
    }
}

#[test]
fn instantanea_del_bloque_de_claude_en_linux() {
    let bloque = bloque_claude(
        "claude",
        Some(&clave_de_ejemplo()),
        &rutas_de_linux(),
        &entorno_de_linux(),
    );
    insta::assert_snapshot!("claude_linux", bloque);
}

#[test]
fn instantanea_del_bloque_de_claude_en_macos() {
    let bloque = bloque_claude(
        "claude",
        Some(&clave_de_ejemplo()),
        &rutas_de_macos(),
        &entorno_de_macos(),
    );
    insta::assert_snapshot!("claude_macos", bloque);
}

/// Las de Linux con una carpeta de datos propia (`XDG_DATA_HOME` que no es la
/// de por defecto), donde `magi mcp` busca `agentes.clave`.
fn rutas_de_linux_con_datos_propios() -> Rutas {
    Rutas {
        datos: "/home/usuario/datos/magi".into(),
        ..rutas_de_linux()
    }
}

/// Regresión (revisión del Sprint 1 de la 18b): con un `XDG_DATA_HOME` propio,
/// un anfitrión MCP que no pasa el entorno arrancaba `magi mcp` sin él y no
/// encontraba `agentes.clave`. La orden y el bloque genérico la pasan, antes
/// del directorio de ejecución.
#[test]
fn instantanea_del_bloque_de_claude_con_una_carpeta_de_datos_propia() {
    let bloque = bloque_claude(
        "claude",
        None,
        &rutas_de_linux_con_datos_propios(),
        &entorno_de_linux(),
    );
    insta::assert_snapshot!("claude_linux_datos_propios", bloque);
}

#[test]
fn instantanea_del_bloque_generico_con_una_carpeta_de_datos_propia() {
    let bloque = config_claude::bloque_generico_con(
        "agente",
        &rutas_de_linux_con_datos_propios(),
        &entorno_de_linux(),
    );
    insta::assert_snapshot!("generica_datos_propios", bloque);
}

#[test]
fn la_carpeta_de_datos_solo_se_pasa_en_linux_y_si_no_es_la_de_por_defecto() {
    let generico = |rutas: &Rutas, entorno: &EntornoConfig| -> Value {
        let bloque = config_claude::bloque_generico_con("agente", rutas, entorno);
        serde_json::from_str::<Value>(&bloque).unwrap()["mcpServers"]["magi"]["env"].clone()
    };
    let propia = rutas_de_linux_con_datos_propios();
    assert_eq!(
        generico(&propia, &entorno_de_linux())["XDG_DATA_HOME"],
        "/home/usuario/datos"
    );
    // La de por defecto no hace falta pasarla.
    assert!(generico(&rutas_de_linux(), &entorno_de_linux())
        .get("XDG_DATA_HOME")
        .is_none());
    let orden = bloque_claude("claude", None, &rutas_de_linux(), &entorno_de_linux());
    assert!(!orden.contains("XDG_DATA_HOME"), "{orden}");
    // macOS no la lee.
    let macos = bloque_claude(
        "claude",
        Some(&clave_de_ejemplo()),
        &rutas_de_macos(),
        &entorno_de_macos(),
    );
    assert!(!macos.contains("XDG_DATA_HOME"), "{macos}");
    assert!(generico(&rutas_de_macos(), &entorno_de_macos())
        .get("XDG_DATA_HOME")
        .is_none());
}

/// Las palabras de la orden `claude mcp add …` de un bloque, como las parte el
/// shell: las líneas que acaban en `\` siguen en la siguiente, las comillas
/// simples agrupan y una `\` fuera de ellas escapa la letra que la sigue.
fn palabras_de_la_orden(bloque: &str) -> Vec<String> {
    let orden = &bloque[bloque.find("claude mcp add").expect("la orden")..];
    let mut palabras = Vec::new();
    let mut palabra: Option<String> = None;
    let mut en_comillas = false;
    let mut letras = orden.chars();
    while let Some(letra) = letras.next() {
        match letra {
            '\'' => {
                en_comillas = !en_comillas;
                palabra.get_or_insert_with(String::new);
            }
            _ if en_comillas => palabra.get_or_insert_with(String::new).push(letra),
            '\\' => match letras.next() {
                // `\` y salto de línea: la orden sigue en la línea siguiente.
                Some('\n') | None => {}
                Some(otra) => palabra.get_or_insert_with(String::new).push(otra),
            },
            ' ' | '\t' => palabras.extend(palabra.take()),
            // Un salto de línea sin `\` acaba la orden.
            '\n' => break,
            _ => palabra.get_or_insert_with(String::new).push(letra),
        }
    }
    palabras.extend(palabra);
    palabras
}

/// Lo que pide el cierre (D506) y la 18b (§7.10): dadas las instantáneas del
/// bloque de Linux y del de macOS, entre el último `--env` y `magi` hay otra
/// opción (`--env` admite varios pares, y con el nombre justo detrás `claude
/// mcp add` lo leía como otro par y rechazaba la orden), la orden no lleva la
/// clave y lleva el nombre del agente, y la instantánea de Linux no contiene
/// `magi_ag_`. Se leen los ficheros de las instantáneas, que son lo que se
/// revisa a mano.
#[test]
fn en_las_instantaneas_entre_el_ultimo_env_y_magi_hay_otra_opcion_y_linux_no_lleva_la_clave() {
    let carpeta = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/snapshots");
    for (fichero, variables) in [
        ("agentes_config__claude_linux.snap", 2),
        ("agentes_config__claude_macos.snap", 1),
        ("agentes_config__claude_linux_datos_propios.snap", 3),
    ] {
        let texto = std::fs::read_to_string(carpeta.join(fichero)).expect(fichero);
        let palabras = palabras_de_la_orden(&texto);
        assert_eq!(palabras[..3], ["claude", "mcp", "add"], "{fichero}");
        let envs: Vec<usize> = palabras
            .iter()
            .enumerate()
            .filter(|(_, palabra)| *palabra == "--env")
            .map(|(sitio, _)| sitio)
            .collect();
        assert_eq!(envs.len(), variables, "{fichero}: {palabras:?}");
        let ultimo_env = *envs.last().unwrap();
        let nombre = palabras
            .iter()
            .position(|palabra| palabra == "magi")
            .unwrap_or_else(|| panic!("{fichero}: sin el nombre en {palabras:?}"));
        // Tras el último `--env` va su valor y, antes del nombre, otra opción.
        assert!(ultimo_env + 2 < nombre, "{fichero}: {palabras:?}");
        let entre = &palabras[ultimo_env + 2..nombre];
        assert!(
            entre.iter().any(|palabra| palabra.starts_with("--")),
            "{fichero}: nada entre el último --env y magi: {palabras:?}"
        );
        assert_eq!(
            entre,
            ["--scope", "user", "--transport", "stdio"],
            "{fichero}"
        );
        assert_eq!(
            palabras[nombre..],
            ["magi", "--", "magi", "mcp"],
            "{fichero}"
        );
        // Todos los `--env` van antes de `--scope` y de `--transport`, y cada
        // uno con su par; el primero, el nombre del agente; ninguno, la clave.
        for sitio in &envs {
            assert!(palabras[sitio + 1].contains('='), "{fichero}: {palabras:?}");
            assert!(
                !palabras[sitio + 1].starts_with("MAGI_AGENTE_CLAVE"),
                "{fichero}: {palabras:?}"
            );
        }
        assert_eq!(palabras[3], "--env", "{fichero}: {palabras:?}");
        assert_eq!(palabras[4], "MAGI_AGENTE_NOMBRE=claude", "{fichero}");
    }
    // El AC de la 18b: el bloque de Linux no contiene ninguna clave.
    let linux = std::fs::read_to_string(carpeta.join("agentes_config__claude_linux.snap")).unwrap();
    assert!(!linux.contains("magi_ag_"), "{linux}");
    assert!(!linux.contains("MAGI_AGENTE_CLAVE"), "{linux}");
    // El de macOS, solo en el `env` del sandbox.
    let macos = std::fs::read_to_string(carpeta.join("agentes_config__claude_macos.snap")).unwrap();
    assert_eq!(macos.matches("magi_ag_").count(), 1, "{macos}");
    let ajustes = ajustes_de(&macos[macos.find("# 1) ").unwrap()..]);
    assert_eq!(ajustes["env"]["MAGI_AGENTE_CLAVE"], clave_de_ejemplo());
}

#[test]
fn solo_el_bloque_de_linux_recomienda_el_filtro_seccomp() {
    let linux = bloque_claude("claude", None, &rutas_de_linux(), &entorno_de_linux());
    let macos = bloque_claude(
        "claude",
        Some(&clave_de_ejemplo()),
        &rutas_de_macos(),
        &entorno_de_macos(),
    );
    let recomendacion = "# En Linux, el filtro seccomp del sandbox es opcional y es el que \
                         bloquea los sockets Unix:\n#   npm install -g \
                         @anthropic-ai/sandbox-runtime\n";
    assert_eq!(linux.matches(recomendacion).count(), 1, "{linux}");
    // Entre los ajustes y el paso 3, que es lo último.
    let sitio = linux.find(recomendacion).unwrap();
    assert!(linux.find("settings.json:").unwrap() < sitio, "{linux}");
    assert!(sitio < linux.find("# 3) ").unwrap(), "{linux}");
    assert!(!macos.contains("seccomp"), "{macos}");
    assert!(!macos.contains("sandbox-runtime"), "{macos}");
    // Los ajustes se siguen leyendo como JSON en los dos.
    assert_eq!(ajustes_de(&linux)["sandbox"]["enabled"], true);
    assert_eq!(ajustes_de(&macos)["sandbox"]["enabled"], true);
}

#[test]
fn instantanea_del_bloque_generico() {
    let bloque =
        config_claude::bloque_generico_con("agente", &rutas_de_linux(), &entorno_de_linux());
    assert!(!bloque.contains("magi_ag_"), "{bloque}");
    insta::assert_snapshot!("generica", bloque);
}

#[test]
fn el_bloque_de_linux_no_abre_sockets_ni_lleva_la_clave_y_el_de_macos_solo_la_puerta() {
    // Aunque se le dé la clave, el de Linux no la usa.
    let linux = bloque_claude(
        "claude",
        Some(&clave_de_ejemplo()),
        &rutas_de_linux(),
        &entorno_de_linux(),
    );
    for prohibido in [
        "allowUnixSockets",
        "allowAllUnixSockets",
        "agentes.sock",
        "magi_ag_",
    ] {
        assert!(!linux.contains(prohibido), "{prohibido}: {linux}");
    }
    assert!(ajustes_de(&linux).get("env").is_none(), "{linux}");

    let macos = bloque_claude(
        "claude",
        Some(&clave_de_ejemplo()),
        &rutas_de_macos(),
        &entorno_de_macos(),
    );
    let ajustes = ajustes_de(&macos);
    assert_eq!(
        ajustes["sandbox"]["network"],
        serde_json::json!({
            "allowUnixSockets": [
                "/Users/usuario/Library/Caches/org.4d3.magi/magi-agentes/agentes.sock"
            ]
        })
    );
    assert_eq!(
        ajustes["env"],
        serde_json::json!({ "MAGI_AGENTE_CLAVE": clave_de_ejemplo() })
    );
    assert!(!macos.contains("allowAllUnixSockets"));
    // El socket de siempre no está permitido en ningún caso.
    assert!(!macos.contains("servidor.sock"));
    // La clave, solo en `env`: una vez.
    assert_eq!(macos.matches(&clave_de_ejemplo()).count(), 1, "{macos}");
    // macOS no lee `XDG_RUNTIME_DIR`: no se le pasa.
    assert!(!macos.contains("XDG_RUNTIME_DIR"), "{macos}");
}

#[test]
fn los_ajustes_se_ven_con_cualquier_bus_agente_y_llavero() {
    let sin = |bus: Option<&str>, agente: Option<&str>, llavero: &[&str]| {
        let entorno = EntornoConfig {
            plataforma: Plataforma::Linux,
            bus_sesion: bus.map(String::from),
            agente_ssh: agente.map(String::from),
            carpetas_llavero: llavero.iter().map(PathBuf::from).collect(),
            sockets_usuario: Vec::new(),
        };
        let bloque = bloque_claude("claude", None, &rutas_de_linux(), &entorno);
        let ajustes = ajustes_de(&bloque);
        ajustes["sandbox"]["filesystem"]["denyRead"]
            .as_array()
            .unwrap()
            .iter()
            .map(|ruta| ruta.as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    let magi = [
        "/home/usuario/.local/share/magi",
        "/home/usuario/.config/magi",
        "/home/usuario/.local/state/magi",
        "/run/user/1000/magi",
    ];
    // Con bus abstracto, sin agente SSH y sin llavero: solo MAGI (la carpeta
    // de datos, con `agentes.clave` dentro).
    assert_eq!(
        sin(Some("unix:abstract=/tmp/dbus-AbCdEf,guid=0123"), None, &[]),
        magi
    );
    // Sin nada de nada.
    assert_eq!(sin(None, None, &[]), magi);
    // El bus por ruta, sin la parte del guid.
    let con_bus = sin(Some("unix:path=/run/user/1000/bus,guid=0123"), None, &[]);
    assert_eq!(con_bus[4..], ["/run/user/1000/bus"]);
    // Con el llavero: `keyring` y `gcr` solo si están.
    let con_keyring = sin(None, None, &["/run/user/1000/keyring"]);
    assert_eq!(con_keyring[4..], ["/run/user/1000/keyring"]);
    let con_los_dos = sin(
        None,
        None,
        &["/run/user/1000/gcr", "/run/user/1000/keyring"],
    );
    assert_eq!(
        con_los_dos[4..],
        ["/run/user/1000/keyring", "/run/user/1000/gcr"]
    );
    // Todo junto, en el orden fijo.
    let todo = sin(
        Some("unix:path=/run/user/1000/bus"),
        Some("/run/user/1000/ssh-agent.socket"),
        &["/run/user/1000/keyring"],
    );
    assert_eq!(
        todo[4..],
        [
            "/run/user/1000/bus",
            "/run/user/1000/keyring",
            "/run/user/1000/ssh-agent.socket"
        ]
    );
}

#[test]
fn el_orden_de_las_claves_de_los_ajustes_es_fijo() {
    let bloque = bloque_claude("claude", None, &rutas_de_linux(), &entorno_de_linux());
    let mut desde = 0;
    for clave in [
        "sandbox",
        "enabled",
        "failIfUnavailable",
        "allowUnsandboxedCommands",
        "credentials",
        "files",
        "filesystem",
        "denyRead",
    ] {
        let buscada = format!("\"{clave}\":");
        let sitio = bloque[desde..]
            .find(&buscada)
            .unwrap_or_else(|| panic!("falta {buscada} tras {desde} en {bloque}"));
        desde += sitio + buscada.len();
    }
    // El bloque genérico: command, args, env y, dentro, el nombre y el runtime.
    let generico =
        config_claude::bloque_generico_con("agente", &rutas_de_linux(), &entorno_de_linux());
    let mut desde = 0;
    for clave in [
        "mcpServers",
        "magi",
        "command",
        "args",
        "env",
        "MAGI_AGENTE_NOMBRE",
        "XDG_RUNTIME_DIR",
    ] {
        let buscada = format!("\"{clave}\":");
        let sitio = generico[desde..]
            .find(&buscada)
            .unwrap_or_else(|| panic!("falta {buscada} tras {desde} en {generico}"));
        desde += sitio + buscada.len();
    }
}

// ----------------------------------------------- el binario

#[test]
fn sin_clave_la_crea_y_escribe_el_bloque_de_claude_solo_por_la_salida_estandar() {
    let entorno = Aislado::nuevo();
    assert!(entorno.guardado().is_none());
    let salida = entorno.ejecutar(&["agentes", "config", "claude"]);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let (stdout, stderr) = (texto(&salida.stdout), texto(&salida.stderr));

    // El bloque de Claude Code: la orden con el nombre y sin la clave, los
    // ajustes y el pie.
    assert!(stdout.starts_with("# 1) "), "{stdout}");
    assert!(
        stdout.contains("#    La clave no va aquí: magi mcp la lee de la carpeta de MAGI."),
        "{stdout}"
    );
    assert!(
        stdout.contains("claude mcp add --env MAGI_AGENTE_NOMBRE=claude "),
        "{stdout}"
    );
    assert!(
        stdout.contains(" \\\n  --scope user --transport stdio magi -- magi mcp\n"),
        "{stdout}"
    );
    assert_eq!(
        stdout.contains("npm install -g @anthropic-ai/sandbox-runtime"),
        !cfg!(target_os = "macos"),
        "{stdout}"
    );
    assert!(stdout.contains("# 2) Fusiona esto con tu ~/.claude/settings.json:"));
    assert!(stdout.contains("# 3) Reinicia Claude Code"));
    let ajustes = ajustes_de(&stdout);
    assert_eq!(ajustes["sandbox"]["enabled"], true);
    assert_eq!(ajustes["sandbox"]["failIfUnavailable"], true);
    assert_eq!(ajustes["sandbox"]["allowUnsandboxedCommands"], false);

    // La clave: en `agentes.clave` (600) y su huella en la base; en el bloque,
    // solo en macOS.
    let nueva = entorno.clave_coherente();
    let en_el_bloque = claves_en(&stdout);
    if cfg!(target_os = "macos") {
        assert_eq!(en_el_bloque, std::slice::from_ref(&nueva));
    } else {
        assert!(en_el_bloque.is_empty(), "{stdout}");
    }

    // REGISTRO: una fila, con el prefijo.
    assert_eq!(
        entorno.registro("clave_agentes_creada"),
        [(
            format!("prefijo {}", &nueva[..claves::LONGITUD_PREFIJO]),
            "ok".to_string()
        )]
    );
    // Ni la clave ni su huella en la salida de errores, el registro, el log
    // ni la base de datos.
    sin_claves("la salida de errores", &[&stderr]);
    sin_la_clave(
        "stderr, registro o log",
        &nueva,
        &[&stderr, &entorno.registro_entero(), &entorno.logs()],
    );
    let bytes = entorno.bytes_de_la_base();
    assert!(
        !bytes.windows(nueva.len()).any(|v| v == nueva.as_bytes()),
        "la clave está escrita en la base de datos"
    );
    // La salida de errores dice lo que pasó, sin la clave.
    assert!(stderr.contains("Clave de agentes creada"), "{stderr}");
    assert!(
        stderr.contains(&nueva[..claves::LONGITUD_PREFIJO]),
        "{stderr}"
    );
    assert!(!stderr.contains("[s/N]"), "crear no pregunta: {stderr}");
}

#[test]
fn sin_rehacer_no_se_cambia_la_clave_y_el_nombre_se_normaliza() {
    let entorno = Aislado::nuevo();
    let clave = entorno.configurar();
    let antes = entorno.foto();
    let salida = entorno.ejecutar(&["agentes", "config", "claude", "--nombre", "Claude Code"]);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let stdout = texto(&salida.stdout);
    assert!(
        stdout.contains("--env MAGI_AGENTE_NOMBRE=claude-code "),
        "{stdout}"
    );
    // Ni la clave, ni su fichero, ni REGISTRO cambian (D524).
    assert_eq!(entorno.foto(), antes);
    assert_eq!(entorno.clave_coherente(), clave);
    assert!(entorno.registro("clave_agentes_cambiada").is_empty());
    assert_eq!(entorno.registro("clave_agentes_creada").len(), 1);
    assert!(
        !texto(&salida.stderr).contains("Clave de agentes"),
        "{salida:?}"
    );
}

#[test]
fn con_rehacer_y_si_la_clave_cambia_la_anterior_deja_de_valer_y_se_anota() {
    let entorno = Aislado::nuevo();
    let vieja = entorno.configurar();
    let salida = entorno.ejecutar(&["agentes", "config", "claude", "--rehacer", "--si"]);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let (stdout, stderr) = (texto(&salida.stdout), texto(&salida.stderr));
    let nueva = entorno.clave_coherente();
    assert_ne!(nueva, vieja);
    assert_eq!(
        entorno.registro("clave_agentes_cambiada"),
        [(
            format!("prefijo {}", &nueva[..claves::LONGITUD_PREFIJO]),
            "ok".to_string()
        )]
    );
    assert!(stderr.contains("Clave de agentes rehecha"), "{stderr}");
    assert!(stderr.contains("ya no vale"), "{stderr}");
    assert!(!stderr.contains("[s/N]"), "con --si no pregunta: {stderr}");
    for secreta in [&nueva, &vieja] {
        sin_la_clave(
            "stderr, registro o log",
            secreta,
            &[&stderr, &entorno.registro_entero(), &entorno.logs()],
        );
    }
    if !cfg!(target_os = "macos") {
        sin_claves("el bloque de Linux", &[&stdout]);
    }
}

/// Regresión (revisión de cierre, cliente[3]): el bloque que se genera desde un
/// shell sin `DBUS_SESSION_BUS_ADDRESS` (ssh, `su`, un servicio) niega el bus de
/// sesión por defecto si existe, y la salida de errores avisa de que puede estar
/// incompleto. Con la variable puesta no hay aviso. El bus es un socket de
/// verdad junto al directorio de ejecución del entorno aislado.
#[test]
fn sin_la_variable_del_bus_el_bloque_niega_el_bus_por_defecto_y_avisa_de_que_puede_estar_incompleto(
) {
    let entorno = Aislado::nuevo();
    let bus = entorno.raiz.join("runtime").join("bus");
    let _escucha = std::os::unix::net::UnixListener::bind(&bus).expect("bus de prueba");

    // Sin la variable.
    let salida = entorno.ejecutar(&["agentes", "config", "claude"]);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let (stdout, stderr) = (texto(&salida.stdout), texto(&salida.stderr));
    let ajustes = ajustes_de(&stdout);
    let denegadas: Vec<String> = ajustes["sandbox"]["filesystem"]["denyRead"]
        .as_array()
        .unwrap()
        .iter()
        .map(|ruta| ruta.as_str().unwrap().to_string())
        .collect();
    assert!(
        denegadas.contains(&bus.display().to_string()),
        "falta el bus por defecto {}: {denegadas:?}",
        bus.display()
    );
    assert!(
        stderr.contains("AVISO: DBUS_SESSION_BUS_ADDRESS"),
        "{stderr}"
    );
    assert!(stderr.contains("puede estar incompleto"), "{stderr}");
    assert!(stderr.contains(&bus.display().to_string()), "{stderr}");
    // El aviso va por la salida de errores: la estándar sigue siendo el bloque.
    assert!(!stdout.contains("AVISO"), "{stdout}");
    // Y lo que pasó con la clave sigue siendo lo último que se dice.
    assert!(
        stderr
            .lines()
            .last()
            .unwrap()
            .starts_with("Clave de agentes creada"),
        "{stderr}"
    );

    // Con la variable (a su bus de siempre): sin aviso y el mismo bus negado.
    let direccion = format!("unix:path={}", bus.display());
    let con = entorno.ejecutar_con(
        &["agentes", "config", "claude"],
        &[("DBUS_SESSION_BUS_ADDRESS", direccion.as_str())],
    );
    assert_eq!(con.status.code(), Some(0), "{con:?}");
    let stderr = texto(&con.stderr);
    assert!(!stderr.contains("AVISO"), "{stderr}");
    let ajustes = ajustes_de(&texto(&con.stdout));
    let veces = ajustes["sandbox"]["filesystem"]["denyRead"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|ruta| ruta.as_str() == Some(bus.to_str().unwrap()))
        .count();
    assert_eq!(veces, 1, "sin duplicados");

    // El bloque genérico no lleva lista de rutas: tampoco aviso.
    let generica = entorno.ejecutar(&["agentes", "config", "generica"]);
    assert!(!texto(&generica.stderr).contains("AVISO"));
}

#[test]
fn el_aviso_del_bloque_sale_con_config_con_y_un_entorno_sin_bus() {
    let entorno = Aislado::nuevo();
    let mut consola = ConsolaDePrueba::nueva(true, vec![]);
    let mut salida = Vec::new();
    let codigo = config_con(
        &entorno.rutas,
        &para(None, false, false, false),
        &EntornoConfig::vacio(Plataforma::Linux),
        &mut consola,
        &mut salida,
        claves::generar,
        &clave::leer,
    );
    assert_eq!(codigo, 0, "{:?}", consola.avisos);
    let avisos = consola.avisos.join("\n");
    assert!(avisos.contains("puede estar incompleto"), "{avisos}");
    assert!(
        avisos.contains("No hay bus por defecto que negar"),
        "{avisos}"
    );
    // En macOS no hay D-Bus: ningún aviso (y el bloque lleva la clave del
    // fichero).
    let mut consola = ConsolaDePrueba::nueva(true, vec![]);
    let mut salida = Vec::new();
    let codigo = config_con(
        &entorno.rutas,
        &para(None, false, false, false),
        &EntornoConfig::vacio(Plataforma::MacOs),
        &mut consola,
        &mut salida,
        claves::generar,
        &clave::leer,
    );
    assert_eq!(codigo, 0, "{:?}", consola.avisos);
    assert!(
        !consola.avisos.join("\n").contains("AVISO"),
        "{:?}",
        consola.avisos
    );
    let bloque = String::from_utf8(salida).unwrap();
    assert_eq!(claves_en(&bloque), [entorno.clave_coherente()]);
}

#[test]
fn el_bloque_generico_es_json_puro_sin_la_clave_y_los_consejos_van_por_la_salida_de_errores() {
    let entorno = Aislado::nuevo();
    let salida = entorno.ejecutar(&["agentes", "config", "generica"]);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let (stdout, stderr) = (texto(&salida.stdout), texto(&salida.stderr));

    // La salida estándar es JSON de principio a fin (se puede redirigir).
    let valor: Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|error| panic!("stdout no es JSON puro ({error}): {stdout}"));
    let magi = &valor["mcpServers"]["magi"];
    assert_eq!(magi["command"], "magi");
    assert_eq!(magi["args"], serde_json::json!(["mcp"]));
    assert_eq!(magi["env"]["MAGI_AGENTE_NOMBRE"], "agente");
    assert_eq!(
        magi["env"]["XDG_RUNTIME_DIR"],
        entorno.raiz.join("runtime").display().to_string()
    );
    // La carpeta de datos de las pruebas no es la de por defecto: va también.
    assert_eq!(
        magi["env"]["XDG_DATA_HOME"],
        entorno.raiz.join("datos").display().to_string()
    );
    assert_eq!(magi["env"].as_object().unwrap().len(), 3, "{stdout}");
    sin_claves("el bloque genérico", &[&stdout]);
    // Pero la clave existe: `magi mcp` la leerá del fichero.
    entorno.clave_coherente();
    assert!(
        !stdout.contains('#'),
        "ni comentarios ni consejos: {stdout}"
    );

    // Los tres consejos, por la salida de errores y nunca por la estándar.
    for linea in CONSEJO_GENERICO {
        assert!(stderr.contains(linea), "falta «{linea}» en {stderr}");
        assert!(!stdout.contains(linea));
    }
    assert!(stderr.contains("magi agente comprobar"), "{stderr}");
    sin_claves("la salida de errores", &[&stderr]);
    // Con otro nombre.
    let salida = entorno.ejecutar(&["agentes", "config", "generica", "--nombre", "Mi_Robot"]);
    let valor: Value = serde_json::from_slice(&salida.stdout).unwrap();
    assert_eq!(
        valor["mcpServers"]["magi"]["env"]["MAGI_AGENTE_NOMBRE"],
        "mi-robot"
    );
}

/// Regresión (revisión del Sprint 1 de la 18b): con un `XDG_DATA_HOME` propio,
/// `magi mcp` arrancado con solo el entorno que da el bloque (lo que hace un
/// anfitrión MCP que no pasa el suyo) encuentra `agentes.clave`. Sin la
/// variable del bloque, no la encontraba.
#[test]
fn con_una_carpeta_de_datos_propia_magi_mcp_encuentra_la_clave_con_el_entorno_del_bloque() {
    let entorno = Aislado::nuevo();
    let salida = entorno.ejecutar(&["agentes", "config", "generica"]);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let valor: Value = serde_json::from_slice(&salida.stdout).unwrap();
    let variables = valor["mcpServers"]["magi"]["env"]
        .as_object()
        .expect("el env del bloque")
        .clone();
    let mcp = |sin: Option<&str>| -> Output {
        let mut comando = Command::new(env!("CARGO_BIN_EXE_magi"));
        comando
            .arg("mcp")
            .env_clear()
            .env("HOME", entorno.raiz.join("hogar"))
            // Sin servidor que arrancar: sin peticiones, sale al cerrarse
            // la entrada estándar.
            .env("MAGI_AGENTE_SIN_ARRANQUE", "1")
            .stdin(Stdio::null());
        for (nombre, valor) in &variables {
            if Some(nombre.as_str()) != sin {
                comando.env(nombre, valor.as_str().unwrap());
            }
        }
        comando.output().expect("ejecutando magi mcp")
    };
    let con = mcp(None);
    assert_eq!(con.status.code(), Some(0), "{con:?}");
    assert!(!texto(&con.stderr).contains("sin_clave"), "{con:?}");
    assert!(con.stdout.is_empty(), "{con:?}");
    // Lo que pasaba sin la variable en el bloque.
    let sin = mcp(Some("XDG_DATA_HOME"));
    assert_eq!(sin.status.code(), Some(1), "{sin:?}");
    assert!(
        texto(&sin.stderr).contains("no existe agentes.clave"),
        "{sin:?}"
    );

    // La orden de Claude Code la lleva también, con su `--env` y antes de
    // `--scope`.
    let claude = entorno.ejecutar(&["agentes", "config", "claude"]);
    assert_eq!(claude.status.code(), Some(0), "{claude:?}");
    let palabras = palabras_de_la_orden(&texto(&claude.stdout));
    let datos = format!("XDG_DATA_HOME={}", entorno.raiz.join("datos").display());
    let sitio = palabras
        .iter()
        .position(|palabra| *palabra == datos)
        .unwrap_or_else(|| panic!("sin {datos}: {palabras:?}"));
    assert_eq!(palabras[sitio - 1], "--env", "{palabras:?}");
    let scope = palabras.iter().position(|palabra| palabra == "--scope");
    assert!(Some(sitio) < scope, "{palabras:?}");
}

/// Regresión (revisión del Sprint 0, D506): con `SSH_AUTH_SOCK` apuntando al
/// agente de gcr y el `ssh-agent.socket` de systemd escuchando, el bloque solo
/// negaba el de la variable, y `magi agente comprobar` (que mira siempre el de
/// systemd) daba ✕ con la configuración que generó MAGI. Ahora se niegan los
/// dos, el de la variable primero, y el de systemd solo una vez si coinciden.
#[cfg(target_os = "linux")]
#[test]
fn el_agente_ssh_de_systemd_se_niega_si_existe_aunque_ssh_auth_sock_apunte_a_otro() {
    let entorno = Aislado::nuevo();
    let raiz = entorno.raiz.display().to_string();
    let de_systemd = entorno.raiz.join("runtime").join("ssh-agent.socket");
    let _escucha = std::os::unix::net::UnixListener::bind(&de_systemd).unwrap();
    let de_gcr = format!("{raiz}/runtime/gcr/ssh");
    let denegadas = |agente: &str| -> Vec<String> {
        let salida = entorno.ejecutar_con(
            &["agentes", "config", "claude"],
            &[("SSH_AUTH_SOCK", agente)],
        );
        assert_eq!(salida.status.code(), Some(0), "{salida:?}");
        ajustes_de(&texto(&salida.stdout))["sandbox"]["filesystem"]["denyRead"]
            .as_array()
            .unwrap()
            .iter()
            .map(|ruta| ruta.as_str().unwrap().to_string())
            .collect()
    };
    let systemd = de_systemd.display().to_string();
    assert_eq!(denegadas(&de_gcr)[4..], [de_gcr.as_str(), systemd.as_str()]);
    // `SSH_AUTH_SOCK` justo en el de systemd: una sola vez.
    assert_eq!(denegadas(&systemd)[4..], [systemd.as_str()]);
}

#[test]
fn el_bloque_nombra_las_rutas_del_entorno_en_absoluto_y_sin_duplicados() {
    let entorno = Aislado::nuevo();
    let raiz = entorno.raiz.display().to_string();
    let bus = format!("{raiz}/runtime/bus");
    let agente_ssh = format!("{raiz}/runtime/ssh-agent.socket");
    std::fs::create_dir_all(entorno.raiz.join("runtime").join("keyring")).unwrap();
    let direccion_del_bus = format!("unix:path={bus},guid=0123456789abcdef");
    let salida = entorno.ejecutar_con(
        &["agentes", "config", "claude"],
        &[
            ("DBUS_SESSION_BUS_ADDRESS", &direccion_del_bus),
            ("SSH_AUTH_SOCK", &agente_ssh),
        ],
    );
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let stdout = texto(&salida.stdout);
    let ajustes = ajustes_de(&stdout);
    let denegadas: Vec<String> = ajustes["sandbox"]["filesystem"]["denyRead"]
        .as_array()
        .unwrap()
        .iter()
        .map(|ruta| ruta.as_str().unwrap().to_string())
        .collect();
    // Las de MAGI salen de `Rutas`, en absoluto (la de datos, con
    // `agentes.clave` dentro); luego el bus (sin el guid), `keyring` (que
    // existe; `gcr` no) y el agente SSH.
    assert_eq!(
        denegadas,
        [
            format!("{raiz}/datos/magi"),
            format!("{raiz}/config/magi"),
            format!("{raiz}/estado/magi"),
            format!("{raiz}/runtime/magi"),
            bus.clone(),
            format!("{raiz}/runtime/keyring"),
            agente_ssh.clone(),
        ]
    );
    assert!(clave::ruta(&entorno.rutas).starts_with(&denegadas[0]));
    assert!(!stdout.contains("guid="), "{stdout}");
    assert!(!stdout.contains("gcr"), "{stdout}");
    // El `XDG_RUNTIME_DIR` de la orden es el del usuario (no el de MAGI).
    assert!(
        stdout.contains(&format!(
            "--env XDG_RUNTIME_DIR={raiz}/runtime \\\n  --scope user --transport stdio magi"
        )),
        "{stdout}"
    );
    // Sin sockets Unix abiertos al sandbox (D473).
    assert!(!stdout.contains("allowUnixSockets"), "{stdout}");

    // Con un bus abstracto, sin agente SSH y sin las carpetas del llavero:
    // solo las de MAGI.
    std::fs::remove_dir(entorno.raiz.join("runtime").join("keyring")).unwrap();
    let salida = entorno.ejecutar_con(
        &["agentes", "config", "claude"],
        &[(
            "DBUS_SESSION_BUS_ADDRESS",
            "unix:abstract=/tmp/dbus-AbCdEf,guid=0123",
        )],
    );
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let ajustes = ajustes_de(&texto(&salida.stdout));
    assert_eq!(
        ajustes["sandbox"]["filesystem"]["denyRead"]
            .as_array()
            .unwrap()
            .len(),
        4,
        "{ajustes}"
    );
}

#[test]
fn un_entorno_hostil_no_rompe_los_ajustes_ni_cuela_nada() {
    let entorno = Aislado::nuevo();
    // Un agente SSH y un bus con comillas, un salto de línea y una orden.
    let salida = entorno.ejecutar_con(
        &["agentes", "config", "claude"],
        &[
            (
                "SSH_AUTH_SOCK",
                "/tmp/\"],\"allowUnsandboxedCommands\":true,\"x\":[\"",
            ),
            (
                "DBUS_SESSION_BUS_ADDRESS",
                "unix:path=/tmp/a\nb;unix:path=/tmp/b%0Ac",
            ),
        ],
    );
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let ajustes = ajustes_de(&texto(&salida.stdout));
    assert_eq!(ajustes["sandbox"]["allowUnsandboxedCommands"], false);
    let denegadas = ajustes["sandbox"]["filesystem"]["denyRead"]
        .as_array()
        .unwrap();
    // Cuatro de MAGI, y de lo hostil solo lo que es una ruta con sus comillas
    // escapadas: lo que lleva un salto de línea no entra.
    assert_eq!(denegadas.len(), 5, "{denegadas:?}");
    assert!(denegadas
        .iter()
        .all(|ruta| !ruta.as_str().unwrap().contains('\n')));
}

#[test]
fn la_clave_del_entorno_ni_se_lee_ni_sale_ni_se_guarda() {
    let entorno = Aislado::nuevo();
    let ajena = claves::generar().unwrap().clave.to_string();
    let salida = entorno.ejecutar_con(
        &["agentes", "config", "claude"],
        &[("MAGI_AGENTE_CLAVE", &ajena)],
    );
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    // La clave del entorno no sale en ninguna parte ni es la que crea MAGI.
    sin_la_clave(
        "stdout o stderr",
        &ajena,
        &[&texto(&salida.stdout), &texto(&salida.stderr)],
    );
    assert_ne!(entorno.clave_coherente(), ajena);
}

// ------------------------------------------ lo que no debe tocar nada

#[test]
fn rehacer_sin_terminal_y_sin_si_falla_sin_tocar_nada() {
    let entorno = Aislado::nuevo();
    let clave = entorno.configurar();
    let antes = entorno.foto();
    for destino in ["claude", "generica"] {
        // Con la entrada estándar vacía (`/dev/null`), que no es un terminal.
        let salida = entorno.ejecutar(&["agentes", "config", destino, "--rehacer"]);
        assert_eq!(salida.status.code(), Some(1), "{destino}: {salida:?}");
        assert_eq!(texto(&salida.stdout), "", "ni un byte por la estándar");
        let stderr = texto(&salida.stderr);
        assert!(stderr.contains("--si"), "{stderr}");
        assert!(stderr.contains("No se ha cambiado nada"), "{stderr}");
        assert!(stderr.contains("terminal"), "{stderr}");
        sin_claves("la salida de errores", &[&stderr]);
    }
    assert_eq!(entorno.foto(), antes);
    assert_eq!(entorno.clave_coherente(), clave);
    assert!(entorno.registro("clave_agentes_cambiada").is_empty());

    // Una respuesta que llega por una tubería tampoco vale como confirmación:
    // hace falta un terminal.
    let mut hijo = entorno
        .comando(&["agentes", "config", "claude", "--rehacer"], &[])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // La orden puede salir antes de leer nada: un fallo de la escritura no es
    // un fallo de la prueba.
    let _ = hijo.stdin.take().unwrap().write_all(b"s\ns\ns\n");
    let salida = esperar_hijo(hijo, Duration::from_secs(20));
    assert_eq!(salida.status.code(), Some(1), "{salida:?}");
    assert_eq!(texto(&salida.stdout), "");
    assert_eq!(entorno.foto(), antes, "una tubería no confirma nada");
}

#[test]
fn rehacer_sin_terminal_ni_clave_no_crea_ni_la_base() {
    let entorno = Aislado::nuevo();
    let salida = entorno.ejecutar(&["agentes", "config", "claude", "--rehacer"]);
    assert_eq!(salida.status.code(), Some(1), "{salida:?}");
    assert!(!entorno.rutas.base_datos().exists());
    assert!(!clave::ruta(&entorno.rutas).exists());
}

#[test]
fn con_la_base_ocupada_no_se_cambia_nada() {
    let entorno = Aislado::nuevo();
    let clave = entorno.configurar();
    let antes = entorno.foto();
    // Otro proceso tiene el cerrojo de escritura más de lo que espera la orden.
    let bloqueo = rusqlite::Connection::open(entorno.rutas.base_datos()).unwrap();
    bloqueo.execute_batch("BEGIN IMMEDIATE").unwrap();
    let salida = entorno.ejecutar(&["agentes", "config", "claude", "--rehacer", "--si"]);
    assert_eq!(salida.status.code(), Some(1), "{salida:?}");
    // Sin clave nueva no sale ningún bloque, ni siquiera a medias.
    assert_eq!(texto(&salida.stdout), "");
    let stderr = texto(&salida.stderr);
    assert!(stderr.contains("No se ha cambiado nada"), "{stderr}");
    sin_claves("la salida de errores", &[&stderr]);
    bloqueo.execute_batch("ROLLBACK").unwrap();
    drop(bloqueo);
    // Ni la fila ni el fichero: el temporal se borró sin colocarse.
    assert_eq!(entorno.foto(), antes);
    assert_eq!(entorno.clave_coherente(), clave);
    let sobras: Vec<_> = std::fs::read_dir(&entorno.rutas.datos)
        .unwrap()
        .flatten()
        .map(|entrada| entrada.file_name().to_string_lossy().into_owned())
        .filter(|nombre| nombre.starts_with("agentes.clave") && nombre != "agentes.clave")
        .filter(|nombre| nombre != "agentes.clave.lock")
        .collect();
    assert!(sobras.is_empty(), "temporales sueltos: {sobras:?}");

    // Y en cuanto se libera, funciona.
    let salida = entorno.ejecutar(&["agentes", "config", "claude", "--rehacer", "--si"]);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    assert_ne!(entorno.clave_coherente(), clave);
}

#[test]
fn una_base_de_una_version_mas_nueva_no_se_toca() {
    let entorno = Aislado::nuevo();
    entorno.configurar();
    {
        let conexion = rusqlite::Connection::open(entorno.rutas.base_datos()).unwrap();
        conexion.pragma_update(None, "user_version", 9999).unwrap();
    }
    let antes = std::fs::read_to_string(clave::ruta(&entorno.rutas)).unwrap();
    let salida = entorno.ejecutar(&["agentes", "config", "claude", "--rehacer", "--si"]);
    assert_eq!(salida.status.code(), Some(1), "{salida:?}");
    assert_eq!(texto(&salida.stdout), "");
    let conexion = rusqlite::Connection::open(entorno.rutas.base_datos()).unwrap();
    let version: i64 = conexion
        .pragma_query_value(None, "user_version", |fila| fila.get(0))
        .unwrap();
    assert_eq!(version, 9999, "no se toca");
    let filas: i64 = conexion
        .query_row(
            "SELECT count(*) FROM REGISTRO WHERE tipo = 'clave_agentes_cambiada'",
            [],
            |fila| fila.get(0),
        )
        .unwrap();
    assert_eq!(filas, 0);
    assert_eq!(
        std::fs::read_to_string(clave::ruta(&entorno.rutas)).unwrap(),
        antes
    );
}

#[test]
fn si_no_se_puede_escribir_el_bloque_la_clave_ya_cambio_y_lo_dice() {
    let entorno = Aislado::nuevo();
    let vieja = entorno.configurar();
    // `/dev/full` falla al escribir con «no queda espacio».
    let lleno = std::fs::OpenOptions::new()
        .write(true)
        .open("/dev/full")
        .expect("/dev/full");
    let salida = entorno
        .comando(&["agentes", "config", "claude", "--rehacer", "--si"], &[])
        .stdout(Stdio::from(lleno))
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert_eq!(salida.status.code(), Some(1), "{salida:?}");
    let stderr = texto(&salida.stderr);
    // La clave YA cambió, y lo dice con todas las letras y qué hacer.
    assert!(stderr.contains("Clave de agentes rehecha"), "{stderr}");
    assert!(stderr.contains("no se pudo escribir el bloque"), "{stderr}");
    assert!(
        stderr.contains("Repite la orden (sin --rehacer"),
        "{stderr}"
    );
    sin_claves("la salida de errores", &[&stderr]);
    let nueva = entorno.clave_coherente();
    assert_ne!(nueva, vieja, "la clave sí cambió");
    assert_eq!(entorno.registro("clave_agentes_cambiada").len(), 1);
    // Repetir la orden sin --rehacer da el bloque y no cambia la clave.
    let salida = entorno.ejecutar(&["agentes", "config", "claude"]);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    assert_eq!(entorno.clave_coherente(), nueva);
}

#[test]
fn una_salida_que_no_admite_escritura_se_detecta_antes_de_crear_la_clave() {
    let entorno = Aislado::nuevo();
    // `1<&0`: la salida estándar es la entrada (`/dev/null`, abierta solo para
    // leer). La `Stdout` de Rust se tragaría en silencio lo que se escribiera
    // ahí.
    let orden = format!(
        "'{}' agentes config claude 1<&0",
        env!("CARGO_BIN_EXE_magi")
    );
    let salida = Command::new("sh")
        .arg("-c")
        .arg(&orden)
        .env_clear()
        .envs(entorno.entorno())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(salida.status.code(), Some(1), "{salida:?}");
    let stderr = texto(&salida.stderr);
    assert!(
        stderr.contains("no se puede escribir el bloque")
            && stderr.contains("no está abierta para escribir")
            && stderr.contains("No se ha cambiado nada"),
        "{stderr}"
    );
    assert!(!entorno.rutas.base_datos().exists(), "ni la base");
    assert!(!clave::ruta(&entorno.rutas).exists(), "ni la clave");
}

#[test]
fn si_el_registro_no_deja_anotar_la_clave_ya_cambio_y_aun_asi_se_da_el_bloque() {
    let entorno = Aislado::nuevo();
    let vieja = entorno.configurar();
    // Un disparador que impide toda escritura nueva en REGISTRO.
    entorno.con_almacen(|almacen| {
        almacen
            .conexion()
            .execute_batch(
                "CREATE TRIGGER sin_registro BEFORE INSERT ON REGISTRO \
                 BEGIN SELECT RAISE(ABORT, 'registro cerrado'); END;",
            )
            .unwrap();
    });
    let salida = entorno.ejecutar(&["agentes", "config", "claude", "--rehacer", "--si"]);
    // La clave cambió: sale el bloque y el código es el del efecto principal;
    // lo que no se pudo anotar se avisa.
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    assert!(texto(&salida.stdout).contains("claude mcp add"));
    assert_ne!(entorno.clave_coherente(), vieja);
    let stderr = texto(&salida.stderr);
    assert!(
        stderr.contains("la clave ya está escrita, pero no se pudo anotar en el registro"),
        "{stderr}"
    );
    sin_claves("la salida de errores", &[&stderr]);
    assert!(entorno.registro("clave_agentes_cambiada").is_empty());
}

#[test]
fn rehacer_la_clave_no_toca_los_modos() {
    let entorno = Aislado::nuevo();
    entorno.configurar();
    let host = entorno.host("web-01");
    entorno.mirar(host);
    let modos_antes = entorno.con_almacen(|almacen| almacen.listar_modos_agentes().unwrap());
    let salida = entorno.ejecutar(&["agentes", "config", "claude", "--rehacer", "--si"]);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let modos_despues = entorno.con_almacen(|almacen| almacen.listar_modos_agentes().unwrap());
    assert_eq!(modos_despues, modos_antes, "rehacer no es quitar modos");
    // La lista sigue viéndolo todo, con el prefijo nuevo.
    let listado = entorno.ejecutar(&["agentes", "--json"]);
    assert_eq!(listado.status.code(), Some(0), "{listado:?}");
    let listado: Value = serde_json::from_slice(&listado.stdout).unwrap();
    let nueva = entorno.clave_coherente();
    assert_eq!(
        listado["clave"]["prefijo"],
        nueva[..claves::LONGITUD_PREFIJO]
    );
    assert_eq!(listado["clave"]["fichero"], "bien");
    assert_eq!(listado["modos"].as_array().unwrap().len(), 1);
}

#[test]
fn dos_ejecuciones_a_la_vez_dejan_la_base_y_el_fichero_con_la_misma_clave() {
    let entorno = Aislado::nuevo();
    let vieja = entorno.configurar();
    let lanzar = || {
        entorno
            .comando(&["agentes", "config", "claude", "--rehacer", "--si"], &[])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap()
    };
    let (a, b) = (lanzar(), lanzar());
    let (a, b) = (
        esperar_hijo(a, Duration::from_secs(60)),
        esperar_hijo(b, Duration::from_secs(60)),
    );
    assert_eq!(a.status.code(), Some(0), "{a:?}");
    assert_eq!(b.status.code(), Some(0), "{b:?}");
    // El cerrojo de `agentes.clave.lock` las ordena: la base y el fichero
    // acaban con la misma (`clave_coherente`), y cada una dejó su fila.
    assert_ne!(entorno.clave_coherente(), vieja);
    assert_eq!(entorno.registro("clave_agentes_cambiada").len(), 2);
}

// ------------------------------------------------- la pregunta, con la consola

/// Una consola de pruebas: responde con lo que se le da y apunta lo que se le
/// dice. `decir` no se usa nunca: lo que sale por la estándar es el bloque.
struct ConsolaDePrueba {
    interactiva: bool,
    respuestas: VecDeque<Result<String, ErrorEntrada>>,
    preguntas: Vec<String>,
    avisos: Vec<String>,
}

impl ConsolaDePrueba {
    fn nueva(interactiva: bool, respuestas: Vec<Result<String, ErrorEntrada>>) -> Self {
        Self {
            interactiva,
            respuestas: respuestas.into(),
            preguntas: Vec::new(),
            avisos: Vec::new(),
        }
    }
}

impl Consola for ConsolaDePrueba {
    fn es_interactiva(&self) -> bool {
        self.interactiva
    }
    fn leer_oculto(&mut self, _: &str) -> Result<Zeroizing<String>, ErrorEntrada> {
        Err(ErrorEntrada::Cancelada)
    }
    fn leer_linea(&mut self, pregunta: &str) -> Result<String, ErrorEntrada> {
        self.preguntas.push(pregunta.to_string());
        self.respuestas
            .pop_front()
            .unwrap_or(Err(ErrorEntrada::Cancelada))
    }
    fn decir(&mut self, texto: &str) {
        panic!("`config` no dice nada por la salida estándar de la consola: {texto}");
    }
    fn avisar(&mut self, texto: &str) {
        self.avisos.push(texto.to_string());
    }
}

fn para(nombre: Option<&str>, rehacer: bool, si: bool, generica: bool) -> ParaConfig {
    let argumentos = ArgumentosConfig {
        nombre: nombre.map(str::to_string),
        rehacer,
        si,
    };
    if generica {
        ParaConfig::Generica(argumentos)
    } else {
        ParaConfig::Claude(argumentos)
    }
}

#[test]
fn la_pregunta_avisa_de_lo_que_pasa_y_no_lleva_la_clave() {
    let entorno = Aislado::nuevo();
    let clave = entorno.configurar();
    let antes = entorno.foto();
    let mut consola = ConsolaDePrueba::nueva(true, vec![Ok("n\n".into())]);
    let mut salida = Vec::new();
    let codigo = config_con(
        &entorno.rutas,
        &para(None, true, false, false),
        &EntornoConfig::vacio(Plataforma::Linux),
        &mut consola,
        &mut salida,
        claves::generar,
        &clave::leer,
    );
    assert_eq!(codigo, 1);
    assert_eq!(consola.preguntas.len(), 1);
    let pregunta = &consola.preguntas[0];
    for debe in [
        "rehace la clave de agentes",
        "deja de valer",
        "todos los agentes",
        "¿Seguir? [s/N]",
    ] {
        assert!(pregunta.contains(debe), "falta «{debe}» en {pregunta}");
    }
    assert!(salida.is_empty());
    sin_la_clave(
        "la pregunta o los avisos",
        &clave,
        &[&consola.preguntas.join("\n"), &consola.avisos.join("\n")],
    );
    assert!(consola.avisos.join("\n").contains("Cancelado"));
    assert_eq!(entorno.foto(), antes);
}

#[test]
fn solo_una_s_o_un_si_confirman_y_el_resto_no_cambia_nada() {
    for (respuesta, sigue) in [
        (Ok("s\n".to_string()), true),
        (Ok("si\n".to_string()), true),
        (Ok("SI\n".to_string()), true),
        (Ok("  si  \n".to_string()), true),
        (Ok("\n".to_string()), false),
        (Ok(String::new()), false),
        (Ok("n\n".to_string()), false),
        (Ok("no\n".to_string()), false),
        (Ok("sí señor\n".to_string()), false),
        (Ok("s; reboot\n".to_string()), false),
        (Ok("y\n".to_string()), false),
        (Err(ErrorEntrada::Cancelada), false),
        (
            Err(ErrorEntrada::Terminal("el terminal se ha cerrado".into())),
            false,
        ),
    ] {
        let entorno = Aislado::nuevo();
        let vieja = entorno.configurar();
        let antes = entorno.foto();
        let mut consola = ConsolaDePrueba::nueva(true, vec![respuesta.clone()]);
        let mut salida = Vec::new();
        let codigo = config_con(
            &entorno.rutas,
            &para(None, true, false, true),
            &EntornoConfig::vacio(Plataforma::Linux),
            &mut consola,
            &mut salida,
            claves::generar,
            &clave::leer,
        );
        assert_eq!(consola.preguntas.len(), 1, "{respuesta:?}");
        if sigue {
            assert_eq!(codigo, 0, "{respuesta:?}: {:?}", consola.avisos);
            assert_ne!(entorno.clave_coherente(), vieja, "{respuesta:?}");
            assert!(!salida.is_empty());
        } else {
            assert_eq!(codigo, 1, "{respuesta:?}");
            assert!(salida.is_empty(), "{respuesta:?}");
            assert_eq!(entorno.foto(), antes, "{respuesta:?}: no se toca nada");
        }
    }
}

#[test]
fn un_fallo_al_escribir_el_bloque_lo_dice_y_la_clave_ya_esta_escrita() {
    /// Una salida que siempre falla.
    struct Rota;
    impl std::io::Write for Rota {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::new(
                std::io::ErrorKind::BrokenPipe,
                "tubería rota",
            ))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let entorno = Aislado::nuevo();
    let mut consola = ConsolaDePrueba::nueva(false, vec![]);
    let codigo = config_con(
        &entorno.rutas,
        &para(None, false, false, false),
        &EntornoConfig::vacio(Plataforma::Linux),
        &mut consola,
        &mut Rota,
        claves::generar,
        &clave::leer,
    );
    assert_eq!(codigo, 1);
    let avisos = consola.avisos.join("\n");
    assert!(avisos.contains("Clave de agentes creada"), "{avisos}");
    assert!(avisos.contains("tubería rota"), "{avisos}");
    entorno.clave_coherente();
    assert_eq!(entorno.registro("clave_agentes_creada").len(), 1);
}

#[test]
fn un_generador_que_falla_no_cambia_nada() {
    let entorno = Aislado::nuevo();
    let vieja = entorno.configurar();
    let antes = entorno.foto();
    let mut consola = ConsolaDePrueba::nueva(false, vec![]);
    let mut salida = Vec::new();
    let codigo = config_con(
        &entorno.rutas,
        &para(None, true, true, false),
        &EntornoConfig::vacio(Plataforma::Linux),
        &mut consola,
        &mut salida,
        || Err("el sistema no da bytes aleatorios".to_string()),
        &clave::leer,
    );
    assert_eq!(codigo, 1);
    assert!(salida.is_empty());
    assert_eq!(entorno.foto(), antes);
    assert_eq!(entorno.clave_coherente(), vieja);
    assert!(consola
        .avisos
        .join("\n")
        .contains("el sistema no da bytes aleatorios"));
}

// -------------------------------------------------- con un terminal de verdad

/// ¿Está el `script` de util-linux, que da un pseudoterminal al binario? Si
/// falta, con `CI` puesta es un fallo y sin ella la prueba se omite con un
/// aviso (solo se ve con `--nocapture`).
fn hay_script(prueba: &str) -> bool {
    let util_linux = Command::new("script")
        .arg("--version")
        .output()
        .ok()
        .is_some_and(|salida| String::from_utf8_lossy(&salida.stdout).contains("util-linux"));
    if util_linux {
        return true;
    }
    assert!(
        std::env::var_os("CI").is_none(),
        "agentes_config::{prueba}: en CI hace falta el `script` de util-linux"
    );
    eprintln!("agentes_config::{prueba}: se omite, falta `script` de util-linux");
    false
}

/// Un programa corriendo dentro de un pseudoterminal creado por `script`.
struct SesionPty {
    hijo: Child,
    entrada: Option<ChildStdin>,
    salida: Arc<Mutex<Vec<u8>>>,
    lector: Option<std::thread::JoinHandle<()>>,
}

impl SesionPty {
    fn lanzar(entorno: &Aislado, orden: &str) -> Self {
        let mut comando = Command::new("script");
        comando
            .env_clear()
            .envs(entorno.entorno())
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("SHELL", "/bin/sh")
            .env("TERM", "xterm")
            .args(["-qefc", orden, "/dev/null"]);
        let mut hijo = comando
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .expect("lanzar script");
        let entrada = hijo.stdin.take();
        let mut lectura = hijo.stdout.take().expect("salida de script");
        let salida = Arc::new(Mutex::new(Vec::new()));
        let copia = salida.clone();
        let lector = std::thread::spawn(move || {
            let mut bloque = [0u8; 4096];
            while let Ok(leidos) = lectura.read(&mut bloque) {
                if leidos == 0 {
                    break;
                }
                copia
                    .lock()
                    .expect("salida del pty")
                    .extend_from_slice(&bloque[..leidos]);
            }
        });
        Self {
            hijo,
            entrada,
            salida,
            lector: Some(lector),
        }
    }

    fn visto(&self) -> String {
        texto(&self.salida.lock().expect("salida del pty"))
    }

    /// Espera a que lo escrito en el terminal contenga `fragmento`.
    fn esperar(&self, fragmento: &str, plazo: Duration) {
        let limite = Instant::now() + plazo;
        while !self.visto().contains(fragmento) {
            assert!(
                Instant::now() < limite,
                "no apareció «{fragmento}» en el terminal; se vio: {:?}",
                self.visto()
            );
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    /// Escribe lo que escribiría una persona.
    fn escribir(&mut self, bytes: &[u8]) {
        let entrada = self.entrada.as_mut().expect("entrada abierta");
        entrada.write_all(bytes).expect("escribir en el terminal");
        entrada.flush().expect("vaciar la entrada");
    }

    /// Espera a que acabe y devuelve su código (`None` si pasa el plazo).
    fn esperar_salida(&mut self, plazo: Duration) -> Option<i32> {
        let limite = Instant::now() + plazo;
        while Instant::now() < limite {
            if let Some(estado) = self.hijo.try_wait().expect("esperar a script") {
                if let Some(lector) = self.lector.take() {
                    let _ = lector.join();
                }
                return estado.code();
            }
            std::thread::sleep(Duration::from_millis(25));
        }
        None
    }
}

impl Drop for SesionPty {
    fn drop(&mut self) {
        let _ = self.hijo.kill();
        let _ = self.hijo.wait();
    }
}

/// `magi agentes config <destino> --rehacer` en un terminal, con la salida
/// estándar redirigida a `fichero` (lo que haría `> bloque.txt`): la pregunta
/// sale por el terminal y el bloque por el fichero.
fn lanzar_config_en_pty(entorno: &Aislado, destino: &str, fichero: &Path) -> SesionPty {
    let orden = format!(
        "'{}' agentes config {destino} --rehacer > '{}'; c=$?; exit $c",
        env!("CARGO_BIN_EXE_magi"),
        fichero.display()
    );
    SesionPty::lanzar(entorno, &orden)
}

#[test]
fn en_un_terminal_responder_n_no_cambia_nada_y_sale_con_uno() {
    if !hay_script("en_un_terminal_responder_n_no_cambia_nada_y_sale_con_uno") {
        return;
    }
    let entorno = Aislado::nuevo();
    let clave = entorno.configurar();
    let antes = entorno.foto();
    let fichero = entorno.raiz.join("bloque.txt");
    let mut terminal = lanzar_config_en_pty(&entorno, "claude", &fichero);
    terminal.esperar("¿Seguir? [s/N]", Duration::from_secs(30));
    assert!(
        terminal.visto().contains("Esto rehace la clave de agentes"),
        "{:?}",
        terminal.visto()
    );
    terminal.escribir(b"n\n");
    assert_eq!(terminal.esperar_salida(Duration::from_secs(30)), Some(1));
    assert!(
        terminal.visto().contains("Cancelado"),
        "{:?}",
        terminal.visto()
    );
    assert_eq!(std::fs::read_to_string(&fichero).unwrap(), "");
    assert_eq!(entorno.foto(), antes);
    assert_eq!(entorno.clave_coherente(), clave);

    // La línea vacía (Intro a secas) es la «N» mayúscula: tampoco.
    let mut terminal = lanzar_config_en_pty(&entorno, "generica", &fichero);
    terminal.esperar("[s/N]", Duration::from_secs(30));
    terminal.escribir(b"\n");
    assert_eq!(terminal.esperar_salida(Duration::from_secs(30)), Some(1));
    assert_eq!(std::fs::read_to_string(&fichero).unwrap(), "");
    assert_eq!(entorno.foto(), antes);

    // Ctrl+D (fin de la entrada) tampoco.
    let mut terminal = lanzar_config_en_pty(&entorno, "claude", &fichero);
    terminal.esperar("[s/N]", Duration::from_secs(30));
    terminal.escribir(&[4]);
    assert_eq!(terminal.esperar_salida(Duration::from_secs(30)), Some(1));
    assert_eq!(entorno.foto(), antes);
}

#[test]
fn en_un_terminal_responder_s_rehace_la_clave_y_el_bloque_va_al_fichero() {
    if !hay_script("en_un_terminal_responder_s_rehace_la_clave_y_el_bloque_va_al_fichero") {
        return;
    }
    let entorno = Aislado::nuevo();
    let vieja = entorno.configurar();
    let fichero = entorno.raiz.join("bloque.txt");
    let mut terminal = lanzar_config_en_pty(&entorno, "claude", &fichero);
    terminal.esperar("¿Seguir? [s/N]", Duration::from_secs(30));
    terminal.escribir(b"s\n");
    assert_eq!(terminal.esperar_salida(Duration::from_secs(30)), Some(0));
    let bloque = std::fs::read_to_string(&fichero).unwrap();
    assert!(bloque.contains("claude mcp add"), "{bloque}");
    let nueva = entorno.clave_coherente();
    assert_ne!(nueva, vieja);
    // En el terminal ve la pregunta y lo que pasó, pero no la clave.
    let visto = terminal.visto();
    sin_la_clave("el terminal", &nueva, &[&visto]);
    sin_claves("el terminal", &[&visto]);
    assert!(visto.contains("Clave de agentes rehecha"), "{visto}");
    assert_eq!(entorno.registro("clave_agentes_cambiada").len(), 1);

    // «si», en mayúsculas y con espacios, también vale.
    let mut terminal = lanzar_config_en_pty(&entorno, "generica", &fichero);
    terminal.esperar("[s/N]", Duration::from_secs(30));
    terminal.escribir(b" SI \n");
    assert_eq!(terminal.esperar_salida(Duration::from_secs(30)), Some(0));
    assert_ne!(entorno.clave_coherente(), nueva);
}

// ------------------------------------------------------- la estructura clap

#[test]
fn la_ayuda_y_los_errores_de_uso_salen_en_castellano() {
    let entorno = Aislado::nuevo();
    // `magi agentes --help` lista la subórden junto a `cortar`.
    let ayuda = entorno.ejecutar(&["agentes", "--help"]);
    assert_eq!(ayuda.status.code(), Some(0));
    let general = plano(&texto(&ayuda.stdout));
    assert!(general.contains("config"), "{general}");
    assert!(general.contains("cortar"), "{general}");
    assert!(general.contains("bloque de configuración"), "{general}");

    let ayuda = entorno.ejecutar(&["agentes", "config", "--help"]);
    assert_eq!(ayuda.status.code(), Some(0));
    let config = plano(&texto(&ayuda.stdout));
    for debe in [
        "Escribe el bloque de configuración",
        "crea la clave de agentes si no hay ninguna",
        "agentes.clave",
        "--rehacer",
        "la anterior deja de valer",
        "[s/N]",
        "--si",
        "clave_agentes_creada",
        "clave_agentes_cambiada",
        "Códigos de salida",
        "claude",
        "generica",
    ] {
        assert!(config.contains(debe), "falta «{debe}» en:\n{config}");
    }
    for destino in ["claude", "generica"] {
        let ayuda = entorno.ejecutar(&["agentes", "config", destino, "--help"]);
        assert_eq!(ayuda.status.code(), Some(0));
        let texto_ayuda = plano(&texto(&ayuda.stdout));
        for debe in ["--nombre <NOMBRE>", "--rehacer", "--si", "No preguntar"] {
            assert!(
                texto_ayuda.contains(debe),
                "falta «{debe}» en {texto_ayuda}"
            );
        }
    }
    // Errores de uso: sin subórden, destino que no existe, un argumento de
    // más, una opción que no es y `--si` sin `--rehacer`: código 2 de clap y
    // nada creado.
    for mal in [
        &["agentes", "config"][..],
        &["agentes", "config", "otra"],
        &["agentes", "config", "claude", "claude"],
        &["agentes", "config", "claude", "--yes"],
        &["agentes", "config", "claude", "--si"],
        &["agentes", "config", "generica", "--nombre"],
        &["agentes", "--json", "config", "claude"],
    ] {
        let salida = entorno.ejecutar(mal);
        assert_eq!(salida.status.code(), Some(2), "{mal:?}: {salida:?}");
        assert_eq!(texto(&salida.stdout), "");
    }
    assert!(
        !entorno.rutas.base_datos().exists(),
        "nada de esto crea la base"
    );
}

// ------------------------------------------ con el servidor de sesiones de verdad

/// Un cliente de la puerta, como `magi mcp`.
struct Puerta {
    lector: FramedRead<tokio::net::unix::OwnedReadHalf, magi::protocolo::LinesCodec>,
    escritura: tokio::net::unix::OwnedWriteHalf,
}

impl Puerta {
    /// Conecta, saluda con `clave` y devuelve la primera respuesta.
    async fn saludar(rutas: &Rutas, clave: &str) -> (Puerta, MensajePuertaServidor) {
        let flujo = UnixStream::connect(puerta::ruta_puerta(rutas))
            .await
            .expect("conectando a la puerta");
        let (lectura, escritura) = flujo.into_split();
        let mut puerta = Puerta {
            lector: FramedRead::new(lectura, magi::protocolo::codec()),
            escritura,
        };
        puerta
            .enviar(&MensajePuertaCliente::Hola {
                version: VERSION_PUERTA,
                clave: Secreto::nuevo(clave),
                cliente: ClientePuerta::Mcp,
                version_app: Some("1.7.0".into()),
                pid: Some(4242),
                nombre: None,
            })
            .await;
        let respuesta = puerta.leer().await.expect("respuesta al Hola");
        (puerta, respuesta)
    }

    async fn enviar(&mut self, mensaje: &MensajePuertaCliente) {
        let linea = magi::protocolo::codificar(mensaje).expect("codificando");
        self.escritura
            .write_all(format!("{linea}\n").as_bytes())
            .await
            .expect("escribiendo en la puerta");
        self.escritura.flush().await.expect("vaciando");
    }

    async fn leer(&mut self) -> Option<MensajePuertaServidor> {
        match tokio::time::timeout(Duration::from_secs(30), self.lector.next()).await {
            Ok(Some(Ok(linea))) => Some(
                magi::protocolo::decodificar::<MensajePuertaServidor>(linea.trim_end())
                    .expect("mensaje de la puerta decodificable"),
            ),
            Ok(_) => None,
            Err(_) => panic!("la puerta no contestó en 30 s"),
        }
    }

    /// Pide la lista de hosts y devuelve la respuesta.
    async fn hosts(&mut self, id: u64) -> MensajePuertaServidor {
        self.enviar(&MensajePuertaCliente::Hosts { id }).await;
        self.leer().await.expect("la puerta cerró la conexión")
    }
}

fn es_bienvenida(mensaje: &MensajePuertaServidor) -> bool {
    matches!(mensaje, MensajePuertaServidor::Bienvenida { .. })
}

async fn esperar_socket(ruta: &Path) {
    for _ in 0..200 {
        if UnixStream::connect(ruta).await.is_ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("el socket {} no ha aparecido en 4 s", ruta.display());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn con_el_servidor_la_clave_anterior_deja_de_valer_y_la_nueva_entra() {
    let entorno = Aislado::nuevo();
    let primera = entorno.configurar();
    // Sin un modo vigente todo da `sin_permiso`: *mirar* en el host.
    let host = entorno.host("web-01");
    entorno.mirar(host);
    let mut config = Config::default();
    // Que no se apague mientras dura la prueba.
    config.servidor.gracia_apagado_seg = 600;
    let servidor = tokio::spawn(magi::servidor::arrancar(entorno.rutas.clone(), config));
    esperar_socket(&puerta::ruta_puerta(&entorno.rutas)).await;

    // Una conexión abierta con la clave de siempre.
    let (mut abierta, respuesta) = Puerta::saludar(&entorno.rutas, &primera).await;
    assert!(es_bienvenida(&respuesta), "{respuesta:?}");
    assert!(matches!(
        abierta.hosts(1).await,
        MensajePuertaServidor::ListaHosts { .. }
    ));

    // Se rehace la clave por la línea de órdenes, con el servidor en marcha.
    let salida = entorno
        .ejecutar_async(&["agentes", "config", "claude", "--rehacer", "--si"])
        .await;
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    sin_claves("la salida de errores", &[&texto(&salida.stderr)]);
    let nueva = entorno.clave_coherente();
    assert_ne!(nueva, primera);

    // La conexión abierta con la anterior falla en su siguiente llamada.
    match abierta.hosts(2).await {
        MensajePuertaServidor::Error { codigo, .. } => {
            assert_eq!(codigo, CodigoError::ClaveNoValida);
        }
        otro => panic!("se esperaba un Error y llegó {otro:?}"),
    }
    // La anterior ya no entra; la nueva (la del fichero) sí, y hace todo lo
    // que hacía.
    let (_vieja, respuesta) = Puerta::saludar(&entorno.rutas, &primera).await;
    assert!(
        matches!(
            respuesta,
            MensajePuertaServidor::Rechazo {
                codigo: CodigoError::ClaveNoValida,
                ..
            }
        ),
        "{respuesta:?}"
    );
    let (mut nueva_conexion, respuesta) = Puerta::saludar(&entorno.rutas, &nueva).await;
    assert!(es_bienvenida(&respuesta), "{respuesta:?}");
    assert!(matches!(
        nueva_conexion.hosts(1).await,
        MensajePuertaServidor::ListaHosts { .. }
    ));

    // Sin --rehacer, `config` no cambia nada: la conexión nueva sigue.
    let sin_rehacer = entorno
        .ejecutar_async(&["agentes", "config", "generica"])
        .await;
    assert_eq!(sin_rehacer.status.code(), Some(0), "{sin_rehacer:?}");
    assert!(matches!(
        nueva_conexion.hosts(2).await,
        MensajePuertaServidor::ListaHosts { .. }
    ));

    // El servidor, al registrar el rechazo de la anterior, solo anotó su
    // prefijo: ninguna clave está en REGISTRO ni en el log.
    let registro = entorno.registro_entero();
    for secreta in [&primera, &nueva] {
        sin_la_clave(
            "el registro o el log",
            secreta,
            &[&registro, &entorno.logs()],
        );
    }
    assert_eq!(entorno.registro("clave_agentes_creada").len(), 1);
    assert_eq!(entorno.registro("clave_agentes_cambiada").len(), 1);

    servidor.abort();
}
