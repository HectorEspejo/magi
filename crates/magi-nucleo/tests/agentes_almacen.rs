//! Pruebas del almacén de la puerta para agentes (Fase 18b): la migración 13
//! (quita AGENTES, PERMISOS_AGENTE y PERMISO_DESTINOS y crea CLAVE_AGENTES,
//! MODOS_AGENTES y MODO_DESTINOS, anotando `agentes_migrados`), la clave, los
//! modos con sus destinos, el corte y los tipos nuevos del registro.
//!
//! Todo va contra un almacén en memoria o una base temporal; no se abre ninguna
//! conexión de red. Los datos son de ejemplo: hosts `web-01` y `db-01`,
//! direcciones `192.0.2.x` y el usuario `usuario`.
//!
//! CONTRATO-S1-ALMACEN: esto es lo mínimo del contrato del Sprint 1. La pista
//! del almacén lo completa: la clave (rehacer conservando `creada_en`, una fila
//! rota que se sustituye, prefijos y huellas malos), los modos y sus destinos
//! (las cuatro clases, repetidos, `sin-agentes`, hosts que no son `ssh`,
//! grupos que no existen, «todos» con libre), las duraciones, renovar y quitar
//! (caducados, quitados, a la vez desde dos conexiones), el corte con vías
//! libres y filas rotas, las cascadas al borrar un host o un grupo, la lectura
//! tolerante de las tres tablas (tipos, NULL, UTF-8 inválido, `todos` fuera de
//! 0 y 1, «todos» en un modo libre) con un solo aviso por fila y el resumen
//! cuando son demasiadas, el rendimiento con miles de caducados y la migración
//! desde las bases 9, 10 y 11. Las pruebas de la Fase 18 de este fichero
//! (fichas, niveles y permisos) se quitaron con sus tablas: están en el
//! historial de git por si sirven de plantilla.

use std::sync::{Arc, Barrier};

use magi_nucleo::almacen::agentes::{
    self, CambioClave, CorteModos, DestinoModo, ModoAgente, QUITADO_POR_CORTE, QUITADO_POR_USUARIO,
};
use magi_nucleo::almacen::migraciones::{ESQUEMA_AGENTES_F18, VERSION_BD};
use magi_nucleo::almacen::Almacen;
use magi_nucleo::escritorio::TipoHost;
use magi_nucleo::modelo::{DatosHost, Origen};
use magi_nucleo::registro::{self, ResultadoRegistro};
use magi_nucleo::rutas::Equipo;

// ------------------------------------------------------------------ utilidades

/// Un instante fijo: los modos de estas pruebas se miden contra él.
const AHORA: &str = "2026-12-05T10:00:00+01:00";
/// Huellas (SHA-256 en hexadecimal) de ejemplo; no son de ninguna clave real.
const HASH: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const HASH_OTRO: &str = "2222222222222222222222222222222222222222222222222222222222222222";
const PREFIJO: &str = "magi_ag_AbCd";
const PREFIJO_OTRO: &str = "magi_ag_EfGh";

fn almacen() -> Almacen {
    Almacen::abrir_en_memoria().expect("almacén en memoria")
}

fn equipo() -> Equipo {
    Equipo::nuevo("pruebas", "linux")
}

fn crear_host(almacen: &Almacen, nombre: &str) -> i64 {
    almacen
        .crear_host(
            &DatosHost {
                nombre: nombre.to_string(),
                direccion: "192.0.2.10".to_string(),
                usuario: Some("usuario".to_string()),
                ..DatosHost::default()
            },
            Origen::Manual,
        )
        .expect("host ssh")
}

fn contar(almacen: &Almacen, tabla: &str) -> i64 {
    almacen
        .conexion()
        .query_row(&format!("SELECT COUNT(*) FROM {tabla}"), [], |fila| {
            fila.get(0)
        })
        .unwrap()
}

fn sql(almacen: &Almacen, orden: &str) {
    almacen
        .conexion()
        .execute_batch(orden)
        .unwrap_or_else(|error| panic!("{orden}: {error}"));
}

fn user_version(almacen: &Almacen) -> i64 {
    almacen
        .conexion()
        .query_row("PRAGMA user_version", [], |fila| fila.get(0))
        .unwrap()
}

fn existe_tabla(almacen: &Almacen, nombre: &str) -> bool {
    almacen
        .conexion()
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            [nombre],
            |fila| fila.get::<_, i64>(0),
        )
        .unwrap()
        > 0
}

/// Las filas `agentes_migrados` de REGISTRO: (detalle, resultado, host_id).
fn agentes_migrados(almacen: &Almacen) -> Vec<(String, String, Option<i64>)> {
    let mut consulta = almacen
        .conexion()
        .prepare(
            "SELECT detalle, resultado, host_id FROM REGISTRO WHERE tipo = 'agentes_migrados' \
             ORDER BY id",
        )
        .unwrap();
    consulta
        .query_map([], |fila| Ok((fila.get(0)?, fila.get(1)?, fila.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap()
}

/// Deja una base en la versión 12 de verdad: sin las tablas de la migración 13
/// y con las de la Fase 18, vacías. El almacén sigue abierto (en 12 hasta que
/// se vuelva a abrir).
fn dejar_en_la_doce(almacen: &Almacen) {
    sql(
        almacen,
        "DROP TABLE MODO_DESTINOS; DROP TABLE MODOS_AGENTES; DROP TABLE CLAVE_AGENTES;",
    );
    sql(almacen, ESQUEMA_AGENTES_F18);
    almacen
        .conexion()
        .pragma_update(None, "user_version", 12)
        .unwrap();
}

/// Siembra, en una base en 12, fichas y permisos de la Fase 18 con SQL a mano
/// (las funciones de la Fase 18 no se usan: se retiran con el sprint). Una
/// ficha retirada y un permiso retirado también cuentan.
fn sembrar_fichas_y_permisos(almacen: &Almacen, host: i64) {
    sql(
        almacen,
        &format!(
            "INSERT INTO AGENTES (nombre, nota, clave_hash, clave_prefijo, clave_cambiada_en, \
             creado_en, retirado_en) VALUES \
             ('claude', '', '{HASH}', '{PREFIJO}', '{AHORA}', '{AHORA}', NULL), \
             ('viejo', '', '{HASH_OTRO}', '{PREFIJO_OTRO}', '{AHORA}', '{AHORA}', '{AHORA}'); \
             INSERT INTO PERMISOS_AGENTE (agente_id, nivel, sensibles, creado_en, caduca_en, \
             renovado_en, retirado_en, retirado_por) VALUES \
             (1, 'mirar', 0, '{AHORA}', '2026-12-05T18:00:00+01:00', NULL, NULL, NULL), \
             (1, 'shell', 1, '{AHORA}', '2026-12-05T18:00:00+01:00', NULL, NULL, NULL), \
             (2, 'operar', 0, '{AHORA}', '2026-12-05T18:00:00+01:00', NULL, '{AHORA}', \
              'usuario'); \
             INSERT INTO PERMISO_DESTINOS (permiso_id, host_id, grupo_id, etiqueta) VALUES \
             (1, {host}, NULL, NULL), (2, NULL, NULL, 'produccion'), (3, {host}, NULL, NULL);"
        ),
    );
}

// ------------------------------------------------------------------ migración

#[test]
fn una_base_nueva_nace_en_la_trece_con_las_tablas_de_la_fase_18b() {
    let directorio = tempfile::tempdir().unwrap();
    let ruta = directorio.path().join("magi.db");
    let almacen = Almacen::abrir(&ruta, &equipo(), "0.0.0").unwrap();
    assert_eq!(VERSION_BD, 13);
    assert_eq!(user_version(&almacen), 13);
    for tabla in ["CLAVE_AGENTES", "MODOS_AGENTES", "MODO_DESTINOS"] {
        assert!(existe_tabla(&almacen, tabla), "falta {tabla}");
        assert_eq!(contar(&almacen, tabla), 0, "{tabla} nace vacía");
    }
    for tabla in ["AGENTES", "PERMISOS_AGENTE", "PERMISO_DESTINOS"] {
        assert!(!existe_tabla(&almacen, tabla), "{tabla} es de la Fase 18");
    }
    assert!(
        agentes_migrados(&almacen).is_empty(),
        "una base nueva no tenía nada que retirar"
    );
    assert!(almacen.clave_agentes().unwrap().is_none());
    assert!(almacen.listar_modos_agentes().unwrap().is_empty());
}

#[test]
fn una_base_en_la_doce_sin_fichas_pasa_a_la_trece_sin_anotar_nada() {
    let directorio = tempfile::tempdir().unwrap();
    let ruta = directorio.path().join("magi.db");
    {
        let almacen = Almacen::abrir(&ruta, &equipo(), "0.0.0").unwrap();
        dejar_en_la_doce(&almacen);
        assert!(existe_tabla(&almacen, "AGENTES"));
        assert!(!existe_tabla(&almacen, "CLAVE_AGENTES"));
        almacen.cerrar().unwrap();
    }
    let almacen = Almacen::abrir(&ruta, &equipo(), "0.0.0").unwrap();
    assert_eq!(user_version(&almacen), 13);
    for tabla in ["AGENTES", "PERMISOS_AGENTE", "PERMISO_DESTINOS"] {
        assert!(
            !existe_tabla(&almacen, tabla),
            "la migración 13 quita {tabla}"
        );
    }
    for tabla in ["CLAVE_AGENTES", "MODOS_AGENTES", "MODO_DESTINOS"] {
        assert!(existe_tabla(&almacen, tabla), "falta {tabla}");
    }
    assert!(
        agentes_migrados(&almacen).is_empty(),
        "no había fichas ni permisos"
    );
}

/// AC: Dada una `magi.db` en `user_version` 12 con dos fichas y tres permisos,
/// cuando se abre con la 18b, entonces queda en 13 sin esas tablas y REGISTRO
/// dice que se retiraron dos fichas y tres permisos.
#[test]
fn una_base_en_la_doce_con_dos_fichas_y_tres_permisos_anota_que_se_retiraron() {
    let directorio = tempfile::tempdir().unwrap();
    let ruta = directorio.path().join("magi.db");
    let host;
    {
        let almacen = Almacen::abrir(&ruta, &equipo(), "0.0.0").unwrap();
        host = crear_host(&almacen, "web-01");
        dejar_en_la_doce(&almacen);
        sembrar_fichas_y_permisos(&almacen, host);
        assert_eq!(contar(&almacen, "AGENTES"), 2);
        assert_eq!(contar(&almacen, "PERMISOS_AGENTE"), 3);
        almacen.cerrar().unwrap();
    }
    let almacen = Almacen::abrir(&ruta, &equipo(), "0.0.0").unwrap();
    assert_eq!(user_version(&almacen), 13);
    for tabla in ["AGENTES", "PERMISOS_AGENTE", "PERMISO_DESTINOS"] {
        assert!(
            !existe_tabla(&almacen, tabla),
            "la migración 13 quita {tabla}"
        );
    }
    assert_eq!(
        agentes_migrados(&almacen),
        vec![(
            "migración 13: se retiraron 2 fichas y 3 permisos de agentes de la Fase 18".to_string(),
            "ok".to_string(),
            None
        )]
    );
    // El inventario no se toca: el host sigue ahí.
    assert_eq!(almacen.obtener_host(host).unwrap().nombre, "web-01");

    // Es idempotente: volver a abrir no anota otra vez ni cambia nada.
    almacen.cerrar().unwrap();
    let otra_vez = Almacen::abrir(&ruta, &equipo(), "0.0.0").unwrap();
    assert_eq!(user_version(&otra_vez), 13);
    assert_eq!(agentes_migrados(&otra_vez).len(), 1);
}

/// Como la 12: varios procesos que abren a la vez una base en 12 (la ventana y
/// el servidor, tras actualizar) migran una sola vez y anotan una sola fila.
#[test]
fn abrir_a_la_vez_una_base_en_la_doce_migra_y_anota_una_sola_vez() {
    for ronda in 0..10 {
        let directorio = tempfile::tempdir().unwrap();
        let ruta = directorio.path().join("magi.db");
        {
            let almacen = Almacen::abrir(&ruta, &equipo(), "0.0.0").unwrap();
            let host = crear_host(&almacen, "web-01");
            dejar_en_la_doce(&almacen);
            sembrar_fichas_y_permisos(&almacen, host);
            almacen.cerrar().unwrap();
        }
        let barrera = Arc::new(Barrier::new(4));
        let hilos: Vec<_> = (0..4)
            .map(|_| {
                let ruta = ruta.clone();
                let barrera = Arc::clone(&barrera);
                std::thread::spawn(move || {
                    barrera.wait();
                    Almacen::abrir(&ruta, &equipo(), "0.0.0").map(|almacen| almacen.cerrar())
                })
            })
            .collect();
        for hilo in hilos {
            hilo.join()
                .unwrap()
                .unwrap_or_else(|error| panic!("ronda {ronda}: una apertura falló: {error:#}"))
                .unwrap();
        }
        let almacen = Almacen::abrir(&ruta, &equipo(), "0.0.0").unwrap();
        assert_eq!(user_version(&almacen), 13, "ronda {ronda}");
        assert_eq!(agentes_migrados(&almacen).len(), 1, "ronda {ronda}");
        assert!(!existe_tabla(&almacen, "AGENTES"), "ronda {ronda}");
        assert!(existe_tabla(&almacen, "MODO_DESTINOS"), "ronda {ronda}");
    }
}

// --------------------------------------------------------------------- clave

#[test]
fn la_clave_se_crea_y_se_rehace_conservando_cuando_se_creo() {
    let almacen = almacen();
    let conexion = almacen.conexion();
    assert!(agentes::leer_clave(conexion).unwrap().is_none());

    assert_eq!(
        agentes::fijar_clave(conexion, HASH, PREFIJO, AHORA).unwrap(),
        CambioClave::Creada
    );
    let clave = agentes::leer_clave(conexion).unwrap().expect("hay clave");
    assert_eq!(clave.clave_hash, HASH);
    assert_eq!(clave.clave_prefijo, PREFIJO);
    assert_eq!(clave.creada_en, AHORA);
    assert_eq!(clave.cambiada_en, AHORA);

    let despues = "2026-12-06T09:00:00+01:00";
    assert_eq!(
        agentes::fijar_clave(conexion, HASH_OTRO, PREFIJO_OTRO, despues).unwrap(),
        CambioClave::Cambiada
    );
    let clave = agentes::leer_clave(conexion).unwrap().expect("hay clave");
    assert_eq!(clave.clave_hash, HASH_OTRO);
    assert_eq!(clave.clave_prefijo, PREFIJO_OTRO);
    assert_eq!(clave.creada_en, AHORA, "creada_en es la de la primera");
    assert_eq!(clave.cambiada_en, despues);
    assert_eq!(contar(&almacen, "CLAVE_AGENTES"), 1, "una sola fila");
}

#[test]
fn una_huella_o_un_prefijo_mal_formados_no_se_guardan_y_una_fila_rota_es_sin_clave() {
    let almacen = almacen();
    let conexion = almacen.conexion();
    assert!(agentes::fijar_clave(conexion, "no-es-un-sha", PREFIJO, AHORA).is_err());
    assert!(agentes::fijar_clave(conexion, HASH, "magi_ag_", AHORA).is_err());
    assert!(agentes::fijar_clave(conexion, HASH, PREFIJO, "ayer").is_err());
    assert_eq!(contar(&almacen, "CLAVE_AGENTES"), 0);

    // Una fila que escribió otro proceso con una huella que no es un SHA-256
    // no se lee como clave (falla cerrado) y se puede sustituir.
    sql(
        &almacen,
        &format!(
            "INSERT INTO CLAVE_AGENTES (id, clave_hash, clave_prefijo, creada_en, cambiada_en) \
             VALUES (1, 'ROTA', '{PREFIJO}', '', '{AHORA}')"
        ),
    );
    assert!(agentes::leer_clave(conexion).unwrap().is_none());
    assert_eq!(
        agentes::fijar_clave(conexion, HASH, PREFIJO, AHORA).unwrap(),
        CambioClave::Cambiada
    );
    let clave = agentes::leer_clave(conexion).unwrap().expect("arreglada");
    assert_eq!(clave.creada_en, AHORA, "un creada_en vacío se rehace");
}

// ---------------------------------------------------------------------- modos

#[test]
fn dar_listar_renovar_quitar_y_cortar_modos() {
    let almacen = almacen();
    let conexion = almacen.conexion();
    let web = crear_host(&almacen, "web-01");
    let db = crear_host(&almacen, "db-01");
    let grupo = almacen.crear_grupo("produccion").unwrap();

    let mirar = agentes::dar_modo(
        conexion,
        ModoAgente::Mirar,
        &[DestinoModo::Grupo(grupo), DestinoModo::Todos],
        8 * 60,
        AHORA,
    )
    .unwrap();
    let aprobacion = agentes::dar_modo(
        conexion,
        ModoAgente::ConAprobacion,
        &[
            DestinoModo::Host(web),
            DestinoModo::Etiqueta(" Prod ".to_string()),
        ],
        60,
        AHORA,
    )
    .unwrap();
    let libre = agentes::dar_modo(
        conexion,
        ModoAgente::Libre,
        &[DestinoModo::Host(db)],
        15,
        AHORA,
    )
    .unwrap();

    let modo = agentes::obtener_modo(conexion, aprobacion)
        .unwrap()
        .unwrap();
    assert_eq!(modo.modo, ModoAgente::ConAprobacion);
    assert_eq!(modo.caduca_en, "2026-12-05T11:00:00+01:00");
    assert_eq!(
        modo.destinos,
        vec![
            DestinoModo::Host(web),
            DestinoModo::Etiqueta("prod".to_string())
        ]
    );
    let todos = agentes::obtener_modo(conexion, mirar).unwrap().unwrap();
    assert_eq!(
        todos.destinos,
        vec![DestinoModo::Grupo(grupo), DestinoModo::Todos]
    );

    // A las 10:30 siguen los tres; a las 12:00 solo *mirar* (8 h).
    let ids = |ahora: &str| -> Vec<i64> {
        agentes::modos_vigentes(conexion, ahora)
            .unwrap()
            .iter()
            .map(|m| m.id)
            .collect()
    };
    assert_eq!(
        ids("2026-12-05T10:10:00+01:00"),
        vec![mirar, aprobacion, libre]
    );
    assert_eq!(ids("2026-12-05T12:00:00+01:00"), vec![mirar]);

    // Renovar uno caducado lo deja vigente desde ese momento.
    let mas_tarde = "2026-12-05T12:00:00+01:00";
    assert!(agentes::renovar_modo(conexion, aprobacion, 24 * 60, mas_tarde).unwrap());
    let renovado = agentes::obtener_modo(conexion, aprobacion)
        .unwrap()
        .unwrap();
    assert_eq!(renovado.caduca_en, "2026-12-06T12:00:00+01:00");
    assert_eq!(renovado.renovado_en.as_deref(), Some(mas_tarde));
    // La duración se valida con el modo de la fila.
    assert!(agentes::renovar_modo(conexion, libre, 8 * 60, mas_tarde).is_err());

    // Quitar es final: no se renueva ni se quita dos veces.
    assert!(agentes::quitar_modo(conexion, mirar, QUITADO_POR_USUARIO, mas_tarde).unwrap());
    assert!(!agentes::quitar_modo(conexion, mirar, QUITADO_POR_USUARIO, mas_tarde).unwrap());
    assert!(!agentes::renovar_modo(conexion, mirar, 60, mas_tarde).unwrap());
    assert!(agentes::quitar_modo(conexion, aprobacion, "otro", mas_tarde).is_err());
    assert_eq!(
        agentes::listar_modos(conexion, false)
            .unwrap()
            .iter()
            .map(|m| m.id)
            .collect::<Vec<_>>(),
        vec![aprobacion, libre]
    );
    assert_eq!(agentes::listar_modos(conexion, true).unwrap().len(), 3);

    // El corte quita solo los vigentes (el libre ya caducó a las 10:15).
    let libre_nuevo = agentes::dar_modo(
        conexion,
        ModoAgente::Libre,
        &[DestinoModo::Host(db)],
        60,
        mas_tarde,
    )
    .unwrap();
    assert_eq!(
        agentes::cortar_modos(conexion, mas_tarde).unwrap(),
        CorteModos {
            modos: 2,
            libres: 1
        }
    );
    for id in [aprobacion, libre_nuevo] {
        let modo = agentes::obtener_modo(conexion, id).unwrap().unwrap();
        assert_eq!(modo.quitado_por.as_deref(), Some(QUITADO_POR_CORTE));
    }
    let caducado = agentes::obtener_modo(conexion, libre).unwrap().unwrap();
    assert!(!caducado.esta_quitado(), "un caducado no se toca");
    assert_eq!(
        agentes::cortar_modos(conexion, mas_tarde).unwrap(),
        CorteModos::default()
    );
}

#[test]
fn un_modo_mal_formado_no_se_guarda_ni_a_medias() {
    let almacen = almacen();
    let conexion = almacen.conexion();
    let web = crear_host(&almacen, "web-01");
    let escritorio = almacen
        .crear_host(
            &DatosHost {
                nombre: "escritorio-01".to_string(),
                direccion: "192.0.2.30".to_string(),
                puerto: 5900,
                tipo: TipoHost::Vnc,
                ..DatosHost::default()
            },
            Origen::Manual,
        )
        .unwrap();
    for (modo, destinos, minutos) in [
        (ModoAgente::Libre, vec![DestinoModo::Todos], 60),
        (ModoAgente::Mirar, vec![], 60),
        (
            ModoAgente::Mirar,
            vec![DestinoModo::Etiqueta("Sin-Agentes".to_string())],
            60,
        ),
        (ModoAgente::Mirar, vec![DestinoModo::Host(escritorio)], 60),
        (ModoAgente::Mirar, vec![DestinoModo::Host(9_999)], 60),
        (ModoAgente::Mirar, vec![DestinoModo::Grupo(9_999)], 60),
        (
            ModoAgente::Mirar,
            vec![DestinoModo::Host(web), DestinoModo::Host(escritorio)],
            60,
        ),
        (ModoAgente::Mirar, vec![DestinoModo::Host(web)], 15),
        (ModoAgente::Libre, vec![DestinoModo::Host(web)], 480),
    ] {
        assert!(
            agentes::dar_modo(conexion, modo, &destinos, minutos, AHORA).is_err(),
            "{modo:?} {destinos:?} {minutos}"
        );
    }
    assert_eq!(contar(&almacen, "MODOS_AGENTES"), 0);
    assert_eq!(contar(&almacen, "MODO_DESTINOS"), 0);
}

#[test]
fn al_borrar_un_host_su_destino_cae_y_el_modo_sigue_sin_destinos() {
    let almacen = almacen();
    let conexion = almacen.conexion();
    let web = crear_host(&almacen, "web-01");
    let id = agentes::dar_modo(
        conexion,
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(web)],
        60,
        AHORA,
    )
    .unwrap();
    almacen.borrar_host(web).unwrap();
    let modo = agentes::obtener_modo(conexion, id).unwrap().unwrap();
    assert!(modo.destinos.is_empty(), "el modo se queda sin destinos");
    assert_eq!(contar(&almacen, "MODO_DESTINOS"), 0);
}

#[test]
fn las_filas_ilegibles_se_saltan_y_nunca_conceden_nada() {
    let almacen = almacen();
    let conexion = almacen.conexion();
    let web = crear_host(&almacen, "web-01");
    let db = crear_host(&almacen, "db-01");
    let bueno = agentes::dar_modo(
        conexion,
        ModoAgente::Mirar,
        &[DestinoModo::Host(web)],
        60,
        AHORA,
    )
    .unwrap();
    let caduca = "2026-12-05T18:00:00+01:00";
    sql(
        &almacen,
        &format!(
            "INSERT INTO MODOS_AGENTES (id, modo, creado_en, caduca_en) VALUES \
             (100, 'shell', '{AHORA}', '{caduca}'), \
             (101, 'libre', '{AHORA}', 'mañana'), \
             (102, 'libre', '{AHORA}', '{caduca}'); \
             INSERT INTO MODO_DESTINOS (modo_id, host_id, grupo_id, etiqueta, todos) VALUES \
             (102, NULL, NULL, NULL, 1), \
             ({bueno}, {db}, NULL, NULL, 2), \
             (102, {db}, NULL, 'prod', 0), \
             ({bueno}, NULL, NULL, 'sin-agentes', 0);"
        ),
    );
    let vigentes = agentes::modos_vigentes(conexion, AHORA).unwrap();
    assert_eq!(
        vigentes.iter().map(|m| m.id).collect::<Vec<_>>(),
        vec![bueno, 102],
        "el modo desconocido y la caducidad ilegible se saltan"
    );
    assert_eq!(
        vigentes[0].destinos,
        vec![DestinoModo::Host(web)],
        "`todos = 2` y la etiqueta `sin-agentes` no cubren nada"
    );
    assert!(
        vigentes[1].destinos.is_empty(),
        "«todos» en un modo libre y dos campos rellenos no cubren nada"
    );
}

#[test]
fn los_envoltorios_del_almacen_hacen_el_flujo_completo_con_el_reloj_real() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    assert_eq!(
        almacen.fijar_clave_agentes(HASH, PREFIJO).unwrap(),
        CambioClave::Creada
    );
    assert_eq!(
        almacen.clave_agentes().unwrap().unwrap().clave_prefijo,
        PREFIJO
    );
    let id = almacen
        .dar_modo_agentes(ModoAgente::ConAprobacion, &[DestinoModo::Host(web)], 60)
        .unwrap();
    assert_eq!(almacen.modos_vigentes_agentes().unwrap().len(), 1);
    assert!(almacen.renovar_modo_agentes(id, 8 * 60).unwrap());
    assert_eq!(almacen.listar_modos_agentes().unwrap().len(), 1);
    assert!(almacen.quitar_modo_agentes(id).unwrap());
    assert!(almacen.listar_modos_agentes().unwrap().is_empty());
    let quitado = almacen.obtener_modo_agentes(id).unwrap().unwrap();
    assert_eq!(quitado.quitado_por.as_deref(), Some(QUITADO_POR_USUARIO));
    // Las fechas escritas por el reloj real son legibles por el propio módulo.
    assert!(chrono::DateTime::parse_from_rfc3339(&quitado.quitado_en.unwrap()).is_ok());
    almacen
        .dar_modo_agentes(ModoAgente::Libre, &[DestinoModo::Host(web)], 15)
        .unwrap();
    assert_eq!(
        almacen.cortar_modos_agentes().unwrap(),
        CorteModos {
            modos: 1,
            libres: 1
        }
    );
}

// -------------------------------------------------------------------- registro

#[test]
fn el_registro_admite_los_ocho_tipos_de_la_fase_18b() {
    assert_eq!(
        registro::TIPOS.len(),
        73,
        "65 de antes y los ocho de la Fase 18b"
    );
    let nuevos = [
        (registro::CLAVE_AGENTES_CREADA, "clave_agentes_creada"),
        (registro::CLAVE_AGENTES_CAMBIADA, "clave_agentes_cambiada"),
        (registro::MODO_AGENTES_DADO, "modo_agentes_dado"),
        (registro::MODO_AGENTES_RENOVADO, "modo_agentes_renovado"),
        (registro::MODO_AGENTES_QUITADO, "modo_agentes_quitado"),
        (registro::AGENTES_MIGRADOS, "agentes_migrados"),
        (registro::AGENTE_LIBRE_FOTO, "agente_libre_foto"),
        (registro::AGENTE_LIBRE_CERRADO, "agente_libre_cerrado"),
    ];
    let almacen = almacen();
    for (constante, texto) in nuevos {
        assert_eq!(constante, texto);
        assert!(registro::TIPOS.contains(&constante), "{texto}");
        registro::anotar(
            almacen.conexion(),
            constante,
            None,
            None,
            "clave magi_ag_AbCd",
            ResultadoRegistro::Ok,
        )
        .unwrap_or_else(|error| panic!("{texto}: {error:#}"));
    }
    assert_eq!(contar(&almacen, "REGISTRO"), 8);
}

#[test]
fn el_modulo_del_almacen_no_escribe_en_el_registro() {
    let almacen = almacen();
    let conexion = almacen.conexion();
    let web = crear_host(&almacen, "web-01");
    agentes::fijar_clave(conexion, HASH, PREFIJO, AHORA).unwrap();
    agentes::fijar_clave(conexion, HASH_OTRO, PREFIJO_OTRO, AHORA).unwrap();
    let id = agentes::dar_modo(
        conexion,
        ModoAgente::Mirar,
        &[DestinoModo::Host(web)],
        60,
        AHORA,
    )
    .unwrap();
    agentes::renovar_modo(conexion, id, 120, AHORA).unwrap();
    agentes::quitar_modo(conexion, id, QUITADO_POR_USUARIO, AHORA).unwrap();
    agentes::cortar_modos(conexion, AHORA).unwrap();
    assert_eq!(
        contar(&almacen, "REGISTRO"),
        0,
        "lo anotan el cliente y el servidor, cuando el efecto ya se ha producido"
    );
}
