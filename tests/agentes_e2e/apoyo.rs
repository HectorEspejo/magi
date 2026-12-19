//! Apoyo de `agentes_e2e` (Fase 18, sprint 3; Fase 18b, modos y una clave): el
//! banco que monta de verdad todas las piezas a la vez y los clientes que
//! hablan con ellas.
//!
//! - El **servidor de sesiones** real y su puerta, en proceso (`comun::escenario`),
//!   con el servidor SSH de prueba y el `sftp-server` de OpenSSH.
//! - El binario **`magi mcp`** y **`magi agente`**, procesos de verdad, con su
//!   entorno aislado (`env_clear`, `HOME` y `XDG_*` propios) y
//!   `XDG_RUNTIME_DIR` apuntando a donde el servidor de la prueba pone la
//!   puerta (el directorio de ejecución del escenario es `<raiz>/runtime` y su
//!   puerta, `<raiz>/magi-agentes`: con `XDG_RUNTIME_DIR=<raiz>` el binario
//!   calcula la misma ruta).
//! - La **carpeta de datos** de esos procesos es la del escenario: en su
//!   `XDG_DATA_HOME`, `magi` es un enlace a ella. Así `magi mcp` lee la clave
//!   de `agentes.clave` (Fase 18b) como en un equipo de verdad, y lo que hace
//!   la persona por la línea de órdenes (`magi agentes config … --rehacer`)
//!   cambia la misma `magi.db` que lee el servidor. Para `magi agentes`, que
//!   habla con el socket de siempre, hay otro `XDG_RUNTIME_DIR` cuyo `magi` es
//!   un enlace al directorio de ejecución del escenario.
//! - Un **cliente MCP** de prueba asíncrono (JSON-RPC 2.0 por stdio) sobre un
//!   `tokio::process::Child` con `kill_on_drop`: aunque una prueba falle, no
//!   queda ningún proceso vivo.
//! - La **ventana** que aprueba: el cliente del socket de siempre que trae el
//!   escenario, con `Hola`, como en `agentes_peticiones`.
//!
//! Nada de esto bloquea el ejecutor: las pruebas corren en un solo hilo y el
//! servidor vive en la misma tarea, así que cualquier espera es `await`.

#![allow(dead_code)]

use std::collections::BTreeSet;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
use tokio::process::{Child, ChildStdin, Command};
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use magi::agentes::claves;
use magi::agentes::peticiones::{
    DecisionAgente, DetallePeticionAgente, InfoActividadAgente, InfoAgenteConectado,
    InfoPeticionAgente, ResolucionAgente,
};
use magi::almacen::agentes::{DestinoModo, ModoAgente};
use magi::config::{Config, Rutas};
use magi::modelo::DatosHost;
use magi::protocolo::{DeliberacionLanzada, MensajeCliente, MensajeServidor, Secreto};
use magi::servidor::puerta::{self, GanchoPruebas};

use crate::binarios::BinariosFalsos;
use crate::comun::agentes;
use crate::comun::*;

/// Plazo por defecto de una respuesta de `magi mcp`. Generoso (la máquina de
/// pruebas puede ir justa), pero acotado: nada espera sin plazo.
pub const ESPERA: Duration = Duration::from_secs(40);

/// Un tramo largo: el de las llamadas que no deben quedarse en `pendiente`
/// por culpa de la prisa (lecturas, esperas con aprobación en vuelo).
pub const TRAMO_LARGO: Duration = Duration::from_secs(30);

/// Cómo se presenta el cliente MCP de estas pruebas (`clientInfo.name`): como
/// Claude Code.
pub const NOMBRE_DEL_CLIENTE: &str = "Claude Code";

/// El nombre del agente que ven la ventana y REGISTRO: el del cliente MCP,
/// normalizado por el servidor (Fase 18b).
pub const AGENTE: &str = "claude-code";

// ======================================================== datos de ejemplo

/// El token de GitHub de ejemplo (36 caracteres tras `ghp_`), por trozos.
pub fn token_github() -> String {
    format!("{}{}", "ghp_", "Q1w2E3r4T5y6U7i8O9p0A1s2D3f4G5h6J7k8")
}

/// El cuerpo de una clave privada OpenSSH de ejemplo (sin serlo), por trozos.
pub fn clave_privada_de_ejemplo() -> (String, Vec<String>, String) {
    let cabecera = format!("-----BEGIN {} PRIVATE KEY-----", "OPENSSH");
    let pie = format!("-----END {} PRIVATE KEY-----", "OPENSSH");
    let cuerpo: Vec<String> = (0..4)
        .map(|n| {
            format!(
                "{}{n:02}{}",
                "QUJDREVGR0hJSktMTU5PUFFSU1RVVldYWVphYmNkZWZnaGlq",
                "a2xtbm9wcXJzdHV2d3h5ejAxMjM0NTY3ODlYWVo="
            )
        })
        .collect();
    (cabecera, cuerpo, pie)
}

/// La contraseña de sudo de estas pruebas: un marcador que no debe aparecer
/// en ningún sitio.
pub fn contrasena_de_sudo() -> String {
    [
        "e2e", "-", "sudo", "-", "no", "-", "se", "-", "ve", "-", "7",
    ]
    .concat()
}

// ================================================================== el log

/// El log del proceso de pruebas, en memoria (un suscriptor global: los
/// eventos de las tareas del servidor no los ve uno de ámbito de hilo).
#[derive(Clone, Default)]
pub struct BufferDeLog(pub Arc<Mutex<Vec<u8>>>);

impl std::io::Write for BufferDeLog {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl<'a> tracing_subscriber::fmt::MakeWriter<'a> for BufferDeLog {
    type Writer = BufferDeLog;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

impl BufferDeLog {
    pub fn texto(&self) -> String {
        String::from_utf8_lossy(&self.0.lock().unwrap()).into_owned()
    }
}

/// Instala (una vez) el suscriptor global que recoge el log del servidor.
pub fn log_global() -> BufferDeLog {
    static LOG: OnceLock<BufferDeLog> = OnceLock::new();
    LOG.get_or_init(|| {
        let log = BufferDeLog::default();
        let _ = tracing_subscriber::fmt()
            .with_writer(log.clone())
            .with_ansi(false)
            .with_max_level(tracing::Level::DEBUG)
            .try_init();
        log
    })
    .clone()
}

// ============================================================== el cliente MCP

/// Un resultado de `tools/call`: el texto, el contenido estructurado y si es un
/// error.
#[derive(Debug, Clone)]
pub struct Llamada(pub Value);

impl Llamada {
    pub fn es_error(&self) -> bool {
        self.0["isError"] == json!(true)
    }

    pub fn texto(&self) -> String {
        self.0["content"][0]["text"]
            .as_str()
            .unwrap_or("")
            .to_string()
    }

    pub fn estructurado(&self) -> &Value {
        &self.0["structuredContent"]
    }

    pub fn estado(&self) -> &str {
        self.estructurado()["estado"].as_str().unwrap_or("")
    }

    pub fn codigo(&self) -> &str {
        self.estructurado()["codigo"].as_str().unwrap_or("")
    }

    pub fn mensaje(&self) -> &str {
        self.estructurado()["mensaje"].as_str().unwrap_or("")
    }

    pub fn datos(&self) -> &Value {
        &self.estructurado()["datos"]
    }

    pub fn peticion(&self) -> u64 {
        self.estructurado()["peticion"]
            .as_u64()
            .unwrap_or_else(|| panic!("la respuesta no trae `peticion`: {}", self.0))
    }

    pub fn codigo_salida(&self) -> Option<i64> {
        self.estructurado()["codigo_salida"].as_i64()
    }

    /// Todo lo que ve el agente (texto y estructura) en una sola cadena, para
    /// buscar en ella lo que no debe estar.
    pub fn todo(&self) -> String {
        self.0.to_string()
    }

    /// Una llamada que salió bien (`is_error` falso).
    #[track_caller]
    pub fn bien(&self) -> &Self {
        assert!(
            !self.es_error(),
            "se esperaba un resultado bueno: {}",
            self.0
        );
        self
    }

    /// Una llamada que salió mal con ese código estable.
    #[track_caller]
    pub fn mal(&self, codigo: &str) -> &Self {
        assert!(self.es_error(), "se esperaba el error {codigo}: {}", self.0);
        assert_eq!(self.codigo(), codigo, "{}", self.0);
        self
    }

    /// Una petición que sigue esperando: `pendiente` o `en_curso`, que no es
    /// un error.
    #[track_caller]
    pub fn espera(&self, estado: &str) -> u64 {
        assert!(!self.es_error(), "{}", self.0);
        assert_eq!(self.estado(), estado, "{}", self.0);
        self.peticion()
    }
}

/// Un proceso `magi mcp` y un cliente MCP mínimo para hablarle.
pub struct ClienteMcp {
    hijo: Child,
    entrada: Option<ChildStdin>,
    lineas: mpsc::UnboundedReceiver<String>,
    vistas: Arc<Mutex<Vec<String>>>,
    errores: Arc<Mutex<String>>,
    tareas: Vec<JoinHandle<()>>,
    siguiente: u64,
    recibidas: Vec<Value>,
    /// Textos que no pueden salir nunca por stdout ni por stderr (la clave de
    /// agente, el contenido de un fichero sensible, la contraseña de sudo...).
    prohibidos: Vec<String>,
}

impl ClienteMcp {
    /// Arranca `comando` (ya con su entorno) y hace el saludo de MCP
    /// (`initialize` y `notifications/initialized`) como Claude Code: con
    /// `clientInfo.name` «Claude Code», que sin `MAGI_AGENTE_NOMBRE` es el nombre
    /// del agente (`claude-code`, Fase 18b). `clave` es la que no puede salir
    /// nunca por stdout ni por stderr (vaya o no en el entorno).
    pub async fn arrancar(comando: Command, clave: Option<&str>) -> ClienteMcp {
        Self::arrancar_como(comando, clave, NOMBRE_DEL_CLIENTE).await
    }

    /// Como [`Self::arrancar`], presentándose con otro `clientInfo.name`.
    pub async fn arrancar_como(
        comando: Command,
        clave: Option<&str>,
        nombre_cliente: &str,
    ) -> ClienteMcp {
        let mut cliente = Self::sin_saludo(comando, clave);
        let inicio = cliente
            .peticion(
                "initialize",
                json!({
                    "protocolVersion": "2024-11-05",
                    "capabilities": {},
                    "clientInfo": {"name": nombre_cliente, "version": "0"}
                }),
            )
            .await;
        assert_eq!(inicio["serverInfo"]["name"], "magi", "{inicio}");
        assert!(inicio["capabilities"]["tools"].is_object(), "{inicio}");
        cliente.notificar("notifications/initialized").await;
        cliente
    }

    pub fn sin_saludo(mut comando: Command, clave: Option<&str>) -> ClienteMcp {
        let mut hijo = comando
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true)
            .spawn()
            .expect("arrancando magi mcp");
        let entrada = hijo.stdin.take();
        let salida = hijo.stdout.take().expect("stdout de magi mcp");
        let errores_hijo = hijo.stderr.take().expect("stderr de magi mcp");
        let (tx, lineas) = mpsc::unbounded_channel();
        let vistas = Arc::new(Mutex::new(Vec::new()));
        let errores = Arc::new(Mutex::new(String::new()));
        let lector_salida = {
            let vistas = Arc::clone(&vistas);
            tokio::spawn(async move {
                let mut lineas = BufReader::new(salida).lines();
                while let Ok(Some(linea)) = lineas.next_line().await {
                    vistas.lock().unwrap().push(linea.clone());
                    if tx.send(linea).is_err() {
                        break;
                    }
                }
            })
        };
        let lector_errores = {
            let errores = Arc::clone(&errores);
            tokio::spawn(async move {
                let mut lineas = BufReader::new(errores_hijo).lines();
                while let Ok(Some(linea)) = lineas.next_line().await {
                    let mut texto = errores.lock().unwrap();
                    texto.push_str(&linea);
                    texto.push('\n');
                }
            })
        };
        ClienteMcp {
            hijo,
            entrada,
            lineas,
            vistas,
            errores,
            tareas: vec![lector_salida, lector_errores],
            siguiente: 1,
            recibidas: Vec::new(),
            prohibidos: clave.map(str::to_string).into_iter().collect(),
        }
    }

    /// Añade un texto que no debe salir nunca por stdout ni por stderr.
    pub fn prohibir(&mut self, texto: &str) {
        self.prohibidos.push(texto.to_string());
    }

    /// El pid del proceso `magi mcp` (el que la puerta ve por `peer_cred`).
    pub fn pid(&self) -> Option<u32> {
        self.hijo.id()
    }

    async fn enviar(&mut self, mensaje: &Value) {
        let entrada = self.entrada.as_mut().expect("stdin abierto");
        entrada
            .write_all(format!("{mensaje}\n").as_bytes())
            .await
            .expect("escribiendo en magi mcp");
        entrada.flush().await.expect("vaciando stdin de magi mcp");
    }

    pub async fn notificar(&mut self, metodo: &str) {
        self.enviar(&json!({"jsonrpc": "2.0", "method": metodo}))
            .await;
    }

    /// Una notificación con parámetros (`notifications/cancelled`...).
    pub async fn notificar_con(&mut self, metodo: &str, params: Value) {
        self.enviar(&json!({"jsonrpc": "2.0", "method": metodo, "params": params}))
            .await;
    }

    /// ¿Ha llegado ya alguna línea con la respuesta de `id`? Sin esperar:
    /// para comprobar que una llamada cancelada no se contesta.
    pub fn contestada(&self, id: u64) -> bool {
        self.vistas.lock().unwrap().iter().any(|linea| {
            serde_json::from_str::<Value>(linea)
                .is_ok_and(|m| m["id"] == json!(id) && m.get("method").is_none())
        })
    }

    /// Manda una petición sin esperar su respuesta; devuelve su `id`.
    pub async fn lanzar(&mut self, metodo: &str, params: Value) -> u64 {
        let id = self.siguiente;
        self.siguiente += 1;
        self.enviar(&json!({"jsonrpc": "2.0", "id": id, "method": metodo, "params": params}))
            .await;
        id
    }

    /// La respuesta de `id` (su `result` o su `error`), con plazo.
    pub async fn respuesta_con_plazo(&mut self, id: u64, plazo: Duration) -> Value {
        let limite = tokio::time::Instant::now() + plazo;
        loop {
            if let Some(posicion) = self.recibidas.iter().position(|m| m["id"] == json!(id)) {
                let mensaje = self.recibidas.remove(posicion);
                return mensaje
                    .get("result")
                    .or_else(|| mensaje.get("error"))
                    .cloned()
                    .expect("respuesta sin result ni error");
            }
            match tokio::time::timeout_at(limite, self.lineas.recv()).await {
                Ok(Some(linea)) => {
                    let mensaje: Value = serde_json::from_str(&linea)
                        .unwrap_or_else(|e| panic!("stdout no es JSON ({e}): {linea}"));
                    if mensaje.get("id").is_some() && mensaje.get("method").is_none() {
                        self.recibidas.push(mensaje);
                    }
                }
                Ok(None) => panic!(
                    "magi mcp cerró stdout; stderr: {}",
                    self.errores.lock().unwrap()
                ),
                Err(_) => panic!(
                    "magi mcp no respondió a {id} en {plazo:?}; stderr: {}",
                    self.errores.lock().unwrap()
                ),
            }
        }
    }

    pub async fn respuesta(&mut self, id: u64) -> Value {
        self.respuesta_con_plazo(id, ESPERA).await
    }

    pub async fn peticion(&mut self, metodo: &str, params: Value) -> Value {
        let id = self.lanzar(metodo, params).await;
        self.respuesta(id).await
    }

    /// Manda un `tools/call` sin esperar; devuelve su `id`.
    pub async fn lanzar_herramienta(&mut self, nombre: &str, argumentos: Value) -> u64 {
        self.lanzar(
            "tools/call",
            json!({"name": nombre, "arguments": argumentos}),
        )
        .await
    }

    /// La respuesta de un `tools/call` ya lanzado.
    pub async fn resultado_de(&mut self, id: u64) -> Llamada {
        let resultado = self.respuesta(id).await;
        assert!(
            resultado.get("content").is_some(),
            "tools/call sin `content` (¿error de protocolo?): {resultado}"
        );
        Llamada(resultado)
    }

    /// Una llamada a una herramienta, de principio a fin.
    pub async fn herramienta(&mut self, nombre: &str, argumentos: Value) -> Llamada {
        let id = self.lanzar_herramienta(nombre, argumentos).await;
        self.resultado_de(id).await
    }

    pub async fn lista_de_herramientas(&mut self) -> Value {
        self.peticion("tools/list", json!({})).await
    }

    /// `esperar` hasta que la petición termine: sigue mientras la respuesta
    /// sea `pendiente` o `en_curso` (cada llamada espera un tramo), con un
    /// plazo total. Para lo que ya está aprobado y solo hay que recoger.
    pub async fn esperar_fin(&mut self, peticion: u64) -> Llamada {
        let limite = Instant::now() + Duration::from_secs(90);
        loop {
            let llamada = self
                .herramienta("esperar", json!({"peticion": peticion}))
                .await;
            if llamada.es_error() || !matches!(llamada.estado(), "pendiente" | "en_curso") {
                return llamada;
            }
            assert!(
                Instant::now() < limite,
                "la petición {peticion} no terminó: {}",
                llamada.todo()
            );
        }
    }

    /// Cierra stdin, espera la salida limpia y comprueba que stdout solo llevó
    /// JSON-RPC y que ningún texto prohibido salió por stdout ni por stderr.
    pub async fn terminar(mut self) {
        drop(self.entrada.take());
        let estado = match tokio::time::timeout(Duration::from_secs(20), self.hijo.wait()).await {
            Ok(estado) => estado.expect("esperando a magi mcp"),
            Err(_) => {
                let _ = self.hijo.kill().await;
                panic!("magi mcp no salió al cerrar stdin");
            }
        };
        for tarea in self.tareas.drain(..) {
            let _ = tarea.await;
        }
        let errores = self.errores.lock().unwrap().clone();
        assert!(estado.success(), "salió con {estado}; stderr: {errores}");
        for linea in self.vistas.lock().unwrap().iter() {
            let mensaje: Value = serde_json::from_str(linea)
                .unwrap_or_else(|e| panic!("stdout no es solo JSON-RPC ({e}): {linea}"));
            assert_eq!(mensaje["jsonrpc"], "2.0", "{linea}");
            for prohibido in &self.prohibidos {
                assert!(
                    !linea.contains(prohibido.as_str()),
                    "salió por stdout un texto prohibido: {prohibido}"
                );
            }
        }
        for prohibido in &self.prohibidos {
            assert!(
                !errores.contains(prohibido.as_str()),
                "salió por stderr un texto prohibido: {prohibido}"
            );
        }
    }

    /// Escribe una línea tal cual en la entrada de `magi mcp` (basura, JSON a
    /// medias, lo que quiera un cliente que no es de fiar).
    pub async fn enviar_crudo(&mut self, linea: &[u8]) {
        let entrada = self.entrada.as_mut().expect("stdin abierto");
        entrada
            .write_all(linea)
            .await
            .expect("escribiendo en magi mcp");
        entrada
            .write_all(b"\n")
            .await
            .expect("escribiendo el salto");
        entrada.flush().await.expect("vaciando stdin de magi mcp");
    }

    /// Cierra stdin y espera a que `magi mcp` salga (con plazo), sin exigir
    /// que salga bien: devuelve su código y lo que dijo por stderr. Para
    /// entradas hostiles, donde solo se exige que no entre en pánico ni se
    /// cuelgue.
    pub async fn cerrar_y_esperar(mut self) -> (Option<i32>, String) {
        drop(self.entrada.take());
        let estado = match tokio::time::timeout(Duration::from_secs(20), self.hijo.wait()).await {
            Ok(estado) => estado.expect("esperando a magi mcp"),
            Err(_) => {
                let _ = self.hijo.kill().await;
                panic!("magi mcp no salió al cerrar stdin");
            }
        };
        for tarea in self.tareas.drain(..) {
            let _ = tarea.await;
        }
        let errores = self.errores.lock().unwrap().clone();
        for linea in self.vistas.lock().unwrap().iter() {
            for prohibido in &self.prohibidos {
                assert!(
                    !linea.contains(prohibido.as_str()),
                    "salió por stdout un texto prohibido: {prohibido}"
                );
            }
        }
        for prohibido in &self.prohibidos {
            assert!(
                !errores.contains(prohibido.as_str()),
                "salió por stderr un texto prohibido: {prohibido}"
            );
        }
        (estado.code(), errores)
    }

    /// Lo que `magi mcp` ha escrito por stderr hasta ahora.
    pub fn errores(&self) -> String {
        self.errores.lock().unwrap().clone()
    }
}

/// Los nombres de las herramientas de un `tools/list`.
pub fn nombres(lista: &Value) -> BTreeSet<String> {
    lista["tools"]
        .as_array()
        .expect("tools/list con `tools`")
        .iter()
        .map(|h| h["name"].as_str().expect("nombre").to_string())
        .collect()
}

// ============================================================= líneas de órdenes

/// Lo que dejó un proceso de una sola vez (`magi agente …`, `magi mcp` sin
/// clave).
#[derive(Debug)]
pub struct SalidaProceso {
    pub codigo: Option<i32>,
    pub salida: String,
    pub errores: String,
}

impl SalidaProceso {
    /// La salida estándar como un solo JSON (una línea).
    #[track_caller]
    pub fn json(&self) -> Value {
        let lineas: Vec<&str> = self.salida.lines().collect();
        assert_eq!(lineas.len(), 1, "se esperaba una línea de JSON: {self:?}");
        serde_json::from_str(lineas[0])
            .unwrap_or_else(|e| panic!("la salida no es JSON ({e}): {self:?}"))
    }
}

/// Ejecuta el comando hasta el final, con plazo, y recoge su salida.
pub async fn ejecutar_proceso(mut comando: Command, plazo: Duration) -> SalidaProceso {
    comando
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let hijo = comando.spawn().expect("arrancando magi");
    match tokio::time::timeout(plazo, hijo.wait_with_output()).await {
        Ok(Ok(salida)) => SalidaProceso {
            codigo: salida.status.code(),
            salida: String::from_utf8_lossy(&salida.stdout).into_owned(),
            errores: String::from_utf8_lossy(&salida.stderr).into_owned(),
        },
        Ok(Err(error)) => panic!("esperando al proceso: {error}"),
        Err(_) => panic!("el proceso no terminó en {plazo:?}"),
    }
}

/// Lanza el comando en una tarea y devuelve su resultado cuando termine: para
/// aprobar desde la ventana mientras el proceso espera.
pub fn lanzar_proceso(comando: Command, plazo: Duration) -> JoinHandle<SalidaProceso> {
    tokio::spawn(async move { ejecutar_proceso(comando, plazo).await })
}

// ===================================================================== el banco

/// Cómo se monta el banco.
pub struct Opciones {
    pub hosts: usize,
    /// El modo que da el banco sobre el primer host (8 h): los sensibles los
    /// decide el modo (Fase 18b).
    pub modo: ModoAgente,
    /// Con qué usuario entra MAGI en el host (`None`: `usuario1`, que cae al
    /// dueño del directorio de inicio: quien corre las pruebas). Con otro
    /// usuario del `/etc/passwd`, lo que escribe quien corre las pruebas pide
    /// sudo.
    pub usuario: Option<String>,
    /// El modo del sudo falso: `sin_clave`, `con_clave` o `sin_sudo`.
    pub sudo: &'static str,
    /// Configuración del servidor (`None`: la de las pruebas).
    pub config: Option<Config>,
    /// Binarios falsos extra para el `PATH` del host.
    pub binarios: Vec<(&'static str, &'static str)>,
    /// El tramo de espera de las llamadas de la puerta.
    pub tramo: Duration,
    /// La identidad de los hosts (`None`: la clave de fichero de la prueba).
    pub identidad: Option<magi::modelo::IdentidadRef>,
    /// ¿Está aceptada la huella del host? Con `false`, ninguna conexión que no
    /// pueda dialogar (la de un agente) llega a abrirse.
    pub huella_conocida: bool,
    /// ¿Comparten las pestañas la conexión del pool (`multiplexar`)?
    pub multiplexar: bool,
    /// Los dobles de la vía libre (Fase 18b): el `id` falso, los envoltorios
    /// de `setpriv` y `python3`, un `sudo` que falla como el de verdad bajo la
    /// bandera *no new privileges*, un `HOME` propio para el host (la foto lo
    /// mira) y `SHELL=/bin/sh` (las órdenes libres corren con el shell de
    /// acceso).
    pub via_libre: bool,
}

impl Default for Opciones {
    fn default() -> Self {
        Self {
            hosts: 1,
            modo: ModoAgente::ConAprobacion,
            usuario: None,
            sudo: "sin_clave",
            config: None,
            binarios: Vec::new(),
            tramo: TRAMO_LARGO,
            identidad: None,
            huella_conocida: true,
            multiplexar: false,
            via_libre: false,
        }
    }
}

/// Todo lo que necesita una prueba de extremo a extremo.
pub struct Banco {
    pub escenario: Escenario,
    pub binarios: BinariosFalsos,
    /// Los ficheros del «host» de esta prueba (el host es esta misma máquina).
    pub remoto: tempfile::TempDir,
    /// La clave de agentes del equipo (en CLAVE_AGENTES y en `agentes.clave`).
    pub clave: String,
    /// Su prefijo (`magi_ag_` y cuatro más), el que anota REGISTRO.
    pub prefijo: String,
    /// El modo que dio el banco sobre el primer host.
    pub modo_id: i64,
    /// El hogar y las carpetas XDG de los procesos `magi` de la prueba. Solo
    /// comparten con el servidor en proceso la carpeta de datos (por un
    /// enlace) y, en el de la persona, el directorio de ejecución.
    ajeno: tempfile::TempDir,
    pub log: BufferDeLog,
    ventana_id: u64,
    /// El `HOME` del host de prueba, con `Opciones::via_libre`.
    pub hogar: Option<tempfile::TempDir>,
}

fn con_almacen<R>(rutas: &Rutas, trabajo: impl FnOnce(&magi::almacen::Almacen) -> R) -> R {
    let almacen = magi::almacen::abrir(&rutas.base_datos()).expect("abriendo la base de datos");
    let resultado = trabajo(&almacen);
    almacen.cerrar().expect("cerrando");
    resultado
}

/// La marca de los procesos del host de prueba con vía libre: el nombre de su
/// `HOME`, que es único (ver `puerta_libre::fijar_procesos_de_pruebas`).
fn marca_del_host(hogar: &Path) -> String {
    hogar
        .file_name()
        .and_then(|nombre| nombre.to_str())
        .expect("un HOME de prueba con nombre")
        .to_string()
}

fn instalar(ruta: &Path, contenido: &str) {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::write(ruta, contenido).expect("escribiendo un binario falso");
    std::fs::set_permissions(ruta, std::fs::Permissions::from_mode(0o755))
        .expect("permisos del binario falso");
}

pub fn es_root() -> bool {
    nix::unistd::Uid::effective().is_root()
}

/// ¿Se puede probar aquí el bloqueo de sudo de la vía libre (Fase 18b)? Hace
/// falta `setpriv` en las carpetas del sistema y un proceso de pruebas sin la
/// bandera *no new privileges* (un sandbox la pone). Sin `CI`, avisa y la
/// prueba se omite; con `CI`, falla.
pub fn hay_bloqueo_de_sudo(prueba: &str) -> bool {
    let con_nnp = std::fs::read_to_string("/proc/self/status")
        .map(|estado| {
            estado
                .lines()
                .any(|linea| linea.split_whitespace().collect::<Vec<_>>() == ["NoNewPrivs:", "1"])
        })
        .unwrap_or(true);
    let hay = !con_nnp && BinariosFalsos::del_sistema("setpriv").is_some();
    if !hay {
        assert!(
            std::env::var_os("CI").is_none(),
            "{prueba}: la vía libre necesita setpriv y un proceso sin no_new_privs"
        );
        eprintln!("[AVISO] {prueba}: sin setpriv o con no_new_privs, se omite");
    }
    hay
}

/// Un usuario del `/etc/passwd` de esta máquina que no es root ni quien corre
/// las pruebas: con él entra MAGI en el host cuando la escritura tiene que
/// pedir sudo.
pub fn usuario_ajeno() -> Option<String> {
    let propio = nix::unistd::Uid::effective().as_raw();
    let passwd = std::fs::read_to_string("/etc/passwd").ok()?;
    let mut candidatos: Vec<(String, u32)> = passwd
        .lines()
        .filter_map(|linea| {
            let mut campos = linea.split(':');
            let nombre = campos.next()?.to_string();
            campos.next()?;
            let uid = campos.next()?.parse::<u32>().ok()?;
            Some((nombre, uid))
        })
        .filter(|(nombre, uid)| *uid != 0 && *uid != propio && !nombre.is_empty())
        .collect();
    candidatos.sort_by_key(|(nombre, _)| nombre != "nobody");
    candidatos.into_iter().next().map(|(nombre, _)| nombre)
}

/// El directorio de inicio de las pruebas del `sftp-server` (su directorio de
/// trabajo): se fija una vez para todo el binario, antes de montar ningún
/// escenario, y se borra al terminar el proceso de pruebas (no queda ningún
/// directorio temporal por ejecución).
pub fn hogar() -> &'static Path {
    static HOGAR: OnceLock<PathBuf> = OnceLock::new();

    extern "C" fn borrar_el_hogar() {
        if let Some(ruta) = HOGAR.get() {
            let _ = std::fs::remove_dir_all(ruta);
        }
    }

    HOGAR
        .get_or_init(|| {
            let dir = tempfile::Builder::new()
                .prefix("hogar-e2e")
                .tempdir()
                .expect("hogar de la prueba");
            let ruta = dir.path().to_path_buf();
            // Se borra al salir (un `static` no ejecuta `Drop`).
            std::mem::forget(dir);
            std::env::set_current_dir(&ruta).expect("cambiando al hogar");
            // SAFETY: `atexit` solo registra una función `extern "C"` sin
            // argumentos que no entra en pánico.
            unsafe {
                nix::libc::atexit(borrar_el_hogar);
            }
            ruta
        })
        .as_path()
}

impl Banco {
    /// Monta el banco; `None` (con un aviso) si el sistema no trae
    /// `sftp-server`, como el resto de pruebas de SFTP.
    pub async fn montar(opciones: Opciones) -> Option<Banco> {
        if !hay_sftp_server() {
            return None;
        }
        let _ = hogar();
        let log = log_global();
        let binarios = BinariosFalsos::nuevos();
        binarios.preparar_estado();
        binarios.instalar_sudo_de_agentes();
        binarios.instalar_journalctl_de_agentes();
        binarios.escribir("sudo_modo", opciones.sudo);
        binarios.escribir("sudo_clave", &contrasena_de_sudo());
        for (nombre, contenido) in &opciones.binarios {
            instalar(&binarios.ruta().join(nombre), contenido);
        }
        let mut entorno_extra = Vec::new();
        let hogar = if opciones.via_libre {
            binarios.instalar_dobles_de_la_via_libre();
            binarios.escribir("sudo_respeta_nnp", "");
            let hogar = tempfile::tempdir().expect("HOME del host de prueba");
            entorno_extra.push(("HOME".to_string(), hogar.path().display().to_string()));
            entorno_extra.push(("SHELL".to_string(), "/bin/sh".to_string()));
            // Lo que lanza el host lleva su marca: los procesos de la vía libre
            // (antes de una contraseña de sudo, decisión de Hector del 19 dic)
            // son solo los suyos, no los de otras pruebas del mismo usuario.
            entorno_extra.push((
                magi::servidor::puerta_libre::VARIABLE_PROCESOS_DE_PRUEBAS.to_string(),
                marca_del_host(hogar.path()),
            ));
            Some(hogar)
        } else {
            None
        };
        let config = opciones.config.unwrap_or_else(|| {
            let mut config = Config::default();
            config.servidor.gracia_apagado_seg = 1;
            config
        });
        let escenario = escenario(OpcionesEscenario {
            hosts: opciones.hosts,
            sftp: true,
            identidad: opciones.identidad,
            huella_conocida: opciones.huella_conocida,
            multiplexar: opciones.multiplexar,
            binarios: Some(binarios.ruta().to_path_buf()),
            config: Some(config),
            entorno_extra,
            ..OpcionesEscenario::default()
        })
        .await;
        let rutas = escenario.rutas().clone();
        if let Some(hogar) = &hogar {
            magi::servidor::puerta_libre::fijar_procesos_de_pruebas(
                &rutas,
                Some(&marca_del_host(hogar.path())),
            );
        }
        if let Some(usuario) = &opciones.usuario {
            cambiar_usuario_del_host(&rutas, escenario.hosts[0], usuario);
        }
        // La clave del equipo, como la deja `magi agentes config`: su fila y
        // `agentes.clave` (600), que leen `magi mcp` y `magi agente` si no hay
        // `MAGI_AGENTE_CLAVE`. Y el modo de la prueba sobre el primer host.
        let clave = agentes::sembrar_clave_y_fichero(&rutas);
        let prefijo = clave[..claves::LONGITUD_PREFIJO].to_string();
        let modo_id = agentes::dar_modo(
            &rutas,
            opciones.modo,
            &[DestinoModo::Host(escenario.hosts[0])],
        );
        puerta::fijar_gancho_de_pruebas(
            &rutas,
            Some(GanchoPruebas {
                tramo: opciones.tramo,
                ..GanchoPruebas::default()
            }),
        );
        let ajeno = tempfile::Builder::new()
            .prefix("e2e")
            .tempdir()
            .expect("entorno de los procesos");
        for sub in ["h", "d", "c", "e", "r"] {
            std::fs::create_dir_all(ajeno.path().join(sub)).expect("carpeta del entorno");
        }
        // `XDG_DATA_HOME/magi` es la carpeta de datos del escenario: la misma
        // `magi.db` y el mismo `agentes.clave` (el fichero sigue siendo normal;
        // el enlace es una carpeta de su ruta, que `lstat` no mira).
        symlink(&rutas.datos, ajeno.path().join("d").join("magi")).expect("enlace a los datos");
        // Y el `XDG_RUNTIME_DIR` de la persona (`magi agentes`), su directorio
        // de ejecución: el socket de siempre del servidor de la prueba.
        symlink(&rutas.runtime, ajeno.path().join("r").join("magi"))
            .expect("enlace al directorio de ejecución");
        Some(Banco {
            escenario,
            binarios,
            remoto: tempfile::tempdir().expect("ficheros del host"),
            clave,
            prefijo,
            modo_id,
            ajeno,
            log,
            ventana_id: 1 << 48,
            hogar,
        })
    }

    /// Un banco con un usuario ajeno para las pruebas que piden sudo; `None`
    /// (y un aviso) si falta `sftp-server`, un usuario ajeno o si se corre como
    /// root.
    pub async fn montar_con_sudo(modo: &'static str) -> Option<Banco> {
        if es_root() {
            eprintln!(
                "[AVISO] se corre como root: se salta la prueba que necesita un usuario ajeno"
            );
            return None;
        }
        let Some(usuario) = usuario_ajeno() else {
            eprintln!("[AVISO] no hay un usuario ajeno en /etc/passwd: se salta la prueba");
            return None;
        };
        Self::montar(Opciones {
            usuario: Some(usuario),
            sudo: modo,
            ..Opciones::default()
        })
        .await
    }

    pub fn rutas(&self) -> &Rutas {
        self.escenario.rutas()
    }

    /// El directorio que hace de raíz del escenario: su `XDG_RUNTIME_DIR`
    /// para los binarios (la puerta está en `<raiz>/magi-agentes`).
    pub fn raiz(&self) -> PathBuf {
        self.escenario
            .rutas()
            .runtime
            .parent()
            .expect("directorio de ejecución con padre")
            .to_path_buf()
    }

    /// Un fichero o directorio del «host» de la prueba.
    pub fn camino(&self, nombre: &str) -> PathBuf {
        self.remoto.path().join(nombre)
    }

    pub fn ruta(&self, nombre: &str) -> String {
        self.camino(nombre).to_string_lossy().to_string()
    }

    /// Escribe un fichero en el «host» (con sus directorios).
    pub fn escribir(&self, nombre: &str, contenido: &[u8]) -> PathBuf {
        let camino = self.camino(nombre);
        if let Some(padre) = camino.parent() {
            std::fs::create_dir_all(padre).expect("directorio");
        }
        std::fs::write(&camino, contenido).expect("fichero");
        camino
    }

    /// Cambia el tramo de espera del servidor de esta prueba.
    pub fn tramo(&self, tramo: Duration) {
        self.gancho(GanchoPruebas {
            tramo,
            ..GanchoPruebas::default()
        });
    }

    pub fn gancho(&self, gancho: GanchoPruebas) {
        puerta::fijar_gancho_de_pruebas(self.rutas(), Some(gancho));
    }

    // -------------------------------------------------------- los procesos

    /// `magi <argumentos>` con un entorno aislado y la puerta de esta prueba.
    /// Con `clave`, la pasa en `MAGI_AGENTE_CLAVE`; sin ella, la variable ni
    /// existe y la clave sale de `agentes.clave` (la carpeta de datos es la del
    /// escenario).
    pub fn comando(&self, argumentos: &[&str], clave: Option<&str>) -> Command {
        self.comando_en(argumentos, clave, &self.raiz())
    }

    /// Como [`Self::comando`], con otro `XDG_RUNTIME_DIR` (para hablar con un
    /// servidor que no está).
    pub fn comando_en(&self, argumentos: &[&str], clave: Option<&str>, runtime: &Path) -> Command {
        let base = self.ajeno.path();
        let mut comando = Command::new(env!("CARGO_BIN_EXE_magi"));
        comando
            .args(argumentos)
            .env_clear()
            .env("HOME", base.join("h"))
            .env("XDG_DATA_HOME", base.join("d"))
            .env("XDG_CONFIG_HOME", base.join("c"))
            .env("XDG_STATE_HOME", base.join("e"))
            .env("XDG_RUNTIME_DIR", runtime)
            .env("TZ", "UTC")
            // Sin esto, un servidor «parado» se arrancaría de verdad y
            // quedaría vivo tras la prueba (solo en depuración).
            .env("MAGI_AGENTE_SIN_ARRANQUE", "1")
            .kill_on_drop(true);
        if let Some(clave) = clave {
            comando.env("MAGI_AGENTE_CLAVE", clave);
        }
        comando
    }

    /// Como [`Self::comando`], con el `PATH` del llavero falso delante: el
    /// `secret-tool` de verdad (el llavero del sistema de quien corra las
    /// pruebas) no se toca jamás.
    pub fn comando_con_llavero(
        &self,
        argumentos: &[&str],
        clave: Option<&str>,
        llavero: &LlaveroFalso,
    ) -> Command {
        let mut comando = self.comando(argumentos, clave);
        comando.env("PATH", llavero.path());
        comando
    }

    /// `magi <argumentos>` como lo ejecuta la persona en su terminal (`magi
    /// agentes`, `magi agentes config`): la carpeta de datos del escenario y su
    /// directorio de ejecución (el socket de siempre del servidor de la
    /// prueba), sin `MAGI_AGENTE_CLAVE`. Ninguna de esas órdenes arranca un
    /// servidor.
    pub fn comando_de_la_persona(&self, argumentos: &[&str]) -> Command {
        let mut comando = self.comando(argumentos, None);
        comando.env("XDG_RUNTIME_DIR", self.ajeno.path().join("r"));
        comando
    }

    /// Un `magi mcp` como lo deja configurado MAGI en Linux: sin
    /// `MAGI_AGENTE_CLAVE` (lee `agentes.clave`) ni `MAGI_AGENTE_NOMBRE` (el
    /// nombre es el del cliente MCP), ya saludado.
    pub async fn mcp(&self) -> ClienteMcp {
        ClienteMcp::arrancar(self.comando(&["mcp"], None), Some(&self.clave)).await
    }

    /// Un `magi mcp` con esa clave en `MAGI_AGENTE_CLAVE` (que no se relee
    /// nunca), o sin clave ninguna en el entorno.
    pub async fn mcp_con(&self, clave: Option<&str>) -> ClienteMcp {
        ClienteMcp::arrancar(self.comando(&["mcp"], clave), clave).await
    }

    /// Un `magi mcp` que lee la clave del fichero y declara su nombre en
    /// `MAGI_AGENTE_NOMBRE` (que gana al del cliente MCP).
    pub async fn mcp_llamado(&self, nombre: &str) -> ClienteMcp {
        let mut comando = self.comando(&["mcp"], None);
        comando.env("MAGI_AGENTE_NOMBRE", nombre);
        ClienteMcp::arrancar(comando, Some(&self.clave)).await
    }

    // ------------------------------------------------------- agentes.clave

    /// `agentes.clave` en la carpeta de datos del escenario (la misma que ven
    /// los procesos de la prueba).
    pub fn ruta_de_la_clave(&self) -> PathBuf {
        magi::agentes::clave::ruta(self.rutas())
    }

    /// La clave que hay ahora en `agentes.clave`.
    pub fn clave_del_fichero(&self) -> String {
        std::fs::read_to_string(self.ruta_de_la_clave())
            .expect("leyendo agentes.clave")
            .trim()
            .to_string()
    }

    /// Quita `agentes.clave` (la fila de CLAVE_AGENTES se queda).
    pub fn quitar_fichero_de_clave(&self) {
        std::fs::remove_file(self.ruta_de_la_clave()).expect("quitando agentes.clave");
    }

    // ------------------------------------------------------- la base de datos

    pub fn con_almacen<R>(&self, trabajo: impl FnOnce(&magi::almacen::Almacen) -> R) -> R {
        con_almacen(self.rutas(), trabajo)
    }

    /// Da otro modo (8 h) sobre esos destinos, como `m` en la vista Agentes;
    /// devuelve su id. Vale para todos los agentes: la clave es una.
    pub fn dar_modo(&self, modo: ModoAgente, destinos: &[DestinoModo]) -> i64 {
        agentes::dar_modo(self.rutas(), modo, destinos)
    }

    /// Quita un modo, como `x` en la vista Agentes.
    pub fn quitar_modo(&self, id: i64) {
        agentes::quitar_modo(self.rutas(), id);
    }

    /// Crea un grupo y mete en él esos hosts, como la vista Hosts.
    pub fn grupo_con(&self, nombre: &str, hosts: &[i64]) -> i64 {
        self.con_almacen(|almacen| {
            let grupo = almacen.crear_grupo(nombre).expect("creando el grupo");
            for host_id in hosts {
                let host = almacen.obtener_host(*host_id).expect("host");
                almacen
                    .actualizar_host(
                        *host_id,
                        &DatosHost {
                            nombre: host.nombre.clone(),
                            grupo_id: Some(grupo),
                            direccion: host.direccion.clone(),
                            puerto: host.puerto,
                            tipo: host.tipo,
                            usuario: host.usuario.clone(),
                            identidad_ref: host.identidad_ref.clone(),
                            etiquetas: host.etiquetas.clone(),
                            ..DatosHost::default()
                        },
                    )
                    .expect("actualizando el host");
            }
            grupo
        })
    }

    /// Pone una etiqueta a un host, como lo haría la vista Hosts.
    pub fn poner_etiqueta(&self, host_id: i64, etiqueta: &str) {
        self.con_almacen(|almacen| {
            let host = almacen.obtener_host(host_id).expect("host");
            let mut etiquetas = host.etiquetas.clone();
            etiquetas.push(etiqueta.to_string());
            almacen
                .actualizar_host(
                    host_id,
                    &DatosHost {
                        nombre: host.nombre.clone(),
                        grupo_id: host.grupo_id,
                        direccion: host.direccion.clone(),
                        puerto: host.puerto,
                        tipo: host.tipo,
                        usuario: host.usuario.clone(),
                        identidad_ref: host.identidad_ref.clone(),
                        etiquetas,
                        ..DatosHost::default()
                    },
                )
                .expect("actualizando el host");
        });
    }

    /// Las filas de REGISTRO de ese tipo (de la más reciente a la más antigua).
    pub fn filas(&self, tipo: &str) -> Vec<String> {
        self.escenario
            .registro()
            .into_iter()
            .filter(|(fila, _)| fila == tipo)
            .map(|(_, detalle)| detalle)
            .collect()
    }

    /// Las filas `agente_accion` (de la más reciente a la más antigua).
    pub fn acciones(&self) -> Vec<String> {
        self.filas("agente_accion")
    }

    /// Las filas `agente_accion` con ese trozo.
    pub fn acciones_con(&self, trozo: &str) -> Vec<String> {
        self.acciones()
            .into_iter()
            .filter(|detalle| detalle.contains(trozo))
            .collect()
    }

    /// Cuántas veces ha empezado a ejecutarse en el host de pruebas un comando
    /// que lleva ese trozo.
    pub fn ejecuciones_con(&self, trozo: &str) -> usize {
        self.escenario
            .observado
            .comandos
            .lock()
            .expect("comandos")
            .iter()
            .filter(|comando| comando.contains(trozo))
            .count()
    }

    // ------------------------------------------------------------ la ventana

    fn siguiente_ventana(&mut self) -> u64 {
        self.ventana_id += 1;
        self.ventana_id
    }

    /// La lista de peticiones que ve la ventana cuando cumple la condición.
    pub async fn lista_cuando(
        &mut self,
        descripcion: &str,
        condicion: impl Fn(&[InfoPeticionAgente]) -> bool,
    ) -> Vec<InfoPeticionAgente> {
        let cumplida = self
            .escenario
            .hasta(Duration::from_secs(20), |e| condicion(&ultima_lista(e)))
            .await;
        assert!(
            cumplida,
            "la lista de peticiones no llegó a cumplir «{descripcion}»: {:?}",
            ultima_lista(&self.escenario)
        );
        ultima_lista(&self.escenario)
    }

    pub async fn lista_con(&mut self, cuantas: usize) -> Vec<InfoPeticionAgente> {
        self.lista_cuando(&format!("{cuantas} pendientes"), |lista| {
            lista.len() == cuantas
        })
        .await
    }

    /// Espera a que la ventana vea esa petición pendiente y devuelve su fila.
    pub async fn ver_pendiente(&mut self, peticion: u64) -> InfoPeticionAgente {
        let lista = self
            .lista_cuando(&format!("la petición {peticion} pendiente"), |lista| {
                lista.iter().any(|p| p.id == peticion)
            })
            .await;
        lista
            .into_iter()
            .find(|p| p.id == peticion)
            .expect("petición en la lista")
    }

    pub async fn resolver(
        &mut self,
        peticion: u64,
        decision: DecisionAgente,
        motivo: Option<&str>,
        sudo: Option<&str>,
        deliberacion: Option<DeliberacionLanzada>,
    ) -> ResolucionAgente {
        match self
            .intentar_resolver(peticion, decision, motivo, sudo, deliberacion)
            .await
        {
            Ok(resolucion) => resolucion,
            Err(mensaje) => {
                panic!("se esperaba PeticionAgenteResuelta y llegó un error: {mensaje}")
            }
        }
    }

    /// Como [`Self::resolver`], pero devuelve el error del servidor (una
    /// petición que ya no existe) en vez de entrar en pánico.
    pub async fn intentar_resolver(
        &mut self,
        peticion: u64,
        decision: DecisionAgente,
        motivo: Option<&str>,
        sudo: Option<&str>,
        deliberacion: Option<DeliberacionLanzada>,
    ) -> Result<ResolucionAgente, String> {
        let peticion_id = self.siguiente_ventana();
        self.escenario
            .enviar(&MensajeCliente::ResolverPeticionAgente {
                peticion_id,
                peticion,
                decision,
                motivo: motivo.map(str::to_string),
                sudo: sudo.map(Secreto::nuevo),
                deliberacion,
                sudo_hasta_fin: false,
                aviso_n: None,
            })
            .await;
        let respuesta = self
            .escenario
            .esperar(|mensaje| {
                matches!(
                    mensaje,
                    MensajeServidor::PeticionAgenteResuelta { peticion_id: id, .. }
                        | MensajeServidor::Error { peticion_id: Some(id), .. }
                        if *id == peticion_id
                )
            })
            .await;
        match respuesta {
            MensajeServidor::PeticionAgenteResuelta { resolucion, .. } => Ok(resolucion),
            MensajeServidor::Error { mensaje, .. } => Err(mensaje),
            otro => panic!("se esperaba PeticionAgenteResuelta y llegó {otro:?}"),
        }
    }

    pub async fn aprobar(&mut self, peticion: u64) -> ResolucionAgente {
        self.resolver(peticion, DecisionAgente::Aprobar, None, None, None)
            .await
    }

    pub async fn intentar_aprobar(&mut self, peticion: u64) -> Result<ResolucionAgente, String> {
        self.intentar_resolver(peticion, DecisionAgente::Aprobar, None, None, None)
            .await
    }

    pub async fn aprobar_con_sudo(&mut self, peticion: u64, clave: &str) -> ResolucionAgente {
        self.resolver(peticion, DecisionAgente::Aprobar, None, Some(clave), None)
            .await
    }

    /// Aprueba el permiso de sudo de una vía libre (Fase 18b) con la
    /// contraseña: «solo esta orden» o, con `hasta_fin`, «hasta que acabe la
    /// ventana».
    pub async fn aprobar_sudo_libre(
        &mut self,
        peticion: u64,
        clave: &str,
        hasta_fin: bool,
    ) -> ResolucionAgente {
        let peticion_id = self.siguiente_ventana();
        self.escenario
            .enviar(&MensajeCliente::ResolverPeticionAgente {
                peticion_id,
                peticion,
                decision: DecisionAgente::Aprobar,
                motivo: None,
                sudo: Some(Secreto::nuevo(clave)),
                deliberacion: None,
                sudo_hasta_fin: hasta_fin,
                aviso_n: None,
            })
            .await;
        match self
            .escenario
            .esperar(|mensaje| {
                matches!(
                    mensaje,
                    MensajeServidor::PeticionAgenteResuelta { peticion_id: id, .. }
                        | MensajeServidor::Error { peticion_id: Some(id), .. }
                        if *id == peticion_id
                )
            })
            .await
        {
            MensajeServidor::PeticionAgenteResuelta { resolucion, .. } => resolucion,
            otro => panic!("se esperaba PeticionAgenteResuelta y llegó {otro:?}"),
        }
    }

    pub async fn rechazar(&mut self, peticion: u64, motivo: Option<&str>) -> ResolucionAgente {
        self.resolver(peticion, DecisionAgente::Rechazar, motivo, None, None)
            .await
    }

    pub async fn detalle(&mut self, peticion: u64) -> DetallePeticionAgente {
        let peticion_id = self.siguiente_ventana();
        self.escenario
            .enviar(&MensajeCliente::PedirDetallePeticion {
                peticion_id,
                peticion,
            })
            .await;
        match self
            .escenario
            .esperar(|m| {
                matches!(m, MensajeServidor::DetallePeticion { peticion_id: id, .. } if *id == peticion_id)
            })
            .await
        {
            MensajeServidor::DetallePeticion {
                detalle: Some(detalle),
                ..
            } => detalle,
            otro => panic!("se esperaba un detalle y llegó {otro:?}"),
        }
    }

    /// Lo que vio el agente, de la actividad en memoria del servidor.
    pub async fn salida_de_actividad(&mut self, peticion: u64) -> (Option<String>, bool, u64) {
        let peticion_id = self.siguiente_ventana();
        self.escenario
            .enviar(&MensajeCliente::PedirSalidaAgente {
                peticion_id,
                peticion,
            })
            .await;
        match self
            .escenario
            .esperar(|m| {
                matches!(m, MensajeServidor::SalidaAgente { peticion_id: id, .. } if *id == peticion_id)
            })
            .await
        {
            MensajeServidor::SalidaAgente {
                texto,
                truncado,
                tapados,
                ..
            } => (texto, truncado, tapados),
            otro => panic!("{otro:?}"),
        }
    }

    /// `CortarAgentes` desde la ventana, tal cual (sin quitar los modos).
    pub async fn cortar_desde_la_ventana(&mut self) -> (u32, u32) {
        let peticion_id = self.siguiente_ventana();
        self.escenario
            .enviar(&MensajeCliente::CortarAgentes { peticion_id })
            .await;
        match self
            .escenario
            .esperar(|m| {
                matches!(m, MensajeServidor::AgentesCortados { peticion_id: id, .. } if *id == peticion_id)
            })
            .await
        {
            MensajeServidor::AgentesCortados {
                pendientes,
                en_curso,
                ..
            } => (pendientes, en_curso),
            otro => panic!("{otro:?}"),
        }
    }

    /// La `X` de la vista Agentes: `magi agentes cortar`, el binario de verdad
    /// en el terminal de la persona (quita todos los modos vigentes, manda
    /// `CortarAgentes` al servidor de esta prueba y anota `agentes_cortados` en
    /// REGISTRO). Devuelve lo que dejó el proceso.
    pub async fn pulsar_x(&mut self) -> SalidaProceso {
        ejecutar_proceso(
            self.comando_de_la_persona(&["agentes", "cortar"]),
            Duration::from_secs(30),
        )
        .await
    }

    /// La actividad que ha difundido el servidor a la ventana.
    pub fn actividad(&self) -> Vec<InfoActividadAgente> {
        ultima_actividad(&self.escenario)
    }

    /// La lista de agentes conectados que ve la ventana cuando cumple la
    /// condición (`AgentesConectados`, Fase 18b).
    pub async fn conectados_cuando(
        &mut self,
        descripcion: &str,
        condicion: impl Fn(&[InfoAgenteConectado]) -> bool,
    ) -> Vec<InfoAgenteConectado> {
        let cumplida = self
            .escenario
            .hasta(Duration::from_secs(20), |e| {
                condicion(&ultimos_conectados(e))
            })
            .await;
        assert!(
            cumplida,
            "los conectados no llegaron a cumplir «{descripcion}»: {:?}",
            ultimos_conectados(&self.escenario)
        );
        ultimos_conectados(&self.escenario)
    }

    // ------------------------------------------------------ comprobaciones

    /// Los pids de lo que corre en el host de pruebas (su canal sigue abierto).
    pub fn ejecuciones_activas(&self) -> usize {
        self.escenario
            .observado
            .exec_activos
            .load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Que `marcador` no esté en ningún sitio de MAGI ni del host de prueba:
    /// ni en REGISTRO, ni en lo que vio la ventana, ni en el log del servidor,
    /// ni en disco (base de datos, logs, ficheros del host), ni en la línea de
    /// órdenes de los `exec`, ni en lo que apuntaron los binarios falsos.
    pub async fn no_esta_en_ningun_sitio(&self, marcador: &str, respuestas: &[String]) {
        self.comprobar_ausencia(marcador, respuestas, true).await;
    }

    /// Como [`Self::no_esta_en_ningun_sitio`], pero sin mirar lo que recibió el
    /// host (la línea de órdenes de los `exec`, lo que apuntaron los binarios
    /// falsos y los ficheros del «host»): para un texto que ES la orden que la
    /// persona aprobó.
    pub async fn no_esta_en_ningun_sitio_salvo_el_host(
        &self,
        marcador: &str,
        respuestas: &[String],
    ) {
        self.comprobar_ausencia(marcador, respuestas, false).await;
    }

    async fn comprobar_ausencia(&self, marcador: &str, respuestas: &[String], con_host: bool) {
        // El suscriptor global está recogiendo el log del servidor (si no, la
        // comprobación del log no valdría nada).
        assert!(
            !self.log.texto().is_empty(),
            "el log del servidor está vacío: el suscriptor no recoge nada"
        );
        for fila in self.escenario.registro() {
            assert!(!fila.1.contains(marcador), "REGISTRO: {fila:?}");
        }
        for respuesta in respuestas {
            assert!(
                !respuesta.contains(marcador),
                "en una respuesta: {respuesta}"
            );
        }
        for mensaje in &self.escenario.vistos {
            assert!(
                !format!("{mensaje:?}").contains(marcador),
                "lo que vio la ventana: {mensaje:?}"
            );
        }
        assert!(
            !self.log.texto().contains(marcador),
            "el log del servidor lleva el marcador"
        );
        if con_host {
            for linea in self.escenario.observado.comandos.lock().unwrap().iter() {
                assert!(!linea.contains(marcador), "línea de órdenes: {linea}");
            }
            let apuntes = [
                std::fs::read_to_string(self.binarios.estado().join("llamadas"))
                    .unwrap_or_default(),
                std::fs::read_to_string(self.binarios.estado().join("sudo_args"))
                    .unwrap_or_default(),
            ];
            for apunte in &apuntes {
                assert!(
                    !apunte.contains(marcador),
                    "lo que vio el sudo falso: {apunte}"
                );
            }
        }
        // En disco: la base de datos, el log y todo lo de MAGI; y, si procede,
        // los ficheros del «host» y el directorio de trabajo del `sftp-server`.
        let mut hallados = Vec::new();
        buscar_en_ficheros(
            self.escenario.entorno._temporal.path(),
            marcador,
            &mut hallados,
        );
        if con_host {
            buscar_en_ficheros(self.remoto.path(), marcador, &mut hallados);
            buscar_en_ficheros(hogar(), marcador, &mut hallados);
        }
        assert!(
            hallados.is_empty(),
            "el marcador no puede estar en disco: {hallados:?}"
        );
    }

    /// Cada llamada al sudo falso: su `LC_ALL` y sus argumentos, uno por uno.
    pub fn llamadas_de_sudo(&self) -> Vec<(String, Vec<String>)> {
        let texto =
            std::fs::read_to_string(self.binarios.estado().join("sudo_args")).unwrap_or_default();
        let mut llamadas: Vec<(String, Vec<String>)> = Vec::new();
        for linea in texto.lines() {
            if let Some(entorno) = linea.strip_prefix("LLAMADA LC_ALL=") {
                llamadas.push((entorno.to_string(), Vec::new()));
            } else if let Some(argumento) = linea.strip_prefix("ARG ") {
                if let Some(ultima) = llamadas.last_mut() {
                    ultima.1.push(argumento.to_string());
                }
            }
        }
        llamadas
    }

    /// Las llamadas a sudo cuya orden (tras `--`) es esa.
    pub fn llamadas_de(&self, orden: &str) -> Vec<Vec<String>> {
        self.llamadas_de_sudo()
            .into_iter()
            .filter_map(|(_, argumentos)| {
                let despues = argumentos.iter().position(|a| a == "--")? + 1;
                let resto: Vec<String> = argumentos[despues..].to_vec();
                (resto.first().map(String::as_str) == Some(orden)).then_some(resto)
            })
            .collect()
    }
}

// ------------------------------------------------------------ el llavero falso

/// Un `secret-tool` de mentira (`falsos/secret-tool`, el de todas las pruebas de
/// los agentes): contesta a `lookup magi-host <host> magi-user <usuario>` con la
/// contraseña que se le dé y apunta cada llamada. Es lo que ve `magi mcp` cuando
/// el servidor le pide la contraseña de un host (`PideLlavero`): el llavero del
/// sistema real no se consulta nunca.
pub struct LlaveroFalso {
    binarios: BinariosFalsos,
}

impl LlaveroFalso {
    pub fn nuevo() -> LlaveroFalso {
        LlaveroFalso {
            binarios: BinariosFalsos::llavero(),
        }
    }

    /// Guarda la contraseña de un host (la de su único usuario de prueba).
    pub fn guardar(&self, host: &str, contrasena: &str) {
        self.binarios
            .escribir(&format!("contrasena_{host}"), contrasena);
    }

    /// El `PATH` de un proceso que debe ver este llavero y lo mínimo del sistema.
    pub fn path(&self) -> String {
        format!("{}:/usr/bin:/bin", self.binarios.ruta().display())
    }

    /// Las consultas que recibió, una por línea.
    pub fn consultas(&self) -> Vec<String> {
        std::fs::read_to_string(self.binarios.estado().join("consultas"))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }
}

// ----------------------------------------------------------------- la base

fn cambiar_usuario_del_host(rutas: &Rutas, host_id: i64, usuario: &str) {
    con_almacen(rutas, |almacen| {
        let host = almacen.obtener_host(host_id).expect("host");
        almacen
            .actualizar_host(
                host_id,
                &DatosHost {
                    nombre: host.nombre.clone(),
                    grupo_id: host.grupo_id,
                    direccion: host.direccion.clone(),
                    puerto: host.puerto,
                    tipo: host.tipo,
                    usuario: Some(usuario.to_string()),
                    identidad_ref: host.identidad_ref.clone(),
                    etiquetas: host.etiquetas.clone(),
                    ..DatosHost::default()
                },
            )
            .expect("actualizando el host");
    });
}

// ------------------------------------------------------------- la ventana

pub fn ultima_lista(escenario: &Escenario) -> Vec<InfoPeticionAgente> {
    escenario
        .vistos
        .iter()
        .rev()
        .find_map(|mensaje| match mensaje {
            MensajeServidor::PeticionesAgente { lista } => Some(lista.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// La última lista `AgentesConectados` que vio la ventana (vacía si ninguna).
pub fn ultimos_conectados(escenario: &Escenario) -> Vec<InfoAgenteConectado> {
    escenario
        .vistos
        .iter()
        .rev()
        .find_map(|mensaje| match mensaje {
            MensajeServidor::AgentesConectados { lista } => Some(lista.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

pub fn ultima_actividad(escenario: &Escenario) -> Vec<InfoActividadAgente> {
    escenario
        .vistos
        .iter()
        .rev()
        .find_map(|mensaje| match mensaje {
            MensajeServidor::ActividadAgentes { lista } => Some(lista.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

// ---------------------------------------------------------------- utilidades

/// Espera por una condición (nunca a ciegas), con plazo. Devuelve si se
/// cumplió.
pub async fn hasta(plazo: Duration, mut condicion: impl FnMut() -> bool) -> bool {
    let fin = Instant::now() + plazo;
    while Instant::now() < fin {
        if condicion() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    condicion()
}

/// El contenido de un fichero que se escribe desde el host (un pid, un
/// marcador), esperando a que aparezca.
pub async fn esperar_fichero(ruta: &Path, plazo: Duration) -> String {
    let fin = Instant::now() + plazo;
    loop {
        if let Ok(texto) = std::fs::read_to_string(ruta) {
            if !texto.trim().is_empty() {
                return texto.trim().to_string();
            }
        }
        assert!(Instant::now() < fin, "no apareció {}", ruta.display());
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

pub fn vivo(pid: &str) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

/// Lo que sobra en un directorio de lo que MAGI crea junto al destino.
pub fn sobrantes(dir: &Path) -> Vec<String> {
    let mut nombres: Vec<String> = std::fs::read_dir(dir)
        .map(|entradas| {
            entradas
                .flatten()
                .map(|entrada| entrada.file_name().to_string_lossy().to_string())
                .filter(|nombre| {
                    nombre.contains(".magi-nuevo-")
                        || nombre.contains(".magi-viejo")
                        || nombre.starts_with(".magi-agente-")
                })
                .collect()
        })
        .unwrap_or_default();
    nombres.sort();
    nombres
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// Busca el marcador en todos los ficheros de una carpeta (el log, la base de
/// datos y sus laterales), sin seguir enlaces.
pub fn buscar_en_ficheros(dir: &Path, marcador: &str, hallados: &mut Vec<PathBuf>) {
    let Ok(entradas) = std::fs::read_dir(dir) else {
        return;
    };
    for entrada in entradas.flatten() {
        let ruta = entrada.path();
        match entrada.file_type() {
            Ok(tipo) if tipo.is_dir() => buscar_en_ficheros(&ruta, marcador, hallados),
            Ok(tipo) if tipo.is_file() => {
                if let Ok(bytes) = std::fs::read(&ruta) {
                    if bytes
                        .windows(marcador.len())
                        .any(|ventana| ventana == marcador.as_bytes())
                    {
                        hallados.push(ruta);
                    }
                }
            }
            _ => {}
        }
    }
}
