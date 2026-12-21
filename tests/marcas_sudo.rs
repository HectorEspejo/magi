//! Pruebas de integración del escritorio de las marcas de sudo (Fase 25):
//! el servidor difunde `MarcasSudo`, `ComprobarSudo` no manda la contraseña a
//! un host marcado por otro equipo y anota `marca_sudo_respetada`.

mod comun;

use std::time::Duration;

use magi::almacen::equipos;
use magi::almacen::marcas_sudo::{self, MarcaEntrante};
use magi::protocolo::{MensajeCliente, MensajeServidor, Secreto, RANGO_SERVICIOS};

use comun::*;

const EQUIPO_PORTATIL: &str = "11111111-2222-4333-8444-555555555555";

fn insertar_marca(rutas: &magi::config::Rutas, host_id: i64, tipo: &str) {
    let almacen = magi::almacen::abrir(&rutas.base_datos()).expect("abriendo magi.db");
    let uuid: String = almacen
        .conexion()
        .query_row("SELECT uuid FROM HOSTS WHERE id = ?1", [host_id], |fila| {
            fila.get(0)
        })
        .expect("uuid del host");
    let equipo =
        match equipos::por_uuid(almacen.conexion(), EQUIPO_PORTATIL).expect("buscando el equipo") {
            Some(equipo) => equipo.id,
            None => equipos::crear(almacen.conexion(), EQUIPO_PORTATIL, "portatil", "linux")
                .expect("creando el equipo"),
        };
    let marca = MarcaEntrante {
        host_uuid: uuid,
        tipo: tipo.to_string(),
        motivo: "procesos_vivos".to_string(),
        desde: 1_700_000_000,
        ptrace: true,
    };
    marcas_sudo::reemplazar_de_equipo(almacen.conexion(), equipo, &[marca])
        .expect("insertando la marca");
    almacen.cerrar().expect("cerrando magi.db");
}

async fn esperar_registro(rutas: &magi::config::Rutas, tipo: &str) -> Vec<String> {
    let fin = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let almacen = magi::almacen::abrir(&rutas.base_datos()).expect("abriendo magi.db");
        let mut sentencia = almacen
            .conexion()
            .prepare("SELECT detalle FROM REGISTRO WHERE tipo = ?1 ORDER BY id")
            .expect("preparando REGISTRO");
        let detalles: Vec<String> = sentencia
            .query_map([tipo], |fila| fila.get(0))
            .expect("consultando REGISTRO")
            .collect::<rusqlite::Result<Vec<String>>>()
            .expect("leyendo REGISTRO");
        drop(sentencia);
        almacen.cerrar().expect("cerrando magi.db");
        if !detalles.is_empty() {
            return detalles;
        }
        if tokio::time::Instant::now() >= fin {
            panic!("no se anotó {tipo} en REGISTRO");
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

/// El servidor lee MARCAS_SUDO y manda la lista completa a las ventanas.
#[tokio::test]
async fn el_servidor_difunde_las_marcas_de_sudo() {
    let mut escenario = escenario(OpcionesEscenario::default()).await;
    let host = escenario.hosts[0];
    insertar_marca(escenario.rutas(), host, "retenida");
    let mensaje = escenario
        .esperar(|mensaje| {
            matches!(
                mensaje,
                MensajeServidor::MarcasSudo { lista }
                    if lista.iter().any(|marca| marca.host_id == host)
            )
        })
        .await;
    match mensaje {
        MensajeServidor::MarcasSudo { lista } => {
            let marca = lista
                .iter()
                .find(|marca| marca.host_id == host)
                .expect("la marca del host llega a la ventana");
            assert_eq!(marca.equipo, "portatil");
            assert_eq!(marca.tipo, "retenida");
            assert_eq!(marca.motivo, "procesos_vivos");
            assert_eq!(marca.desde_epoca, 1_700_000_000);
            assert!(marca.ptrace);
        }
        otro => panic!("{otro:?}"),
    }
}

/// `ComprobarSudo` con una marca de otro equipo responde «marcado por
/// <equipo>», no manda nada al host y anota `marca_sudo_respetada`.
#[tokio::test]
async fn comprobar_sudo_respeta_la_marca_de_otro_equipo_sin_tocar_el_host() {
    let mut escenario = escenario(OpcionesEscenario::default()).await;
    let host = escenario.hosts[0];
    insertar_marca(escenario.rutas(), host, "retenida");
    let peticion = RANGO_SERVICIOS + 7;
    escenario
        .enviar(&MensajeCliente::ComprobarSudo {
            peticion_id: peticion,
            host_id: host,
            contrasena: Secreto::nuevo("secreta"),
        })
        .await;
    let respuesta = escenario
        .esperar(|mensaje| {
            matches!(
                mensaje,
                MensajeServidor::Error {
                    peticion_id: Some(id),
                    ..
                } if *id == peticion
            )
        })
        .await;
    match respuesta {
        MensajeServidor::Error { mensaje, .. } => {
            assert!(mensaje.contains("marcado por portatil"), "{mensaje}");
            assert!(mensaje.contains("sudo retenido en portatil"), "{mensaje}");
            assert!(mensaje.contains("libéralo allí"), "{mensaje}");
            assert!(mensaje.contains("ptrace abierto"), "{mensaje}");
        }
        otro => panic!("{otro:?}"),
    }
    let comandos = escenario
        .observado
        .comandos
        .lock()
        .expect("comandos")
        .clone();
    assert!(
        comandos.is_empty(),
        "no se abre canal ni se ejecuta sudo en el host: {comandos:?}"
    );
    let detalles = esperar_registro(escenario.rutas(), "marca_sudo_respetada").await;
    assert!(
        detalles
            .iter()
            .any(|detalle| detalle.contains("portatil") && detalle.contains("sudo retenido")),
        "{detalles:?}"
    );
}
