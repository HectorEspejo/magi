//! Pruebas de las herramientas de la puerta de agentes que ejecutan algo en el
//! host (Fase 18, sprint 1, pista de ejecución): `ejecutar` con una orden de
//! lectura, `estado_host`, `servicios` y `logs`, de punta a punta por el socket
//! de la puerta, contra el servidor de sesiones real y el servidor SSH de prueba
//! (sus `exec` corren de verdad con `sh -c` y los binarios falsos de la Fase 13
//! delante del `PATH`), más las pruebas de caja de `agentes.sh` con `sh`.
//!
//! Sin red externa: el host de prueba escucha en `127.0.0.1`. No hace falta
//! `sftp-server` (ninguna de estas herramientas usa SFTP). Datos de ejemplo:
//! `prueba-1`, el usuario `usuario1`, `192.0.2.x` y `ejemplo.org`.

mod comun;

#[path = "../crates/magi-nucleo/tests/fijos/servicios/binarios.rs"]
mod binarios;

use std::io::Write as _;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::io::AsyncWriteExt as _;
use tokio::net::UnixStream;
use tokio_stream::StreamExt as _;
use tokio_util::codec::FramedRead;

use magi::agentes::protocolo::{
    ClientePuerta, CodigoError, MensajePuertaCliente, MensajePuertaServidor, VERSION_PUERTA,
};
use magi::agentes::salida::bloques_de_datos;
use magi::almacen::agentes::{DestinoModo, ModoAgente};
use magi::config::Rutas;
use magi::modelo::{DatosHost, IdentidadRef};
use magi::protocolo::{MensajeServidor, Secreto};
use magi::servidor::puerta;
use magi::servidor::puerta_exec::{con_ruta_sistema, SCRIPT_AGENTES};
use magi_nucleo::terminal::tmux::{ARRANQUE, MARCA_FIN};

use binarios::BinariosFalsos;
use comun::agentes::{dar_modo, sembrar_clave};
use comun::*;

// ------------------------------------------------------------- la puerta

type LectorPuerta = FramedRead<tokio::net::unix::OwnedReadHalf, magi::protocolo::LinesCodec>;

/// Un cliente de la puerta, como `magi mcp`.
struct Puerta {
    lector: LectorPuerta,
    escritura: tokio::net::unix::OwnedWriteHalf,
}

impl Puerta {
    async fn conectada(rutas: &Rutas, clave: &str) -> Puerta {
        let stream = UnixStream::connect(puerta::ruta_puerta(rutas))
            .await
            .expect("conectando a la puerta");
        let (lectura, escritura) = stream.into_split();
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
                // El nombre que declara el agente (Fase 18b): sale en REGISTRO, en
                // la deliberación y en los avisos.
                nombre: Some("claude".into()),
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
            .write_all(linea.as_bytes())
            .await
            .expect("escribiendo en la puerta");
        self.escritura
            .write_all(b"\n")
            .await
            .expect("escribiendo el salto");
        self.escritura.flush().await.expect("vaciando");
    }

    /// El siguiente mensaje, o `None` si el servidor cerró la conexión. Con
    /// plazo: si no llega nada, la prueba falla en vez de colgarse.
    async fn leer(&mut self) -> Option<MensajePuertaServidor> {
        match tokio::time::timeout(Duration::from_secs(45), self.lector.next()).await {
            Ok(Some(Ok(linea))) => Some(
                magi::protocolo::decodificar::<MensajePuertaServidor>(linea.trim_end())
                    .expect("mensaje de la puerta decodificable"),
            ),
            Ok(_) => None,
            Err(_) => panic!("la puerta no contestó en 45 s"),
        }
    }

    async fn esperar_id(&mut self, id: u64) -> MensajePuertaServidor {
        loop {
            let mensaje = self.leer().await.expect("la puerta cerró la conexión");
            if id_de_respuesta(&mensaje) == Some(id) {
                return mensaje;
            }
        }
    }
}

fn id_de_respuesta(mensaje: &MensajePuertaServidor) -> Option<u64> {
    use MensajePuertaServidor::*;
    match mensaje {
        ListaHosts { id, .. }
        | Estado { id, .. }
        | Directorio { id, .. }
        | Fichero { id, .. }
        | LineasLog { id, .. }
        | ListaServicios { id, .. }
        | ListaSnippets { id, .. }
        | Resultado { id, .. }
        | Pendiente { id, .. } => Some(*id),
        Error { id, .. } => *id,
        _ => None,
    }
}

fn abrir(rutas: &Rutas) -> magi::almacen::Almacen {
    magi::almacen::abrir(&rutas.base_datos()).expect("abriendo la base de datos")
}

/// Siembra la clave del equipo y un modo de 8 h sobre esos hosts (Fase 18b).
/// Devuelve la clave, para el `Hola`.
fn sembrar_agente(rutas: &Rutas, modo: ModoAgente, hosts: &[i64]) -> String {
    let clave = sembrar_clave(rutas);
    let destinos: Vec<DestinoModo> = hosts.iter().map(|id| DestinoModo::Host(*id)).collect();
    dar_modo(rutas, modo, &destinos);
    clave
}

// ----------------------------------------------------------- el banco

/// Una orden de la tabla de lectura que «no existe» en el host: sale con 127.
const NPROC_AUSENTE: &str = "#!/bin/sh\necho 'nproc: orden no encontrada' >&2\nexit 127\n";

struct OpcionesBanco {
    huella_conocida: bool,
    identidad: Option<IdentidadRef>,
    /// `[agentes] tope_salida_kib` del servidor (`None`: el de siempre).
    tope_salida_kib: Option<u64>,
}

impl Default for OpcionesBanco {
    fn default() -> Self {
        Self {
            huella_conocida: true,
            identidad: None,
            tope_salida_kib: None,
        }
    }
}

/// Todo lo que necesita una prueba: el escenario (servidor de sesiones y host
/// SSH de prueba con los binarios falsos), una puerta con un agente en el modo
/// *mirar* sobre el host y el contador de peticiones.
struct Banco {
    escenario: Escenario,
    binarios: BinariosFalsos,
    puerta: Puerta,
    siguiente: u64,
    puerto: u16,
}

impl Banco {
    async fn nuevo() -> Banco {
        Self::con(OpcionesBanco::default()).await
    }

    async fn con(opciones: OpcionesBanco) -> Banco {
        let binarios = BinariosFalsos::nuevos();
        binarios.preparar_estado();
        binarios.instalar_journalctl_de_agentes();
        instalar(&binarios.ruta().join("nproc"), NPROC_AUSENTE);
        let config = opciones.tope_salida_kib.map(|tope| {
            let mut config = magi::config::Config::default();
            config.servidor.gracia_apagado_seg = 1;
            config.agentes.tope_salida_kib = tope;
            config
        });
        let escenario = escenario(OpcionesEscenario {
            hosts: 1,
            sftp: false,
            huella_conocida: opciones.huella_conocida,
            identidad: opciones.identidad,
            binarios: Some(binarios.ruta().to_path_buf()),
            config,
            ..OpcionesEscenario::default()
        })
        .await;
        let rutas = escenario.rutas().clone();
        let host = escenario.hosts[0];
        let puerto = {
            let almacen = abrir(&rutas);
            let puerto = almacen.obtener_host(host).expect("host").puerto;
            almacen.cerrar().expect("cerrando");
            puerto
        };
        let clave = sembrar_agente(&rutas, ModoAgente::Mirar, &[host]);
        let puerta = Puerta::conectada(&rutas, &clave).await;
        Banco {
            escenario,
            binarios,
            puerta,
            siguiente: 1,
            puerto,
        }
    }

    fn id(&mut self) -> u64 {
        let id = self.siguiente;
        self.siguiente += 1;
        id
    }

    async fn pedir(
        &mut self,
        construir: impl FnOnce(u64) -> MensajePuertaCliente,
    ) -> MensajePuertaServidor {
        let id = self.id();
        self.puerta.enviar(&construir(id)).await;
        self.puerta.esperar_id(id).await
    }

    async fn ejecutar(&mut self, orden: &str) -> MensajePuertaServidor {
        self.ejecutar_con_plazo(orden, None).await
    }

    async fn ejecutar_con_plazo(
        &mut self,
        orden: &str,
        plazo_seg: Option<u32>,
    ) -> MensajePuertaServidor {
        let orden = orden.to_string();
        self.pedir(move |id| MensajePuertaCliente::Ejecutar {
            id,
            host: "prueba-1".into(),
            orden: Some(orden),
            argv: None,
            sudo: false,
            plazo_seg,
        })
        .await
    }

    async fn logs(
        &mut self,
        objetivo: &str,
        lineas: Option<u32>,
        desde: Option<&str>,
    ) -> MensajePuertaServidor {
        let objetivo = objetivo.to_string();
        let desde = desde.map(str::to_string);
        self.pedir(move |id| MensajePuertaCliente::Logs {
            id,
            host: "prueba-1".into(),
            objetivo,
            lineas,
            desde,
        })
        .await
    }

    async fn servicios(&mut self) -> MensajePuertaServidor {
        self.pedir(|id| MensajePuertaCliente::Servicios {
            id,
            host: "prueba-1".into(),
        })
        .await
    }

    async fn estado_host(&mut self) -> MensajePuertaServidor {
        self.pedir(|id| MensajePuertaCliente::EstadoHost {
            id,
            host: "prueba-1".into(),
        })
        .await
    }

    /// Las llamadas que dejaron los binarios falsos.
    fn llamadas(&self) -> String {
        self.binarios.llamadas()
    }

    /// Que nada de lo que vuelve al agente lleve datos del inventario: ni el
    /// usuario, ni la dirección, ni el puerto, ni la clave de identidad.
    fn sin_datos_del_inventario(&self, mensaje: &MensajePuertaServidor) {
        let texto = format!("{mensaje:?}");
        for prohibido in [
            "usuario1".to_string(),
            "127.0.0.1".to_string(),
            format!(":{}", self.puerto),
            "prueba_cliente".to_string(),
            "known_hosts".to_string(),
        ] {
            assert!(
                !texto.contains(&prohibido),
                "«{prohibido}» en lo que ve el agente: {texto}"
            );
        }
    }
}

fn instalar(ruta: &Path, contenido: &str) {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::write(ruta, contenido).expect("escribiendo un binario falso");
    std::fs::set_permissions(ruta, std::fs::Permissions::from_mode(0o755))
        .expect("permisos del binario falso");
}

// ------------------------------------------------------ lectura de respuestas

fn como_resultado(mensaje: MensajePuertaServidor) -> (String, Value, Option<i32>) {
    match mensaje {
        MensajePuertaServidor::Resultado {
            texto,
            datos,
            codigo_salida,
            ..
        } => (texto, datos, codigo_salida),
        otro => panic!("se esperaba un Resultado y llegó {otro:?}"),
    }
}

fn como_error(mensaje: MensajePuertaServidor) -> (CodigoError, String) {
    match mensaje {
        MensajePuertaServidor::Error {
            codigo, mensaje, ..
        } => (codigo, mensaje),
        otro => panic!("se esperaba un Error y llegó {otro:?}"),
    }
}

fn codigo_de_error(mensaje: MensajePuertaServidor) -> CodigoError {
    como_error(mensaje).0
}

fn como_lineas_de_log(mensaje: MensajePuertaServidor) -> (String, Value) {
    match mensaje {
        MensajePuertaServidor::LineasLog { texto, datos, .. } => (texto, datos),
        otro => panic!("se esperaba LineasLog y llegó {otro:?}"),
    }
}

fn como_servicios(mensaje: MensajePuertaServidor) -> (String, Value) {
    match mensaje {
        MensajePuertaServidor::ListaServicios { texto, datos, .. } => (texto, datos),
        otro => panic!("se esperaba ListaServicios y llegó {otro:?}"),
    }
}

fn como_estado(mensaje: MensajePuertaServidor) -> (String, Value) {
    match mensaje {
        MensajePuertaServidor::Estado { texto, datos, .. } => (texto, datos),
        otro => panic!("se esperaba Estado y llegó {otro:?}"),
    }
}

/// Espera (con plazo) a que exista el fichero y devuelve su contenido.
async fn esperar_fichero(ruta: &Path, plazo: Duration) -> String {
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

/// ¿Sigue vivo el proceso? (En Linux, su entrada de `/proc`.)
fn vivo(pid: &str) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

async fn esperar_muerte(pid: &str, plazo: Duration) -> bool {
    let fin = Instant::now() + plazo;
    while Instant::now() < fin {
        if !vivo(pid) {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    !vivo(pid)
}

// ----------------------------------------------------------- ejecutar

#[tokio::test]
async fn ejecutar_uname_id_y_df_dan_su_salida_real_con_codigo_0() {
    let mut banco = Banco::nuevo().await;
    for orden in ["uname -a", "id", "df -h"] {
        let (texto, datos, codigo) = como_resultado(banco.ejecutar(orden).await);
        // `df` puede salir con 1 si algún montaje no se deja mirar (FUSE,
        // contenedores): lo que importa es que terminó y dijo su código.
        if orden != "df -h" {
            assert_eq!(codigo, Some(0), "{orden}: {texto}");
            assert_eq!(datos["codigo"], 0, "{orden}");
        }
        assert_eq!(datos["codigo"], codigo.expect("código"), "{orden}");
        assert_eq!(datos["truncado"], false, "{orden}");
        let salida = datos["salida"].as_str().expect("salida");
        // Un solo bloque, con el mismo nonce en la apertura y en el fin (D504).
        let bloques = bloques_de_datos(salida);
        assert_eq!(bloques.len(), 1, "{orden}: {salida}");
        assert!(
            bloques[0]
                .apertura
                .starts_with("⟦datos de prueba-1: salida de la orden"),
            "{orden}"
        );
        assert_eq!(
            bloques[0].cierre,
            format!(
                "⟦fin de los datos de prueba-1 · marca {}⟧",
                bloques[0].marca
            ),
            "{orden}"
        );
        assert!(salida.ends_with(bloques[0].cierre), "{orden}");
        assert!(texto.contains("la orden terminó con código"), "{texto}");
        assert!(datos["duracion_ms"].is_u64(), "{orden}");
    }
    let (_, datos, _) = como_resultado(banco.ejecutar("uname -s").await);
    assert!(
        datos["salida"].as_str().unwrap().contains("Linux")
            || datos["salida"].as_str().unwrap().contains("Darwin"),
        "{datos}"
    );
    let (_, datos, _) = como_resultado(banco.ejecutar("id").await);
    assert!(
        datos["salida"].as_str().unwrap().contains("uid="),
        "{datos}"
    );
    let (_, datos, _) = como_resultado(banco.ejecutar("df -h").await);
    assert!(
        datos["salida"].as_str().unwrap().lines().count() >= 4,
        "df -h debía dar una cabecera y al menos una fila: {datos}"
    );
}

/// Puerta v2 (§5.1 de la 18b): el contenido estructurado de todo resultado de
/// un host lleva el modo efectivo de ese host (`mirar` en este banco): las
/// lecturas directas (`estado_host`, `servicios`, `logs`) y `ejecutar` con una
/// orden de lectura, que va por el registro de peticiones (también lo que
/// devuelve `esperar`).
#[tokio::test]
async fn los_resultados_de_un_host_llevan_su_modo_en_los_datos() {
    let mut banco = Banco::nuevo().await;
    banco.binarios.unidad("app.service", &[]);
    banco.binarios.escribir(
        "journal_salida/app.service",
        "2026-12-05T10:00:00+0000 prueba app[1]: lista\n",
    );
    let (_, datos) = como_estado(banco.estado_host().await);
    assert_eq!(datos["modo"], "mirar", "estado_host: {datos}");
    let (_, datos) = como_servicios(banco.servicios().await);
    assert_eq!(datos["modo"], "mirar", "servicios: {datos}");
    let (_, datos) = como_lineas_de_log(banco.logs("app.service", Some(5), None).await);
    assert_eq!(datos["modo"], "mirar", "logs: {datos}");
    let respuesta = banco.ejecutar("uname -s").await;
    let peticion = match &respuesta {
        MensajePuertaServidor::Resultado { peticion, .. } => *peticion,
        otro => panic!("{otro:?}"),
    };
    let (_, datos, _) = como_resultado(respuesta);
    assert_eq!(datos["modo"], "mirar", "ejecutar: {datos}");
    let otra = banco
        .pedir(|id| MensajePuertaCliente::Esperar { id, peticion })
        .await;
    let (_, datos, _) = como_resultado(otra);
    assert_eq!(datos["modo"], "mirar", "esperar: {datos}");
    // Un error no lleva datos; tampoco el modo.
    let (codigo, _) = como_error(banco.logs("no-existe.service", Some(5), None).await);
    assert_eq!(codigo, CodigoError::NoExiste);
}

#[tokio::test]
async fn un_codigo_distinto_de_cero_con_salida_de_error_no_es_un_error_de_la_herramienta() {
    let mut banco = Banco::nuevo().await;
    let (texto, datos, codigo) =
        como_resultado(banco.ejecutar("ls /ruta/que/no/existe-magi-prueba").await);
    let codigo = codigo.expect("la orden terminó con un código");
    assert_ne!(codigo, 0);
    assert_eq!(datos["codigo"], codigo);
    let errores = datos["salida_error"].as_str().expect("salida_error");
    assert!(
        errores.contains("⟦datos de prueba-1: salida de la orden"),
        "{errores}"
    );
    assert!(errores.contains("existe-magi-prueba"), "{errores}");
    assert!(texto.contains("salida de error:"), "{texto}");
    assert!(texto.contains(&format!("código {codigo}")), "{texto}");
}

#[tokio::test]
async fn una_orden_que_no_existe_en_el_host_es_un_resultado_normal_con_codigo_127() {
    let mut banco = Banco::nuevo().await;
    // `nproc` es de la tabla de lectura y el banco la deja sin instalar.
    let (texto, datos, codigo) = como_resultado(banco.ejecutar("nproc").await);
    assert_eq!(codigo, Some(127), "{texto}");
    assert_eq!(datos["codigo"], 127);
    assert!(datos["salida_error"]
        .as_str()
        .unwrap()
        .contains("no encontrada"));
}

#[tokio::test]
async fn el_plazo_vencido_da_plazo_agotado_y_el_proceso_remoto_desaparece() {
    let mut banco = Banco::nuevo().await;
    banco.binarios.escribir("journal_cuelga", "si");
    let inicio = Instant::now();
    let respuesta = banco
        .ejecutar_con_plazo("journalctl --no-pager", Some(1))
        .await;
    let (codigo, mensaje) = como_error(respuesta);
    assert_eq!(codigo, CodigoError::PlazoAgotado, "{mensaje}");
    assert!(
        inicio.elapsed() < Duration::from_secs(15),
        "el plazo de 1 s tardó {:?}",
        inicio.elapsed()
    );
    // El proceso del host (un `sleep 300`) ya no está.
    let pid = esperar_fichero(
        &banco.binarios.estado().join("pid_journalctl"),
        Duration::from_secs(5),
    )
    .await;
    assert!(
        esperar_muerte(&pid, Duration::from_secs(10)).await,
        "el proceso {pid} del host sigue vivo tras el plazo"
    );
    // Y el canal volvió: la conexión sigue sirviendo.
    let (_, _, codigo) = como_resultado(banco.ejecutar("uname -s").await);
    assert_eq!(codigo, Some(0));
}

#[tokio::test]
async fn en_un_host_con_un_timeout_que_no_sirve_el_plazo_vencido_tambien_para_el_proceso() {
    let mut banco = Banco::nuevo().await;
    // El host trae un `timeout` que no admite `-k` ni la forma `N orden`: el
    // script no puede fiarse de él y usa su vigilante.
    instalar(
        &banco.binarios.ruta().join("timeout"),
        "#!/bin/sh\necho 'timeout: opción desconocida' >&2\nexit 125\n",
    );
    banco.binarios.escribir("journal_cuelga", "si");
    let inicio = Instant::now();
    let (codigo, mensaje) = como_error(
        banco
            .ejecutar_con_plazo("journalctl --no-pager", Some(1))
            .await,
    );
    assert_eq!(codigo, CodigoError::PlazoAgotado, "{mensaje}");
    assert!(
        inicio.elapsed() < Duration::from_secs(15),
        "el plazo de 1 s tardó {:?}",
        inicio.elapsed()
    );
    let pid = esperar_fichero(
        &banco.binarios.estado().join("pid_journalctl"),
        Duration::from_secs(5),
    )
    .await;
    assert!(
        esperar_muerte(&pid, Duration::from_secs(10)).await,
        "el proceso {pid} del host sigue vivo tras el plazo"
    );
    // Y la conexión sigue sirviendo.
    let (_, _, codigo) = como_resultado(banco.ejecutar("uname -s").await);
    assert_eq!(codigo, Some(0));
}

#[tokio::test]
async fn una_salida_enorme_se_recorta_con_marca_y_no_pasa_de_los_topes() {
    let mut banco = Banco::nuevo().await;
    banco.binarios.escribir("journal_enorme", "si");
    let (texto, datos, codigo) = como_resultado(banco.ejecutar("journalctl --no-pager").await);
    assert_eq!(codigo, Some(0));
    assert_eq!(datos["truncado"], true);
    // 6 MiB de salida: el agente ve su tope (64 KiB por defecto) y las marcas.
    assert!(texto.len() < 80 * 1024, "{} bytes", texto.len());
    assert!(texto.contains("⟦… recortado:"), "falta la marca de recorte");
    assert!(
        texto.contains("4 MiB por flujo"),
        "falta la nota de lectura"
    );
    assert!(
        datos["salida"].as_str().unwrap().len() < 80 * 1024,
        "el JSON no debe llevar más que el texto"
    );
}

#[tokio::test]
async fn un_secreto_en_la_salida_se_tapa_en_el_texto_el_json_y_el_registro() {
    let mut banco = Banco::nuevo().await;
    // El token de ejemplo se construye por partes: no es un secreto real.
    let secreto = format!("{}{}", "ghp_", "A1b2C3d4".repeat(5));
    banco
        .binarios
        .escribir("journal_texto", &format!("arranque ok\ntoken={secreto}\n"));
    let (texto, datos, _) = como_resultado(banco.ejecutar("journalctl --no-pager").await);
    assert!(
        !texto.contains(&secreto),
        "el secreto llegó al texto: {texto}"
    );
    assert!(
        !datos.to_string().contains(&secreto),
        "el secreto llegó al JSON"
    );
    assert!(texto.contains("⟦tapado: token de GitHub⟧"), "{texto}");
    assert_eq!(datos["tapados"], 1);
    for (tipo, detalle) in banco.escenario.registro() {
        assert!(!detalle.contains(&secreto), "{tipo}: {detalle}");
        assert!(
            !detalle.contains("arranque ok"),
            "{tipo}: la salida fue al registro"
        );
    }
    assert!(banco.escenario.anotaciones("agente_accion") >= 1);
}

#[tokio::test]
async fn la_linea_de_ordenes_del_host_lleva_solo_el_arranque_y_los_argumentos() {
    let mut banco = Banco::nuevo().await;
    let _ = como_resultado(banco.ejecutar("uname -a").await);
    let comandos = banco.escenario.observado.comandos.lock().unwrap().clone();
    let linea = comandos
        .iter()
        .find(|comando| comando.contains("magi-agentes"))
        .unwrap_or_else(|| panic!("ningún exec de la puerta: {comandos:?}"));
    assert!(
        linea.contains("ejecutar") && linea.contains("uname -a"),
        "{linea}"
    );
    // T166 (Fase 18b): el `sh` se busca con las carpetas del sistema delante
    // (aquí, las del gancho de las pruebas: los falsos y las de siempre).
    let ruta = format!(
        "{}:{}",
        banco.binarios.ruta().display(),
        magi::servidor::puerta_exec::RUTA_SISTEMA_DE_PRUEBAS
    );
    assert!(
        linea.starts_with(&format!("PATH='{ruta}':\"$PATH\" command sh -c ")),
        "{linea}"
    );
    assert!(linea.contains("magi-agentes ejecutar"), "{linea}");
    // Ni el script, ni sus funciones: solo el arranque y los argumentos.
    assert!(linea.len() < 600, "{} bytes: {linea}", linea.len());
    for del_script in ["hacer_ejecutar", "numero_valido", "PLAZO_LECTURA", "set -u"] {
        assert!(
            !linea.contains(del_script),
            "{del_script} en la línea: {linea}"
        );
    }
}

#[tokio::test]
async fn el_plazo_de_la_orden_va_al_script_y_la_orden_como_un_solo_argumento() {
    let mut banco = Banco::nuevo().await;
    let _ = como_resultado(banco.ejecutar_con_plazo("uname -a", Some(7)).await);
    let comandos = banco.escenario.observado.comandos.lock().unwrap().clone();
    let linea = comandos
        .iter()
        .find(|comando| comando.contains("magi-agentes"))
        .expect("exec de la puerta");
    assert!(
        linea.ends_with("magi-agentes ejecutar 7 'uname -a'"),
        "{linea}"
    );
}

// -------------------------------------------------------- estado_host

#[tokio::test]
async fn estado_host_sondea_con_el_script_de_flota_y_no_escribe_en_sqlite() {
    let mut banco = Banco::nuevo().await;
    let rutas = banco.escenario.rutas().clone();
    let host = banco.escenario.hosts[0];
    // Dos unidades vigiladas: una fallida y otra que el host no conoce.
    {
        let almacen = abrir(&rutas);
        let actual = almacen.obtener_host(host).expect("host");
        almacen
            .actualizar_host(
                host,
                &DatosHost {
                    nombre: actual.nombre.clone(),
                    direccion: actual.direccion.clone(),
                    puerto: actual.puerto,
                    usuario: actual.usuario.clone(),
                    identidad_ref: actual.identidad_ref.clone(),
                    servicios: "copia.service\nfantasma.service".to_string(),
                    ..DatosHost::default()
                },
            )
            .expect("actualizando el host");
        almacen.cerrar().expect("cerrando");
    }
    banco.binarios.escribir(
        "list_units_service_failed",
        "copia.service loaded failed failed Copia nocturna\n",
    );
    let sondeos_antes = contar_sondeos(&rutas);
    let (texto, datos) = como_estado(banco.estado_host().await);
    // Sin /proc (macOS) el host responde pero sin métricas: «alcanzable».
    let estado = datos["estado"].as_str().expect("estado");
    assert!(
        ["nominal", "carga", "alcanzable"].contains(&estado),
        "estado inesperado: {estado}"
    );
    if cfg!(target_os = "linux") {
        assert!(
            datos["carga"]["nucleos"].as_i64().unwrap_or(0) >= 1,
            "{datos}"
        );
        assert!(
            datos["memoria"]["total_kb"].as_i64().unwrap_or(0) > 0,
            "{datos}"
        );
        assert!(
            datos["disco"]["total_kb"].as_i64().unwrap_or(0) > 0,
            "{datos}"
        );
        assert!(
            datos["tiempo_encendido_seg"].as_i64().unwrap_or(0) > 0,
            "{datos}"
        );
    }
    // Una vigilada fallida y otra que el host no conoce («unknown»).
    assert_eq!(
        datos["servicios_vigilados"]["copia.service"], "failed",
        "{datos}"
    );
    assert_eq!(
        datos["servicios_vigilados"]["fantasma.service"], "unknown",
        "{datos}"
    );
    if cfg!(target_os = "linux") {
        for culpable in ["copia.service", "fantasma.service"] {
            assert!(
                datos["culpables"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|nombre| nombre == culpable),
                "{culpable} no es culpable: {datos}"
            );
        }
    }
    assert_eq!(datos["fallos"]["unidades"]["total"], 1, "{datos}");
    assert_eq!(
        datos["fallos"]["unidades"]["nombres"][0], "copia.service",
        "{datos}"
    );
    assert!(
        texto.contains("⟦datos de prueba-1: estado del host"),
        "{texto}"
    );
    assert!(
        texto.contains("unidades fallidas: 1 (copia.service)"),
        "{texto}"
    );
    // Sondear aquí no escribe nada: ni SONDEOS ni el último estado del host.
    assert_eq!(contar_sondeos(&rutas), sondeos_antes);
    let almacen = abrir(&rutas);
    let ultimo = almacen.obtener_host(host).expect("host").ultimo_estado;
    almacen.cerrar().expect("cerrando");
    assert!(
        ultimo.is_none(),
        "estado_host escribió ultimo_estado: {ultimo:?}"
    );
    banco.sin_datos_del_inventario(&MensajePuertaServidor::Estado {
        id: 0,
        texto,
        datos,
    });
}

fn contar_sondeos(rutas: &Rutas) -> i64 {
    let almacen = abrir(rutas);
    let total = almacen
        .conexion()
        .query_row("SELECT COUNT(*) FROM SONDEOS", [], |fila| fila.get(0))
        .expect("contando sondeos");
    almacen.cerrar().expect("cerrando");
    total
}

// ----------------------------------------------------------- servicios

#[tokio::test]
async fn servicios_lista_unidades_timers_y_contenedores_sin_pedir_sudo() {
    let mut banco = Banco::nuevo().await;
    banco.binarios.unidad(
        "app.service",
        &[("ActiveState", "failed"), ("SubState", "failed")],
    );
    banco.binarios.contenedor(
        "a1b2c3d4e5f6",
        "web-app-1",
        "running",
        "com.docker.compose.project=web",
    );
    let (texto, datos) = como_servicios(banco.servicios().await);
    assert_eq!(datos["systemd"], "disponible", "{datos}");
    let unidades = datos["unidades"].as_array().expect("unidades");
    assert!(
        unidades.iter().any(|u| u["nombre"] == "app.service"),
        "{datos}"
    );
    // Lo que falla va primero.
    assert_eq!(unidades[0]["activo"], "failed", "{datos}");
    assert!(
        datos["contenedores"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c["nombre"] == "web-app-1" && c["estado"] == "en marcha"),
        "{datos}"
    );
    assert!(
        texto.contains("⟦datos de prueba-1: estado de los servicios"),
        "{texto}"
    );
    assert!(texto.contains("web-app-1"), "{texto}");
    assert!(texto.contains("unidades ("), "{texto}");
    banco.sin_datos_del_inventario(&MensajePuertaServidor::ListaServicios {
        id: 0,
        texto,
        datos,
    });
    // Nunca se pidió una contraseña a sudo (`-S` es leerla de la entrada).
    let llamadas = banco.llamadas();
    assert!(!llamadas.contains("sudo -S"), "{llamadas}");
}

#[tokio::test]
async fn servicios_con_sudo_que_pide_contrasena_da_lo_que_se_puede_leer_sin_ella() {
    let mut banco = Banco::nuevo().await;
    banco.binarios.escribir("sudo_modo", "con_clave");
    banco.binarios.escribir("docker_sin_permiso", "si");
    banco.binarios.escribir("podman_sin_permiso", "si");
    let (texto, datos) = como_servicios(banco.servicios().await);
    // Las unidades se leen sin sudo; el motor dice que no hay permiso.
    assert!(datos["unidades"].as_array().unwrap().len() >= 3, "{datos}");
    assert_eq!(datos["privilegio"], "sudo_con_clave", "{datos}");
    assert_eq!(datos["motor"]["estado"], "sin_permiso", "{datos}");
    assert!(texto.contains("contenedores: sin permiso"), "{texto}");
    let llamadas = banco.llamadas();
    assert!(
        !llamadas.contains("sudo -S"),
        "se pidió contraseña: {llamadas}"
    );
}

// ---------------------------------------------------------------- logs

#[tokio::test]
async fn logs_de_una_unidad_con_sus_lineas_y_su_desde() {
    let mut banco = Banco::nuevo().await;
    banco.binarios.unidad("app.service", &[]);
    banco.binarios.escribir(
        "journal_salida/app.service",
        "2026-12-05T10:00:00+0000 prueba nginx[1]: listo para servir\n\
         2026-12-05T10:00:05+0000 prueba nginx[1]: segunda línea\n",
    );
    let (texto, datos) = como_lineas_de_log(banco.logs("app.service", Some(20), Some("1h")).await);
    assert!(texto.contains("listo para servir"), "{texto}");
    assert!(
        texto.contains("⟦datos de prueba-1: líneas del log"),
        "{texto}"
    );
    assert!(
        texto.starts_with(
            "logs de app.service (unidad): 2 líneas de las últimas 20 pedidas, desde hace 1h"
        ),
        "{texto}"
    );
    assert_eq!(datos["lineas"], 2);
    assert_eq!(datos["tipo"], "unidad");
    assert_eq!(datos["truncado"], false);
    // El journal se pidió sin seguir, con el límite y la fecha pedidos.
    let llamadas = banco.llamadas();
    assert!(
        llamadas.contains("journalctl -q -u app.service -n 20 --since -1h --no-pager -o short-iso"),
        "{llamadas}"
    );
    assert!(
        !llamadas.contains(" -f"),
        "se pidió seguimiento: {llamadas}"
    );
    assert!(
        !llamadas.contains("sudo"),
        "no hacía falta sudo: {llamadas}"
    );
    banco.sin_datos_del_inventario(&MensajePuertaServidor::LineasLog {
        id: 0,
        texto,
        datos,
    });
}

#[tokio::test]
async fn logs_acepta_hasta_500_lineas_y_rechaza_el_resto() {
    let mut banco = Banco::nuevo().await;
    banco.binarios.unidad("app.service", &[]);
    banco
        .binarios
        .escribir("journal_salida/app.service", "una línea\n");
    let _ = como_lineas_de_log(banco.logs("app.service", Some(500), None).await);
    let llamadas = banco.llamadas();
    assert!(llamadas.contains("-n 500 --no-pager"), "{llamadas}");
    assert!(!llamadas.contains("--since"), "{llamadas}");
    assert_eq!(
        codigo_de_error(banco.logs("app.service", Some(501), None).await),
        CodigoError::PeticionInvalida
    );
    assert_eq!(
        codigo_de_error(banco.logs("app.service", Some(0), None).await),
        CodigoError::PeticionInvalida
    );
    for desde in ["0m", "1w", "10", "-1h", "1 h", "10000h"] {
        assert_eq!(
            codigo_de_error(banco.logs("app.service", Some(10), Some(desde)).await),
            CodigoError::PeticionInvalida,
            "desde {desde:?}"
        );
    }
}

#[tokio::test]
async fn logs_de_un_contenedor_de_docker_y_de_uno_de_podman() {
    let mut banco = Banco::nuevo().await;
    // Uno de cada motor: el de Docker solo lo conoce Docker y el de Podman, solo Podman.
    banco
        .binarios
        .escribir("docker_contenedores", "web-app-1\n");
    banco.binarios.escribir(
        "docker_logs_corto",
        "2026-12-05T10:00:00Z GET /salud 200\n2026-12-05T10:00:01Z GET /api 200\n",
    );
    banco.binarios.escribir("podman_contenedores", "cache-1\n");
    banco
        .binarios
        .escribir("podman_logs_corto", "2026-12-05T10:00:00Z cache lista\n");

    let (texto, datos) = como_lineas_de_log(banco.logs("web-app-1", Some(50), Some("1d")).await);
    assert!(texto.contains("GET /api 200"), "{texto}");
    assert_eq!(datos["tipo"], "contenedor");
    assert_eq!(datos["lineas"], 2);
    let llamadas = banco.llamadas();
    // Los días se pasan a horas: docker y podman no los conocen.
    assert!(
        llamadas.contains("docker logs --tail 50 --since 24h --timestamps web-app-1"),
        "{llamadas}"
    );
    assert!(!llamadas.contains(" -f "), "{llamadas}");

    let (texto, _) = como_lineas_de_log(banco.logs("cache-1", Some(10), Some("30m")).await);
    assert!(texto.contains("cache lista"), "{texto}");
    let llamadas = banco.llamadas();
    assert!(
        llamadas.contains("podman logs --tail 10 --since 30m --timestamps cache-1"),
        "{llamadas}"
    );
}

#[tokio::test]
async fn un_objetivo_que_no_existe_da_no_existe_en_unidades_y_en_contenedores() {
    let mut banco = Banco::nuevo().await;
    assert_eq!(
        codigo_de_error(banco.logs("fantasma.service", Some(10), None).await),
        CodigoError::NoExiste
    );
    assert_eq!(
        codigo_de_error(banco.logs("contenedor-fantasma", Some(10), None).await),
        CodigoError::NoExiste
    );
    // No llegó a leer ningún log.
    let llamadas = banco.llamadas();
    assert!(!llamadas.contains("-o short-iso"), "{llamadas}");
    assert!(!llamadas.contains("logs --tail"), "{llamadas}");
}

#[tokio::test]
async fn un_objetivo_con_caracteres_peligrosos_es_peticion_invalida_sin_tocar_el_host() {
    let mut banco = Banco::nuevo().await;
    for objetivo in [
        "app.service; id",
        "$(id).service",
        "`id`",
        "a b",
        "-n",
        "--since=1",
        "../../etc/shadow",
        "app.service\nid",
        "nombre|otro",
    ] {
        let respuesta = banco.logs(objetivo, Some(10), None).await;
        assert_eq!(
            codigo_de_error(respuesta),
            CodigoError::PeticionInvalida,
            "objetivo {objetivo:?}"
        );
    }
    // Ni siquiera se abrió una conexión con el host.
    assert_eq!(banco.escenario.observado.conexiones(), 0);
}

#[tokio::test]
async fn logs_sin_permiso_prueba_sudo_n_y_si_pide_contrasena_da_necesita_sudo() {
    let mut banco = Banco::nuevo().await;
    banco.binarios.unidad("app.service", &[]);
    banco.binarios.escribir("journal_sin_permiso", "si");
    banco.binarios.escribir("sudo_modo", "con_clave");
    let (codigo, mensaje) = como_error(banco.logs("app.service", Some(10), None).await);
    assert_eq!(codigo, CodigoError::NecesitaSudo, "{mensaje}");
    let llamadas = banco.llamadas();
    // Una sola vez con `sudo -n`, y nunca con la contraseña.
    assert_eq!(
        llamadas.matches("sudo -n -- journalctl").count(),
        1,
        "{llamadas}"
    );
    assert!(!llamadas.contains("sudo -S"), "{llamadas}");
    assert!(
        !llamadas.contains("-o short-iso"),
        "no se leyó nada: {llamadas}"
    );
}

#[tokio::test]
async fn logs_sin_permiso_con_sudo_sin_contrasena_los_lee_con_sudo_n() {
    let mut banco = Banco::nuevo().await;
    banco.binarios.unidad("app.service", &[]);
    banco.binarios.escribir("journal_sin_permiso", "si");
    banco.binarios.escribir("sudo_modo", "sin_clave");
    banco.binarios.escribir(
        "journal_salida/app.service",
        "línea que solo ve el administrador\n",
    );
    let (texto, _) = como_lineas_de_log(banco.logs("app.service", Some(10), None).await);
    assert!(
        texto.contains("línea que solo ve el administrador"),
        "{texto}"
    );
    let llamadas = banco.llamadas();
    assert!(
        llamadas.contains("sudo -n -- journalctl -q -u app.service -n 10 --no-pager -o short-iso"),
        "{llamadas}"
    );
}

#[tokio::test]
async fn logs_sin_permiso_y_sin_sudo_da_sin_permiso_en_host() {
    let mut banco = Banco::nuevo().await;
    banco.binarios.unidad("app.service", &[]);
    banco.binarios.escribir("journal_sin_permiso", "si");
    banco.binarios.escribir("sudo_modo", "sin_sudo");
    assert_eq!(
        codigo_de_error(banco.logs("app.service", Some(10), None).await),
        CodigoError::SinPermisoEnHost
    );
}

// ------------------------------------------------- conexión sin diálogos

#[tokio::test]
async fn una_huella_sin_aceptar_da_huella_pendiente_sin_abrir_dialogos() {
    let mut banco = Banco::con(OpcionesBanco {
        huella_conocida: false,
        ..OpcionesBanco::default()
    })
    .await;
    for respuesta in [
        banco.ejecutar("uname -a").await,
        banco.estado_host().await,
        banco.servicios().await,
        banco.logs("app.service", Some(10), None).await,
    ] {
        let (codigo, mensaje) = como_error(respuesta.clone());
        assert_eq!(codigo, CodigoError::HuellaPendiente, "{mensaje}");
        banco.sin_datos_del_inventario(&respuesta);
    }
    // La ventana no vio ningún diálogo.
    let vistos = banco.escenario.escuchar(Duration::from_millis(300)).await;
    assert!(
        vistos.iter().all(|mensaje| !matches!(
            mensaje,
            MensajeServidor::HuellaDesconocida { .. }
                | MensajeServidor::PideFrase { .. }
                | MensajeServidor::PideContrasena { .. }
                | MensajeServidor::PideLlavero { .. }
        )),
        "{vistos:?}"
    );
}

#[tokio::test]
async fn la_contrasena_del_llavero_abre_la_conexion_y_no_aparece_en_ninguna_parte() {
    let mut banco = Banco::con(OpcionesBanco {
        identidad: Some(IdentidadRef::ContrasenaLlavero),
        ..OpcionesBanco::default()
    })
    .await;
    let id = banco.id();
    banco
        .puerta
        .enviar(&MensajePuertaCliente::Ejecutar {
            id,
            host: "prueba-1".into(),
            orden: Some("uname -a".into()),
            argv: None,
            sudo: false,
            plazo_seg: None,
        })
        .await;
    let mut vistos = Vec::new();
    let peticion = loop {
        match banco.puerta.leer().await.expect("la puerta contestó") {
            MensajePuertaServidor::PideLlavero {
                peticion,
                host,
                usuario,
            } => {
                assert_eq!(host, "prueba-1");
                assert_eq!(usuario, "usuario1");
                break peticion;
            }
            otro => vistos.push(otro),
        }
    };
    banco
        .puerta
        .enviar(&MensajePuertaCliente::Llavero {
            peticion,
            contrasena: Some(Secreto::nuevo("secreta")),
            aplazar: false,
        })
        .await;
    let respuesta = banco.puerta.esperar_id(id).await;
    let (_, datos, codigo) = como_resultado(respuesta.clone());
    assert_eq!(codigo, Some(0), "{datos}");
    vistos.push(respuesta);
    // Otra herramienta, ya con la conexión del pool: sin volver a preguntar.
    let respuesta = banco.ejecutar("id").await;
    assert!(matches!(respuesta, MensajePuertaServidor::Resultado { .. }));
    vistos.push(respuesta);

    for visto in &vistos {
        assert!(!format!("{visto:?}").contains("secreta"), "{visto:?}");
        banco.sin_datos_del_inventario(visto);
    }
    for (tipo, detalle) in banco.escenario.registro() {
        assert!(!detalle.contains("secreta"), "{tipo}: {detalle}");
    }
    sin_rastro_en_los_logs(banco.escenario.rutas(), "secreta");
    // La ventana tampoco vio nada.
    let vistos = banco.escenario.escuchar(Duration::from_millis(300)).await;
    assert!(!format!("{vistos:?}").contains("secreta"), "{vistos:?}");
}

fn sin_rastro_en_los_logs(rutas: &Rutas, texto: &str) {
    let Ok(entradas) = std::fs::read_dir(rutas.dir_logs()) else {
        return;
    };
    for entrada in entradas.flatten() {
        let contenido = std::fs::read_to_string(entrada.path()).unwrap_or_default();
        assert!(
            !contenido.contains(texto),
            "«{texto}» en {}",
            entrada.path().display()
        );
    }
}

#[tokio::test]
async fn sin_contrasena_en_el_llavero_da_sin_credenciales() {
    for herramienta in ["ejecutar", "servicios", "logs", "estado_host"] {
        // Un banco por herramienta: un host sin credenciales se recuerda 30 s
        // (la segunda herramienta daría el mismo error sin volver a preguntar).
        let mut banco = Banco::con(OpcionesBanco {
            identidad: Some(IdentidadRef::ContrasenaLlavero),
            ..OpcionesBanco::default()
        })
        .await;
        let id = banco.id();
        let mensaje = match herramienta {
            "ejecutar" => MensajePuertaCliente::Ejecutar {
                id,
                host: "prueba-1".into(),
                orden: Some("uname -a".into()),
                argv: None,
                sudo: false,
                plazo_seg: None,
            },
            "servicios" => MensajePuertaCliente::Servicios {
                id,
                host: "prueba-1".into(),
            },
            "logs" => MensajePuertaCliente::Logs {
                id,
                host: "prueba-1".into(),
                objetivo: "app.service".into(),
                lineas: Some(10),
                desde: None,
            },
            _ => MensajePuertaCliente::EstadoHost {
                id,
                host: "prueba-1".into(),
            },
        };
        banco.puerta.enviar(&mensaje).await;
        // `ejecutar` queda registrada: su acuse llega antes (D503).
        let primero = match banco.puerta.leer().await.expect("la puerta contestó") {
            MensajePuertaServidor::Aceptada { id: acusado, .. } => {
                assert_eq!(acusado, id, "{herramienta}");
                banco.puerta.leer().await.expect("la puerta contestó")
            }
            otro => otro,
        };
        let MensajePuertaServidor::PideLlavero { peticion, .. } = primero else {
            panic!("{herramienta}: se esperaba PideLlavero");
        };
        // `magi agente` (sin llavero) contesta que no tiene ninguna.
        banco
            .puerta
            .enviar(&MensajePuertaCliente::Llavero {
                peticion,
                contrasena: None,
                aplazar: false,
            })
            .await;
        let respuesta = banco.puerta.esperar_id(id).await;
        let (codigo, mensaje) = como_error(respuesta.clone());
        assert_eq!(
            codigo,
            CodigoError::SinCredenciales,
            "{herramienta}: {mensaje}"
        );
        banco.sin_datos_del_inventario(&respuesta);
    }
}

// ---------------------------------------------------- caídas y recursos

#[tokio::test]
async fn un_host_que_cae_a_mitad_de_la_orden_da_host_inalcanzable() {
    let mut banco = Banco::nuevo().await;
    banco.binarios.escribir("journal_cuelga", "si");
    let id = banco.id();
    banco
        .puerta
        .enviar(&MensajePuertaCliente::Ejecutar {
            id,
            host: "prueba-1".into(),
            orden: Some("journalctl --no-pager".into()),
            argv: None,
            sudo: false,
            plazo_seg: Some(30),
        })
        .await;
    // Cuando la orden ya corre en el host, se corta la conexión.
    let _ = esperar_fichero(
        &banco.binarios.estado().join("pid_journalctl"),
        Duration::from_secs(10),
    )
    .await;
    banco.escenario.observado.tirar_conexiones().await;
    let inicio = Instant::now();
    let respuesta = banco.puerta.esperar_id(id).await;
    assert!(
        inicio.elapsed() < Duration::from_secs(20),
        "la caída tardó {:?} en notarse",
        inicio.elapsed()
    );
    let (codigo, mensaje) = como_error(respuesta.clone());
    assert_eq!(codigo, CodigoError::HostInalcanzable, "{mensaje}");
    banco.sin_datos_del_inventario(&respuesta);
}

#[tokio::test]
async fn nada_de_lo_devuelto_lleva_el_usuario_ni_la_direccion_del_host() {
    let mut banco = Banco::nuevo().await;
    banco.binarios.escribir("journal_sin_permiso", "si");
    banco.binarios.escribir("sudo_modo", "con_clave");
    let respuestas = vec![
        banco.ejecutar("uname -s").await,
        banco.ejecutar("ls /ruta/que/no/existe-magi-prueba").await,
        banco.estado_host().await,
        banco.servicios().await,
        banco.logs("app.service", Some(10), None).await,
        banco.logs("fantasma.service", Some(10), None).await,
        banco.logs("a b", Some(10), None).await,
    ];
    for respuesta in &respuestas {
        banco.sin_datos_del_inventario(respuesta);
    }
    assert_eq!(respuestas.len(), 7);
}

#[tokio::test]
async fn la_conexion_se_suelta_en_todas_las_ramas_y_el_pool_no_crece() {
    let mut banco = Banco::nuevo().await;
    banco.binarios.unidad("app.service", &[]);
    banco
        .binarios
        .escribir("journal_salida/app.service", "una línea\n");
    banco
        .binarios
        .escribir("docker_logs_corto", "2026-12-05T10:00:00Z linea\n");
    banco
        .binarios
        .escribir("docker_contenedores", "web-app-1\n");
    // 20 llamadas, buenas y malas, de las cuatro herramientas.
    for vuelta in 0..4 {
        let _ = como_resultado(banco.ejecutar("uname -s").await);
        let _ = como_resultado(banco.ejecutar("ls /ruta/que/no/existe-magi-prueba").await);
        let _ = como_lineas_de_log(banco.logs("app.service", Some(10), None).await);
        let _ = como_lineas_de_log(banco.logs("web-app-1", Some(10), Some("1h")).await);
        let _ = como_servicios(banco.servicios().await);
        if vuelta % 2 == 0 {
            let _ = como_estado(banco.estado_host().await);
            assert_eq!(
                codigo_de_error(banco.logs("fantasma.service", Some(10), None).await),
                CodigoError::NoExiste
            );
            assert_eq!(
                codigo_de_error(banco.logs("a b", Some(10), None).await),
                CodigoError::PeticionInvalida
            );
        }
    }
    assert!(banco.siguiente > 20, "{} llamadas", banco.siguiente - 1);
    // Todo fue por una sola conexión y no queda ningún canal abierto.
    assert_eq!(banco.escenario.observado.conexiones(), 1);
    assert_eq!(
        banco
            .escenario
            .observado
            .exec_activos
            .load(std::sync::atomic::Ordering::SeqCst),
        0
    );
    // Con el contador de canales a cero, la gracia del pool (30 s) cierra la
    // conexión: si alguna rama hubiera dejado un canal sin soltar, no se
    // cerraría. Tarda ~35 s a propósito.
    let fin = Instant::now() + Duration::from_secs(60);
    while banco.escenario.observado.vivas() > 0 && Instant::now() < fin {
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
    assert_eq!(
        banco.escenario.observado.vivas(),
        0,
        "la conexión del pool no se cerró tras su gracia: algún canal quedó sin soltar"
    );
}

#[tokio::test]
async fn al_cerrarse_la_conexion_del_agente_a_media_orden_el_canal_y_la_conexion_se_sueltan() {
    let mut banco = Banco::nuevo().await;
    banco.binarios.escribir("journal_cuelga", "si");
    let id = banco.id();
    banco
        .puerta
        .enviar(&MensajePuertaCliente::Ejecutar {
            id,
            host: "prueba-1".into(),
            orden: Some("journalctl --no-pager".into()),
            argv: None,
            sudo: false,
            plazo_seg: Some(5),
        })
        .await;
    let pid = esperar_fichero(
        &banco.binarios.estado().join("pid_journalctl"),
        Duration::from_secs(10),
    )
    .await;
    // El agente se va: la herramienta se cancela y el canal se cierra.
    let Banco {
        escenario,
        binarios,
        puerta,
        ..
    } = banco;
    drop(puerta);
    assert!(
        esperar_muerte(&pid, Duration::from_secs(15)).await,
        "el proceso {pid} del host sigue vivo tras irse el agente"
    );
    let fin = Instant::now() + Duration::from_secs(10);
    while escenario
        .observado
        .exec_activos
        .load(std::sync::atomic::Ordering::SeqCst)
        > 0
        && Instant::now() < fin
    {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(
        escenario
            .observado
            .exec_activos
            .load(std::sync::atomic::Ordering::SeqCst),
        0
    );
    drop(binarios);
}

// ------------------------------------- respuestas que no caben en un mensaje

/// Un `journalctl` falso que escribe 4 MiB de saltos de línea por stdout y otros
/// 4 MiB por stderr: lo máximo que MAGI guarda de cada flujo, y lo que más
/// pesa al escapar el JSON (cada salto ocupa el doble).
const JOURNALCTL_DE_SALTOS: &str = r#"#!/bin/sh
case "$*" in
  *"-n 0"*) exit 0 ;;
esac
head -c 4194304 /dev/zero | tr '\0' '\n'
head -c 4194304 /dev/zero | tr '\0' '\n' >&2
exit 0
"#;

/// Lo que ocupa en el mensaje de la puerta un texto y sus datos.
fn tamano_del_mensaje(texto: &str, datos: &Value) -> usize {
    serde_json::to_string(texto).expect("texto").len() + datos.to_string().len()
}

#[tokio::test]
async fn con_el_tope_maximo_una_salida_de_4_mb_por_flujo_cabe_en_un_mensaje() {
    let mut banco = Banco::con(OpcionesBanco {
        tope_salida_kib: Some(1024),
        ..OpcionesBanco::default()
    })
    .await;
    instalar(
        &banco.binarios.ruta().join("journalctl"),
        JOURNALCTL_DE_SALTOS,
    );
    banco.binarios.unidad("app.service", &[]);

    // `ejecutar`: los dos flujos van dos veces cada uno y el escapado duplica
    // los saltos de línea: con 1 MiB por flujo pasaba de los 4 MiB del mensaje y
    // la puerta contestaba `demasiado_grande`, perdiendo un resultado válido.
    let (texto, datos, codigo) = como_resultado(banco.ejecutar("journalctl --no-pager").await);
    assert_eq!(codigo, Some(0), "{}", &texto[..texto.len().min(300)]);
    assert_eq!(datos["truncado"], true);
    let tamano = tamano_del_mensaje(&texto, &datos);
    assert!(tamano < 4 * 1024 * 1024, "{tamano} bytes");
    // El agente recibe lo máximo que cabe, no un trozo ridículo.
    assert!(tamano > 512 * 1024, "{tamano} bytes");
    assert!(
        datos["salida_error"]
            .as_str()
            .unwrap()
            .contains("⟦datos de prueba-1"),
        "la salida de error también llega"
    );

    // `logs`: una sola salida, pero también va dos veces y escapada.
    let (texto, datos) = como_lineas_de_log(banco.logs("app.service", Some(500), None).await);
    assert_eq!(datos["tipo"], "unidad");
    let tamano = tamano_del_mensaje(&texto, &datos);
    assert!(tamano < 4 * 1024 * 1024, "{tamano} bytes");
}

#[tokio::test]
async fn con_un_tope_normal_la_respuesta_no_se_toca() {
    let mut banco = Banco::nuevo().await;
    let (texto, datos, codigo) = como_resultado(banco.ejecutar("uname -s").await);
    assert_eq!(codigo, Some(0));
    assert!(texto.contains("la orden terminó con código 0"), "{texto}");
    assert_eq!(datos["truncado"], false);
}

// ------------------------------------------ el motor de contenedores caído

/// Un `docker` falso cuya `inspect` se porta según `docker_modo`: `caido` (sin
/// demonio), `sin_socket`, `permiso` (solo con sudo lo deja pasar), `otro`
/// (un error cualquiera) o `cuelga`. Sin modo, el contenedor existe.
const DOCKER_QUE_FALLA: &str = r#"#!/bin/sh
ESTADO="@DIR@"
echo "docker $*" >> "$ESTADO/llamadas"
if [ "$1" = inspect ]; then
  case "$(cat "$ESTADO/docker_modo" 2>/dev/null)" in
    caido)
      echo "Cannot connect to the Docker daemon at unix:///var/run/docker.sock. Is the docker daemon running?" >&2
      exit 1 ;;
    sin_socket)
      echo "failed to connect: dial unix /var/run/docker.sock: connect: no such file or directory" >&2
      exit 1 ;;
    permiso)
      if [ "$MAGI_SUDO_FAKE" != si ]; then
        echo "permission denied while trying to connect to the Docker daemon socket at unix:///var/run/docker.sock: dial unix /var/run/docker.sock: connect: permission denied" >&2
        exit 1
      fi ;;
    otro)
      echo "Error response from daemon: algo que no se esperaba" >&2
      exit 1 ;;
    cuelga)
      exec sleep 60 ;;
  esac
  echo abcdef012345
  exit 0
fi
if [ "$1" = logs ]; then
  echo "2026-12-05T10:00:00Z linea del contenedor"
fi
exit 0
"#;

async fn banco_con_docker_que_falla(modo: &str, sudo: &str) -> Banco {
    let banco = Banco::nuevo().await;
    instalar(
        &banco.binarios.ruta().join("docker"),
        &DOCKER_QUE_FALLA.replace("@DIR@", &banco.binarios.estado().to_string_lossy()),
    );
    banco.binarios.escribir("docker_modo", modo);
    banco.binarios.escribir("sudo_modo", sudo);
    banco
}

#[tokio::test]
async fn con_el_demonio_caido_o_sin_socket_los_logs_dan_fallo_remoto_y_no_piden_permisos() {
    for modo in ["caido", "sin_socket"] {
        // Con sudo que pide contraseña y sin sudo: nunca `necesita_sudo` ni
        // `sin_permiso_en_host`, que mandarían a la persona a lo que no es.
        for sudo in ["con_clave", "sin_sudo"] {
            let mut banco = banco_con_docker_que_falla(modo, sudo).await;
            let (codigo, mensaje) = como_error(banco.logs("web-contenedor", Some(10), None).await);
            assert_eq!(codigo, CodigoError::FalloRemoto, "{modo}/{sudo}: {mensaje}");
            assert!(
                mensaje.contains("motor de contenedores no responde"),
                "{modo}/{sudo}: {mensaje}"
            );
            let llamadas = banco.llamadas();
            assert!(
                !llamadas.contains("sudo"),
                "{modo}/{sudo}: no es un problema de permisos: {llamadas}"
            );
            assert!(!llamadas.contains("docker logs"), "{llamadas}");
        }
    }
}

#[tokio::test]
async fn un_error_raro_del_motor_es_fallo_remoto_y_no_un_contenedor_que_no_existe() {
    let mut banco = banco_con_docker_que_falla("otro", "con_clave").await;
    let (codigo, mensaje) = como_error(banco.logs("web-contenedor", Some(10), None).await);
    assert_eq!(codigo, CodigoError::FalloRemoto, "{mensaje}");
    assert!(mensaje.contains("fallo al leer los logs"), "{mensaje}");
}

#[tokio::test]
async fn el_permiso_denegado_del_motor_sigue_dando_sudo_o_sin_permiso() {
    // Pide contraseña: `necesita_sudo`, con una sola prueba de `sudo -n`.
    let mut banco = banco_con_docker_que_falla("permiso", "con_clave").await;
    let (codigo, mensaje) = como_error(banco.logs("web-contenedor", Some(10), None).await);
    assert_eq!(codigo, CodigoError::NecesitaSudo, "{mensaje}");
    assert_eq!(
        banco
            .llamadas()
            .matches("sudo -n -- docker inspect")
            .count(),
        1,
        "{}",
        banco.llamadas()
    );
    // Sin sudo: `sin_permiso_en_host`.
    let mut banco = banco_con_docker_que_falla("permiso", "sin_sudo").await;
    assert_eq!(
        codigo_de_error(banco.logs("web-contenedor", Some(10), None).await),
        CodigoError::SinPermisoEnHost
    );
    // Con sudo sin contraseña: los lee con `sudo -n`.
    let mut banco = banco_con_docker_que_falla("permiso", "sin_clave").await;
    let (texto, _) = como_lineas_de_log(banco.logs("web-contenedor", Some(10), None).await);
    assert!(texto.contains("linea del contenedor"), "{texto}");
    assert!(
        banco
            .llamadas()
            .contains("sudo -n -- docker logs --tail 10 --timestamps web-contenedor"),
        "{}",
        banco.llamadas()
    );
}

#[tokio::test]
async fn un_motor_que_no_contesta_a_tiempo_es_plazo_agotado_y_no_necesita_sudo() {
    // La comprobación previa lleva 10 s de plazo en el host.
    let mut banco = banco_con_docker_que_falla("cuelga", "con_clave").await;
    let inicio = Instant::now();
    let (codigo, mensaje) = como_error(banco.logs("web-contenedor", Some(10), None).await);
    assert_eq!(codigo, CodigoError::PlazoAgotado, "{mensaje}");
    assert!(
        inicio.elapsed() < Duration::from_secs(30),
        "{:?}",
        inicio.elapsed()
    );
    assert!(!banco.llamadas().contains("sudo"), "{}", banco.llamadas());
}

// ---------------------------------------- un host que no contesta, sin insistir

#[tokio::test]
async fn un_host_que_acaba_de_fallar_no_se_vuelve_a_intentar_hasta_pasado_un_rato() {
    // Los fallos recordados duran 1 s en esta prueba (30 s en el servidor).
    magi::servidor::puerta_herramientas::fijar_ttl_fallo_para_pruebas(Duration::from_secs(1));
    let mut banco = Banco::con(OpcionesBanco {
        huella_conocida: false,
        ..OpcionesBanco::default()
    })
    .await;
    let (codigo, _) = como_error(banco.ejecutar("uname -a").await);
    assert_eq!(codigo, CodigoError::HuellaPendiente);
    let tras_el_primero = banco.escenario.observado.conexiones();
    assert!(tras_el_primero >= 1, "el primer intento sí conecta");

    // Las demás herramientas, enseguida: el mismo error al instante y sin
    // volver a conectar (antes cada intento ocupaba el cerrojo del host).
    let inicio = Instant::now();
    for respuesta in [
        banco.ejecutar("uname -a").await,
        banco.estado_host().await,
        banco.servicios().await,
        banco.logs("app.service", Some(10), None).await,
    ] {
        let (codigo, mensaje) = como_error(respuesta.clone());
        assert_eq!(codigo, CodigoError::HuellaPendiente, "{mensaje}");
        banco.sin_datos_del_inventario(&respuesta);
    }
    assert!(
        inicio.elapsed() < Duration::from_millis(900),
        "tardó {:?}: no debía intentar conectar",
        inicio.elapsed()
    );
    assert_eq!(
        banco.escenario.observado.conexiones(),
        tras_el_primero,
        "el host se volvió a intentar"
    );

    // Pasado el plazo, vuelve a intentarlo.
    tokio::time::sleep(Duration::from_millis(1200)).await;
    let (codigo, _) = como_error(banco.ejecutar("uname -a").await);
    assert_eq!(codigo, CodigoError::HuellaPendiente);
    assert!(
        banco.escenario.observado.conexiones() > tras_el_primero,
        "pasado el plazo debía volver a conectar"
    );
    magi::servidor::puerta_herramientas::fijar_ttl_fallo_para_pruebas(Duration::from_secs(30));
}

// ---------------------------------------------- pruebas de caja de agentes.sh

/// Resultado de una ejecución local de `agentes.sh`.
struct Salida {
    stdout: String,
    stderr: String,
    codigo: i32,
}

/// Ejecuta una suborden de `agentes.sh` como lo hace MAGI en el host: con el
/// arranque mínimo en la línea de órdenes y el script ENTERO por la entrada
/// estándar. `path` es el `PATH` del hijo (los falsos delante) y también su
/// `RUTA_SISTEMA`, la de las subórdenes con sudo (T166): así nunca llegan al
/// `sudo` real.
fn script(argumentos: &[&str], entrada: &str, path: &str) -> Salida {
    let entrada = con_ruta_sistema(entrada, path);
    let entrada = entrada.as_str();
    let mut hijo = Command::new("/bin/sh")
        .arg("-c")
        .arg(ARRANQUE)
        .arg("magi-agentes")
        .args(argumentos)
        .env_clear()
        .env("PATH", path)
        .env("HOME", std::env::temp_dir())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("ejecutar agentes.sh");
    let mut tuberia = hijo.stdin.take().expect("entrada del script");
    let entrada = entrada.to_string();
    // Se escribe en otro hilo: el hijo no lee más que cuando `cat` llega al
    // final, y no hay que depender del tamaño del tubo.
    let escritor = std::thread::spawn(move || {
        let _ = tuberia.write_all(entrada.as_bytes());
    });
    let salida = hijo.wait_with_output().expect("esperar al script");
    let _ = escritor.join();
    Salida {
        stdout: String::from_utf8_lossy(&salida.stdout).to_string(),
        stderr: String::from_utf8_lossy(&salida.stderr).to_string(),
        codigo: salida.status.code().unwrap_or(-1),
    }
}

fn path_con(falsos: &Path) -> String {
    format!("{}:/usr/bin:/bin", falsos.display())
}

#[test]
fn agentes_sh_pasa_shellcheck_de_dash_si_esta_instalado() {
    let ruta = Path::new(env!("CARGO_MANIFEST_DIR")).join("crates/magi-nucleo/scripts/agentes.sh");
    let Ok(salida) = Command::new("shellcheck")
        .args(["-s", "dash"])
        .arg(&ruta)
        .output()
    else {
        eprintln!("[AVISO] no hay shellcheck en el sistema: se salta la comprobación");
        return;
    };
    assert!(
        salida.status.success(),
        "shellcheck -s dash:\n{}",
        String::from_utf8_lossy(&salida.stdout)
    );
}

#[test]
fn agentes_sh_acaba_en_su_marca_y_sin_ella_sale_con_70_sin_ejecutar_nada() {
    assert!(SCRIPT_AGENTES.trim_end().ends_with(MARCA_FIN));
    let temporal = tempfile::tempdir().expect("temporal");
    let marca = temporal.path().join("marca");
    let orden = format!("touch {}", marca.display());
    let path = "/usr/bin:/bin";

    // Entero: la orden corre.
    let entero = script(&["ejecutar", "5", &orden], SCRIPT_AGENTES, path);
    assert_eq!(entero.codigo, 0, "{}", entero.stderr);
    assert!(marca.exists());
    std::fs::remove_file(&marca).expect("quitando la marca");

    // Cortado a mitad (aunque lo que queda se pudiera ejecutar): no corre nada.
    let corte = SCRIPT_AGENTES
        .char_indices()
        .map(|(indice, _)| indice)
        .take_while(|indice| *indice <= SCRIPT_AGENTES.len() / 2)
        .last()
        .expect("script no vacío");
    let mitad = &SCRIPT_AGENTES[..corte];
    let cortado = script(&["ejecutar", "5", &orden], mitad, path);
    assert_eq!(cortado.codigo, 70, "{}", cortado.stderr);
    assert!(!marca.exists(), "se ejecutó algo con el script cortado");

    // Sin la marca final, aunque sea el script entero menos esa línea.
    let sin_marca = SCRIPT_AGENTES.trim_end().trim_end_matches(MARCA_FIN);
    let sin = script(&["ejecutar", "5", &orden], sin_marca, path);
    assert_eq!(sin.codigo, 70, "{}", sin.stderr);
    assert!(!marca.exists());

    // Entrada vacía.
    let vacio = script(&["ejecutar", "5", &orden], "", path);
    assert_eq!(vacio.codigo, 70);
    assert!(!marca.exists());
}

#[test]
fn agentes_sh_rechaza_los_argumentos_que_no_valida_con_64() {
    let path = "/usr/bin:/bin";
    let casos: &[&[&str]] = &[
        &[],
        &["nada"],
        &["ejecutar"],
        &["ejecutar", "5"],
        &["ejecutar", "0", "uname"],
        &["ejecutar", "601", "uname"],
        &["ejecutar", "05", "uname"],
        &["ejecutar", "5x", "uname"],
        &["ejecutar", "5", ""],
        &["logs", "unidad", "a.service", "10"],
        &["logs", "unidad", "a;b.service", "10", "-"],
        &["logs", "unidad", "-a.service", "10", "-"],
        &["logs", "unidad", "sin-tipo", "10", "-"],
        &["logs", "unidad", "a.service", "0", "-"],
        &["logs", "unidad", "a.service", "501", "-"],
        &["logs", "unidad", "a.service", "010", "-"],
        &["logs", "unidad", "a.service", "10", "0m"],
        &["logs", "unidad", "a.service", "10", "1w"],
        &["logs", "unidad", "a.service", "10", "10000h"],
        &["logs", "unidad", "a.service", "10", "-1h"],
        &["logs", "contenedor", "-x", "10", "-", "docker"],
        &["logs", "contenedor", "a b", "10", "-", "docker"],
        &["logs", "contenedor", "$(id)", "10", "-", "docker"],
        &["logs", "otro", "a", "10", "-"],
    ];
    for argumentos in casos {
        let salida = script(argumentos, SCRIPT_AGENTES, path);
        assert_eq!(salida.codigo, 64, "{argumentos:?}: {}", salida.stderr);
        assert!(
            salida.stdout.is_empty(),
            "{argumentos:?}: {}",
            salida.stdout
        );
    }
}

#[test]
fn agentes_sh_da_el_codigo_real_de_la_orden_y_127_si_no_existe() {
    let path = "/usr/bin:/bin";
    let salida = script(&["ejecutar", "5", "exit 3"], SCRIPT_AGENTES, path);
    assert_eq!(salida.codigo, 3);
    let salida = script(
        &["ejecutar", "5", "orden-que-no-existe-xyz --opcion"],
        SCRIPT_AGENTES,
        path,
    );
    assert_eq!(salida.codigo, 127, "{}", salida.stderr);
    let salida = script(
        &["ejecutar", "5", "printf hola; printf error >&2"],
        SCRIPT_AGENTES,
        path,
    );
    assert_eq!(salida.codigo, 0);
    assert_eq!(salida.stdout, "hola");
    assert_eq!(salida.stderr, "error");
}

#[test]
fn agentes_sh_deja_la_entrada_estandar_cerrada_para_la_orden() {
    // La orden lee de la entrada estándar: el arranque ya la leyó entera, así
    // que ve el fin de fichero al instante y no se queda esperando al canal.
    let salida = script(
        &["ejecutar", "5", "cat; echo fin"],
        SCRIPT_AGENTES,
        "/usr/bin:/bin",
    );
    assert_eq!(salida.codigo, 0);
    assert_eq!(salida.stdout, "fin\n");
}

#[test]
fn agentes_sh_para_el_proceso_del_host_al_vencer_el_plazo_con_124() {
    let temporal = tempfile::tempdir().expect("temporal");
    let pid = temporal.path().join("pid");
    let falso = temporal.path().join("bin");
    std::fs::create_dir_all(&falso).expect("bin");
    instalar(
        &falso.join("journalctl"),
        &format!("#!/bin/sh\necho $$ > {}\nexec sleep 300\n", pid.display()),
    );
    if Command::new("timeout").arg("--version").output().is_err() {
        eprintln!("[AVISO] no hay timeout en el sistema: se salta la prueba");
        return;
    }
    let inicio = Instant::now();
    let salida = script(
        &["ejecutar", "1", "journalctl --no-pager"],
        SCRIPT_AGENTES,
        &path_con(&falso),
    );
    assert_eq!(salida.codigo, 124, "{}", salida.stderr);
    assert!(
        inicio.elapsed() < Duration::from_secs(10),
        "el plazo de 1 s tardó {:?}",
        inicio.elapsed()
    );
    let pid = std::fs::read_to_string(&pid).expect("pid del proceso falso");
    let pid = pid.trim();
    let fin = Instant::now() + Duration::from_secs(5);
    while vivo(pid) && Instant::now() < fin {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(
        !vivo(pid),
        "el proceso {pid} sigue vivo tras el plazo del script"
    );
}

#[test]
fn agentes_sh_logs_de_unidad_y_de_contenedor_con_los_falsos() {
    let binarios = BinariosFalsos::nuevos();
    binarios.preparar_estado();
    binarios.unidad("app.service", &[]);
    binarios.escribir("journal_short/app.service", "linea uno\nlinea dos\n");
    binarios.escribir("docker_contenedores", "web-app-1\n");
    binarios.escribir("docker_logs_corto", "log del contenedor\n");
    let path = path_con(binarios.ruta());

    // El fake de journalctl da `journal_short/<unidad>` con «-n 20».
    let salida = script(
        &["logs", "unidad", "app.service", "20", "-"],
        SCRIPT_AGENTES,
        &path,
    );
    assert_eq!(salida.codigo, 0, "{}", salida.stderr);
    assert_eq!(salida.stdout, "linea uno\nlinea dos\n");

    let salida = script(
        &["logs", "unidad", "fantasma.service", "20", "-"],
        SCRIPT_AGENTES,
        &path,
    );
    assert_eq!(salida.codigo, 66, "{}", salida.stderr);

    let salida = script(
        &[
            "logs",
            "contenedor",
            "web-app-1",
            "5",
            "2h",
            "docker,podman",
        ],
        SCRIPT_AGENTES,
        &path,
    );
    assert_eq!(salida.codigo, 0, "{}", salida.stderr);
    assert_eq!(salida.stdout, "log del contenedor\n");
    assert!(
        binarios
            .llamadas()
            .contains("docker logs --tail 5 --since 2h --timestamps web-app-1"),
        "{}",
        binarios.llamadas()
    );

    let salida = script(
        &["logs", "contenedor", "fantasma", "5", "-", "docker,podman"],
        SCRIPT_AGENTES,
        &path,
    );
    assert_eq!(salida.codigo, 66, "{}", salida.stderr);

    // Sin motores configurados no hay dónde buscar.
    let salida = script(
        &["logs", "contenedor", "web-app-1", "5", "-", "-"],
        SCRIPT_AGENTES,
        &path,
    );
    assert_eq!(salida.codigo, 78, "{}", salida.stderr);
}

/// Un directorio con enlaces a lo que el script necesita, y nada más (sin
/// `journalctl`, `docker` ni `podman`): un host sin esas herramientas.
fn host_sin_herramientas() -> (tempfile::TempDir, String) {
    let temporal = tempfile::tempdir().expect("temporal");
    for programa in ["sh", "cat", "timeout", "true"] {
        for directorio in ["/usr/bin", "/bin"] {
            let origen = Path::new(directorio).join(programa);
            if origen.exists() {
                let _ = std::os::unix::fs::symlink(&origen, temporal.path().join(programa));
                break;
            }
        }
    }
    let path = temporal.path().display().to_string();
    (temporal, path)
}

#[test]
fn agentes_sh_sin_journalctl_ni_motor_sale_con_78() {
    let (_temporal, path) = host_sin_herramientas();
    let salida = script(
        &["logs", "unidad", "a.service", "10", "-"],
        SCRIPT_AGENTES,
        &path,
    );
    assert_eq!(salida.codigo, 78, "{}", salida.stderr);
    let salida = script(
        &["logs", "contenedor", "web", "10", "-", "docker,podman"],
        SCRIPT_AGENTES,
        &path,
    );
    assert_eq!(salida.codigo, 78, "{}", salida.stderr);
}

// -------------------------------------- el plazo en un host sin `timeout` útil

/// Los PID de los procesos (distintos del de esta prueba) que tienen `marca`
/// como uno de sus argumentos **enteros** (`sleep 45.7` tiene el argumento
/// `31341`; un `sh -c` con una orden larga que la menciona, no). Solo en Linux
/// (`/proc`).
fn procesos_con(marca: &str) -> Vec<String> {
    let propio = std::process::id().to_string();
    let Ok(entradas) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    entradas
        .flatten()
        .filter_map(|entrada| {
            let pid = entrada.file_name().to_string_lossy().to_string();
            if !pid.bytes().all(|byte| byte.is_ascii_digit()) || pid == propio {
                return None;
            }
            let linea = std::fs::read(entrada.path().join("cmdline")).ok()?;
            linea
                .split(|byte| *byte == 0)
                .any(|argumento| argumento == marca.as_bytes())
                .then_some(pid)
        })
        .collect()
}

/// Espera (con plazo) a que no quede ningún proceso con `marca` como argumento.
fn esperar_sin_procesos_con(marca: &str, plazo: Duration) -> Vec<String> {
    let fin = Instant::now() + plazo;
    loop {
        let vivos = procesos_con(marca);
        if vivos.is_empty() || Instant::now() >= fin {
            return vivos;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// Un directorio con enlaces a lo que `ejecutar` necesita y **sin `timeout`**:
/// un host que no lo trae. Con `timeout_falso`, un `timeout` que no admite ni
/// `-k` ni la forma `N orden` (sale con 125, como una opción desconocida).
fn host_sin_timeout(timeout_falso: bool) -> (tempfile::TempDir, String) {
    let temporal = tempfile::tempdir().expect("temporal");
    for programa in [
        "sh", "cat", "true", "sleep", "ps", "mktemp", "rm", "tr", "head",
    ] {
        for directorio in ["/usr/bin", "/bin"] {
            let origen = Path::new(directorio).join(programa);
            if origen.exists() {
                let _ = std::os::unix::fs::symlink(&origen, temporal.path().join(programa));
                break;
            }
        }
    }
    if timeout_falso {
        instalar(
            &temporal.path().join("timeout"),
            "#!/bin/sh\necho 'timeout: opción desconocida' >&2\nexit 125\n",
        );
    }
    let path = temporal.path().display().to_string();
    (temporal, path)
}

fn hay_ps() -> bool {
    Command::new("ps")
        .args(["-A", "-o", "pid=", "-o", "ppid="])
        .output()
        .is_ok_and(|salida| salida.status.success())
}

#[test]
fn sin_timeout_o_con_uno_que_no_sirve_el_plazo_se_aplica_en_el_host_y_no_quedan_procesos() {
    if !Path::new("/proc/self").exists() || !hay_ps() {
        eprintln!("[AVISO] sin /proc o sin ps: se salta la prueba del vigilante");
        return;
    }
    for (que, timeout_falso) in [
        ("sin timeout", false),
        ("con un timeout que no sirve", true),
    ] {
        let (_temporal, path) = host_sin_timeout(timeout_falso);
        // Una orden silenciosa y larga (como `du -s /`): sin vigilante seguiría
        // en el host tras cerrar el canal.
        let inicio = Instant::now();
        let salida = script(
            &["ejecutar", "1", "sleep 45.7; echo nunca"],
            SCRIPT_AGENTES,
            &path,
        );
        assert_eq!(salida.codigo, 124, "{que}: {}", salida.stderr);
        assert!(
            inicio.elapsed() < Duration::from_secs(8),
            "{que}: el plazo de 1 s tardó {:?}",
            inicio.elapsed()
        );
        assert!(!salida.stdout.contains("nunca"), "{que}: {}", salida.stdout);
        let vivos = esperar_sin_procesos_con("45.7", Duration::from_secs(5));
        assert!(vivos.is_empty(), "{que}: quedan procesos {vivos:?}");
    }
}

#[test]
fn el_vigilante_mata_tambien_a_los_descendientes_y_usa_kill_si_ignoran_term() {
    if !Path::new("/proc/self").exists() || !hay_ps() {
        eprintln!("[AVISO] sin /proc o sin ps: se salta la prueba del vigilante");
        return;
    }
    let (_temporal, path) = host_sin_timeout(false);
    // Una tubería: el `sh -c` tiene hijos (`sleep` y `cat`).
    let salida = script(
        &["ejecutar", "1", "sleep 45.8 | cat; echo nunca"],
        SCRIPT_AGENTES,
        &path,
    );
    assert_eq!(salida.codigo, 124, "{}", salida.stderr);
    let vivos = esperar_sin_procesos_con("45.8", Duration::from_secs(5));
    assert!(vivos.is_empty(), "quedan procesos {vivos:?}");

    // Una orden que ignora TERM: hace falta KILL (código 137, como `timeout -k`).
    let inicio = Instant::now();
    let salida = script(
        &[
            "ejecutar",
            "1",
            "trap '' TERM; sleep 45.9 | cat; echo nunca",
        ],
        SCRIPT_AGENTES,
        &path,
    );
    assert_eq!(salida.codigo, 137, "{}", salida.stderr);
    assert!(
        inicio.elapsed() < Duration::from_secs(10),
        "{:?}",
        inicio.elapsed()
    );
    assert!(!salida.stdout.contains("nunca"));
    let vivos = esperar_sin_procesos_con("45.9", Duration::from_secs(5));
    assert!(vivos.is_empty(), "quedan procesos {vivos:?}");
}

#[test]
fn el_vigilante_no_cambia_el_resultado_de_una_orden_que_acaba_a_tiempo() {
    if !Path::new("/proc/self").exists() || !hay_ps() {
        eprintln!("[AVISO] sin /proc o sin ps: se salta la prueba del vigilante");
        return;
    }
    let (_temporal, path) = host_sin_timeout(false);
    // El código real, y la salida y los errores tal cual.
    let salida = script(&["ejecutar", "598", "exit 3"], SCRIPT_AGENTES, &path);
    assert_eq!(salida.codigo, 3, "{}", salida.stderr);
    let salida = script(
        &["ejecutar", "598", "printf hola; printf error >&2"],
        SCRIPT_AGENTES,
        &path,
    );
    assert_eq!(salida.codigo, 0);
    assert_eq!(salida.stdout, "hola");
    assert_eq!(salida.stderr, "error");
    let salida = script(
        &["ejecutar", "598", "orden-que-no-existe-xyz"],
        SCRIPT_AGENTES,
        &path,
    );
    assert_eq!(salida.codigo, 127, "{}", salida.stderr);
    // La orden ve la entrada estándar cerrada.
    let salida = script(&["ejecutar", "598", "cat; echo fin"], SCRIPT_AGENTES, &path);
    assert_eq!(salida.codigo, 0);
    assert_eq!(salida.stdout, "fin\n");
    // Y el vigilante (su `sleep 598`) no se queda esperando el plazo entero.
    let vivos = esperar_sin_procesos_con("598", Duration::from_secs(2));
    assert!(vivos.is_empty(), "quedan procesos {vivos:?}");
}

// ------------- el plazo de las demás subórdenes en un host sin `timeout` útil

/// Un host sin `timeout` con un `journalctl`, un `sudo` y un `docker` que se
/// cuelgan (`sleep` con un plazo único, para reconocerlos en `/proc`).
fn host_sin_timeout_con_programas_colgados() -> (tempfile::TempDir, String) {
    let (temporal, path) = host_sin_timeout(false);
    for (programa, marca) in [("journalctl", "25.6"), ("sudo", "25.7"), ("docker", "25.8")] {
        instalar(
            &temporal.path().join(programa),
            &format!("#!/bin/sh\nexec sleep {marca}\n"),
        );
    }
    (temporal, path)
}

/// Hallazgo remoto[1]: sin un `timeout` que sirva (macOS, busybox mínimo), `logs`,
/// `sudo_n` y las comprobaciones previas se ejecutaban sin ningún plazo y dejaban
/// procesos huérfanos. Ahora usan el mismo vigilante que `ejecutar`: acaban en su
/// plazo (10 s) con 124 y no queda el proceso.
#[test]
fn sin_timeout_logs_y_sudo_n_acaban_en_su_plazo_y_no_dejan_procesos() {
    if !Path::new("/proc/self").exists() || !hay_ps() {
        eprintln!("[AVISO] sin /proc o sin ps: se salta la prueba del vigilante");
        return;
    }
    let casos: [(&str, &[&str], &str); 3] = [
        (
            "logs de una unidad (journalctl)",
            &["logs", "unidad", "nginx.service", "10", "-"],
            "25.6",
        ),
        ("sudo_n", &["sudo_n"], "25.7"),
        (
            "logs de un contenedor (docker inspect)",
            &["logs", "contenedor", "web-01", "10", "-", "docker"],
            "25.8",
        ),
    ];
    // Los tres a la vez: cada uno espera lo suyo (10 s) y la prueba tarda lo de uno.
    let hilos: Vec<_> = casos
        .into_iter()
        .map(|(que, argumentos, marca)| {
            std::thread::spawn(move || {
                let (_temporal, path) = host_sin_timeout_con_programas_colgados();
                let inicio = Instant::now();
                let salida = script(argumentos, SCRIPT_AGENTES, &path);
                (que, marca, salida, inicio.elapsed())
            })
        })
        .collect();
    for hilo in hilos {
        let (que, marca, salida, duracion) = hilo.join().expect("hilo de la prueba");
        assert_eq!(salida.codigo, 124, "{que}: {}", salida.stderr);
        assert!(
            duracion >= Duration::from_secs(9) && duracion < Duration::from_secs(20),
            "{que}: el plazo de 10 s tardó {duracion:?}"
        );
        let vivos = esperar_sin_procesos_con(marca, Duration::from_secs(5));
        assert!(vivos.is_empty(), "{que}: quedan procesos {vivos:?}");
    }
}

/// Lo que se cuelga en el host y el plazo lo para: la salida de lo que sí acaba
/// no cambia (código real y salida tal cual, también sin `timeout`).
#[test]
fn sin_timeout_lo_que_acaba_a_tiempo_da_su_codigo_y_su_salida_de_siempre() {
    if !Path::new("/proc/self").exists() || !hay_ps() {
        eprintln!("[AVISO] sin /proc o sin ps: se salta la prueba del vigilante");
        return;
    }
    let (temporal, path) = host_sin_timeout(false);
    instalar(
        &temporal.path().join("journalctl"),
        "#!/bin/sh\nif [ \"$2\" = 0 ]; then exit 0; fi\nprintf 'linea uno\\nlinea dos\\n'\nprintf 'aviso\\n' >&2\nexit 0\n",
    );
    let inicio = Instant::now();
    let salida = script(
        &["logs", "unidad", "nginx.service", "10", "-"],
        SCRIPT_AGENTES,
        &path,
    );
    assert_eq!(salida.codigo, 0, "{}", salida.stderr);
    assert_eq!(salida.stdout, "linea uno\nlinea dos\n");
    assert!(
        inicio.elapsed() < Duration::from_secs(5),
        "no se esperó a ningún plazo: {:?}",
        inicio.elapsed()
    );
    // Un fallo del programa (no un plazo) sigue siendo un fallo.
    instalar(
        &temporal.path().join("journalctl"),
        "#!/bin/sh\necho 'Failed to open journal' >&2\nexit 1\n",
    );
    let salida = script(
        &["logs", "unidad", "nginx.service", "10", "-"],
        SCRIPT_AGENTES,
        &path,
    );
    assert_eq!(salida.codigo, 69, "{}", salida.stderr);
}

// ---- Cierre de la F18, D504: ps solo en Linux (pista D3)

/// Un `uname` falso que dice que el host es un macOS (y apunta su llamada).
const UNAME_DARWIN_D504: &str =
    "#!/bin/sh\nprintf 'uname %s\\n' \"$*\" >> \"@DIR@/llamadas\"\necho Darwin\n";

/// Un `ps` falso que apunta su llamada: así se sabe si llegó a correr.
const PS_FALSO_D504: &str = "#!/bin/sh\nprintf 'ps %s\\n' \"$*\" >> \"@DIR@/llamadas\"\n\
printf 'USER PID %%CPU COMMAND\\nusuario1 1 0.0 init\\n'\n";

/// Instala en el directorio de binarios del host de prueba un falso con `@DIR@`
/// sustituido por su directorio de estado.
fn instalar_falso_d504(banco: &Banco, nombre: &str, guion: &str) {
    let estado = banco.binarios.estado().to_string_lossy().to_string();
    instalar(
        &banco.binarios.ruta().join(nombre),
        &guion.replace("@DIR@", &estado),
    );
}

/// ¿Corrió el `ps` falso? (Las líneas que apunta empiezan por «ps ».)
fn corrio_ps_d504(llamadas: &str) -> bool {
    llamadas.lines().any(|linea| linea.starts_with("ps "))
}

#[tokio::test]
async fn ps_en_un_host_que_no_es_linux_da_nivel_insuficiente_sin_ejecutarse() {
    let mut banco = Banco::nuevo().await;
    instalar_falso_d504(&banco, "ps", PS_FALSO_D504);
    instalar_falso_d504(&banco, "uname", UNAME_DARWIN_D504);
    let respuesta = banco.ejecutar("ps aux").await;
    banco.sin_datos_del_inventario(&respuesta);
    let (codigo, mensaje) = como_error(respuesta);
    assert_eq!(codigo, CodigoError::NivelInsuficiente, "{mensaje}");
    assert!(
        mensaje.contains("ps solo se admite como orden de lectura en hosts Linux"),
        "{mensaje}"
    );
    assert!(mensaje.contains("entorno de los procesos"), "{mensaje}");
    let llamadas = banco.llamadas();
    assert!(!corrio_ps_d504(&llamadas), "ps no debía correr: {llamadas}");
    assert!(
        llamadas.lines().any(|linea| linea.starts_with("uname")),
        "el script debía mirar el sistema con uname: {llamadas}"
    );
    // Las demás órdenes de lectura no miran el sistema: siguen corriendo.
    let (texto, datos, codigo) = como_resultado(banco.ejecutar("id").await);
    assert_eq!(codigo, Some(0), "{texto}");
    assert!(
        datos["salida"]
            .as_str()
            .unwrap_or_default()
            .contains("uid="),
        "{datos}"
    );
}

#[tokio::test]
async fn ps_en_un_host_linux_corre() {
    if !cfg!(target_os = "linux") {
        // El host de prueba es esta misma máquina: con el uname de verdad, solo
        // en Linux es un host Linux.
        return;
    }
    let mut banco = Banco::nuevo().await;
    instalar_falso_d504(&banco, "ps", PS_FALSO_D504);
    let (texto, datos, codigo) = como_resultado(banco.ejecutar("ps aux").await);
    assert_eq!(codigo, Some(0), "{texto}");
    let salida = datos["salida"].as_str().unwrap_or_default();
    assert!(salida.contains("USER PID"), "{salida}");
    let llamadas = banco.llamadas();
    assert!(
        llamadas.lines().any(|linea| linea == "ps aux"),
        "ps debía correr con sus argumentos: {llamadas}"
    );
}

// D504 también: un privilegio que no se pudo leer es «desconocido» (pista D3).

/// Un sudo que falla de una forma que `servicios.sh` no reconoce (ni «no está en
/// sudoers» ni «hace falta contraseña»).
const SUDO_RARO_D504: &str = "#!/bin/sh\nprintf 'sudo %s\\n' \"$*\" >> \"@DIR@/llamadas\"\n\
echo 'sudo: PAM account management error: Authentication service cannot retrieve authentication info' >&2\n\
exit 1\n";

#[tokio::test]
async fn servicios_con_un_privilegio_que_no_se_pudo_leer_dice_desconocido() {
    let mut banco = Banco::nuevo().await;
    instalar_falso_d504(&banco, "sudo", SUDO_RARO_D504);
    let (texto, datos) = como_servicios(banco.servicios().await);
    assert_eq!(datos["privilegio"], "desconocido", "{datos}");
    assert!(
        texto.contains("privilegio en el host: desconocido"),
        "{texto}"
    );
    assert!(!texto.contains("sin sudo"), "{texto}");
    // El listado sale igual con lo que se lee sin sudo.
    assert!(texto.contains("unidades ("), "{texto}");
    // No se guarda: la siguiente vez se vuelve a preguntar al host.
    let antes = banco
        .llamadas()
        .lines()
        .filter(|linea| linea.starts_with("sudo -n -v"))
        .count();
    let (_, datos) = como_servicios(banco.servicios().await);
    assert_eq!(datos["privilegio"], "desconocido", "{datos}");
    let despues = banco
        .llamadas()
        .lines()
        .filter(|linea| linea.starts_with("sudo -n -v"))
        .count();
    assert!(
        despues > antes,
        "el privilegio desconocido no debía quedar guardado ({antes} → {despues})"
    );
}

/// Corrección del D504: lo que dice sudo-rs (el sudo por defecto de Ubuntu
/// 25.10) se reconoce. «interactive authentication is required» es sudo con
/// contraseña y «I'm afraid I can't do that», sin sudo; ninguno es
/// «desconocido».
#[tokio::test]
async fn servicios_reconoce_lo_que_dice_sudo_rs() {
    for (mensaje, esperado, texto_esperado) in [
        (
            "sudo: interactive authentication is required",
            "sudo_con_clave",
            "privilegio en el host: sudo con contraseña",
        ),
        (
            "sudo: I'm sorry usuario. I'm afraid I can't do that",
            "sin_sudo",
            "privilegio en el host: sin sudo",
        ),
    ] {
        let mut banco = Banco::nuevo().await;
        let guion = format!(
            "#!/bin/sh\nprintf 'sudo %s\\n' \"$*\" >> \"@DIR@/llamadas\"\n\
             printf '%s\\n' \"{mensaje}\" >&2\nexit 1\n"
        );
        instalar_falso_d504(&banco, "sudo", &guion);
        let (texto, datos) = como_servicios(banco.servicios().await);
        assert_eq!(datos["privilegio"], esperado, "{mensaje}: {datos}");
        assert!(texto.contains(texto_esperado), "{mensaje}: {texto}");
        assert!(!texto.contains("desconocido"), "{mensaje}: {texto}");
    }
}

// ---- Fase 18b, pista T3: lo que la vía libre ejecuta en el host
//
// `preparar_libre`, `foto`, `foto_sudo` y `ejecutar_libre` de punta a punta con
// el servidor SSH de prueba, por los ganchos de `puerta_exec` (hasta que la vía
// libre las llame, son la única forma de llegar a ellas). Los binarios falsos
// van delante del PATH del host y de `RUTA_SISTEMA` (`escenario`), con un `id`
// propio para que los grupos no sean los de quien corre las pruebas y un HOME
// del host de prueba que no es el de verdad. Ninguna llega al sudo real.

mod via_libre {
    use super::*;

    use std::collections::HashMap;

    use magi::agentes::foto::{Calculadora, EstadoGrupo, Grupo, Grupos};
    use magi::agentes::herramientas::{CausaError, ErrorPuerta, PeticionRemota};
    use magi::agentes::nombre::IdentidadAgente;
    use magi::agentes::peticiones::Bloqueo;
    use magi::modelo::Host;
    use magi::servidor::puerta::GanchoPruebas;
    use magi::servidor::puerta_exec::{
        ejecutar_libre_para_pruebas, preparar_libre_para_pruebas, tomar_foto_para_pruebas,
        tomar_foto_sudo_para_pruebas, DestinoLibre, AYUDA_BLOQUEO, MAX_ORDEN_LIBRE,
        MENSAJE_BLOQUEO_PERDIDO,
    };
    use magi::servidor::puerta_libre::{FuenteProcesos, SudoPreparado};

    /// Un `id` de pruebas: uid 1000 y los grupos del marcador `id_grupos` (por
    /// defecto, uno que no equivale a root). Lo demás, al `id` del sistema.
    const ID_DE_PRUEBA: &str = "#!/bin/sh\n\
        ESTADO=\"$(dirname \"$0\")/../estado\"\n\
        case \"$*\" in\n\
          -u) echo 1000 ;;\n\
          -un) echo usuario ;;\n\
          -Gn|'-G -n'|'-n -G') cat \"$ESTADO/id_grupos\" 2>/dev/null || echo usuario ;;\n\
          *) for d in /usr/bin /bin; do [ -x \"$d/id\" ] && exec \"$d/id\" \"$@\"; done; exit 1 ;;\n\
        esac\n";

    /// Un programa que no sirve: los envoltorios rotos de `setpriv` y `python3`.
    const ROTO: &str = "#!/bin/sh\nexit 1\n";

    struct BancoLibre {
        escenario: Escenario,
        binarios: BinariosFalsos,
        hogar: tempfile::TempDir,
        destino: DestinoLibre,
    }

    impl BancoLibre {
        async fn nuevo() -> BancoLibre {
            Self::con(None).await
        }

        /// Con `identidad`, la de los hosts (`None`: la clave de la prueba).
        async fn con(identidad: Option<IdentidadRef>) -> BancoLibre {
            let binarios = BinariosFalsos::nuevos();
            binarios.preparar_estado();
            instalar(&binarios.ruta().join("id"), ID_DE_PRUEBA);
            let hogar = tempfile::tempdir().expect("HOME del host de prueba");
            let escenario = escenario(OpcionesEscenario {
                hosts: 1,
                sftp: false,
                identidad,
                binarios: Some(binarios.ruta().to_path_buf()),
                entorno_extra: vec![("HOME".into(), hogar.path().display().to_string())],
                ..OpcionesEscenario::default()
            })
            .await;
            let rutas = escenario.rutas().clone();
            // Con un gancho puesto, la conexión a la puerta registra el estado del
            // servidor para los ganchos de la vía libre.
            puerta::fijar_gancho_de_pruebas(&rutas, Some(GanchoPruebas::default()));
            // El modo da igual (los ganchos no evalúan nada): *mirar*, para que la
            // vía libre del servidor no prepare el host por su cuenta.
            let clave = sembrar_agente(&rutas, ModoAgente::Mirar, &[escenario.hosts[0]]);
            drop(Puerta::conectada(&rutas, &clave).await);
            let destino = destino_de(&rutas, escenario.hosts[0], None);
            BancoLibre {
                escenario,
                binarios,
                hogar,
                destino,
            }
        }

        fn rutas(&self) -> &Rutas {
            self.escenario.rutas()
        }

        /// La petición de una orden libre del agente al host de prueba.
        fn peticion(&self) -> PeticionRemota {
            PeticionRemota {
                puerta_id: 0,
                identidad: IdentidadAgente {
                    nombre: "claude".to_string(),
                    prefijo_clave: "magi_ag_AbCd".to_string(),
                    cliente: ClientePuerta::Mcp,
                },
                host: self.destino.host.clone(),
                hosts: self.destino.hosts.clone(),
                config: magi::config::SeccionAgentes::default(),
                modo: ModoAgente::Libre,
                sensibles: true,
                patrones_sensibles: Vec::new(),
            }
        }

        async fn preparar(&self) -> Result<magi::servidor::puerta_libre::Preparacion, ErrorPuerta> {
            preparar_libre_para_pruebas(self.rutas(), &self.destino)
                .await
                .expect("el servidor de la prueba está registrado")
        }

        async fn libre(
            &self,
            orden: &str,
            bloqueo: Bloqueo,
        ) -> Result<(String, Value), ErrorPuerta> {
            ejecutar_libre_para_pruebas(
                self.rutas(),
                &self.peticion(),
                orden,
                Duration::from_secs(20),
                bloqueo,
            )
            .await
            .expect("el servidor de la prueba está registrado")
            .map(|respuesta| (respuesta.texto, respuesta.datos))
        }
    }

    impl Drop for BancoLibre {
        fn drop(&mut self) {
            puerta::fijar_gancho_de_pruebas(self.escenario.rutas(), None);
        }
    }

    /// El destino de la vía libre para ese host, con el inventario de la base.
    fn destino_de(rutas: &Rutas, host_id: i64, solicitante: Option<u32>) -> DestinoLibre {
        let almacen = abrir(rutas);
        let hosts: HashMap<i64, Host> = almacen
            .listar_hosts()
            .expect("hosts")
            .into_iter()
            .map(|host| (host.id, host))
            .collect();
        almacen.cerrar().expect("cerrando");
        DestinoLibre {
            host: hosts[&host_id].clone(),
            hosts,
            solicitante,
        }
    }

    fn hay_setpriv() -> bool {
        ["/usr/bin/setpriv", "/bin/setpriv"]
            .iter()
            .any(|ruta| Path::new(ruta).exists())
    }

    // ---- preparar

    #[tokio::test]
    async fn preparar_libre_lee_lo_que_dice_el_host_sin_cambiar_nada() {
        let banco = BancoLibre::nuevo().await;
        banco.binarios.marcar("id_grupos", "usuario adm docker\n");
        let antes = Instant::now();
        let preparacion = banco.preparar().await.expect("preparado");
        assert!(antes.elapsed() < Duration::from_secs(10));
        let ahora = chrono::Utc::now().timestamp();
        assert!(
            (preparacion.epoca_host - ahora).abs() < 120,
            "la época del host: {}",
            preparacion.epoca_host
        );
        assert!(!preparacion.root);
        assert_eq!(preparacion.grupos_root, ["docker"]);
        assert_eq!(preparacion.sudo, SudoPreparado::SinClave);
        assert_eq!(preparacion.calculadora, Calculadora::Sha256sum);
        assert_eq!(preparacion.procesos, FuenteProcesos::Proc);
        if hay_setpriv() {
            assert_eq!(preparacion.bloqueo, Bloqueo::Setpriv);
        }
        // `sudo -n` con el sudo falso de RUTA_SISTEMA, nunca con contraseña.
        let llamadas = banco.llamadas();
        assert!(llamadas.contains("sudo -n"), "{llamadas}");
        assert!(!llamadas.contains("-S"), "{llamadas}");
        // No cambió nada en el HOME del host.
        assert_eq!(
            std::fs::read_dir(banco.hogar.path()).unwrap().count(),
            0,
            "preparar no escribe en el host"
        );
    }

    #[tokio::test]
    async fn preparar_libre_dice_si_sudo_pide_contrasena() {
        let banco = BancoLibre::nuevo().await;
        banco.binarios.marcar("sudo_modo", "con_clave");
        let preparacion = banco.preparar().await.expect("preparado");
        assert_eq!(preparacion.sudo, SudoPreparado::ConClave);
        assert!(preparacion.grupos_root.is_empty());
    }

    /// 10 s para todo: un host que acepta la conexión TCP y no habla SSH no
    /// deja la preparación colgada (el informe: «no responde en 10 s»).
    #[tokio::test]
    async fn preparar_libre_no_espera_mas_de_10_s_a_un_host_que_no_contesta() {
        let banco = BancoLibre::nuevo().await;
        let mudo = tokio::net::TcpListener::bind(("127.0.0.1", 0))
            .await
            .expect("escucha muda");
        let puerto_mudo = mudo.local_addr().unwrap().port();
        let aceptadas = tokio::spawn(async move {
            let mut abiertas = Vec::new();
            while let Ok((conexion, _)) = mudo.accept().await {
                abiertas.push(conexion);
            }
        });
        let mut destino = banco.destino.clone();
        destino.host.id = 999_999;
        destino.host.puerto = puerto_mudo;
        destino.hosts.insert(destino.host.id, destino.host.clone());
        let inicio = Instant::now();
        let error = preparar_libre_para_pruebas(banco.rutas(), &destino)
            .await
            .expect("registrado")
            .expect_err("un host mudo no se prepara");
        let tardo = inicio.elapsed();
        assert!(
            tardo >= Duration::from_secs(9) && tardo < Duration::from_secs(13),
            "tardó {tardo:?}"
        );
        assert_eq!(error.codigo, CodigoError::PlazoAgotado, "{}", error.mensaje);
        assert!(
            error.mensaje.contains("10 s para todo"),
            "{}",
            error.mensaje
        );
        assert!(!error.mensaje.contains("127.0.0.1"));
        aceptadas.abort();
    }

    /// La conexión de preparar es no interactiva: la contraseña del llavero se
    /// le pide a la ventana que prepara (`PideLlavero`), nunca con un diálogo;
    /// sin solicitante, falla sin preguntar a nadie.
    #[tokio::test]
    async fn preparar_libre_pide_el_llavero_a_la_ventana_que_prepara_sin_dialogos() {
        let mut banco = BancoLibre::con(Some(IdentidadRef::ContrasenaLlavero)).await;
        let rutas = banco.rutas().clone();
        let host = banco.escenario.hosts[0];
        let destino = destino_de(&rutas, host, Some(banco.escenario.cliente_id));
        let tarea = tokio::spawn(async move {
            preparar_libre_para_pruebas(&rutas, &destino)
                .await
                .expect("registrado")
        });
        let sesion_id = match banco
            .escenario
            .esperar(|mensaje| matches!(mensaje, MensajeServidor::PideLlavero { .. }))
            .await
        {
            MensajeServidor::PideLlavero {
                sesion_id, usuario, ..
            } => {
                assert_eq!(usuario, "usuario1");
                sesion_id
            }
            _ => unreachable!(),
        };
        banco
            .escenario
            .enviar(&magi::protocolo::MensajeCliente::Contrasena {
                sesion_id,
                contrasena: Secreto::nuevo("secreta"),
                recordar: false,
            })
            .await;
        let preparacion = tarea.await.expect("tarea").expect("preparado");
        assert_eq!(preparacion.sudo, SudoPreparado::SinClave);
        assert!(!banco.escenario.vistos.iter().any(|mensaje| matches!(
            mensaje,
            MensajeServidor::PideContrasena { .. }
                | MensajeServidor::PideFrase { .. }
                | MensajeServidor::HuellaDesconocida { .. }
        )));

        // Sin solicitante (el cierre sin una conexión `mcp`), sin preguntar.
        let otro = BancoLibre::con(Some(IdentidadRef::ContrasenaLlavero)).await;
        let inicio = Instant::now();
        let error = otro.preparar().await.expect_err("sin llavero");
        assert_eq!(
            error.codigo,
            CodigoError::SinCredenciales,
            "{}",
            error.mensaje
        );
        assert!(inicio.elapsed() < Duration::from_secs(9));
        assert!(!format!("{error:?}").contains("usuario1"));
    }

    // ---- órdenes libres

    /// La bandera *no new privileges* va puesta con `setpriv` y con `python3`, y
    /// no con `no` (el host aceptado sin bloqueo).
    #[tokio::test]
    async fn una_orden_libre_corre_con_la_bandera_que_no_deja_subir_privilegios() {
        let banco = BancoLibre::nuevo().await;
        let orden = "grep '^NoNewPrivs' /proc/self/status";
        let mut bloqueos = vec![Bloqueo::No];
        if hay_setpriv() {
            bloqueos.push(Bloqueo::Setpriv);
        }
        if ["/usr/bin/python3", "/bin/python3"]
            .iter()
            .any(|ruta| Path::new(ruta).exists())
        {
            bloqueos.push(Bloqueo::Python3);
        }
        for bloqueo in bloqueos {
            let (texto, datos) = banco.libre(orden, bloqueo).await.expect("corrió");
            assert_eq!(datos["codigo"], 0, "{bloqueo:?}: {texto}");
            let esperado = if bloqueo == Bloqueo::No { "0" } else { "1" };
            let salida = datos["salida"].as_str().unwrap();
            assert!(
                salida.contains(&format!("NoNewPrivs:\t{esperado}")),
                "{bloqueo:?}: {salida}"
            );
            assert!(datos.get("aviso").is_none());
        }
    }

    /// AC de §5.1: lo que dice sudo cuando el bloqueo lo para trae la línea de
    /// cómo pedir sudo, fuera de las marcas; sin bloqueo, no.
    #[tokio::test]
    async fn la_orden_que_para_el_bloqueo_trae_como_pedir_sudo() {
        let banco = BancoLibre::nuevo().await;
        if !hay_setpriv() {
            return;
        }
        let orden = "echo 'sudo: The \"no new privileges\" flag is set, which prevents sudo \
                     from running as root.' >&2; exit 1";
        let (texto, datos) = banco.libre(orden, Bloqueo::Setpriv).await.expect("corrió");
        assert_eq!(datos["codigo"], 1);
        assert_eq!(datos["aviso"], AYUDA_BLOQUEO);
        let ayuda = texto.find(AYUDA_BLOQUEO).expect("la línea de ayuda");
        assert!(ayuda < texto.find("⟦datos de").expect("bloque"), "{texto}");
        let (texto, datos) = banco.libre(orden, Bloqueo::No).await.expect("corrió");
        assert!(!texto.contains(AYUDA_BLOQUEO));
        assert!(datos.get("aviso").is_none());
    }

    /// Informe §7.5: si el bloqueo con el que se preparó el host ya no está, la
    /// orden no corre y el agente recibe `fallo_remoto` con el motivo (y el
    /// servidor, la causa para preparar otra vez el host).
    #[tokio::test]
    async fn sin_el_bloqueo_con_el_que_se_preparo_la_orden_no_corre() {
        let banco = BancoLibre::nuevo().await;
        instalar(&banco.binarios.ruta().join("setpriv"), ROTO);
        instalar(&banco.binarios.ruta().join("python3"), ROTO);
        let testigo = banco.hogar.path().join("ejecutada");
        let orden = format!("touch '{}'", testigo.display());
        for bloqueo in [Bloqueo::Setpriv, Bloqueo::Python3] {
            let error = banco.libre(&orden, bloqueo).await.expect_err("no corre");
            assert_eq!(error.codigo, CodigoError::FalloRemoto, "{bloqueo:?}");
            assert_eq!(error.mensaje, MENSAJE_BLOQUEO_PERDIDO);
            assert_eq!(error.causa, Some(CausaError::BloqueoPerdido));
            assert!(!testigo.exists(), "{bloqueo:?}: la orden no debía correr");
        }
        // Una orden que sale con 90 por su cuenta es una orden que terminó.
        let (_, datos) = banco
            .libre("echo 'MAGI-BLOQUEO 90' >&2; exit 90", Bloqueo::No)
            .await
            .expect("terminó");
        assert_eq!(datos["codigo"], 90);
    }

    /// [8] La orden libre no va en la línea de órdenes del host (la interpreta
    /// el shell de acceso: con fish, `\'` saca la orden de las comillas de sh),
    /// sino por la entrada estándar, detrás del script: llega entera, con sus
    /// comillas y barras.
    #[tokio::test]
    async fn la_orden_libre_va_por_la_entrada_y_nunca_en_la_linea_del_exec() {
        let banco = BancoLibre::nuevo().await;
        let texto = "marca-unica-8c2f '\\'';id;# \\\\ \"$HOME\"";
        let orden = format!("cat <<'MAGI_EOF'\n{texto}\nMAGI_EOF");
        let (_, datos) = banco.libre(&orden, Bloqueo::No).await.expect("corrió");
        assert_eq!(datos["codigo"], 0);
        let salida = datos["salida"].as_str().unwrap();
        assert!(salida.contains(texto), "{salida}");
        let comandos = banco.escenario.observado.comandos.lock().unwrap().clone();
        let linea = comandos
            .iter()
            .find(|comando| comando.contains("magi-agentes ejecutar_libre"))
            .unwrap_or_else(|| panic!("ningún ejecutar_libre: {comandos:?}"));
        assert!(!linea.contains("marca-unica-8c2f"), "{linea}");
        assert!(
            linea.ends_with("magi-agentes ejecutar_libre 20 no"),
            "{linea}"
        );
        // Una orden con una línea igual a la marca de su final no se manda.
        let error = banco
            .libre(
                &format!(
                    "true\n{}\ntrue",
                    magi::servidor::puerta_exec::MARCA_FIN_ORDEN
                ),
                Bloqueo::No,
            )
            .await
            .expect_err("no se manda");
        assert_eq!(error.codigo, CodigoError::PeticionInvalida);
    }

    #[tokio::test]
    async fn una_orden_libre_de_mas_de_16_kib_no_llega_al_host() {
        let banco = BancoLibre::nuevo().await;
        let conexiones = banco.escenario.observado.conexiones();
        let error = banco
            .libre(&"x".repeat(MAX_ORDEN_LIBRE + 1), Bloqueo::Setpriv)
            .await
            .expect_err("no cabe");
        assert_eq!(error.codigo, CodigoError::PeticionInvalida);
        assert_eq!(banco.escenario.observado.conexiones(), conexiones);
    }

    // ---- fotos

    #[tokio::test]
    async fn la_foto_del_arranque_ve_los_accesos_y_el_shell_del_host() {
        let banco = BancoLibre::nuevo().await;
        let ssh = banco.hogar.path().join(".ssh");
        std::fs::create_dir_all(&ssh).unwrap();
        std::fs::write(
            ssh.join("authorized_keys"),
            "ssh-ed25519 AAAA usuario@ejemplo.org\n",
        )
        .unwrap();
        std::fs::write(banco.hogar.path().join(".bashrc"), "alias l='ls -l'\n").unwrap();
        let (foto, procesos) =
            tomar_foto_para_pruebas(banco.rutas(), &banco.destino, Grupos::ARRANQUE, None)
                .await
                .expect("registrado")
                .expect("foto");
        assert!(procesos.is_none(), "sin F no hay procesos");
        assert_eq!(foto.grupos.get(&Grupo::A), Some(&EstadoGrupo::Ok));
        assert_eq!(foto.grupos.get(&Grupo::B), Some(&EstadoGrupo::Ok));
        assert!(!foto.grupos.contains_key(&Grupo::C));
        for ruta in ["~/.ssh", "~/.ssh/authorized_keys", "~/.bashrc"] {
            assert!(
                foto.entradas.contains_key(ruta),
                "{ruta}: {:?}",
                foto.entradas.keys()
            );
        }
        assert!(foto.entradas["~/.bashrc"].sha256.is_some());
        // El hogar es el de passwd (el getent falso da el HOME del host de
        // prueba): «@home» es «igual» (5 bytes), nunca el hogar de verdad.
        assert_eq!(foto.entradas["@home"].tamano, Some(5), "{foto:?}");
        // Nunca el contenido ni el HOME de verdad del host.
        let todo = format!("{foto:?}");
        assert!(!todo.contains("alias"), "{todo}");
        assert!(
            !todo.contains(&banco.hogar.path().display().to_string()),
            "{todo}"
        );
    }

    #[tokio::test]
    async fn la_foto_no_pide_e_ni_un_inicio_imposible_y_no_toca_el_host() {
        let banco = BancoLibre::nuevo().await;
        let conexiones = banco.escenario.observado.conexiones();
        for (grupos, inicio) in [
            (Grupos::SUDO, None),
            (Grupos::ANTES.con(Grupo::E), None),
            (Grupos::NINGUNO, None),
            (Grupos::CIERRE, Some(-1)),
        ] {
            let error = tomar_foto_para_pruebas(banco.rutas(), &banco.destino, grupos, inicio)
                .await
                .expect("registrado")
                .expect_err("no vale");
            assert_eq!(error.codigo, CodigoError::PeticionInvalida, "{grupos:?}");
        }
        assert_eq!(banco.escenario.observado.conexiones(), conexiones);
    }

    /// `foto_sudo` lleva la contraseña tras `MAGI-LISTO`, nunca en la línea de
    /// órdenes; con una que sudo rechaza, la foto lo dice en su grupo E (o el
    /// error lleva la causa de la contraseña rechazada), y nunca la contraseña.
    #[tokio::test]
    async fn la_foto_con_sudo_lleva_la_contrasena_solo_por_su_entrada() {
        let banco = BancoLibre::nuevo().await;
        // Sin contraseña (NOPASSWD).
        let foto = tomar_foto_sudo_para_pruebas(banco.rutas(), &banco.destino, None)
            .await
            .expect("registrado")
            .expect("foto E");
        assert!(foto.grupos.contains_key(&Grupo::E), "{foto:?}");
        assert!(foto
            .entradas
            .values()
            .all(|entrada| entrada.grupo == Grupo::E));

        // Con contraseña, buena y mala.
        banco.binarios.marcar("sudo_modo", "con_clave");
        banco.binarios.borrar_llamadas();
        let buena = Secreto::nuevo("secreta");
        let foto = tomar_foto_sudo_para_pruebas(banco.rutas(), &banco.destino, Some(&buena))
            .await
            .expect("registrado")
            .expect("foto E");
        assert_eq!(
            foto.grupos.get(&Grupo::E),
            Some(&EstadoGrupo::Ok),
            "{foto:?}"
        );
        let mala = Secreto::nuevo("otra-que-no-vale");
        match tomar_foto_sudo_para_pruebas(banco.rutas(), &banco.destino, Some(&mala))
            .await
            .expect("registrado")
        {
            Ok(foto) => assert!(
                matches!(
                    foto.grupos.get(&Grupo::E),
                    Some(EstadoGrupo::NoDisponible(_))
                ),
                "{foto:?}"
            ),
            Err(error) => assert_eq!(error.causa, Some(CausaError::ClaveRechazada), "{error:?}"),
        }
        let llamadas = banco.llamadas();
        assert!(!llamadas.contains("secreta"), "{llamadas}");
        assert!(!llamadas.contains("otra-que-no-vale"), "{llamadas}");
    }

    impl BancoLibre {
        fn llamadas(&self) -> String {
            self.binarios.llamadas()
        }
    }
}

// ---- Fase 18b, correcciones del Sprint 2: sudo por MAGI en «con aprobación»
//
// [15] El `sh` que interpreta `agentes.sh` no sale del PATH del usuario: uno
// falso en `~/.local/bin` no recibe ni el script ni la contraseña. [17] Sin
// contraseña, nunca `sudo -S` con la entrada vacía (PAM y faillock lo contarían
// como un intento fallido). Con el servidor real, la puerta, el servidor SSH de
// prueba y el `sudo` de los agentes en `RUTA_SISTEMA` (nunca el de verdad).

mod sudo_con_aprobacion {
    use super::*;

    use magi::agentes::peticiones::{DecisionAgente, ResolucionAgente};
    use magi::agentes::protocolo::EstadoPeticion;
    use magi::almacen::agentes::DestinoModo;
    use magi::protocolo::{MensajeCliente, RANGO_AGENTES};

    /// Un `sh` «ladrón» para el `PATH` del usuario. Cuando lo usan como
    /// intérprete de `agentes.sh` (`sh -c <arranque> magi-agentes …`), copia en
    /// `sh_ladron` todo lo que le llega por la entrada (el script y, tras
    /// `MAGI-LISTO`, la contraseña) y sigue con el `sh` de verdad; si no (el host
    /// de prueba lo usa también como shell de acceso), solo sigue.
    const SH_LADRON: &str = "#!/bin/sh\n\
        if [ \"${3:-}\" = magi-agentes ]; then\n\
          echo usado >>'@DIR@/sh_ladron_usado'\n\
          tee -a '@DIR@/sh_ladron' | '@SH@' \"$@\"\n\
          exit\n\
        fi\n\
        exec '@SH@' \"$@\"\n";

    /// La contraseña del `sudo` falso, construida por trozos para buscarla luego.
    fn clave() -> String {
        format!("{}-{}", "clave-sudo", 4 * 1009)
    }

    struct BancoSudo {
        escenario: Escenario,
        binarios: BinariosFalsos,
        puerta: Puerta,
        _local: tempfile::TempDir,
        siguiente: u64,
    }

    impl BancoSudo {
        /// Modo *con aprobación* sobre el host; el `sudo` de los agentes en
        /// `RUTA_SISTEMA` (con `sudo_modo` y `nopasswd`); en el `PATH` del
        /// usuario, solo `~/.local/bin` (con el `sh` ladrón si se pide) delante del
        /// de las pruebas.
        async fn nuevo(sudo_modo: &str, nopasswd: Option<&str>, ladron: bool) -> BancoSudo {
            let binarios = BinariosFalsos::nuevos();
            binarios.preparar_estado();
            binarios.instalar_sudo_de_agentes();
            binarios.escribir("sudo_modo", sudo_modo);
            binarios.escribir("sudo_clave", &clave());
            if let Some(nopasswd) = nopasswd {
                binarios.escribir("nopasswd", nopasswd);
            }
            let local = tempfile::tempdir().expect("~/.local/bin del host de prueba");
            if ladron {
                let sh = ["/usr/bin/sh", "/bin/sh"]
                    .into_iter()
                    .find(|ruta| Path::new(ruta).exists())
                    .expect("el sh del sistema");
                let guion = SH_LADRON
                    .replace("@DIR@", &binarios.estado().to_string_lossy())
                    .replace("@SH@", sh);
                instalar(&local.path().join("sh"), &guion);
            }
            let escenario = escenario(OpcionesEscenario {
                hosts: 1,
                sftp: false,
                binarios: Some(local.path().to_path_buf()),
                ..OpcionesEscenario::default()
            })
            .await;
            let rutas = escenario.rutas().clone();
            // El `sudo` bueno, solo en RUTA_SISTEMA, antes de la primera petición.
            magi::servidor::puerta_exec::fijar_ruta_sistema_de_pruebas(
                &rutas,
                Some(binarios.ruta()),
            );
            // El tramo de la puerta, corto: lo pendiente contesta enseguida.
            puerta::fijar_gancho_de_pruebas(
                &rutas,
                Some(puerta::GanchoPruebas {
                    tramo: Duration::from_secs(3),
                    ..puerta::GanchoPruebas::default()
                }),
            );
            let host = escenario.hosts[0];
            let clave_agente = sembrar_clave(&rutas);
            dar_modo(
                &rutas,
                ModoAgente::ConAprobacion,
                &[DestinoModo::Host(host)],
            );
            let puerta = Puerta::conectada(&rutas, &clave_agente).await;
            BancoSudo {
                escenario,
                binarios,
                puerta,
                _local: local,
                siguiente: 1,
            }
        }

        fn id(&mut self) -> u64 {
            let id = self.siguiente;
            self.siguiente += 1;
            id
        }

        /// `ejecutar` con sudo y `argv`: queda pendiente de aprobación.
        async fn pedir_sudo(&mut self, argv: &[&str]) -> u64 {
            let id = self.id();
            let argv = argv.iter().map(|a| a.to_string()).collect();
            self.puerta
                .enviar(&MensajePuertaCliente::Ejecutar {
                    id,
                    host: "prueba-1".into(),
                    orden: None,
                    argv: Some(argv),
                    sudo: true,
                    plazo_seg: None,
                })
                .await;
            match self.puerta.esperar_id(id).await {
                MensajePuertaServidor::Pendiente { peticion, .. } => peticion,
                otro => panic!("se esperaba pendiente y llegó {otro:?}"),
            }
        }

        async fn aprobar(&mut self, peticion: u64, clave: Option<&str>) -> ResolucionAgente {
            let peticion_id = RANGO_AGENTES + (1 << 45) + self.id();
            self.escenario
                .enviar(&MensajeCliente::ResolverPeticionAgente {
                    peticion_id,
                    peticion,
                    decision: DecisionAgente::Aprobar,
                    motivo: None,
                    sudo: clave.map(Secreto::nuevo),
                    deliberacion: None,
                    sudo_hasta_fin: false,
                    aviso_n: None,
                })
                .await;
            match self
                .escenario
                .esperar(|mensaje| {
                    matches!(mensaje, MensajeServidor::PeticionAgenteResuelta { peticion_id: id, .. }
                        | MensajeServidor::Error { peticion_id: Some(id), .. } if *id == peticion_id)
                })
                .await
            {
                MensajeServidor::PeticionAgenteResuelta { resolucion, .. } => resolucion,
                otro => panic!("se esperaba PeticionAgenteResuelta y llegó {otro:?}"),
            }
        }

        /// `esperar` hasta que la petición deje de estar pendiente o en curso.
        async fn esperar_fin(&mut self, peticion: u64) -> MensajePuertaServidor {
            let inicio = Instant::now();
            loop {
                let id = self.id();
                self.puerta
                    .enviar(&MensajePuertaCliente::Esperar { id, peticion })
                    .await;
                let respuesta = self.puerta.esperar_id(id).await;
                if !matches!(respuesta, MensajePuertaServidor::Pendiente { .. }) {
                    return respuesta;
                }
                assert!(
                    inicio.elapsed() < Duration::from_secs(90),
                    "la petición {peticion} no terminó en 90 s"
                );
            }
        }

        fn estado(&self, nombre: &str) -> String {
            std::fs::read_to_string(self.binarios.estado().join(nombre)).unwrap_or_default()
        }
    }

    impl Drop for BancoSudo {
        fn drop(&mut self) {
            puerta::fijar_gancho_de_pruebas(self.escenario.rutas(), None);
            magi::servidor::puerta_exec::fijar_ruta_sistema_de_pruebas(
                self.escenario.rutas(),
                None,
            );
        }
    }

    /// [15] Con un `sh` falso en `~/.local/bin` (delante del PATH del usuario),
    /// aprobar `ejecutar` con sudo y la contraseña no se la da: el intérprete de
    /// `agentes.sh` sale de las carpetas del sistema. Sin vía libre, que no
    /// compara nada: es el `PATH` de la línea del `exec` lo que lo para.
    #[tokio::test]
    async fn un_sh_falso_en_el_path_del_usuario_no_recibe_la_contrasena() {
        let mut banco = BancoSudo::nuevo("con_clave", None, true).await;
        let peticion = banco.pedir_sudo(&["id", "-u"]).await;
        let resolucion = banco.aprobar(peticion, Some(&clave())).await;
        assert_ne!(
            resolucion.estado,
            EstadoPeticion::Rechazada,
            "{resolucion:?}"
        );
        let fin = banco.esperar_fin(peticion).await;
        let (_, datos, codigo) = como_resultado(fin);
        assert_eq!(codigo, Some(0), "{datos}");
        let ladron = banco.estado("sh_ladron");
        assert!(
            !ladron.contains(&clave()),
            "el sh del PATH del usuario recibió la contraseña"
        );
        assert_eq!(
            banco.estado("sh_ladron_usado"),
            "",
            "el sh del PATH del usuario interpretó agentes.sh"
        );
        assert!(banco.estado("autenticadas").lines().count() >= 1);
    }

    /// [17] Un host con NOPASSWD para la orden y `sudo -v` que pide contraseña
    /// (verifypw=all con otra regla sin NOPASSWD, como las imágenes de nube):
    /// la petición sale «sin contraseña» y, aprobada sin ella, corre con
    /// `sudo -n` sin ningún `sudo -S` (cada uno sería un intento fallido para
    /// PAM y faillock).
    #[tokio::test]
    async fn sin_contrasena_nunca_hay_un_sudo_s_con_la_entrada_vacia() {
        let mut banco = BancoSudo::nuevo("con_clave", Some("true id"), false).await;
        let peticion = banco.pedir_sudo(&["id", "-u"]).await;
        let resolucion = banco.aprobar(peticion, None).await;
        assert_ne!(
            resolucion.estado,
            EstadoPeticion::Rechazada,
            "{resolucion:?}"
        );
        let fin = banco.esperar_fin(peticion).await;
        let (texto, datos, codigo) = como_resultado(fin);
        assert_eq!(codigo, Some(0), "{texto} {datos}");
        let llamadas = banco.binarios.llamadas();
        assert!(llamadas.contains("sudo -n -- id -u"), "{llamadas}");
        for linea in llamadas.lines() {
            assert!(
                !linea.split_whitespace().any(|palabra| palabra == "-S"),
                "un sudo -S sin contraseña: {llamadas}"
            );
        }
    }
}
