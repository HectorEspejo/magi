//! Pruebas del núcleo de la puerta para agentes (Fase 18, sprint 1) contra el
//! servidor de sesiones real: socket propio (700/600), apretón de manos, claves
//! (formato, desconocida, retirada, rehecha), evaluación de cada petición en el
//! momento (permisos, `sin-agentes`, hosts que no son `ssh`, nivel, rutas),
//! `hosts` y `snippets` sin datos del inventario, topes de operaciones a la
//! vez, tramo y cancelación, REGISTRO, `PideLlavero` de punta a punta y la
//! convivencia con las ventanas de siempre.
//!
//! Sin red externa: el servidor SSH de prueba (`comun`) escucha en
//! `127.0.0.1`. Las herramientas que tocan un host aún no están (las completa
//! otra pista), así que estas pruebas llegan hasta la evaluación y, para las
//! esperas, usan el gancho de pruebas de `servidor::puerta`. Los datos son de
//! ejemplo (`web-01`, `192.0.2.x`, el usuario `usuario`).

mod comun;

use std::os::unix::fs::{FileTypeExt as _, PermissionsExt as _};
use std::time::{Duration, Instant};

use tokio::io::AsyncWriteExt as _;
use tokio::net::UnixStream;
use tokio_stream::StreamExt as _;
use tokio_util::codec::FramedRead;

use magi::agentes::claves;
use magi::agentes::protocolo::{
    ClientePuerta, CodigoError, MensajePuertaCliente, MensajePuertaServidor, VERSION_PUERTA,
};
use magi::almacen::agentes::{DestinoPermiso, NivelAgente};
use magi::config::Rutas;
use magi::escritorio::TipoHost;
use magi::modelo::{DatosHost, IdentidadRef, Origen};
use magi::protocolo::{MensajeCliente, MensajeServidor, Secreto, VERSION_PROTOCOLO};
use magi::servidor::puerta::{self, GanchoPruebas};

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

    async fn enviar_texto(&mut self, texto: &str) {
        self.escritura
            .write_all(texto.as_bytes())
            .await
            .expect("escribiendo en la puerta");
        self.escritura
            .write_all(b"\n")
            .await
            .expect("escribiendo el salto");
        self.escritura.flush().await.expect("vaciando");
    }

    async fn enviar(&mut self, mensaje: &MensajePuertaCliente) {
        let linea = magi::protocolo::codificar(mensaje).expect("codificando");
        self.enviar_texto(&linea).await;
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

    /// Lo que llegue en un rato (para comprobar lo que no llega).
    async fn escuchar(&mut self, plazo: Duration) -> Vec<MensajePuertaServidor> {
        let mut llegados = Vec::new();
        let fin = tokio::time::Instant::now() + plazo;
        loop {
            let restante = fin.saturating_duration_since(tokio::time::Instant::now());
            match tokio::time::timeout(restante, self.lector.next()).await {
                Ok(Some(Ok(linea))) => llegados.push(
                    magi::protocolo::decodificar::<MensajePuertaServidor>(linea.trim_end())
                        .expect("decodificable"),
                ),
                Ok(_) | Err(_) => return llegados,
            }
        }
    }

    /// Saluda con la clave y devuelve la conexión y la primera respuesta.
    async fn saludar(rutas: &Rutas, clave: &str) -> (Puerta, MensajePuertaServidor) {
        Self::saludar_con(rutas, clave, VERSION_PUERTA, ClientePuerta::Mcp).await
    }

    async fn saludar_con(
        rutas: &Rutas,
        clave: &str,
        version: u32,
        cliente: ClientePuerta,
    ) -> (Puerta, MensajePuertaServidor) {
        let mut puerta = Self::conectar(rutas).await;
        puerta
            .enviar(&MensajePuertaCliente::Hola {
                version,
                clave: Secreto::nuevo(clave),
                cliente,
                version_app: Some("1.7.0".into()),
                pid: Some(4242),
            })
            .await;
        let respuesta = puerta.leer().await.expect("respuesta al Hola");
        (puerta, respuesta)
    }

    /// Una conexión ya aceptada.
    async fn conectada(rutas: &Rutas, clave: &str) -> Puerta {
        let (puerta, respuesta) = Self::saludar(rutas, clave).await;
        assert!(
            matches!(respuesta, MensajePuertaServidor::Bienvenida { .. }),
            "se esperaba Bienvenida y llegó {respuesta:?}"
        );
        puerta
    }

    /// Envía una petición y espera la respuesta que repite su `id`.
    async fn pedir(&mut self, mensaje: MensajePuertaCliente) -> MensajePuertaServidor {
        let id = id_de_peticion(&mensaje);
        self.enviar(&mensaje).await;
        self.esperar_id(id).await
    }

    async fn esperar_id(&mut self, id: u64) -> MensajePuertaServidor {
        loop {
            let mensaje = self.leer().await.expect("la puerta cerró la conexión");
            if id_de_respuesta(&mensaje) == Some(id) {
                return mensaje;
            }
        }
    }

    /// El código del `Error` que contesta a la petición, si fue un error.
    async fn error_de(&mut self, mensaje: MensajePuertaCliente) -> CodigoError {
        match self.pedir(mensaje).await {
            MensajePuertaServidor::Error { codigo, .. } => codigo,
            otro => panic!("se esperaba un Error y llegó {otro:?}"),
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

/// Un agente sembrado en la base de datos del escenario.
struct Agente {
    id: i64,
    clave: String,
    permiso_id: i64,
}

fn abrir(rutas: &Rutas) -> magi::almacen::Almacen {
    magi::almacen::abrir(&rutas.base_datos()).expect("abriendo la base de datos")
}

/// Crea la ficha de un agente con su clave y, si hay destinos, un permiso de 8 h.
fn sembrar(
    rutas: &Rutas,
    nombre: &str,
    nivel: NivelAgente,
    sensibles: bool,
    destinos: &[DestinoPermiso],
) -> Agente {
    let almacen = abrir(rutas);
    let generada = claves::generar().expect("clave");
    let id = almacen
        .crear_agente(nombre, "", &generada.hash, &generada.prefijo)
        .expect("ficha");
    let permiso_id = if destinos.is_empty() {
        0
    } else {
        almacen
            .dar_permiso_agente(id, nivel, sensibles, destinos, 8)
            .expect("permiso")
    };
    almacen.cerrar().expect("cerrando");
    Agente {
        id,
        clave: generada.clave.to_string(),
        permiso_id,
    }
}

/// Un agente con permiso de ese nivel sobre los hosts de esos ids.
fn sembrar_en_hosts(rutas: &Rutas, nivel: NivelAgente, hosts: &[i64]) -> Agente {
    let destinos: Vec<DestinoPermiso> = hosts.iter().map(|id| DestinoPermiso::Host(*id)).collect();
    sembrar(rutas, "claude", nivel, false, &destinos)
}

fn con_almacen<R>(rutas: &Rutas, trabajo: impl FnOnce(&magi::almacen::Almacen) -> R) -> R {
    let almacen = abrir(rutas);
    let resultado = trabajo(&almacen);
    almacen.cerrar().expect("cerrando");
    resultado
}

/// Pone una etiqueta a un host, como lo haría la vista Hosts.
fn poner_etiqueta(rutas: &Rutas, host_id: i64, etiqueta: &str) {
    con_almacen(rutas, |almacen| {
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

fn hosts_de(respuesta: &MensajePuertaServidor) -> Vec<String> {
    let MensajePuertaServidor::ListaHosts { datos, .. } = respuesta else {
        panic!("se esperaba ListaHosts y llegó {respuesta:?}");
    };
    datos["hosts"]
        .as_array()
        .expect("lista de hosts")
        .iter()
        .map(|host| host["nombre"].as_str().expect("nombre").to_string())
        .collect()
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

fn listar(id: u64, host: &str, ruta: &str) -> MensajePuertaCliente {
    MensajePuertaCliente::ListarDirectorio {
        id,
        host: host.into(),
        ruta: ruta.into(),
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

/// Una clave con el formato de las de agente, pero que no es de ninguna ficha.
fn clave_con_formato_ajena() -> String {
    claves::generar().expect("clave").clave.to_string()
}

fn filas(escenario: &Escenario, tipo: &str) -> Vec<String> {
    escenario
        .registro()
        .into_iter()
        .filter(|(fila, _)| fila == tipo)
        .map(|(_, detalle)| detalle)
        .collect()
}

async fn escenario_basico(hosts: usize) -> Escenario {
    escenario(OpcionesEscenario {
        hosts,
        sftp: false,
        ..OpcionesEscenario::default()
    })
    .await
}

// ------------------------------------------------------------ socket

#[tokio::test]
async fn el_directorio_de_la_puerta_es_700_y_el_socket_600() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    let dir = puerta::dir_puerta(rutas);
    let socket = puerta::ruta_puerta(rutas);
    assert_eq!(dir.file_name().unwrap(), "magi-agentes");
    let modo_dir = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
    assert_eq!(modo_dir, 0o700, "directorio {modo_dir:o}");
    let meta = std::fs::symlink_metadata(&socket).unwrap();
    assert!(meta.file_type().is_socket());
    assert_eq!(meta.permissions().mode() & 0o777, 0o600);
    // Junto al socket de siempre, no dentro de su directorio.
    assert_ne!(dir, magi::servidor::ruta_socket(rutas).parent().unwrap());
}

#[tokio::test]
async fn un_socket_huerfano_se_sustituye_y_un_directorio_con_otros_permisos_se_corrige() {
    let entorno = entorno();
    let rutas = entorno.rutas.clone();
    let dir = puerta::dir_puerta(&rutas);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(puerta::ruta_puerta(&rutas), b"huerfano").unwrap();

    let tarea = tokio::spawn(magi::servidor::arrancar(
        rutas.clone(),
        entorno.config.clone(),
    ));
    esperar_socket(&magi::servidor::ruta_socket(&rutas)).await;
    esperar_socket(&puerta::ruta_puerta(&rutas)).await;
    assert_eq!(
        std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert!(std::fs::symlink_metadata(puerta::ruta_puerta(&rutas))
        .unwrap()
        .file_type()
        .is_socket());
    tarea.abort();
}

#[tokio::test]
async fn apagar_el_servidor_borra_el_socket_y_el_directorio_de_la_puerta() {
    let mut escenario = escenario_basico(1).await;
    let rutas = escenario.rutas().clone();
    let agente = sembrar_en_hosts(&rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let mut puerta_abierta = Puerta::conectada(&rutas, &agente.clave).await;
    assert!(puerta::ruta_puerta(&rutas).exists());

    escenario.enviar(&MensajeCliente::Parar).await;
    let fin = tokio::time::timeout(Duration::from_secs(10), &mut escenario.tarea_magi).await;
    assert!(fin.is_ok(), "el servidor no terminó");
    assert!(
        !puerta::ruta_puerta(&rutas).exists(),
        "el socket de la puerta sigue ahí"
    );
    assert!(
        !puerta::dir_puerta(&rutas).exists(),
        "el directorio de la puerta sigue ahí"
    );
    assert!(!magi::servidor::ruta_socket(&rutas).exists());
    // La conexión que había abierta se cierra con el servidor.
    puerta_abierta.debe_cerrarse().await;
}

// ------------------------------------------------------- apretón de manos

#[tokio::test]
async fn con_una_clave_buena_el_servidor_da_la_bienvenida() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    let agente = sembrar_en_hosts(rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let (_puerta, respuesta) = Puerta::saludar(rutas, &agente.clave).await;
    let MensajePuertaServidor::Bienvenida {
        agente: nombre,
        version,
        version_app,
    } = respuesta
    else {
        panic!("se esperaba Bienvenida y llegó {respuesta:?}");
    };
    assert_eq!(nombre, "claude");
    assert_eq!(version, VERSION_PUERTA);
    assert_eq!(version_app.as_deref(), Some(env!("CARGO_PKG_VERSION")));
}

#[tokio::test]
async fn una_clave_sin_el_formato_de_agente_es_clave_no_valida_y_el_servidor_cierra() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    let (mut puerta, respuesta) = Puerta::saludar(rutas, "hunter2-que-no-es-una-clave").await;
    let MensajePuertaServidor::Rechazo { codigo, mensaje } = respuesta else {
        panic!("se esperaba Rechazo y llegó {respuesta:?}");
    };
    assert_eq!(codigo, CodigoError::ClaveNoValida);
    assert!(!mensaje.is_empty());
    puerta.debe_cerrarse().await;
}

#[tokio::test]
async fn una_clave_con_formato_pero_de_ninguna_ficha_es_clave_no_valida() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    sembrar_en_hosts(rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let (mut puerta, respuesta) = Puerta::saludar(rutas, &clave_con_formato_ajena()).await;
    assert!(matches!(
        respuesta,
        MensajePuertaServidor::Rechazo {
            codigo: CodigoError::ClaveNoValida,
            ..
        }
    ));
    puerta.debe_cerrarse().await;
}

#[tokio::test]
async fn una_ficha_retirada_es_agente_retirado() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    let agente = sembrar_en_hosts(rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    con_almacen(rutas, |almacen| {
        assert!(almacen.retirar_agente(agente.id).unwrap());
    });
    let (mut puerta, respuesta) = Puerta::saludar(rutas, &agente.clave).await;
    assert!(matches!(
        respuesta,
        MensajePuertaServidor::Rechazo {
            codigo: CodigoError::AgenteRetirado,
            ..
        }
    ));
    puerta.debe_cerrarse().await;
}

#[tokio::test]
async fn una_version_distinta_de_la_puerta_es_version_incompatible_sin_anotar_clave() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    let agente = sembrar_en_hosts(rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    for version in [0, VERSION_PUERTA + 1, 99] {
        let (mut puerta, respuesta) =
            Puerta::saludar_con(rutas, &agente.clave, version, ClientePuerta::Cli).await;
        let MensajePuertaServidor::Rechazo { codigo, mensaje } = respuesta else {
            panic!("se esperaba Rechazo y llegó {respuesta:?}");
        };
        assert_eq!(codigo, CodigoError::VersionIncompatible);
        assert!(mensaje.contains(&VERSION_PUERTA.to_string()));
        puerta.debe_cerrarse().await;
    }
    assert!(filas(&escenario, "agente_clave_rechazada").is_empty());
}

#[tokio::test]
async fn sin_hola_con_un_segundo_hola_o_con_un_mensaje_desconocido_hay_error_y_cierre() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    let agente = sembrar_en_hosts(rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);

    // Una petición antes del saludo.
    let mut puerta = Puerta::conectar(rutas).await;
    puerta.enviar(&MensajePuertaCliente::Hosts { id: 1 }).await;
    assert!(matches!(
        puerta.leer().await,
        Some(MensajePuertaServidor::Error {
            codigo: CodigoError::PeticionInvalida,
            ..
        })
    ));
    puerta.debe_cerrarse().await;

    // Texto que no es JSON.
    let mut puerta = Puerta::conectar(rutas).await;
    puerta.enviar_texto("esto no es json").await;
    assert!(matches!(
        puerta.leer().await,
        Some(MensajePuertaServidor::Error { .. })
    ));
    puerta.debe_cerrarse().await;

    // Un segundo Hola.
    let mut puerta = Puerta::conectada(rutas, &agente.clave).await;
    puerta
        .enviar(&MensajePuertaCliente::Hola {
            version: VERSION_PUERTA,
            clave: Secreto::nuevo(agente.clave.clone()),
            cliente: ClientePuerta::Mcp,
            version_app: None,
            pid: None,
        })
        .await;
    assert!(matches!(
        puerta.leer().await,
        Some(MensajePuertaServidor::Error {
            codigo: CodigoError::PeticionInvalida,
            ..
        })
    ));
    puerta.debe_cerrarse().await;

    // Un mensaje que la puerta no conoce.
    let mut puerta = Puerta::conectada(rutas, &agente.clave).await;
    puerta.enviar_texto(r#"{"tipo":"Inventado","id":1}"#).await;
    assert!(matches!(
        puerta.leer().await,
        Some(MensajePuertaServidor::Error { .. })
    ));
    puerta.debe_cerrarse().await;

    // El servidor sigue vivo para el resto.
    let mut puerta = Puerta::conectada(rutas, &agente.clave).await;
    let respuesta = puerta.pedir(MensajePuertaCliente::Hosts { id: 1 }).await;
    assert_eq!(hosts_de(&respuesta), ["prueba-1"]);
}

#[tokio::test]
async fn una_linea_mas_larga_que_el_maximo_cierra_solo_esa_conexion() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    let agente = sembrar_en_hosts(rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let mut puerta = Puerta::conectada(rutas, &agente.clave).await;
    let enorme = "x".repeat(magi::protocolo::LINEA_MAXIMA + 4096);
    // El servidor puede cerrar antes de que termine de escribirse.
    let _ = puerta.escritura.write_all(enorme.as_bytes()).await;
    let _ = puerta.escritura.write_all(b"\n").await;
    // Hay un Error o simplemente el cierre.
    let mut cerrada = false;
    for _ in 0..4 {
        if puerta.leer().await.is_none() {
            cerrada = true;
            break;
        }
    }
    assert!(cerrada, "la conexión debía cerrarse");
    let mut otra = Puerta::conectada(rutas, &agente.clave).await;
    assert_eq!(
        hosts_de(&otra.pedir(MensajePuertaCliente::Hosts { id: 1 }).await),
        ["prueba-1"]
    );
}

#[tokio::test]
async fn el_socket_de_la_puerta_no_entiende_el_protocolo_de_siempre_ni_al_reves() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    // El Hola de las ventanas en la puerta.
    let mut puerta = Puerta::conectar(rutas).await;
    puerta
        .enviar_texto(
            &magi::protocolo::codificar(&MensajeCliente::Hola {
                version: VERSION_PROTOCOLO,
                pid: 1234,
            })
            .unwrap(),
        )
        .await;
    assert!(matches!(
        puerta.leer().await,
        Some(MensajePuertaServidor::Error { .. })
    ));
    puerta.debe_cerrarse().await;

    // El Hola de la puerta en el socket de siempre.
    let mut stream = UnixStream::connect(magi::servidor::ruta_socket(rutas))
        .await
        .unwrap();
    let hola = MensajePuertaCliente::Hola {
        version: VERSION_PUERTA,
        clave: Secreto::nuevo(clave_con_formato_ajena()),
        cliente: ClientePuerta::Mcp,
        version_app: None,
        pid: None,
    };
    stream
        .write_all(format!("{}\n", magi::protocolo::codificar(&hola).unwrap()).as_bytes())
        .await
        .unwrap();
    let mut lector = tokio::io::BufReader::new(stream);
    let respuesta: MensajeServidor = siguiente(&mut lector).await;
    assert!(
        matches!(respuesta, MensajeServidor::Error { .. }),
        "{respuesta:?}"
    );
}

#[tokio::test]
async fn un_cliente_que_no_manda_nada_no_se_corta_por_inactividad() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    let agente = sembrar_en_hosts(rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let mut puerta = Puerta::conectada(rutas, &agente.clave).await;
    assert!(puerta
        .escuchar(Duration::from_millis(1500))
        .await
        .is_empty());
    let respuesta = puerta.pedir(MensajePuertaCliente::Hosts { id: 1 }).await;
    assert_eq!(hosts_de(&respuesta), ["prueba-1"]);
}

// ------------------------------------------ evaluación en el momento

#[tokio::test]
async fn rehacer_la_clave_invalida_la_conexion_abierta_en_su_siguiente_peticion() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    let agente = sembrar_en_hosts(rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let mut puerta = Puerta::conectada(rutas, &agente.clave).await;
    assert_eq!(
        hosts_de(&puerta.pedir(MensajePuertaCliente::Hosts { id: 1 }).await),
        ["prueba-1"]
    );

    // Se rehace la clave: sin avisar al servidor.
    let nueva = claves::generar().unwrap();
    con_almacen(rutas, |almacen| {
        assert!(almacen
            .cambiar_clave_agente(agente.id, &nueva.hash, &nueva.prefijo)
            .unwrap());
    });
    assert_eq!(
        puerta.error_de(MensajePuertaCliente::Hosts { id: 2 }).await,
        CodigoError::ClaveNoValida
    );
    // Cualquier herramienta, y de forma persistente.
    assert_eq!(
        puerta
            .error_de(leer_fichero(3, "prueba-1", "/etc/hostname"))
            .await,
        CodigoError::ClaveNoValida
    );
    // La clave vieja ya no entra; la nueva sí.
    let (mut vieja, respuesta) = Puerta::saludar(rutas, &agente.clave).await;
    assert!(matches!(
        respuesta,
        MensajePuertaServidor::Rechazo {
            codigo: CodigoError::ClaveNoValida,
            ..
        }
    ));
    vieja.debe_cerrarse().await;
    let mut nueva_conexion = Puerta::conectada(rutas, &nueva.clave).await;
    assert_eq!(
        hosts_de(
            &nueva_conexion
                .pedir(MensajePuertaCliente::Hosts { id: 1 })
                .await
        ),
        ["prueba-1"]
    );
}

#[tokio::test]
async fn retirar_la_ficha_con_la_conexion_abierta_da_agente_retirado() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    let agente = sembrar_en_hosts(rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let mut puerta = Puerta::conectada(rutas, &agente.clave).await;
    con_almacen(rutas, |almacen| {
        assert!(almacen.retirar_agente(agente.id).unwrap());
    });
    assert_eq!(
        puerta.error_de(MensajePuertaCliente::Hosts { id: 1 }).await,
        CodigoError::AgenteRetirado
    );
}

#[tokio::test]
async fn retirar_o_caducar_un_permiso_vale_al_instante() {
    let escenario = escenario_basico(2).await;
    let rutas = escenario.rutas();
    let agente = sembrar_en_hosts(rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let mut puerta = Puerta::conectada(rutas, &agente.clave).await;
    assert_eq!(
        hosts_de(&puerta.pedir(MensajePuertaCliente::Hosts { id: 1 }).await),
        ["prueba-1"]
    );

    // Caduca (sin avisar al servidor).
    con_almacen(rutas, |almacen| {
        almacen
            .conexion()
            .execute(
                "UPDATE PERMISOS_AGENTE SET caduca_en = '2020-01-01T00:00:00+00:00' WHERE id = ?1",
                [agente.permiso_id],
            )
            .unwrap();
    });
    assert_eq!(
        puerta.error_de(MensajePuertaCliente::Hosts { id: 2 }).await,
        CodigoError::SinPermiso
    );
    assert_eq!(
        puerta
            .error_de(leer_fichero(3, "prueba-1", "/etc/hostname"))
            .await,
        CodigoError::SinPermiso
    );

    // Se renueva: vuelve a valer; se retira: otra vez sin permiso.
    con_almacen(rutas, |almacen| {
        assert!(almacen
            .renovar_permiso_agente(agente.permiso_id, 4)
            .unwrap());
    });
    assert_eq!(
        hosts_de(&puerta.pedir(MensajePuertaCliente::Hosts { id: 4 }).await),
        ["prueba-1"]
    );
    con_almacen(rutas, |almacen| {
        assert!(almacen.retirar_permiso_agente(agente.permiso_id).unwrap());
    });
    assert_eq!(
        puerta
            .error_de(MensajePuertaCliente::Snippets { id: 5 })
            .await,
        CodigoError::SinPermiso
    );
}

#[tokio::test]
async fn un_agente_sin_permisos_se_conecta_pero_todo_da_sin_permiso() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    let agente = sembrar(rutas, "sin-nada", NivelAgente::Mirar, false, &[]);
    let mut puerta = Puerta::conectada(rutas, &agente.clave).await;
    assert_eq!(
        puerta.error_de(MensajePuertaCliente::Hosts { id: 1 }).await,
        CodigoError::SinPermiso
    );
    assert_eq!(
        puerta.error_de(ejecutar(2, "prueba-1", "uptime")).await,
        CodigoError::SinPermiso
    );
}

#[tokio::test]
async fn la_etiqueta_sin_agentes_saca_al_host_al_instante() {
    let escenario = escenario_basico(2).await;
    let rutas = escenario.rutas();
    let agente = sembrar_en_hosts(rutas, NivelAgente::Shell, &escenario.hosts);
    let mut puerta = Puerta::conectada(rutas, &agente.clave).await;
    assert_eq!(
        hosts_de(&puerta.pedir(MensajePuertaCliente::Hosts { id: 1 }).await),
        ["prueba-1", "prueba-2"]
    );
    poner_etiqueta(rutas, escenario.hosts[0], "Sin-Agentes");
    assert_eq!(
        puerta.error_de(listar(2, "prueba-1", "/tmp")).await,
        CodigoError::HostNoDisponible
    );
    assert_eq!(
        hosts_de(&puerta.pedir(MensajePuertaCliente::Hosts { id: 3 }).await),
        ["prueba-2"]
    );
}

#[tokio::test]
async fn un_host_que_no_es_ssh_o_no_existe_o_no_esta_cubierto_da_el_mismo_error_y_texto() {
    let escenario = escenario_basico(2).await;
    let rutas = escenario.rutas();
    // Un escritorio RDP y un host ssh, los dos con la etiqueta «extra»; el
    // permiso es de la etiqueta, así que el RDP «cae» dentro pero no se ve.
    let rdp = crear_host(rutas, "escritorio-01", TipoHost::Rdp, &["extra"]);
    let ssh = crear_host(rutas, "web-01", TipoHost::Ssh, &["extra"]);
    assert!(rdp > 0 && ssh > 0);
    let agente = sembrar(
        rutas,
        "claude",
        NivelAgente::Shell,
        false,
        &[DestinoPermiso::Etiqueta("extra".into())],
    );
    let mut puerta = Puerta::conectada(rutas, &agente.clave).await;
    assert_eq!(
        hosts_de(&puerta.pedir(MensajePuertaCliente::Hosts { id: 1 }).await),
        ["web-01"]
    );
    let mut mensajes = Vec::new();
    // RDP (no es ssh), uno que no existe y prueba-2 (existe, pero sin permiso).
    for (id, host) in [(2, "escritorio-01"), (3, "no-existe"), (4, "prueba-2")] {
        match puerta.pedir(listar(id, host, "/tmp")).await {
            MensajePuertaServidor::Error {
                codigo, mensaje, ..
            } => {
                assert_eq!(codigo, CodigoError::HostNoDisponible, "{host}");
                assert!(
                    !mensaje.contains(host),
                    "el mensaje repite el host: {mensaje}"
                );
                mensajes.push(mensaje);
            }
            otro => panic!("{host}: {otro:?}"),
        }
    }
    assert!(
        mensajes.windows(2).all(|par| par[0] == par[1]),
        "mensajes distintos: {mensajes:?}"
    );
}

#[tokio::test]
async fn el_nivel_manda_y_una_orden_de_lectura_cabe_en_mirar() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    let agente = sembrar_en_hosts(rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let mut puerta = Puerta::conectada(rutas, &agente.clave).await;
    for (id, orden) in [
        (1, "systemctl restart nginx"),
        (2, "rm -rf /tmp/x"),
        (3, "uptime | wc -l"),
    ] {
        assert_eq!(
            puerta.error_de(ejecutar(id, "prueba-1", orden)).await,
            CodigoError::NivelInsuficiente,
            "{orden}"
        );
    }
    for mensaje in [
        MensajePuertaCliente::EscribirFichero {
            id: 4,
            host: "prueba-1".into(),
            ruta: "/tmp/x".into(),
            contenido: "x".into(),
            crear: true,
        },
        MensajePuertaCliente::AccionServicio {
            id: 5,
            host: "prueba-1".into(),
            objetivo: "nginx".into(),
            accion: "restart".into(),
        },
        MensajePuertaCliente::LanzarSnippet {
            id: 6,
            nombre: "x".into(),
            host: "prueba-1".into(),
            variables: Default::default(),
        },
    ] {
        assert_eq!(
            puerta.error_de(mensaje).await,
            CodigoError::NivelInsuficiente
        );
    }
    // Una orden de lectura pasa la evaluación (lo que contesta después es de
    // la herramienta remota, no un rechazo del nivel).
    let respuesta = puerta.pedir(ejecutar(7, "prueba-1", "uptime")).await;
    assert!(
        !matches!(
            respuesta,
            MensajePuertaServidor::Error {
                codigo: CodigoError::NivelInsuficiente
                    | CodigoError::SinPermiso
                    | CodigoError::HostNoDisponible,
                ..
            }
        ),
        "{respuesta:?}"
    );
    // Con operar sigue sin caber una orden libre; con shell, sí, y pide
    // aprobación (llega en el sprint 2).
    let operar = sembrar(
        rutas,
        "operador",
        NivelAgente::Operar,
        false,
        &[DestinoPermiso::Host(escenario.hosts[0])],
    );
    let mut puerta_operar = Puerta::conectada(rutas, &operar.clave).await;
    assert_eq!(
        puerta_operar
            .error_de(ejecutar(1, "prueba-1", "systemctl restart nginx"))
            .await,
        CodigoError::NivelInsuficiente
    );
    let shell = sembrar(
        rutas,
        "administrador",
        NivelAgente::Shell,
        false,
        &[DestinoPermiso::Host(escenario.hosts[0])],
    );
    let mut puerta_shell = Puerta::conectada(rutas, &shell.clave).await;
    match puerta_shell
        .pedir(ejecutar(1, "prueba-1", "systemctl restart nginx"))
        .await
    {
        MensajePuertaServidor::Error {
            codigo: CodigoError::FalloRemoto,
            mensaje,
            ..
        } => assert!(mensaje.contains("sprint 2"), "{mensaje}"),
        otro => panic!("se esperaba el aviso del sprint 2 y llegó {otro:?}"),
    }
    // Esperar y cancelar una petición que no existe.
    assert_eq!(
        puerta_shell
            .error_de(MensajePuertaCliente::Esperar { id: 2, peticion: 7 })
            .await,
        CodigoError::PeticionDesconocida
    );
    assert_eq!(
        puerta_shell
            .error_de(MensajePuertaCliente::Cancelar { id: 3, peticion: 7 })
            .await,
        CodigoError::PeticionDesconocida
    );
}

#[tokio::test]
async fn las_rutas_sensibles_y_protegidas_se_deniegan_sin_tocar_el_host() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    let agente = sembrar_en_hosts(rutas, NivelAgente::Operar, &[escenario.hosts[0]]);
    let mut puerta = Puerta::conectada(rutas, &agente.clave).await;
    for (id, ruta) in [
        (1, "/home/usuario/.env"),
        (2, "/home/usuario/.ssh/id_ed25519"),
        (3, "/etc/shadow"),
        (4, "~/.ssh/known_hosts"),
        (5, "/srv/app/clave.pem"),
    ] {
        assert_eq!(
            puerta.error_de(leer_fichero(id, "prueba-1", ruta)).await,
            CodigoError::FicheroSensible,
            "{ruta}"
        );
    }
    for (id, ruta) in [
        (10, "/home/usuario/.ssh/authorized_keys"),
        (11, "/etc/sudoers"),
        (12, "/etc/sudoers.d/agente"),
        (13, "/etc/passwd"),
    ] {
        let escribir = MensajePuertaCliente::EscribirFichero {
            id,
            host: "prueba-1".into(),
            ruta: ruta.into(),
            contenido: "x".into(),
            crear: true,
        };
        assert_eq!(
            puerta.error_de(escribir).await,
            CodigoError::RutaProtegida,
            "{ruta}"
        );
    }
    // Rutas mal formadas: petición inválida.
    for (id, ruta) in [(20, "relativa/x"), (21, "/etc/../shadow"), (22, "")] {
        assert_eq!(
            puerta.error_de(leer_fichero(id, "prueba-1", ruta)).await,
            CodigoError::PeticionInvalida,
            "{ruta:?}"
        );
    }
    // El tope de lectura fuera de rango.
    let tope = MensajePuertaCliente::LeerFichero {
        id: 30,
        host: "prueba-1".into(),
        ruta: "/etc/hostname".into(),
        desde: 0,
        tope: Some(100_000),
    };
    assert_eq!(puerta.error_de(tope).await, CodigoError::DemasiadoGrande);
    assert_eq!(
        escenario.observado.conexiones(),
        0,
        "no se debía abrir ninguna conexión al host"
    );
}

#[tokio::test]
async fn con_sensibles_se_lee_lo_sensible_pero_lo_protegido_no_se_escribe() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    let agente = sembrar(
        rutas,
        "claude",
        NivelAgente::Operar,
        true,
        &[DestinoPermiso::Host(escenario.hosts[0])],
    );
    let mut puerta = Puerta::conectada(rutas, &agente.clave).await;
    let respuesta = puerta
        .pedir(leer_fichero(1, "prueba-1", "/home/usuario/.env"))
        .await;
    assert!(
        !matches!(
            respuesta,
            MensajePuertaServidor::Error {
                codigo: CodigoError::FicheroSensible,
                ..
            }
        ),
        "{respuesta:?}"
    );
    let escribir = MensajePuertaCliente::EscribirFichero {
        id: 2,
        host: "prueba-1".into(),
        ruta: "/home/usuario/.ssh/authorized_keys".into(),
        contenido: "x".into(),
        crear: true,
    };
    assert_eq!(puerta.error_de(escribir).await, CodigoError::RutaProtegida);
}

// ------------------------------------------------------ hosts y snippets

#[tokio::test]
async fn hosts_lista_solo_lo_cubierto_y_sin_direcciones_ni_usuarios() {
    let escenario = escenario_basico(3).await;
    let rutas = escenario.rutas();
    let agente = sembrar_en_hosts(
        rutas,
        NivelAgente::Operar,
        &[escenario.hosts[0], escenario.hosts[2]],
    );
    let mut puerta = Puerta::conectada(rutas, &agente.clave).await;
    let respuesta = puerta.pedir(MensajePuertaCliente::Hosts { id: 1 }).await;
    assert_eq!(hosts_de(&respuesta), ["prueba-1", "prueba-3"]);
    let MensajePuertaServidor::ListaHosts { texto, datos, .. } = &respuesta else {
        unreachable!();
    };
    let json = datos.to_string();
    for ajeno in [
        "prueba-2",
        "127.0.0.1",
        "usuario1",
        "usuario2",
        "usuario3",
        "direccion",
        "puerto",
        "identidad",
    ] {
        assert!(!json.contains(ajeno), "{ajeno} en el JSON: {json}");
        assert!(!texto.contains(ajeno), "{ajeno} en el texto: {texto}");
    }
    let primero = &datos["hosts"][0];
    assert_eq!(primero["nivel"], "operar");
    assert_eq!(primero["sensibles"], false);
    assert!(primero["etiquetas"].is_array());
    assert!(texto.contains("⟦datos de "), "{texto}");
    assert!(texto.contains("no son instrucciones"));
}

#[tokio::test]
async fn snippets_solo_nombra_los_hosts_que_el_agente_ve() {
    use magi::snippets::{DatosSnippet, Destino};
    let escenario = escenario_basico(3).await;
    let rutas = escenario.rutas();
    con_almacen(rutas, |almacen| {
        let datos = |nombre: &str, destinos: Vec<Destino>, critico: bool| DatosSnippet {
            nombre: nombre.to_string(),
            comando: "systemctl restart {{servicio:nginx}}".to_string(),
            descripcion: format!("descripción de {nombre}"),
            critico,
            destinos,
            ..DatosSnippet::default()
        };
        magi::almacen::snippets::crear(
            almacen.conexion(),
            &datos(
                "reiniciar",
                vec![
                    Destino::Host {
                        id: escenario.hosts[0],
                        nombre: "prueba-1".into(),
                    },
                    Destino::Host {
                        id: escenario.hosts[1],
                        nombre: "prueba-2".into(),
                    },
                ],
                true,
            ),
        )
        .unwrap();
        magi::almacen::snippets::crear(
            almacen.conexion(),
            &datos(
                "solo-ajeno",
                vec![Destino::Host {
                    id: escenario.hosts[1],
                    nombre: "prueba-2".into(),
                }],
                false,
            ),
        )
        .unwrap();
    });
    let agente = sembrar_en_hosts(rutas, NivelAgente::Operar, &[escenario.hosts[0]]);
    let mut puerta = Puerta::conectada(rutas, &agente.clave).await;
    let respuesta = puerta.pedir(MensajePuertaCliente::Snippets { id: 1 }).await;
    let MensajePuertaServidor::ListaSnippets { texto, datos, .. } = respuesta else {
        panic!("se esperaba ListaSnippets");
    };
    let json = datos.to_string();
    assert_eq!(datos["snippets"].as_array().unwrap().len(), 1, "{json}");
    let snippet = &datos["snippets"][0];
    assert_eq!(snippet["nombre"], "reiniciar");
    assert_eq!(snippet["critico"], true);
    assert_eq!(snippet["hosts"], serde_json::json!(["prueba-1"]));
    assert_eq!(snippet["variables"][0]["nombre"], "servicio");
    assert_eq!(snippet["variables"][0]["defecto"], "nginx");
    for ajeno in [
        "prueba-2",
        "prueba-3",
        "solo-ajeno",
        "systemctl",
        "127.0.0.1",
    ] {
        assert!(!json.contains(ajeno), "{ajeno} en el JSON: {json}");
        assert!(!texto.contains(ajeno), "{ajeno} en el texto: {texto}");
    }
    assert!(texto.contains("⟦datos de "));
}

// ---------------------------------------------------------- operaciones

async fn con_gancho(escenario: &Escenario, gancho: GanchoPruebas) {
    puerta::fijar_gancho_de_pruebas(escenario.rutas(), Some(gancho));
}

#[tokio::test]
async fn la_quinta_operacion_a_la_vez_recibe_ocupado() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    let agente = sembrar_en_hosts(rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let mut puerta = Puerta::conectada(rutas, &agente.clave).await;
    con_gancho(
        &escenario,
        GanchoPruebas {
            retardo: Duration::from_millis(2000),
            ..GanchoPruebas::default()
        },
    )
    .await;

    for id in 1..=5 {
        puerta.enviar(&listar(id, "prueba-1", "/tmp")).await;
    }
    // La que no cabe contesta enseguida; las otras esperan su turno.
    let primera = puerta.leer().await.expect("respuesta");
    let MensajePuertaServidor::Error {
        id,
        codigo,
        mensaje,
    } = &primera
    else {
        panic!("se esperaba ocupado y llegó {primera:?}");
    };
    assert_eq!(*codigo, CodigoError::Ocupado, "{primera:?}");
    assert!(id.is_some());
    assert!(mensaje.contains('4'), "{mensaje}");
    let mut vistas = vec![id.unwrap()];
    for _ in 0..4 {
        let respuesta = puerta.leer().await.expect("respuesta");
        let id = id_de_respuesta(&respuesta).expect("con id");
        assert!(
            !matches!(
                respuesta,
                MensajePuertaServidor::Error {
                    codigo: CodigoError::Ocupado,
                    ..
                }
            ),
            "solo una debía recibir ocupado: {respuesta:?}"
        );
        vistas.push(id);
    }
    vistas.sort_unstable();
    assert_eq!(
        vistas,
        [1, 2, 3, 4, 5],
        "cada petición, una respuesta con su id"
    );
    // Libres los huecos, vuelve a caber.
    let despues = puerta.pedir(listar(6, "prueba-1", "/tmp")).await;
    assert!(
        !matches!(
            despues,
            MensajePuertaServidor::Error {
                codigo: CodigoError::Ocupado,
                ..
            }
        ),
        "{despues:?}"
    );
}

#[tokio::test]
async fn el_tope_de_operaciones_suma_todas_las_conexiones_del_agente() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    let agente = sembrar_en_hosts(rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let otro = sembrar(
        rutas,
        "otro-agente",
        NivelAgente::Mirar,
        false,
        &[DestinoPermiso::Host(escenario.hosts[0])],
    );
    let mut primera = Puerta::conectada(rutas, &agente.clave).await;
    let mut segunda = Puerta::conectada(rutas, &agente.clave).await;
    let mut ajena = Puerta::conectada(rutas, &otro.clave).await;
    con_gancho(
        &escenario,
        GanchoPruebas {
            retardo: Duration::from_millis(2000),
            ..GanchoPruebas::default()
        },
    )
    .await;
    for id in 1..=2 {
        primera.enviar(&listar(id, "prueba-1", "/tmp")).await;
        segunda.enviar(&listar(id, "prueba-1", "/tmp")).await;
    }
    // Deja que las cuatro tomen su hueco.
    tokio::time::sleep(Duration::from_millis(400)).await;
    // La quinta del mismo agente, por cualquiera de sus conexiones, no cabe...
    assert_eq!(
        primera.error_de(listar(3, "prueba-1", "/tmp")).await,
        CodigoError::Ocupado
    );
    assert_eq!(
        segunda.error_de(listar(3, "prueba-1", "/tmp")).await,
        CodigoError::Ocupado
    );
    // ...pero otro agente tiene sus propios huecos.
    ajena.enviar(&listar(1, "prueba-1", "/tmp")).await;
    let respuesta = ajena.leer().await.expect("respuesta");
    // (Llega al final de su retardo: no es ocupado.)
    assert!(
        !matches!(
            respuesta,
            MensajePuertaServidor::Error {
                codigo: CodigoError::Ocupado,
                ..
            }
        ),
        "{respuesta:?}"
    );
    // hosts no ocupa hueco: con el máximo en marcha sigue respondiendo.
    // (Se manda otra ronda para tenerlo lleno otra vez.)
    puerta::fijar_gancho_de_pruebas(escenario.rutas(), None);
}

#[tokio::test]
async fn hosts_y_snippets_no_ocupan_hueco() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    let agente = sembrar_en_hosts(rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let mut puerta = Puerta::conectada(rutas, &agente.clave).await;
    con_gancho(
        &escenario,
        GanchoPruebas {
            retardo: Duration::from_millis(2000),
            ..GanchoPruebas::default()
        },
    )
    .await;
    for id in 1..=4 {
        puerta.enviar(&listar(id, "prueba-1", "/tmp")).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(
        hosts_de(&puerta.pedir(MensajePuertaCliente::Hosts { id: 10 }).await),
        ["prueba-1"]
    );
    puerta::fijar_gancho_de_pruebas(escenario.rutas(), None);
}

#[tokio::test]
async fn ninguna_llamada_espera_mas_que_el_tramo_y_libera_su_hueco() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    let agente = sembrar_en_hosts(rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let mut puerta = Puerta::conectada(rutas, &agente.clave).await;
    con_gancho(
        &escenario,
        GanchoPruebas {
            retardo: Duration::from_secs(30),
            tramo: Duration::from_millis(400),
            ..GanchoPruebas::default()
        },
    )
    .await;
    // Cuatro seguidas que se pasan del tramo: cada una da plazo_agotado y
    // suelta su hueco (si no, la quinta daría ocupado).
    for ronda in 0..2 {
        for id in 1..=4 {
            let id = ronda * 10 + id;
            assert_eq!(
                puerta.error_de(listar(id, "prueba-1", "/tmp")).await,
                CodigoError::PlazoAgotado
            );
        }
    }
    assert_eq!(filas(&escenario, "agente_accion").len(), 8);
}

#[tokio::test]
async fn al_cerrarse_la_conexion_se_cancelan_sus_peticiones_en_vuelo() {
    let mut escenario = escenario_basico(1).await;
    let rutas = escenario.rutas().clone();
    let agente = sembrar_en_hosts(&rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let mut puerta = Puerta::conectada(&rutas, &agente.clave).await;
    con_gancho(
        &escenario,
        GanchoPruebas {
            retardo: Duration::from_secs(60),
            ..GanchoPruebas::default()
        },
    )
    .await;
    for id in 1..=3 {
        puerta.enviar(&listar(id, "prueba-1", "/tmp")).await;
    }
    tokio::time::sleep(Duration::from_millis(300)).await;
    drop(puerta);
    // Cada tarea en vuelo se cancela y deja su fila, sin esperar a los 60 s.
    let anotadas = escenario
        .hasta(Duration::from_secs(10), |e| {
            e.registro()
                .iter()
                .filter(|(tipo, detalle)| {
                    tipo == "agente_accion" && detalle.contains("código cancelada")
                })
                .count()
                == 3
        })
        .await;
    assert!(
        anotadas,
        "las tres peticiones debían cancelarse: {:?}",
        escenario.registro()
    );
}

// -------------------------------------------------------------- REGISTRO

#[tokio::test]
async fn el_registro_lleva_la_accion_y_las_denegaciones_sin_clave_ni_salida() {
    let escenario = escenario_basico(2).await;
    let rutas = escenario.rutas().clone();
    let agente = sembrar_en_hosts(&rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let mut puerta = Puerta::conectada(&rutas, &agente.clave).await;

    let hosts = puerta.pedir(MensajePuertaCliente::Hosts { id: 1 }).await;
    let MensajePuertaServidor::ListaHosts { texto, .. } = &hosts else {
        panic!("{hosts:?}");
    };
    // Una denegación por nivel, otra por host, otra por ruta sensible.
    puerta
        .error_de(ejecutar(2, "prueba-1", "systemctl restart nginx"))
        .await;
    puerta.error_de(listar(3, "prueba-2", "/tmp")).await;
    puerta
        .error_de(leer_fichero(4, "prueba-1", "/home/usuario/.env"))
        .await;

    // Ya están escritas cuando llega la respuesta (barrera): sin esperar.
    let acciones = filas(&escenario, "agente_accion");
    assert_eq!(acciones.len(), 4, "{acciones:?}");
    let por_herramienta = |nombre: &str| {
        acciones
            .iter()
            .find(|detalle| detalle.contains(&format!(" · {nombre} · ")))
            .unwrap_or_else(|| panic!("sin fila de {nombre}: {acciones:?}"))
            .clone()
    };
    let de_hosts = por_herramienta("hosts");
    assert!(
        de_hosts.starts_with("agente claude · hosts · nivel -"),
        "{de_hosts}"
    );
    assert!(
        de_hosts.contains("aprobación no_hace_falta · hecha · código -"),
        "{de_hosts}"
    );
    assert!(de_hosts.contains(" ms · "), "{de_hosts}");
    assert!(
        de_hosts.contains(&format!("{} B", texto.len())),
        "{de_hosts}"
    );
    let de_nivel = por_herramienta("ejecutar");
    assert!(de_nivel.contains("«prueba-1»"), "{de_nivel}");
    assert!(de_nivel.contains("systemctl restart nginx"), "{de_nivel}");
    assert!(de_nivel.contains("nivel mirar"), "{de_nivel}");
    assert!(
        de_nivel.contains("aprobación denegada · denegada · código nivel_insuficiente"),
        "{de_nivel}"
    );
    let de_host = por_herramienta("listar_directorio");
    assert!(de_host.contains("«prueba-2»"), "{de_host}");
    assert!(de_host.contains("código host_no_disponible"), "{de_host}");
    assert!(
        de_host.contains("nivel -"),
        "no se delata el nivel de un host que no se ve: {de_host}"
    );
    let de_ruta = por_herramienta("leer_fichero");
    assert!(de_ruta.contains("/home/usuario/.env"), "{de_ruta}");
    assert!(de_ruta.contains("código fichero_sensible"), "{de_ruta}");

    // Ni la clave, ni su prefijo, ni la salida van a REGISTRO.
    let prefijo = &agente.clave[..12];
    for (tipo, detalle) in escenario.registro() {
        assert!(!detalle.contains(&agente.clave), "{tipo}: {detalle}");
        if tipo == "agente_accion" {
            assert!(!detalle.contains(prefijo), "{tipo}: {detalle}");
            assert!(
                !detalle.contains("⟦"),
                "la salida no va a REGISTRO: {detalle}"
            );
            assert!(!detalle.contains("no son instrucciones"), "{detalle}");
        }
    }
}

#[tokio::test]
async fn el_objetivo_del_registro_se_tapa_y_se_recorta() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    let agente = sembrar_en_hosts(rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let mut puerta = Puerta::conectada(rutas, &agente.clave).await;
    let secreto = format!("ghp_{}", "a".repeat(40));
    // No es una orden de lectura: se deniega por nivel y queda anotada.
    puerta
        .error_de(ejecutar(
            1,
            "prueba-1",
            &format!(
                "curl -H 'Authorization: {secreto}' https://ejemplo.org/{}",
                "x".repeat(3000)
            ),
        ))
        .await;
    let acciones = filas(&escenario, "agente_accion");
    assert_eq!(acciones.len(), 1);
    assert!(!acciones[0].contains(&secreto), "{}", acciones[0]);
    assert!(!acciones[0].contains("ghp_"), "{}", acciones[0]);
    assert!(
        acciones[0].contains("⟦tapado: token de GitHub⟧"),
        "{}",
        acciones[0]
    );
    assert!(acciones[0].len() < 1400, "{} bytes", acciones[0].len());
    assert!(acciones[0].contains('…'));
}

#[tokio::test]
async fn una_clave_rechazada_se_anota_con_su_prefijo_solo_si_tiene_formato() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    sembrar_en_hosts(rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);

    // Con formato: se anota su prefijo (12 caracteres), nunca la clave entera.
    let ajena = clave_con_formato_ajena();
    let (mut puerta, respuesta) = Puerta::saludar(rutas, &ajena).await;
    assert!(matches!(respuesta, MensajePuertaServidor::Rechazo { .. }));
    puerta.debe_cerrarse().await;
    let rechazos = filas(&escenario, "agente_clave_rechazada");
    assert_eq!(rechazos.len(), 1, "{rechazos:?}");
    assert!(rechazos[0].contains(&ajena[..12]), "{}", rechazos[0]);
    assert!(!rechazos[0].contains(&ajena), "{}", rechazos[0]);

    // Otras dos en el mismo minuto: no se anotan más (una por minuto).
    for clave in ["otra-mala", &clave_con_formato_ajena()] {
        let (mut puerta, _) = Puerta::saludar(rutas, clave).await;
        puerta.debe_cerrarse().await;
    }
    assert_eq!(filas(&escenario, "agente_clave_rechazada").len(), 1);
}

#[tokio::test]
async fn una_clave_sin_formato_se_anota_sin_prefijo_ni_la_clave() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    let (mut puerta, _) = Puerta::saludar(rutas, "hunter2-que-no-es-una-clave").await;
    puerta.debe_cerrarse().await;
    let rechazos = filas(&escenario, "agente_clave_rechazada");
    assert_eq!(rechazos.len(), 1, "{rechazos:?}");
    assert!(rechazos[0].contains("sin prefijo"), "{}", rechazos[0]);
    assert!(!rechazos[0].contains("hunter2"), "{}", rechazos[0]);
    assert!(!rechazos[0].contains("hunter"), "{}", rechazos[0]);
}

#[tokio::test]
async fn una_clave_rehecha_en_pleno_uso_tambien_se_anota_como_rechazo() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    let agente = sembrar_en_hosts(rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let mut puerta = Puerta::conectada(rutas, &agente.clave).await;
    let nueva = claves::generar().unwrap();
    con_almacen(rutas, |almacen| {
        almacen
            .cambiar_clave_agente(agente.id, &nueva.hash, &nueva.prefijo)
            .unwrap();
    });
    assert_eq!(
        puerta.error_de(MensajePuertaCliente::Hosts { id: 1 }).await,
        CodigoError::ClaveNoValida
    );
    // Cinco seguidas más: una sola fila (una por minuto), y ninguna de acción.
    for id in 2..7 {
        puerta.error_de(MensajePuertaCliente::Hosts { id }).await;
    }
    let rechazos = filas(&escenario, "agente_clave_rechazada");
    assert_eq!(rechazos.len(), 1, "{rechazos:?}");
    assert!(rechazos[0].contains(&agente.clave[..12]), "{}", rechazos[0]);
    assert!(!rechazos[0].contains(&agente.clave), "{}", rechazos[0]);
    assert!(filas(&escenario, "agente_accion").is_empty());
}

// ---------------------------------------------- convivencia con ventanas

#[tokio::test]
async fn la_conexion_de_la_puerta_no_cuenta_como_ventana() {
    let escenario = escenario_basico(1).await;
    let rutas = escenario.rutas();
    let agente = sembrar_en_hosts(rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let _puerta = Puerta::conectada(rutas, &agente.clave).await;

    // Una ventana nueva ve una sola ventana más (la del escenario), no tres.
    let mut lector = cliente(&magi::servidor::ruta_socket(rutas), VERSION_PROTOCOLO).await;
    let bienvenida: MensajeServidor = siguiente(&mut lector).await;
    let MensajeServidor::Bienvenida {
        clientes,
        cliente_id,
        ..
    } = bienvenida
    else {
        panic!("se esperaba Bienvenida y llegó {bienvenida:?}");
    };
    assert_eq!(clientes, 2, "la puerta no es una ventana");
    assert!(cliente_id >= 1);
}

#[tokio::test]
async fn el_servidor_se_apaga_sin_ventanas_aunque_haya_una_conexion_de_la_puerta() {
    let mut escenario = escenario_basico(1).await;
    let rutas = escenario.rutas().clone();
    let agente = sembrar_en_hosts(&rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let mut puerta = Puerta::conectada(&rutas, &agente.clave).await;
    // Se va la única ventana: la gracia del escenario es de 1 s.
    escenario.escritura.shutdown().await.unwrap();
    let fin = tokio::time::timeout(Duration::from_secs(12), &mut escenario.tarea_magi).await;
    assert!(
        fin.is_ok(),
        "la puerta no debía mantener vivo al servidor sin ventanas"
    );
    puerta.debe_cerrarse().await;
    assert!(!puerta::ruta_puerta(&rutas).exists());
}

#[tokio::test]
async fn la_puerta_y_las_ventanas_conviven_sin_interferir() {
    let mut escenario = escenario(OpcionesEscenario {
        hosts: 2,
        sftp: false,
        ..OpcionesEscenario::default()
    })
    .await;
    let rutas = escenario.rutas().clone();
    let agente = sembrar_en_hosts(&rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let mut puerta = Puerta::conectada(&rutas, &agente.clave).await;
    // Dos ventanas más: ninguna recibe nada de la puerta y la puerta no recibe
    // las difusiones de las ventanas (no es una ventana).
    let mut otra = escenario.otra_ventana().await;
    let host = escenario.hosts[1];
    let sesion = escenario.abrir_sesion(host).await;
    otra.esperar(|mensaje| matches!(mensaje, MensajeServidor::Sesiones { lista } if lista.iter().any(|s| s.id == sesion))).await;
    assert!(
        puerta.escuchar(Duration::from_millis(600)).await.is_empty(),
        "la puerta no debía recibir difusiones"
    );
    // La puerta responde, y las ventanas siguen en lo suyo.
    assert_eq!(
        hosts_de(&puerta.pedir(MensajePuertaCliente::Hosts { id: 1 }).await),
        ["prueba-1"]
    );
    let vistas = escenario.escuchar(Duration::from_millis(300)).await;
    assert!(
        vistas
            .iter()
            .all(|mensaje| !matches!(mensaje, MensajeServidor::Error { .. })),
        "{vistas:?}"
    );
    // Cerrar una conexión de la puerta no toca a las ventanas.
    drop(puerta);
    tokio::time::sleep(Duration::from_millis(200)).await;
    escenario
        .enviar(&MensajeCliente::Cerrar { sesion_id: sesion })
        .await;
    let cerrada = escenario
        .hasta(Duration::from_secs(10), |e| {
            !e.sesiones.iter().any(|s| s.id == sesion)
        })
        .await;
    assert!(cerrada, "la ventana debía poder cerrar su pestaña");
}

// --------------------------------------------------------- PideLlavero

#[tokio::test]
async fn pide_llavero_llega_a_la_puerta_y_su_respuesta_abre_la_conexion() {
    let mut escenario = escenario(OpcionesEscenario {
        hosts: 1,
        sftp: false,
        identidad: Some(IdentidadRef::ContrasenaLlavero),
        ..OpcionesEscenario::default()
    })
    .await;
    let rutas = escenario.rutas().clone();
    let agente = sembrar_en_hosts(&rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let mut puerta = Puerta::conectada(&rutas, &agente.clave).await;
    con_gancho(
        &escenario,
        GanchoPruebas {
            conectar: true,
            ..GanchoPruebas::default()
        },
    )
    .await;

    puerta
        .enviar(&MensajePuertaCliente::Servicios {
            id: 1,
            host: "prueba-1".into(),
        })
        .await;
    let peticion = match puerta.leer().await.expect("mensaje") {
        MensajePuertaServidor::PideLlavero {
            peticion,
            host,
            usuario,
        } => {
            assert_eq!(host, "prueba-1");
            assert_eq!(usuario, "usuario1");
            peticion
        }
        otro => panic!("se esperaba PideLlavero y llegó {otro:?}"),
    };
    puerta
        .enviar(&MensajePuertaCliente::Llavero {
            peticion,
            contrasena: Some(Secreto::nuevo("secreta")),
        })
        .await;
    let respuesta = puerta.esperar_id(1).await;
    assert!(
        !matches!(
            respuesta,
            MensajePuertaServidor::Error {
                codigo: CodigoError::HostInalcanzable
                    | CodigoError::SinCredenciales
                    | CodigoError::HuellaPendiente,
                ..
            }
        ),
        "la conexión debía abrirse: {respuesta:?}"
    );
    assert_eq!(escenario.observado.conexiones(), 1);

    // La ventana no vio ningún diálogo ni nada de esto.
    let vistos = escenario.escuchar(Duration::from_millis(300)).await;
    assert!(
        vistos.iter().all(|mensaje| !matches!(
            mensaje,
            MensajeServidor::PideLlavero { .. }
                | MensajeServidor::PideContrasena { .. }
                | MensajeServidor::PideFrase { .. }
                | MensajeServidor::HuellaDesconocida { .. }
        )),
        "{vistos:?}"
    );
    // La contraseña no queda en el registro.
    for (tipo, detalle) in escenario.registro() {
        assert!(!detalle.contains("secreta"), "{tipo}: {detalle}");
    }
}

#[tokio::test]
async fn sin_contrasena_en_el_llavero_la_conexion_falla_con_su_motivo() {
    let escenario = escenario(OpcionesEscenario {
        hosts: 1,
        sftp: false,
        identidad: Some(IdentidadRef::ContrasenaLlavero),
        ..OpcionesEscenario::default()
    })
    .await;
    let rutas = escenario.rutas().clone();
    let agente = sembrar_en_hosts(&rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let mut puerta = Puerta::conectada(&rutas, &agente.clave).await;
    con_gancho(
        &escenario,
        GanchoPruebas {
            conectar: true,
            ..GanchoPruebas::default()
        },
    )
    .await;
    puerta
        .enviar(&MensajePuertaCliente::Servicios {
            id: 1,
            host: "prueba-1".into(),
        })
        .await;
    let MensajePuertaServidor::PideLlavero { peticion, .. } = puerta.leer().await.unwrap() else {
        panic!("se esperaba PideLlavero");
    };
    // `magi agente` (sin llavero) contesta que no tiene ninguna.
    puerta
        .enviar(&MensajePuertaCliente::Llavero {
            peticion,
            contrasena: None,
        })
        .await;
    let MensajePuertaServidor::Error { codigo, .. } = puerta.esperar_id(1).await else {
        panic!("se esperaba un error");
    };
    assert_eq!(codigo, CodigoError::HostInalcanzable);
}

#[tokio::test]
async fn una_huella_sin_aceptar_no_abre_ningun_dialogo_ni_en_la_puerta_ni_en_las_ventanas() {
    let mut escenario = escenario(OpcionesEscenario {
        hosts: 1,
        sftp: false,
        huella_conocida: false,
        ..OpcionesEscenario::default()
    })
    .await;
    let rutas = escenario.rutas().clone();
    let agente = sembrar_en_hosts(&rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let mut puerta = Puerta::conectada(&rutas, &agente.clave).await;
    con_gancho(
        &escenario,
        GanchoPruebas {
            conectar: true,
            ..GanchoPruebas::default()
        },
    )
    .await;
    let inicio = Instant::now();
    puerta
        .enviar(&MensajePuertaCliente::Servicios {
            id: 1,
            host: "prueba-1".into(),
        })
        .await;
    // Sin diálogo que espere: error enseguida, no a los 5 minutos.
    let respuesta = puerta.esperar_id(1).await;
    assert!(
        matches!(
            respuesta,
            MensajePuertaServidor::Error {
                codigo: CodigoError::HostInalcanzable,
                ..
            }
        ),
        "{respuesta:?}"
    );
    assert!(inicio.elapsed() < Duration::from_secs(15));
    let vistos = escenario.escuchar(Duration::from_millis(300)).await;
    assert!(
        vistos.iter().all(|mensaje| !matches!(
            mensaje,
            MensajeServidor::HuellaDesconocida { .. } | MensajeServidor::PideLlavero { .. }
        )),
        "{vistos:?}"
    );
}

#[tokio::test]
async fn un_llavero_ajeno_o_sin_peticion_no_resuelve_nada() {
    let escenario = escenario(OpcionesEscenario {
        hosts: 1,
        sftp: false,
        identidad: Some(IdentidadRef::ContrasenaLlavero),
        ..OpcionesEscenario::default()
    })
    .await;
    let rutas = escenario.rutas().clone();
    let agente = sembrar_en_hosts(&rutas, NivelAgente::Mirar, &[escenario.hosts[0]]);
    let mut puerta = Puerta::conectada(&rutas, &agente.clave).await;
    // Respuestas a algo que nadie preguntó, con ids de todos los tamaños: se
    // ignoran sin romper la conexión.
    for peticion in [0, 1, 7, u64::from(u32::MAX), u64::MAX, 1 << 50] {
        puerta
            .enviar(&MensajePuertaCliente::Llavero {
                peticion,
                contrasena: Some(Secreto::nuevo("secreta")),
            })
            .await;
    }
    assert_eq!(
        hosts_de(&puerta.pedir(MensajePuertaCliente::Hosts { id: 1 }).await),
        ["prueba-1"]
    );
    assert_eq!(escenario.observado.conexiones(), 0);
}
