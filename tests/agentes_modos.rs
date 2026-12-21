//! Pruebas de la evaluación por modos de la puerta para agentes (Fase 18b,
//! Sprints 1 y 2) contra el servidor de sesiones real: una sola clave por equipo
//! (`CLAVE_AGENTES`), el nombre declarado y normalizado, los tres modos
//! (*mirar*, *con aprobación* y *libre*, que en un host con verificaciones
//! previas cuenta como *con aprobación*), los destinos por host, grupo,
//! etiqueta y «todos», el modo mayor, `sin-agentes`, los sensibles y las rutas
//! protegidas por modo, la caducidad y el quitar al instante, la clave rehecha
//! y la puerta v2. De la vía libre (Sprint 2), aquí va su enganche a la
//! evaluación y al ciclo de vida: `hosts` con `libre_hasta` y `sudo`, una orden
//! y un snippet que corren ya con el bloqueo de sudo y lo que va con sudo, que
//! pide el permiso del host (con un `sudo` y un `id` falsos). Lo de punta a
//! punta (preparar, las dos opciones de sudo, el arranque, la foto y el
//! resumen) lo prueba `agentes_libre`.
//!
//! Sin red externa: el servidor SSH de prueba (`comun`) escucha en
//! `127.0.0.1`. Lo que pide aprobación queda pendiente (con un tramo corto del
//! gancho de pruebas); lo que se deniega no toca el host. Los datos son de
//! ejemplo (`prueba-N`, `192.0.2.x`, el usuario `usuario`).
//!
//! La segunda parte es la de la puerta: los topes por clave para todos los
//! agentes juntos (16 conexiones, 4 operaciones a la vez y 8 pendientes, se
//! llame como se llame cada uno), `AgentesConectados` (siempre detrás de la
//! `Bienvenida`, al entrar y al salir, y la última llamada agrupada),
//! `ModosCambiados` y la relectura periódica de los modos, el nombre declarado
//! en CONECTADOS y en REGISTRO, y la `X` con un modo libre dado.

mod comun;

#[path = "../crates/magi-nucleo/tests/fijos/servicios/binarios.rs"]
mod binarios;

use std::time::{Duration, Instant};

use tokio::io::AsyncWriteExt as _;
use tokio::net::UnixStream;
use tokio_stream::StreamExt as _;
use tokio_util::codec::FramedRead;

use magi::agentes::claves;
use magi::agentes::peticiones::InfoAgenteConectado;
use magi::agentes::protocolo::{
    ClientePuerta, CodigoError, EstadoPeticion, MensajePuertaCliente, MensajePuertaServidor,
};
use magi::almacen::agentes::{DestinoModo, ModoAgente};
use magi::config::Rutas;
use magi::deliberacion::DatosVerificaciones;
use magi::escritorio::TipoHost;
use magi::modelo::{DatosHost, Origen};
use magi::protocolo::{MensajeCliente, MensajeServidor, Secreto};
use magi::servidor::puerta::{self, GanchoPruebas};

use comun::agentes::{dar_modo, hola, quitar_modo, sembrar_clave};
use comun::*;

// ------------------------------------------------------------- apoyo

type LectorPuerta = FramedRead<tokio::net::unix::OwnedReadHalf, magi::protocolo::LinesCodec>;

/// Un cliente de la puerta, como `magi mcp`.
struct Puerta {
    lector: LectorPuerta,
    escritura: tokio::net::unix::OwnedWriteHalf,
}

impl Puerta {
    async fn conectar(rutas: &Rutas) -> Puerta {
        let stream = UnixStream::connect(puerta::ruta_puerta(rutas))
            .await
            .expect("conectando a la puerta");
        let (lectura, escritura) = stream.into_split();
        Puerta {
            lector: FramedRead::new(lectura, magi::protocolo::codec()),
            escritura,
        }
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
        match tokio::time::timeout(Duration::from_secs(20), self.lector.next()).await {
            Ok(Some(Ok(linea))) => Some(
                magi::protocolo::decodificar::<MensajePuertaServidor>(linea.trim_end())
                    .expect("mensaje de la puerta decodificable"),
            ),
            Ok(_) => None,
            Err(_) => panic!("la puerta no contestó en 20 s"),
        }
    }

    /// Saluda con ese `Hola` y devuelve la conexión y la primera respuesta.
    async fn saludar(
        rutas: &Rutas,
        saludo: MensajePuertaCliente,
    ) -> (Puerta, MensajePuertaServidor) {
        let mut puerta = Self::conectar(rutas).await;
        puerta.enviar(&saludo).await;
        let respuesta = puerta.leer().await.expect("respuesta al Hola");
        (puerta, respuesta)
    }

    /// Una conexión `magi mcp` ya aceptada, sin nombre declarado.
    async fn conectada(rutas: &Rutas, clave: &str) -> Puerta {
        Self::conectada_como(rutas, clave, ClientePuerta::Mcp, None).await
    }

    /// Una conexión ya aceptada con ese cliente y ese nombre declarado.
    async fn conectada_como(
        rutas: &Rutas,
        clave: &str,
        cliente: ClientePuerta,
        nombre: Option<&str>,
    ) -> Puerta {
        let (puerta, respuesta) = Self::saludar(rutas, hola(clave, cliente, nombre)).await;
        assert!(
            matches!(respuesta, MensajePuertaServidor::Bienvenida { .. }),
            "se esperaba Bienvenida y llegó {respuesta:?}"
        );
        puerta
    }

    /// Envía una petición y espera la respuesta que repite su `id` (el acuse
    /// `Aceptada` no es la respuesta).
    async fn pedir(&mut self, mensaje: MensajePuertaCliente) -> MensajePuertaServidor {
        let id = id_de_peticion(&mensaje);
        self.enviar(&mensaje).await;
        self.esperar_id(id).await
    }

    /// La respuesta que repite ese `id` (de una petición ya enviada).
    async fn esperar_id(&mut self, id: u64) -> MensajePuertaServidor {
        loop {
            let respuesta = self.leer().await.expect("la puerta cerró la conexión");
            if id_de_respuesta(&respuesta) == Some(id) {
                return respuesta;
            }
        }
    }

    /// Las respuestas de varias peticiones ya enviadas, en el orden de `ids`
    /// aunque lleguen en otro: dos operaciones a la vez pueden acabar al revés.
    async fn esperar_ids(&mut self, ids: &[u64]) -> Vec<MensajePuertaServidor> {
        let mut llegadas: Vec<Option<MensajePuertaServidor>> = vec![None; ids.len()];
        while llegadas.iter().any(Option::is_none) {
            let respuesta = self.leer().await.expect("la puerta cerró la conexión");
            if let Some(posicion) = id_de_respuesta(&respuesta)
                .and_then(|id| ids.iter().position(|esperado| *esperado == id))
            {
                llegadas[posicion] = Some(respuesta);
            }
        }
        llegadas.into_iter().flatten().collect()
    }

    /// El código y el texto del `Error` que contesta a la petición.
    async fn error_de(&mut self, mensaje: MensajePuertaCliente) -> (CodigoError, String) {
        match self.pedir(mensaje).await {
            MensajePuertaServidor::Error {
                codigo, mensaje, ..
            } => (codigo, mensaje),
            otro => panic!("se esperaba un Error y llegó {otro:?}"),
        }
    }

    /// Los hosts que lista `hosts`, con su modo.
    async fn hosts(&mut self, id: u64) -> Vec<(String, String)> {
        match self.pedir(MensajePuertaCliente::Hosts { id }).await {
            MensajePuertaServidor::ListaHosts { datos, .. } => datos["hosts"]
                .as_array()
                .expect("lista de hosts")
                .iter()
                .map(|host| {
                    (
                        host["nombre"].as_str().expect("nombre").to_string(),
                        host["modo"].as_str().expect("modo").to_string(),
                    )
                })
                .collect(),
            otro => panic!("se esperaba ListaHosts y llegó {otro:?}"),
        }
    }

    /// Que el servidor cierre la conexión (EOF) en un rato.
    async fn debe_cerrarse(&mut self) {
        let fin = tokio::time::Instant::now() + Duration::from_secs(10);
        while tokio::time::Instant::now() < fin {
            if self.leer().await.is_none() {
                return;
            }
        }
        panic!("el servidor no cerró la conexión");
    }
}

fn id_de_peticion(mensaje: &MensajePuertaCliente) -> u64 {
    use MensajePuertaCliente::*;
    match mensaje {
        Hosts { id }
        | EstadoHost { id, .. }
        | ListarDirectorio { id, .. }
        | LeerFichero { id, .. }
        | Logs { id, .. }
        | Servicios { id, .. }
        | Snippets { id }
        | Ejecutar { id, .. }
        | EscribirFichero { id, .. }
        | AccionServicio { id, .. }
        | LanzarSnippet { id, .. }
        | Esperar { id, .. }
        | Cancelar { id, .. } => *id,
        Hola { .. } | Llavero { .. } => panic!("sin id"),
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

fn leer_fichero(id: u64, host: &str, ruta: &str) -> MensajePuertaCliente {
    MensajePuertaCliente::LeerFichero {
        id,
        host: host.into(),
        ruta: ruta.into(),
        desde: 0,
        tope: None,
    }
}

fn escribir(id: u64, host: &str, ruta: &str) -> MensajePuertaCliente {
    MensajePuertaCliente::EscribirFichero {
        id,
        host: host.into(),
        ruta: ruta.into(),
        contenido: "valor: 1\n".into(),
        crear: true,
    }
}

fn ejecutar(id: u64, host: &str, orden: &str) -> MensajePuertaCliente {
    MensajePuertaCliente::Ejecutar {
        id,
        host: host.into(),
        orden: Some(orden.into()),
        argv: None,
        sudo: false,
        plazo_seg: None,
    }
}

/// Espera que la petición haya quedado pendiente de la aprobación de la
/// persona (no se ejecutó nada).
fn debe_quedar_pendiente(respuesta: &MensajePuertaServidor) {
    match respuesta {
        MensajePuertaServidor::Pendiente { estado, .. } => {
            assert_eq!(*estado, EstadoPeticion::Pendiente, "{respuesta:?}");
        }
        otro => panic!("se esperaba Pendiente y llegó {otro:?}"),
    }
}

fn abrir(rutas: &Rutas) -> magi::almacen::Almacen {
    magi::almacen::abrir(&rutas.base_datos()).expect("abriendo la base de datos")
}

fn con_almacen<R>(rutas: &Rutas, trabajo: impl FnOnce(&magi::almacen::Almacen) -> R) -> R {
    let almacen = abrir(rutas);
    let resultado = trabajo(&almacen);
    almacen.cerrar().expect("cerrando");
    resultado
}

/// Cambia un host como lo haría la vista Hosts (conserva todo lo demás).
fn editar_host(rutas: &Rutas, host_id: i64, cambio: impl FnOnce(&mut DatosHost)) {
    con_almacen(rutas, |almacen| {
        let host = almacen.obtener_host(host_id).expect("host");
        let mut datos = DatosHost {
            nombre: host.nombre.clone(),
            grupo_id: host.grupo_id,
            direccion: host.direccion.clone(),
            puerto: host.puerto,
            tipo: host.tipo,
            escritorio_dominio: host.escritorio_dominio.clone(),
            escritorio_opciones: host.escritorio_opciones.clone(),
            usuario: host.usuario.clone(),
            identidad_ref: host.identidad_ref.clone(),
            salto_host_id: host.salto_host_id,
            multiplexar: host.multiplexar,
            keepalive_seg: host.keepalive_seg,
            opciones_extra: host.opciones_extra.clone(),
            servicios: host.servicios.clone(),
            etiquetas: host.etiquetas.clone(),
        };
        cambio(&mut datos);
        almacen
            .actualizar_host(host_id, &datos)
            .expect("actualizando el host");
    });
}

fn crear_host(rutas: &Rutas, nombre: &str, tipo: TipoHost, etiquetas: &[&str]) -> i64 {
    con_almacen(rutas, |almacen| {
        almacen
            .crear_host(
                &DatosHost {
                    nombre: nombre.to_string(),
                    direccion: "192.0.2.77".to_string(),
                    usuario: Some("usuario".to_string()),
                    tipo,
                    etiquetas: etiquetas.iter().map(|e| (*e).to_string()).collect(),
                    ..DatosHost::default()
                },
                Origen::Manual,
            )
            .expect("host")
    })
}

/// Las filas de REGISTRO de ese tipo, de la más reciente a la más antigua.
fn filas(escenario: &Escenario, tipo: &str) -> Vec<String> {
    escenario
        .registro()
        .into_iter()
        .filter(|(fila, _)| fila == tipo)
        .map(|(_, detalle)| detalle)
        .collect()
}

/// Un escenario con `hosts` hosts (`prueba-1`…) y un tramo corto: lo que queda
/// pendiente contesta enseguida.
async fn montar(hosts: usize) -> Escenario {
    let escenario = escenario(OpcionesEscenario {
        hosts,
        sftp: true,
        ..OpcionesEscenario::default()
    })
    .await;
    puerta::fijar_gancho_de_pruebas(
        escenario.rutas(),
        Some(GanchoPruebas {
            tramo: Duration::from_millis(3000),
            ..GanchoPruebas::default()
        }),
    );
    escenario
}

// ------------------------------------------------------- clave y nombre

#[tokio::test]
async fn con_la_clave_del_equipo_el_agente_entra_con_su_nombre_normalizado() {
    let escenario = montar(1).await;
    let rutas = escenario.rutas();
    let clave = sembrar_clave(rutas);
    dar_modo(
        rutas,
        ModoAgente::Mirar,
        &[DestinoModo::Host(escenario.hosts[0])],
    );
    for (cliente, declarado, esperado) in [
        (ClientePuerta::Mcp, Some("Claude Code"), "claude-code"),
        (ClientePuerta::Mcp, None, "agente"),
        (ClientePuerta::Cli, None, "cli"),
        (ClientePuerta::Cli, Some("   "), "cli"),
        (ClientePuerta::Cli, Some("revisor"), "revisor"),
    ] {
        let (_puerta, respuesta) = Puerta::saludar(rutas, hola(&clave, cliente, declarado)).await;
        let MensajePuertaServidor::Bienvenida { agente, .. } = respuesta else {
            panic!("se esperaba Bienvenida y llegó {respuesta:?}");
        };
        assert_eq!(agente, esperado, "{cliente:?} {declarado:?}");
    }
    // Todos con la misma clave: no hay fichas ni rechazos.
    assert!(filas(&escenario, "agente_clave_rechazada").is_empty());
}

#[tokio::test]
async fn un_cliente_de_la_puerta_v1_recibe_version_incompatible() {
    let escenario = montar(1).await;
    let rutas = escenario.rutas();
    let clave = sembrar_clave(rutas);
    dar_modo(
        rutas,
        ModoAgente::Mirar,
        &[DestinoModo::Host(escenario.hosts[0])],
    );
    let (mut puerta, respuesta) = Puerta::saludar(
        rutas,
        MensajePuertaCliente::Hola {
            version: 1,
            clave: Secreto::nuevo(&clave),
            cliente: ClientePuerta::Mcp,
            version_app: Some("1.7.0".into()),
            pid: None,
            nombre: None,
        },
    )
    .await;
    let MensajePuertaServidor::Rechazo { codigo, mensaje } = respuesta else {
        panic!("se esperaba Rechazo y llegó {respuesta:?}");
    };
    assert_eq!(codigo, CodigoError::VersionIncompatible);
    assert!(mensaje.contains("Reinicia el agente"), "{mensaje}");
    puerta.debe_cerrarse().await;
    // No es un problema de clave: no se anota como rechazo.
    assert!(filas(&escenario, "agente_clave_rechazada").is_empty());
}

#[tokio::test]
async fn rehacer_la_clave_da_clave_no_valida_en_la_peticion_siguiente() {
    let escenario = montar(1).await;
    let rutas = escenario.rutas().clone();
    let vieja = sembrar_clave(&rutas);
    dar_modo(
        &rutas,
        ModoAgente::Mirar,
        &[DestinoModo::Host(escenario.hosts[0])],
    );
    let mut abierta = Puerta::conectada(&rutas, &vieja).await;
    assert_eq!(abierta.hosts(1).await.len(), 1);

    // Se rehace (como `R` o `magi agentes config --rehacer`): otra fila.
    let nueva = claves::generar().expect("clave");
    con_almacen(&rutas, |almacen| {
        almacen
            .fijar_clave_agentes(&nueva.hash, &nueva.prefijo)
            .expect("rehaciendo la clave")
    });
    let (codigo, mensaje) = abierta
        .error_de(MensajePuertaCliente::Hosts { id: 2 })
        .await;
    assert_eq!(codigo, CodigoError::ClaveNoValida);
    assert!(mensaje.contains("La clave de agentes cambió"), "{mensaje}");
    // Contestado el error, la conexión se cierra (R-2 de la revisión del Sprint
    // 1): ya no sirve para nada y no ocupa hueco.
    abierta.debe_cerrarse().await;
    // Se anota como rechazo de clave (no es la vigente), con el prefijo de la
    // vieja y nunca la clave.
    let rechazos = filas(&escenario, "agente_clave_rechazada");
    assert!(!rechazos.is_empty());
    assert!(rechazos[0].contains("no es la vigente"), "{}", rechazos[0]);
    assert!(rechazos[0].contains(&vieja[..12]), "{}", rechazos[0]);
    for fila in &rechazos {
        assert!(!fila.contains(&vieja), "{fila}");
    }
    // Una conexión nueva con la vieja no entra; con la nueva, sí.
    let (_, respuesta) = Puerta::saludar(&rutas, hola(&vieja, ClientePuerta::Mcp, None)).await;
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
    let mut otra = Puerta::conectada(&rutas, &nueva.clave).await;
    assert_eq!(otra.hosts(4).await.len(), 1);
}

#[tokio::test]
async fn sin_clave_en_magi_ninguna_clave_entra_y_quitar_la_fila_corta_las_abiertas() {
    let escenario = montar(1).await;
    let rutas = escenario.rutas().clone();
    // Sin fila en CLAVE_AGENTES: una clave con formato no entra.
    let cualquiera = claves::generar().expect("clave").clave.to_string();
    let (mut puerta, respuesta) =
        Puerta::saludar(&rutas, hola(&cualquiera, ClientePuerta::Mcp, None)).await;
    let MensajePuertaServidor::Rechazo { codigo, mensaje } = respuesta else {
        panic!("se esperaba Rechazo y llegó {respuesta:?}");
    };
    assert_eq!(codigo, CodigoError::ClaveNoValida);
    assert!(mensaje.contains("La clave de agentes cambió"), "{mensaje}");
    puerta.debe_cerrarse().await;
    let rechazos = filas(&escenario, "agente_clave_rechazada");
    assert_eq!(rechazos.len(), 1, "{rechazos:?}");
    assert!(
        rechazos[0].contains("MAGI no tiene clave de agentes"),
        "{}",
        rechazos[0]
    );

    // Con clave y una conexión abierta, la fila desaparece (o se vuelve
    // ilegible): la siguiente petición da clave_no_valida.
    let clave = sembrar_clave(&rutas);
    dar_modo(
        &rutas,
        ModoAgente::Mirar,
        &[DestinoModo::Host(escenario.hosts[0])],
    );
    let mut abierta = Puerta::conectada(&rutas, &clave).await;
    assert_eq!(abierta.hosts(1).await.len(), 1);
    con_almacen(&rutas, |almacen| {
        almacen
            .conexion()
            .execute(
                "UPDATE CLAVE_AGENTES SET clave_hash = 'no-es-una-huella'",
                [],
            )
            .expect("rompiendo la fila")
    });
    let (codigo, _) = abierta
        .error_de(MensajePuertaCliente::Hosts { id: 2 })
        .await;
    assert_eq!(codigo, CodigoError::ClaveNoValida);
}

// ---------------------------------------------------------------- modos

#[tokio::test]
async fn sin_ningun_modo_el_agente_entra_pero_todo_da_sin_permiso() {
    let escenario = montar(1).await;
    let rutas = escenario.rutas();
    let clave = sembrar_clave(rutas);
    let mut puerta = Puerta::conectada(rutas, &clave).await;
    for mensaje in [
        MensajePuertaCliente::Hosts { id: 1 },
        MensajePuertaCliente::Snippets { id: 2 },
        leer_fichero(3, "prueba-1", "/etc/hostname"),
    ] {
        let (codigo, texto) = puerta.error_de(mensaje).await;
        assert_eq!(codigo, CodigoError::SinPermiso);
        assert!(texto.contains("No tienes ningún modo"), "{texto}");
    }
}

#[tokio::test]
async fn el_modo_mayor_manda_mirar_por_grupo_y_con_aprobacion_en_un_host() {
    // El AC del checklist: mirar en el grupo «produccion» y con aprobación en
    // web-01 (aquí prueba-1): escribir en web-01 queda pendiente; en db-01
    // (prueba-2), nivel_insuficiente.
    let escenario = montar(2).await;
    let rutas = escenario.rutas().clone();
    let (web, db) = (escenario.hosts[0], escenario.hosts[1]);
    let produccion = con_almacen(&rutas, |almacen| {
        almacen.crear_grupo("produccion").expect("grupo")
    });
    for host in [web, db] {
        editar_host(&rutas, host, |datos| datos.grupo_id = Some(produccion));
    }
    let clave = sembrar_clave(&rutas);
    dar_modo(&rutas, ModoAgente::Mirar, &[DestinoModo::Grupo(produccion)]);
    dar_modo(&rutas, ModoAgente::ConAprobacion, &[DestinoModo::Host(web)]);
    let mut puerta = Puerta::conectada(&rutas, &clave).await;

    assert_eq!(
        puerta.hosts(1).await,
        [
            ("prueba-1".to_string(), "con_aprobacion".to_string()),
            ("prueba-2".to_string(), "mirar".to_string()),
        ]
    );
    let conexiones_antes = escenario.observado.conexiones();
    let (codigo, mensaje) = puerta
        .error_de(escribir(2, "prueba-2", "/tmp/magi-modos-db.yml"))
        .await;
    assert_eq!(codigo, CodigoError::NivelInsuficiente);
    assert!(mensaje.contains("«mirar»"), "{mensaje}");
    assert_eq!(
        escenario.observado.conexiones(),
        conexiones_antes,
        "una denegación no toca el host"
    );
    // La denegación se anota con el modo.
    let acciones = filas(&escenario, "agente_accion");
    assert!(
        acciones[0].contains("modo mirar") && acciones[0].contains("código nivel_insuficiente"),
        "{}",
        acciones[0]
    );

    // En web-01, una orden libre queda pendiente…
    debe_quedar_pendiente(&puerta.pedir(ejecutar(3, "prueba-1", "touch /tmp/x")).await);
    // …y escribir también (la preparación lee el fichero por SFTP).
    if hay_sftp_server() {
        let dir = tempfile::tempdir().expect("directorio del host");
        let ruta = dir.path().join("config.yml");
        let respuesta = puerta
            .pedir(escribir(4, "prueba-1", &ruta.to_string_lossy()))
            .await;
        debe_quedar_pendiente(&respuesta);
        assert!(!ruta.exists(), "no se escribe sin aprobación");
    }
}

#[tokio::test]
async fn todos_cubre_tambien_los_hosts_que_se_anaden_despues() {
    let escenario = montar(1).await;
    let rutas = escenario.rutas().clone();
    let clave = sembrar_clave(&rutas);
    dar_modo(&rutas, ModoAgente::ConAprobacion, &[DestinoModo::Todos]);
    let mut puerta = Puerta::conectada(&rutas, &clave).await;
    assert_eq!(
        puerta.hosts(1).await,
        [("prueba-1".to_string(), "con_aprobacion".to_string())]
    );
    // Llega un host nuevo: «todos» lo cubre en la petición siguiente, sin tocar
    // el modo.
    crear_host(&rutas, "nuevo-01", TipoHost::Ssh, &[]);
    assert_eq!(
        puerta.hosts(2).await,
        [
            ("nuevo-01".to_string(), "con_aprobacion".to_string()),
            ("prueba-1".to_string(), "con_aprobacion".to_string()),
        ]
    );
    // Y lo que no es leer pide aprobación también en él.
    debe_quedar_pendiente(
        &puerta
            .pedir(ejecutar(3, "nuevo-01", "systemctl restart x"))
            .await,
    );
}

#[tokio::test]
async fn rdp_y_sin_agentes_quedan_fuera_de_todos() {
    let escenario = montar(1).await;
    let rutas = escenario.rutas().clone();
    crear_host(&rutas, "escritorio-01", TipoHost::Rdp, &[]);
    crear_host(&rutas, "oculto-01", TipoHost::Ssh, &["Sin-Agentes"]);
    let clave = sembrar_clave(&rutas);
    dar_modo(&rutas, ModoAgente::Mirar, &[DestinoModo::Todos]);
    let mut puerta = Puerta::conectada(&rutas, &clave).await;
    assert_eq!(
        puerta.hosts(1).await,
        [("prueba-1".to_string(), "mirar".to_string())]
    );
    let (codigo, inexistente) = puerta
        .error_de(leer_fichero(2, "no-existe", "/etc/hostname"))
        .await;
    assert_eq!(codigo, CodigoError::HostNoDisponible);
    for (id, nombre) in [(3, "escritorio-01"), (4, "oculto-01")] {
        let (codigo, mensaje) = puerta
            .error_de(leer_fichero(id, nombre, "/etc/hostname"))
            .await;
        assert_eq!(codigo, CodigoError::HostNoDisponible, "{nombre}");
        assert_eq!(
            mensaje, inexistente,
            "{nombre}: el mismo texto que uno que no existe"
        );
    }
    // `sin-agentes` vale desde la petición siguiente, también con «todos».
    editar_host(&rutas, escenario.hosts[0], |datos| {
        datos.etiquetas.push("sin-agentes".into());
    });
    assert!(puerta.hosts(5).await.is_empty());
}

#[tokio::test]
async fn quitar_o_caducar_el_modo_da_sin_permiso_en_la_peticion_siguiente() {
    let escenario = montar(1).await;
    let rutas = escenario.rutas().clone();
    let host = escenario.hosts[0];
    let clave = sembrar_clave(&rutas);
    let modo = dar_modo(&rutas, ModoAgente::Mirar, &[DestinoModo::Host(host)]);
    let mut puerta = Puerta::conectada(&rutas, &clave).await;
    assert_eq!(puerta.hosts(1).await.len(), 1);

    // Quitado (`x`): desde la petición siguiente.
    quitar_modo(&rutas, modo);
    let (codigo, _) = puerta.error_de(MensajePuertaCliente::Hosts { id: 2 }).await;
    assert_eq!(codigo, CodigoError::SinPermiso);

    // Caducado: igual, sin que nadie lo quite.
    let otro = dar_modo(
        &rutas,
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(host)],
    );
    assert_eq!(
        puerta.hosts(3).await,
        [("prueba-1".to_string(), "con_aprobacion".to_string())]
    );
    con_almacen(&rutas, |almacen| {
        almacen
            .conexion()
            .execute(
                "UPDATE MODOS_AGENTES SET caduca_en = '2020-01-01T00:00:00+00:00' WHERE id = ?1",
                [otro],
            )
            .expect("caducando el modo")
    });
    let (codigo, _) = puerta
        .error_de(leer_fichero(4, "prueba-1", "/etc/hostname"))
        .await;
    assert_eq!(codigo, CodigoError::SinPermiso);
    // Se anota como denegación.
    assert!(filas(&escenario, "agente_accion")
        .iter()
        .any(|fila| fila.contains("código sin_permiso")));
}

/// Con un modo libre, `hosts` lo dice con hasta cuándo dura la vía libre y su
/// permiso de sudo («pide permiso» hasta que la persona lo dé). Sin tocar el
/// host: un host sin preparar no está suspendido (se prepara en su primera
/// acción que cambia algo).
#[tokio::test]
async fn un_modo_libre_se_ve_libre_en_hosts_con_su_hasta_y_su_sudo() {
    let escenario = montar(1).await;
    let rutas = escenario.rutas().clone();
    let clave = sembrar_clave(&rutas);
    dar_modo(
        &rutas,
        ModoAgente::Libre,
        &[DestinoModo::Host(escenario.hosts[0])],
    );
    let conexiones_antes = escenario.observado.conexiones();
    let mut puerta = Puerta::conectada(&rutas, &clave).await;
    let respuesta = puerta.pedir(MensajePuertaCliente::Hosts { id: 1 }).await;
    let MensajePuertaServidor::ListaHosts { texto, datos, .. } = respuesta else {
        panic!("se esperaba ListaHosts y llegó {respuesta:?}");
    };
    let host = &datos["hosts"][0];
    assert_eq!(host["nombre"], "prueba-1");
    assert_eq!(host["modo"], "libre");
    assert!(host["libre_hasta"].is_string(), "{host}");
    assert_eq!(host["sudo"], "pide_permiso");
    assert!(texto.contains("modo libre · libre hasta "), "{texto}");
    assert!(texto.contains(" · sudo pide_permiso"), "{texto}");
    assert_eq!(
        escenario.observado.conexiones(),
        conexiones_antes,
        "listar los hosts no toca ninguno"
    );
}

/// La vía libre no entra en un host con verificaciones previas (D515): ahí un
/// modo libre cuenta como *con aprobación* y nada corre sin `Ctrl+K`.
#[tokio::test]
async fn un_modo_libre_con_verificaciones_previas_cuenta_como_con_aprobacion() {
    let escenario = montar(1).await;
    let rutas = escenario.rutas().clone();
    let clave = sembrar_clave(&rutas);
    let host = escenario.hosts[0];
    con_almacen(&rutas, |almacen| {
        almacen
            .guardar_verificaciones(
                host,
                &DatosVerificaciones {
                    salud: true,
                    ..DatosVerificaciones::default()
                },
            )
            .expect("verificaciones");
    });
    dar_modo(&rutas, ModoAgente::Libre, &[DestinoModo::Host(host)]);
    let mut puerta = Puerta::conectada(&rutas, &clave).await;
    assert_eq!(
        puerta.hosts(1).await,
        [("prueba-1".to_string(), "con_aprobacion".to_string())]
    );
    let dir = tempfile::tempdir().expect("directorio del host");
    let marca = dir.path().join("marca");
    let orden = format!("touch {}", marca.display());
    debe_quedar_pendiente(&puerta.pedir(ejecutar(2, "prueba-1", &orden)).await);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(
        !marca.exists(),
        "en un host con verificaciones, una orden libre no corre sin aprobación"
    );
}

// -------------------------------------------------- sensibles y protegidas

#[tokio::test]
async fn un_sensible_en_mirar_da_fichero_sensible_al_leer_y_al_escribir() {
    let escenario = montar(1).await;
    let rutas = escenario.rutas().clone();
    let clave = sembrar_clave(&rutas);
    dar_modo(
        &rutas,
        ModoAgente::Mirar,
        &[DestinoModo::Host(escenario.hosts[0])],
    );
    let mut puerta = Puerta::conectada(&rutas, &clave).await;
    let conexiones_antes = escenario.observado.conexiones();
    for mensaje in [
        leer_fichero(1, "prueba-1", "/home/usuario/.env"),
        leer_fichero(2, "prueba-1", "~/.ssh/id_ed25519"),
        escribir(3, "prueba-1", "/home/usuario/.env"),
    ] {
        let (codigo, texto) = puerta.error_de(mensaje).await;
        assert_eq!(codigo, CodigoError::FicheroSensible);
        assert!(texto.starts_with("Fichero sensible"), "{texto}");
        assert!(texto.contains("«con aprobación»"), "{texto}");
    }
    assert_eq!(
        escenario.observado.conexiones(),
        conexiones_antes,
        "no se toca el host"
    );
    let acciones = filas(&escenario, "agente_accion");
    assert!(
        acciones
            .iter()
            .filter(|fila| fila.contains("modo mirar") && fila.contains("código fichero_sensible"))
            .count()
            >= 3,
        "{acciones:?}"
    );
}

#[tokio::test]
async fn en_con_aprobacion_un_sensible_nunca_se_lee_sin_aprobar() {
    let escenario = montar(1).await;
    let rutas = escenario.rutas().clone();
    let clave = sembrar_clave(&rutas);
    dar_modo(
        &rutas,
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(escenario.hosts[0])],
    );
    let mut puerta = Puerta::conectada(&rutas, &clave).await;
    // Pasa al ciclo de vida de las peticiones (queda pendiente, con la ruta a la
    // vista de la persona): nunca vuelve el contenido sin la aprobación.
    let respuesta = puerta
        .pedir(leer_fichero(1, "prueba-1", "/home/usuario/.env"))
        .await;
    assert!(
        matches!(
            respuesta,
            MensajePuertaServidor::Pendiente { .. } | MensajePuertaServidor::Error { .. }
        ),
        "{respuesta:?}"
    );
}

#[tokio::test]
async fn una_ruta_protegida_no_se_escribe_en_ningun_modo() {
    let escenario = montar(1).await;
    let rutas = escenario.rutas().clone();
    let host = escenario.hosts[0];
    let clave = sembrar_clave(&rutas);
    let mut puerta = Puerta::conectada(&rutas, &clave).await;
    let mut id = 0;
    for modo in [
        ModoAgente::Mirar,
        ModoAgente::ConAprobacion,
        ModoAgente::Libre,
    ] {
        let dado = dar_modo(&rutas, modo, &[DestinoModo::Host(host)]);
        for ruta in [
            "/home/usuario/.ssh/authorized_keys",
            "/etc/sudoers.d/agente",
            "/etc/passwd",
        ] {
            id += 1;
            let (codigo, mensaje) = puerta.error_de(escribir(id, "prueba-1", ruta)).await;
            assert_eq!(codigo, CodigoError::RutaProtegida, "{modo:?} {ruta}");
            assert!(mensaje.contains("en ningún modo"), "{mensaje}");
        }
        quitar_modo(&rutas, dado);
    }
}

// ============================================================================
// Segunda parte (la puerta): topes por clave, conectados, modos releídos y el
// nombre declarado en REGISTRO.
// ============================================================================

/// Fija el gancho de pruebas del servidor del escenario.
fn con_gancho(escenario: &Escenario, gancho: GanchoPruebas) {
    puerta::fijar_gancho_de_pruebas(escenario.rutas(), Some(gancho));
}

/// El código y el texto de un `Rechazo` al saludar.
fn rechazo_de(respuesta: &MensajePuertaServidor) -> (CodigoError, String) {
    match respuesta {
        MensajePuertaServidor::Rechazo { codigo, mensaje } => (*codigo, mensaje.clone()),
        otro => panic!("se esperaba Rechazo y llegó {otro:?}"),
    }
}

fn listar(id: u64, host: &str, ruta: &str) -> MensajePuertaCliente {
    MensajePuertaCliente::ListarDirectorio {
        id,
        host: host.into(),
        ruta: ruta.into(),
    }
}

/// ¿Es `ocupado`?
fn es_ocupado(respuesta: &MensajePuertaServidor) -> bool {
    matches!(
        respuesta,
        MensajePuertaServidor::Error {
            codigo: CodigoError::Ocupado,
            ..
        }
    )
}

/// Lee la ventana del escenario hasta un `AgentesConectados` cuya lista cumpla
/// `vale`, y la devuelve.
async fn esperar_conectados(
    escenario: &mut Escenario,
    vale: impl Fn(&[InfoAgenteConectado]) -> bool,
) -> Vec<InfoAgenteConectado> {
    let fin = Instant::now() + Duration::from_secs(15);
    loop {
        assert!(
            Instant::now() < fin,
            "no llegó la lista de conectados esperada"
        );
        let mensaje = escenario
            .esperar(|mensaje| matches!(mensaje, MensajeServidor::AgentesConectados { .. }))
            .await;
        let MensajeServidor::AgentesConectados { lista } = mensaje else {
            unreachable!();
        };
        if vale(&lista) {
            return lista;
        }
    }
}

fn nombres(lista: &[InfoAgenteConectado]) -> Vec<&str> {
    lista
        .iter()
        .map(|conectado| conectado.nombre.as_str())
        .collect()
}

/// La instantánea de los modos del servidor del escenario, en cuanto el servidor
/// la tenga registrada (con el gancho puesto, en su siguiente revisión).
async fn modos_leidos(rutas: &Rutas) -> (u64, Vec<i64>) {
    let fin = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(leidos) = puerta::modos_leidos_para_pruebas(rutas).await {
            return leidos;
        }
        assert!(Instant::now() < fin, "el servidor no registró su estado");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// Espera (con plazo) a que la instantánea de los modos cumpla `vale`.
async fn esperar_modos(rutas: &Rutas, vale: impl Fn(u64, &[i64]) -> bool) -> (u64, Vec<i64>) {
    let fin = Instant::now() + Duration::from_secs(10);
    loop {
        let (generacion, ids) = modos_leidos(rutas).await;
        if vale(generacion, &ids) {
            return (generacion, ids);
        }
        assert!(
            Instant::now() < fin,
            "los modos no se releyeron: generación {generacion}, {ids:?}"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

// ------------------------------------------------------- topes por clave

#[tokio::test]
async fn la_decimoseptima_conexion_de_la_clave_recibe_ocupado_se_llame_como_se_llame() {
    let escenario = montar(1).await;
    let rutas = escenario.rutas().clone();
    let clave = sembrar_clave(&rutas);
    dar_modo(
        &rutas,
        ModoAgente::Mirar,
        &[DestinoModo::Host(escenario.hosts[0])],
    );
    // Dieciséis conexiones con la misma clave, cada una con su nombre y de los
    // dos clientes: el tope es de la clave, no de cada nombre.
    let mut abiertas = Vec::new();
    for numero in 1..=16 {
        let cliente = if numero % 2 == 0 {
            ClientePuerta::Cli
        } else {
            ClientePuerta::Mcp
        };
        let nombre = format!("agente-{numero}");
        abiertas.push(Puerta::conectada_como(&rutas, &clave, cliente, Some(&nombre)).await);
    }
    let (mut de_mas, respuesta) = Puerta::saludar(
        &rutas,
        hola(&clave, ClientePuerta::Mcp, Some("uno-que-no-estaba")),
    )
    .await;
    let (codigo, mensaje) = rechazo_de(&respuesta);
    assert_eq!(codigo, CodigoError::Ocupado);
    assert!(mensaje.contains("16 con la misma clave"), "{mensaje}");
    de_mas.debe_cerrarse().await;
    // Las dieciséis siguen atendiendo.
    assert_eq!(abiertas[7].hosts(1).await.len(), 1);

    // La clave se rehace: la nueva tiene su propio cupo (las dieciséis de la
    // vieja cuentan contra el suyo hasta que se van) y la vieja ya no entra.
    let nueva = claves::generar().expect("clave");
    con_almacen(&rutas, |almacen| {
        almacen
            .fijar_clave_agentes(&nueva.hash, &nueva.prefijo)
            .expect("rehaciendo la clave")
    });
    let mut con_la_nueva = Puerta::conectada_como(
        &rutas,
        &nueva.clave,
        ClientePuerta::Mcp,
        Some("uno-que-no-estaba"),
    )
    .await;
    assert_eq!(con_la_nueva.hosts(2).await.len(), 1);
    let (_, respuesta) = Puerta::saludar(&rutas, hola(&clave, ClientePuerta::Mcp, None)).await;
    assert_eq!(rechazo_de(&respuesta).0, CodigoError::ClaveNoValida);

    // `ocupado` es control de flujo: no va a REGISTRO.
    assert!(filas(&escenario, "agente_accion")
        .iter()
        .all(|fila| !fila.contains("ocupado")));
}

#[tokio::test]
async fn las_operaciones_a_la_vez_son_de_la_clave_aunque_cambie_el_nombre() {
    let escenario = montar(1).await;
    let rutas = escenario.rutas().clone();
    let clave = sembrar_clave(&rutas);
    dar_modo(
        &rutas,
        ModoAgente::Mirar,
        &[DestinoModo::Host(escenario.hosts[0])],
    );
    let mut claude =
        Puerta::conectada_como(&rutas, &clave, ClientePuerta::Mcp, Some("claude")).await;
    let mut revisor =
        Puerta::conectada_como(&rutas, &clave, ClientePuerta::Mcp, Some("revisor")).await;
    let mut cli = Puerta::conectada_como(&rutas, &clave, ClientePuerta::Cli, None).await;
    con_gancho(
        &escenario,
        GanchoPruebas {
            retardo: Duration::from_millis(2500),
            tramo: Duration::from_millis(3000),
            ..GanchoPruebas::default()
        },
    );
    // Dos operaciones lentas de cada uno de los dos primeros: las cuatro de
    // `[agentes] simultaneas` (por defecto) de la clave.
    for id in 1..=2 {
        claude.enviar(&listar(id, "prueba-1", "/tmp")).await;
        revisor.enviar(&listar(id, "prueba-1", "/tmp")).await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    // La quinta no cabe, venga de quien venga: tampoco de un nombre nuevo.
    for puerta in [&mut claude, &mut revisor, &mut cli] {
        let respuesta = puerta.pedir(listar(10, "prueba-1", "/tmp")).await;
        assert!(es_ocupado(&respuesta), "{respuesta:?}");
        let MensajePuertaServidor::Error { mensaje, .. } = &respuesta else {
            unreachable!();
        };
        assert!(mensaje.contains('4'), "{mensaje}");
    }
    // `hosts` no ocupa hueco: con el máximo en marcha sigue respondiendo.
    assert_eq!(cli.hosts(11).await.len(), 1);
    // Cuando terminan las cuatro, vuelve a caber (para cualquiera de ellos).
    for puerta in [&mut claude, &mut revisor] {
        for respuesta in puerta.esperar_ids(&[1, 2]).await {
            assert!(!es_ocupado(&respuesta), "{respuesta:?}");
        }
    }
    puerta::fijar_gancho_de_pruebas(&rutas, None);
    let despues = cli.pedir(listar(12, "prueba-1", "/tmp")).await;
    assert!(!es_ocupado(&despues), "{despues:?}");
}

#[tokio::test]
async fn ocho_pendientes_por_clave_aunque_las_pidan_agentes_distintos() {
    let escenario = montar(1).await;
    let rutas = escenario.rutas().clone();
    let clave = sembrar_clave(&rutas);
    dar_modo(
        &rutas,
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(escenario.hosts[0])],
    );
    // Lo pendiente contesta enseguida.
    con_gancho(
        &escenario,
        GanchoPruebas {
            tramo: Duration::from_millis(400),
            ..GanchoPruebas::default()
        },
    );
    let mut agentes = Vec::new();
    for nombre in ["claude", "revisor", "tercero"] {
        agentes
            .push(Puerta::conectada_como(&rutas, &clave, ClientePuerta::Mcp, Some(nombre)).await);
    }
    let mut peticiones = Vec::new();
    for numero in 0..8u64 {
        let agente = &mut agentes[(numero % 3) as usize];
        let respuesta = agente
            .pedir(ejecutar(
                100 + numero,
                "prueba-1",
                &format!("touch /tmp/magi-pendiente-{numero}"),
            ))
            .await;
        let MensajePuertaServidor::Pendiente {
            peticion, estado, ..
        } = respuesta
        else {
            panic!("se esperaba Pendiente y llegó {respuesta:?}");
        };
        assert_eq!(estado, EstadoPeticion::Pendiente);
        peticiones.push(peticion);
    }
    // La novena no cabe, tampoco desde otro nombre.
    let mut cuarto =
        Puerta::conectada_como(&rutas, &clave, ClientePuerta::Mcp, Some("cuarto")).await;
    let (codigo, mensaje) = cuarto
        .error_de(ejecutar(200, "prueba-1", "touch /tmp/magi-novena"))
        .await;
    assert_eq!(codigo, CodigoError::Ocupado);
    assert!(mensaje.contains("8 peticiones"), "{mensaje}");
    // Cancelada una (por quien la pidió), cabe otra.
    let cancelada = agentes[0]
        .pedir(MensajePuertaCliente::Cancelar {
            id: 300,
            peticion: peticiones[0],
        })
        .await;
    assert!(
        !matches!(cancelada, MensajePuertaServidor::Error { .. }),
        "{cancelada:?}"
    );
    debe_quedar_pendiente(
        &cuarto
            .pedir(ejecutar(201, "prueba-1", "touch /tmp/magi-novena"))
            .await,
    );
}

// --------------------------------------------------- agentes conectados

#[tokio::test]
async fn las_ventanas_ven_a_los_conectados_al_entrar_y_al_salir() {
    let mut escenario = montar(1).await;
    let rutas = escenario.rutas().clone();
    // Lo primero detrás de la Bienvenida (tras `RetencionesSudo`, si la hay),
    // aunque no haya nadie.
    let mut primero = escenario.siguiente().await;
    for _ in 0..2 {
        if matches!(
            primero,
            MensajeServidor::RetencionesSudo { .. } | MensajeServidor::MarcasSudo { .. }
        ) {
            primero = escenario.siguiente().await;
        }
    }
    assert!(
        matches!(&primero, MensajeServidor::AgentesConectados { lista } if lista.is_empty()),
        "{primero:?}"
    );
    let clave = sembrar_clave(&rutas);
    dar_modo(
        &rutas,
        ModoAgente::Mirar,
        &[DestinoModo::Host(escenario.hosts[0])],
    );

    let antes = magi::modelo::fecha_ahora_epoca();
    let claude =
        Puerta::conectada_como(&rutas, &clave, ClientePuerta::Mcp, Some("Claude Code")).await;
    let lista = esperar_conectados(&mut escenario, |lista| lista.len() == 1).await;
    let entrada = &lista[0];
    assert_eq!(entrada.nombre, "claude-code");
    assert_eq!(entrada.cliente, ClientePuerta::Mcp);
    assert!(entrada.desde_epoca >= antes, "{entrada:?}");
    assert_eq!(entrada.ultima_llamada_epoca, None);
    assert_eq!(entrada.peticiones_vivas, 0);

    let cli = Puerta::conectada_como(&rutas, &clave, ClientePuerta::Cli, None).await;
    let lista = esperar_conectados(&mut escenario, |lista| lista.len() == 2).await;
    // Por orden de llegada.
    assert_eq!(nombres(&lista), ["claude-code", "cli"]);
    assert_eq!(lista[1].cliente, ClientePuerta::Cli);
    assert!(lista[0].puerta_id < lista[1].puerta_id);

    // Una ventana que llega los recibe detrás de su Bienvenida (y de
    // `RetencionesSudo`, si viene).
    let mut otra = escenario.otra_ventana().await;
    let mut primero: MensajeServidor =
        tokio::time::timeout(Duration::from_secs(10), siguiente_framed(&mut otra.lector))
            .await
            .expect("la ventana nueva no recibió nada tras su Bienvenida");
    for _ in 0..2 {
        if matches!(
            primero,
            MensajeServidor::RetencionesSudo { .. } | MensajeServidor::MarcasSudo { .. }
        ) {
            primero =
                tokio::time::timeout(Duration::from_secs(10), siguiente_framed(&mut otra.lector))
                    .await
                    .expect("la ventana nueva no recibió AgentesConectados tras su Bienvenida");
        }
    }
    let MensajeServidor::AgentesConectados { lista: vistos } = primero else {
        panic!("se esperaba AgentesConectados detrás de la Bienvenida: {primero:?}");
    };
    assert_eq!(nombres(&vistos), ["claude-code", "cli"]);

    // Al salir, en la siguiente difusión (agrupada, como mucho 4 por segundo).
    drop(cli);
    let lista = esperar_conectados(&mut escenario, |lista| lista.len() == 1).await;
    assert_eq!(nombres(&lista), ["claude-code"]);
    drop(claude);
    esperar_conectados(&mut escenario, <[InfoAgenteConectado]>::is_empty).await;
    otra.esperar(|mensaje| {
        matches!(mensaje, MensajeServidor::AgentesConectados { lista } if lista.is_empty())
    })
    .await;
}

#[tokio::test]
async fn la_ultima_llamada_y_las_peticiones_vivas_se_difunden_agrupadas() {
    let mut escenario = montar(1).await;
    let rutas = escenario.rutas().clone();
    let clave = sembrar_clave(&rutas);
    dar_modo(
        &rutas,
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(escenario.hosts[0])],
    );
    con_gancho(
        &escenario,
        GanchoPruebas {
            tramo: Duration::from_millis(400),
            ..GanchoPruebas::default()
        },
    );
    let mut claude =
        Puerta::conectada_como(&rutas, &clave, ClientePuerta::Mcp, Some("claude")).await;
    esperar_conectados(&mut escenario, |lista| {
        lista.len() == 1 && lista[0].ultima_llamada_epoca.is_none()
    })
    .await;

    // Una llamada: la lista lleva su hora.
    let antes = magi::modelo::fecha_ahora_epoca();
    assert_eq!(claude.hosts(1).await.len(), 1);
    let lista = esperar_conectados(&mut escenario, |lista| {
        lista[0].ultima_llamada_epoca.is_some()
    })
    .await;
    assert!(lista[0].ultima_llamada_epoca.unwrap() >= antes);

    // Una ráfaga de llamadas no da una difusión por llamada: como mucho 4 por
    // segundo.
    let ya_vistos = escenario.vistos.len();
    let inicio = Instant::now();
    for id in 10..70u64 {
        assert_eq!(claude.hosts(id).await.len(), 1);
    }
    escenario.escuchar(Duration::from_millis(600)).await;
    let segundos = inicio.elapsed().as_secs_f64();
    let maximo = (segundos * 4.0).ceil() as usize + 1;
    let difusiones = escenario.vistos[ya_vistos..]
        .iter()
        .filter(|mensaje| matches!(mensaje, MensajeServidor::AgentesConectados { .. }))
        .count();
    assert!(
        difusiones <= maximo,
        "{difusiones} difusiones en {segundos:.1} s (como mucho {maximo})"
    );

    // Una petición pendiente cuenta como viva de su conexión.
    debe_quedar_pendiente(
        &claude
            .pedir(ejecutar(100, "prueba-1", "touch /tmp/x"))
            .await,
    );
    let lista = esperar_conectados(&mut escenario, |lista| lista[0].peticiones_vivas == 1).await;
    assert_eq!(lista[0].nombre, "claude");
}

/// R-3 de la revisión del Sprint 1: un agente que abre y cierra conexiones en
/// bucle no da una difusión de `AgentesConectados` por conexión (antes, dos por
/// ciclo y miles por segundo, a cada ventana): las entradas y salidas se
/// agrupan como lo demás, como mucho 4 por segundo.
#[tokio::test]
async fn abrir_y_cerrar_conexiones_en_bucle_no_inunda_a_las_ventanas() {
    let mut escenario = montar(1).await;
    let rutas = escenario.rutas().clone();
    let mut primero = escenario.siguiente().await;
    for _ in 0..2 {
        if matches!(
            primero,
            MensajeServidor::RetencionesSudo { .. } | MensajeServidor::MarcasSudo { .. }
        ) {
            primero = escenario.siguiente().await;
        }
    }
    assert!(
        matches!(&primero, MensajeServidor::AgentesConectados { .. }),
        "{primero:?}"
    );
    let clave = sembrar_clave(&rutas);
    dar_modo(
        &rutas,
        ModoAgente::Mirar,
        &[DestinoModo::Host(escenario.hosts[0])],
    );
    let ya_vistos = escenario.vistos.len();
    let inicio = Instant::now();
    for _ in 0..100 {
        let puerta = Puerta::conectada(&rutas, &clave).await;
        drop(puerta);
    }
    escenario.escuchar(Duration::from_millis(600)).await;
    let segundos = inicio.elapsed().as_secs_f64();
    let maximo = (segundos * 4.0).ceil() as usize + 1;
    let difusiones = escenario.vistos[ya_vistos..]
        .iter()
        .filter(|mensaje| matches!(mensaje, MensajeServidor::AgentesConectados { .. }))
        .count();
    assert!(
        difusiones <= maximo,
        "{difusiones} difusiones en {segundos:.1} s (como mucho {maximo})"
    );
    // Y lo que queda al final es lo de verdad: ninguna conexión (una ventana que
    // llega lo ve detrás de su Bienvenida).
    let mut otra = escenario.otra_ventana().await;
    let mut primero: MensajeServidor =
        tokio::time::timeout(Duration::from_secs(10), siguiente_framed(&mut otra.lector))
            .await
            .expect("la ventana nueva no recibió nada tras su Bienvenida");
    for _ in 0..2 {
        if matches!(
            primero,
            MensajeServidor::RetencionesSudo { .. } | MensajeServidor::MarcasSudo { .. }
        ) {
            primero =
                tokio::time::timeout(Duration::from_secs(10), siguiente_framed(&mut otra.lector))
                    .await
                    .expect("la ventana nueva no recibió AgentesConectados tras su Bienvenida");
        }
    }
    let MensajeServidor::AgentesConectados { lista } = primero else {
        panic!("se esperaba AgentesConectados detrás de la Bienvenida: {primero:?}");
    };
    assert!(lista.is_empty(), "{lista:?}");
}

/// Rehace la clave del equipo (como `R` en la vista Agentes) y devuelve la nueva.
fn rehacer_clave(rutas: &Rutas) -> String {
    let nueva = claves::generar().expect("clave");
    con_almacen(rutas, |almacen| {
        almacen
            .fijar_clave_agentes(&nueva.hash, &nueva.prefijo)
            .expect("rehaciendo la clave")
    });
    nueva.clave.to_string()
}

/// R-2 de la revisión del Sprint 1: tras rehacer la clave, una conexión que
/// sigue con la anterior recibe `clave_no_valida` en su siguiente petición y se
/// cierra (EOF), dejando su hueco. Antes se quedaban abiertas para siempre: con
/// dieciséis de cada una de dos claves rehechas, la vigente recibía `ocupado`.
#[tokio::test]
async fn las_conexiones_con_una_clave_rehecha_se_cierran_y_dejan_su_hueco() {
    let mut escenario = montar(1).await;
    let rutas = escenario.rutas().clone();
    let primera = sembrar_clave(&rutas);
    dar_modo(
        &rutas,
        ModoAgente::Mirar,
        &[DestinoModo::Host(escenario.hosts[0])],
    );
    let mut abiertas = Vec::new();
    for _ in 0..16 {
        abiertas.push(Puerta::conectada(&rutas, &primera).await);
    }
    let segunda = rehacer_clave(&rutas);
    for _ in 0..16 {
        abiertas.push(Puerta::conectada(&rutas, &segunda).await);
    }
    let tercera = rehacer_clave(&rutas);
    // Las 32 siguen abiertas sin hacer nada: la puerta está llena.
    let (mut de_mas, respuesta) =
        Puerta::saludar(&rutas, hola(&tercera, ClientePuerta::Mcp, None)).await;
    assert_eq!(rechazo_de(&respuesta).0, CodigoError::Ocupado);
    de_mas.debe_cerrarse().await;
    esperar_conectados(&mut escenario, |lista| lista.len() == 32).await;

    // Cada una, en su siguiente petición: clave_no_valida y EOF.
    for (numero, abierta) in abiertas.iter_mut().enumerate() {
        let (codigo, _) = abierta
            .error_de(MensajePuertaCliente::Hosts {
                id: numero as u64 + 1,
            })
            .await;
        assert_eq!(codigo, CodigoError::ClaveNoValida);
        abierta.debe_cerrarse().await;
    }
    // Ya no ocupan nada: la vigente entra y trabaja, y las ventanas solo la ven
    // a ella.
    let mut vigente = Puerta::conectada(&rutas, &tercera).await;
    assert_eq!(vigente.hosts(100).await.len(), 1);
    esperar_conectados(&mut escenario, |lista| lista.len() == 1).await;
}

/// R-1 de la revisión del Sprint 1: una lectura directa en vuelo cuyo host deja
/// de estar cubierto se corta con la relectura de los modos (`ModosCambiados`),
/// sin esperar a su final, y el agente no recibe lo que leyó.
#[tokio::test]
async fn modos_cambiados_corta_una_lectura_en_vuelo_cuyo_host_ya_no_esta_cubierto() {
    let mut escenario = montar(1).await;
    let rutas = escenario.rutas().clone();
    let clave = sembrar_clave(&rutas);
    let modo = dar_modo(
        &rutas,
        ModoAgente::Mirar,
        &[DestinoModo::Host(escenario.hosts[0])],
    );
    let mut puerta = Puerta::conectada(&rutas, &clave).await;
    con_gancho(
        &escenario,
        GanchoPruebas {
            tramo: Duration::from_secs(20),
            retardo: Duration::from_secs(4),
            ..GanchoPruebas::default()
        },
    );
    let inicio = Instant::now();
    puerta.enviar(&listar(1, "prueba-1", "/tmp")).await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    quitar_modo(&rutas, modo);
    escenario.enviar(&MensajeCliente::ModosCambiados).await;
    match puerta.esperar_id(1).await {
        MensajePuertaServidor::Error { codigo, .. } => {
            assert_eq!(codigo, CodigoError::SinPermiso);
        }
        otro => panic!("el agente recibió algo tras quitar el modo: {otro:?}"),
    }
    assert!(
        inicio.elapsed() < Duration::from_millis(3500),
        "la lectura no se cortó, esperó a su final: {:?}",
        inicio.elapsed()
    );
    puerta::fijar_gancho_de_pruebas(&rutas, None);
}

/// El AC del nombre declarado: un cliente MCP que se presenta como «Claude Code»
/// (sin `MAGI_AGENTE_NOMBRE`, que lo resolvería el propio `magi mcp`) sale como
/// `claude-code` en la `Bienvenida`, en CONECTADOS y en REGISTRO, con el prefijo
/// de la clave y el cliente.
#[tokio::test]
async fn un_cliente_que_se_presenta_como_claude_code_sale_asi_en_conectados_y_en_registro() {
    let mut escenario = montar(1).await;
    let rutas = escenario.rutas().clone();
    let clave = sembrar_clave(&rutas);
    dar_modo(
        &rutas,
        ModoAgente::Mirar,
        &[DestinoModo::Host(escenario.hosts[0])],
    );
    let (mut puerta, respuesta) = Puerta::saludar(
        &rutas,
        hola(&clave, ClientePuerta::Mcp, Some("Claude Code")),
    )
    .await;
    let MensajePuertaServidor::Bienvenida { agente, .. } = respuesta else {
        panic!("se esperaba Bienvenida y llegó {respuesta:?}");
    };
    assert_eq!(agente, "claude-code");
    let lista = esperar_conectados(&mut escenario, |lista| !lista.is_empty()).await;
    assert_eq!(nombres(&lista), ["claude-code"]);
    assert_eq!(lista[0].cliente, ClientePuerta::Mcp);

    // Una acción hecha y una denegada: las dos con la identidad delante.
    assert_eq!(puerta.hosts(1).await.len(), 1);
    let (codigo, _) = puerta
        .error_de(leer_fichero(2, "no-existe", "/etc/hostname"))
        .await;
    assert_eq!(codigo, CodigoError::HostNoDisponible);
    let identidad = format!(
        "agente claude-code · clave {} · cliente mcp · ",
        &clave[..12]
    );
    let acciones = filas(&escenario, "agente_accion");
    assert_eq!(acciones.len(), 2, "{acciones:?}");
    assert!(
        acciones
            .iter()
            .any(|fila| fila.starts_with(&format!("{identidad}hosts · modo - · "))),
        "{acciones:?}"
    );
    assert!(
        acciones.iter().any(|fila| fila.starts_with(&format!(
            "{identidad}leer_fichero · modo - · aprobación denegada · "
        ))),
        "{acciones:?}"
    );
    // Nunca la clave entera.
    for fila in &acciones {
        assert!(!fila.contains(&clave), "{fila}");
    }
}

// ------------------------------------------------- modos que se releen

#[tokio::test]
async fn modos_cambiados_relee_los_modos_sin_parar_a_la_ventana() {
    let mut escenario = montar(1).await;
    let rutas = escenario.rutas().clone();
    // La primera lectura, al arrancar el servidor.
    let (al_arrancar, ids) = esperar_modos(&rutas, |generacion, _| generacion >= 1).await;
    assert!(ids.is_empty(), "{ids:?}");

    // Se da un modo sin avisar: el servidor no se entera hasta que se lo dicen
    // (o hasta su relectura de cada 30 s).
    sembrar_clave(&rutas);
    let modo = dar_modo(
        &rutas,
        ModoAgente::Mirar,
        &[DestinoModo::Host(escenario.hosts[0])],
    );
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(modos_leidos(&rutas).await, (al_arrancar, Vec::new()));

    // Con la lectura de la puerta ocupada, `ModosCambiados` no para los mensajes
    // de la ventana: relee en una tarea aparte.
    let retenida = puerta::retener_lectura_de_la_puerta_para_pruebas(&rutas)
        .await
        .expect("el servidor de pruebas");
    escenario.enviar(&MensajeCliente::ModosCambiados).await;
    let inicio = Instant::now();
    escenario.enviar(&MensajeCliente::Listar).await;
    escenario
        .esperar(|mensaje| matches!(mensaje, MensajeServidor::Sesiones { .. }))
        .await;
    assert!(
        inicio.elapsed() < Duration::from_secs(3),
        "la ventana esperó a la relectura: {:?}",
        inicio.elapsed()
    );
    assert_eq!(modos_leidos(&rutas).await.1, Vec::<i64>::new());
    drop(retenida);
    let (generacion, _) = esperar_modos(&rutas, |_, ids| ids == [modo]).await;
    assert!(generacion > al_arrancar);

    // `ModosCambiados` no tiene respuesta: ningún error para la ventana.
    let vistos = escenario.escuchar(Duration::from_millis(300)).await;
    assert!(
        escenario
            .vistos
            .iter()
            .chain(vistos.iter())
            .all(|mensaje| !matches!(mensaje, MensajeServidor::Error { .. })),
        "{:?}",
        escenario.vistos
    );

    // Quitar el modo y avisar: la siguiente relectura ya no lo tiene.
    quitar_modo(&rutas, modo);
    escenario.enviar(&MensajeCliente::ModosCambiados).await;
    let (despues, ids) = esperar_modos(&rutas, |_, ids| ids.is_empty()).await;
    assert!(despues > generacion, "{despues} > {generacion}");
    assert!(ids.is_empty());
}

#[tokio::test]
async fn el_servidor_relee_los_modos_por_su_cuenta_cada_rato() {
    let escenario = montar(1).await;
    let rutas = escenario.rutas().clone();
    // Los 30 s de siempre, acortados por el gancho.
    con_gancho(
        &escenario,
        GanchoPruebas {
            tramo: Duration::from_millis(3000),
            relectura_modos: Duration::from_millis(300),
            ..GanchoPruebas::default()
        },
    );
    let (al_empezar, _) = modos_leidos(&rutas).await;
    sembrar_clave(&rutas);
    // Sin `ModosCambiados`: lo encuentra la relectura periódica.
    let modo = dar_modo(&rutas, ModoAgente::ConAprobacion, &[DestinoModo::Todos]);
    let (generacion, _) = esperar_modos(&rutas, |_, ids| ids == [modo]).await;
    assert!(generacion > al_empezar);
    quitar_modo(&rutas, modo);
    esperar_modos(&rutas, |_, ids| ids.is_empty()).await;
}

// --------------------------------------- la vía libre en la evaluación

/// El `getent` falso del host de prueba, en el directorio de los dobles (que va
/// delante de `RUTA_SISTEMA`): `getent passwd <uid>` da el `HOME` de prueba como
/// el hogar de passwd. La foto de la vía libre saca el hogar de passwd: sin él,
/// miraría el de quien corre las pruebas.
fn instalar_getent(dir: &std::path::Path, hogar: &std::path::Path) {
    use std::os::unix::fs::PermissionsExt as _;
    let hogar = hogar.to_str().expect("un HOME de prueba en UTF-8");
    assert!(
        !hogar.contains(['\'', ':', '\n']),
        "un HOME de prueba sin comillas, dos puntos ni saltos: {hogar}"
    );
    let ruta = dir.join("getent");
    std::fs::write(
        &ruta,
        format!(
            "#!/bin/sh\n[ \"${{1:-}}\" = passwd ] && [ -n \"${{2:-}}\" ] || exit 2\nprintf \
             'usuario:x:%s:%s:Usuario:%s:/bin/sh\\n' \"$2\" \"$2\" '{hogar}'\n"
        ),
    )
    .expect("el getent falso");
    std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o755))
        .expect("permisos del getent falso");
}

/// Un host de prueba para la vía libre: el `sudo` falso pide contraseña (nunca
/// el de verdad: el escenario pone sus binarios también delante de
/// `RUTA_SISTEMA`), los dobles de la vía libre de `BinariosFalsos` (el `id`
/// falso da un grupo que no equivale a root: el `id` de quien corre las pruebas
/// puede estar en `docker`, que sale en rojo) y su propio `HOME`. `None` (con un
/// aviso) si el host no tiene `setpriv` o el proceso de pruebas ya corre con *no
/// new privileges*: sin bloqueo el host no sale verde.
async fn montar_libre() -> Option<(Escenario, binarios::BinariosFalsos, tempfile::TempDir)> {
    let con_setpriv = ["/usr/bin/setpriv", "/bin/setpriv", "/usr/sbin/setpriv"]
        .iter()
        .any(|ruta| std::path::Path::new(ruta).exists());
    let sin_nnp = std::fs::read_to_string("/proc/self/status")
        .is_ok_and(|estado| estado.contains("NoNewPrivs:\t0"));
    if !(con_setpriv && sin_nnp) {
        assert!(
            std::env::var_os("CI").is_none(),
            "la vía libre necesita setpriv y un proceso sin no_new_privs"
        );
        eprintln!("aviso: sin setpriv o con no_new_privs: se omite la prueba de la vía libre");
        return None;
    }
    let binarios = binarios::BinariosFalsos::nuevos();
    binarios.preparar_estado();
    binarios.escribir("sudo_modo", "con_clave");
    binarios.instalar_dobles_de_la_via_libre();
    let hogar = tempfile::tempdir().expect("HOME del host de prueba");
    instalar_getent(binarios.ruta(), hogar.path());
    let escenario = escenario(OpcionesEscenario {
        hosts: 1,
        sftp: true,
        binarios: Some(binarios.ruta().to_path_buf()),
        entorno_extra: vec![
            ("HOME".into(), hogar.path().display().to_string()),
            ("SHELL".into(), "/bin/sh".into()),
        ],
        ..OpcionesEscenario::default()
    })
    .await;
    puerta::fijar_gancho_de_pruebas(
        escenario.rutas(),
        Some(GanchoPruebas {
            tramo: Duration::from_millis(3000),
            ..GanchoPruebas::default()
        }),
    );
    Some((escenario, binarios, hogar))
}

/// Con vía libre (Sprint 2, diseño §2): una orden libre corre sin aprobación,
/// con el bloqueo de sudo (no puede subir privilegios), y REGISTRO lo anota con
/// la aprobación `libre`; lo que va con sudo por MAGI pide el permiso de sudo
/// del host y queda pendiente con `sudo_libre`. Lo de punta a punta (foto,
/// resumen, las dos opciones de sudo, el arranque) lo prueba `agentes_libre`.
#[tokio::test]
async fn con_via_libre_una_orden_corre_ya_con_el_bloqueo_y_sudo_pide_permiso() {
    let Some((mut escenario, binarios, hogar)) = montar_libre().await else {
        return;
    };
    let rutas = escenario.rutas().clone();
    let clave = sembrar_clave(&rutas);
    dar_modo(
        &rutas,
        ModoAgente::Libre,
        &[DestinoModo::Host(escenario.hosts[0])],
    );
    let mut puerta = Puerta::conectada(&rutas, &clave).await;

    // Una orden libre: sin aprobación y con la bandera «no new privileges».
    let marca = hogar.path().join("marca");
    let orden = format!(
        "touch {} && grep NoNewPrivs /proc/self/status",
        marca.display()
    );
    let inicio = Instant::now();
    let mut respuesta = puerta.pedir(ejecutar(1, "prueba-1", &orden)).await;
    let mut id = 100;
    while let MensajePuertaServidor::Pendiente {
        peticion,
        estado: EstadoPeticion::EnCurso,
        ..
    } = respuesta
    {
        assert!(
            inicio.elapsed() < Duration::from_secs(60),
            "no terminó en 60 s"
        );
        id += 1;
        respuesta = puerta
            .pedir(MensajePuertaCliente::Esperar { id, peticion })
            .await;
    }
    let MensajePuertaServidor::Resultado { estado, datos, .. } = &respuesta else {
        panic!("se esperaba el resultado y llegó {respuesta:?}");
    };
    assert_eq!(*estado, EstadoPeticion::Hecha, "{respuesta:?}");
    assert_eq!(datos["modo"], "libre");
    assert!(marca.exists(), "la orden libre corrió sin aprobación");
    let salida = datos["salida"].as_str().unwrap_or_default();
    assert!(salida.contains("NoNewPrivs:\t1"), "{salida}");
    let acciones = filas(&escenario, "agente_accion");
    assert!(
        acciones.iter().any(|fila| fila.contains("ejecutar")
            && fila.contains("modo libre")
            && fila.contains("aprobación libre")
            && fila.contains("sudo no")),
        "{acciones:?}"
    );

    // Con sudo (aunque sea con argv), pide el permiso de sudo del host.
    let respuesta = puerta
        .pedir(MensajePuertaCliente::Ejecutar {
            id: 2,
            host: "prueba-1".into(),
            orden: None,
            argv: Some(vec!["true".into()]),
            sudo: true,
            plazo_seg: None,
        })
        .await;
    debe_quedar_pendiente(&respuesta);
    let lista = escenario
        .esperar(|mensaje| {
            matches!(mensaje, MensajeServidor::PeticionesAgente { lista } if !lista.is_empty())
        })
        .await;
    let MensajeServidor::PeticionesAgente { lista } = lista else {
        unreachable!();
    };
    assert!(
        lista
            .iter()
            .all(|peticion| peticion.libre && peticion.sudo_libre),
        "{lista:?}"
    );
    // El sudo falso solo vio `sudo -n` (al preparar y al probar sudo): nunca
    // una contraseña ni una orden.
    let llamadas = std::fs::read_to_string(binarios.estado().join("llamadas")).unwrap_or_default();
    assert!(
        llamadas.lines().all(|linea| linea.starts_with("sudo -n")),
        "{llamadas}"
    );
}

/// Con vía libre (informe §7.3 y su checklist), leer un fichero sensible no pide
/// aprobación (los sensibles los decide el modo) y lo que vuelve al agente llega
/// tapado: ni el token ni el valor del par con nombre sensible salen enteros.
#[tokio::test]
async fn con_via_libre_un_sensible_se_lee_sin_aprobacion_y_llega_tapado() {
    let Some((escenario, _binarios, hogar)) = montar_libre().await else {
        return;
    };
    let rutas = escenario.rutas().clone();
    let clave = sembrar_clave(&rutas);
    // Secretos de mentira, armados por trozos (la prueba del repositorio
    // público no debe ver uno entero en el fuente).
    let token = format!("ghp_{}", "Abc123XyZ".repeat(4));
    let valor = format!("{}-{}", "valor", "muy-secreto-4471");
    let env = hogar.path().join(".env");
    std::fs::write(
        &env,
        format!("# de la app\nGITHUB_TOKEN={token}\nDB_PASSWORD={valor}\nPUERTO=8080\n"),
    )
    .expect(".env");
    dar_modo(
        &rutas,
        ModoAgente::Libre,
        &[DestinoModo::Host(escenario.hosts[0])],
    );
    let mut puerta = Puerta::conectada(&rutas, &clave).await;
    let respuesta = puerta
        .pedir(leer_fichero(1, "prueba-1", &env.display().to_string()))
        .await;
    let MensajePuertaServidor::Fichero { texto, datos, .. } = &respuesta else {
        panic!("se esperaba el fichero, sin aprobación, y llegó {respuesta:?}");
    };
    assert!(texto.contains("PUERTO=8080"), "{texto}");
    assert!(texto.contains("⟦tapado"), "{texto}");
    let json = datos.to_string();
    for secreto in [&token, &valor] {
        assert!(!texto.contains(secreto.as_str()), "{texto}");
        assert!(!json.contains(secreto.as_str()), "{json}");
    }
    assert!(
        datos["tapados"].as_u64().unwrap_or_default() >= 2,
        "{datos}"
    );
    // Nada quedó pendiente de la persona.
    assert!(
        !escenario.vistos.iter().any(|mensaje| matches!(
            mensaje,
            MensajeServidor::PeticionesAgente { lista } if !lista.is_empty()
        )),
        "{:?}",
        escenario.vistos
    );
    let acciones = filas(&escenario, "agente_accion");
    assert!(
        acciones
            .iter()
            .any(|fila| fila.contains("leer_fichero") && fila.contains("modo libre")),
        "{acciones:?}"
    );
}

/// Con vía libre, un snippet corre sin aprobación ni deliberación (aunque sea
/// crítico, D515) con el shell de acceso bajo el bloqueo de sudo y su respuesta
/// tiene la forma de la de un snippet; uno cuyo comando lleva sudo pide el
/// permiso de sudo del host (D517).
#[tokio::test]
async fn con_via_libre_un_snippet_critico_corre_con_el_bloqueo_y_uno_con_sudo_pide_permiso() {
    let Some((mut escenario, _binarios, _hogar)) = montar_libre().await else {
        return;
    };
    let rutas = escenario.rutas().clone();
    let host = escenario.hosts[0];
    let snippet = |nombre: &str, comando: &str| magi::snippets::DatosSnippet {
        nombre: nombre.to_string(),
        comando: comando.to_string(),
        critico: true,
        timeout_seg: 30,
        destinos: vec![magi::snippets::Destino::Host {
            id: host,
            nombre: "prueba-1".into(),
        }],
        ..magi::snippets::DatosSnippet::default()
    };
    con_almacen(&rutas, |almacen| {
        for datos in [
            snippet("bandera", "grep NoNewPrivs /proc/self/status"),
            snippet("reiniciar", "sudo systemctl restart nginx"),
        ] {
            magi::almacen::snippets::crear(almacen.conexion(), &datos).expect("snippet");
        }
    });
    let clave = sembrar_clave(&rutas);
    dar_modo(&rutas, ModoAgente::Libre, &[DestinoModo::Host(host)]);
    let mut puerta = Puerta::conectada(&rutas, &clave).await;

    let lanzar = |id: u64, nombre: &str| MensajePuertaCliente::LanzarSnippet {
        id,
        nombre: nombre.into(),
        host: "prueba-1".into(),
        variables: Default::default(),
    };
    let inicio = Instant::now();
    let mut respuesta = puerta.pedir(lanzar(1, "bandera")).await;
    let mut id = 100;
    while let MensajePuertaServidor::Pendiente {
        peticion,
        estado: EstadoPeticion::EnCurso,
        ..
    } = respuesta
    {
        assert!(
            inicio.elapsed() < Duration::from_secs(60),
            "no terminó en 60 s"
        );
        id += 1;
        respuesta = puerta
            .pedir(MensajePuertaCliente::Esperar { id, peticion })
            .await;
    }
    let MensajePuertaServidor::Resultado {
        estado,
        texto,
        datos,
        ..
    } = &respuesta
    else {
        panic!("se esperaba el resultado y llegó {respuesta:?}");
    };
    assert_eq!(*estado, EstadoPeticion::Hecha, "{respuesta:?}");
    assert!(
        texto.starts_with("el snippet «bandera» terminó con código 0"),
        "{texto}"
    );
    assert_eq!(datos["snippet"], "bandera");
    let salida = datos["salida"].as_str().unwrap_or_default();
    assert!(salida.contains("NoNewPrivs:\t1"), "{salida}");
    assert!(filas(&escenario, "agente_accion")
        .iter()
        .any(|fila| fila.contains("lanzar_snippet") && fila.contains("aprobación libre")));

    debe_quedar_pendiente(&puerta.pedir(lanzar(2, "reiniciar")).await);
    let lista = escenario
        .esperar(|mensaje| {
            matches!(mensaje, MensajeServidor::PeticionesAgente { lista } if !lista.is_empty())
        })
        .await;
    let MensajeServidor::PeticionesAgente { lista } = lista else {
        unreachable!();
    };
    // Nada delibera con vía libre: pide el permiso de sudo, no la deliberación.
    assert!(
        lista
            .iter()
            .all(|peticion| peticion.libre && peticion.sudo_libre && !peticion.delibera),
        "{lista:?}"
    );
}

// ------------------------------------------------- cortar con un modo libre

/// `X` (`CortarAgentes`) con un modo libre dado contesta `AgentesCortados` con
/// las vías libres que cortó (sin preparar ni actividad, una como mucho) y la
/// ventana sigue conectada. El cierre de las vías libres con su resumen lo
/// prueba `agentes_libre`.
#[tokio::test]
async fn cortar_con_un_modo_libre_contesta_agentes_cortados_y_la_ventana_sigue() {
    let mut escenario = montar(1).await;
    let rutas = escenario.rutas().clone();
    let clave = sembrar_clave(&rutas);
    dar_modo(
        &rutas,
        ModoAgente::Libre,
        &[DestinoModo::Host(escenario.hosts[0])],
    );
    let _puerta = Puerta::conectada(&rutas, &clave).await;

    let id_corte = magi::protocolo::RANGO_AGENTES + (1 << 46) + 1;
    escenario
        .enviar(&MensajeCliente::CortarAgentes {
            peticion_id: id_corte,
        })
        .await;
    let cortados = escenario
        .esperar(|mensaje| {
            matches!(mensaje, MensajeServidor::AgentesCortados { peticion_id, .. } if *peticion_id == id_corte)
        })
        .await;
    let MensajeServidor::AgentesCortados { libres, .. } = cortados else {
        unreachable!();
    };
    assert!(
        libres <= 1,
        "{libres} vías libres cortadas con un solo modo"
    );
    escenario.enviar(&MensajeCliente::Listar).await;
    escenario
        .esperar(|mensaje| matches!(mensaje, MensajeServidor::Sesiones { .. }))
        .await;
}
