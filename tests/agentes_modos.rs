//! Pruebas de la evaluación por modos de la puerta para agentes (Fase 18b,
//! Sprint 1) contra el servidor de sesiones real: una sola clave por equipo
//! (`CLAVE_AGENTES`), el nombre declarado y normalizado, los tres modos
//! (*mirar*, *con aprobación* y *libre*, que en el Sprint 1 cuenta como *con
//! aprobación*), los destinos por host, grupo, etiqueta y «todos», el modo
//! mayor, `sin-agentes`, los sensibles y las rutas protegidas por modo, la
//! caducidad y el quitar al instante, la clave rehecha y la puerta v2.
//!
//! Sin red externa: el servidor SSH de prueba (`comun`) escucha en
//! `127.0.0.1`. Lo que pide aprobación queda pendiente (con un tramo corto del
//! gancho de pruebas); lo que se deniega no toca el host. Los datos son de
//! ejemplo (`prueba-N`, `192.0.2.x`, el usuario `usuario`).
//!
//! La segunda parte (topes por clave, conectados, `ModosCambiados` y el nombre
//! en REGISTRO) es de la pista de la puerta.

mod comun;

use std::time::Duration;

use tokio::io::AsyncWriteExt as _;
use tokio::net::UnixStream;
use tokio_stream::StreamExt as _;
use tokio_util::codec::FramedRead;

use magi::agentes::claves;
use magi::agentes::protocolo::{
    ClientePuerta, CodigoError, EstadoPeticion, MensajePuertaCliente, MensajePuertaServidor,
};
use magi::almacen::agentes::{DestinoModo, ModoAgente};
use magi::config::Rutas;
use magi::escritorio::TipoHost;
use magi::modelo::{DatosHost, Origen};
use magi::protocolo::Secreto;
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
        let (puerta, respuesta) = Self::saludar(rutas, hola(clave, ClientePuerta::Mcp, None)).await;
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
        loop {
            let respuesta = self.leer().await.expect("la puerta cerró la conexión");
            if id_de_respuesta(&respuesta) == Some(id) {
                return respuesta;
            }
        }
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
    // Esperar y cancelar tampoco valen ya.
    let (codigo, _) = abierta
        .error_de(MensajePuertaCliente::Esperar { id: 3, peticion: 7 })
        .await;
    assert_eq!(codigo, CodigoError::ClaveNoValida);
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

#[tokio::test]
async fn un_modo_libre_cuenta_como_con_aprobacion_en_el_sprint_1() {
    // CONTRATO-S2-LIBRE: hasta que llegue la vía libre, un modo libre escrito a
    // mano cuenta como *con aprobación*: nada corre sin Ctrl+K.
    let escenario = montar(1).await;
    let rutas = escenario.rutas().clone();
    let clave = sembrar_clave(&rutas);
    dar_modo(
        &rutas,
        ModoAgente::Libre,
        &[DestinoModo::Host(escenario.hosts[0])],
    );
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
    assert!(!marca.exists(), "una orden libre no corre sin aprobación");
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
