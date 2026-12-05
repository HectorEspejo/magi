//! Pruebas de `magi mcp` (Fase 18, informe §5.1, §5.2, §7.9 y §7.10): el
//! binario real hablando JSON-RPC 2.0 por stdin y stdout contra una puerta de
//! agentes de mentira (protocolo v1, respuestas enlatadas).
//!
//! Sin red, sin servidor de sesiones y sin el llavero del sistema: la puerta
//! falsa no pide nunca la contraseña de un host (la resolución de
//! `PideLlavero` se prueba con llaveros de prueba en las unitarias de
//! `agentes::cliente_puerta`). Cada prueba termina cerrando stdin y comprueba
//! que `magi mcp` sale limpio, que stdout solo llevó JSON-RPC y que la clave
//! no salió por ninguna parte.

#[path = "fijos/puerta_falsa/mod.rs"]
mod puerta_falsa;

use std::collections::BTreeSet;
use std::io::{BufRead as _, BufReader, Write as _};
use std::process::{Child, ChildStdin, Stdio};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use magi::agentes::protocolo::{
    CodigoError, EstadoPeticion, MensajePuertaCliente, MensajePuertaServidor,
};

use puerta_falsa::{
    bienvenida, error, id_de, mudo, rechazo, resultado, Entorno, Manejador, PuertaFalsa, Reaccion,
    CLAVE,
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
        let mut hijo = entorno
            .comando(&["mcp"], clave)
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

#[test]
fn sin_clave_tools_list_funciona_y_las_llamadas_dan_sin_clave() {
    let entorno = Entorno::nuevo();
    let puerta = PuertaFalsa::arrancar(&entorno, bienvenida(), mudo());
    let mut mcp = ProcesoMcp::arrancar(&entorno, None);
    assert_eq!(nombres(&mcp.peticion("tools/list", json!({}))).len(), 13);
    let llamada = mcp.herramienta("hosts", json!({}));
    assert_eq!(llamada["isError"], true, "{llamada}");
    assert_eq!(llamada["structuredContent"]["codigo"], "sin_clave");
    assert!(texto(&llamada).starts_with("sin_clave: "), "{llamada}");
    assert!(texto(&llamada).contains("MAGI_AGENTE_CLAVE"));
    // Ni siquiera se conectó.
    assert_eq!(puerta.conexiones(), 0);
    mcp.terminar();
}

#[test]
fn con_la_clave_vacia_tambien_es_sin_clave() {
    let entorno = Entorno::nuevo();
    let mut mcp = ProcesoMcp::arrancar(&entorno, Some("   "));
    let llamada = mcp.herramienta("hosts", json!({}));
    assert_eq!(
        llamada["structuredContent"]["codigo"], "sin_clave",
        "{llamada}"
    );
    mcp.terminar();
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
        } => {
            assert_eq!(*version, 1);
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
            CodigoError::AgenteRetirado,
            "agente_retirado",
            "El agente está retirado.",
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
