//! Pruebas de `magi agentes` y `magi agentes cortar` (Fase 18, informe §4.5 y
//! §5.5; Fase 18b, §5.5): el binario real contra un entorno aislado.
//!
//! Sin servidor, lo que sale de `magi.db` y de `agentes.clave` (la clave, los
//! modos vigentes y lo que quita `cortar`). Con servidor, contra el servidor de
//! sesiones real en proceso y el servidor SSH de pruebas de `tests/comun` (sin
//! red externa, en `127.0.0.1`), con una petición pendiente, otra en curso y un
//! agente conectado. Con servidores falsos que escuchan en el socket de
//! siempre: uno mudo, uno de otra versión, uno hostil, uno que se cierra a
//! mitad del corte y uno con vías libres (Fase 18b: `LibreAgentes` delante de
//! los conectados y `AgentesCortados.libres`). Los datos son de ejemplo (`web-01`, `192.0.2.x`, el usuario
//! `usuario`) y las claves se generan en cada prueba.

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
use magi::almacen::agentes::{DestinoModo, ModoAgente};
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

    /// La clave de agentes del equipo, como la deja `magi agentes config`: su
    /// fila y `agentes.clave` (600).
    fn clave(&self) -> Sembrado {
        let clave = comun::agentes::sembrar_clave_y_fichero(&self.rutas);
        Sembrado {
            hash: claves::hash_de(&clave),
            prefijo: clave[..claves::LONGITUD_PREFIJO].to_string(),
            clave,
        }
    }

    /// Da un modo (8 h, o 60 min si es libre).
    fn modo(&self, modo: ModoAgente, destinos: &[DestinoModo]) -> i64 {
        comun::agentes::dar_modo(&self.rutas, modo, destinos)
    }

    /// Hace caducar un modo: su caducidad pasa a hace una hora.
    fn caducar(&self, modo_id: i64) {
        let hace_una_hora = (chrono::Local::now() - chrono::TimeDelta::hours(1))
            .format("%Y-%m-%dT%H:%M:%S%:z")
            .to_string();
        self.con_almacen(|almacen| {
            almacen
                .conexion()
                .execute(
                    "UPDATE MODOS_AGENTES SET caduca_en = ?1 WHERE id = ?2",
                    rusqlite::params![hace_una_hora, modo_id],
                )
                .expect("caducando el modo");
        });
    }

    /// Todos los modos: id, `quitado_en` y `quitado_por`.
    fn modos_en_la_base(&self) -> Vec<(i64, Option<String>, Option<String>)> {
        self.con_almacen(|almacen| {
            let mut sentencia = almacen
                .conexion()
                .prepare("SELECT id, quitado_en, quitado_por FROM MODOS_AGENTES ORDER BY id")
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

/// La clave de agentes sembrada: la clave entera (para comprobar que nunca
/// sale), su huella y su prefijo.
struct Sembrado {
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
                "la clave de agentes salió por {donde}: {salida}"
            );
            assert!(
                !salida.contains(&sembrado.hash),
                "la huella de la clave de agentes salió por {donde}: {salida}"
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
fn sin_clave_ni_modos_lo_dice_en_texto_y_en_json_y_no_arranca_ningun_servidor() {
    let entorno = Aislado::nuevo();

    let salida = entorno.ejecutar(&["agentes"]);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let tabla = texto(&salida.stdout);
    assert!(tabla.contains("Clave: sin clave de agentes"), "{tabla}");
    assert!(tabla.contains("magi agentes config claude"), "{tabla}");
    assert!(tabla.contains("Modos vigentes: 0"), "{tabla}");
    assert!(tabla.contains("sin modos vigentes"), "{tabla}");
    assert!(tabla.contains("Vías libres: sin comprobar"), "{tabla}");
    assert!(tabla.contains("Conectados: sin comprobar"), "{tabla}");
    // Sin servidor no es un error: se dice y se sigue.
    assert!(tabla.contains(SIN_SERVIDOR), "{tabla}");
    assert_eq!(texto(&salida.stderr), "", "no es un error");

    let salida = entorno.ejecutar(&["agentes", "--json"]);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let valor = json_de(&salida);
    assert!(valor["clave"]["prefijo"].is_null(), "{valor}");
    assert_eq!(valor["clave"]["fichero"], "falta");
    assert_eq!(
        valor["clave"]["ruta"],
        entorno
            .rutas
            .datos
            .join("agentes.clave")
            .display()
            .to_string()
    );
    assert_eq!(valor["modos"], serde_json::json!([]));
    for campo in ["libres", "conectados", "peticiones"] {
        assert!(
            valor[campo].is_null(),
            "sin servidor no se sabe, y no se dice «ninguna»: {valor}"
        );
    }
    assert_eq!(texto(&salida.stderr), "");
    assert!(
        !ruta_socket(&entorno).exists(),
        "listar nunca arranca un servidor"
    );
}

#[test]
fn con_la_clave_y_los_modos_enseña_lo_vigente_y_nunca_la_clave_ni_su_huella() {
    let entorno = Aislado::nuevo();
    let web = entorno.host("web-01", "192.0.2.10", 2222, "usuario-privado");
    let db = entorno.host("db-01", "192.0.2.11", 2223, "usuario-privado");
    let produccion = entorno.grupo("produccion");
    let clave = entorno.clave();

    // Con aprobación en tres tipos de destino.
    let con_aprobacion = entorno.modo(
        ModoAgente::ConAprobacion,
        &[
            DestinoModo::Host(web),
            DestinoModo::Grupo(produccion),
            DestinoModo::Etiqueta("staging".into()),
        ],
    );
    // Mirar en todos.
    let todos = entorno.modo(ModoAgente::Mirar, &[DestinoModo::Todos]);
    // Uno que caducó: no sale como vigente.
    let caducado = entorno.modo(ModoAgente::Mirar, &[DestinoModo::Host(db)]);
    entorno.caducar(caducado);
    // Uno quitado: tampoco.
    let quitado = entorno.modo(ModoAgente::Mirar, &[DestinoModo::Host(db)]);
    comun::agentes::quitar_modo(&entorno.rutas, quitado);
    // Una vía libre en web-01.
    let libre = entorno.modo(ModoAgente::Libre, &[DestinoModo::Host(web)]);

    // Listar solo lee: ni los modos ni el registro cambian.
    let modos_antes = entorno.modos_en_la_base();
    let registro_antes = entorno.registro_entero();

    // Aunque el entorno lleve la clave (como el de un agente), esta orden no
    // la lee ni la usa.
    let salida = entorno.ejecutar_con(
        &["agentes", "--json"],
        &[("MAGI_AGENTE_CLAVE", clave.clave.as_str())],
    );
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let bruto = texto(&salida.stdout);
    let valor = json_de(&salida);

    // Los campos, y su orden, son los documentados.
    orden_de_claves(
        &bruto,
        "{",
        &["clave", "modos", "libres", "conectados", "peticiones"],
    );
    orden_de_claves(
        &bruto,
        "\"clave\"",
        &[
            "prefijo",
            "ruta",
            "fichero",
            "motivo",
            "creada_en",
            "cambiada_en",
        ],
    );
    orden_de_claves(
        &bruto,
        "\"modos\"",
        &[
            "id",
            "modo",
            "destinos",
            "tipo",
            "nombre",
            "caduca_en",
            "falta_seg",
        ],
    );

    assert_eq!(valor["clave"]["prefijo"], clave.prefijo);
    assert_eq!(valor["clave"]["fichero"], "bien");
    assert!(valor["clave"]["motivo"].is_null());
    assert!(valor["clave"]["creada_en"].as_i64().unwrap() > 0);
    assert!(valor["clave"]["cambiada_en"].as_i64().unwrap() > 0);
    assert_eq!(valor["clave"].as_object().unwrap().len(), 6);

    // Solo los tres vigentes: ni el caducado ni el quitado.
    let modos = valor["modos"].as_array().unwrap();
    let ids: Vec<i64> = modos.iter().map(|m| m["id"].as_i64().unwrap()).collect();
    assert_eq!(ids, [con_aprobacion, todos, libre], "{bruto}");
    assert_eq!(modos[0]["modo"], "con_aprobacion");
    assert_eq!(
        modos[0]["destinos"],
        serde_json::json!([
            {"tipo": "host", "nombre": "web-01"},
            {"tipo": "grupo", "nombre": "produccion"},
            {"tipo": "etiqueta", "nombre": "staging"},
        ])
    );
    let falta = modos[0]["falta_seg"].as_i64().unwrap();
    assert!(
        (7 * 3600 + 59 * 60..=8 * 3600).contains(&falta),
        "faltan unas 8 h: {falta}"
    );
    assert_eq!(modos[1]["modo"], "mirar");
    assert_eq!(
        modos[1]["destinos"],
        serde_json::json!([{"tipo": "todos", "nombre": null}])
    );
    assert_eq!(modos[2]["modo"], "libre");
    let falta = modos[2]["falta_seg"].as_i64().unwrap();
    assert!((59 * 60..=3600).contains(&falta), "una hora: {falta}");
    for modo in modos {
        assert_eq!(modo.as_object().unwrap().len(), 5, "{modo}");
    }
    for campo in ["libres", "conectados", "peticiones"] {
        assert!(valor[campo].is_null(), "{campo}: {valor}");
    }

    // El texto, para la persona.
    let salida_texto =
        entorno.ejecutar_con(&["agentes"], &[("MAGI_AGENTE_CLAVE", clave.clave.as_str())]);
    assert_eq!(salida_texto.status.code(), Some(0), "{salida_texto:?}");
    let tabla = texto(&salida_texto.stdout);
    assert!(
        tabla.contains(&format!(
            "Clave: {}… (la de todos tus agentes",
            clave.prefijo
        )),
        "{tabla}"
    );
    assert!(tabla.contains("Modos vigentes: 3"), "{tabla}");
    assert!(
        tabla.contains("web-01, grupo produccion, etiq. staging"),
        "{tabla}"
    );
    assert!(tabla.contains("todos los hosts"), "{tabla}");
    assert!(tabla.contains("con aprobación"), "{tabla}");
    assert!(tabla.contains("libre"), "{tabla}");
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
        &[&clave],
        &["192.0.2.1", "usuario-privado", "2222", "2223"],
    );
    assert!(
        !ruta_socket(&entorno).exists(),
        "listar nunca arranca un servidor"
    );
    assert_eq!(entorno.modos_en_la_base(), modos_antes);
    assert_eq!(entorno.registro_entero(), registro_antes);
}

#[test]
fn un_fichero_de_la_clave_que_no_esta_bien_se_dice_con_su_motivo() {
    let entorno = Aislado::nuevo();
    let clave = entorno.clave();
    let ruta = entorno.rutas.datos.join("agentes.clave");

    std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o644)).unwrap();
    let salida = entorno.ejecutar(&["agentes", "--json"]);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let valor = json_de(&salida);
    assert_eq!(valor["clave"]["prefijo"], clave.prefijo);
    assert_eq!(valor["clave"]["fichero"], "no_seguro");
    assert!(
        valor["clave"]["motivo"]
            .as_str()
            .unwrap()
            .contains("debe ser 600"),
        "{valor}"
    );
    let tabla = texto(&entorno.ejecutar(&["agentes"]).stdout);
    assert!(tabla.contains("debe ser 600"), "{tabla}");
    assert!(tabla.contains("--rehacer"), "{tabla}");

    std::fs::remove_file(&ruta).unwrap();
    let valor = json_de(&entorno.ejecutar(&["agentes", "--json"]));
    assert_eq!(valor["clave"]["fichero"], "falta");
    assert!(valor["clave"]["motivo"].is_null());

    let otra = claves::generar().unwrap();
    std::fs::write(&ruta, format!("{}\n", otra.clave.as_str())).unwrap();
    std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o600)).unwrap();
    let salida = entorno.ejecutar(&["agentes", "--json"]);
    let valor = json_de(&salida);
    assert_eq!(valor["clave"]["fichero"], "no_coincide");
    assert!(!texto(&salida.stdout).contains(otra.clave.as_str()));
}

#[test]
fn lo_que_trae_la_base_se_sanea_antes_de_pintarse() {
    let entorno = Aislado::nuevo();
    let web = entorno.host("web-01", "192.0.2.10", 22, "usuario");
    entorno.clave();
    entorno.modo(ModoAgente::Mirar, &[DestinoModo::Host(web)]);
    // Otro proceso (o una mano) ha escrito esto en la base.
    entorno.con_almacen(|almacen| {
        almacen
            .conexion()
            .execute(
                "UPDATE HOSTS SET nombre = ?1 WHERE id = ?2",
                rusqlite::params!["web\u{1b}[31m-01\u{9b}2J\u{202E}", web],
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
    entorno.clave();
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
    assert!(texto(&salida.stdout).starts_with("Cortado: 0 modos"));
}

// --------------------------------------------------- magi agentes cortar, sin servidor

/// La clave, tres modos vigentes (uno libre), uno caducado y uno quitado a mano.
struct Escenario {
    clave: Sembrado,
    vigentes: Vec<i64>,
    caducado: i64,
    quitado: i64,
}

fn escenario_de_corte(entorno: &Aislado) -> Escenario {
    let web = entorno.host("web-01", "192.0.2.10", 22, "usuario");
    let db = entorno.host("db-01", "192.0.2.11", 22, "usuario");
    let clave = entorno.clave();
    let v1 = entorno.modo(ModoAgente::ConAprobacion, &[DestinoModo::Host(web)]);
    let v2 = entorno.modo(ModoAgente::Mirar, &[DestinoModo::Host(db)]);
    let v3 = entorno.modo(ModoAgente::Libre, &[DestinoModo::Etiqueta("prod".into())]);
    let caducado = entorno.modo(ModoAgente::Mirar, &[DestinoModo::Host(web)]);
    entorno.caducar(caducado);
    let quitado = entorno.modo(ModoAgente::Mirar, &[DestinoModo::Host(db)]);
    comun::agentes::quitar_modo(&entorno.rutas, quitado);
    Escenario {
        clave,
        vigentes: vec![v1, v2, v3],
        caducado,
        quitado,
    }
}

#[test]
fn cortar_sin_servidor_quita_los_modos_vigentes_lo_anota_y_no_pide_confirmacion() {
    let entorno = Aislado::nuevo();
    let esc = escenario_de_corte(&entorno);

    // La entrada estándar queda abierta y sin escribir: si la orden esperase
    // una confirmación, no terminaría.
    let hijo = entorno
        .comando(
            &["agentes", "cortar"],
            &[("MAGI_AGENTE_CLAVE", esc.clave.clave.as_str())],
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
    assert_eq!(texto(&salida.stdout), "Cortado: 3 modos (1 vía libre)\n");
    assert!(
        texto(&salida.stderr).contains("el servidor no está arrancado"),
        "{}",
        texto(&salida.stderr)
    );

    // Los tres vigentes, quitados por un corte; el caducado sigue sin tocar y
    // el quitado a mano conserva quién lo quitó.
    let filas = entorno.modos_en_la_base();
    for (id, quitado_en, quitado_por) in &filas {
        if esc.vigentes.contains(id) {
            assert!(quitado_en.is_some(), "modo {id} sin quitar");
            assert_eq!(quitado_por.as_deref(), Some("corte"), "modo {id}");
        } else if *id == esc.caducado {
            assert!(quitado_en.is_none(), "el caducado no se toca");
            assert!(quitado_por.is_none());
        } else if *id == esc.quitado {
            assert!(quitado_en.is_some());
            assert_eq!(quitado_por.as_deref(), Some("usuario"), "no se re-quita");
        }
    }
    // La clave sigue: cortar solo quita acceso.
    entorno.con_almacen(|almacen| {
        let guardada = almacen.clave_agentes().unwrap().expect("la clave sigue");
        assert_eq!(guardada.clave_hash, esc.clave.hash);
    });
    // REGISTRO, con el efecto ya producido.
    let anotado = entorno.registro("agentes_cortados");
    assert_eq!(
        anotado,
        [(
            "3 modos (1 vía libre) quitados · sin conexión con el servidor".to_string(),
            "ok".to_string()
        )],
        "{}",
        entorno.registro_entero()
    );
    // La orden de listar ya no ve modos vigentes.
    let listado = entorno.ejecutar(&["agentes", "--json"]);
    assert_eq!(json_de(&listado)["modos"], serde_json::json!([]));

    // Idempotente: repetirlo no quita nada, no falla y deja su fila.
    let segunda = entorno.ejecutar(&["agentes", "cortar"]);
    assert_eq!(segunda.status.code(), Some(0), "{segunda:?}");
    assert_eq!(texto(&segunda.stdout), "Cortado: 0 modos\n");
    let anotado = entorno.registro("agentes_cortados");
    assert_eq!(anotado.len(), 2, "{anotado:?}");
    assert_eq!(
        anotado[1].0,
        "0 modos quitados · sin conexión con el servidor"
    );
    assert_eq!(
        filas,
        entorno.modos_en_la_base(),
        "la segunda vez no cambia nada"
    );

    // Ni la clave ni su huella, en ningún sitio.
    sin_secretos(
        "salida, registro o log",
        &[
            &texto(&salida.stdout),
            &texto(&salida.stderr),
            &entorno.registro_entero(),
            &entorno.logs(),
        ],
        &[&esc.clave],
        &["192.0.2.1", "usuario"],
    );
}

/// Regresión (revisión del Sprint 1 de la 18b): el informe (§3, Registro) pide
/// `modo_agentes_quitado` con el modo y por qué; un corte solo anotaba
/// `agentes_cortados` con el recuento, y no se sabía qué acceso tenía el
/// agente. Ahora va una fila por modo quitado, con sus destinos y «corte»,
/// como la de `x` en la vista.
#[test]
fn cortar_anota_cada_modo_quitado_con_sus_destinos_y_el_motivo_corte() {
    let entorno = Aislado::nuevo();
    let esc = escenario_de_corte(&entorno);
    let salida = entorno.ejecutar(&["agentes", "cortar"]);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let ok = |detalle: &str| (detalle.to_string(), "ok".to_string());
    // Uno por vigente, en orden; ni el caducado ni el quitado a mano.
    assert_eq!(
        entorno.registro("modo_agentes_quitado"),
        [
            ok("con_aprobacion · web-01 · corte"),
            ok("mirar · db-01 · corte"),
            ok("libre · etiqueta prod · corte"),
        ],
        "{}",
        entorno.registro_entero()
    );
    assert_eq!(entorno.registro("agentes_cortados").len(), 1);
    // Sin direcciones ni usuarios, solo los nombres del inventario.
    sin_secretos(
        "el registro",
        &[&entorno.registro_entero()],
        &[&esc.clave],
        &["192.0.2.1", "usuario"],
    );

    // Repetirlo no quita nada ni anota ningún modo.
    let segunda = entorno.ejecutar(&["agentes", "cortar"]);
    assert_eq!(segunda.status.code(), Some(0), "{segunda:?}");
    assert_eq!(entorno.registro("modo_agentes_quitado").len(), 3);
    assert_eq!(entorno.registro("agentes_cortados").len(), 2);
}

#[test]
fn cortar_sin_nada_que_quitar_sale_con_cero_y_lo_dice() {
    let entorno = Aislado::nuevo();
    let salida = entorno.ejecutar(&["agentes", "cortar"]);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    assert_eq!(texto(&salida.stdout), "Cortado: 0 modos\n");
    assert_eq!(entorno.registro("agentes_cortados").len(), 1);
}

#[test]
fn dos_cortes_a_la_vez_quitan_cada_modo_una_sola_vez() {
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
    assert_eq!(total, esc.vigentes.len(), "cada modo, una sola vez");
    assert_eq!(entorno.registro("agentes_cortados").len(), 2);
}

#[test]
fn si_la_base_esta_ocupada_cortar_falla_con_uno_sin_dejar_nada_a_medias() {
    let entorno = Aislado::nuevo();
    let esc = escenario_de_corte(&entorno);
    let antes = entorno.modos_en_la_base();

    // Otro proceso tiene el cerrojo de escritura más de lo que espera `cortar`.
    let bloqueo = rusqlite::Connection::open(entorno.rutas.base_datos()).unwrap();
    bloqueo.execute_batch("BEGIN IMMEDIATE").unwrap();
    let salida = entorno.ejecutar(&["agentes", "cortar"]);
    assert_eq!(salida.status.code(), Some(1), "{salida:?}");
    let errores = texto(&salida.stderr);
    assert!(
        errores.contains("no se pudieron quitar los modos"),
        "{errores}"
    );
    // La salida estándar dice lo que falló, no «Cortado: 0 modos» (que se
    // leería como «no había ninguno vigente» cuando siguen vigentes).
    let salida_estandar = texto(&salida.stdout);
    assert!(
        salida_estandar.starts_with("NO se quitaron los modos: "),
        "{salida_estandar}"
    );
    assert!(!salida_estandar.contains("Cortado"), "{salida_estandar}");
    assert_eq!(salida_estandar.lines().count(), 1, "{salida_estandar}");
    bloqueo.execute_batch("ROLLBACK").unwrap();
    drop(bloqueo);

    // Nada a medias: ningún modo se quitó y no hay fila de un efecto que no se
    // produjo.
    assert_eq!(entorno.modos_en_la_base(), antes);
    assert!(
        entorno.registro("agentes_cortados").is_empty(),
        "{}",
        entorno.registro_entero()
    );

    // Y en cuanto se libera, funciona.
    let salida = entorno.ejecutar(&["agentes", "cortar"]);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    assert_eq!(texto(&salida.stdout), "Cortado: 3 modos (1 vía libre)\n");
    assert_eq!(esc.vigentes.len(), 3);
}

/// Regresión (revisión de cierre de la F18, cliente[4]): con la base ocupada y
/// un servidor que sí corta, la salida estándar dice primero que NO se quitaron
/// los modos (como `X` en la vista) y, aparte, lo que se cortó en el servidor.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn con_la_base_ocupada_y_un_servidor_que_corta_la_salida_empieza_por_lo_que_fallo() {
    let entorno = Aislado::nuevo();
    let esc = escenario_de_corte(&entorno);
    let antes = entorno.modos_en_la_base();
    let _falso = servidor_falso(&entorno, Falso::Hostil);

    let bloqueo = rusqlite::Connection::open(entorno.rutas.base_datos()).unwrap();
    bloqueo.execute_batch("BEGIN IMMEDIATE").unwrap();
    let salida = entorno.ejecutar_async(&["agentes", "cortar"]).await;
    assert_eq!(salida.status.code(), Some(1), "{salida:?}");
    let estandar = texto(&salida.stdout);
    assert!(
        estandar.starts_with("NO se quitaron los modos: "),
        "{estandar}"
    );
    assert!(
        estandar
            .trim_end()
            .ends_with("· cortado en el servidor: 2 pendientes, 1 en curso"),
        "lo que sí se cortó en el servidor va aparte: {estandar}"
    );
    assert!(!estandar.contains("Cortado: 0 modos"), "{estandar}");
    bloqueo.execute_batch("ROLLBACK").unwrap();
    drop(bloqueo);
    // Los modos siguen vigentes: lo que dice la salida es verdad.
    assert_eq!(entorno.modos_en_la_base(), antes);
    assert_eq!(esc.vigentes.len(), 3);
}

#[test]
fn una_base_de_una_version_mas_nueva_no_se_toca_y_cortar_sale_con_uno() {
    let entorno = Aislado::nuevo();
    entorno.clave();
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
    // Con los blancos (y los saltos de línea del ajuste de clap) como un solo
    // espacio, para buscar frases enteras.
    let plano = |salida: &Output| {
        texto(&salida.stdout)
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    };
    let ayuda = entorno.ejecutar(&["agentes", "--help"]);
    assert_eq!(ayuda.status.code(), Some(0));
    let texto_ayuda = plano(&ayuda);
    for debe in [
        "freno de emergencia",
        "cortar",
        "config",
        "--json",
        "modos vigentes",
        "vías libres",
        "conectados",
        "nunca la clave",
    ] {
        assert!(
            texto_ayuda.contains(debe),
            "falta «{debe}» en {texto_ayuda}"
        );
    }

    let ayuda = entorno.ejecutar(&["agentes", "cortar", "--help"]);
    assert_eq!(ayuda.status.code(), Some(0));
    let texto_ayuda = plano(&ayuda);
    for debe in ["sin pedir confirmación", "también los libres", "Cortado: 2"] {
        assert!(
            texto_ayuda.contains(debe),
            "falta «{debe}» en {texto_ayuda}"
        );
    }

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
    /// de más), conectados hostiles y, si le piden cortar, contesta con ruido
    /// antes del resultado.
    Hostil,
    /// Bienvenida normal; lee la orden de cortar y cierra sin contestar.
    CierraAlCortar,
    /// Contesta al saludo con una línea mayor que el máximo del protocolo.
    LineaGigante,
    /// Contesta al saludo con algo que no es JSON.
    Basura,
    /// Bienvenida normal y, al cortar, responde con un `Error` de la petición.
    ErrorAlCortar,
    /// Bienvenida, `LibreAgentes` con dos hosts (uno con un nombre hostil y
    /// uno suspendido) y `AgentesConectados` vacía, como el servidor con vías
    /// libres; al cortar, cierra una vía libre (`libres: 1`).
    ConLibres,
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
        "modo": "con_aprobacion",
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
                        // Ruido y, detrás, los conectados (hostiles y de más).
                        let mut conectados: Vec<Value> = vec![serde_json::json!({
                            "puerta_id": 1,
                            "nombre": "ma\u{1b}]52;c;AAAA\u{7}\u{202E}lo",
                            "cliente": "mcp",
                            "pid": 4242,
                            "desde_epoca": 1_796_558_000_i64,
                            "ultima_llamada_epoca": null,
                            "peticiones_vivas": 1,
                        })];
                        for n in 0..1500_u32 {
                            conectados.push(serde_json::json!({
                                "puerta_id": n + 2,
                                "nombre": "x",
                                "cliente": "cli",
                                "desde_epoca": 1_796_558_001_i64,
                                "peticiones_vivas": 0,
                            }));
                        }
                        let linea = format!(
                            "{{\"tipo\":\"QueNoExiste\"}}\n{}\n",
                            serde_json::json!({"tipo": "AgentesConectados", "lista": conectados})
                        );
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
                    Falso::ConLibres => {
                        let hasta = chrono::Utc::now().timestamp() + 42 * 60;
                        let libre = |host_id: i64, host: &str, estado: &str, sudo: &str| {
                            serde_json::json!({
                                "modo_id": 7,
                                "host_id": host_id,
                                "host": host,
                                "hasta_epoca": hasta,
                                "estado": estado,
                                "preparado": true,
                                "sudo": sudo,
                                "avisos": ["grupo docker: con vía libre puede ser root"],
                                "agentes": ["claude"],
                            })
                        };
                        let lineas = format!(
                            "{}\n{}\n{}\n",
                            bienvenida_falsa(Vec::new()),
                            serde_json::json!({
                                "tipo": "LibreAgentes",
                                "lista": [
                                    libre(1, "web-01", "abierta", "permitido"),
                                    libre(2, "app\u{1b}[2J-01\u{202E}", "suspendida", "pide_permiso"),
                                ],
                            }),
                            serde_json::json!({"tipo": "AgentesConectados", "lista": []}),
                        );
                        let _ = escritura.write_all(lineas.as_bytes()).await;
                        let mut orden = String::new();
                        if lector.read_line(&mut orden).await.unwrap_or(0) > 0 {
                            let id = serde_json::from_str::<Value>(&orden)
                                .ok()
                                .and_then(|valor| valor["peticion_id"].as_u64())
                                .unwrap_or(0);
                            let respuesta = format!(
                                "{{\"tipo\":\"AgentesCortados\",\"peticion_id\":{id},\"pendientes\":0,\"en_curso\":1,\"libres\":1}}\n"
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
async fn un_servidor_mudo_hace_salir_con_uno_a_los_cinco_segundos_y_lo_del_servidor_null() {
    let entorno = Aislado::nuevo();
    let clave = entorno.clave();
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
    for campo in ["libres", "conectados", "peticiones"] {
        assert!(valor[campo].is_null(), "no se dice «ninguna»: {valor}");
    }
    assert_eq!(
        valor["clave"]["prefijo"], clave.prefijo,
        "lo del almacén sale"
    );
    assert!(
        texto(&salida.stderr).contains("no contestó en 5 s"),
        "{}",
        texto(&salida.stderr)
    );
    sin_secretos("la salida", &[&texto(&salida.stdout)], &[&clave], &[]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cortar_con_un_servidor_mudo_quita_los_modos_lo_dice_y_anota_el_error() {
    let entorno = Aislado::nuevo();
    let esc = escenario_de_corte(&entorno);
    let _falso = servidor_falso(&entorno, Falso::Mudo);

    let inicio = Instant::now();
    let salida = entorno.ejecutar_async(&["agentes", "cortar"]).await;
    let tardo = inicio.elapsed();
    // Los modos sí se quitaron: el código es 0.
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    assert!(
        tardo >= Duration::from_secs(4) && tardo < Duration::from_secs(15),
        "esperó {tardo:?}"
    );
    assert_eq!(texto(&salida.stdout), "Cortado: 3 modos (1 vía libre)\n");
    let errores = texto(&salida.stderr);
    assert!(
        errores.contains("no se pudo cortar en el servidor"),
        "{errores}"
    );
    assert!(errores.contains("no contestó en 5 s"), "{errores}");
    for (id, quitado_en, quitado_por) in entorno.modos_en_la_base() {
        if esc.vigentes.contains(&id) {
            assert!(quitado_en.is_some());
            assert_eq!(quitado_por.as_deref(), Some("corte"));
        }
    }
    let anotado = entorno.registro("agentes_cortados");
    assert_eq!(anotado.len(), 1, "{anotado:?}");
    assert!(
        anotado[0].0.starts_with(
            "3 modos (1 vía libre) quitados · el servidor no pudo cortar lo pendiente"
        ),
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
    // En la salida estándar, solo lo que sí se sabe: los modos.
    assert_eq!(texto(&salida.stdout), "Cortado: 3 modos (1 vía libre)\n");
    let errores = texto(&salida.stderr);
    assert!(
        errores.contains("no se sabe si se cortó lo pendiente y lo que corre"),
        "{errores}"
    );
    for (id, quitado_en, _) in entorno.modos_en_la_base() {
        if esc.vigentes.contains(&id) {
            assert!(quitado_en.is_some());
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
async fn si_se_mata_la_orden_mientras_espera_al_servidor_los_modos_ya_estaban_quitados() {
    let entorno = Aislado::nuevo();
    let esc = escenario_de_corte(&entorno);
    let _falso = servidor_falso(&entorno, Falso::MudoAlCortar);

    let mut hijo = entorno
        .comando(&["agentes", "cortar"], &[])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("arrancando magi agentes cortar");
    // Los modos se quitan antes de hablar con el servidor: en cuanto la orden
    // está esperando su respuesta, ya están quitados.
    let fin = Instant::now() + Duration::from_secs(15);
    loop {
        let quitados = entorno
            .modos_en_la_base()
            .iter()
            .filter(|(id, quitado_en, _)| esc.vigentes.contains(id) && quitado_en.is_some())
            .count();
        if quitados == esc.vigentes.len() {
            break;
        }
        assert!(Instant::now() < fin, "los modos no se quitaron");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    hijo.kill().expect("matando la orden");
    let _ = hijo.wait();
    for (id, quitado_en, quitado_por) in entorno.modos_en_la_base() {
        if esc.vigentes.contains(&id) {
            assert!(quitado_en.is_some());
            assert_eq!(quitado_por.as_deref(), Some("corte"));
        }
    }
    // Y la base no quedó rota: la orden siguiente funciona.
    let salida = entorno.ejecutar(&["agentes", "--json"]);
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    assert_eq!(json_de(&salida)["modos"], serde_json::json!([]));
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
        assert_eq!(texto(&salida.stdout), "Cortado: 3 modos (1 vía libre)\n");
        assert!(
            texto(&salida.stderr).contains(instruccion),
            "{}",
            texto(&salida.stderr)
        );
        for (id, quitado_en, _) in entorno.modos_en_la_base() {
            if esc.vigentes.contains(&id) {
                assert!(quitado_en.is_some());
            }
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn lo_que_manda_un_servidor_roto_no_cuelga_ni_hace_panico_y_no_se_pinta() {
    for modo in [Falso::Basura, Falso::LineaGigante] {
        let entorno = Aislado::nuevo();
        entorno.clave();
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
    let clave = entorno.clave();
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
            assert_eq!(peticiones[0]["modo"], "con_aprobacion");
            // Los conectados llegaron detrás del ruido, saneados y con tope.
            let conectados = valor["conectados"].as_array().unwrap();
            assert_eq!(conectados.len(), 1000);
            assert!(conectados[0]["nombre"]
                .as_str()
                .unwrap()
                .contains('\u{FFFD}'));
        }
    }

    // Con ruido y un resultado de otra petición delante, cortar solo hace
    // caso al suyo.
    let salida = entorno.ejecutar_async(&["agentes", "cortar"]).await;
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    assert_eq!(
        texto(&salida.stdout),
        "Cortado: 0 modos, 2 pendientes, 1 en curso\n"
    );
    let anotado = entorno.registro("agentes_cortados");
    assert_eq!(
        anotado,
        [(
            "0 modos quitados · 2 pendientes y 1 en curso cortadas".to_string(),
            "ok".to_string()
        )]
    );
    sin_secretos("la salida", &[&entorno.logs()], &[&clave], &[]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn magi_agentes_enseña_las_vias_libres_con_su_sudo_en_texto_y_en_json() {
    let entorno = Aislado::nuevo();
    let clave = entorno.clave();
    let _falso = servidor_falso(&entorno, Falso::ConLibres);

    let salida = entorno.ejecutar_async(&["agentes", "--json"]).await;
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let bruto = texto(&salida.stdout);
    let valor = json_de(&salida);
    let libres = valor["libres"].as_array().expect("las vías libres");
    assert_eq!(libres.len(), 2, "{valor}");
    // Cinco campos, en su orden (contrato del JSON).
    assert_eq!(libres[0].as_object().unwrap().len(), 5, "{valor}");
    orden_de_claves(
        &bruto,
        "\"libres\"",
        &["modo_id", "host", "hasta", "estado", "sudo"],
    );
    assert_eq!(libres[0]["modo_id"], 7);
    assert_eq!(libres[0]["host"], "web-01");
    assert_eq!(libres[0]["estado"], "abierta");
    assert_eq!(libres[0]["sudo"], "permitido");
    let falta = libres[0]["hasta"].as_i64().unwrap() - chrono::Utc::now().timestamp();
    assert!((40 * 60..=42 * 60).contains(&falta), "{falta}");
    assert_eq!(libres[1]["estado"], "suspendida");
    assert_eq!(libres[1]["sudo"], "pide_permiso");
    assert!(libres[1]["host"].as_str().unwrap().contains('\u{FFFD}'));
    // Llegó la lista de los conectados (vacía) detrás: se sabe que no hay.
    assert_eq!(valor["conectados"], serde_json::json!([]));

    let salida = entorno.ejecutar_async(&["agentes"]).await;
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let tabla = texto(&salida.stdout);
    for esperado in [
        "Vías libres: 2",
        "HOST",
        "ACABA",
        "SUDO",
        "web-01",
        "permitido hasta el final",
        "suspendida",
        "pide permiso",
    ] {
        assert!(tabla.contains(esperado), "falta «{esperado}»:\n{tabla}");
    }
    for malo in ['\u{1b}', '\u{202E}'] {
        assert!(!tabla.contains(malo), "salió {malo:?}:\n{tabla}");
    }
    sin_secretos("la salida", &[&tabla, &bruto], &[&clave], &[]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cortar_con_vias_libres_las_cuenta_y_anota_las_que_cerro_el_servidor() {
    let entorno = Aislado::nuevo();
    let esc = escenario_de_corte(&entorno);
    let _falso = servidor_falso(&entorno, Falso::ConLibres);

    let salida = entorno.ejecutar_async(&["agentes", "cortar"]).await;
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    // El del informe (§5.5): los modos quitados, con los libres entre
    // paréntesis, y lo que cortó el servidor.
    assert_eq!(
        texto(&salida.stdout),
        "Cortado: 3 modos (1 vía libre), 0 pendientes, 1 en curso\n"
    );
    for (id, quitado_en, quitado_por) in entorno.modos_en_la_base() {
        if esc.vigentes.contains(&id) {
            assert!(quitado_en.is_some(), "modo {id}");
            assert_eq!(quitado_por.as_deref(), Some("corte"));
        }
    }
    // REGISTRO anota además la vía libre que cerró el servidor (con su
    // resumen, que es cosa del servidor).
    assert_eq!(
        entorno.registro("agentes_cortados"),
        [(
            "3 modos (1 vía libre) quitados · 0 pendientes y 1 en curso cortadas · 1 vía libre \
             cerrada"
                .to_string(),
            "ok".to_string()
        )]
    );
}

/// Con la base ocupada, los modos no se pudieron contar: lo que cerró el
/// servidor (también las vías libres) va detrás de lo que falló.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn con_la_base_ocupada_se_dicen_las_vias_libres_que_cerro_el_servidor() {
    let entorno = Aislado::nuevo();
    escenario_de_corte(&entorno);
    let _falso = servidor_falso(&entorno, Falso::ConLibres);
    let bloqueo = rusqlite::Connection::open(entorno.rutas.base_datos()).unwrap();
    bloqueo.execute_batch("BEGIN IMMEDIATE").unwrap();
    let salida = entorno.ejecutar_async(&["agentes", "cortar"]).await;
    bloqueo.execute_batch("ROLLBACK").unwrap();
    drop(bloqueo);
    assert_eq!(salida.status.code(), Some(1), "{salida:?}");
    let estandar = texto(&salida.stdout);
    assert!(
        estandar.starts_with("NO se quitaron los modos: "),
        "{estandar}"
    );
    assert!(
        estandar
            .trim_end()
            .ends_with("· cortado en el servidor: 0 pendientes, 1 en curso, 1 vía libre"),
        "{estandar}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn si_el_servidor_se_cierra_a_mitad_del_corte_los_modos_ya_estan_quitados() {
    for modo in [Falso::CierraAlCortar, Falso::ErrorAlCortar] {
        let entorno = Aislado::nuevo();
        let esc = escenario_de_corte(&entorno);
        let _falso = servidor_falso(&entorno, modo.clone());

        let salida = entorno.ejecutar_async(&["agentes", "cortar"]).await;
        assert_eq!(salida.status.code(), Some(0), "{salida:?}");
        assert_eq!(texto(&salida.stdout), "Cortado: 3 modos (1 vía libre)\n");
        let errores = texto(&salida.stderr);
        assert!(!errores.contains('\u{1b}'), "{errores:?}");
        match modo {
            Falso::CierraAlCortar => assert!(
                errores.contains("cerró la conexión sin contestar"),
                "{errores}"
            ),
            _ => assert!(errores.contains("no puedo cortar"), "{errores}"),
        }
        for (id, quitado_en, quitado_por) in entorno.modos_en_la_base() {
            if esc.vigentes.contains(&id) {
                assert!(quitado_en.is_some(), "modo {id}");
                assert_eq!(quitado_por.as_deref(), Some("corte"));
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
    async fn conectada(rutas: &Rutas, clave: &str, nombre: Option<&str>) -> Puerta {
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
                nombre: nombre.map(str::to_string),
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
                aviso_n: None,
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
async fn con_servidor_y_sin_peticiones_las_listas_salen_vacias_y_no_null() {
    let mut montaje = Montaje::nuevo().await;
    let host = montaje.host("prueba-1");
    let clave = montaje.entorno.clave();
    montaje
        .entorno
        .modo(ModoAgente::ConAprobacion, &[DestinoModo::Host(host)]);
    montaje.arrancar_servidor().await;
    // Ni `magi agentes` ni `cortar` pasan por la puerta de los agentes: sin su
    // socket, con la clave en el entorno, funcionan igual.
    std::fs::remove_file(puerta::ruta_puerta(&montaje.entorno.rutas)).unwrap();

    let salida = montaje.entorno.ejecutar_async(&["agentes", "--json"]).await;
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let valor = json_de(&salida);
    assert_eq!(valor["peticiones"], serde_json::json!([]), "{valor}");
    assert_eq!(valor["conectados"], serde_json::json!([]), "{valor}");
    assert_eq!(valor["libres"], serde_json::json!([]), "{valor}");
    assert_eq!(valor["modos"].as_array().unwrap().len(), 1);
    assert_eq!(valor["clave"]["prefijo"], clave.prefijo);
    assert_eq!(texto(&salida.stderr), "");

    let salida = montaje.entorno.ejecutar_async(&["agentes"]).await;
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    let tabla = texto(&salida.stdout);
    assert!(tabla.contains("Peticiones: 0"), "{tabla}");
    assert!(tabla.contains("Conectados: 0"), "{tabla}");
    assert!(!tabla.contains(SIN_SERVIDOR), "{tabla}");

    let salida = montaje.entorno.ejecutar_async(&["agentes", "cortar"]).await;
    assert_eq!(salida.status.code(), Some(0), "{salida:?}");
    assert_eq!(
        texto(&salida.stdout),
        "Cortado: 1 modo, 0 pendientes, 0 en curso\n"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn con_peticiones_y_un_agente_conectado_lo_enseña_sin_nada_del_inventario_ni_aprobar() {
    let mut montaje = Montaje::nuevo().await;
    let host = montaje.host("prueba-1");
    let clave = montaje.entorno.clave();
    montaje
        .entorno
        .modo(ModoAgente::ConAprobacion, &[DestinoModo::Host(host)]);
    montaje.arrancar_servidor().await;
    let rutas = montaje.entorno.rutas.clone();
    // El agente se presenta como «Claude Code» (lo que da su cliente MCP).
    let mut puerta = Puerta::conectada(&rutas, &clave.clave, Some("Claude Code")).await;
    let carpeta = tempfile::tempdir().unwrap();
    let pid = carpeta.path().join("pid");
    let en_curso = puerta
        .pendiente(&format!("echo $$ > '{}'; exec sleep 30", pid.display()))
        .await;
    let pendiente = puerta.pendiente("echo marca-pendiente-$((6*7))").await;
    let mut ventana = Ventana::conectar(&rutas).await;
    assert_eq!(ventana.aprobar(en_curso).await, EstadoPeticion::EnCurso);
    leer_cuando_exista(&pid).await;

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
            "modo",
            "estado",
            "resumen",
            "creada_en",
            "caduca_en",
            "delibera",
            "sudo",
            "libre",
            "sudo_libre",
        ],
    );
    let peticiones = valor["peticiones"].as_array().unwrap();
    assert_eq!(peticiones.len(), 2, "{bruto}");
    let de = |id: u64| peticiones.iter().find(|fila| fila["id"] == id).unwrap();
    assert_eq!(de(en_curso)["estado"], "en_curso");
    assert_eq!(de(pendiente)["estado"], "pendiente");
    // El nombre declarado, normalizado por el servidor.
    assert_eq!(de(pendiente)["agente"], "claude-code");
    assert_eq!(de(pendiente)["host"], "prueba-1");
    assert_eq!(de(pendiente)["herramienta"], "ejecutar");
    assert_eq!(de(pendiente)["modo"], "con_aprobacion");
    assert_eq!(de(pendiente)["sudo"], "no");
    assert_eq!(de(pendiente)["delibera"], false);
    assert_eq!(de(pendiente)["libre"], false);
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

    // El agente conectado, por su nombre declarado (el AC de la 18b).
    orden_de_claves(
        &bruto,
        "\"conectados\"",
        &[
            "nombre",
            "cliente",
            "pid",
            "desde",
            "ultima_llamada",
            "peticiones_vivas",
        ],
    );
    let conectados = valor["conectados"].as_array().unwrap();
    assert_eq!(conectados.len(), 1, "{bruto}");
    assert_eq!(conectados[0]["nombre"], "claude-code");
    assert_eq!(conectados[0]["cliente"], "mcp");
    assert_eq!(conectados[0]["pid"], 4242);
    assert!(conectados[0]["desde"].as_i64().unwrap() > 0);

    let tabla = texto(&montaje.entorno.ejecutar_async(&["agentes"]).await.stdout);
    assert!(
        tabla.contains("Peticiones: 2 (1 pendiente, 1 en curso)"),
        "{tabla}"
    );
    assert!(tabla.contains("Conectados: 1"), "{tabla}");
    assert!(tabla.contains("claude-code"), "{tabla}");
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
        &[&clave],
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
    let clave = montaje.entorno.clave();
    montaje
        .entorno
        .modo(ModoAgente::ConAprobacion, &[DestinoModo::Host(host)]);
    montaje.arrancar_servidor().await;
    let rutas = montaje.entorno.rutas.clone();
    let mut puerta = Puerta::conectada(&rutas, &clave.clave, None).await;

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
            &[("MAGI_AGENTE_CLAVE", clave.clave.as_str())],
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
        "Cortado: 1 modo, 1 pendiente, 1 en curso\n",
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
            "1 modo quitado · 1 pendientes y 1 en curso cortadas".to_string(),
            "ok".to_string()
        )],
        "{}",
        montaje.entorno.registro_entero()
    );
    for (_, quitado_en, quitado_por) in montaje.entorno.modos_en_la_base() {
        assert!(quitado_en.is_some());
        assert_eq!(quitado_por.as_deref(), Some("corte"));
    }

    // Lo que llegue después, sin modo.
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
        "Cortado: 0 modos, 0 pendientes, 0 en curso\n"
    );
    assert_eq!(montaje.entorno.registro("agentes_cortados").len(), 2);

    // Y la lista ya no ve nada pendiente ni modos vigentes.
    let salida = montaje.entorno.ejecutar_async(&["agentes", "--json"]).await;
    let valor = json_de(&salida);
    assert_eq!(valor["modos"], serde_json::json!([]));
    assert_eq!(valor["peticiones"], serde_json::json!([]));

    sin_secretos(
        "registro o log",
        &[&montaje.entorno.registro_entero(), &montaje.entorno.logs()],
        &[&clave],
        &[],
    );
}
