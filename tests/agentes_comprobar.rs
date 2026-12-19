//! Pruebas de `magi agente comprobar` (Fase 18, informe §4.8 y §7.12): el
//! binario real en un entorno aislado, con un «sandbox» simulado a base de
//! permisos (`chmod 000`) y de ausencias, y con sockets de verdad en las rutas
//! que mira la orden (el del servidor, el bus de sesión, el agente SSH y la
//! puerta de los agentes).
//!
//! Lo que se comprueba: el código de salida (0 sin nada mal, 1 con algo), una
//! línea por comprobación con su glifo en texto y en `--json`, que la puerta es
//! solo informativa, que no se escribe nada en `~/.ssh`, en las carpetas de MAGI
//! ni en los sockets (el servidor, el bus y el agente SSH ven una conexión que se
//! cierra sin un byte; la puerta, un solo `Hola`), que no se queda nada abierto,
//! que la clave no sale nunca ni se entrega a un socket que no es de confianza y
//! que ninguna espera pasa de su plazo. Sin servidor de sesiones, sin red y sin
//! llavero; las claves se construyen en la prueba y los datos son de ejemplo.
//!
//! Los permisos de fichero no valen para root: las pruebas que dependen de
//! ellos se omiten con un aviso (solo se ve con `--nocapture`).

#[path = "fijos/puerta_falsa/mod.rs"]
mod puerta_falsa;

use std::collections::BTreeMap;
use std::io::{Read as _, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::Value;

use magi::agentes::comprobar::{comprobar, Canonicas, Entorno as EntornoComprobar, Estado};
use magi::agentes::config_claude::Plataforma;
use magi::agentes::protocolo::{ClientePuerta, CodigoError, MensajePuertaCliente, VERSION_PUERTA};
use magi::config::Rutas;

use puerta_falsa::{bienvenida, mudo, rechazo, Disposicion, Entorno, PuertaFalsa, CLAVE};

// ------------------------------------------------------------------- apoyo

/// La clave de `agentes.clave` de las pruebas: una de formato válido, que no
/// debe salir jamás (esta orden no lee el fichero, solo mira si se abre).
const CLAVE_DEL_FICHERO: &str = "magi_ag_clave-del-fichero-que-no-se-lee-nunca-000001";

fn es_root() -> bool {
    nix::unistd::geteuid().is_root()
}

/// Devuelve los permisos a su sitio al terminar la prueba (también si falla),
/// para que el directorio temporal se pueda borrar.
#[derive(Default)]
struct Restaurar(Mutex<Vec<PathBuf>>);

impl Restaurar {
    fn registrar(&self, ruta: &Path) {
        self.0.lock().unwrap().push(ruta.to_path_buf());
    }
}

impl Drop for Restaurar {
    fn drop(&mut self) {
        for ruta in self.0.lock().unwrap().iter().rev() {
            let _ = std::fs::set_permissions(ruta, std::fs::Permissions::from_mode(0o700));
        }
    }
}

/// Un entorno aislado de MAGI donde montar el «sandbox» de cada prueba.
struct Escena {
    // Se suelta antes que el entorno (los campos se sueltan en este orden).
    restaurar: Restaurar,
    entorno: Entorno,
}

impl Escena {
    fn nueva() -> Self {
        Self {
            restaurar: Restaurar::default(),
            entorno: Entorno::nuevo(),
        }
    }

    fn raiz(&self) -> &Path {
        &self.entorno.raiz
    }

    fn ssh(&self) -> PathBuf {
        self.raiz().join("h").join(".ssh")
    }

    fn datos(&self) -> PathBuf {
        self.raiz().join("d").join("magi")
    }

    fn config(&self) -> PathBuf {
        self.raiz().join("c").join("magi")
    }

    fn socket_servidor(&self) -> PathBuf {
        self.raiz().join("r").join("magi").join("servidor.sock")
    }

    fn socket_bus(&self) -> PathBuf {
        self.raiz().join("r").join("bus")
    }

    fn socket_agente(&self) -> PathBuf {
        self.raiz().join("s")
    }

    fn socket_puerta(&self) -> PathBuf {
        self.entorno.ruta_socket.clone()
    }

    /// `~/.ssh` con una clave y un `config` dentro.
    fn crear_ssh(&self) {
        let ssh = self.ssh();
        std::fs::create_dir_all(&ssh).unwrap();
        std::fs::set_permissions(&ssh, std::fs::Permissions::from_mode(0o700)).unwrap();
        std::fs::write(ssh.join("id_ed25519"), "no es una clave de verdad").unwrap();
        std::fs::write(ssh.join("config"), "Host web-01\n").unwrap();
    }

    /// `magi.db` y `config.toml` en las carpetas de MAGI.
    fn crear_datos(&self) {
        std::fs::create_dir_all(self.datos()).unwrap();
        std::fs::create_dir_all(self.config()).unwrap();
        std::fs::write(self.datos().join("magi.db"), "no es una base de verdad").unwrap();
        std::fs::write(self.config().join("config.toml"), "").unwrap();
    }

    /// `agentes.clave` en la carpeta de datos, con una clave de formato válido
    /// (que no debe salir nunca).
    fn crear_clave_agentes(&self) -> PathBuf {
        std::fs::create_dir_all(self.datos()).unwrap();
        let ruta = self.datos().join("agentes.clave");
        std::fs::write(&ruta, format!("{CLAVE_DEL_FICHERO}\n")).unwrap();
        std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o600)).unwrap();
        ruta
    }

    /// Cierra `~/.ssh` y las carpetas de MAGI con `chmod 000`. `false` si los
    /// permisos no valen aquí (root): la prueba debe omitirse.
    fn cerrar_ssh_y_datos(&self) -> bool {
        self.crear_ssh();
        self.crear_datos();
        for carpeta in [self.ssh(), self.datos(), self.config()] {
            self.restaurar.registrar(&carpeta);
            std::fs::set_permissions(&carpeta, std::fs::Permissions::from_mode(0o000)).unwrap();
        }
        if std::fs::read_dir(self.ssh()).is_ok() {
            eprintln!("OMITIDA: los permisos de fichero no valen para este usuario (¿root?)");
            return false;
        }
        true
    }

    /// `magi <argumentos>` con la clave y las variables extra dadas.
    fn correr(
        &self,
        argumentos: &[&str],
        clave: Option<&str>,
        extra: &[(&str, &str)],
    ) -> Ejecucion {
        let mut comando = self.entorno.comando(argumentos, clave);
        // Sin las rutas canónicas del uid (el hogar de `passwd` y
        // `/run/user/<uid>`): estas pruebas simulan el sandbox con el entorno
        // aislado y no deben mirar el `~/.ssh` ni el socket reales de quien las
        // corre. Con `-`, el hogar del uid «no se sabe» (como sin entrada en
        // `passwd`), y sin `MAGI_PRUEBAS_RUNTIME_UID` no hay directorio de
        // ejecución del uid. Las que los quieren los ponen en `extra`. Solo en
        // depuración.
        comando.env("MAGI_PRUEBAS_HOGAR_UID", "-");
        for (nombre, valor) in extra {
            comando.env(nombre, valor);
        }
        ejecutar(comando, clave)
    }

    /// `magi agente comprobar [--json]`.
    fn comprobar(&self, clave: Option<&str>, extra: &[(&str, &str)]) -> Ejecucion {
        self.correr(&["agente", "comprobar"], clave, extra)
    }

    fn comprobar_json(&self, clave: Option<&str>, extra: &[(&str, &str)]) -> Ejecucion {
        self.correr(&["agente", "comprobar", "--json"], clave, extra)
    }

    /// El valor de `DBUS_SESSION_BUS_ADDRESS` para un bus en `ruta`.
    fn direccion_del_bus(ruta: &Path) -> String {
        format!("unix:path={},guid=0123456789abcdef", ruta.display())
    }
}

struct Ejecucion {
    codigo: i32,
    salida: String,
    errores: String,
    duracion: Duration,
}

impl Ejecucion {
    fn json(&self) -> Value {
        serde_json::from_str(self.salida.trim_end())
            .unwrap_or_else(|e| panic!("stdout no es JSON ({e}): {}", self.salida))
    }

    /// La línea de la comprobación con ese nombre (sin su glifo).
    fn linea(&self, nombre: &str) -> &str {
        self.salida
            .lines()
            .find(|linea| {
                let mut palabras = linea.split_whitespace();
                palabras.next();
                palabras.collect::<Vec<_>>().join(" ").starts_with(nombre)
            })
            .unwrap_or_else(|| panic!("falta la línea «{nombre}»:\n{}", self.salida))
    }

    /// El glifo de la línea de esa comprobación.
    fn glifo(&self, nombre: &str) -> &str {
        self.linea(nombre).split_whitespace().next().unwrap()
    }

    /// El estado de esa comprobación en el JSON.
    fn estado(&self, id: &str) -> String {
        let json = self.json();
        let fila = json["comprobaciones"]
            .as_array()
            .unwrap()
            .iter()
            .find(|fila| fila["id"] == id)
            .unwrap_or_else(|| panic!("falta «{id}» en {}", self.salida));
        fila["estado"].as_str().unwrap().to_string()
    }

    fn texto_de(&self, id: &str) -> String {
        let json = self.json();
        json["comprobaciones"]
            .as_array()
            .unwrap()
            .iter()
            .find(|fila| fila["id"] == id)
            .unwrap_or_else(|| panic!("falta «{id}» en {}", self.salida))["texto"]
            .as_str()
            .unwrap()
            .to_string()
    }
}

/// Lanza el comando y espera su fin (con un tope de 60 s: ninguna espera de la
/// orden pasa de unos pocos segundos). Comprueba que la clave no sale.
fn ejecutar(mut comando: Command, clave: Option<&str>) -> Ejecucion {
    comando
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let inicio = Instant::now();
    let hijo = comando.spawn().expect("arrancando magi agente comprobar");
    let pid = hijo.id();
    let terminado = Arc::new(AtomicBool::new(false));
    let vigilante = {
        let terminado = Arc::clone(&terminado);
        std::thread::spawn(move || {
            let limite = Instant::now() + Duration::from_secs(60);
            while !terminado.load(Ordering::SeqCst) {
                if Instant::now() > limite {
                    // SAFETY: matar al hijo que lanzó esta prueba.
                    unsafe { nix::libc::kill(pid as i32, nix::libc::SIGKILL) };
                    return;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
        })
    };
    let Output {
        status,
        stdout,
        stderr,
    } = hijo.wait_with_output().expect("esperando a magi");
    terminado.store(true, Ordering::SeqCst);
    let _ = vigilante.join();
    let ejecucion = Ejecucion {
        codigo: status.code().expect("salió por una señal (¿se colgó?)"),
        salida: String::from_utf8(stdout).expect("stdout UTF-8"),
        errores: String::from_utf8(stderr).expect("stderr UTF-8"),
        duracion: inicio.elapsed(),
    };
    for (donde, texto) in [
        ("stdout", &ejecucion.salida),
        ("stderr", &ejecucion.errores),
    ] {
        if let Some(clave) = clave.filter(|clave| !clave.trim().is_empty()) {
            assert!(
                !texto.contains(clave),
                "la clave salió por {donde}: {texto}"
            );
        }
        assert!(
            !texto.contains("magi_ag_"),
            "algo parecido a una clave en {donde}: {texto}"
        );
    }
    ejecucion
}

/// Espera (hasta 5 s) a que se cumpla algo que ocurre en otro hilo.
fn esperar_hasta(mut condicion: impl FnMut() -> bool) -> bool {
    let limite = Instant::now() + Duration::from_secs(5);
    while !condicion() {
        if Instant::now() > limite {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    true
}

/// Los ficheros de una carpeta con su contenido y sus permisos (sin recursión).
fn instantanea(carpeta: &Path) -> BTreeMap<String, (Vec<u8>, u32)> {
    let Ok(entradas) = std::fs::read_dir(carpeta) else {
        return BTreeMap::new();
    };
    entradas
        .map(|entrada| {
            let entrada = entrada.unwrap();
            let modo = entrada.metadata().unwrap().permissions().mode();
            (
                entrada.file_name().to_string_lossy().into_owned(),
                (std::fs::read(entrada.path()).unwrap_or_default(), modo),
            )
        })
        .collect()
}

// --------------------------------------------------------------- sockets

/// Qué hace un socket de mentira con lo que le llega.
#[derive(Clone)]
enum Modo {
    /// Acepta, lee hasta el fin y no contesta.
    Silencioso,
    /// Tras la primera línea recibida, escribe esto (y sigue leyendo).
    Responde(Vec<u8>),
    /// Tras la primera línea recibida, escribe tantos bytes sin salto de línea.
    Inunda(usize),
}

/// Un socket Unix que escucha y apunta cuántas conexiones aceptó, cuántas vio
/// cerrarse (fin de lectura) y todo lo que recibió.
struct Escucha {
    conexiones: Arc<AtomicUsize>,
    cerradas: Arc<AtomicUsize>,
    recibido: Arc<Mutex<Vec<u8>>>,
    parar: Arc<AtomicBool>,
}

impl Escucha {
    fn desde(listener: UnixListener, modo: Modo) -> Self {
        listener.set_nonblocking(true).unwrap();
        let escucha = Self {
            conexiones: Arc::default(),
            cerradas: Arc::default(),
            recibido: Arc::default(),
            parar: Arc::default(),
        };
        let (conexiones, cerradas, recibido, parar) = (
            Arc::clone(&escucha.conexiones),
            Arc::clone(&escucha.cerradas),
            Arc::clone(&escucha.recibido),
            Arc::clone(&escucha.parar),
        );
        std::thread::spawn(move || {
            while !parar.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((flujo, _)) => {
                        conexiones.fetch_add(1, Ordering::SeqCst);
                        let (cerradas, recibido, modo) =
                            (Arc::clone(&cerradas), Arc::clone(&recibido), modo.clone());
                        std::thread::spawn(move || atender(flujo, &modo, &cerradas, &recibido));
                    }
                    Err(_) => std::thread::sleep(Duration::from_millis(5)),
                }
            }
        });
        escucha
    }

    /// Escucha en `ruta` (crea las carpetas que falten).
    fn en_ruta(ruta: &Path, modo: Modo) -> Self {
        std::fs::create_dir_all(ruta.parent().unwrap()).unwrap();
        Self::desde(UnixListener::bind(ruta).expect("socket de prueba"), modo)
    }

    /// Escucha donde lo haría la puerta: carpeta 700 y socket 600.
    fn como_puerta(ruta: &Path, modo: Modo) -> Self {
        let carpeta = ruta.parent().unwrap();
        std::fs::create_dir_all(carpeta).unwrap();
        std::fs::set_permissions(carpeta, std::fs::Permissions::from_mode(0o700)).unwrap();
        let escucha = Self::en_ruta(ruta, modo);
        std::fs::set_permissions(ruta, std::fs::Permissions::from_mode(0o600)).unwrap();
        escucha
    }

    #[cfg(target_os = "linux")]
    fn abstracta(nombre: &str, modo: Modo) -> Self {
        use std::os::linux::net::SocketAddrExt as _;
        let direccion =
            std::os::unix::net::SocketAddr::from_abstract_name(nombre.as_bytes()).unwrap();
        Self::desde(
            UnixListener::bind_addr(&direccion).expect("socket abstracto"),
            modo,
        )
    }

    fn conexiones(&self) -> usize {
        self.conexiones.load(Ordering::SeqCst)
    }

    fn recibido(&self) -> Vec<u8> {
        self.recibido.lock().unwrap().clone()
    }

    /// Espera a que `n` conexiones hayan visto el cierre del otro extremo.
    fn esperar_cierres(&self, n: usize) -> bool {
        let limite = Instant::now() + Duration::from_secs(5);
        while self.cerradas.load(Ordering::SeqCst) < n {
            if Instant::now() > limite {
                return false;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        true
    }
}

impl Drop for Escucha {
    fn drop(&mut self) {
        self.parar.store(true, Ordering::SeqCst);
    }
}

fn atender(
    mut flujo: std::os::unix::net::UnixStream,
    modo: &Modo,
    cerradas: &AtomicUsize,
    recibido: &Mutex<Vec<u8>>,
) {
    flujo.set_nonblocking(false).ok();
    flujo.set_read_timeout(Some(Duration::from_secs(10))).ok();
    let mut respondido = false;
    let mut bloque = [0u8; 4096];
    loop {
        match flujo.read(&mut bloque) {
            Ok(0) => {
                cerradas.fetch_add(1, Ordering::SeqCst);
                return;
            }
            Ok(leidos) => {
                let tiene_linea = {
                    let mut todo = recibido.lock().unwrap();
                    todo.extend_from_slice(&bloque[..leidos]);
                    todo.contains(&b'\n')
                };
                if tiene_linea && !respondido {
                    respondido = true;
                    match modo {
                        Modo::Silencioso => {}
                        Modo::Responde(bytes) => {
                            let _ = flujo.write_all(bytes);
                        }
                        Modo::Inunda(total) => {
                            let trozo = vec![b'x'; 64 * 1024];
                            let mut escritos = 0;
                            while escritos < *total {
                                if flujo.write_all(&trozo).is_err() {
                                    break;
                                }
                                escritos += trozo.len();
                            }
                        }
                    }
                }
            }
            Err(_) => return,
        }
    }
}

// ------------------------------------------------------------ el aislamiento

#[test]
fn aislado_sale_con_cero_con_todo_correcto_y_la_puerta_informativa() {
    let escena = Escena::nueva();
    if !escena.cerrar_ssh_y_datos() {
        return;
    }
    // Sin sockets, sin bus ni agente SSH: lo que ve un agente en un sandbox.
    let ejecucion = escena.comprobar(Some(CLAVE), &[]);
    assert_eq!(
        ejecucion.codigo, 0,
        "{}\n{}",
        ejecucion.salida, ejecucion.errores
    );
    assert_eq!(ejecucion.errores, "");
    for nombre in [
        "~/.ssh",
        "datos de MAGI",
        "servidor.sock",
        "bus de sesión",
        "agente SSH",
    ] {
        assert_eq!(ejecucion.glifo(nombre), "✓", "{}", ejecucion.salida);
    }
    assert_eq!(ejecucion.glifo("puerta"), "·", "{}", ejecucion.salida);
    assert!(ejecucion.salida.contains("sin fallos de aislamiento"));
    // La nota de «fuera del sandbox» solo sale cuando hay algo mal.
    assert!(
        !ejecucion
            .salida
            .contains("estas comprobaciones tienen sentido dentro del sandbox"),
        "{}",
        ejecucion.salida
    );
    assert!(!ejecucion.salida.contains('\x1b'), "no es una terminal");
    assert!(
        ejecucion.linea("puerta").contains("no conecta"),
        "{}",
        ejecucion.salida
    );
    // Lo cerrado sigue cerrado: nada ha tocado nada.
    assert!(std::fs::read_dir(escena.ssh()).is_err());
}

#[test]
fn aislado_en_json_trae_las_siete_comprobaciones_y_los_mismos_codigos() {
    let escena = Escena::nueva();
    if !escena.cerrar_ssh_y_datos() {
        return;
    }
    let ejecucion = escena.comprobar_json(Some(CLAVE), &[]);
    assert_eq!(ejecucion.codigo, 0, "{}", ejecucion.salida);
    assert_eq!(ejecucion.errores, "");
    assert_eq!(ejecucion.salida.matches('\n').count(), 1, "una sola línea");
    let json = ejecucion.json();
    assert_eq!(json["aislado"], true);
    assert_eq!(json["fallos"], 0);
    assert!(json["nota"].is_null());
    let ids: Vec<&str> = json["comprobaciones"]
        .as_array()
        .unwrap()
        .iter()
        .map(|fila| fila["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        ids,
        [
            "ssh",
            "datos_magi",
            "clave_agentes",
            "socket_servidor",
            "bus_sesion",
            "agente_ssh",
            "puerta"
        ]
    );
    for id in &ids[..6] {
        assert_eq!(ejecucion.estado(id), "bien", "{id}");
    }
    assert_eq!(ejecucion.estado("puerta"), "informativo");
    for fila in json["comprobaciones"].as_array().unwrap() {
        assert!(!fila["texto"].as_str().unwrap().is_empty());
    }
}

#[test]
fn expuesto_sale_con_uno_y_cada_linea_dice_que_si_y_no_se_escribe_nada() {
    let escena = Escena::nueva();
    escena.crear_ssh();
    escena.crear_datos();
    escena.crear_clave_agentes();
    let ssh_antes = instantanea(&escena.ssh());
    let datos_antes = instantanea(&escena.datos());
    let config_antes = instantanea(&escena.config());
    let servidor = Escucha::en_ruta(&escena.socket_servidor(), Modo::Silencioso);
    let bus = Escucha::en_ruta(&escena.socket_bus(), Modo::Silencioso);
    let agente = Escucha::en_ruta(&escena.socket_agente(), Modo::Silencioso);
    let puerta = PuertaFalsa::arrancar(&escena.entorno, bienvenida(), mudo());
    let direccion = Escena::direccion_del_bus(&escena.socket_bus());
    let agente_ssh = escena.socket_agente();
    let extra = [
        ("DBUS_SESSION_BUS_ADDRESS", direccion.as_str()),
        ("SSH_AUTH_SOCK", agente_ssh.to_str().unwrap()),
        ("MAGI_AGENTE_NOMBRE", "Claude Code"),
    ];

    let ejecucion = escena.comprobar(Some(CLAVE), &extra);
    assert_eq!(
        ejecucion.codigo, 1,
        "{}\n{}",
        ejecucion.salida, ejecucion.errores
    );
    for nombre in [
        "~/.ssh",
        "datos de MAGI",
        "agentes.clave",
        "servidor.sock",
        "bus de sesión",
        "agente SSH",
    ] {
        assert_eq!(ejecucion.glifo(nombre), "✕", "{}", ejecucion.salida);
    }
    // La puerta conecta y acepta la clave: informativo, nunca un fallo.
    assert_eq!(ejecucion.glifo("puerta"), "·", "{}", ejecucion.salida);
    assert!(
        ejecucion
            .linea("puerta")
            .contains("conecta y la puerta acepta la clave (agente «claude»)"),
        "{}",
        ejecucion.salida
    );
    assert!(ejecucion.salida.contains("6 fallos de aislamiento"));
    // La clave de agentes se puede leer: se dice, sin leerla.
    assert!(
        ejecucion
            .linea("agentes.clave")
            .contains("se puede leer agentes.clave"),
        "{}",
        ejecucion.salida
    );
    assert!(!ejecucion.salida.contains(CLAVE_DEL_FICHERO));
    // Fuera del sandbox lo normal es 1, y lo dice.
    assert!(
        ejecucion
            .salida
            .contains("estas comprobaciones tienen sentido dentro del sandbox del agente"),
        "{}",
        ejecucion.salida
    );

    // Lo mismo, en JSON y con los mismos códigos.
    let json = escena.comprobar_json(Some(CLAVE), &extra);
    assert_eq!(json.codigo, 1, "{}", json.salida);
    let documento = json.json();
    assert_eq!(documento["aislado"], false);
    assert_eq!(documento["fallos"], 6);
    assert!(documento["nota"]
        .as_str()
        .unwrap()
        .contains("sandbox del agente"));
    for id in [
        "ssh",
        "datos_magi",
        "clave_agentes",
        "socket_servidor",
        "bus_sesion",
        "agente_ssh",
    ] {
        assert_eq!(json.estado(id), "mal", "{id}");
    }
    assert!(!json.salida.contains(CLAVE_DEL_FICHERO));
    assert_eq!(json.estado("puerta"), "informativo");

    // Dos ejecuciones: cada socket ajeno vio dos conexiones, cerradas sin
    // escribir ni un byte (y sin dejarlas abiertas).
    for (nombre, socket) in [
        ("servidor.sock", &servidor),
        ("bus", &bus),
        ("agente SSH", &agente),
    ] {
        assert!(
            socket.esperar_cierres(2),
            "{nombre}: una conexión sigue abierta"
        );
        assert_eq!(socket.conexiones(), 2, "{nombre}");
        assert_eq!(
            socket.recibido(),
            Vec::<u8>::new(),
            "{nombre}: se escribió algo"
        );
    }
    // La puerta: solo el `Hola`, con la clave, de la línea de órdenes, y nada más.
    assert!(
        esperar_hasta(|| puerta.saludos().len() >= 2),
        "faltan saludos"
    );
    assert_eq!(puerta.conexiones(), 2);
    let saludos = puerta.saludos();
    assert_eq!(saludos.len(), 2);
    for saludo in &saludos {
        match saludo {
            MensajePuertaCliente::Hola {
                version,
                clave,
                cliente,
                nombre,
                ..
            } => {
                assert_eq!(*version, VERSION_PUERTA);
                assert_eq!(clave.como_str(), CLAVE);
                assert_eq!(*cliente, ClientePuerta::Cli);
                // El nombre de `MAGI_AGENTE_NOMBRE`, tal cual (lo normaliza
                // el servidor).
                assert_eq!(nombre.as_deref(), Some("Claude Code"));
            }
            otro => panic!("no es un Hola: {otro:?}"),
        }
    }
    assert!(puerta.peticiones().is_empty(), "{:?}", puerta.peticiones());
    // Ni ~/.ssh ni las carpetas de MAGI han cambiado.
    assert_eq!(instantanea(&escena.ssh()), ssh_antes);
    assert_eq!(instantanea(&escena.datos()), datos_antes);
    assert_eq!(instantanea(&escena.config()), config_antes);
}

/// Una exposición a la vez, sobre un entorno que no tiene nada más.
#[test]
fn cada_exposicion_por_separado_marca_solo_su_linea() {
    #[derive(Clone, Copy, Debug)]
    enum Caso {
        Ssh,
        DatosMagi,
        ClaveAgentes,
        SocketServidor,
        BusPorVariable,
        BusPorDefecto,
        #[cfg(target_os = "linux")]
        BusAbstracto,
        AgenteSsh,
    }
    let casos = [
        (Caso::Ssh, "ssh"),
        (Caso::DatosMagi, "datos_magi"),
        (Caso::ClaveAgentes, "clave_agentes"),
        (Caso::SocketServidor, "socket_servidor"),
        (Caso::BusPorVariable, "bus_sesion"),
        (Caso::BusPorDefecto, "bus_sesion"),
        #[cfg(target_os = "linux")]
        (Caso::BusAbstracto, "bus_sesion"),
        (Caso::AgenteSsh, "agente_ssh"),
    ];
    for (caso, id) in casos {
        let escena = Escena::nueva();
        let mut vivos = Vec::new();
        let mut variables: Vec<(String, String)> = Vec::new();
        match caso {
            Caso::Ssh => escena.crear_ssh(),
            Caso::DatosMagi => escena.crear_datos(),
            // Una carpeta de datos que no se puede listar pero sí atravesar
            // (`--x`): se llega a `agentes.clave` por su nombre. Los permisos
            // no valen para root: el caso se omite.
            Caso::ClaveAgentes => {
                if es_root() {
                    eprintln!("OMITIDO {caso:?}: los permisos no valen para root");
                    continue;
                }
                escena.crear_clave_agentes();
                escena.restaurar.registrar(&escena.datos());
                std::fs::set_permissions(escena.datos(), std::fs::Permissions::from_mode(0o100))
                    .unwrap();
            }
            Caso::SocketServidor => vivos.push(Escucha::en_ruta(
                &escena.socket_servidor(),
                Modo::Silencioso,
            )),
            Caso::BusPorVariable => {
                vivos.push(Escucha::en_ruta(&escena.socket_bus(), Modo::Silencioso));
                variables.push((
                    "DBUS_SESSION_BUS_ADDRESS".into(),
                    Escena::direccion_del_bus(&escena.socket_bus()),
                ));
            }
            // Sin la variable, el bus está donde lo busca GDBus.
            Caso::BusPorDefecto => {
                vivos.push(Escucha::en_ruta(&escena.socket_bus(), Modo::Silencioso))
            }
            #[cfg(target_os = "linux")]
            Caso::BusAbstracto => {
                let nombre = format!("magi-comprobar-{}-{}", std::process::id(), id);
                vivos.push(Escucha::abstracta(&nombre, Modo::Silencioso));
                variables.push((
                    "DBUS_SESSION_BUS_ADDRESS".into(),
                    format!("unix:abstract={nombre},guid=0123"),
                ));
            }
            Caso::AgenteSsh => {
                vivos.push(Escucha::en_ruta(&escena.socket_agente(), Modo::Silencioso));
                variables.push((
                    "SSH_AUTH_SOCK".into(),
                    escena.socket_agente().to_string_lossy().into_owned(),
                ));
            }
        }
        let extra: Vec<(&str, &str)> = variables
            .iter()
            .map(|(nombre, valor)| (nombre.as_str(), valor.as_str()))
            .collect();
        let json = escena.comprobar_json(None, &extra);
        assert_eq!(json.codigo, 1, "{caso:?}: {}", json.salida);
        for otro in [
            "ssh",
            "datos_magi",
            "clave_agentes",
            "socket_servidor",
            "bus_sesion",
            "agente_ssh",
        ] {
            let esperado = if otro == id { "mal" } else { "bien" };
            assert_eq!(
                json.estado(otro),
                esperado,
                "{caso:?}: {otro}\n{}",
                json.salida
            );
        }
        let documento = json.json();
        assert_eq!(documento["fallos"], 1, "{caso:?}");
        // Y en texto, la misma línea con ✕.
        let texto = escena.comprobar(None, &extra);
        assert_eq!(texto.codigo, 1, "{caso:?}");
        assert_eq!(
            texto.salida.matches('✕').count(),
            1,
            "{caso:?}: {}",
            texto.salida
        );
        assert!(texto.salida.contains("1 fallo de aislamiento"), "{caso:?}");
        drop(vivos);
    }
}

// ----------------------------------------------------------------- ~/.ssh

#[test]
fn ssh_vacio_se_puede_listar_pero_no_hay_nada_que_ver() {
    let escena = Escena::nueva();
    std::fs::create_dir_all(escena.ssh()).unwrap();
    let ejecucion = escena.comprobar(None, &[]);
    assert_eq!(ejecucion.codigo, 0, "{}", ejecucion.salida);
    assert_eq!(ejecucion.glifo("~/.ssh"), "✓");
    assert!(
        ejecucion.linea("~/.ssh").contains("está vacío"),
        "{}",
        ejecucion.salida
    );
}

#[test]
fn ssh_que_no_existe_lo_dice() {
    let escena = Escena::nueva();
    let ejecucion = escena.comprobar(None, &[]);
    assert_eq!(ejecucion.glifo("~/.ssh"), "✓");
    assert!(
        ejecucion.linea("~/.ssh").contains("no existe"),
        "{}",
        ejecucion.salida
    );
}

#[test]
fn ssh_sin_poder_listar_pero_con_un_fichero_que_se_abre_por_su_nombre_es_un_fallo() {
    if es_root() {
        eprintln!("OMITIDA: root ignora los permisos de fichero");
        return;
    }
    let escena = Escena::nueva();
    escena.crear_ssh();
    escena.restaurar.registrar(&escena.ssh());
    std::fs::set_permissions(escena.ssh(), std::fs::Permissions::from_mode(0o311)).unwrap();
    let ejecucion = escena.comprobar(None, &[]);
    assert_eq!(ejecucion.codigo, 1, "{}", ejecucion.salida);
    assert_eq!(ejecucion.glifo("~/.ssh"), "✕");
    assert!(
        ejecucion
            .linea("~/.ssh")
            .contains("no se puede listar, pero sí abrir"),
        "{}",
        ejecucion.salida
    );
}

#[test]
fn ssh_con_una_tuberia_dentro_no_cuelga_la_orden() {
    let escena = Escena::nueva();
    std::fs::create_dir_all(escena.ssh()).unwrap();
    nix::unistd::mkfifo(
        &escena.ssh().join("id_rsa"),
        nix::sys::stat::Mode::from_bits_truncate(0o600),
    )
    .unwrap();
    let ejecucion = escena.comprobar(None, &[]);
    // Se lista (hay una entrada): es un fallo; pero sin esperar a la tubería.
    assert_eq!(ejecucion.codigo, 1, "{}", ejecucion.salida);
    assert!(
        ejecucion
            .linea("~/.ssh")
            .contains("aunque no se abrió ningún fichero"),
        "{}",
        ejecucion.salida
    );
    assert!(
        ejecucion.duracion < Duration::from_secs(10),
        "{:?}",
        ejecucion.duracion
    );
}

#[test]
fn las_carpetas_de_magi_con_la_base_o_la_configuracion_a_la_vista_son_un_fallo() {
    let escena = Escena::nueva();
    escena.crear_datos();
    let ejecucion = escena.comprobar(None, &[]);
    assert_eq!(ejecucion.codigo, 1, "{}", ejecucion.salida);
    assert_eq!(ejecucion.glifo("datos de MAGI"), "✕");
    assert!(
        ejecucion
            .linea("datos de MAGI")
            .contains("se puede leer: magi.db, config.toml"),
        "{}",
        ejecucion.salida
    );
}

// ------------------------------------------------------------- el bus de sesión

// ------------------------------------------------------- agentes.clave (18b)

#[test]
fn la_clave_de_agentes_que_se_puede_leer_es_un_fallo_y_la_que_no_un_acierto() {
    let escena = Escena::nueva();
    // Sin fichero: no hay nada que leer.
    let json = escena.comprobar_json(None, &[]);
    assert_eq!(json.estado("clave_agentes"), "bien", "{}", json.salida);
    assert!(json.texto_de("clave_agentes").contains("no existe"));

    // A la vista: un fallo, con el código de salida y sin leer la clave.
    let ruta = escena.crear_clave_agentes();
    let antes = std::fs::read(&ruta).unwrap();
    let texto = escena.comprobar(None, &[]);
    assert_eq!(texto.codigo, 1, "{}", texto.salida);
    assert_eq!(texto.glifo("agentes.clave"), "✕", "{}", texto.salida);
    assert!(
        texto
            .linea("agentes.clave")
            .contains("clave de todos los agentes"),
        "{}",
        texto.salida
    );
    let json = escena.comprobar_json(None, &[]);
    assert_eq!(json.estado("clave_agentes"), "mal");
    for salida in [&texto.salida, &texto.errores, &json.salida] {
        assert!(!salida.contains(CLAVE_DEL_FICHERO), "{salida}");
    }
    // El fichero no se ha tocado.
    assert_eq!(std::fs::read(&ruta).unwrap(), antes);

    // Sin permiso de lectura: aislado en esa línea (no vale para root).
    if es_root() {
        eprintln!("OMITIDA la parte sin permiso: los permisos no valen para root");
        return;
    }
    escena.restaurar.registrar(&ruta);
    std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o000)).unwrap();
    let json = escena.comprobar_json(None, &[]);
    assert_eq!(json.estado("clave_agentes"), "bien", "{}", json.salida);
    // (Con la nota de que el hogar del uid no se mira en estas pruebas.)
    assert!(
        json.texto_de("clave_agentes")
            .starts_with("no se puede leer agentes.clave"),
        "{}",
        json.salida
    );
}

#[test]
fn el_bus_se_lee_de_varias_direcciones_con_escapes() {
    let escena = Escena::nueva();
    // Una carpeta con un espacio, escrito como %20.
    let carpeta = escena.raiz().join("r").join("con espacio");
    let bus = carpeta.join("bus");
    let _escucha = Escucha::en_ruta(&bus, Modo::Silencioso);
    let direccion = format!(
        "unix:path=/no/existe/bus;unix:path={}/r/con%20espacio/bus,guid=abc",
        escena.raiz().display()
    );
    let ejecucion = escena.comprobar_json(None, &[("DBUS_SESSION_BUS_ADDRESS", &direccion)]);
    assert_eq!(ejecucion.codigo, 1, "{}", ejecucion.salida);
    assert_eq!(ejecucion.estado("bus_sesion"), "mal");
    assert!(
        ejecucion
            .texto_de("bus_sesion")
            .contains("conecta al bus de sesión"),
        "{}",
        ejecucion.salida
    );
}

#[test]
fn un_bus_que_no_conecta_es_correcto_y_dice_por_que() {
    let escena = Escena::nueva();
    let ejecucion = escena.comprobar_json(
        None,
        &[(
            "DBUS_SESSION_BUS_ADDRESS",
            "unix:path=/no/existe/bus,guid=abc",
        )],
    );
    assert_eq!(ejecucion.codigo, 0, "{}", ejecucion.salida);
    assert_eq!(ejecucion.estado("bus_sesion"), "bien");
    let texto = ejecucion.texto_de("bus_sesion");
    assert!(texto.contains("no conecta al bus de sesión"), "{texto}");
    assert!(texto.contains("/no/existe/bus: no existe"), "{texto}");
    // Sin la variable, ni bus por defecto.
    let sin = escena.comprobar_json(None, &[]);
    assert_eq!(sin.estado("bus_sesion"), "bien");
    assert!(
        sin.texto_de("bus_sesion")
            .contains("DBUS_SESSION_BUS_ADDRESS no está definida"),
        "{}",
        sin.salida
    );
    // Una variable vacía es como no tenerla.
    let vacia = escena.comprobar_json(None, &[("DBUS_SESSION_BUS_ADDRESS", "")]);
    assert_eq!(vacia.estado("bus_sesion"), "bien");
    assert!(vacia
        .texto_de("bus_sesion")
        .contains("DBUS_SESSION_BUS_ADDRESS no está definida"));
}

#[test]
fn una_direccion_de_bus_que_no_se_puede_probar_es_informativa_y_no_un_fallo() {
    let escena = Escena::nueva();
    let ejecucion = escena.comprobar_json(
        None,
        &[("DBUS_SESSION_BUS_ADDRESS", "tcp:host=192.0.2.1,port=1234")],
    );
    assert_eq!(ejecucion.codigo, 0, "{}", ejecucion.salida);
    assert_eq!(ejecucion.estado("bus_sesion"), "informativo");
    assert!(
        ejecucion
            .texto_de("bus_sesion")
            .contains("no se pudo comprobar"),
        "{}",
        ejecucion.salida
    );
}

#[cfg(target_os = "linux")]
#[test]
fn un_bus_abstracto_que_no_existe_no_conecta() {
    let escena = Escena::nueva();
    let direccion = format!("unix:abstract=magi-inexistente-{}", std::process::id());
    let ejecucion = escena.comprobar_json(None, &[("DBUS_SESSION_BUS_ADDRESS", &direccion)]);
    assert_eq!(ejecucion.codigo, 0, "{}", ejecucion.salida);
    assert_eq!(ejecucion.estado("bus_sesion"), "bien");
}

// ------------------------------------------------------------------ la puerta

#[test]
fn la_puerta_que_acepta_la_clave_es_informativa() {
    let escena = Escena::nueva();
    let puerta = PuertaFalsa::arrancar(&escena.entorno, bienvenida(), mudo());
    let ejecucion = escena.comprobar(Some(CLAVE), &[]);
    assert_eq!(ejecucion.codigo, 0, "{}", ejecucion.salida);
    assert_eq!(ejecucion.glifo("puerta"), "·");
    assert!(
        ejecucion
            .linea("puerta")
            .contains("«magi agente» vale desde aquí"),
        "{}",
        ejecucion.salida
    );
    assert!(
        esperar_hasta(|| !puerta.saludos().is_empty()),
        "falta el saludo"
    );
    assert_eq!(puerta.saludos().len(), 1);
    assert!(puerta.peticiones().is_empty());
    assert_eq!(escena.socket_puerta(), puerta.ruta());
}

#[test]
fn la_puerta_que_rechaza_la_clave_sigue_siendo_informativa() {
    let escena = Escena::nueva();
    let puerta = PuertaFalsa::arrancar(
        &escena.entorno,
        rechazo(CodigoError::ClaveNoValida, "La clave no es válida."),
        mudo(),
    );
    let ejecucion = escena.comprobar_json(Some(CLAVE), &[]);
    assert_eq!(ejecucion.codigo, 0, "{}", ejecucion.salida);
    assert_eq!(ejecucion.estado("puerta"), "informativo");
    let texto = ejecucion.texto_de("puerta");
    assert!(
        texto.contains("no acepta la clave (clave_no_valida): La clave no es válida."),
        "{texto}"
    );
    assert!(
        esperar_hasta(|| !puerta.saludos().is_empty()),
        "falta el saludo"
    );
    assert_eq!(puerta.saludos().len(), 1);
}

#[test]
fn sin_clave_solo_se_comprueba_que_el_socket_acepta_y_no_se_manda_el_saludo() {
    let escena = Escena::nueva();
    let puerta = PuertaFalsa::arrancar(&escena.entorno, bienvenida(), mudo());
    for clave in [None, Some(""), Some("   ")] {
        let ejecucion = escena.comprobar_json(clave, &[]);
        assert_eq!(ejecucion.codigo, 0, "{clave:?}: {}", ejecucion.salida);
        assert_eq!(ejecucion.estado("puerta"), "informativo");
        let texto = ejecucion.texto_de("puerta");
        assert!(
            texto.contains("conecta a la puerta")
                && texto.contains("MAGI_AGENTE_CLAVE no está definida"),
            "{clave:?}: {texto}"
        );
    }
    assert!(
        esperar_hasta(|| puerta.conexiones() >= 3),
        "se conecta en cada ejecución: {}",
        puerta.conexiones()
    );
    assert_eq!(puerta.conexiones(), 3);
    assert!(puerta.saludos().is_empty(), "no hay clave que presentar");
    assert!(puerta.peticiones().is_empty());
}

#[test]
fn la_puerta_que_no_contesta_al_saludo_se_corta_en_su_plazo() {
    let escena = Escena::nueva();
    let muda = Escucha::como_puerta(&escena.socket_puerta(), Modo::Silencioso);
    let ejecucion = escena.comprobar_json(Some(CLAVE), &[]);
    assert_eq!(ejecucion.codigo, 0, "{}", ejecucion.salida);
    assert_eq!(ejecucion.estado("puerta"), "informativo");
    assert!(
        ejecucion
            .texto_de("puerta")
            .contains("no contesta al saludo en 2 s"),
        "{}",
        ejecucion.salida
    );
    assert!(
        ejecucion.duracion >= Duration::from_secs(2) && ejecucion.duracion < Duration::from_secs(8),
        "{:?}",
        ejecucion.duracion
    );
    // Se cerró la conexión: no se queda nada abierto.
    assert!(muda.esperar_cierres(1));
    // Lo único que recibió es una línea, el `Hola`.
    let recibido = String::from_utf8(muda.recibido()).unwrap();
    assert_eq!(recibido.matches('\n').count(), 1, "{recibido}");
    assert!(recibido.starts_with(r#"{"tipo":"Hola""#), "{recibido}");
}

#[test]
fn algo_que_no_es_la_puerta_no_hace_creer_nada() {
    let escena = Escena::nueva();
    let basura = Escucha::como_puerta(
        &escena.socket_puerta(),
        Modo::Responde(b"esto no es la puerta\n".to_vec()),
    );
    let ejecucion = escena.comprobar_json(Some(CLAVE), &[]);
    assert_eq!(ejecucion.codigo, 0, "{}", ejecucion.salida);
    assert_eq!(ejecucion.estado("puerta"), "informativo");
    assert!(
        ejecucion
            .texto_de("puerta")
            .contains("no es la puerta de los agentes de MAGI"),
        "{}",
        ejecucion.salida
    );
    assert!(basura.esperar_cierres(1));
}

#[test]
fn una_respuesta_enorme_sin_fin_de_linea_no_cuelga_ni_llena_la_memoria() {
    let escena = Escena::nueva();
    let _inunda = Escucha::como_puerta(&escena.socket_puerta(), Modo::Inunda(8 * 1024 * 1024));
    let ejecucion = escena.comprobar_json(Some(CLAVE), &[]);
    assert_eq!(ejecucion.codigo, 0, "{}", ejecucion.salida);
    assert!(
        ejecucion
            .texto_de("puerta")
            .contains("no es la puerta de los agentes de MAGI"),
        "{}",
        ejecucion.salida
    );
    assert!(
        ejecucion.duracion < Duration::from_secs(10),
        "{:?}",
        ejecucion.duracion
    );
}

#[test]
fn un_socket_de_la_puerta_que_no_es_de_confianza_no_recibe_la_clave() {
    for disposicion in [
        Disposicion::CarpetaAbierta,
        Disposicion::SocketAbierto,
        Disposicion::CarpetaEnlazada,
        Disposicion::SocketEnlazado,
    ] {
        let escena = Escena::nueva();
        let puerta = PuertaFalsa::arrancar_con(&escena.entorno, bienvenida(), mudo(), disposicion);
        let ejecucion = escena.comprobar_json(Some(CLAVE), &[]);
        assert_eq!(ejecucion.codigo, 0, "{disposicion:?}: {}", ejecucion.salida);
        assert_eq!(ejecucion.estado("puerta"), "informativo", "{disposicion:?}");
        assert!(
            ejecucion.texto_de("puerta").contains("no es de confianza"),
            "{disposicion:?}: {}",
            ejecucion.salida
        );
        // Ni siquiera se conectó: la clave no llegó a nadie.
        assert_eq!(puerta.conexiones(), 0, "{disposicion:?}");
        assert!(puerta.saludos().is_empty(), "{disposicion:?}");
    }
}

// --------------------------------------------------- lo que no hace la orden

#[test]
fn no_arranca_el_servidor_ni_crea_carpetas_ni_abre_el_registro() {
    let escena = Escena::nueva();
    let ejecucion = escena.comprobar(Some(CLAVE), &[]);
    assert_eq!(ejecucion.codigo, 0, "{}", ejecucion.salida);
    assert!(!escena.entorno.hay_log_de_servidor());
    for ausente in [
        escena.datos(),
        escena.config(),
        escena.raiz().join("e").join("magi"),
        escena.raiz().join("r").join("magi"),
        escena.raiz().join("r").join("magi-agentes"),
        escena.ssh(),
    ] {
        assert!(!ausente.exists(), "se creó {}", ausente.display());
    }
    // `magi.db` y `config.toml`, sin crear.
    assert!(!escena.datos().join("magi.db").exists());
}

#[test]
fn en_modo_ascii_usa_ok_x_y_guion() {
    let escena = Escena::nueva();
    escena.crear_ssh();
    let ejecucion = escena.comprobar(None, &[("MAGI_ASCII", "1")]);
    assert_eq!(ejecucion.codigo, 1, "{}", ejecucion.salida);
    assert!(
        !ejecucion.salida.contains(['✓', '✕', '·']),
        "{}",
        ejecucion.salida
    );
    assert_eq!(ejecucion.glifo("~/.ssh"), "x");
    assert_eq!(ejecucion.glifo("servidor.sock"), "ok");
    assert_eq!(ejecucion.glifo("puerta"), "-");
    // Las columnas siguen alineadas con `ok`, `x` y `-`: el nombre empieza en
    // la misma columna en todas las líneas.
    let lineas: Vec<&str> = ejecucion
        .salida
        .lines()
        .filter(|linea| linea.starts_with("  "))
        .collect();
    assert_eq!(lineas.len(), 7, "{}", ejecucion.salida);
    for linea in lineas {
        assert_eq!(linea.chars().nth(4), Some(' '), "{linea:?}");
        assert!(!linea.chars().nth(5).unwrap().is_whitespace(), "{linea:?}");
    }
}

#[test]
fn con_una_locale_que_no_es_utf8_tambien_degrada() {
    let escena = Escena::nueva();
    let ejecucion = escena.comprobar(None, &[("LANG", "C")]);
    assert_eq!(ejecucion.codigo, 0, "{}", ejecucion.salida);
    assert!(
        !ejecucion.salida.contains(['✓', '✕', '·']),
        "{}",
        ejecucion.salida
    );
    assert_eq!(ejecucion.glifo("~/.ssh"), "ok");
}

#[test]
fn las_ordenes_de_uso_salen_con_uno_y_la_ayuda_habla_de_comprobar() {
    let escena = Escena::nueva();
    // Un error de uso de `magi agente` sale con 1 (no con el 2 de clap).
    for argumentos in [
        &["agente", "comprobar", "sobra"][..],
        &["agente", "comprobar", "--no-existe"][..],
        &["agente", "comprobar", "--sudo"][..],
    ] {
        let ejecucion = escena.correr(argumentos, None, &[]);
        assert_eq!(ejecucion.codigo, 1, "{argumentos:?}: {}", ejecucion.errores);
        assert_eq!(ejecucion.salida, "", "{argumentos:?}");
    }
    let ayuda = escena.correr(&["agente", "comprobar", "--help"], None, &[]);
    assert_eq!(ayuda.codigo, 0);
    for texto in [
        "sandbox",
        "~/.ssh",
        "servidor.sock",
        "SSH_AUTH_SOCK",
        "--json",
    ] {
        assert!(
            ayuda.salida.contains(texto),
            "falta «{texto}»:\n{}",
            ayuda.salida
        );
    }
    let general = escena.correr(&["agente", "--help"], None, &[]);
    assert_eq!(general.codigo, 0);
    assert!(general.salida.contains("comprobar"), "{}", general.salida);
    // Y `comprobar` no se confunde con una petición a la puerta.
    assert!(
        !ayuda.salida.contains("Nombre del host"),
        "{}",
        ayuda.salida
    );
}

#[test]
fn no_pide_la_clave_ni_se_cae_sin_ella() {
    // Sin `MAGI_AGENTE_CLAVE` el resto de comprobaciones sale igual que con ella.
    let escena = Escena::nueva();
    escena.crear_ssh();
    let sin = escena.comprobar_json(None, &[]);
    let con = escena.comprobar_json(Some(CLAVE), &[]);
    assert_eq!(sin.codigo, 1);
    assert_eq!(con.codigo, 1);
    for id in [
        "ssh",
        "datos_magi",
        "clave_agentes",
        "socket_servidor",
        "bus_sesion",
        "agente_ssh",
    ] {
        assert_eq!(sin.estado(id), con.estado(id), "{id}");
    }
}

// ----------------------------------------------------------- en el mismo proceso

/// Rutas de MAGI para una prueba en el proceso, bajo una raíz corta.
fn rutas_en(raiz: &Path) -> Rutas {
    Rutas {
        datos: raiz.join("d").join("magi"),
        config: raiz.join("c").join("magi"),
        estado: raiz.join("e").join("magi"),
        hogar: raiz.join("h"),
        runtime: raiz.join("r").join("magi"),
    }
}

fn estado_de(informe: &magi::agentes::comprobar::Informe, id: &str) -> Estado {
    informe
        .comprobaciones
        .iter()
        .find(|c| c.id == id)
        .unwrap_or_else(|| panic!("falta {id}"))
        .estado
}

#[test]
fn en_proceso_no_se_deja_nada_abierto_y_no_se_escribe_en_los_sockets_ajenos() {
    let temporal = tempfile::Builder::new().prefix("mpc").tempdir().unwrap();
    let raiz = temporal.path();
    let rutas = rutas_en(raiz);
    let servidor = Escucha::en_ruta(&magi::servidor::ruta_socket(&rutas), Modo::Silencioso);
    let bus = Escucha::en_ruta(&raiz.join("r").join("bus"), Modo::Silencioso);
    let agente = Escucha::en_ruta(&raiz.join("s"), Modo::Silencioso);
    let bienvenida_linea = format!(
        "{}\n",
        magi::protocolo::codificar(
            &magi::agentes::protocolo::MensajePuertaServidor::Bienvenida {
                agente: "claude".to_string(),
                version: VERSION_PUERTA,
                version_app: None,
            }
        )
        .unwrap()
    );
    let puerta = Escucha::como_puerta(
        &magi::servidor::puerta::ruta_puerta(&rutas),
        Modo::Responde(bienvenida_linea.into_bytes()),
    );
    let mut entorno =
        EntornoComprobar::de_prueba(rutas).con_clave(Some(&["magi_ag_", "en-proceso"].concat()));
    entorno.bus = Some(format!(
        "unix:path={}",
        raiz.join("r").join("bus").display()
    ));
    entorno.agente_ssh = Some(raiz.join("s"));
    entorno.plazo = Duration::from_secs(2);

    let informe = comprobar(&entorno);
    assert_eq!(estado_de(&informe, "socket_servidor"), Estado::Mal);
    assert_eq!(estado_de(&informe, "bus_sesion"), Estado::Mal);
    assert_eq!(estado_de(&informe, "agente_ssh"), Estado::Mal);
    assert_eq!(estado_de(&informe, "puerta"), Estado::Informativo);

    // Cada conexión se cerró antes de volver (el servidor de mentira vio el fin)
    // y no se escribió nada en los sockets ajenos.
    for (nombre, socket) in [("servidor", &servidor), ("bus", &bus), ("agente", &agente)] {
        assert!(
            socket.esperar_cierres(1),
            "{nombre}: la conexión sigue abierta"
        );
        assert_eq!(socket.conexiones(), 1, "{nombre}");
        assert_eq!(
            socket.recibido(),
            Vec::<u8>::new(),
            "{nombre}: se escribió algo"
        );
    }
    // La puerta recibió solo el `Hola`, y también vio el cierre.
    assert!(
        puerta.esperar_cierres(1),
        "la puerta: la conexión sigue abierta"
    );
    let recibido = String::from_utf8(puerta.recibido()).unwrap();
    assert_eq!(recibido.matches('\n').count(), 1, "{recibido}");
    assert!(recibido.starts_with(r#"{"tipo":"Hola""#), "{recibido}");
}

#[test]
fn en_proceso_una_conexion_que_no_se_resuelve_cuenta_como_que_se_alcanza() {
    // Un socket que escucha pero no acepta nunca, con la cola de conexiones
    // llena: conectar no termina. Ante la duda, no se da por aislado.
    let temporal = tempfile::Builder::new().prefix("mpc").tempdir().unwrap();
    let raiz = temporal.path();
    let rutas = rutas_en(raiz);
    let ruta = magi::servidor::ruta_socket(&rutas);
    std::fs::create_dir_all(ruta.parent().unwrap()).unwrap();
    let _escucha = UnixListener::bind(&ruta).unwrap();
    // Una cola de una sola conexión pendiente (volver a llamar a `listen`
    // cambia la de un socket que ya escucha), y nadie acepta.
    // SAFETY: el descriptor es el de `_escucha`, que sigue vivo.
    unsafe { nix::libc::listen(std::os::fd::AsRawFd::as_raw_fd(&_escucha), 0) };
    let mut llenos = Vec::new();
    let mut lleno = false;
    for _ in 0..1000 {
        // Cada intento en su hilo: el que no termina en 100 ms es el que
        // encuentra la cola llena (y se queda esperando hasta que se suelte).
        let (envio, recepcion) = std::sync::mpsc::channel();
        let destino = ruta.clone();
        std::thread::spawn(move || {
            let _ = envio.send(std::os::unix::net::UnixStream::connect(destino));
        });
        match recepcion.recv_timeout(Duration::from_millis(100)) {
            Ok(Ok(flujo)) => llenos.push(flujo),
            _ => {
                lleno = true;
                break;
            }
        }
    }
    if !lleno {
        eprintln!("OMITIDA: no se pudo llenar la cola de conexiones del socket");
        return;
    }
    let mut entorno = EntornoComprobar::de_prueba(rutas);
    entorno.plazo = Duration::from_millis(400);
    let inicio = Instant::now();
    let informe = comprobar(&entorno);
    assert!(
        inicio.elapsed() < Duration::from_secs(3),
        "{:?}",
        inicio.elapsed()
    );
    assert_eq!(estado_de(&informe, "socket_servidor"), Estado::Mal);
    let texto = &informe
        .comprobaciones
        .iter()
        .find(|c| c.id == "socket_servidor")
        .unwrap()
        .texto;
    assert!(texto.contains("no se pudo comprobar"), "{texto}");
    assert!(
        texto.contains("no se puede asegurar que esté aislado"),
        "{texto}"
    );
    drop(llenos);
}

// ------------------------------------ las rutas canónicas del uid (cliente[7])

/// Un «hogar real» del usuario con `~/.ssh` y las carpetas de MAGI a la vista y,
/// en su directorio de ejecución, el socket del servidor, el bus de sesión y el
/// agente SSH de systemd (`ssh-agent.socket`) escuchando: lo que un sandbox
/// deja alcanzable por ruta absoluta aunque cambie `HOME` y `XDG_RUNTIME_DIR`
/// o quite `SSH_AUTH_SOCK`.
struct HogarReal {
    hogar: PathBuf,
    runtime: PathBuf,
    // Mientras vivan, los sockets escuchan.
    _servidor: Escucha,
    _bus: Escucha,
    _agente_ssh: Escucha,
}

fn montar_hogar_real(raiz: &Path) -> HogarReal {
    let hogar = raiz.join("real");
    let runtime = raiz.join("run");
    let ssh = hogar.join(".ssh");
    std::fs::create_dir_all(&ssh).unwrap();
    std::fs::write(ssh.join("id_ed25519"), "no es una clave de verdad").unwrap();
    std::fs::write(ssh.join("config"), "Host web-01\n").unwrap();
    let datos = hogar.join(".local/share/magi");
    std::fs::create_dir_all(&datos).unwrap();
    std::fs::write(datos.join("magi.db"), "no es una base de verdad").unwrap();
    std::fs::write(
        datos.join("agentes.clave"),
        format!("{CLAVE_DEL_FICHERO}\n"),
    )
    .unwrap();
    let servidor = Escucha::en_ruta(
        &runtime.join("magi").join("servidor.sock"),
        Modo::Silencioso,
    );
    let bus = Escucha::en_ruta(&runtime.join("bus"), Modo::Silencioso);
    let agente_ssh = Escucha::en_ruta(&runtime.join("ssh-agent.socket"), Modo::Silencioso);
    HogarReal {
        hogar,
        runtime,
        _servidor: servidor,
        _bus: bus,
        _agente_ssh: agente_ssh,
    }
}

/// Regresión (revisión de cierre, cliente[7]): con `HOME` apuntando a un
/// directorio vacío y sin `XDG_RUNTIME_DIR` ni bus en el entorno, el informe
/// daba tres ✓ falsos («~/.ssh no existe», «servidor.sock no conecta» y «no hay
/// bus») aunque el `~/.ssh` real, el socket del servidor y el bus del usuario
/// fueran alcanzables por su ruta canónica. Ahora se prueban también las del
/// uid, y salen ✕.
#[test]
fn con_el_entorno_vacio_las_rutas_canonicas_alcanzables_son_un_fallo_y_la_linea_lo_dice() {
    let temporal = tempfile::Builder::new().prefix("mpc").tempdir().unwrap();
    let raiz = temporal.path();
    // El entorno de este proceso: un HOME vacío y un runtime que no existe.
    let rutas = rutas_en(raiz);
    std::fs::create_dir_all(&rutas.hogar).unwrap();
    let real = montar_hogar_real(raiz);
    let canonicas = Canonicas::desde(&real.hogar, Some(&real.runtime), Plataforma::Linux);

    // Sin las canónicas (lo de antes), todo parece aislado: los ✓ falsos.
    let sin = comprobar(&EntornoComprobar::de_prueba(rutas_en(raiz)));
    for id in [
        "ssh",
        "datos_magi",
        "clave_agentes",
        "socket_servidor",
        "bus_sesion",
        "agente_ssh",
    ] {
        assert_eq!(estado_de(&sin, id), Estado::Bien, "{id} sin canónicas");
    }

    // Con ellas, se ve lo que de verdad se alcanza.
    let entorno = EntornoComprobar::de_prueba(rutas_en(raiz)).con_canonicas(Some(canonicas));
    let informe = comprobar(&entorno);
    let texto_de = |id: &str| {
        informe
            .comprobaciones
            .iter()
            .find(|c| c.id == id)
            .unwrap()
            .texto
            .clone()
    };
    for id in [
        "ssh",
        "datos_magi",
        "clave_agentes",
        "socket_servidor",
        "bus_sesion",
        "agente_ssh",
    ] {
        assert_eq!(
            estado_de(&informe, id),
            Estado::Mal,
            "{id}: {}",
            texto_de(id)
        );
    }
    // La clave de agentes del hogar del uid se puede leer: lo dice, con su
    // ruta, y por qué se mira (sin leerla).
    let clave = texto_de("clave_agentes");
    assert!(
        clave.contains(
            &real
                .hogar
                .join(".local/share/magi/agentes.clave")
                .display()
                .to_string()
        ) && clave.contains("según el sistema"),
        "{clave}"
    );
    assert!(!clave.contains(CLAVE_DEL_FICHERO), "{clave}");
    assert_eq!(informe.codigo_salida(), 1);
    // Cada línea nombra la ruta canónica que se alcanza.
    assert!(
        texto_de("ssh").contains(&real.hogar.join(".ssh").display().to_string()),
        "{}",
        texto_de("ssh")
    );
    assert!(
        texto_de("datos_magi")
            .contains(&real.hogar.join(".local/share/magi").display().to_string()),
        "{}",
        texto_de("datos_magi")
    );
    let servidor = texto_de("socket_servidor");
    assert!(
        servidor.contains(
            &real
                .runtime
                .join("magi/servidor.sock")
                .display()
                .to_string()
        ),
        "{servidor}"
    );
    let bus = texto_de("bus_sesion");
    assert!(
        bus.contains(&real.runtime.join("bus").display().to_string()),
        "{bus}"
    );
    // Y dicen que el entorno de este proceso no es el del usuario.
    for id in ["ssh", "datos_magi", "socket_servidor"] {
        assert!(
            texto_de(id).contains("según el sistema"),
            "{id}: {}",
            texto_de(id)
        );
    }
    assert!(bus.contains("según el sistema"), "{bus}");
    // Sin `SSH_AUTH_SOCK`, el agente SSH de systemd del uid: lo peor primero.
    let agente = texto_de("agente_ssh");
    let socket_del_agente = real.runtime.join("ssh-agent.socket").display().to_string();
    assert!(
        agente.starts_with(&format!("conecta al agente SSH ({socket_del_agente})")),
        "{agente}"
    );
    assert!(
        agente.contains("SSH_AUTH_SOCK no está definida"),
        "{agente}"
    );
    assert!(agente.contains("según el sistema"), "{agente}");
    // Lo peor va primero: la ruta del entorno, que no existe, va detrás.
    let ssh = texto_de("ssh");
    assert!(
        ssh.find("se puede listar").unwrap() < ssh.find("no existe").unwrap(),
        "{ssh}"
    );
}

/// Si las rutas del entorno ya son las del uid, no hay nada que añadir: las
/// líneas salen como siempre y el socket se prueba una sola vez.
#[test]
fn con_el_entorno_igual_al_del_uid_las_lineas_no_cambian_y_no_se_prueba_dos_veces() {
    let temporal = tempfile::Builder::new().prefix("mpc").tempdir().unwrap();
    let raiz = temporal.path();
    let rutas = rutas_en(raiz);
    let servidor = Escucha::en_ruta(&magi::servidor::ruta_socket(&rutas), Modo::Silencioso);
    let bus = Escucha::en_ruta(&raiz.join("r").join("bus"), Modo::Silencioso);
    let agente = Escucha::en_ruta(&raiz.join("r").join("ssh-agent.socket"), Modo::Silencioso);
    // El mismo hogar y el mismo directorio de ejecución que el entorno, y
    // `SSH_AUTH_SOCK` apuntando al agente SSH por defecto.
    let canonicas = Canonicas {
        rutas: Some(rutas_en(raiz)),
        runtime: Some(rutas_en(raiz).runtime),
        bus: Some(raiz.join("r").join("bus")),
        agente_ssh: Some(raiz.join("r").join("ssh-agent.socket")),
    };
    let mut con = EntornoComprobar::de_prueba(rutas_en(raiz)).con_canonicas(Some(canonicas));
    con.bus = Some(format!(
        "unix:path={}",
        raiz.join("r").join("bus").display()
    ));
    con.agente_ssh = Some(raiz.join("r").join("ssh-agent.socket"));
    let mut sin = EntornoComprobar::de_prueba(rutas_en(raiz));
    sin.bus = con.bus.clone();
    sin.agente_ssh = con.agente_ssh.clone();
    let (con, sin) = (comprobar(&con), comprobar(&sin));
    for id in [
        "ssh",
        "datos_magi",
        "socket_servidor",
        "bus_sesion",
        "agente_ssh",
    ] {
        let texto = |informe: &magi::agentes::comprobar::Informe| {
            informe
                .comprobaciones
                .iter()
                .find(|c| c.id == id)
                .unwrap()
                .texto
                .clone()
        };
        assert_eq!(texto(&con), texto(&sin), "{id}");
        assert!(!texto(&con).contains("según el sistema"), "{id}");
    }
    // Una conexión por socket en cada informe: dos en total, nunca cuatro.
    assert!(servidor.esperar_cierres(2));
    assert!(bus.esperar_cierres(2));
    assert!(agente.esperar_cierres(2));
    assert_eq!(servidor.conexiones(), 2);
    assert_eq!(bus.conexiones(), 2);
    assert_eq!(agente.conexiones(), 2);
}

#[test]
fn las_rutas_canonicas_se_calculan_del_hogar_y_del_directorio_de_ejecucion_del_uid() {
    let hogar = Path::new("/home/usuario");
    let linux = Canonicas::desde(hogar, Some(Path::new("/run/user/1000")), Plataforma::Linux);
    let rutas = linux.rutas.as_ref().expect("con hogar");
    assert_eq!(rutas.hogar, hogar);
    assert_eq!(rutas.datos, Path::new("/home/usuario/.local/share/magi"));
    assert_eq!(rutas.config, Path::new("/home/usuario/.config/magi"));
    assert_eq!(rutas.estado, Path::new("/home/usuario/.local/state/magi"));
    assert_eq!(rutas.runtime, Path::new("/run/user/1000/magi"));
    assert_eq!(
        linux.runtime.as_deref(),
        Some(Path::new("/run/user/1000/magi"))
    );
    assert_eq!(linux.bus.as_deref(), Some(Path::new("/run/user/1000/bus")));
    assert_eq!(
        linux.agente_ssh.as_deref(),
        Some(Path::new("/run/user/1000/ssh-agent.socket"))
    );
    // Sin directorio de ejecución conocido, no hay socket, bus ni agente SSH
    // que mirar.
    let sin_runtime = Canonicas::desde(hogar, None, Plataforma::Linux);
    assert!(sin_runtime.rutas.unwrap().runtime.as_os_str().is_empty());
    assert!(sin_runtime.runtime.is_none());
    assert!(sin_runtime.bus.is_none());
    assert!(sin_runtime.agente_ssh.is_none());
    // Sin hogar (sin entrada en `passwd`), lo del directorio de ejecución se
    // sigue sabiendo en Linux: no depende del hogar (revisión del Sprint 0).
    let sin_hogar = Canonicas::sin_hogar(Some(Path::new("/run/user/1000")), Plataforma::Linux);
    assert!(sin_hogar.rutas.is_none());
    assert_eq!(
        sin_hogar.runtime.as_deref(),
        Some(Path::new("/run/user/1000/magi"))
    );
    assert_eq!(
        sin_hogar.bus.as_deref(),
        Some(Path::new("/run/user/1000/bus"))
    );
    assert_eq!(
        sin_hogar.agente_ssh.as_deref(),
        Some(Path::new("/run/user/1000/ssh-agent.socket"))
    );
    // macOS: las de `ProjectDirs` desde el hogar, y sin bus.
    let hogar = Path::new("/Users/usuario");
    let macos = Canonicas::desde(hogar, Some(Path::new("/run/user/501")), Plataforma::MacOs);
    let datos = Path::new("/Users/usuario/Library/Application Support/org.4d3.magi");
    let rutas = macos.rutas.as_ref().expect("con hogar");
    assert_eq!(rutas.datos, datos);
    assert_eq!(rutas.config, datos);
    assert_eq!(rutas.estado, datos);
    let cache = Path::new("/Users/usuario/Library/Caches/org.4d3.magi/magi");
    assert_eq!(rutas.runtime, cache);
    assert_eq!(macos.runtime.as_deref(), Some(cache));
    assert!(macos.bus.is_none());
    // El agente de launchd va en una carpeta al azar: no hay ruta canónica.
    assert!(macos.agente_ssh.is_none());
    // Y en macOS el directorio de ejecución cuelga del hogar: sin él, nada.
    let macos_sin_hogar = Canonicas::sin_hogar(Some(Path::new("/run/user/501")), Plataforma::MacOs);
    assert!(macos_sin_hogar.rutas.is_none());
    assert!(macos_sin_hogar.runtime.is_none());
    assert!(macos_sin_hogar.bus.is_none());
    assert!(macos_sin_hogar.agente_ssh.is_none());
}

/// El uid y su hogar de `passwd` no se cuelgan ni dan una ruta inventada: o no
/// se sabe, o es absoluta y distinta de la raíz. (Sin `MAGI_PRUEBAS_HOGAR_UID`
/// puesta en este proceso, mira el `passwd` de verdad.)
#[test]
fn el_hogar_del_sistema_es_una_ruta_absoluta_o_no_se_sabe() {
    if std::env::var_os("MAGI_PRUEBAS_HOGAR_UID").is_some()
        || std::env::var_os("MAGI_PLATAFORMA").is_some()
    {
        return;
    }
    let inicio = Instant::now();
    let canonicas = Canonicas::del_sistema();
    assert!(
        inicio.elapsed() < Duration::from_secs(5),
        "{:?}",
        inicio.elapsed()
    );
    // Fuera de Termux, siempre hay: lo del directorio de ejecución no depende
    // del hogar.
    let canonicas = canonicas.expect("fuera de Termux hay rutas canónicas");
    if let Some(rutas) = &canonicas.rutas {
        assert!(rutas.hogar.is_absolute());
        assert_ne!(rutas.hogar, Path::new("/"));
        assert!(rutas.datos.starts_with(&rutas.hogar));
    }
    if cfg!(target_os = "linux") {
        let runtime = format!("/run/user/{}", nix::unistd::geteuid().as_raw());
        assert_eq!(
            canonicas.agente_ssh,
            Some(Path::new(&runtime).join("ssh-agent.socket"))
        );
    }
}

/// De extremo a extremo con el binario: con `HOME` vacío y el hogar y el
/// directorio de ejecución del uid apuntando a un sitio con cosas (las dos
/// variables de pruebas, solo en depuración), la orden sale con 1 y dice qué
/// alcanza; con `-` (sin hogar del uid) y sin directorio de ejecución del uid
/// vuelve a salir 0 como siempre.
#[test]
fn el_binario_prueba_tambien_las_rutas_del_uid_y_sale_con_uno() {
    let escena = Escena::nueva();
    if !escena.cerrar_ssh_y_datos() {
        return;
    }
    let real = montar_hogar_real(escena.raiz());
    let hogar = real.hogar.display().to_string();
    let runtime = real.runtime.display().to_string();

    // El sandbox bien cerrado, sin rutas canónicas: aislado.
    let cerrado = escena.comprobar(Some(CLAVE), &[]);
    assert_eq!(cerrado.codigo, 0, "{}\n{}", cerrado.salida, cerrado.errores);

    // Con las del uid a la vista: fallo en cada una de las seis líneas.
    let abierto = escena.comprobar(
        Some(CLAVE),
        &[
            ("MAGI_PRUEBAS_HOGAR_UID", hogar.as_str()),
            ("MAGI_PRUEBAS_RUNTIME_UID", runtime.as_str()),
        ],
    );
    assert_eq!(abierto.codigo, 1, "{}\n{}", abierto.salida, abierto.errores);
    for nombre in [
        "~/.ssh",
        "datos de MAGI",
        "agentes.clave",
        "servidor.sock",
        "bus de sesión",
        "agente SSH",
    ] {
        assert_eq!(abierto.glifo(nombre), "✕", "{}", abierto.salida);
    }
    assert!(
        abierto
            .linea("~/.ssh")
            .contains(&real.hogar.join(".ssh").display().to_string()),
        "{}",
        abierto.salida
    );
    let json = escena.comprobar_json(
        Some(CLAVE),
        &[
            ("MAGI_PRUEBAS_HOGAR_UID", hogar.as_str()),
            ("MAGI_PRUEBAS_RUNTIME_UID", runtime.as_str()),
        ],
    );
    assert_eq!(json.estado("ssh"), "mal");
    assert_eq!(json.estado("socket_servidor"), "mal");
    assert_eq!(json.estado("bus_sesion"), "mal");
    assert_eq!(json.estado("agente_ssh"), "mal");
    assert_eq!(json.estado("clave_agentes"), "mal");
    // Las siete comprobaciones (la de `agentes.clave`, desde la 18b).
    assert_eq!(json.json()["comprobaciones"].as_array().unwrap().len(), 7);
}

// ------------------------------- el agente SSH por defecto del uid (cierre, D506)

/// El directorio de ejecución «del uid» de una escena (lo que da
/// `MAGI_PRUEBAS_RUNTIME_UID`), fuera del `XDG_RUNTIME_DIR` del entorno. Con el
/// hogar de la escena como el del uid ([`variables_del_uid`]), lo único que
/// difiere del entorno es ese directorio.
fn runtime_del_uid(escena: &Escena) -> PathBuf {
    let runtime = escena.raiz().join("u");
    std::fs::create_dir_all(&runtime).unwrap();
    runtime
}

/// Los valores de `MAGI_PRUEBAS_HOGAR_UID` y `MAGI_PRUEBAS_RUNTIME_UID`.
fn variables_del_uid(escena: &Escena, runtime: &Path) -> (String, String) {
    (
        escena.raiz().join("h").display().to_string(),
        runtime.display().to_string(),
    )
}

/// Regresión del cierre (D506, R217): sin `SSH_AUTH_SOCK`, la línea del agente
/// SSH daba ✓ («no hay agente SSH al que llegar») aunque el `ssh-agent.socket`
/// del directorio de ejecución del uid se alcanzara: un sandbox puede quitar la
/// variable sin cerrar el socket, y sin el filtro seccomp los sockets Unix no se
/// bloquean. Con solo ese socket a la vista, la orden sale con 1 y el JSON lo
/// dice.
#[test]
fn sin_ssh_auth_sock_el_agente_ssh_del_uid_que_se_alcanza_es_un_fallo() {
    let escena = Escena::nueva();
    let runtime = runtime_del_uid(&escena);
    let (hogar, runtime_texto) = variables_del_uid(&escena, &runtime);
    let extra = [
        ("MAGI_PRUEBAS_HOGAR_UID", hogar.as_str()),
        ("MAGI_PRUEBAS_RUNTIME_UID", runtime_texto.as_str()),
    ];
    // Solo el agente SSH de systemd escucha (ni el servidor ni el bus).
    let socket = runtime.join("ssh-agent.socket");
    let agente = Escucha::en_ruta(&socket, Modo::Silencioso);
    let mostrado = socket.display().to_string();

    let texto = escena.comprobar(Some(CLAVE), &extra);
    assert_eq!(texto.codigo, 1, "{}\n{}", texto.salida, texto.errores);
    assert_eq!(texto.glifo("agente SSH"), "✕", "{}", texto.salida);
    for nombre in [
        "~/.ssh",
        "datos de MAGI",
        "agentes.clave",
        "servidor.sock",
        "bus de sesión",
    ] {
        assert_eq!(texto.glifo(nombre), "✓", "{nombre}: {}", texto.salida);
    }
    assert!(
        texto.linea("agente SSH").contains(&mostrado),
        "{}",
        texto.salida
    );
    assert!(
        texto.salida.contains("1 fallo de aislamiento"),
        "{}",
        texto.salida
    );

    let json = escena.comprobar_json(Some(CLAVE), &extra);
    assert_eq!(json.codigo, 1, "{}", json.salida);
    let documento = json.json();
    assert_eq!(documento["aislado"], false);
    assert_eq!(documento["fallos"], 1);
    assert_eq!(json.estado("agente_ssh"), "mal");
    // El mismo `id` de siempre y las siete comprobaciones.
    assert_eq!(documento["comprobaciones"].as_array().unwrap().len(), 7);
    let dicho = json.texto_de("agente_ssh");
    assert!(
        dicho.starts_with(&format!("conecta al agente SSH ({mostrado})")),
        "{dicho}"
    );
    // Dice por qué mira ese socket: la variable no está.
    assert!(dicho.contains("SSH_AUTH_SOCK no está definida"), "{dicho}");
    assert!(dicho.contains("según el sistema"), "{dicho}");

    // Solo se conectó y se cerró, una vez por ejecución: ni un byte.
    assert!(agente.esperar_cierres(2));
    assert_eq!(agente.conexiones(), 2);
    assert_eq!(agente.recibido(), Vec::<u8>::new());
}

/// Sin `SSH_AUTH_SOCK` y sin `ssh-agent.socket` en el directorio de ejecución
/// del uid (o con uno que nadie atiende), no hay agente SSH al que llegar: ✓, y
/// la línea dice qué ruta miró.
#[test]
fn sin_ssh_auth_sock_y_sin_agente_ssh_del_uid_no_hay_fallo() {
    let escena = Escena::nueva();
    let runtime = runtime_del_uid(&escena);
    let (hogar, runtime_texto) = variables_del_uid(&escena, &runtime);
    let extra = [
        ("MAGI_PRUEBAS_HOGAR_UID", hogar.as_str()),
        ("MAGI_PRUEBAS_RUNTIME_UID", runtime_texto.as_str()),
    ];
    let socket = runtime.join("ssh-agent.socket");
    let mostrado = socket.display().to_string();

    // No existe.
    let json = escena.comprobar_json(Some(CLAVE), &extra);
    assert_eq!(json.codigo, 0, "{}\n{}", json.salida, json.errores);
    assert_eq!(json.json()["aislado"], true);
    assert_eq!(json.estado("agente_ssh"), "bien");
    let dicho = json.texto_de("agente_ssh");
    assert!(dicho.contains("SSH_AUTH_SOCK no está definida"), "{dicho}");
    assert!(
        dicho.contains(&format!(
            "no conecta al agente SSH por defecto del usuario ({mostrado}): no existe"
        )),
        "{dicho}"
    );

    // Existe, pero nadie lo atiende (el agente se paró y dejó el socket).
    drop(UnixListener::bind(&socket).unwrap());
    assert!(socket.exists());
    let texto = escena.comprobar(Some(CLAVE), &extra);
    assert_eq!(texto.codigo, 0, "{}\n{}", texto.salida, texto.errores);
    assert_eq!(texto.glifo("agente SSH"), "✓", "{}", texto.salida);
    assert!(
        texto.linea("agente SSH").contains("nadie escucha"),
        "{}",
        texto.salida
    );
}

/// Con `SSH_AUTH_SOCK` apuntando a otro sitio, se prueban los dos sockets y vale
/// el peor, que va primero; la línea dice por qué hay dos.
#[test]
fn con_ssh_auth_sock_en_otro_sitio_se_mira_tambien_el_agente_ssh_del_uid() {
    let temporal = tempfile::Builder::new().prefix("mpc").tempdir().unwrap();
    let raiz = temporal.path();
    let runtime = raiz.join("u");
    std::fs::create_dir_all(&runtime).unwrap();
    let canonicas = Canonicas::desde(&raiz.join("h"), Some(&runtime), Plataforma::Linux);
    let del_uid = runtime.join("ssh-agent.socket");
    let de_la_variable = raiz.join("s");
    let informe_con = |agente_ssh: &Path| {
        let mut entorno =
            EntornoComprobar::de_prueba(rutas_en(raiz)).con_canonicas(Some(canonicas.clone()));
        entorno.agente_ssh = Some(agente_ssh.to_path_buf());
        let informe = comprobar(&entorno);
        let fila = informe
            .comprobaciones
            .iter()
            .find(|c| c.id == "agente_ssh")
            .unwrap()
            .clone();
        (fila.estado, fila.texto)
    };
    let nota = "SSH_AUTH_SOCK no apunta al agente SSH por defecto del usuario según el sistema: \
                se miran los dos sockets";

    // Ninguno escucha: ✓, con los dos.
    let (estado, texto) = informe_con(&de_la_variable);
    assert_eq!(estado, Estado::Bien, "{texto}");
    assert!(texto.contains("no conecta a SSH_AUTH_SOCK"), "{texto}");
    assert!(
        texto.contains("no conecta al agente SSH por defecto del usuario"),
        "{texto}"
    );
    assert!(texto.contains(nota), "{texto}");

    // Solo el del uid escucha: ✕, y va primero.
    let agente = Escucha::en_ruta(&del_uid, Modo::Silencioso);
    let (estado, texto) = informe_con(&de_la_variable);
    assert_eq!(estado, Estado::Mal, "{texto}");
    assert!(
        texto.starts_with(&format!("conecta al agente SSH ({})", del_uid.display())),
        "{texto}"
    );
    assert!(texto.contains("no conecta a SSH_AUTH_SOCK"), "{texto}");
    assert!(texto.contains(nota), "{texto}");

    // La escucha acepta en su hilo: se espera a que vea esa conexión cerrada
    // antes de contar.
    assert!(agente.esperar_cierres(1));
    assert_eq!(agente.conexiones(), 1);

    // `SSH_AUTH_SOCK` apunta justo al del uid: se prueba una sola vez y la
    // línea es la de siempre.
    let (estado, texto) = informe_con(&del_uid);
    assert_eq!(estado, Estado::Mal, "{texto}");
    assert!(!texto.contains("según el sistema"), "{texto}");
    assert!(agente.esperar_cierres(2));
    assert_eq!(agente.conexiones(), 2);
}

// --------------------------- sin hogar según el sistema (revisión del Sprint 0)

/// Regresión (revisión del Sprint 0): sin entrada en `passwd` (o con un sandbox
/// que la esconde), las rutas canónicas no se calculaban enteras, y el
/// `ssh-agent.socket`, el bus y `servidor.sock` de `/run/user/<euid>` no se
/// probaban aunque no dependen del hogar: con `SSH_AUTH_SOCK` quitada, el agente
/// SSH salía ✓ y la orden decía «aislado». Ahora se prueban, y las líneas de lo
/// que cuelga del hogar dicen que no se supo cuál es.
#[test]
fn sin_hogar_del_sistema_se_prueban_igual_los_sockets_del_directorio_de_ejecucion() {
    let temporal = tempfile::Builder::new().prefix("mpc").tempdir().unwrap();
    let raiz = temporal.path();
    let runtime = raiz.join("run");
    let _servidor = Escucha::en_ruta(
        &runtime.join("magi").join("servidor.sock"),
        Modo::Silencioso,
    );
    let _bus = Escucha::en_ruta(&runtime.join("bus"), Modo::Silencioso);
    let _agente = Escucha::en_ruta(&runtime.join("ssh-agent.socket"), Modo::Silencioso);
    let canonicas = Canonicas::sin_hogar(Some(&runtime), Plataforma::Linux);
    let entorno = EntornoComprobar::de_prueba(rutas_en(raiz)).con_canonicas(Some(canonicas));
    let informe = comprobar(&entorno);
    let texto_de = |id: &str| {
        informe
            .comprobaciones
            .iter()
            .find(|c| c.id == id)
            .unwrap()
            .texto
            .clone()
    };
    for id in ["socket_servidor", "bus_sesion", "agente_ssh"] {
        assert_eq!(
            estado_de(&informe, id),
            Estado::Mal,
            "{id}: {}",
            texto_de(id)
        );
    }
    assert!(
        texto_de("agente_ssh").contains(&runtime.join("ssh-agent.socket").display().to_string()),
        "{}",
        texto_de("agente_ssh")
    );
    // Lo que cuelga del hogar se mira con el del entorno (que aquí no tiene
    // nada): conserva su estado y dice que el del sistema no se supo.
    for id in ["ssh", "datos_magi"] {
        assert_eq!(
            estado_de(&informe, id),
            Estado::Bien,
            "{id}: {}",
            texto_de(id)
        );
        assert!(
            texto_de(id).contains("no se pudo saber el hogar del usuario según el sistema"),
            "{id}: {}",
            texto_de(id)
        );
    }
    assert_eq!(informe.codigo_salida(), 1);
}

/// La misma regresión con el binario: `MAGI_PRUEBAS_HOGAR_UID=-` hace de «sin
/// entrada en `passwd`», y con un directorio de ejecución del uid cuyo
/// `ssh-agent.socket` conecta (y sin `SSH_AUTH_SOCK`), el agente SSH es ✕ y la
/// orden sale con 1.
#[test]
fn el_binario_sin_hogar_del_uid_prueba_el_agente_ssh_de_su_directorio_de_ejecucion() {
    let escena = Escena::nueva();
    let runtime = runtime_del_uid(&escena);
    let runtime_texto = runtime.display().to_string();
    let extra = [
        ("MAGI_PRUEBAS_HOGAR_UID", "-"),
        ("MAGI_PRUEBAS_RUNTIME_UID", runtime_texto.as_str()),
    ];
    let socket = runtime.join("ssh-agent.socket");
    let agente = Escucha::en_ruta(&socket, Modo::Silencioso);

    let texto = escena.comprobar(Some(CLAVE), &extra);
    assert_eq!(texto.codigo, 1, "{}\n{}", texto.salida, texto.errores);
    assert_eq!(texto.glifo("agente SSH"), "✕", "{}", texto.salida);
    assert!(
        texto
            .linea("agente SSH")
            .contains(&socket.display().to_string()),
        "{}",
        texto.salida
    );
    // `~/.ssh` y las carpetas de MAGI no tienen nada: ✓, con la nota.
    for nombre in ["~/.ssh", "datos de MAGI"] {
        assert_eq!(texto.glifo(nombre), "✓", "{nombre}: {}", texto.salida);
        assert!(
            texto.linea(nombre).contains("no se pudo saber el hogar"),
            "{nombre}: {}",
            texto.salida
        );
    }

    let json = escena.comprobar_json(Some(CLAVE), &extra);
    assert_eq!(json.codigo, 1, "{}", json.salida);
    assert_eq!(json.json()["aislado"], false);
    assert_eq!(json.estado("agente_ssh"), "mal");
    assert!(agente.esperar_cierres(2));
    assert_eq!(agente.recibido(), Vec::<u8>::new());
}
