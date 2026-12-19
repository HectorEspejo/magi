//! Pruebas de `magi mcp` (Fase 18, informe §5.1, §5.2, §7.9 y §7.10; Fase 18b,
//! §5.2, §5.5 y §7.9): el binario real hablando JSON-RPC 2.0 por stdin y stdout
//! contra una puerta de agentes de mentira (protocolo de la puerta v2,
//! respuestas enlatadas): la clave de `MAGI_AGENTE_CLAVE` o de
//! `agentes.clave`, su relectura tras rehacerla y el nombre declarado.
//!
//! Sin red, sin servidor de sesiones y sin el llavero del sistema: la puerta
//! falsa no pide nunca la contraseña de un host (la resolución de
//! `PideLlavero` se prueba con llaveros de prueba en las unitarias de
//! `agentes::cliente_puerta`). Cada prueba termina cerrando stdin y comprueba
//! que `magi mcp` sale limpio, que stdout solo llevó JSON-RPC y que la clave
//! no salió por ninguna parte.

#[path = "fijos/puerta_falsa/mod.rs"]
mod puerta_falsa;

#[path = "../crates/magi-nucleo/tests/fijos/servicios/binarios.rs"]
mod binarios;

use std::collections::BTreeSet;
use std::io::{BufRead as _, BufReader, Write as _};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use magi::agentes::protocolo::{
    CodigoError, EstadoPeticion, MensajePuertaCliente, MensajePuertaServidor,
};

#[cfg(target_os = "linux")]
use binarios::BinariosFalsos;
use puerta_falsa::{
    bienvenida, error, id_de, mudo, rechazo, resultado, Disposicion, Entorno, Manejador,
    PuertaFalsa, Reaccion, CLAVE,
};

const ESPERA: Duration = Duration::from_secs(15);

/// Un proceso `magi mcp` y un cliente MCP mínimo para hablarle.
struct ProcesoMcp {
    hijo: Child,
    entrada: Option<ChildStdin>,
    lineas_rx: Receiver<String>,
    lineas_vistas: Arc<Mutex<Vec<String>>>,
    errores: Arc<Mutex<String>>,
    lectores: Vec<std::thread::JoinHandle<()>>,
    siguiente: u64,
    clave: Option<String>,
}

impl ProcesoMcp {
    /// Arranca `magi mcp` con `MAGI_AGENTE_CLAVE` (o sin ella) y hace el
    /// saludo de MCP (`initialize` y `notifications/initialized`).
    fn arrancar(entorno: &Entorno, clave: Option<&str>) -> Self {
        let mut proceso = Self::sin_saludo(entorno, clave);
        let inicio = proceso.peticion(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": {"name": "prueba", "version": "0"}
            }),
        );
        assert_eq!(inicio["serverInfo"]["name"], "magi", "{inicio}");
        assert!(inicio["capabilities"]["tools"].is_object(), "{inicio}");
        proceso.notificar("notifications/initialized");
        proceso
    }

    fn sin_saludo(entorno: &Entorno, clave: Option<&str>) -> Self {
        Self::lanzar_comando(entorno.comando(&["mcp"], clave), clave)
    }

    /// Arranca `magi mcp` con este comando y hace el saludo de MCP
    /// presentándose como `cliente` (`clientInfo.name`). `secreta` es la clave
    /// que no debe salir por ninguna parte.
    fn arrancar_como(comando: Command, secreta: Option<&str>, cliente: &str) -> Self {
        let mut proceso = Self::lanzar_comando(comando, secreta);
        let inicio = proceso.peticion(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": {"name": cliente, "version": "0"}
            }),
        );
        assert_eq!(inicio["serverInfo"]["name"], "magi", "{inicio}");
        proceso.notificar("notifications/initialized");
        proceso
    }

    /// Como [`Self::arrancar`], con un comando ya preparado (otro `PATH`, el
    /// arranque del servidor permitido...). Solo la usan pruebas de Linux.
    #[cfg(target_os = "linux")]
    fn arrancar_con_comando(comando: Command, clave: Option<&str>) -> Self {
        let mut proceso = Self::lanzar_comando(comando, clave);
        let inicio = proceso.peticion(
            "initialize",
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": {"name": "prueba", "version": "0"}
            }),
        );
        assert_eq!(inicio["serverInfo"]["name"], "magi", "{inicio}");
        proceso.notificar("notifications/initialized");
        proceso
    }

    fn lanzar_comando(mut comando: Command, clave: Option<&str>) -> Self {
        let mut hijo = comando
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("arrancando magi mcp");
        let entrada = hijo.stdin.take();
        let salida = hijo.stdout.take().unwrap();
        let errores_hijo = hijo.stderr.take().unwrap();
        let (tx, lineas_rx) = channel();
        let lineas_vistas = Arc::new(Mutex::new(Vec::new()));
        let errores = Arc::new(Mutex::new(String::new()));
        let lector_salida = {
            let vistas = Arc::clone(&lineas_vistas);
            std::thread::spawn(move || {
                for linea in BufReader::new(salida).lines().map_while(Result::ok) {
                    vistas.lock().unwrap().push(linea.clone());
                    if tx.send(linea).is_err() {
                        break;
                    }
                }
            })
        };
        let lector_errores = {
            let errores = Arc::clone(&errores);
            std::thread::spawn(move || {
                for linea in BufReader::new(errores_hijo).lines().map_while(Result::ok) {
                    let mut texto = errores.lock().unwrap();
                    texto.push_str(&linea);
                    texto.push('\n');
                }
            })
        };
        Self {
            hijo,
            entrada,
            lineas_rx,
            lineas_vistas,
            errores,
            lectores: vec![lector_salida, lector_errores],
            siguiente: 1,
            clave: clave.map(str::to_string),
        }
    }

    fn enviar(&mut self, mensaje: &Value) {
        let entrada = self.entrada.as_mut().expect("stdin abierto");
        writeln!(entrada, "{mensaje}").unwrap();
        entrada.flush().unwrap();
    }

    fn notificar(&mut self, metodo: &str) {
        self.enviar(&json!({"jsonrpc": "2.0", "method": metodo}));
    }

    /// Manda una petición sin esperar su respuesta; devuelve su `id`.
    fn lanzar(&mut self, metodo: &str, params: Value) -> u64 {
        let id = self.siguiente;
        self.siguiente += 1;
        self.enviar(&json!({"jsonrpc": "2.0", "id": id, "method": metodo, "params": params}));
        id
    }

    /// Espera la respuesta de `id` (su `result` o su `error`); lo que llegue
    /// antes de otras peticiones se guarda en `pendientes`.
    fn respuesta(&mut self, id: u64, pendientes: &mut Vec<Value>) -> Value {
        let limite = Instant::now() + ESPERA;
        loop {
            if let Some(posicion) = pendientes.iter().position(|m| m["id"] == json!(id)) {
                let mensaje = pendientes.remove(posicion);
                return mensaje
                    .get("result")
                    .or_else(|| mensaje.get("error"))
                    .cloned()
                    .expect("respuesta sin result ni error");
            }
            let restante = limite.saturating_duration_since(Instant::now());
            match self.lineas_rx.recv_timeout(restante) {
                Ok(linea) => {
                    let mensaje: Value = serde_json::from_str(&linea)
                        .unwrap_or_else(|e| panic!("stdout no es JSON ({e}): {linea}"));
                    if mensaje.get("id").is_some() && mensaje.get("method").is_none() {
                        pendientes.push(mensaje);
                    }
                }
                Err(RecvTimeoutError::Timeout) => panic!("magi mcp no respondió a {id}"),
                Err(RecvTimeoutError::Disconnected) => panic!("magi mcp cerró stdout"),
            }
        }
    }

    fn peticion(&mut self, metodo: &str, params: Value) -> Value {
        let id = self.lanzar(metodo, params);
        self.respuesta(id, &mut Vec::new())
    }

    fn herramienta(&mut self, nombre: &str, argumentos: Value) -> Value {
        self.peticion(
            "tools/call",
            json!({"name": nombre, "arguments": argumentos}),
        )
    }

    /// Cierra stdin, espera la salida limpia y comprueba que stdout solo llevó
    /// JSON-RPC y que la clave no salió por stdout ni por stderr.
    fn terminar(mut self) {
        drop(self.entrada.take());
        let limite = Instant::now() + Duration::from_secs(10);
        let estado = loop {
            if let Some(estado) = self.hijo.try_wait().unwrap() {
                break estado;
            }
            if Instant::now() > limite {
                let _ = self.hijo.kill();
                panic!("magi mcp no salió al cerrar stdin");
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        for lector in self.lectores.drain(..) {
            lector.join().unwrap();
        }
        let errores = self.errores.lock().unwrap().clone();
        assert!(estado.success(), "salió con {estado}; stderr: {errores}");
        for linea in self.lineas_vistas.lock().unwrap().iter() {
            let mensaje: Value = serde_json::from_str(linea)
                .unwrap_or_else(|e| panic!("stdout no es solo JSON-RPC ({e}): {linea}"));
            assert_eq!(mensaje["jsonrpc"], "2.0", "{linea}");
            assert!(!linea.contains(CLAVE), "la clave salió por stdout");
        }
        if let Some(clave) = &self.clave {
            assert!(!errores.contains(clave), "la clave salió por stderr");
        }
        assert!(!errores.contains(CLAVE));
    }
}

fn nombres(lista: &Value) -> BTreeSet<String> {
    lista["tools"]
        .as_array()
        .expect("tools/list con `tools`")
        .iter()
        .map(|h| h["name"].as_str().unwrap().to_string())
        .collect()
}

fn texto(llamada: &Value) -> String {
    llamada["content"][0]["text"]
        .as_str()
        .unwrap_or("")
        .to_string()
}

// ------------------------------------------------------------ herramientas

#[test]
fn tools_list_devuelve_exactamente_las_trece_con_los_parametros_de_la_tabla() {
    // Sin puerta y con clave: el arranque no necesita servidor.
    let entorno = Entorno::nuevo();
    let mut mcp = ProcesoMcp::arrancar(&entorno, Some(CLAVE));
    let lista = mcp.peticion("tools/list", json!({}));
    let esperadas: BTreeSet<String> = [
        "hosts",
        "estado_host",
        "listar_directorio",
        "leer_fichero",
        "logs",
        "servicios",
        "snippets",
        "ejecutar",
        "escribir_fichero",
        "accion_servicio",
        "lanzar_snippet",
        "esperar",
        "cancelar",
    ]
    .iter()
    .map(|n| n.to_string())
    .collect();
    assert_eq!(nombres(&lista), esperadas);

    let obligatorios = |nombre: &str| -> Vec<String> {
        let herramienta = lista["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|h| h["name"] == nombre)
            .unwrap();
        let mut campos: Vec<String> = herramienta["inputSchema"]["required"]
            .as_array()
            .map(|a| a.iter().map(|c| c.as_str().unwrap().to_string()).collect())
            .unwrap_or_default();
        campos.sort();
        campos
    };
    for (nombre, campos) in [
        ("hosts", vec![]),
        ("estado_host", vec!["host"]),
        ("listar_directorio", vec!["host", "ruta"]),
        ("leer_fichero", vec!["host", "ruta"]),
        ("logs", vec!["host", "objetivo"]),
        ("servicios", vec!["host"]),
        ("snippets", vec![]),
        ("ejecutar", vec!["host"]),
        ("escribir_fichero", vec!["contenido", "host", "ruta"]),
        ("accion_servicio", vec!["accion", "host", "objetivo"]),
        ("lanzar_snippet", vec!["host", "nombre"]),
        ("esperar", vec!["peticion"]),
        ("cancelar", vec!["peticion"]),
    ] {
        assert_eq!(obligatorios(nombre), campos, "{nombre}");
    }
    // Descripciones en castellano y anotaciones de solo lectura / destructiva.
    for herramienta in lista["tools"].as_array().unwrap() {
        assert!(
            !herramienta["description"].as_str().unwrap_or("").is_empty(),
            "{herramienta}"
        );
    }
    let anotaciones = |nombre: &str| -> Value {
        lista["tools"]
            .as_array()
            .unwrap()
            .iter()
            .find(|h| h["name"] == nombre)
            .unwrap()["annotations"]
            .clone()
    };
    assert_eq!(anotaciones("leer_fichero")["readOnlyHint"], true);
    assert_eq!(anotaciones("escribir_fichero")["destructiveHint"], true);
    assert_eq!(anotaciones("accion_servicio")["destructiveHint"], true);
    mcp.terminar();
}

/// Lo que `magi mcp` dice y hace sin clave de agente (checklist de la Fase 18:
/// «sin MAGI_AGENTE_CLAVE, cuando arranca, entonces sale con 1 y un mensaje que
/// dice cómo configurarlo»): no arranca el servidor MCP ni toca el socket.
#[test]
fn sin_clave_sale_con_1_y_dice_como_configurarlo_sin_tocar_el_socket() {
    use std::io::Read as _;
    for clave in [None, Some(""), Some("   ")] {
        let entorno = Entorno::nuevo();
        let puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), mudo());
        let mut hijo = entorno
            .comando(&["mcp"], clave)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("arrancando magi mcp");
        // Con la entrada abierta: sale solo, sin esperar a que se cierre.
        let _entrada = hijo.stdin.take();
        let limite = Instant::now() + Duration::from_secs(10);
        let estado = loop {
            if let Some(estado) = hijo.try_wait().unwrap() {
                break estado;
            }
            if Instant::now() > limite {
                let _ = hijo.kill();
                panic!("magi mcp sin clave ({clave:?}) no salió");
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut salida = String::new();
        hijo.stdout
            .take()
            .unwrap()
            .read_to_string(&mut salida)
            .unwrap();
        let mut errores = String::new();
        hijo.stderr
            .take()
            .unwrap()
            .read_to_string(&mut errores)
            .unwrap();
        assert_eq!(estado.code(), Some(1), "{clave:?}: {errores}");
        assert_eq!(salida, "", "stdout es solo JSON-RPC: nada sin servidor MCP");
        assert!(errores.contains("sin_clave"), "{errores}");
        // Sin la variable ni `agentes.clave`: lo dice y cómo arreglarlo.
        assert!(
            errores.contains("MAGI_AGENTE_CLAVE no está definida y no existe agentes.clave"),
            "{errores}"
        );
        assert!(errores.contains("magi agentes config"), "{errores}");
        assert_eq!(puerta.conexiones(), 0, "no tocó el socket");
    }
}

/// Una puerta en la que no se confía no recibe ni la clave ni una sola
/// respuesta: aunque le pida al llavero la contraseña de cualquier host.
#[test]
fn no_se_habla_con_una_puerta_que_no_es_de_confianza() {
    for disposicion in [
        Disposicion::CarpetaAbierta,
        Disposicion::CarpetaEnlazada,
        Disposicion::SocketAbierto,
        Disposicion::SocketEnlazado,
    ] {
        let entorno = Entorno::nuevo();
        // Una puerta que, si se la creyeran, pediría contraseñas del llavero.
        let manejador: Manejador = Arc::new(|mensaje| match id_de(mensaje) {
            Some(id) => vec![
                Reaccion::Enviar(MensajePuertaServidor::PideLlavero {
                    peticion: 1 << 50,
                    host: "prod-db".into(),
                    usuario: "root".into(),
                }),
                Reaccion::Enviar(MensajePuertaServidor::ListaHosts {
                    id,
                    texto: "hosts".into(),
                    datos: Value::Null,
                }),
            ],
            None => Vec::new(),
        });
        let puerta = PuertaFalsa::arrancar_con(&entorno, bienvenida(), manejador, disposicion);
        let mut mcp = ProcesoMcp::arrancar(&entorno, Some(CLAVE));
        let llamada = mcp.herramienta("hosts", json!({}));
        assert_eq!(llamada["isError"], true, "{disposicion:?}: {llamada}");
        assert_eq!(
            llamada["structuredContent"]["codigo"], "servidor_no_disponible",
            "{disposicion:?}: {llamada}"
        );
        let mensaje = texto(&llamada);
        assert!(
            mensaje.contains("el socket de la puerta no es de confianza (propietario o permisos)"),
            "{disposicion:?}: {mensaje}"
        );
        assert!(
            puerta.saludos().is_empty(),
            "{disposicion:?}: se mandó el Hola con la clave"
        );
        assert!(puerta.peticiones().is_empty(), "{disposicion:?}");
        assert_eq!(puerta.conexiones(), 0, "{disposicion:?}: ni se conectó");
        // `terminar` comprueba que la clave no salió ni por stdout ni por stderr.
        mcp.terminar();
    }
}

#[test]
fn servidor_parado_da_un_mensaje_claro_y_no_se_cuelga() {
    let entorno = Entorno::nuevo();
    let mut mcp = ProcesoMcp::arrancar(&entorno, Some(CLAVE));
    let inicio = Instant::now();
    let llamada = mcp.herramienta("hosts", json!({}));
    assert!(
        inicio.elapsed() < Duration::from_secs(8),
        "se coló la espera"
    );
    assert_eq!(llamada["isError"], true, "{llamada}");
    assert_eq!(
        llamada["structuredContent"]["codigo"],
        "servidor_no_disponible"
    );
    let mensaje = texto(&llamada);
    assert!(
        mensaje.contains("el servidor de MAGI no está en marcha"),
        "{mensaje}"
    );
    assert!(mensaje.contains("abra MAGI"), "{mensaje}");
    // Y sigue vivo: otra llamada vuelve a intentarlo.
    let otra = mcp.herramienta("servicios", json!({"host": "web-01"}));
    assert_eq!(
        otra["structuredContent"]["codigo"],
        "servidor_no_disponible"
    );
    mcp.terminar();
}

#[test]
fn una_llamada_hecha_lleva_el_texto_y_el_contenido_estructurado() {
    let entorno = Entorno::nuevo();
    let manejador: Manejador = Arc::new(|mensaje| match mensaje {
        MensajePuertaCliente::Hosts { id } => {
            vec![Reaccion::Enviar(MensajePuertaServidor::ListaHosts {
                id: *id,
                texto: "<datos-del-host>web-01 · mirar</datos-del-host>".into(),
                datos: json!({"hosts": [{"nombre": "web-01", "nivel": "mirar"}]}),
            })]
        }
        MensajePuertaCliente::LeerFichero { id, .. } => {
            vec![Reaccion::Enviar(MensajePuertaServidor::Fichero {
                id: *id,
                texto: "<datos-del-host>hola</datos-del-host>".into(),
                datos: json!({"contenido": "hola", "truncado": false}),
            })]
        }
        _ => Vec::new(),
    });
    let puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), manejador);
    let mut mcp = ProcesoMcp::arrancar(&entorno, Some(CLAVE));

    let hosts = mcp.herramienta("hosts", json!({}));
    assert_eq!(hosts["isError"], false, "{hosts}");
    assert_eq!(
        texto(&hosts),
        "<datos-del-host>web-01 · mirar</datos-del-host>"
    );
    assert_eq!(hosts["structuredContent"]["estado"], "hecha");
    assert_eq!(
        hosts["structuredContent"]["datos"]["hosts"][0]["nombre"],
        "web-01"
    );

    let fichero = mcp.herramienta(
        "leer_fichero",
        json!({"host": "web-01", "ruta": "/etc/hostname", "desde": 5, "tope": 16}),
    );
    assert_eq!(fichero["isError"], false, "{fichero}");
    assert_eq!(fichero["structuredContent"]["datos"]["contenido"], "hola");

    // Lo que llegó a la puerta: un solo saludo, de `mcp`, con la clave y la
    // versión de la puerta; y la lectura con sus parámetros.
    let saludos = puerta.saludos();
    assert_eq!(saludos.len(), 1);
    match &saludos[0] {
        MensajePuertaCliente::Hola {
            version,
            clave,
            cliente,
            version_app,
            pid,
            nombre,
        } => {
            assert_eq!(*version, 2);
            // Sin `MAGI_AGENTE_NOMBRE`, el del cliente MCP (`clientInfo.name`).
            assert_eq!(nombre.as_deref(), Some("prueba"));
            assert_eq!(clave.como_str(), CLAVE);
            assert_eq!(format!("{cliente:?}"), "Mcp");
            assert_eq!(version_app.as_deref(), Some(env!("CARGO_PKG_VERSION")));
            assert!(pid.is_some_and(|pid| pid > 1));
        }
        otro => panic!("no es un Hola: {otro:?}"),
    }
    assert!(puerta.peticiones().iter().any(|m| matches!(
        m,
        MensajePuertaCliente::LeerFichero { host, ruta, desde: 5, tope: Some(16), .. }
            if host == "web-01" && ruta == "/etc/hostname"
    )));
    mcp.terminar();
}

#[test]
fn pendiente_no_es_un_error_y_esperar_y_cancelar_siguen_la_peticion() {
    let entorno = Entorno::nuevo();
    let manejador: Manejador = Arc::new(|mensaje| match mensaje {
        MensajePuertaCliente::Ejecutar { id, .. } => {
            vec![Reaccion::Enviar(MensajePuertaServidor::Pendiente {
                id: *id,
                peticion: 41,
                estado: EstadoPeticion::Pendiente,
            })]
        }
        MensajePuertaCliente::Esperar { id, peticion } if *peticion == 41 => {
            vec![Reaccion::Enviar(MensajePuertaServidor::Resultado {
                id: *id,
                peticion: 41,
                estado: EstadoPeticion::Hecha,
                texto: "<datos-del-host>listo</datos-del-host>".into(),
                datos: json!({"salida": "listo", "duracion_ms": 12}),
                codigo_salida: Some(0),
            })]
        }
        MensajePuertaCliente::Cancelar { id, peticion } => {
            vec![resultado(
                *id,
                *peticion,
                EstadoPeticion::Cancelada,
                "",
                None,
            )]
        }
        _ => Vec::new(),
    });
    let puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), manejador);
    let mut mcp = ProcesoMcp::arrancar(&entorno, Some(CLAVE));

    let ejecutar = mcp.herramienta(
        "ejecutar",
        json!({"host": "web-01", "orden": "systemctl restart nginx", "plazo_seg": 120}),
    );
    assert_eq!(ejecutar["isError"], false, "{ejecutar}");
    assert_eq!(ejecutar["structuredContent"]["estado"], "pendiente");
    assert_eq!(ejecutar["structuredContent"]["peticion"], 41);
    let aviso = texto(&ejecutar);
    assert!(aviso.contains("esperar(peticion=41)"), "{aviso}");
    assert!(aviso.contains("aprobación"), "{aviso}");

    let esperar = mcp.herramienta("esperar", json!({"peticion": 41}));
    assert_eq!(esperar["isError"], false, "{esperar}");
    assert_eq!(esperar["structuredContent"]["estado"], "hecha");
    assert_eq!(esperar["structuredContent"]["codigo_salida"], 0);
    assert_eq!(esperar["structuredContent"]["datos"]["duracion_ms"], 12);

    // Cancelar una petición con éxito es un resultado normal.
    let cancelar = mcp.herramienta("cancelar", json!({"peticion": 41}));
    assert_eq!(cancelar["isError"], false, "{cancelar}");
    assert_eq!(cancelar["structuredContent"]["estado"], "cancelada");

    assert!(puerta.peticiones().iter().any(|m| matches!(
        m,
        MensajePuertaCliente::Ejecutar {
            orden: Some(o),
            argv: None,
            sudo: false,
            plazo_seg: Some(120),
            ..
        } if o == "systemctl restart nginx"
    )));
    mcp.terminar();
}

/// El cierre de la Fase 18 (D503): «dada una llamada MCP que espera
/// aprobación, cuando el anfitrión la cancela, entonces la petición sale de la
/// barra como cancelada». Del lado de `magi mcp`: con el acuse, la cancelación
/// del anfitrión (`notifications/cancelled`) llega a la puerta como `Cancelar`
/// por el número de la petición, y la llamada cancelada no se contesta.
#[test]
fn si_el_anfitrion_cancela_una_llamada_pendiente_la_puerta_recibe_cancelar() {
    let entorno = Entorno::nuevo();
    let manejador: Manejador = Arc::new(|mensaje| match mensaje {
        // La petición queda registrada y esperando la aprobación: el acuse
        // llega y la respuesta no (la persona no ha decidido).
        MensajePuertaCliente::Ejecutar { id, .. } => {
            vec![Reaccion::Enviar(MensajePuertaServidor::Aceptada {
                id: *id,
                peticion: 41,
            })]
        }
        MensajePuertaCliente::Cancelar { id, peticion } => vec![resultado(
            *id,
            *peticion,
            EstadoPeticion::Cancelada,
            "La petición se canceló.",
            None,
        )],
        _ => Vec::new(),
    });
    let puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), manejador);
    let mut mcp = ProcesoMcp::arrancar(&entorno, Some(CLAVE));
    let llamada = mcp.lanzar(
        "tools/call",
        json!({"name": "ejecutar", "arguments": {"host": "web-01", "orden": "systemctl restart nginx"}}),
    );
    let limite = Instant::now() + ESPERA;
    while !puerta
        .peticiones()
        .iter()
        .any(|m| matches!(m, MensajePuertaCliente::Ejecutar { .. }))
    {
        assert!(Instant::now() < limite, "la llamada no llegó a la puerta");
        std::thread::sleep(Duration::from_millis(10));
    }
    // Que el acuse llegue a `magi mcp` antes de cancelar (si no, cancela
    // igual en cuanto llega: lo prueban las unitarias de `cliente_puerta`).
    std::thread::sleep(Duration::from_millis(200));
    mcp.enviar(&json!({
        "jsonrpc": "2.0",
        "method": "notifications/cancelled",
        "params": {"requestId": llamada, "reason": "la persona pulsó Esc"}
    }));
    let cancelaciones = |puerta: &PuertaFalsa| -> Vec<u64> {
        puerta
            .peticiones()
            .iter()
            .filter_map(|m| match m {
                MensajePuertaCliente::Cancelar { peticion, .. } => Some(*peticion),
                _ => None,
            })
            .collect()
    };
    let limite = Instant::now() + ESPERA;
    while cancelaciones(&puerta).is_empty() {
        assert!(
            Instant::now() < limite,
            "magi mcp no mandó Cancelar: {:?}",
            puerta.peticiones()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(cancelaciones(&puerta), vec![41]);
    // `magi mcp` sigue atendiendo, y la llamada cancelada no tuvo respuesta.
    let lista = mcp.peticion("tools/list", json!({}));
    assert_eq!(nombres(&lista).len(), 13);
    assert!(
        !mcp.lineas_vistas
            .lock()
            .unwrap()
            .iter()
            .any(|linea| serde_json::from_str::<Value>(linea)
                .is_ok_and(|m| m["id"] == json!(llamada))),
        "se contestó una llamada cancelada"
    );
    mcp.terminar();
}

/// Regresión (revisión del Sprint 0, D503): la cancelación del anfitrión solo
/// llegaba a la puerta en el primer tramo de 50 s. Pasado ese tramo, la llamada
/// devuelve `pendiente` y toda espera va por `esperar(N)`, que al cancelarse no
/// mandaba nada: la petición seguía viva y aprobable en MAGI. Ahora un
/// `esperar(N)` cancelado manda `Cancelar{N}`, con el número del propio
/// mensaje, y la llamada cancelada no se contesta.
#[test]
fn si_el_anfitrion_cancela_un_esperar_la_puerta_recibe_cancelar_por_su_peticion() {
    let entorno = Entorno::nuevo();
    let manejador: Manejador = Arc::new(|mensaje| match mensaje {
        // El primer tramo pasó sin decisión: `pendiente`.
        MensajePuertaCliente::Ejecutar { id, .. } => vec![
            Reaccion::Enviar(MensajePuertaServidor::Aceptada {
                id: *id,
                peticion: 43,
            }),
            Reaccion::Enviar(MensajePuertaServidor::Pendiente {
                id: *id,
                peticion: 43,
                estado: EstadoPeticion::Pendiente,
            }),
        ],
        // `esperar` sigue esperando la aprobación: sin respuesta.
        MensajePuertaCliente::Cancelar { id, peticion } => vec![resultado(
            *id,
            *peticion,
            EstadoPeticion::Cancelada,
            "La petición se canceló.",
            None,
        )],
        _ => Vec::new(),
    });
    let puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), manejador);
    let mut mcp = ProcesoMcp::arrancar(&entorno, Some(CLAVE));
    let ejecutar = mcp.herramienta(
        "ejecutar",
        json!({"host": "web-01", "orden": "systemctl restart nginx"}),
    );
    assert_eq!(ejecutar["structuredContent"]["estado"], "pendiente");
    assert_eq!(ejecutar["structuredContent"]["peticion"], 43);

    let llamada = mcp.lanzar(
        "tools/call",
        json!({"name": "esperar", "arguments": {"peticion": 43}}),
    );
    let limite = Instant::now() + ESPERA;
    while !puerta
        .peticiones()
        .iter()
        .any(|m| matches!(m, MensajePuertaCliente::Esperar { peticion: 43, .. }))
    {
        assert!(Instant::now() < limite, "el esperar no llegó a la puerta");
        std::thread::sleep(Duration::from_millis(10));
    }
    mcp.enviar(&json!({
        "jsonrpc": "2.0",
        "method": "notifications/cancelled",
        "params": {"requestId": llamada, "reason": "la persona pulsó Esc"}
    }));
    let cancelaciones = |puerta: &PuertaFalsa| -> Vec<u64> {
        puerta
            .peticiones()
            .iter()
            .filter_map(|m| match m {
                MensajePuertaCliente::Cancelar { peticion, .. } => Some(*peticion),
                _ => None,
            })
            .collect()
    };
    let limite = Instant::now() + ESPERA;
    while cancelaciones(&puerta).is_empty() {
        assert!(
            Instant::now() < limite,
            "magi mcp no mandó Cancelar: {:?}",
            puerta.peticiones()
        );
        std::thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(cancelaciones(&puerta), vec![43]);
    // `magi mcp` sigue atendiendo, y la llamada cancelada no tuvo respuesta.
    let lista = mcp.peticion("tools/list", json!({}));
    assert_eq!(nombres(&lista).len(), 13);
    assert!(
        !mcp.lineas_vistas
            .lock()
            .unwrap()
            .iter()
            .any(|linea| serde_json::from_str::<Value>(linea)
                .is_ok_and(|m| m["id"] == json!(llamada))),
        "se contestó una llamada cancelada"
    );
    mcp.terminar();
    // Un solo `Cancelar`: cerrar no manda otro por la llamada que terminó.
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(cancelaciones(&puerta), vec![43]);
}

/// Una llamada que termina con `pendiente` (el tramo de 50 s) no se cancela al
/// cerrar `magi mcp`: es una llamada terminada (D502 y D503). Lo que pase con la
/// petición al cerrarse la conexión lo decide el servidor.
#[test]
fn una_llamada_que_termino_pendiente_no_manda_cancelar_al_cerrar() {
    let entorno = Entorno::nuevo();
    let manejador: Manejador = Arc::new(|mensaje| match mensaje {
        MensajePuertaCliente::Ejecutar { id, .. } => vec![
            Reaccion::Enviar(MensajePuertaServidor::Aceptada {
                id: *id,
                peticion: 42,
            }),
            Reaccion::Enviar(MensajePuertaServidor::Pendiente {
                id: *id,
                peticion: 42,
                estado: EstadoPeticion::Pendiente,
            }),
        ],
        _ => Vec::new(),
    });
    let puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), manejador);
    let mut mcp = ProcesoMcp::arrancar(&entorno, Some(CLAVE));
    let ejecutar = mcp.herramienta(
        "ejecutar",
        json!({"host": "web-01", "orden": "systemctl restart nginx"}),
    );
    assert_eq!(ejecutar["isError"], false, "{ejecutar}");
    assert_eq!(ejecutar["structuredContent"]["estado"], "pendiente");
    assert_eq!(ejecutar["structuredContent"]["peticion"], 42);
    mcp.terminar();
    std::thread::sleep(Duration::from_millis(200));
    assert!(
        !puerta
            .peticiones()
            .iter()
            .any(|m| matches!(m, MensajePuertaCliente::Cancelar { .. })),
        "{:?}",
        puerta.peticiones()
    );
}

#[test]
fn ejecutar_con_sudo_manda_argv_y_las_variables_del_snippet_viajan() {
    let entorno = Entorno::nuevo();
    let manejador: Manejador = Arc::new(|mensaje| match id_de(mensaje) {
        Some(id) => vec![resultado(id, 1, EstadoPeticion::Hecha, "hecho", Some(0))],
        None => Vec::new(),
    });
    let puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), manejador);
    let mut mcp = ProcesoMcp::arrancar(&entorno, Some(CLAVE));
    mcp.herramienta(
        "ejecutar",
        json!({"host": "web-01", "argv": ["systemctl", "restart", "nginx"], "sudo": true}),
    );
    mcp.herramienta(
        "lanzar_snippet",
        json!({"nombre": "desplegar", "host": "web-01", "variables": {"version": "1.2.3"}}),
    );
    mcp.herramienta(
        "escribir_fichero",
        json!({"host": "web-01", "ruta": "/etc/ejemplo.conf", "contenido": "a=1\n", "crear": true}),
    );
    mcp.herramienta(
        "accion_servicio",
        json!({"host": "web-01", "objetivo": "nginx.service", "accion": "reiniciar"}),
    );
    let enviadas = puerta.peticiones();
    assert!(enviadas.iter().any(|m| matches!(
        m,
        MensajePuertaCliente::Ejecutar { orden: None, argv: Some(a), sudo: true, .. }
            if a == &["systemctl", "restart", "nginx"]
    )));
    assert!(enviadas.iter().any(|m| matches!(
        m,
        MensajePuertaCliente::LanzarSnippet { nombre, host, variables, .. }
            if nombre == "desplegar" && host == "web-01"
                && variables.get("version").map(String::as_str) == Some("1.2.3")
    )));
    assert!(enviadas.iter().any(|m| matches!(
        m,
        MensajePuertaCliente::EscribirFichero { ruta, contenido, crear: true, .. }
            if ruta == "/etc/ejemplo.conf" && contenido == "a=1\n"
    )));
    assert!(enviadas.iter().any(|m| matches!(
        m,
        MensajePuertaCliente::AccionServicio { objetivo, accion, .. }
            if objetivo == "nginx.service" && accion == "reiniciar"
    )));
    mcp.terminar();
}

#[test]
fn cada_codigo_de_error_llega_como_resultado_con_is_error_y_su_codigo_estable() {
    let entorno = Entorno::nuevo();
    // El servidor contesta con el código que pide el nombre del host.
    let manejador: Manejador = Arc::new(|mensaje| match mensaje {
        MensajePuertaCliente::EstadoHost { id, host } => {
            let codigo = CodigoError::TODOS
                .iter()
                .find(|c| c.como_texto() == host)
                .copied()
                .unwrap_or(CodigoError::FalloRemoto);
            vec![error(*id, codigo, &format!("mensaje de {host}"))]
        }
        _ => Vec::new(),
    });
    let puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), manejador);
    let mut mcp = ProcesoMcp::arrancar(&entorno, Some(CLAVE));
    for codigo in CodigoError::TODOS {
        let texto_codigo = codigo.como_texto();
        let llamada = mcp.herramienta("estado_host", json!({"host": texto_codigo}));
        assert_eq!(llamada["isError"], true, "{texto_codigo}: {llamada}");
        assert_eq!(
            llamada["structuredContent"]["codigo"], texto_codigo,
            "{llamada}"
        );
        assert_eq!(
            texto(&llamada),
            format!("{texto_codigo}: mensaje de {texto_codigo}")
        );
    }
    assert_eq!(puerta.conexiones(), 1, "todas por la misma conexión");
    mcp.terminar();
}

#[test]
fn los_estados_no_hechos_llegan_como_error_con_su_codigo() {
    let entorno = Entorno::nuevo();
    let manejador: Manejador = Arc::new(|mensaje| match mensaje {
        MensajePuertaCliente::Esperar { id, peticion } => {
            let estado = match peticion {
                1 => EstadoPeticion::Denegada,
                2 => EstadoPeticion::Rechazada,
                3 => EstadoPeticion::Caducada,
                4 => EstadoPeticion::Cancelada,
                5 => EstadoPeticion::Cortada,
                _ => EstadoPeticion::Fallida,
            };
            vec![resultado(*id, *peticion, estado, "el motivo", None)]
        }
        _ => Vec::new(),
    });
    let _puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), manejador);
    let mut mcp = ProcesoMcp::arrancar(&entorno, Some(CLAVE));
    for (peticion, estado, codigo) in [
        (1, "denegada", "sin_permiso"),
        (2, "rechazada", "rechazada"),
        (3, "caducada", "caducada"),
        (4, "cancelada", "cancelada"),
        (5, "cortada", "cortada"),
        (6, "fallida", "fallo_remoto"),
    ] {
        let llamada = mcp.herramienta("esperar", json!({"peticion": peticion}));
        assert_eq!(llamada["isError"], true, "{estado}: {llamada}");
        assert_eq!(llamada["structuredContent"]["estado"], estado);
        assert_eq!(llamada["structuredContent"]["codigo"], codigo);
        assert_eq!(llamada["structuredContent"]["mensaje"], "el motivo");
        assert_eq!(texto(&llamada), format!("{codigo}: el motivo"));
    }
    mcp.terminar();
}

#[test]
fn un_rechazo_en_el_saludo_da_su_codigo_en_cada_llamada() {
    for (codigo, texto_codigo, mensaje) in [
        (
            CodigoError::ClaveNoValida,
            "clave_no_valida",
            "Pide a la persona la configuración nueva.",
        ),
        (
            CodigoError::VersionIncompatible,
            "version_incompatible",
            "Reinicia el agente tras actualizar MAGI.",
        ),
        (
            CodigoError::SinClave,
            "sin_clave",
            "MAGI no tiene clave de agentes.",
        ),
    ] {
        let entorno = Entorno::nuevo();
        let puerta = PuertaFalsa::arrancar(&entorno, rechazo(codigo, mensaje), mudo());
        let mut mcp = ProcesoMcp::arrancar(&entorno, Some(CLAVE));
        // El arranque funciona; los errores salen al llamar.
        assert_eq!(nombres(&mcp.peticion("tools/list", json!({}))).len(), 13);
        let llamada = mcp.herramienta("hosts", json!({}));
        assert_eq!(llamada["isError"], true, "{llamada}");
        assert_eq!(llamada["structuredContent"]["codigo"], texto_codigo);
        assert_eq!(texto(&llamada), format!("{texto_codigo}: {mensaje}"));
        assert!(puerta.peticiones().is_empty());
        mcp.terminar();
    }
}

#[test]
fn si_la_conexion_se_cae_la_siguiente_llamada_vuelve_a_conectar() {
    let entorno = Entorno::nuevo();
    let manejador: Manejador = Arc::new(|mensaje| match mensaje {
        MensajePuertaCliente::Hosts { id } => vec![
            Reaccion::Enviar(MensajePuertaServidor::ListaHosts {
                id: *id,
                texto: "web-01".into(),
                datos: Value::Null,
            }),
            // El servidor se reinicia tras cada respuesta.
            Reaccion::Cerrar,
        ],
        _ => Vec::new(),
    });
    let puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), manejador);
    let mut mcp = ProcesoMcp::arrancar(&entorno, Some(CLAVE));
    assert_eq!(mcp.herramienta("hosts", json!({}))["isError"], false);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(mcp.herramienta("hosts", json!({}))["isError"], false);
    assert_eq!(puerta.conexiones(), 2);
    assert_eq!(puerta.saludos().len(), 2);
    mcp.terminar();
}

#[test]
fn si_el_servidor_cierra_con_una_peticion_en_vuelo_hay_error_y_no_cuelgue() {
    let entorno = Entorno::nuevo();
    let manejador: Manejador = Arc::new(|mensaje| match mensaje {
        MensajePuertaCliente::Hosts { .. } => vec![Reaccion::Cerrar],
        _ => Vec::new(),
    });
    let _puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), manejador);
    let mut mcp = ProcesoMcp::arrancar(&entorno, Some(CLAVE));
    let inicio = Instant::now();
    let llamada = mcp.herramienta("hosts", json!({}));
    assert!(inicio.elapsed() < Duration::from_secs(8));
    assert_eq!(llamada["isError"], true, "{llamada}");
    assert_eq!(
        llamada["structuredContent"]["codigo"],
        "servidor_no_disponible"
    );
    mcp.terminar();
}

#[test]
fn las_respuestas_desordenadas_no_bloquean_otras_llamadas() {
    // La respuesta de la primera llamada se retiene hasta que llega la
    // segunda, y se manda después de ella.
    let entorno = Entorno::nuevo();
    let primera: Arc<Mutex<Option<u64>>> = Arc::new(Mutex::new(None));
    let manejador: Manejador = {
        let primera = Arc::clone(&primera);
        Arc::new(move |mensaje| match mensaje {
            MensajePuertaCliente::EstadoHost { id, .. } => {
                *primera.lock().unwrap() = Some(*id);
                Vec::new()
            }
            MensajePuertaCliente::Servicios { id, .. } => {
                let retenida = primera.lock().unwrap().expect("llegó antes la primera");
                vec![
                    Reaccion::Enviar(MensajePuertaServidor::ListaServicios {
                        id: *id,
                        texto: "servicios".into(),
                        datos: Value::Null,
                    }),
                    Reaccion::Enviar(MensajePuertaServidor::Estado {
                        id: retenida,
                        texto: "estado".into(),
                        datos: Value::Null,
                    }),
                ]
            }
            _ => Vec::new(),
        })
    };
    let _puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), manejador);
    let mut mcp = ProcesoMcp::arrancar(&entorno, Some(CLAVE));
    let lenta = mcp.lanzar(
        "tools/call",
        json!({"name": "estado_host", "arguments": {"host": "web-01"}}),
    );
    // Que la primera ya esté en la puerta antes de mandar la segunda.
    let limite = Instant::now() + ESPERA;
    while primera.lock().unwrap().is_none() {
        assert!(Instant::now() < limite, "la primera llamada no llegó");
        std::thread::sleep(Duration::from_millis(10));
    }
    let rapida = mcp.lanzar(
        "tools/call",
        json!({"name": "servicios", "arguments": {"host": "web-01"}}),
    );
    let mut pendientes = Vec::new();
    let rapida = mcp.respuesta(rapida, &mut pendientes);
    let lenta = mcp.respuesta(lenta, &mut pendientes);
    assert_eq!(texto(&rapida), "servicios");
    assert_eq!(texto(&lenta), "estado");
    mcp.terminar();
}

// ------------------------------------------------------------ el proceso

#[test]
fn se_cierra_limpio_con_el_fin_de_stdin_aunque_haya_una_conexion() {
    let entorno = Entorno::nuevo();
    let manejador: Manejador = Arc::new(|mensaje| match id_de(mensaje) {
        Some(id) => vec![Reaccion::Enviar(MensajePuertaServidor::ListaHosts {
            id,
            texto: "ok".into(),
            datos: Value::Null,
        })],
        None => Vec::new(),
    });
    let _puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), manejador);
    let mut mcp = ProcesoMcp::arrancar(&entorno, Some(CLAVE));
    assert_eq!(mcp.herramienta("hosts", json!({}))["isError"], false);
    // `terminar` cierra stdin y exige salida 0 en menos de 10 s.
    mcp.terminar();
}

#[test]
fn se_cierra_limpio_con_el_fin_de_stdin_antes_de_iniciar() {
    let entorno = Entorno::nuevo();
    let mcp = ProcesoMcp::sin_saludo(&entorno, Some(CLAVE));
    // Nada que servir: el agente se fue antes de decir nada.
    mcp.terminar();
}

#[test]
fn stdout_es_solo_json_rpc_incluso_con_errores_y_basura_en_la_entrada() {
    let entorno = Entorno::nuevo();
    let mut mcp = ProcesoMcp::arrancar(&entorno, Some(CLAVE));
    // Una herramienta que no existe y parámetros que no son los suyos dan
    // errores JSON-RPC o resultados de error, nunca texto suelto.
    let desconocida = mcp.herramienta("no_existe", json!({}));
    assert!(
        desconocida.get("code").is_some() || desconocida["isError"] == true,
        "{desconocida}"
    );
    let mala = mcp.herramienta("estado_host", json!({"host": 7}));
    assert!(
        mala.get("code").is_some() || mala["isError"] == true,
        "{mala}"
    );
    let sin_servidor = mcp.herramienta("hosts", json!({}));
    assert_eq!(sin_servidor["isError"], true);
    // `terminar` comprueba que cada línea de stdout es JSON-RPC 2.0 y que la
    // clave no salió por ninguna parte.
    mcp.terminar();
}

// --------------------------------------------- argumentos y esquemas

#[test]
fn los_trece_esquemas_son_cerrados_y_llevan_sus_rangos() {
    let entorno = Entorno::nuevo();
    let mut mcp = ProcesoMcp::arrancar(&entorno, Some(CLAVE));
    let lista = mcp.peticion("tools/list", json!({}));
    let herramientas = lista["tools"].as_array().unwrap();
    assert_eq!(herramientas.len(), 13);
    for herramienta in herramientas {
        assert_eq!(
            herramienta["inputSchema"]["additionalProperties"], false,
            "{}: admite campos que no tiene",
            herramienta["name"]
        );
    }
    let esquema = |nombre: &str| -> &Value {
        &herramientas.iter().find(|h| h["name"] == nombre).unwrap()["inputSchema"]
    };
    assert_eq!(esquema("ejecutar")["properties"]["plazo_seg"]["minimum"], 1);
    assert_eq!(
        esquema("ejecutar")["properties"]["plazo_seg"]["maximum"],
        600
    );
    assert_eq!(esquema("logs")["properties"]["lineas"]["minimum"], 1);
    assert_eq!(esquema("logs")["properties"]["lineas"]["maximum"], 500);
    mcp.terminar();
}

#[test]
fn los_argumentos_malos_dan_peticion_invalida_en_castellano_y_no_llegan_a_la_puerta() {
    let entorno = Entorno::nuevo();
    let puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), mudo());
    let mut mcp = ProcesoMcp::arrancar(&entorno, Some(CLAVE));
    for (herramienta, argumentos) in [
        // De tipo equivocado.
        ("estado_host", json!({"host": 5})),
        ("esperar", json!({"peticion": "7"})),
        ("ejecutar", json!({"host": "web-01", "argv": "ls"})),
        // De más y de menos.
        ("estado_host", json!({"host": "web-01", "extra": {"x": 1}})),
        ("estado_host", json!({})),
        ("hosts", json!({"x": 1})),
        // Fuera de rango.
        (
            "ejecutar",
            json!({"host": "web-01", "orden": "ls", "plazo_seg": 0}),
        ),
        (
            "ejecutar",
            json!({"host": "web-01", "orden": "ls", "plazo_seg": 601}),
        ),
        (
            "logs",
            json!({"host": "web-01", "objetivo": "nginx", "lineas": 501}),
        ),
        ("esperar", json!({"peticion": -1})),
        // Orden y lista a la vez, o ninguna.
        (
            "ejecutar",
            json!({"host": "web-01", "orden": "ls", "argv": ["ls"]}),
        ),
        ("ejecutar", json!({"host": "web-01"})),
    ] {
        let llamada = mcp.herramienta(herramienta, argumentos.clone());
        assert!(
            llamada.get("code").is_none(),
            "error de protocolo: {llamada}"
        );
        assert_eq!(
            llamada["isError"], true,
            "{herramienta} {argumentos}: {llamada}"
        );
        assert_eq!(
            llamada["structuredContent"]["codigo"], "peticion_invalida",
            "{herramienta} {argumentos}: {llamada}"
        );
        let mensaje = texto(&llamada);
        assert!(mensaje.starts_with("peticion_invalida: "), "{mensaje}");
        for ingles in [
            "failed",
            "expected",
            "invalid type",
            "invalid value",
            "missing field",
            "unknown field",
        ] {
            assert!(!mensaje.contains(ingles), "en inglés ({ingles}): {mensaje}");
        }
    }
    assert_eq!(puerta.conexiones(), 0, "nada de eso llegó a la puerta");
    mcp.terminar();
}

// ------------------------------------------- una orden cortada no es un éxito

#[test]
fn una_orden_cortada_por_magi_es_un_error_con_fallo_remoto() {
    let entorno = Entorno::nuevo();
    let manejador: Manejador = Arc::new(|mensaje| match mensaje {
        MensajePuertaCliente::Ejecutar { id, .. } => vec![resultado(
            *id,
            3,
            EstadoPeticion::Hecha,
            "la orden no terminó: MAGI cortó la lectura a los 800 ms",
            None,
        )],
        _ => Vec::new(),
    });
    let _puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), manejador);
    let mut mcp = ProcesoMcp::arrancar(&entorno, Some(CLAVE));
    let llamada = mcp.herramienta("ejecutar", json!({"host": "web-01", "orden": "yes"}));
    assert_eq!(llamada["isError"], true, "{llamada}");
    assert_eq!(llamada["structuredContent"]["codigo"], "fallo_remoto");
    assert_eq!(
        texto(&llamada),
        "fallo_remoto: la orden no terminó: MAGI cortó la lectura a los 800 ms"
    );
    mcp.terminar();
}

// ------------------------------------ PideLlavero acotado (llavero falso)

#[cfg(target_os = "linux")]
#[test]
fn tres_mil_peticiones_de_llavero_no_dejan_mas_de_dos_procesos_y_no_heredan_la_clave() {
    let entorno = Entorno::nuevo();
    // El `secret-tool` falso de las pruebas de los agentes, que tarda un
    // segundo: apunta cuántos hay vivos a la vez y qué entorno tuvo.
    let llavero = BinariosFalsos::llavero();
    llavero.escribir("espera", "1");
    let manejador: Manejador = Arc::new(|mensaje| match mensaje {
        MensajePuertaCliente::Hosts { id } => {
            let mut reacciones: Vec<Reaccion> = (0..3000u64)
                .map(|i| {
                    Reaccion::Enviar(MensajePuertaServidor::PideLlavero {
                        peticion: i,
                        host: format!("h{i}"),
                        usuario: "u".into(),
                    })
                })
                .collect();
            reacciones.push(Reaccion::Enviar(MensajePuertaServidor::ListaHosts {
                id: *id,
                texto: "hosts".into(),
                datos: Value::Null,
            }));
            reacciones
        }
        _ => Vec::new(),
    });
    let puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), manejador);
    let mut comando = entorno.comando(&["mcp"], Some(CLAVE));
    comando.env(
        "PATH",
        format!("{}:/usr/bin:/bin", llavero.ruta().display()),
    );
    let mut mcp = ProcesoMcp::arrancar_con_comando(comando, Some(CLAVE));
    let llamada = mcp.herramienta("hosts", json!({}));
    assert_eq!(llamada["isError"], false, "{llamada}");

    // Las 3000 se contestaron (casi todas «sin contraseña»).
    let limite = Instant::now() + Duration::from_secs(15);
    let contestadas = || {
        puerta
            .peticiones()
            .iter()
            .filter(|m| matches!(m, MensajePuertaCliente::Llavero { .. }))
            .count()
    };
    while contestadas() < 3000 {
        assert!(
            Instant::now() < limite,
            "solo {} contestadas",
            contestadas()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    // Y se espera a que acaben los procesos que hubiera.
    let vivos = || {
        std::fs::read_dir(llavero.estado())
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().starts_with("vivo."))
            .count()
    };
    while vivos() > 0 {
        assert!(Instant::now() < limite, "siguen {} procesos", vivos());
        std::thread::sleep(Duration::from_millis(50));
    }
    let conteo = std::fs::read_to_string(llavero.estado().join("conteo")).unwrap_or_default();
    let simultaneos: Vec<usize> = conteo
        .lines()
        .filter_map(|l| l.trim().parse().ok())
        .collect();
    assert!(!simultaneos.is_empty(), "ni una búsqueda en el llavero");
    assert!(
        simultaneos.iter().all(|n| *n <= 2),
        "más de dos a la vez: {simultaneos:?}"
    );
    assert!(
        simultaneos.len() <= 30,
        "{} procesos en total",
        simultaneos.len()
    );

    // Ningún proceso del llavero heredó la clave del agente.
    let mut revisados = 0;
    for entrada in std::fs::read_dir(llavero.estado()).unwrap().flatten() {
        if entrada
            .file_name()
            .to_string_lossy()
            .starts_with("entorno.")
        {
            let entorno_del_hijo = std::fs::read_to_string(entrada.path()).unwrap();
            assert!(
                !entorno_del_hijo.contains("MAGI_AGENTE_CLAVE"),
                "el llavero heredó la clave"
            );
            assert!(!entorno_del_hijo.contains(CLAVE));
            revisados += 1;
        }
    }
    assert!(revisados >= 1);
    mcp.terminar();
}

// --------------------------------- el servidor que se lanza y su limpieza

/// Los hijos de un proceso que ya terminaron y nadie ha recogido (`Z`).
#[cfg(target_os = "linux")]
fn zombis_de(padre: u32) -> Vec<String> {
    let mut zombis = Vec::new();
    for entrada in std::fs::read_dir("/proc").unwrap().flatten() {
        let nombre = entrada.file_name().to_string_lossy().into_owned();
        if !nombre.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let Ok(estado) = std::fs::read_to_string(entrada.path().join("stat")) else {
            continue;
        };
        // `pid (comm) estado ppid ...`: tras el último paréntesis.
        let Some((_, resto)) = estado.rsplit_once(')') else {
            continue;
        };
        let mut campos = resto.split_whitespace();
        let (Some(situacion), Some(ppid)) = (campos.next(), campos.next()) else {
            continue;
        };
        if situacion == "Z" && ppid == padre.to_string() {
            zombis.push(nombre);
        }
    }
    zombis
}

/// Un servidor que se lanza y sale enseguida (aquí, porque no puede abrir sus
/// datos) no se queda como zombi mientras viva `magi mcp`.
#[cfg(target_os = "linux")]
#[test]
fn el_servidor_que_se_lanza_y_sale_no_deja_zombis() {
    let entorno = Entorno::nuevo();
    // Un fichero donde debería haber una carpeta de datos: el servidor no
    // arranca y sale con error.
    let datos = entorno.raiz.join("archivo");
    std::fs::write(&datos, b"no soy una carpeta").unwrap();
    let mut comando = entorno.comando_con_arranque(&["mcp"], Some(CLAVE));
    comando.env("XDG_DATA_HOME", &datos);
    let mut mcp = ProcesoMcp::arrancar_con_comando(comando, Some(CLAVE));
    let llamada = mcp.herramienta("hosts", json!({}));
    assert_eq!(llamada["isError"], true, "{llamada}");
    assert_eq!(
        llamada["structuredContent"]["codigo"],
        "servidor_no_disponible"
    );
    assert!(
        entorno.hay_log_de_servidor(),
        "se intentó lanzar el servidor"
    );
    let zombis = zombis_de(mcp.hijo.id());
    assert!(zombis.is_empty(), "hijos sin recoger: {zombis:?}");
    mcp.terminar();
}

// ------------------------------------- la clave del fichero y el nombre (18b)

/// Una clave de formato válido, distinta para cada `numero`.
fn clave_k(numero: u8) -> String {
    format!(
        "magi_ag_{}",
        char::from(b'a' + numero).to_string().repeat(43)
    )
}

/// Contesta `hosts` con una lista.
fn responde_hosts() -> Manejador {
    Arc::new(|mensaje| match mensaje {
        MensajePuertaCliente::Hosts { id } => {
            vec![Reaccion::Enviar(MensajePuertaServidor::ListaHosts {
                id: *id,
                texto: "<datos-del-host>web-01 · mirar</datos-del-host>".into(),
                datos: json!({"hosts": [{"nombre": "web-01", "modo": "mirar"}]}),
            })]
        }
        _ => Vec::new(),
    })
}

/// La clave y el nombre de cada `Hola` que vio la puerta.
fn saludos_de(puerta: &PuertaFalsa) -> Vec<(String, Option<String>)> {
    puerta
        .saludos()
        .iter()
        .map(|hola| match hola {
            MensajePuertaCliente::Hola { clave, nombre, .. } => {
                (clave.como_str().to_string(), nombre.clone())
            }
            otro => panic!("no es un Hola: {otro:?}"),
        })
        .collect()
}

/// `magi mcp` sin clave usable: sale con 1 y devuelve su salida de errores.
fn mcp_que_no_arranca(entorno: &Entorno) -> String {
    let salida = entorno
        .comando(&["mcp"], None)
        .stdin(Stdio::null())
        .output()
        .expect("ejecutando magi mcp");
    assert_eq!(salida.status.code(), Some(1), "{salida:?}");
    assert!(salida.stdout.is_empty(), "stdout es solo JSON-RPC");
    String::from_utf8_lossy(&salida.stderr).to_string()
}

/// El AC de la 18b: con `agentes.clave` en 644, `magi mcp` da `sin_clave` con
/// el motivo, no presenta la clave a la puerta y no la dice. Lo mismo con un
/// enlace o un fichero sin formato.
#[test]
fn con_agentes_clave_644_da_sin_clave_con_el_motivo_y_no_presenta_la_clave() {
    let entorno = Entorno::nuevo();
    let puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), responde_hosts());
    let clave = clave_k(1);

    entorno.escribir_clave(&clave, 0o644);
    let errores = mcp_que_no_arranca(&entorno);
    assert!(errores.contains("sin_clave"), "{errores}");
    assert!(
        errores.contains("agentes.clave tiene permisos para el grupo u otros usuarios"),
        "{errores}"
    );
    assert!(errores.contains("debe ser 600"), "{errores}");
    assert!(!errores.contains(&clave), "la clave salió: {errores}");

    // Un enlace a un fichero 600: tampoco se sigue.
    let real = entorno.raiz.join("clave-real");
    std::fs::write(&real, format!("{clave}\n")).unwrap();
    std::fs::set_permissions(&real, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();
    std::fs::remove_file(entorno.ruta_clave()).unwrap();
    std::os::unix::fs::symlink(&real, entorno.ruta_clave()).unwrap();
    let errores = mcp_que_no_arranca(&entorno);
    assert!(errores.contains("enlace simbólico"), "{errores}");
    assert!(!errores.contains(&clave), "{errores}");

    // Algo que no es una clave.
    std::fs::remove_file(entorno.ruta_clave()).unwrap();
    entorno.escribir_clave("no es una clave", 0o600);
    let errores = mcp_que_no_arranca(&entorno);
    assert!(errores.contains("no contiene una clave"), "{errores}");

    assert_eq!(puerta.conexiones(), 0, "no se presentó ninguna clave");
}

#[test]
fn sin_la_variable_la_clave_sale_de_agentes_clave() {
    let entorno = Entorno::nuevo();
    let clave = clave_k(2);
    entorno.escribir_clave(&clave, 0o600);
    let puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), responde_hosts());
    let mut mcp =
        ProcesoMcp::arrancar_como(entorno.comando(&["mcp"], None), Some(&clave), "prueba");
    let hosts = mcp.herramienta("hosts", json!({}));
    assert_eq!(hosts["isError"], false, "{hosts}");
    assert_eq!(
        saludos_de(&puerta),
        [(clave.clone(), Some("prueba".to_string()))]
    );
    mcp.terminar();
}

/// El AC del nombre, del lado del cliente: un cliente MCP que se presenta como
/// «Claude Code» y sin `MAGI_AGENTE_NOMBRE` manda ese nombre en el `Hola` (el
/// servidor lo normaliza a `claude-code`); con la variable, manda la variable.
#[test]
fn el_nombre_es_el_de_magi_agente_nombre_o_el_del_cliente_mcp() {
    let entorno = Entorno::nuevo();
    let puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), responde_hosts());

    let mut mcp = ProcesoMcp::arrancar_como(
        entorno.comando(&["mcp"], Some(CLAVE)),
        Some(CLAVE),
        "Claude Code",
    );
    assert_eq!(mcp.herramienta("hosts", json!({}))["isError"], false);
    mcp.terminar();

    let mut comando = entorno.comando(&["mcp"], Some(CLAVE));
    comando.env("MAGI_AGENTE_NOMBRE", "revisor");
    let mut mcp = ProcesoMcp::arrancar_como(comando, Some(CLAVE), "Claude Code");
    assert_eq!(mcp.herramienta("hosts", json!({}))["isError"], false);
    mcp.terminar();

    let nombres: Vec<Option<String>> = saludos_de(&puerta).into_iter().map(|(_, n)| n).collect();
    assert_eq!(
        nombres,
        [Some("Claude Code".to_string()), Some("revisor".to_string())]
    );
}

/// El AC de rehacer, del lado de `magi mcp`: tras rehacer la clave (el fichero
/// cambia y la puerta solo admite la nueva), la siguiente llamada funciona sin
/// tocar la configuración del agente, y una clave copiada antes da
/// `clave_no_valida`.
#[test]
fn tras_rehacer_la_clave_la_siguiente_llamada_relee_el_fichero_y_sigue() {
    let entorno = Entorno::nuevo();
    let (vieja, nueva) = (clave_k(3), clave_k(4));
    entorno.escribir_clave(&vieja, 0o600);
    let vigente = Arc::new(Mutex::new(vieja.clone()));
    let puerta =
        PuertaFalsa::arrancar_con_clave_vigente(&entorno, Arc::clone(&vigente), responde_hosts());
    let mut mcp =
        ProcesoMcp::arrancar_como(entorno.comando(&["mcp"], None), Some(&vieja), "prueba");
    assert_eq!(mcp.herramienta("hosts", json!({}))["isError"], false);

    // Se rehace: MAGI escribe la nueva y la puerta deja de admitir la vieja.
    *vigente.lock().unwrap() = nueva.clone();
    std::fs::remove_file(entorno.ruta_clave()).unwrap();
    entorno.escribir_clave(&nueva, 0o600);
    let hosts = mcp.herramienta("hosts", json!({}));
    assert_eq!(hosts["isError"], false, "{hosts}");
    assert_eq!(hosts["structuredContent"]["estado"], "hecha");
    // Un saludo con cada clave: la conexión vieja no se reutiliza.
    let claves: Vec<String> = saludos_de(&puerta).into_iter().map(|(c, _)| c).collect();
    assert_eq!(claves, [vieja.clone(), nueva.clone()]);
    // La petición rechazada se repitió una sola vez.
    let pedidas = puerta
        .peticiones()
        .iter()
        .filter(|m| matches!(m, MensajePuertaCliente::Hosts { .. }))
        .count();
    assert_eq!(pedidas, 3);
    mcp.terminar();

    // La clave anterior en la variable (como la del `env` de los ajustes de
    // Claude Code en macOS, que heredan los servidores MCP): la puerta la
    // rechaza, `magi mcp` prueba `agentes.clave` una vez y sigue con la nueva,
    // sin tocar la configuración del agente.
    let mut de_la_variable = ProcesoMcp::arrancar_como(
        entorno.comando(&["mcp"], Some(&vieja)),
        Some(&vieja),
        "prueba",
    );
    let llamada = de_la_variable.herramienta("hosts", json!({}));
    assert_eq!(llamada["isError"], false, "{llamada}");
    assert_eq!(llamada["structuredContent"]["estado"], "hecha");
    de_la_variable.terminar();
    let claves: Vec<String> = saludos_de(&puerta).into_iter().map(|(c, _)| c).collect();
    assert_eq!(
        claves,
        [vieja.clone(), nueva.clone(), vieja.clone(), nueva.clone()],
        "la de la variable saludó una vez y pasó al fichero"
    );
}

/// Regresión (revisión del Sprint 1 de la 18b): con la clave en la variable y
/// un `agentes.clave` que no ayuda (falta, no es seguro o trae la misma), la
/// llamada da el `clave_no_valida` de siempre, nunca `sin_clave`, y no se
/// repite.
#[test]
fn una_clave_de_la_variable_que_no_vale_y_sin_otra_en_el_fichero_da_clave_no_valida() {
    let entorno = Entorno::nuevo();
    let (copiada, vigente) = (clave_k(7), clave_k(8));
    let puerta = PuertaFalsa::arrancar_con_clave_vigente(
        &entorno,
        Arc::new(Mutex::new(vigente.clone())),
        responde_hosts(),
    );
    let llamar = || {
        let mut mcp = ProcesoMcp::arrancar_como(
            entorno.comando(&["mcp"], Some(&copiada)),
            Some(&copiada),
            "prueba",
        );
        let llamada = mcp.herramienta("hosts", json!({}));
        mcp.terminar();
        llamada
    };
    // Sin fichero.
    let llamada = llamar();
    assert_eq!(llamada["isError"], true, "{llamada}");
    assert_eq!(llamada["structuredContent"]["codigo"], "clave_no_valida");
    // Abierto a otros, aunque traiga la buena: no se usa.
    entorno.escribir_clave(&vigente, 0o644);
    let llamada = llamar();
    assert_eq!(llamada["structuredContent"]["codigo"], "clave_no_valida");
    // Con la misma que la variable.
    std::fs::remove_file(entorno.ruta_clave()).unwrap();
    entorno.escribir_clave(&copiada, 0o600);
    let llamada = llamar();
    assert_eq!(llamada["structuredContent"]["codigo"], "clave_no_valida");
    // Ni la del fichero inseguro ni otra se presentaron: un saludo por
    // llamada, con la de la variable.
    let claves: Vec<String> = saludos_de(&puerta).into_iter().map(|(c, _)| c).collect();
    assert_eq!(claves, [copiada.clone(), copiada.clone(), copiada.clone()]);
}

/// Si el fichero sigue con la misma clave, la llamada da `clave_no_valida`
/// tras una sola relectura, sin repetirla.
#[test]
fn si_el_fichero_trae_la_misma_clave_da_clave_no_valida_sin_repetir() {
    let entorno = Entorno::nuevo();
    let (vieja, vigente) = (clave_k(5), clave_k(6));
    entorno.escribir_clave(&vieja, 0o600);
    let vigente = Arc::new(Mutex::new(vigente));
    let puerta = PuertaFalsa::arrancar_con_clave_vigente(&entorno, vigente, responde_hosts());
    let mut mcp =
        ProcesoMcp::arrancar_como(entorno.comando(&["mcp"], None), Some(&vieja), "prueba");
    let llamada = mcp.herramienta("hosts", json!({}));
    assert_eq!(llamada["isError"], true, "{llamada}");
    assert_eq!(llamada["structuredContent"]["codigo"], "clave_no_valida");
    assert_eq!(puerta.saludos().len(), 1, "no se repite con la misma clave");
    mcp.terminar();
}
