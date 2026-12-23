//! Prueba de extremo a extremo de las sesiones persistentes del móvil (Fase
//! 27) contra el servidor SSH de pruebas y tmux real, sin red externa.

mod comun;

use std::time::Duration;

use magi_movil::api::{DestinoPersistenteMovil, ModoAbrirPersistenteMovil};
use magi_nucleo::modelo::DatosHost;

use comun::servidor_pruebas::{arrancar, PuertosPrueba};
use comun::{crear_host, PruebaNucleo};

/// `TMUX_TMPDIR` es del proceso: las pruebas con tmux real van de una en una.
static TMUX_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn datos_host(nombre: &str, puerto: u16) -> DatosHost {
    DatosHost {
        nombre: nombre.to_string(),
        direccion: "127.0.0.1".to_string(),
        puerto,
        usuario: Some("usuario".to_string()),
        ..DatosHost::default()
    }
}

async fn esperar<F>(mut condicion: F, mensaje: &str)
where
    F: FnMut() -> bool,
{
    let limite = tokio::time::Instant::now() + Duration::from_secs(20);
    while tokio::time::Instant::now() < limite {
        if condicion() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{mensaje}");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn crear_enganchar_pausar_volver_y_terminar_con_tmux_real() {
    let _guardia = TMUX_LOCK.lock().await;
    let temporal_tmux = tempfile::tempdir().expect("TMUX_TMPDIR de la prueba");
    std::env::set_var("TMUX_TMPDIR", temporal_tmux.path());
    let servidor = arrancar(PuertosPrueba::efimeros()).await;
    let mut prueba = PruebaNucleo::nueva(&[servidor.linea_known_hosts()]);
    let (_id, host_uuid) = crear_host(&prueba, datos_host("db-01", servidor.puertos.ssh));
    prueba.arrancar();
    let nucleo = prueba.nucleo().clone();

    // Crear una sesión persistente con un comando que termina al cabo de un
    // rato, para que quede viva con el shell de la envoltura.
    let abierta = nucleo
        .abrir_persistente(
            DestinoPersistenteMovil {
                host: host_uuid.clone(),
                servidor: "magi".to_string(),
                nombre: "api".to_string(),
                uuid: None,
            },
            ModoAbrirPersistenteMovil {
                modo: "crear".to_string(),
                carpeta: None,
                comando: Some("printf 'hola desde api\\n'; sleep 30".to_string()),
                comando_reanudar: None,
                nota: Some("prueba".to_string()),
            },
        )
        .await
        .expect("abrir persistente");
    let pestana = abierta.pestana.expect("pestaña creada");
    assert!(abierta.fallida.is_none());
    assert!(prueba.oyente().sesiones().iter().any(|s| s.id == pestana));

    // La ficha queda guardada y la lista local la ofrece.
    let lista = nucleo.sesiones_persistentes().expect("lista");
    assert!(lista.fichas.iter().any(|f| f.nombre == "api"), "{lista:?}");
    assert_eq!(lista.fichas[0].carpeta, None);
    assert_eq!(lista.fichas[0].nota.as_deref(), Some("prueba"));
    let uuid_ficha = lista.fichas[0].uuid.clone().expect("uuid de la ficha");

    // El atajo reciente usa usada_en y la ficha está guardada.
    let recientes = nucleo.sesiones_recientes(4).expect("recientes");
    assert!(recientes.iter().any(|r| r.uuid == uuid_ficha));

    // Pausar en segundo plano: se cierra el canal, pero la sesión de tmux sigue.
    let pausadas = nucleo.soltar_en_segundo_plano().expect("soltar");
    assert_eq!(pausadas, 1);
    esperar(
        || {
            prueba
                .oyente()
                .sesiones()
                .iter()
                .any(|s| s.id == pestana && s.estado == magi_movil::api::EstadoSesion::EnPausa)
        },
        "la pestaña queda en pausa",
    )
    .await;
    let salida = std::process::Command::new("tmux")
        .args([
            "-L",
            "magi",
            "-f",
            "/dev/null",
            "list-sessions",
            "-F",
            "#{session_name}:#{session_attached}",
        ])
        .env("TMUX_TMPDIR", temporal_tmux.path())
        .output()
        .expect("tmux list");
    let texto = String::from_utf8_lossy(&salida.stdout);
    assert!(
        texto.contains("api:0"),
        "la sesión sigue viva sin clientes: {texto:?}"
    );

    // Volver: se engancha sola si nadie la tiene.
    nucleo.volver_de_segundo_plano().await.expect("volver");
    esperar(
        || {
            prueba
                .oyente()
                .sesiones()
                .iter()
                .any(|s| s.id == pestana && s.estado == magi_movil::api::EstadoSesion::Abierta)
        },
        "la pestaña vuelve a estar abierta",
    )
    .await;

    // Terminar la sesión en el host: la pestaña se cierra y la ficha queda
    // terminada en la lista.
    let terminada = nucleo
        .terminar_sesion(host_uuid.clone(), "api".to_string(), "magi".to_string())
        .await
        .expect("terminar");
    assert!(terminada);
    esperar(
        || !prueba.oyente().sesiones().iter().any(|s| s.id == pestana),
        "la pestaña se cierra al terminar la sesión",
    )
    .await;
    nucleo
        .consultar_sesiones(Some(host_uuid.clone()))
        .await
        .expect("consulta");
    let lista = nucleo.sesiones_persistentes().expect("lista final");
    let ficha = lista
        .fichas
        .iter()
        .find(|f| f.uuid.as_deref() == Some(uuid_ficha.as_str()))
        .expect("ficha");
    assert_eq!(ficha.estado, "terminada");
    let _ = std::process::Command::new("tmux")
        .args(["-L", "magi", "-f", "/dev/null", "kill-server"])
        .env("TMUX_TMPDIR", temporal_tmux.path())
        .output();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn avisos_push_resuelven_local_y_prueban_contra_http_local() {
    use std::io::{Read as _, Write as _};
    let _guardia = TMUX_LOCK.lock().await;
    use std::sync::{Arc, Mutex};

    let temporal_tmux = tempfile::tempdir().expect("TMUX_TMPDIR de la prueba");
    std::env::set_var("TMUX_TMPDIR", temporal_tmux.path());
    let recibidos: Arc<Mutex<Vec<String>>> = Arc::new(Mutex::new(Vec::new()));
    let recibidos_srv = recibidos.clone();
    let oyente = std::net::TcpListener::bind("127.0.0.1:0").expect("HTTP local");
    let puerto_http = oyente.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for conexion in oyente.incoming().flatten() {
            let mut conexion = conexion;
            let mut datos = Vec::new();
            let mut buf = [0u8; 1024];
            let _ = conexion.set_read_timeout(Some(Duration::from_secs(2)));
            while let Ok(n) = conexion.read(&mut buf) {
                if n == 0 {
                    break;
                }
                datos.extend_from_slice(&buf[..n]);
                if datos.windows(4).any(|v| v == b"\r\n\r\n") {
                    let texto = String::from_utf8_lossy(&datos).to_string();
                    if let Some(largo) = texto
                        .lines()
                        .find_map(|l| l.strip_prefix("Content-Length: "))
                        .and_then(|v| v.trim().parse::<usize>().ok())
                    {
                        if let Some(pos) = datos.windows(4).position(|v| v == b"\r\n\r\n") {
                            let cabecera = pos + 4;
                            if datos.len() >= cabecera + largo {
                                let cuerpo =
                                    String::from_utf8_lossy(&datos[cabecera..cabecera + largo])
                                        .trim()
                                        .to_string();
                                recibidos_srv.lock().unwrap().push(cuerpo);
                                break;
                            }
                        }
                    }
                }
            }
            let _ = conexion
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok");
        }
    });

    let servidor = arrancar(PuertosPrueba::efimeros()).await;
    let mut prueba = PruebaNucleo::nueva(&[servidor.linea_known_hosts()]);
    let (host_id, host_uuid) = crear_host(&prueba, datos_host("db-01", servidor.puertos.ssh));
    let uuid_ficha = prueba.preparar_bd(|almacen| {
        let id = almacen
            .crear_ficha(
                host_id,
                &magi_nucleo::sesiones_persistentes::DatosFicha {
                    nombre: "api".to_string(),
                    carpeta: None,
                    comando: None,
                    comando_reanudar: None,
                    nota: None,
                    origen: magi_nucleo::sesiones_persistentes::OrigenFicha::Manual,
                    creada_por: "pruebas".to_string(),
                },
            )
            .expect("ficha");
        almacen.obtener_ficha(id).expect("leer ficha").unwrap().uuid
    });
    prueba.arrancar();
    let nucleo = prueba.nucleo().clone();

    let direccion = format!("http://127.0.0.1:{puerto_http}/magi/test");
    nucleo
        .fijar_aviso_push(Some(direccion.clone()))
        .expect("fijar aviso");
    assert_eq!(nucleo.aviso_push().expect("aviso"), Some(direccion));

    // Un aviso de la ficha se resuelve con la base local, sin red.
    let resuelto = nucleo
        .resolver_aviso(format!("magi1 a {uuid_ficha} 1790000000"))
        .expect("resolver");
    assert_eq!(resuelto.tipo, "atencion");
    assert_eq!(resuelto.nombre.as_deref(), Some("api"));
    assert_eq!(resuelto.host_nombre.as_deref(), Some("db-01"));
    assert_eq!(resuelto.texto.as_deref(), Some("pide atención"));
    assert_eq!(resuelto.hora, 1790000000);
    // Repetido exacto: se descarta en la memoria del núcleo.
    assert!(nucleo
        .resolver_aviso(format!("magi1 a {uuid_ficha} 1790000000"))
        .is_none());
    // Ficha desconocida: se dice sin inventar nombre ni host.
    let desconocida = nucleo
        .resolver_aviso("magi1 f 00000000-0000-4000-8000-000000000000 1790000001 3".to_string())
        .expect("desconocida");
    assert_eq!(desconocida.tipo, "desconocida");
    assert!(desconocida.nombre.is_none());
    assert!(desconocida.texto.is_none());

    // Probar avisos contra el servidor HTTP local: el host manda el código y
    // `curl` recibe HTTP 200.
    let prueba = nucleo
        .probar_aviso(host_uuid.clone(), "deadbeef".to_string())
        .await
        .expect("probar aviso");
    assert!(prueba.curl, "{prueba:?}");
    assert_eq!(prueba.codigo_http, Some(200), "{prueba:?}");
    assert!(prueba.error.is_none(), "{prueba:?}");
    let cuerpo = recibidos.lock().unwrap().join("\n");
    assert!(cuerpo.starts_with("magi1 p deadbeef "), "{cuerpo:?}");

    // Apagar quita la dirección y los avisos dejan de resolverse.
    nucleo.fijar_aviso_push(None).expect("apagar");
    assert_eq!(nucleo.aviso_push().expect("apagado"), None);
    assert!(nucleo
        .resolver_aviso(format!("magi1 a {uuid_ficha} 1790000099"))
        .is_none());

    let _ = std::process::Command::new("tmux")
        .args(["-L", "magi", "-f", "/dev/null", "kill-server"])
        .env("TMUX_TMPDIR", temporal_tmux.path())
        .output();
}
