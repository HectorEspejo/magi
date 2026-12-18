//! Pruebas de `magi agentes` y `magi agentes cortar` (Fase 18, informe §4.5 y
//! §5.5): el binario real contra un entorno aislado.
//!
//! Sin servidor, lo que sale de `magi.db` (fichas, permisos vigentes y la
//! retirada de `cortar`). Con servidor, contra el servidor de sesiones real en
//! proceso y el servidor SSH de pruebas de `tests/comun` (sin red externa, en
//! `127.0.0.1`), con una petición pendiente y otra en curso. Con servidores
//! falsos que escuchan en el socket de siempre: uno mudo, uno de otra versión,
//! uno hostil y uno que se cierra a mitad del corte. Los datos son de ejemplo
//! (`web-01`, `192.0.2.x`, el usuario `usuario`) y las claves, huellas y
//! marcadores se construyen por concatenación.

mod comun;

use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};
use std::process::{Output, Stdio};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _};
use tokio::net::UnixStream;
use tokio_stream::StreamExt as _;
use tokio_util::codec::FramedRead;

use magi::agentes::claves;
use magi::agentes::cli_gestion::SIN_SERVIDOR;
use magi::agentes::peticiones::DecisionAgente;
use magi::agentes::protocolo::{
    ClientePuerta, CodigoError, EstadoPeticion, MensajePuertaCliente, MensajePuertaServidor,
    VERSION_PUERTA,
};
use magi::almacen::agentes::{DestinoPermiso, NivelAgente};
use magi::config::{Config, Rutas};
use magi::modelo::{DatosHost, IdentidadRef, Origen};
use magi::protocolo::{MensajeCliente, MensajeServidor, Secreto, VERSION_PROTOCOLO};
use magi::servidor::puerta::{self, GanchoPruebas};

use comun::{ModoReenvio, Observado, Reenvios, ServidorSesion};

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
        let temporal = tempfile::tempdir().expect("directorio temporal");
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

    /// `magi <argumentos>` con este entorno y nada más (más lo que se añada).
    fn comando(&self, argumentos: &[&str], extra: &[(&str, &str)]) -> std::process::Command {
        let mut comando = std::process::Command::new(env!("CARGO_BIN_EXE_magi"));
        comando
            .args(argumentos)
            .env_clear()
            .env("HOME", self.raiz.join("hogar"))
            .env("XDG_DATA_HOME", self.raiz.join("datos"))
            .env("XDG_CONFIG_HOME", self.raiz.join("config"))
            .env("XDG_STATE_HOME", self.raiz.join("estado"))
            .env("XDG_RUNTIME_DIR", self.raiz.join("runtime"))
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
            .env("HOME", self.raiz.join("hogar"))
            .env("XDG_DATA_HOME", self.raiz.join("datos"))
            .env("XDG_CONFIG_HOME", self.raiz.join("config"))
            .env("XDG_STATE_HOME", self.raiz.join("estado"))
            .env("XDG_RUNTIME_DIR", self.raiz.join("runtime"))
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

    /// Un host `ssh` del inventario, con una dirección y un usuario que nunca
    /// deben salir en lo que ve la persona de los agentes.
    fn host(&self, nombre: &str, direccion: &str, puerto: u16, usuario: &str) -> i64 {
        self.host_con_identidad(nombre, direccion, puerto, usuario, IdentidadRef::Auto)
    }

    fn host_con_identidad(
        &self,
        nombre: &str,
        direccion: &str,
        puerto: u16,
        usuario: &str,
        identidad: IdentidadRef,
    ) -> i64 {
        self.con_almacen(|almacen| {
            magi::almacen::hosts::crear(
                almacen.conexion(),
                &DatosHost {
                    nombre: nombre.to_string(),
                    direccion: direccion.to_string(),
                    puerto,
                    usuario: Some(usuario.to_string()),
                    identidad_ref: identidad,
                    ..DatosHost::default()
                },
                Origen::Manual,
            )
            .expect("creando el host")
        })
    }

    fn grupo(&self, nombre: &str) -> i64 {
        self.con_almacen(|almacen| almacen.crear_grupo(nombre).expect("creando el grupo"))
    }

    /// Una ficha de agente con una clave recién generada.
    fn agente(&self, nombre: &str, nota: &str) -> Sembrado {
        let generada = claves::generar().expect("generando la clave");
        let id = self.con_almacen(|almacen| {
            almacen
                .crear_agente(nombre, nota, &generada.hash, &generada.prefijo)
                .expect("creando la ficha")
        });
        Sembrado {
            id,
            clave: generada.clave.to_string(),
            hash: generada.hash.clone(),
            prefijo: generada.prefijo.clone(),
        }
    }

    fn permiso(
        &self,
        agente_id: i64,
        nivel: NivelAgente,
        sensibles: bool,
        destinos: &[DestinoPermiso],
        horas: u32,
    ) -> i64 {
        self.con_almacen(|almacen| {
            almacen
                .dar_permiso_agente(agente_id, nivel, sensibles, destinos, horas)
                .expect("dando el permiso")
        })
    }

    /// Hace caducar un permiso: su caducidad pasa a hace una hora.
    fn caducar(&self, permiso_id: i64) {
        let hace_una_hora = (chrono::Local::now() - chrono::TimeDelta::hours(1))
            .format("%Y-%m-%dT%H:%M:%S%:z")
            .to_string();
        self.con_almacen(|almacen| {
            almacen
                .conexion()
                .execute(
                    "UPDATE PERMISOS_AGENTE SET caduca_en = ?1 WHERE id = ?2",
                    rusqlite::params![hace_una_hora, permiso_id],
                )
                .expect("caducando el permiso");
        });
    }

    /// Todos los permisos: id, `retirado_en` y `retirado_por`.
    fn permisos_en_la_base(&self) -> Vec<(i64, Option<String>, Option<String>)> {
        self.con_almacen(|almacen| {
            let mut sentencia = almacen
                .conexion()
                .prepare("SELECT id, retirado_en, retirado_por FROM PERMISOS_AGENTE ORDER BY id")
                .unwrap();
            sentencia
                .query_map([], |fila| Ok((fila.get(0)?, fila.get(1)?, fila.get(2)?)))
                .unwrap()
                .collect::<rusqlite::Result<Vec<_>>>()
                .unwrap()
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

    /// Todo el registro, también lo de otros tipos, como un solo texto.
    fn registro_entero(&self) -> String {
        self.con_almacen(|almacen| {
            let mut sentencia = almacen
                .conexion()
                .prepare("SELECT tipo || ' ' || detalle FROM REGISTRO ORDER BY id")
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
}

/// Lo que se sembró de un agente: la clave entera (que MAGI no guarda) para
/// comprobar que nunca sale, su huella y su prefijo.
struct Sembrado {
    id: i64,
    clave: String,
    hash: String,
    prefijo: String,
}

fn texto(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).to_string()
}

fn json_de(salida: &Output) -> Value {
    serde_json::from_slice(&salida.stdout).unwrap_or_else(|error| {
        panic!(
            "stdout no es JSON ({error}): {}\nstderr: {}",
            texto(&salida.stdout),
            texto(&salida.stderr)
        )
    })
}

/// Comprueba que `claves` aparecen en `bruto` en ese orden a partir de
/// `desde`: el orden del texto, no el de un mapa de `serde_json`.
fn orden_de_claves(bruto: &str, desde: &str, claves: &[&str]) {
    let mut posicion = bruto
        .find(desde)
        .unwrap_or_else(|| panic!("falta {desde} en {bruto}"));
    for clave in claves {
        let buscada = format!("\"{clave}\":");
        let relativa = bruto[posicion..]
            .find(&buscada)
            .unwrap_or_else(|| panic!("falta {buscada} tras {desde} en {bruto}"));
        posicion += relativa + buscada.len();
    }
}

/// Nada que sea secreto sale por ninguna de estas salidas: ni la clave entera,
/// ni su huella, ni nada que lleve el marcador de dirección o de usuario del
/// inventario.
fn sin_secretos(donde: &str, salidas: &[&str], sembrados: &[&Sembrado], marcadores: &[&str]) {
    for salida in salidas {
        for sembrado in sembrados {
            assert!(
                !salida.contains(&sembrado.clave),
                "la clave de un agente salió por {donde}: {salida}"
            );
            assert!(
                !salida.contains(&sembrado.hash),
                "la huella de la clave de un agente salió por {donde}: {salida}"
            );
        }
        for marcador in marcadores {
            assert!(
                !salida.contains(marcador),
                "«{marcador}» salió por {donde}: {salida}"
            );
        }
    }
}

fn ruta_socket(entorno: &Aislado) -> PathBuf {
    magi::servidor::ruta_socket(&entorno.rutas)
}

/// Espera a que un hijo termine, con plazo: una orden que se queda esperando
/// (una confirmación, el teclado) hace fallar la prueba en vez de colgarla.
fn esperar_hijo(mut hijo: std::process::Child, plazo: Duration) -> Output {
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

// ------------------------------------------------------ magi agentes, sin servidor

#[test]
fn sin_agentes_lo_dice_en_texto_y_en_json_y_no_arranca_ningun_servidor() {
    let entorno = Aislado::nuevo();

    let salida = entorno.ejecutar(&["agentes"]);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let tabla = texto(&salida.stdout);
    assert!(tabla.contains("Agentes: 0"), "{tabla}");
    assert!(tabla.contains("sin agentes"), "{tabla}");
    assert!(tabla.contains("Permisos vigentes: 0"), "{tabla}");
    // Sin servidor no es un error: se dice y se sigue.
    assert!(tabla.contains(SIN_SERVIDOR), "{tabla}");
    assert_eq!(texto(&salida.stderr), "", "no es un error");

    let salida = entorno.ejecutar(&["agentes", "--json"]);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let valor = json_de(&salida);
    assert_eq!(valor["agentes"], serde_json::json!([]));
    assert_eq!(valor["permisos"], serde_json::json!([]));
    assert!(
        valor["peticiones"].is_null(),
        "sin servidor no se sabe, y no se dice «ninguna»: {valor}"
    );
    assert_eq!(texto(&salida.stderr), "");
    assert!(
        !ruta_socket(&entorno).exists(),
        "listar nunca arranca un servidor"
    );
}

#[test]
fn con_fichas_y_permisos_enseña_lo_vigente_y_nunca_la_clave_ni_su_huella() {
    let entorno = Aislado::nuevo();
    let web = entorno.host("web-01", "192.0.2.10", 2222, "usuario-privado");
    let db = entorno.host("db-01", "192.0.2.11", 2223, "usuario-privado");
    let produccion = entorno.grupo("produccion");

    let claude = entorno.agente("claude", "Claude Code del portátil");
    let otro = entorno.agente("otro", "");
    let viejo = entorno.agente("viejo", "ya no se usa");
    // El vigente de claude: shell con sensibles en tres tipos de destino.
    entorno.permiso(
        claude.id,
        NivelAgente::Shell,
        true,
        &[
            DestinoPermiso::Host(web),
            DestinoPermiso::Grupo(produccion),
            DestinoPermiso::Etiqueta("staging".into()),
        ],
        8,
    );
    // Uno que caducó: no sale como vigente.
    let caducado = entorno.permiso(
        claude.id,
        NivelAgente::Operar,
        false,
        &[DestinoPermiso::Host(db)],
        1,
    );
    entorno.caducar(caducado);
    // Uno retirado a mano: tampoco.
    let retirado = entorno.permiso(
        claude.id,
        NivelAgente::Mirar,
        false,
        &[DestinoPermiso::Host(db)],
        24,
    );
    entorno.con_almacen(|almacen| {
        assert!(almacen.retirar_permiso_agente(retirado).unwrap());
    });
    // El vigente del otro agente.
    entorno.permiso(
        otro.id,
        NivelAgente::Mirar,
        false,
        &[DestinoPermiso::Etiqueta("prod".into())],
        168,
    );
    // Una ficha retirada: sale como retirada y sin permisos.
    entorno.permiso(
        viejo.id,
        NivelAgente::Shell,
        false,
        &[DestinoPermiso::Host(web)],
        8,
    );
    entorno.con_almacen(|almacen| assert!(almacen.retirar_agente(viejo.id).unwrap()));

    // Listar solo lee: ni los permisos ni el registro cambian.
    let permisos_antes = entorno.permisos_en_la_base();
    let registro_antes = entorno.registro_entero();

    // Aunque el entorno lleve la clave de un agente (como el de un agente),
    // esta orden no la lee ni la usa.
    let salida = entorno.ejecutar_con(
        &["agentes", "--json"],
        &[("MAGI_AGENTE_CLAVE", claude.clave.as_str())],
    );
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let bruto = texto(&salida.stdout);
    let valor = json_de(&salida);

    // Los campos, y su orden, son los documentados.
    orden_de_claves(&bruto, "{", &["agentes", "permisos", "peticiones"]);
    orden_de_claves(
        &bruto,
        "\"agentes\"",
        &[
            "nombre",
            "nota",
            "prefijo",
            "estado",
            "creada_en",
            "retirada_en",
        ],
    );
    orden_de_claves(
        &bruto,
        "\"permisos\"",
        &[
            "agente",
            "nivel",
            "destinos",
            "tipo",
            "nombre",
            "sensibles",
            "caduca_en",
            "falta_seg",
        ],
    );

    let agentes = valor["agentes"].as_array().unwrap();
    let nombres: Vec<&str> = agentes
        .iter()
        .map(|fila| fila["nombre"].as_str().unwrap())
        .collect();
    assert_eq!(nombres, ["claude", "otro", "viejo"], "{bruto}");
    assert_eq!(agentes[0]["estado"], "activo");
    assert_eq!(agentes[0]["prefijo"], claude.prefijo);
    assert_eq!(agentes[0]["nota"], "Claude Code del portátil");
    assert!(agentes[0]["creada_en"].as_i64().unwrap() > 0);
    assert!(agentes[0]["retirada_en"].is_null());
    assert_eq!(agentes[2]["estado"], "retirado");
    assert!(agentes[2]["retirada_en"].as_i64().unwrap() > 0);
    for fila in agentes {
        assert_eq!(fila.as_object().unwrap().len(), 6, "{fila}");
    }

    // Solo dos vigentes: ni el caducado, ni el retirado, ni el de la ficha
    // retirada.
    let permisos = valor["permisos"].as_array().unwrap();
    assert_eq!(permisos.len(), 2, "{bruto}");
    assert_eq!(permisos[0]["agente"], "claude");
    assert_eq!(permisos[0]["nivel"], "shell");
    assert_eq!(permisos[0]["sensibles"], true);
    assert_eq!(
        permisos[0]["destinos"],
        serde_json::json!([
            {"tipo": "host", "nombre": "web-01"},
            {"tipo": "grupo", "nombre": "produccion"},
            {"tipo": "etiqueta", "nombre": "staging"},
        ])
    );
    let falta = permisos[0]["falta_seg"].as_i64().unwrap();
    assert!(
        (7 * 3600 + 59 * 60..=8 * 3600).contains(&falta),
        "faltan unas 8 h: {falta}"
    );
    assert!(permisos[0]["caduca_en"].as_i64().unwrap() > 0);
    assert_eq!(permisos[1]["agente"], "otro");
    assert_eq!(permisos[1]["nivel"], "mirar");
    assert_eq!(permisos[1]["sensibles"], false);
    assert!(valor["peticiones"].is_null());

    // El texto, para la persona.
    let salida_texto = entorno.ejecutar_con(
        &["agentes"],
        &[("MAGI_AGENTE_CLAVE", claude.clave.as_str())],
    );
    assert_eq!(salida_texto.status.code(), Some(0), "{salida_texto:?}");
    let tabla = texto(&salida_texto.stdout);
    assert!(
        tabla.contains("Agentes: 3 (2 activos, 1 retirado)"),
        "{tabla}"
    );
    assert!(tabla.contains(&claude.prefijo), "{tabla}");
    assert!(tabla.contains("Claude Code del portátil"), "{tabla}");
    assert!(tabla.contains("Permisos vigentes: 2"), "{tabla}");
    assert!(
        tabla.contains("web-01, grupo produccion, etiq. staging"),
        "{tabla}"
    );
    assert!(tabla.contains("etiq. prod"), "{tabla}");
    assert!(
        tabla.contains("en 7 h 59 min") || tabla.contains("en 8 h"),
        "{tabla}"
    );
    assert!(tabla.contains(SIN_SERVIDOR), "{tabla}");
    assert!(
        !tabla.contains('\u{1b}'),
        "sin colores ni secuencias de escape: {tabla:?}"
    );
    assert!(tabla.lines().all(|linea| linea == linea.trim_end()));

    // Ni la clave, ni su huella, ni la dirección, el puerto o el usuario de
    // los hosts: ni en la salida ni en el log.
    let log = entorno.logs();
    sin_secretos(
        "stdout, stderr o log",
        &[
            &bruto,
            &tabla,
            &texto(&salida.stderr),
            &texto(&salida_texto.stderr),
            &log,
        ],
        &[&claude, &otro, &viejo],
        &["192.0.2.1", "usuario-privado", "2222", "2223"],
    );
    assert!(
        !ruta_socket(&entorno).exists(),
        "listar nunca arranca un servidor"
    );
    assert_eq!(entorno.permisos_en_la_base(), permisos_antes);
    assert_eq!(entorno.registro_entero(), registro_antes);
}

#[test]
fn lo_que_trae_la_base_se_sanea_antes_de_pintarse() {
    let entorno = Aislado::nuevo();
    let web = entorno.host("web-01", "192.0.2.10", 22, "usuario");
    let claude = entorno.agente("claude", "nota normal");
    entorno.permiso(
        claude.id,
        NivelAgente::Mirar,
        false,
        &[DestinoPermiso::Host(web)],
        8,
    );
    // Otro proceso (o una mano) ha escrito esto en la base.
    entorno.con_almacen(|almacen| {
        almacen
            .conexion()
            .execute(
                "UPDATE AGENTES SET nota = ?1 WHERE id = ?2",
                rusqlite::params!["nota\u{1b}[2J\u{1b}]52;c;AAAA\u{7}\u{202E}rota", claude.id],
            )
            .unwrap();
        almacen
            .conexion()
            .execute(
                "UPDATE HOSTS SET nombre = ?1 WHERE id = ?2",
                rusqlite::params!["web\u{1b}[31m-01\u{9b}2J", web],
            )
            .unwrap();
    });
    for argumentos in [&["agentes"][..], &["agentes", "--json"][..]] {
        let salida = entorno.ejecutar(argumentos);
        assert_eq!(salida.status.code(), Some(0), "{salida:?}");
        let todo = texto(&salida.stdout);
        for malo in ['\u{1b}', '\u{7}', '\u{9b}', '\u{202E}'] {
            assert!(!todo.contains(malo), "salió {malo:?}: {todo:?}");
        }
        assert!(todo.contains("web"), "{todo}");
    }
}

#[test]
fn un_socket_rancio_no_es_un_servidor_ni_un_error() {
    let entorno = Aislado::nuevo();
    entorno.agente("claude", "");
    // Un socket que quedó de un servidor muerto: existe y nadie lo atiende.
    std::fs::create_dir_all(&entorno.rutas.runtime).unwrap();
    std::fs::set_permissions(
        &entorno.rutas.runtime,
        std::fs::Permissions::from_mode(0o700),
    )
    .unwrap();
    drop(std::os::unix::net::UnixListener::bind(ruta_socket(&entorno)).unwrap());
    assert!(ruta_socket(&entorno).exists());

    let salida = entorno.ejecutar(&["agentes", "--json"]);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    assert!(json_de(&salida)["peticiones"].is_null());
    assert_eq!(texto(&salida.stderr), "");
    // `cortar` tampoco se asusta.
    let salida = entorno.ejecutar(&["agentes", "cortar"]);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    assert!(texto(&salida.stdout).starts_with("Cortado: 0 permisos"));
}

// --------------------------------------------------- magi agentes cortar, sin servidor

/// Dos agentes con tres permisos vigentes, uno caducado y uno retirado a mano.
struct Escenario {
    claude: Sembrado,
    otro: Sembrado,
    vigentes: Vec<i64>,
    caducado: i64,
    retirado: i64,
}

fn escenario_de_corte(entorno: &Aislado) -> Escenario {
    let web = entorno.host("web-01", "192.0.2.10", 22, "usuario");
    let db = entorno.host("db-01", "192.0.2.11", 22, "usuario");
    let claude = entorno.agente("claude", "");
    let otro = entorno.agente("otro", "");
    let v1 = entorno.permiso(
        claude.id,
        NivelAgente::Shell,
        false,
        &[DestinoPermiso::Host(web)],
        8,
    );
    let v2 = entorno.permiso(
        claude.id,
        NivelAgente::Mirar,
        false,
        &[DestinoPermiso::Host(db)],
        24,
    );
    let v3 = entorno.permiso(
        otro.id,
        NivelAgente::Operar,
        false,
        &[DestinoPermiso::Etiqueta("prod".into())],
        168,
    );
    let caducado = entorno.permiso(
        otro.id,
        NivelAgente::Mirar,
        false,
        &[DestinoPermiso::Host(web)],
        1,
    );
    entorno.caducar(caducado);
    let retirado = entorno.permiso(
        otro.id,
        NivelAgente::Mirar,
        false,
        &[DestinoPermiso::Host(db)],
        8,
    );
    entorno.con_almacen(|almacen| assert!(almacen.retirar_permiso_agente(retirado).unwrap()));
    Escenario {
        claude,
        otro,
        vigentes: vec![v1, v2, v3],
        caducado,
        retirado,
    }
}

#[test]
fn cortar_sin_servidor_retira_los_permisos_vigentes_lo_anota_y_no_pide_confirmacion() {
    let entorno = Aislado::nuevo();
    let esc = escenario_de_corte(&entorno);

    // La entrada estándar queda abierta y sin escribir: si la orden esperase
    // una confirmación, no terminaría.
    let hijo = entorno
        .comando(
            &["agentes", "cortar"],
            &[("MAGI_AGENTE_CLAVE", esc.claude.clave.as_str())],
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("arrancando magi agentes cortar");
    let inicio = Instant::now();
    let salida = esperar_hijo(hijo, Duration::from_secs(30));
    assert!(
        inicio.elapsed() < Duration::from_secs(8),
        "cortar sin servidor es inmediato: {:?}",
        inicio.elapsed()
    );
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    assert_eq!(texto(&salida.stdout), "Cortado: 3 permisos\n");
    assert!(
        texto(&salida.stderr).contains("el servidor no está arrancado"),
        "{}",
        texto(&salida.stderr)
    );

    // Los tres vigentes, retirados por un corte; el caducado sigue sin tocar y
    // el retirado a mano conserva quién lo retiró.
    let filas = entorno.permisos_en_la_base();
    for (id, retirado_en, retirado_por) in &filas {
        if esc.vigentes.contains(id) {
            assert!(retirado_en.is_some(), "permiso {id} sin retirar");
            assert_eq!(retirado_por.as_deref(), Some("corte"), "permiso {id}");
        } else if *id == esc.caducado {
            assert!(retirado_en.is_none(), "el caducado no se toca");
            assert!(retirado_por.is_none());
        } else if *id == esc.retirado {
            assert!(retirado_en.is_some());
            assert_eq!(retirado_por.as_deref(), Some("usuario"), "no se re-retira");
        }
    }
    // Las fichas siguen: cortar solo quita acceso.
    entorno.con_almacen(|almacen| {
        let fichas = almacen.listar_agentes().unwrap();
        assert_eq!(fichas.len(), 2);
        assert!(fichas.iter().all(|ficha| !ficha.esta_retirada()));
    });
    // REGISTRO, con el efecto ya producido.
    let anotado = entorno.registro("agentes_cortados");
    assert_eq!(
        anotado,
        [(
            "3 permisos retirados · sin conexión con el servidor".to_string(),
            "ok".to_string()
        )],
        "{}",
        entorno.registro_entero()
    );
    // La orden de listar ya no ve permisos vigentes.
    let listado = entorno.ejecutar(&["agentes", "--json"]);
    assert_eq!(json_de(&listado)["permisos"], serde_json::json!([]));
    assert_eq!(json_de(&listado)["agentes"].as_array().unwrap().len(), 2);

    // Idempotente: repetirlo no retira nada, no falla y deja su fila.
    let segunda = entorno.ejecutar(&["agentes", "cortar"]);
    assert_eq!(segunda.status.code(), Some(0), "{segunda:?}");
    assert_eq!(texto(&segunda.stdout), "Cortado: 0 permisos\n");
    let anotado = entorno.registro("agentes_cortados");
    assert_eq!(anotado.len(), 2, "{anotado:?}");
    assert_eq!(
        anotado[1].0,
        "0 permisos retirados · sin conexión con el servidor"
    );
    let filas_despues = entorno.permisos_en_la_base();
    assert_eq!(filas, filas_despues, "la segunda vez no cambia nada");

    // Ni la clave ni su huella, en ningún sitio.
    sin_secretos(
        "salida, registro o log",
        &[
            &texto(&salida.stdout),
            &texto(&salida.stderr),
            &entorno.registro_entero(),
            &entorno.logs(),
        ],
        &[&esc.claude, &esc.otro],
        &["192.0.2.1", "usuario"],
    );
}

#[test]
fn cortar_sin_nada_que_retirar_sale_con_cero_y_lo_dice() {
    let entorno = Aislado::nuevo();
    let salida = entorno.ejecutar(&["agentes", "cortar"]);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    assert_eq!(texto(&salida.stdout), "Cortado: 0 permisos\n");
    assert_eq!(entorno.registro("agentes_cortados").len(), 1);
}

#[test]
fn dos_cortes_a_la_vez_retiran_cada_permiso_una_sola_vez() {
    let entorno = Aislado::nuevo();
    let esc = escenario_de_corte(&entorno);
    let lanzar = || {
        entorno
            .comando(&["agentes", "cortar"], &[])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("arrancando magi agentes cortar")
    };
    let (a, b) = (lanzar(), lanzar());
    let salidas = [
        esperar_hijo(a, Duration::from_secs(60)),
        esperar_hijo(b, Duration::from_secs(60)),
    ];
    let mut total = 0;
    for salida in &salidas {
        assert_eq!(salida.status.code(), Some(0), "{salida:?}");
        let linea = texto(&salida.stdout);
        let numero: usize = linea
            .strip_prefix("Cortado: ")
            .and_then(|resto| resto.split(' ').next())
            .and_then(|n| n.parse().ok())
            .unwrap_or_else(|| panic!("línea inesperada: {linea}"));
        total += numero;
    }
    assert_eq!(total, esc.vigentes.len(), "cada permiso, una sola vez");
    assert_eq!(entorno.registro("agentes_cortados").len(), 2);
}

#[test]
fn si_la_base_esta_ocupada_cortar_falla_con_uno_sin_dejar_nada_a_medias() {
    let entorno = Aislado::nuevo();
    let esc = escenario_de_corte(&entorno);
    let antes = entorno.permisos_en_la_base();

    // Otro proceso tiene el cerrojo de escritura más de lo que espera `cortar`.
    let bloqueo = rusqlite::Connection::open(entorno.rutas.base_datos()).unwrap();
    bloqueo.execute_batch("BEGIN IMMEDIATE").unwrap();
    let salida = entorno.ejecutar(&["agentes", "cortar"]);
    assert_eq!(salida.status.code(), Some(1), "{salida:?}");
    let errores = texto(&salida.stderr);
    assert!(
        errores.contains("no se pudieron retirar los permisos"),
        "{errores}"
    );
    // La salida estándar dice lo que falló, no «Cortado: 0 permisos» (que se
    // leería como «no había ninguno vigente» cuando siguen vigentes): quien
    // redirige la de errores también lo ve.
    let salida_estandar = texto(&salida.stdout);
    assert!(
        salida_estandar.starts_with("NO se retiraron los permisos: "),
        "{salida_estandar}"
    );
    assert!(!salida_estandar.contains("Cortado"), "{salida_estandar}");
    assert_eq!(salida_estandar.lines().count(), 1, "{salida_estandar}");
    bloqueo.execute_batch("ROLLBACK").unwrap();
    drop(bloqueo);

    // Nada a medias: ningún permiso se retiró y no hay fila de un efecto que
    // no se produjo.
    assert_eq!(entorno.permisos_en_la_base(), antes);
    assert!(
        entorno.registro("agentes_cortados").is_empty(),
        "{}",
        entorno.registro_entero()
    );

    // Y en cuanto se libera, funciona.
    let salida = entorno.ejecutar(&["agentes", "cortar"]);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    assert_eq!(texto(&salida.stdout), "Cortado: 3 permisos\n");
    assert_eq!(esc.vigentes.len(), 3);
}

/// Regresión (revisión de cierre, cliente[4]): con la base ocupada y un servidor
/// que sí corta, la salida estándar dice primero que NO se retiraron los
/// permisos (como `X` en la vista) y, aparte, lo que se cortó en el servidor.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn con_la_base_ocupada_y_un_servidor_que_corta_la_salida_empieza_por_lo_que_fallo() {
    let entorno = Aislado::nuevo();
    let esc = escenario_de_corte(&entorno);
    let antes = entorno.permisos_en_la_base();
    let _falso = servidor_falso(&entorno, Falso::Hostil);

    let bloqueo = rusqlite::Connection::open(entorno.rutas.base_datos()).unwrap();
    bloqueo.execute_batch("BEGIN IMMEDIATE").unwrap();
    let salida = entorno.ejecutar_async(&["agentes", "cortar"]).await;
    assert_eq!(salida.status.code(), Some(1), "{salida:?}");
    let estandar = texto(&salida.stdout);
    assert!(
        estandar.starts_with("NO se retiraron los permisos: "),
        "{estandar}"
    );
    assert!(
        estandar
            .trim_end()
            .ends_with("· cortado en el servidor: 2 pendientes, 1 en curso"),
        "lo que sí se cortó en el servidor va aparte: {estandar}"
    );
    assert!(!estandar.contains("Cortado: 0 permisos"), "{estandar}");
    bloqueo.execute_batch("ROLLBACK").unwrap();
    drop(bloqueo);
    // Los permisos siguen vigentes: lo que dice la salida es verdad.
    assert_eq!(entorno.permisos_en_la_base(), antes);
    assert_eq!(esc.vigentes.len(), 3);
}

#[test]
fn una_base_de_una_version_mas_nueva_no_se_toca_y_cortar_sale_con_uno() {
    let entorno = Aislado::nuevo();
    entorno.agente("claude", "");
    // Una base de otra versión de MAGI, más nueva que la de este binario.
    {
        let conexion = rusqlite::Connection::open(entorno.rutas.base_datos()).unwrap();
        conexion.pragma_update(None, "user_version", 9999).unwrap();
    }
    for argumentos in [&["agentes"][..], &["agentes", "cortar"][..]] {
        let salida = entorno.ejecutar(argumentos);
        assert_eq!(salida.status.code(), Some(1), "{argumentos:?}: {salida:?}");
    }
    let conexion = rusqlite::Connection::open(entorno.rutas.base_datos()).unwrap();
    let version: i64 = conexion
        .pragma_query_value(None, "user_version", |fila| fila.get(0))
        .unwrap();
    assert_eq!(version, 9999, "no se toca");
}

// -------------------------------------------------------- la estructura clap

#[test]
fn la_estructura_de_la_orden_y_su_ayuda_salen_en_castellano() {
    let entorno = Aislado::nuevo();
    let ayuda = entorno.ejecutar(&["agentes", "--help"]);
    assert_eq!(ayuda.status.code(), Some(0));
    let texto_ayuda = texto(&ayuda.stdout);
    assert!(texto_ayuda.contains("freno de emergencia"), "{texto_ayuda}");
    assert!(texto_ayuda.contains("cortar"), "{texto_ayuda}");
    assert!(texto_ayuda.contains("--json"), "{texto_ayuda}");
    assert!(
        texto_ayuda.contains("nunca la clave") || texto_ayuda.contains("nunca aquí"),
        "{texto_ayuda}"
    );

    let ayuda = entorno.ejecutar(&["agentes", "cortar", "--help"]);
    assert_eq!(ayuda.status.code(), Some(0));
    let texto_ayuda = texto(&ayuda.stdout);
    assert!(
        texto_ayuda.contains("sin pedir confirmación"),
        "{texto_ayuda}"
    );

    // `--json` solo es de la lista: con `cortar` es un error de uso, no se
    // ignora en silencio.
    let salida = entorno.ejecutar(&["agentes", "--json", "cortar"]);
    assert_eq!(salida.status.code(), Some(2), "{salida:?}");
    // Una subórden que no existe tampoco.
    let salida = entorno.ejecutar(&["agentes", "borrar"]);
    assert_eq!(salida.status.code(), Some(2), "{salida:?}");
    // Ninguna de las dos creó nada.
    assert!(!ruta_socket(&entorno).exists());
}

// ------------------------------------------------- servidores falsos del socket

/// Cómo se comporta un servidor falso que escucha en el socket de siempre.
#[derive(Clone)]
enum Falso {
    /// Acepta, lee el saludo y no contesta nunca.
    Mudo,
    /// Saluda con normalidad, lee la orden de cortar y no contesta nunca.
    MudoAlCortar,
    /// Contesta al saludo con `VersionIncompatible` de esa versión y cierra.
    OtraVersion(u64),
    /// Bienvenida con peticiones hostiles (controles, marcas, textos enormes y
    /// de más) y, si le piden cortar, contesta con ruido antes del resultado.
    Hostil,
    /// Bienvenida normal; lee la orden de cortar y cierra sin contestar.
    CierraAlCortar,
    /// Contesta al saludo con una línea mayor que el máximo del protocolo.
    LineaGigante,
    /// Contesta al saludo con algo que no es JSON.
    Basura,
    /// Bienvenida normal y, al cortar, responde con un `Error` de la petición.
    ErrorAlCortar,
}

fn bienvenida_falsa(peticiones: Vec<Value>) -> String {
    serde_json::json!({
        "tipo": "Bienvenida",
        "version": VERSION_PROTOCOLO,
        "version_app": "1.7.0",
        "pid": 4242,
        "cliente_id": 1,
        "clientes": 1,
        "sesiones": [],
        "transferencias": [],
        "tuneles": [],
        "peticiones_agente": peticiones,
    })
    .to_string()
}

fn peticion_falsa(id: u64, resumen: &str, estado: &str) -> Value {
    serde_json::json!({
        "id": id,
        "agente": "cla\u{7}ude",
        "host_id": 1,
        "host": "web\u{1b}[2J-01",
        "herramienta": "ejecutar",
        "nivel": "shell",
        "resumen": resumen,
        "creada_epoca": 1_796_558_000_i64,
        "caduca_epoca": 4_000_000_000_i64,
        "delibera": false,
        "sudo": "no",
        "estado": estado,
    })
}

/// Arranca un servidor falso en el socket del entorno. Atiende todas las
/// conexiones que lleguen, cada una en su tarea.
fn servidor_falso(entorno: &Aislado, modo: Falso) -> tokio::task::JoinHandle<()> {
    std::fs::create_dir_all(&entorno.rutas.runtime).unwrap();
    std::fs::set_permissions(
        &entorno.rutas.runtime,
        std::fs::Permissions::from_mode(0o700),
    )
    .unwrap();
    let escucha = tokio::net::UnixListener::bind(ruta_socket(entorno)).expect("socket falso");
    tokio::spawn(async move {
        loop {
            let Ok((flujo, _)) = escucha.accept().await else {
                return;
            };
            let modo = modo.clone();
            tokio::spawn(async move {
                let (lectura, mut escritura) = flujo.into_split();
                let mut lector = tokio::io::BufReader::new(lectura);
                let mut saludo = String::new();
                if lector.read_line(&mut saludo).await.unwrap_or(0) == 0 {
                    return;
                }
                match modo {
                    Falso::Mudo => {
                        // Sigue abierta, sin decir nada, hasta que el cliente
                        // se rinda.
                        let mut resto = String::new();
                        let _ = tokio::time::timeout(
                            Duration::from_secs(60),
                            lector.read_line(&mut resto),
                        )
                        .await;
                    }
                    Falso::MudoAlCortar => {
                        let linea = format!("{}\n", bienvenida_falsa(Vec::new()));
                        let _ = escritura.write_all(linea.as_bytes()).await;
                        let mut orden = String::new();
                        let _ = lector.read_line(&mut orden).await;
                        let mut resto = String::new();
                        let _ = tokio::time::timeout(
                            Duration::from_secs(60),
                            lector.read_line(&mut resto),
                        )
                        .await;
                    }
                    Falso::OtraVersion(version) => {
                        let linea = format!(
                            "{{\"tipo\":\"VersionIncompatible\",\"version\":{version},\"pid\":4242}}\n"
                        );
                        let _ = escritura.write_all(linea.as_bytes()).await;
                    }
                    Falso::Basura => {
                        let _ = escritura.write_all(b"esto no es json\n").await;
                    }
                    Falso::LineaGigante => {
                        let trozo = vec![b'x'; 64 * 1024];
                        let mut escritos = 0;
                        while escritos < magi::protocolo::LINEA_MAXIMA + 128 * 1024 {
                            if escritura.write_all(&trozo).await.is_err() {
                                break;
                            }
                            escritos += trozo.len();
                        }
                    }
                    Falso::Hostil => {
                        let largo = "A".repeat(100_000);
                        let mut lista: Vec<Value> = vec![
                            peticion_falsa(
                                (1 << 50) + 1,
                                "ls\u{1b}[2J\u{1b}]52;c;AAAA\u{7}\u{202E}evil\u{9b}H",
                                "pendiente",
                            ),
                            peticion_falsa((1 << 50) + 2, &largo, "en_curso"),
                        ];
                        // Muchas más de las que se enseñan.
                        for n in 0..1500_u64 {
                            lista.push(peticion_falsa((1 << 50) + 10 + n, "x", "pendiente"));
                        }
                        let linea = format!("{}\n", bienvenida_falsa(lista));
                        let _ = escritura.write_all(linea.as_bytes()).await;
                        let mut orden = String::new();
                        if lector.read_line(&mut orden).await.unwrap_or(0) > 0 {
                            let id = serde_json::from_str::<Value>(&orden)
                                .ok()
                                .and_then(|valor| valor["peticion_id"].as_u64())
                                .unwrap_or(0);
                            // Ruido antes del resultado de verdad.
                            let respuesta = format!(
                                "no es json\n{{\"tipo\":\"QueNoExiste\"}}\n{{\"tipo\":\"AgentesCortados\",\"peticion_id\":{},\"pendientes\":9,\"en_curso\":9}}\n{{\"tipo\":\"AgentesCortados\",\"peticion_id\":{id},\"pendientes\":2,\"en_curso\":1}}\n",
                                id + 1
                            );
                            let _ = escritura.write_all(respuesta.as_bytes()).await;
                        }
                        let mut resto = String::new();
                        let _ = tokio::time::timeout(
                            Duration::from_secs(10),
                            lector.read_line(&mut resto),
                        )
                        .await;
                    }
                    Falso::CierraAlCortar | Falso::ErrorAlCortar => {
                        let linea = format!("{}\n", bienvenida_falsa(Vec::new()));
                        let _ = escritura.write_all(linea.as_bytes()).await;
                        let mut orden = String::new();
                        if lector.read_line(&mut orden).await.unwrap_or(0) > 0
                            && matches!(modo, Falso::ErrorAlCortar)
                        {
                            let id = serde_json::from_str::<Value>(&orden)
                                .ok()
                                .and_then(|valor| valor["peticion_id"].as_u64())
                                .unwrap_or(0);
                            let respuesta = format!(
                                "{{\"tipo\":\"Error\",\"mensaje\":\"no puedo cortar\\u001b[2J ahora\",\"peticion_id\":{id}}}\n"
                            );
                            let _ = escritura.write_all(respuesta.as_bytes()).await;
                        }
                        // Cierra aquí: el cliente no recibe el resultado de
                        // cortar (o recibe un error y nada más).
                    }
                }
            });
        }
    })
}

// -------------------------------------------- magi agentes, con servidores falsos

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn un_servidor_mudo_hace_salir_con_uno_a_los_cinco_segundos_y_peticiones_null() {
    let entorno = Aislado::nuevo();
    let claude = entorno.agente("claude", "");
    let _falso = servidor_falso(&entorno, Falso::Mudo);

    let inicio = Instant::now();
    let salida = entorno.ejecutar_async(&["agentes", "--json"]).await;
    let tardo = inicio.elapsed();
    assert_eq!(salida.status.code(), Some(1), "{salida:?}");
    assert!(
        tardo >= Duration::from_secs(4) && tardo < Duration::from_secs(15),
        "esperó {tardo:?}: debería ser el plazo de 5 s"
    );
    let valor = json_de(&salida);
    assert!(
        valor["peticiones"].is_null(),
        "no se dice «ninguna»: {valor}"
    );
    assert_eq!(
        valor["agentes"][0]["nombre"], "claude",
        "lo del almacén sale"
    );
    assert!(
        texto(&salida.stderr).contains("no contestó en 5 s"),
        "{}",
        texto(&salida.stderr)
    );
    sin_secretos("la salida", &[&texto(&salida.stdout)], &[&claude], &[]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cortar_con_un_servidor_mudo_retira_los_permisos_lo_dice_y_anota_el_error() {
    let entorno = Aislado::nuevo();
    let esc = escenario_de_corte(&entorno);
    let _falso = servidor_falso(&entorno, Falso::Mudo);

    let inicio = Instant::now();
    let salida = entorno.ejecutar_async(&["agentes", "cortar"]).await;
    let tardo = inicio.elapsed();
    // Los permisos sí se retiraron: el código es 0.
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    assert!(
        tardo >= Duration::from_secs(4) && tardo < Duration::from_secs(15),
        "esperó {tardo:?}"
    );
    assert_eq!(texto(&salida.stdout), "Cortado: 3 permisos\n");
    let errores = texto(&salida.stderr);
    assert!(
        errores.contains("no se pudo cortar en el servidor"),
        "{errores}"
    );
    assert!(errores.contains("no contestó en 5 s"), "{errores}");
    for (id, retirado_en, retirado_por) in entorno.permisos_en_la_base() {
        if esc.vigentes.contains(&id) {
            assert!(retirado_en.is_some());
            assert_eq!(retirado_por.as_deref(), Some("corte"));
        }
    }
    let anotado = entorno.registro("agentes_cortados");
    assert_eq!(anotado.len(), 1, "{anotado:?}");
    assert!(
        anotado[0]
            .0
            .starts_with("3 permisos retirados · el servidor no pudo cortar lo pendiente"),
        "{anotado:?}"
    );
    assert_eq!(anotado[0].1, "error");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn si_el_servidor_recibe_la_orden_y_no_contesta_no_se_afirma_que_se_cortara() {
    let entorno = Aislado::nuevo();
    let esc = escenario_de_corte(&entorno);
    let _falso = servidor_falso(&entorno, Falso::MudoAlCortar);

    let inicio = Instant::now();
    let salida = entorno.ejecutar_async(&["agentes", "cortar"]).await;
    let tardo = inicio.elapsed();
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    assert!(
        tardo >= Duration::from_secs(4) && tardo < Duration::from_secs(15),
        "esperó {tardo:?}"
    );
    // En la salida estándar, solo lo que sí se sabe: los permisos.
    assert_eq!(texto(&salida.stdout), "Cortado: 3 permisos\n");
    let errores = texto(&salida.stderr);
    assert!(
        errores.contains("no se sabe si se cortó lo pendiente y lo que corre"),
        "{errores}"
    );
    for (id, retirado_en, _) in entorno.permisos_en_la_base() {
        if esc.vigentes.contains(&id) {
            assert!(retirado_en.is_some());
        }
    }
    let anotado = entorno.registro("agentes_cortados");
    assert_eq!(anotado.len(), 1, "{anotado:?}");
    assert_eq!(anotado[0].1, "error");
    assert!(
        anotado[0].0.contains("no se sabe si se cortó"),
        "{anotado:?}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn si_se_mata_la_orden_mientras_espera_al_servidor_los_permisos_ya_estaban_retirados() {
    let entorno = Aislado::nuevo();
    let esc = escenario_de_corte(&entorno);
    let _falso = servidor_falso(&entorno, Falso::MudoAlCortar);

    let mut hijo = entorno
        .comando(&["agentes", "cortar"], &[])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("arrancando magi agentes cortar");
    // Los permisos se retiran antes de hablar con el servidor: en cuanto la
    // orden está esperando su respuesta, ya están retirados.
    let fin = Instant::now() + Duration::from_secs(15);
    loop {
        let retirados = entorno
            .permisos_en_la_base()
            .iter()
            .filter(|(id, retirado_en, _)| esc.vigentes.contains(id) && retirado_en.is_some())
            .count();
        if retirados == esc.vigentes.len() {
            break;
        }
        assert!(Instant::now() < fin, "los permisos no se retiraron");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    hijo.kill().expect("matando la orden");
    let _ = hijo.wait();
    for (id, retirado_en, retirado_por) in entorno.permisos_en_la_base() {
        if esc.vigentes.contains(&id) {
            assert!(retirado_en.is_some());
            assert_eq!(retirado_por.as_deref(), Some("corte"));
        }
    }
    // Y la base no quedó rota: la orden siguiente funciona y no retira nada
    // más.
    let salida = entorno.ejecutar(&["agentes", "--json"]);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let valor = json_de(&salida);
    assert_eq!(valor["permisos"], serde_json::json!([]));
    assert_eq!(valor["agentes"].as_array().unwrap().len(), 2);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn un_servidor_de_otra_version_se_explica_y_no_impide_cortar() {
    for (version, instruccion) in [
        (3_u64, "magi servidor parar"),
        (u64::from(VERSION_PROTOCOLO) + 5, "actualiza MAGI"),
    ] {
        let entorno = Aislado::nuevo();
        let esc = escenario_de_corte(&entorno);
        let _falso = servidor_falso(&entorno, Falso::OtraVersion(version));

        let salida = entorno.ejecutar_async(&["agentes", "--json"]).await;
        assert_eq!(salida.status.code(), Some(1), "{salida:?}");
        assert!(json_de(&salida)["peticiones"].is_null());
        let errores = texto(&salida.stderr);
        assert!(
            errores.contains(&format!("versión de protocolo {version}")),
            "{errores}"
        );
        assert!(errores.contains("(pid 4242)"), "{errores}");
        assert!(errores.contains(instruccion), "{errores}");

        let salida = entorno.ejecutar_async(&["agentes", "cortar"]).await;
        assert_eq!(salida.status.code(), Some(0), "{salida:?}");
        assert_eq!(texto(&salida.stdout), "Cortado: 3 permisos\n");
        assert!(
            texto(&salida.stderr).contains(instruccion),
            "{}",
            texto(&salida.stderr)
        );
        for (id, retirado_en, _) in entorno.permisos_en_la_base() {
            if esc.vigentes.contains(&id) {
                assert!(retirado_en.is_some());
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lo_que_manda_un_servidor_roto_no_cuelga_ni_hace_panico_y_no_se_pinta() {
    for modo in [Falso::Basura, Falso::LineaGigante] {
        let entorno = Aislado::nuevo();
        entorno.agente("claude", "");
        let _falso = servidor_falso(&entorno, modo);
        for argumentos in [&["agentes", "--json"][..], &["agentes", "cortar"][..]] {
            let inicio = Instant::now();
            let salida = entorno.ejecutar_async(argumentos).await;
            assert!(
                inicio.elapsed() < Duration::from_secs(15),
                "{argumentos:?} tardó {:?}",
                inicio.elapsed()
            );
            let errores = texto(&salida.stderr);
            assert!(!errores.contains("panicked"), "{errores}");
            assert!(
                errores.contains("respuesta no válida") || errores.contains("no se pudo cortar"),
                "{errores}"
            );
            let esperado = if argumentos[1] == "cortar" { 0 } else { 1 };
            assert_eq!(
                salida.status.code(),
                Some(esperado),
                "{argumentos:?}: {salida:?}"
            );
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn un_servidor_hostil_no_consigue_pintar_controles_ni_pasarse_del_tope() {
    let entorno = Aislado::nuevo();
    let claude = entorno.agente("claude", "");
    let _falso = servidor_falso(&entorno, Falso::Hostil);

    for argumentos in [&["agentes", "--json"][..], &["agentes"][..]] {
        let salida = entorno.ejecutar_async(argumentos).await;
        assert_eq!(salida.status.code(), Some(0), "{salida:?}");
        let todo = texto(&salida.stdout);
        for malo in ['\u{1b}', '\u{7}', '\u{9b}', '\u{202E}'] {
            assert!(!todo.contains(malo), "salió {malo:?}");
        }
        // El texto enorme se recorta, y de las 1502 solo salen las del tope.
        assert!(
            todo.len() < 1024 * 1024,
            "salida desmedida: {} bytes",
            todo.len()
        );
        if argumentos.contains(&"--json") {
            let valor: Value = serde_json::from_str(&todo).unwrap();
            let peticiones = valor["peticiones"].as_array().unwrap();
            assert_eq!(peticiones.len(), 1000);
            assert!(peticiones[1]["resumen"].as_str().unwrap().chars().count() <= 1000);
            assert!(peticiones[0]["host"].as_str().unwrap().contains('\u{FFFD}'));
        }
    }

    // Con ruido y un resultado de otra petición delante, cortar solo hace
    // caso al suyo.
    let salida = entorno.ejecutar_async(&["agentes", "cortar"]).await;
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    assert_eq!(
        texto(&salida.stdout),
        "Cortado: 0 permisos, 2 pendientes, 1 en curso\n"
    );
    let anotado = entorno.registro("agentes_cortados");
    assert_eq!(
        anotado,
        [(
            "0 permisos retirados · 2 pendientes y 1 en curso cortadas".to_string(),
            "ok".to_string()
        )]
    );
    sin_secretos("la salida", &[&entorno.logs()], &[&claude], &[]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn si_el_servidor_se_cierra_a_mitad_del_corte_los_permisos_ya_estan_retirados() {
    for modo in [Falso::CierraAlCortar, Falso::ErrorAlCortar] {
        let entorno = Aislado::nuevo();
        let esc = escenario_de_corte(&entorno);
        let _falso = servidor_falso(&entorno, modo.clone());

        let salida = entorno.ejecutar_async(&["agentes", "cortar"]).await;
        assert_eq!(salida.status.code(), Some(0), "{salida:?}");
        assert_eq!(texto(&salida.stdout), "Cortado: 3 permisos\n");
        let errores = texto(&salida.stderr);
        assert!(!errores.contains('\u{1b}'), "{errores:?}");
        match modo {
            Falso::CierraAlCortar => assert!(
                errores.contains("cerró la conexión sin contestar"),
                "{errores}"
            ),
            _ => assert!(errores.contains("no puedo cortar"), "{errores}"),
        }
        for (id, retirado_en, retirado_por) in entorno.permisos_en_la_base() {
            if esc.vigentes.contains(&id) {
                assert!(retirado_en.is_some(), "permiso {id}");
                assert_eq!(retirado_por.as_deref(), Some("corte"));
            }
        }
        // Se anota con el resultado de error y sin controles.
        let anotado = entorno.registro("agentes_cortados");
        assert_eq!(anotado.len(), 1, "{anotado:?}");
        assert_eq!(anotado[0].1, "error");
        assert!(!anotado[0].0.contains('\u{1b}'), "{:?}", anotado[0].0);
    }
}

// ------------------------------------------ con el servidor de sesiones de verdad

type LectorSesiones = FramedRead<tokio::net::unix::OwnedReadHalf, magi::protocolo::LinesCodec>;

/// Un servidor SSH de pruebas y un servidor de sesiones en proceso sobre el
/// entorno aislado: lo que la orden `magi agentes` ve.
struct Montaje {
    entorno: Aislado,
    puerto_ssh: u16,
    ruta_clave: PathBuf,
    observado: Arc<Observado>,
    _ssh: tokio::task::JoinHandle<()>,
    servidor: Option<tokio::task::JoinHandle<anyhow::Result<()>>>,
}

impl Drop for Montaje {
    fn drop(&mut self) {
        self._ssh.abort();
        if let Some(servidor) = &self.servidor {
            servidor.abort();
        }
        puerta::fijar_gancho_de_pruebas(&self.entorno.rutas, None);
    }
}

impl Montaje {
    async fn nuevo() -> Self {
        let entorno = Aislado::nuevo();
        // Servidor SSH de pruebas, con clave conocida de antemano.
        let clave = ssh_key::PrivateKey::random(
            &mut ssh_key::rand_core::UnwrapErr(ssh_key::getrandom::SysRng),
            ssh_key::Algorithm::Ed25519,
        )
        .unwrap();
        let config_ssh = Arc::new(russh::server::Config {
            auth_rejection_time: Duration::from_millis(1),
            keys: vec![clave.clone()],
            ..Default::default()
        });
        let escucha = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .unwrap();
        let puerto_ssh = escucha.local_addr().unwrap().port();
        let observado = Arc::new(Observado::default());
        let mut servidor_ssh = ServidorSesion {
            sftp: false,
            reenvio: ModoReenvio::Concede,
            estado: Arc::new(Reenvios::default()),
            observado: observado.clone(),
            binarios: None,
            programa_shell: None,
            entorno_extra: Vec::new(),
        };
        let ssh = tokio::spawn(async move {
            let _ =
                russh::server::Server::run_on_socket(&mut servidor_ssh, config_ssh, &escucha).await;
        });

        // Identidad del cliente y huella del host.
        let rutas = entorno.rutas.clone();
        std::fs::create_dir_all(rutas.dir_ssh()).unwrap();
        let clave_cliente = ssh_key::PrivateKey::random(
            &mut ssh_key::rand_core::UnwrapErr(ssh_key::getrandom::SysRng),
            ssh_key::Algorithm::Ed25519,
        )
        .unwrap();
        let ruta_clave = rutas.dir_ssh().join("prueba_cliente");
        std::fs::write(
            &ruta_clave,
            clave_cliente.to_openssh(ssh_key::LineEnding::LF).unwrap(),
        )
        .unwrap();
        std::fs::set_permissions(&ruta_clave, std::fs::Permissions::from_mode(0o600)).unwrap();
        std::fs::write(
            rutas.fichero_known_hosts(),
            format!(
                "[127.0.0.1]:{puerto_ssh} {}\n",
                clave.public_key().to_openssh().unwrap()
            ),
        )
        .unwrap();
        Self {
            entorno,
            puerto_ssh,
            ruta_clave,
            observado,
            _ssh: ssh,
            servidor: None,
        }
    }

    /// Un host contra el servidor SSH de pruebas.
    fn host(&self, nombre: &str) -> i64 {
        self.entorno.host_con_identidad(
            nombre,
            "127.0.0.1",
            self.puerto_ssh,
            "usuario1",
            IdentidadRef::Fichero(self.ruta_clave.display().to_string()),
        )
    }

    /// Arranca el servidor de sesiones en proceso sobre el entorno.
    async fn arrancar_servidor(&mut self) {
        let mut config = Config::default();
        // Que no se apague entre una orden y la siguiente.
        config.servidor.gracia_apagado_seg = 600;
        self.servidor = Some(tokio::spawn(magi::servidor::arrancar(
            self.entorno.rutas.clone(),
            config,
        )));
        comun::esperar_socket(&ruta_socket(&self.entorno)).await;
        // Un tramo corto: las pruebas no esperan 50 s a que una petición
        // quede pendiente.
        puerta::fijar_gancho_de_pruebas(
            &self.entorno.rutas,
            Some(GanchoPruebas {
                tramo: Duration::from_millis(400),
                ..GanchoPruebas::default()
            }),
        );
    }

    /// Cuántas veces ha empezado a ejecutarse en el host de pruebas un comando
    /// que lleva ese trozo.
    fn ejecuciones_con(&self, trozo: &str) -> usize {
        self.observado
            .comandos
            .lock()
            .unwrap()
            .iter()
            .filter(|comando| comando.contains(trozo))
            .count()
    }
}

/// Un cliente de la puerta, como `magi mcp`.
struct Puerta {
    lector: FramedRead<tokio::net::unix::OwnedReadHalf, magi::protocolo::LinesCodec>,
    escritura: tokio::net::unix::OwnedWriteHalf,
    siguiente_id: u64,
}

impl Puerta {
    async fn conectada(rutas: &Rutas, clave: &str) -> Puerta {
        let flujo = UnixStream::connect(puerta::ruta_puerta(rutas))
            .await
            .expect("conectando a la puerta");
        let (lectura, escritura) = flujo.into_split();
        let mut puerta = Puerta {
            lector: FramedRead::new(lectura, magi::protocolo::codec()),
            escritura,
            siguiente_id: 0,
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
        assert!(
            matches!(respuesta, MensajePuertaServidor::Bienvenida { .. }),
            "se esperaba Bienvenida y llegó {respuesta:?}"
        );
        puerta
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

    /// Envía una petición y espera la respuesta que repite su `id`.
    async fn pedir(
        &mut self,
        construir: impl FnOnce(u64) -> MensajePuertaCliente,
    ) -> MensajePuertaServidor {
        self.siguiente_id += 1;
        let id = self.siguiente_id;
        self.enviar(&construir(id)).await;
        loop {
            let mensaje = self.leer().await.expect("la puerta cerró la conexión");
            let de_esta = match &mensaje {
                MensajePuertaServidor::Pendiente { id: otro, .. }
                | MensajePuertaServidor::Resultado { id: otro, .. } => *otro == id,
                MensajePuertaServidor::Error { id: otro, .. } => *otro == Some(id),
                _ => false,
            };
            if de_esta {
                return mensaje;
            }
        }
    }

    /// Una orden libre que queda pendiente de aprobación: devuelve el id de la
    /// petición.
    async fn pendiente(&mut self, orden: &str) -> u64 {
        let orden = orden.to_string();
        let respuesta = self
            .pedir(|id| MensajePuertaCliente::Ejecutar {
                id,
                host: "prueba-1".into(),
                orden: Some(orden),
                argv: None,
                sudo: false,
                plazo_seg: Some(60),
            })
            .await;
        match respuesta {
            MensajePuertaServidor::Pendiente {
                peticion, estado, ..
            } => {
                assert_eq!(estado, EstadoPeticion::Pendiente);
                peticion
            }
            otro => panic!("se esperaba Pendiente y llegó {otro:?}"),
        }
    }

    async fn esperar(&mut self, peticion: u64) -> MensajePuertaServidor {
        self.pedir(|id| MensajePuertaCliente::Esperar { id, peticion })
            .await
    }
}

/// Una ventana de MAGI conectada al socket de siempre, que aprueba.
struct Ventana {
    lector: LectorSesiones,
    escritura: tokio::net::unix::OwnedWriteHalf,
    siguiente: u64,
}

impl Ventana {
    async fn conectar(rutas: &Rutas) -> Ventana {
        let flujo = UnixStream::connect(magi::servidor::ruta_socket(rutas))
            .await
            .expect("conectando la ventana");
        let (lectura, mut escritura) = flujo.into_split();
        comun::enviar_a(
            &mut escritura,
            &MensajeCliente::Hola {
                version: VERSION_PROTOCOLO,
                pid: 44,
                interactiva: false,
            },
        )
        .await;
        let mut lector = FramedRead::new(lectura, magi::protocolo::codec());
        let bienvenida: MensajeServidor = comun::siguiente_framed(&mut lector).await;
        assert!(
            matches!(bienvenida, MensajeServidor::Bienvenida { .. }),
            "{bienvenida:?}"
        );
        Ventana {
            lector,
            escritura,
            siguiente: 1 << 48,
        }
    }

    /// Aprueba una petición y espera el resultado de aprobarla.
    async fn aprobar(&mut self, peticion: u64) -> EstadoPeticion {
        self.siguiente += 1;
        let peticion_id = self.siguiente;
        comun::enviar_a(
            &mut self.escritura,
            &MensajeCliente::ResolverPeticionAgente {
                peticion_id,
                peticion,
                decision: DecisionAgente::Aprobar,
                motivo: None,
                sudo: None,
                deliberacion: None,
                sudo_hasta_fin: false,
            },
        )
        .await;
        let fin = tokio::time::Instant::now() + Duration::from_secs(15);
        loop {
            let restante = fin.saturating_duration_since(tokio::time::Instant::now());
            let mensaje: MensajeServidor =
                tokio::time::timeout(restante, comun::siguiente_framed(&mut self.lector))
                    .await
                    .expect("la ventana no recibió la resolución en 15 s");
            if let MensajeServidor::PeticionAgenteResuelta {
                peticion_id: id,
                resolucion,
                ..
            } = mensaje
            {
                if id == peticion_id {
                    return resolucion.estado;
                }
            }
        }
    }
}

/// Cómo está un proceso que debía haber muerto, para el mensaje de un fallo:
/// su `/proc/<pid>/stat` (estado `Z` es un zombi sin reaper; `S` está vivo, con su
/// padre y su grupo de procesos) y el árbol de procesos del equipo.
fn estado_del_proceso(pid: &str) -> String {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .unwrap_or_else(|e| format!("(sin /proc/{pid}/stat: {e})"));
    let arbol = std::process::Command::new("ps")
        .args(["-eo", "pid,ppid,pgid,sid,stat,args"])
        .output()
        .map(|salida| texto(&salida.stdout))
        .unwrap_or_else(|e| format!("(sin ps: {e})"));
    let relevantes: Vec<&str> = arbol
        .lines()
        .filter(|linea| {
            let linea = linea.trim_start();
            linea.starts_with("PID")
                || linea.starts_with(&format!("{pid} "))
                || ["timeout", "sleep", "agentes", "sh -s", "magi"]
                    .iter()
                    .any(|clave| linea.contains(clave))
        })
        .collect();
    format!("{stat}\n{}", relevantes.join("\n"))
}

/// Espera (con plazo) a que exista un fichero con contenido y lo lee.
async fn leer_cuando_exista(ruta: &Path) -> String {
    let fin = Instant::now() + Duration::from_secs(15);
    loop {
        if let Ok(texto) = std::fs::read_to_string(ruta) {
            if !texto.trim().is_empty() {
                return texto.trim().to_string();
            }
        }
        assert!(Instant::now() < fin, "{} no apareció", ruta.display());
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn con_servidor_y_sin_peticiones_la_lista_sale_vacia_y_no_null() {
    let mut montaje = Montaje::nuevo().await;
    let host = montaje.host("prueba-1");
    let claude = montaje.entorno.agente("claude", "");
    montaje.entorno.permiso(
        claude.id,
        NivelAgente::Shell,
        false,
        &[DestinoPermiso::Host(host)],
        8,
    );
    montaje.arrancar_servidor().await;
    // Ni `magi agentes` ni `cortar` pasan por la puerta de los agentes: sin su
    // socket, con la clave de un agente en el entorno, funcionan igual.
    std::fs::remove_file(puerta::ruta_puerta(&montaje.entorno.rutas)).unwrap();

    let salida = montaje.entorno.ejecutar_async(&["agentes", "--json"]).await;
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let valor = json_de(&salida);
    assert_eq!(valor["peticiones"], serde_json::json!([]), "{valor}");
    assert_eq!(valor["permisos"].as_array().unwrap().len(), 1);
    assert_eq!(texto(&salida.stderr), "");

    let salida = montaje.entorno.ejecutar_async(&["agentes"]).await;
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let tabla = texto(&salida.stdout);
    assert!(tabla.contains("Peticiones: 0"), "{tabla}");
    assert!(!tabla.contains(SIN_SERVIDOR), "{tabla}");

    let salida = montaje.entorno.ejecutar_async(&["agentes", "cortar"]).await;
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    assert_eq!(
        texto(&salida.stdout),
        "Cortado: 1 permiso, 0 pendientes, 0 en curso\n"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn con_peticiones_pendientes_y_en_curso_las_enseña_sin_nada_del_inventario_ni_aprobar() {
    let mut montaje = Montaje::nuevo().await;
    let host = montaje.host("prueba-1");
    let claude = montaje.entorno.agente("claude", "");
    montaje.entorno.permiso(
        claude.id,
        NivelAgente::Shell,
        false,
        &[DestinoPermiso::Host(host)],
        8,
    );
    montaje.arrancar_servidor().await;
    let rutas = montaje.entorno.rutas.clone();
    let mut puerta = Puerta::conectada(&rutas, &claude.clave).await;
    let carpeta = tempfile::tempdir().unwrap();
    let pid = carpeta.path().join("pid");
    let en_curso = puerta
        .pendiente(&format!("echo $$ > '{}'; exec sleep 30", pid.display()))
        .await;
    let pendiente = puerta.pendiente("echo marca-pendiente-$((6*7))").await;
    let mut ventana = Ventana::conectar(&rutas).await;
    assert_eq!(ventana.aprobar(en_curso).await, EstadoPeticion::EnCurso);
    leer_cuando_exista(&pid).await;

    // Con una clave que no vale para nada puesta en el entorno: la orden no va
    // por la puerta y no la usa.
    let salida = montaje.entorno.ejecutar_async(&["agentes", "--json"]).await;
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let bruto = texto(&salida.stdout);
    let valor = json_de(&salida);
    orden_de_claves(
        &bruto,
        "\"peticiones\"",
        &[
            "id",
            "agente",
            "host",
            "herramienta",
            "nivel",
            "estado",
            "resumen",
            "creada_en",
            "caduca_en",
            "delibera",
            "sudo",
        ],
    );
    let peticiones = valor["peticiones"].as_array().unwrap();
    assert_eq!(peticiones.len(), 2, "{bruto}");
    let de = |id: u64| peticiones.iter().find(|fila| fila["id"] == id).unwrap();
    assert_eq!(de(en_curso)["estado"], "en_curso");
    assert_eq!(de(pendiente)["estado"], "pendiente");
    assert_eq!(de(pendiente)["agente"], "claude");
    assert_eq!(de(pendiente)["host"], "prueba-1");
    assert_eq!(de(pendiente)["herramienta"], "ejecutar");
    assert_eq!(de(pendiente)["nivel"], "shell");
    assert_eq!(de(pendiente)["sudo"], "no");
    assert_eq!(de(pendiente)["delibera"], false);
    assert!(
        de(pendiente)["resumen"]
            .as_str()
            .unwrap()
            .contains("marca-pendiente"),
        "{bruto}"
    );
    assert!(
        de(pendiente)["caduca_en"].as_i64().unwrap() > de(pendiente)["creada_en"].as_i64().unwrap()
    );
    // Orden de la más antigua a la más nueva.
    assert_eq!(peticiones[0]["id"], en_curso);

    let tabla = texto(&montaje.entorno.ejecutar_async(&["agentes"]).await.stdout);
    assert!(
        tabla.contains("Peticiones: 2 (1 pendiente, 1 en curso)"),
        "{tabla}"
    );
    assert!(tabla.contains("prueba-1"), "{tabla}");
    assert!(tabla.contains("marca-pendiente"), "{tabla}");
    assert!(tabla.contains(&pendiente.to_string()), "{tabla}");

    // Nada del inventario: ni la dirección, ni el usuario, ni el puerto.
    sin_secretos(
        "la salida",
        &[
            &bruto,
            &tabla,
            &texto(&salida.stderr),
            &montaje.entorno.logs(),
        ],
        &[&claude],
        &["127.0.0.1", "usuario1", &montaje.puerto_ssh.to_string()],
    );
    // Listar no aprueba nada: la pendiente sigue sin ejecutarse.
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(montaje.ejecuciones_con("marca-pendiente"), 0);

    // Al terminar la prueba, que no quede el `sleep` del host.
    let _ = montaje.entorno.ejecutar_async(&["agentes", "cortar"]).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cortar_con_servidor_corta_la_pendiente_y_la_que_corre_y_el_proceso_remoto_desaparece() {
    let mut montaje = Montaje::nuevo().await;
    let host = montaje.host("prueba-1");
    let claude = montaje.entorno.agente("claude", "");
    montaje.entorno.permiso(
        claude.id,
        NivelAgente::Shell,
        false,
        &[DestinoPermiso::Host(host)],
        8,
    );
    montaje.arrancar_servidor().await;
    let rutas = montaje.entorno.rutas.clone();
    let mut puerta = Puerta::conectada(&rutas, &claude.clave).await;

    let carpeta = tempfile::tempdir().unwrap();
    let pid_fichero = carpeta.path().join("pid");
    let larga = puerta
        .pendiente(&format!(
            "echo $$ > '{}'; exec sleep 30",
            pid_fichero.display()
        ))
        .await;
    let pendiente = puerta.pendiente("echo pendiente-cortada").await;
    let mut ventana = Ventana::conectar(&rutas).await;
    assert_eq!(ventana.aprobar(larga).await, EstadoPeticion::EnCurso);
    let pid = leer_cuando_exista(&pid_fichero).await;
    assert!(Path::new(&format!("/proc/{pid}")).exists());

    // Con un hilo de la entrada estándar sin cerrar: no pide confirmación.
    let hijo = montaje
        .entorno
        .comando(
            &["agentes", "cortar"],
            &[("MAGI_AGENTE_CLAVE", claude.clave.as_str())],
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("arrancando magi agentes cortar");
    let salida = tokio::task::spawn_blocking(move || esperar_hijo(hijo, Duration::from_secs(30)))
        .await
        .unwrap();
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    assert_eq!(
        texto(&salida.stdout),
        "Cortado: 1 permiso, 1 pendiente, 1 en curso\n",
        "{}",
        texto(&salida.stderr)
    );
    assert_eq!(texto(&salida.stderr), "");

    // El agente ve las dos cortadas.
    for peticion in [larga, pendiente] {
        match puerta.esperar(peticion).await {
            MensajePuertaServidor::Resultado { estado, datos, .. } => {
                assert_eq!(estado, EstadoPeticion::Cortada);
                assert_eq!(datos["codigo"], "cortada");
            }
            otro => panic!("{otro:?}"),
        }
    }
    // El canal se cerró y el proceso del host ya no está.
    let fin = Instant::now() + Duration::from_secs(10);
    while Path::new(&format!("/proc/{pid}")).exists() {
        assert!(
            Instant::now() < fin,
            "el proceso {pid} sigue vivo tras cortar\n{}",
            estado_del_proceso(&pid)
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(
        montaje.ejecuciones_con("pendiente-cortada"),
        0,
        "lo pendiente no llegó al host"
    );
    // REGISTRO: lo anota la orden, con el efecto.
    let anotado = montaje.entorno.registro("agentes_cortados");
    assert_eq!(
        anotado,
        [(
            "1 permisos retirados · 1 pendientes y 1 en curso cortadas".to_string(),
            "ok".to_string()
        )],
        "{}",
        montaje.entorno.registro_entero()
    );
    for (_, retirado_en, retirado_por) in montaje.entorno.permisos_en_la_base() {
        assert!(retirado_en.is_some());
        assert_eq!(retirado_por.as_deref(), Some("corte"));
    }

    // Lo que llegue después, sin permiso.
    match puerta
        .pedir(|id| MensajePuertaCliente::Ejecutar {
            id,
            host: "prueba-1".into(),
            orden: Some("echo despues".into()),
            argv: None,
            sudo: false,
            plazo_seg: Some(30),
        })
        .await
    {
        MensajePuertaServidor::Error { codigo, .. } => assert_eq!(codigo, CodigoError::SinPermiso),
        otro => panic!("se esperaba sin_permiso y llegó {otro:?}"),
    }
    assert_eq!(montaje.ejecuciones_con("echo despues"), 0);

    // Idempotente: lo segundo no corta nada y no falla.
    let salida = montaje.entorno.ejecutar_async(&["agentes", "cortar"]).await;
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    assert_eq!(
        texto(&salida.stdout),
        "Cortado: 0 permisos, 0 pendientes, 0 en curso\n"
    );
    assert_eq!(montaje.entorno.registro("agentes_cortados").len(), 2);

    // Y la lista ya no ve nada pendiente ni permisos vigentes.
    let salida = montaje.entorno.ejecutar_async(&["agentes", "--json"]).await;
    let valor = json_de(&salida);
    assert_eq!(valor["permisos"], serde_json::json!([]));
    assert_eq!(valor["peticiones"], serde_json::json!([]));

    sin_secretos(
        "registro o log",
        &[&montaje.entorno.registro_entero(), &montaje.entorno.logs()],
        &[&claude],
        &[],
    );
}
