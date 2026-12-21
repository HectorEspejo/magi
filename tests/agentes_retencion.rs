//! Pruebas de la retención de la contraseña de sudo y de ptrace (Fase 18c).
//!
//! Usan el servidor de sesiones real del escenario común y el gancho de
//! `retener_para_pruebas`, sin tocar ningún host real.

mod comun;

use std::os::unix::fs::PermissionsExt as _;
use std::time::{Duration, Instant};

use tokio::net::UnixStream;

use magi::agentes::foto::Calculadora;
use magi::agentes::peticiones::{Bloqueo, ClasePreparado, Ptrace};
use magi::app::agentes::TRAMO_VISTA;
use magi::protocolo::{MensajeCliente, MensajeServidor, RANGO_SERVICIOS, VERSION_PROTOCOLO};
use magi::servidor::puerta::{self, GanchoPruebas};
use magi::servidor::puerta_libre::{
    clasificar_preparacion, fijar_ptrace_de_pruebas, retener_para_pruebas, FuenteProcesos,
    Preparacion, SudoPreparado,
};

use comun::*;

fn preparacion(ptrace: Ptrace, bloqueo: Bloqueo, sudo: SudoPreparado) -> Preparacion {
    Preparacion {
        epoca_host: 1_700_000_000,
        root: false,
        grupos_root: Vec::new(),
        bloqueo,
        sudo,
        calculadora: Calculadora::Sha256sum,
        procesos: FuenteProcesos::Proc,
        escribibles: Vec::new(),
        ptrace,
    }
}

#[test]
fn preparar_clasifica_ptrace_abierto_amarillo_con_su_linea_y_respeta_rojo_y_amarillo() {
    let verde = preparacion(Ptrace::Cerrado, Bloqueo::Setpriv, SudoPreparado::ConClave);
    let abierto = Preparacion {
        ptrace: Ptrace::Abierto,
        ..verde.clone()
    };
    let fila = clasificar_preparacion(1, "web-01", false, &Ok(abierto.clone()));
    assert_eq!(fila.clase, ClasePreparado::Amarillo);
    assert!(fila.alcanzable);
    assert_eq!(fila.ptrace, Ptrace::Abierto);
    assert!(
        fila.texto.contains(
            "ptrace abierto: con vía libre, el agente puede colarse en otros procesos tuyos de \
             este host. Ciérralo: kernel.yama.ptrace_scope=1"
        ),
        "{}",
        fila.texto
    );
    // Un amarillo sigue amarillo, con la línea añadida.
    let amarillo = preparacion(Ptrace::Cerrado, Bloqueo::No, SudoPreparado::ConClave);
    let fila = clasificar_preparacion(
        2,
        "web-02",
        false,
        &Ok(Preparacion {
            ptrace: Ptrace::Abierto,
            ..amarillo
        }),
    );
    assert_eq!(fila.clase, ClasePreparado::Amarillo);
    assert!(fila.texto.contains("ptrace abierto:"), "{}", fila.texto);
    // Un rojo sigue rojo, también con la línea.
    let rojo = preparacion(Ptrace::Cerrado, Bloqueo::Setpriv, SudoPreparado::SinClave);
    let fila = clasificar_preparacion(
        3,
        "web-03",
        false,
        &Ok(Preparacion {
            ptrace: Ptrace::Abierto,
            ..rojo
        }),
    );
    assert_eq!(fila.clase, ClasePreparado::Rojo);
    assert!(fila.texto.contains("ptrace abierto:"), "{}", fila.texto);
    // No aplica (macOS) no cambia la clase.
    let fila = clasificar_preparacion(
        4,
        "mac-01",
        false,
        &Ok(Preparacion {
            ptrace: Ptrace::NoAplica,
            ..verde
        }),
    );
    assert_eq!(fila.clase, ClasePreparado::Verde);
    assert!(!fila.texto.contains("ptrace abierto:"), "{}", fila.texto);
}

/// Espera a que el gancho tenga registrado el estado del servidor y deja una
/// retención persistida en disco.
async fn retener(escenario: &Escenario, host: i64) -> bool {
    let rutas = escenario.rutas().clone();
    for _ in 0..50 {
        if retener_para_pruebas(&rutas, host).await {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    false
}

#[tokio::test]
async fn retencion_en_disco_aviso_cambiado_y_liberar() {
    let mut escenario = escenario(OpcionesEscenario {
        hosts: 1,
        ..OpcionesEscenario::default()
    })
    .await;
    let rutas = escenario.rutas().clone();
    let host = escenario.hosts[0];
    puerta::fijar_gancho_de_pruebas(
        &rutas,
        Some(GanchoPruebas {
            relectura_modos: Duration::from_millis(50),
            ..GanchoPruebas::default()
        }),
    );
    assert!(
        retener(&escenario, host).await,
        "el gancho necesita el estado"
    );
    escenario
        .esperar(|mensaje| {
            matches!(mensaje, MensajeServidor::RetencionesSudo { lista } if lista.iter().any(|r| r.host_id == host))
        })
        .await;
    let fichero = rutas
        .estado
        .join("agentes")
        .join(format!("retenida-{host}.tsv"));
    let metadatos = std::fs::metadata(&fichero).expect("fichero de retención");
    assert_eq!(metadatos.permissions().mode() & 0o777, 0o600);
    let dir = std::fs::metadata(fichero.parent().unwrap()).unwrap();
    assert_eq!(dir.permissions().mode() & 0o777, 0o700);
    let texto = std::fs::read_to_string(&fichero).expect("contenido");
    assert!(texto.contains("MAGI-RETENIDA\t1"), "{texto}");
    assert!(texto.contains(&format!("\t{host}\n")), "{texto}");

    // El host deja de responder (known_hosts vacío): el aviso lo dice y se
    // puede liberar igual, con `sin_respuesta`.
    std::fs::write(rutas.fichero_known_hosts(), b"").unwrap();
    let peticion = TRAMO_VISTA + 41;
    escenario
        .enviar(&MensajeCliente::PedirAvisoRetencion {
            peticion_id: peticion,
            host_id: host,
        })
        .await;
    let MensajeServidor::AvisoRetencion {
        aviso_n,
        sin_respuesta,
        lineas,
        host: nombre,
        ..
    } = escenario
        .esperar(|mensaje| {
            matches!(mensaje, MensajeServidor::AvisoRetencion { peticion_id: id, .. } if *id == peticion)
        })
        .await
    else {
        unreachable!();
    };
    assert_eq!(nombre, "prueba-1");
    assert!(sin_respuesta, "{lineas:?}");
    assert!(aviso_n >= 1);
    assert!(
        lineas
            .iter()
            .any(|linea| linea.contains("No se pudo mirar prueba-1 ahora")),
        "{lineas:?}"
    );

    // Un aviso viejo no libera: contesta el nuevo, y el fichero sigue.
    let peticion_vieja = TRAMO_VISTA + 42;
    escenario
        .enviar(&MensajeCliente::LiberarRetencion {
            peticion_id: peticion_vieja,
            host_id: host,
            aviso_n: aviso_n + 100,
        })
        .await;
    let MensajeServidor::AvisoRetencion { aviso_n: nuevo, .. } = escenario
        .esperar(|mensaje| {
            matches!(mensaje, MensajeServidor::AvisoRetencion { peticion_id: id, .. } if *id == peticion_vieja)
        })
        .await
    else {
        unreachable!();
    };
    assert!(nuevo > aviso_n, "{nuevo} <= {aviso_n}");
    assert!(fichero.exists(), "no se libera con un aviso viejo");

    // Con el vigente, se libera, se borra el fichero y se anota el porqué.
    let peticion_buena = TRAMO_VISTA + 43;
    escenario
        .enviar(&MensajeCliente::LiberarRetencion {
            peticion_id: peticion_buena,
            host_id: host,
            aviso_n: nuevo,
        })
        .await;
    let liberada = escenario
        .esperar(|mensaje| {
            matches!(mensaje, MensajeServidor::RetencionLiberada { peticion_id: id, .. } if *id == peticion_buena)
        })
        .await;
    assert!(
        matches!(&liberada, MensajeServidor::RetencionLiberada { host, .. } if host == "prueba-1"),
        "{liberada:?}"
    );
    assert!(
        escenario.vistos.iter().any(|mensaje| matches!(
            mensaje,
            MensajeServidor::RetencionesSudo { lista } if lista.is_empty()
        )),
        "se difunde la lista vacía: {:?}",
        escenario.vistos
    );
    assert!(
        !fichero.exists(),
        "el fichero se borra al liberar la última"
    );
    let filas: Vec<String> = escenario
        .registro()
        .into_iter()
        .filter(|(tipo, _)| tipo == "sudo_retencion_liberada")
        .map(|(_, detalle)| detalle)
        .collect();
    let detalle = filas.first().expect("REGISTRO de la liberación");
    assert!(detalle.contains("sin_respuesta si"), "{detalle}");
    assert!(detalle.contains("por vista"), "{detalle}");
    assert!(detalle.contains("ptrace no"), "{detalle}");
    assert!(detalle.contains("host «prueba-1»"), "{detalle}");
}

#[tokio::test]
async fn retencion_mala_deja_retenido_al_arrancar_y_sobrevive_el_buen_fichero() {
    let mut escenario = escenario(OpcionesEscenario {
        hosts: 1,
        ..OpcionesEscenario::default()
    })
    .await;
    let rutas = escenario.rutas().clone();
    let host = escenario.hosts[0];
    // Se para el servidor para escribir el fichero malo como si fuera de un
    // arranque anterior.
    escenario.enviar(&MensajeCliente::Parar).await;
    let parado = tokio::time::timeout(Duration::from_secs(20), &mut escenario.tarea_magi)
        .await
        .is_ok();
    assert!(parado, "el servidor no paró");
    let dir = rutas.estado.join("agentes");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::set_permissions(&dir, std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
    let fichero = dir.join(format!("retenida-{host}.tsv"));
    std::fs::write(&fichero, b"basura\n").unwrap();
    std::fs::set_permissions(
        &fichero,
        std::os::unix::fs::PermissionsExt::from_mode(0o600),
    )
    .unwrap();

    let tarea = tokio::spawn(magi::servidor::arrancar_con(
        rutas.clone(),
        escenario.entorno.config.clone(),
        None,
    ));
    let socket = magi::servidor::ruta_socket(&rutas);
    wait_socket(&socket).await;
    let stream = UnixStream::connect(&socket).await.expect("socket");
    let (lectura, mut escritura) = stream.into_split();
    let mut lector = tokio_util::codec::FramedRead::new(lectura, magi::protocolo::codec());
    enviar_a(
        &mut escritura,
        &MensajeCliente::Hola {
            version: VERSION_PROTOCOLO,
            pid: 77,
            interactiva: false,
        },
    )
    .await;
    let bienvenida: MensajeServidor = siguiente_framed(&mut lector).await;
    assert!(matches!(bienvenida, MensajeServidor::Bienvenida { .. }));
    let listado = loop {
        let mensaje: MensajeServidor = siguiente_framed(&mut lector).await;
        if let MensajeServidor::RetencionesSudo { lista } = mensaje {
            break lista;
        }
    };
    let retencion = listado
        .iter()
        .find(|retencion| retencion.host_id == host)
        .expect("el fichero malo deja retenido al host");
    assert_eq!(retencion.host, "prueba-1");
    assert_eq!(retencion.motivo, "recuperada");
    assert!(!retencion.ptrace);
    tarea.abort();
}

#[tokio::test]
async fn otra_retencion_valida_sobrevive_reinicio_y_el_host_desconocido_se_borra() {
    let mut escenario = escenario(OpcionesEscenario {
        hosts: 1,
        ..OpcionesEscenario::default()
    })
    .await;
    let rutas = escenario.rutas().clone();
    let host = escenario.hosts[0];
    puerta::fijar_gancho_de_pruebas(
        &rutas,
        Some(GanchoPruebas {
            relectura_modos: Duration::from_millis(50),
            ..GanchoPruebas::default()
        }),
    );
    assert!(retener(&escenario, host).await);
    let fichero = rutas
        .estado
        .join("agentes")
        .join(format!("retenida-{host}.tsv"));
    assert!(fichero.exists());

    // Un fichero de un host que no está en el inventario se quita al arrancar.
    let ajeno = rutas.estado.join("agentes").join("retenida-999999.tsv");
    std::fs::write(&ajeno, b"cualquier cosa").unwrap();
    std::fs::set_permissions(&ajeno, std::os::unix::fs::PermissionsExt::from_mode(0o600)).unwrap();

    escenario.enviar(&MensajeCliente::Parar).await;
    let parado = tokio::time::timeout(Duration::from_secs(20), &mut escenario.tarea_magi)
        .await
        .is_ok();
    assert!(parado, "el servidor no paró");
    let tarea = tokio::spawn(magi::servidor::arrancar_con(
        rutas.clone(),
        escenario.entorno.config.clone(),
        None,
    ));
    let socket = magi::servidor::ruta_socket(&rutas);
    wait_socket(&socket).await;
    let stream = UnixStream::connect(&socket).await.expect("socket");
    let (lectura, mut escritura) = stream.into_split();
    let mut lector = tokio_util::codec::FramedRead::new(lectura, magi::protocolo::codec());
    enviar_a(
        &mut escritura,
        &MensajeCliente::Hola {
            version: VERSION_PROTOCOLO,
            pid: 78,
            interactiva: false,
        },
    )
    .await;
    let _: MensajeServidor = siguiente_framed(&mut lector).await;
    let listado = loop {
        let mensaje: MensajeServidor = siguiente_framed(&mut lector).await;
        if let MensajeServidor::RetencionesSudo { lista } = mensaje {
            break lista;
        }
    };
    assert!(
        listado
            .iter()
            .any(|retencion| retencion.host_id == host && retencion.motivo == "procesos_vivos"),
        "{listado:?}"
    );
    assert!(fichero.exists());
    // El fichero ajeno se limpia en la revisión/reconciliación posterior.
    let inicio = Instant::now();
    while ajeno.exists() && inicio.elapsed() < Duration::from_secs(5) {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(
        !ajeno.exists(),
        "el fichero de un host que no existe se borra"
    );
    tarea.abort();
}

#[tokio::test]
async fn el_gancho_de_ptrace_cambia_la_preparacion_de_punta_a_punta() {
    let escenario = escenario(OpcionesEscenario {
        hosts: 1,
        ..OpcionesEscenario::default()
    })
    .await;
    let host = escenario.hosts[0];
    let rutas = escenario.rutas().clone();
    puerta::fijar_gancho_de_pruebas(
        &rutas,
        Some(GanchoPruebas {
            relectura_modos: Duration::from_millis(50),
            ..GanchoPruebas::default()
        }),
    );
    // El gancho solo existe en depuración; en release no hace nada.
    if !cfg!(debug_assertions) {
        return;
    }
    fijar_ptrace_de_pruebas(&rutas, Some("0"));
    let mut escenario = escenario;
    let peticion = RANGO_SERVICIOS + 1;
    escenario
        .enviar(&MensajeCliente::PedirAvisoRetencion {
            peticion_id: peticion,
            host_id: host,
        })
        .await;
    // No hay retención: el servidor contesta ya no hay sudo retenido.
    let error = escenario
        .esperar(|mensaje| {
            matches!(mensaje, MensajeServidor::Error { peticion_id: Some(id), .. } if *id == peticion)
        })
        .await;
    assert!(
        matches!(&error, MensajeServidor::Error { mensaje, .. } if mensaje.contains("ya no hay sudo retenido")),
        "{error:?}"
    );
    fijar_ptrace_de_pruebas(&rutas, None);
}

async fn wait_socket(ruta: &std::path::Path) {
    let fin = Instant::now() + Duration::from_secs(20);
    while Instant::now() < fin {
        if tokio::net::UnixStream::connect(ruta).await.is_ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    panic!("el socket {} no apareció", ruta.display());
}
