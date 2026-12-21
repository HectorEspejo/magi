//! CASPER-3 en el móvil por SSH en un «equipo de pruebas» (Fase 25): sin
//! equipo dice «solo en el escritorio (elige un equipo de pruebas en Ajustes)»,
//! con el host elegido ejecuta `tests_comando` con la línea endurecida y su
//! plazo, y el resultado queda en DELIBERACIONES con el equipo y la salida.

mod comun;

use magi_movil::api::{
    AccionMovil, DecisionDeliberacion, EstadoDeliberacion, Nucleo, ObjetivoMovil,
    PlanDeliberadoMovil, TipoObjetivoMovil, VeredictoMovil,
};
use magi_nucleo::deliberacion::{DatosVerificaciones, RegistroDeliberacion, ResultadoDeliberacion};
use magi_nucleo::modelo::DatosHost;

use comun::servidor_pruebas::{arrancar, PuertosPrueba};
use comun::{consulta, crear_host, guardar_verificaciones, PruebaNucleo};

fn datos_host(nombre: &str, puerto: u16) -> DatosHost {
    DatosHost {
        nombre: nombre.to_string(),
        direccion: "127.0.0.1".to_string(),
        puerto,
        usuario: Some("usuario".to_string()),
        ..DatosHost::default()
    }
}

fn plan_servicio(host_uuid: &str) -> PlanDeliberadoMovil {
    PlanDeliberadoMovil::Servicio {
        host: host_uuid.to_string(),
        objetivo: ObjetivoMovil {
            tipo: TipoObjetivoMovil::Unidad,
            nombre: "app.service".to_string(),
        },
        accion: AccionMovil::Reiniciar,
        comprobacion: None,
    }
}

fn detalle_de(veredicto: &VeredictoMovil) -> &str {
    match veredicto {
        VeredictoMovil::Aprueba { detalle, .. } | VeredictoMovil::Rechaza { detalle, .. } => {
            detalle
        }
        VeredictoMovil::NoActiva | VeredictoMovil::Pendiente => "",
    }
}

fn leer_deliberacion(nucleo: &Nucleo, id: u64) -> RegistroDeliberacion {
    let id = i64::try_from(id).expect("id de deliberación");
    consulta(nucleo, move |almacen| almacen.obtener_deliberacion(id))
        .expect("hilo escritor")
        .expect("fila de DELIBERACIONES")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn sin_equipo_de_pruebas_casper_dice_solo_en_el_escritorio() {
    let prueba = PruebaNucleo::nueva(&[]);
    let (id_db, uuid_db) = crear_host(&prueba, datos_host("db-01", 1));
    guardar_verificaciones(
        &prueba,
        id_db,
        DatosVerificaciones {
            tests: true,
            tests_comando: Some("true".to_string()),
            ..Default::default()
        },
    );
    let mut prueba = prueba;
    prueba.arrancar();
    let nucleo = prueba.nucleo();
    let tabla = nucleo
        .deliberar(plan_servicio(&uuid_db))
        .await
        .expect("deliberando");
    assert_eq!(tabla.estado, EstadoDeliberacion::Bloqueado, "{tabla:?}");
    assert_eq!(
        detalle_de(&tabla.filas[0].tests),
        "solo en el escritorio (elige un equipo de pruebas en Ajustes)"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn casper_ejecuta_en_el_equipo_de_pruebas_y_anota_el_resultado() {
    let servidor = arrancar(PuertosPrueba::efimeros()).await;
    let mut prueba = PruebaNucleo::nueva(&[servidor.linea_known_hosts()]);
    let (_id_portatil, uuid_portatil) =
        crear_host(&prueba, datos_host("portatil", servidor.puertos.ssh));
    let (id_db, uuid_db) = crear_host(&prueba, datos_host("db-01", 1));
    guardar_verificaciones(
        &prueba,
        id_db,
        DatosVerificaciones {
            tests: true,
            tests_comando: Some("printf 'tests en rojo\\n' >&2; exit 3".to_string()),
            ..Default::default()
        },
    );
    prueba.arrancar();
    let nucleo = prueba.nucleo();
    assert_eq!(nucleo.equipo_de_pruebas().expect("leyendo ajuste"), None);
    nucleo
        .fijar_equipo_de_pruebas(Some(uuid_portatil.clone()))
        .expect("eligiendo equipo de pruebas");
    assert_eq!(
        nucleo.equipo_de_pruebas().expect("leyendo ajuste"),
        Some(uuid_portatil.clone())
    );

    let tabla = nucleo
        .deliberar(plan_servicio(&uuid_db))
        .await
        .expect("deliberando con CASPER-3 por SSH");
    assert_eq!(tabla.estado, EstadoDeliberacion::Bloqueado, "{tabla:?}");
    let detalle = detalle_de(&tabla.filas[0].tests);
    assert!(detalle.contains("en portatil:"), "{detalle}");
    assert!(detalle.contains("tests en rojo"), "{detalle}");

    // La fila de DELIBERACIONES guarda dónde corrió y la salida recortada.
    let id = nucleo
        .resolver_deliberacion(
            tabla.id,
            DecisionDeliberacion::Forzar {
                motivo: "tests en rojo revisados a mano".to_string(),
            },
        )
        .expect("forzando");
    let registro = leer_deliberacion(nucleo, id);
    assert_eq!(registro.resultado, ResultadoDeliberacion::Forzada);
    let debug = format!("{:?}", registro.comprobaciones);
    assert!(debug.contains("en portatil:"), "{debug}");
    assert!(debug.contains("tests en rojo"), "{debug}");

    // La anotación de REGISTRO se hace al registrar el resultado de la
    // ejecución (como la acción o el snippet que consume la deliberación).
    magi_movil::deliberacion::registrar_resultado(
        prueba.estado(),
        id,
        magi_nucleo::deliberacion::EjecucionResultado::Ok,
    )
    .expect("registrando el resultado");
    // El registro de la deliberación lleva el equipo y la salida.
    let detalles = consulta(nucleo, |almacen| {
        let mut sentencia = almacen
            .conexion()
            .prepare("SELECT detalle FROM REGISTRO WHERE tipo = 'deliberacion_forzada'")
            .expect("preparando REGISTRO");
        sentencia
            .query_map([], |fila| fila.get::<_, String>(0))
            .expect("consultando REGISTRO")
            .flatten()
            .collect::<Vec<String>>()
    })
    .expect("hilo escritor");
    assert!(
        detalles
            .iter()
            .any(|detalle| detalle.contains("portatil") && detalle.contains("tests en rojo")),
        "{detalles:?}"
    );

    // Si el comando sale con 0, aprueba.
    guardar_verificaciones(
        &prueba,
        id_db,
        DatosVerificaciones {
            tests: true,
            tests_comando: Some("true".to_string()),
            ..Default::default()
        },
    );
    let tabla = nucleo
        .deliberar(plan_servicio(&uuid_db))
        .await
        .expect("deliberando en verde");
    assert_eq!(tabla.estado, EstadoDeliberacion::Aprobado, "{tabla:?}");
    assert!(matches!(
        tabla.filas[0].tests,
        VeredictoMovil::Aprueba { .. }
    ));
    assert!(detalle_de(&tabla.filas[0].tests).contains("en portatil:"));

    // Un equipo inalcanzable rechaza con el motivo.
    let (_id_caido, uuid_caido) = crear_host(&prueba, datos_host("caido-01", 1));
    nucleo
        .fijar_equipo_de_pruebas(Some(uuid_caido))
        .expect("eligiendo equipo caído");
    let tabla = nucleo
        .deliberar(plan_servicio(&uuid_db))
        .await
        .expect("deliberando con equipo caído");
    assert_eq!(
        detalle_de(&tabla.filas[0].tests),
        "equipo de pruebas inalcanzable"
    );

    // Un comando que no termina a tiempo rechaza «plazo vencido».
    guardar_verificaciones(
        &prueba,
        id_db,
        DatosVerificaciones {
            tests: true,
            tests_comando: Some("sleep 5".to_string()),
            ..Default::default()
        },
    );
    nucleo
        .fijar_equipo_de_pruebas(Some(uuid_portatil))
        .expect("eligiendo de nuevo el equipo de pruebas");
    let tabla = nucleo
        .deliberar(plan_servicio(&uuid_db))
        .await
        .expect("deliberando con plazo");
    assert!(
        detalle_de(&tabla.filas[0].tests).contains("plazo vencido"),
        "{:?}",
        tabla.filas[0].tests
    );
}
