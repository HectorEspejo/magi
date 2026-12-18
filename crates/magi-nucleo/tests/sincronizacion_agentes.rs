//! La clave de agentes y los modos son del equipo y no viajan con la
//! sincronización (Fase 18b, §3: «todas propias del equipo: no viajan con la
//! sincronización, no llevan `uuid`, `version` ni `vector`, y el `formato` no
//! cambia»): CLAVE_AGENTES, MODOS_AGENTES y MODO_DESTINOS no entran en lo que
//! se exporta, no suben la versión de los hosts que cubren y no cambian el
//! `formato` que se escribe. La etiqueta `sin-agentes` viaja como siempre, como
//! cualquier etiqueta.
//!
//! Todo va contra almacenes en memoria: no se abre ninguna conexión.
//!
//! CONTRATO-S1-ALMACEN: la pista del almacén amplía estas pruebas si hace falta
//! (por ejemplo, con una vía libre cortada).

use std::path::Path;

use magi_nucleo::almacen::agentes::{
    cortar_modos, dar_modo, fijar_clave, quitar_modo, renovar_modo, DestinoModo, ModoAgente,
    QUITADO_POR_USUARIO,
};
use magi_nucleo::almacen::versiones::Tabla;
use magi_nucleo::almacen::Almacen;
use magi_nucleo::modelo::{fecha_ahora, DatosHost, Origen};
use magi_nucleo::sincronizacion::elementos::{estado_local, formato_a_escribir};

/// Hogar de pruebas: el JSON canónico compara rutas bajo este hogar.
const HOGAR: &str = "/home/pruebas-magi";

fn almacen() -> Almacen {
    Almacen::abrir_en_memoria().expect("almacén en memoria")
}

fn crear_host(almacen: &Almacen, nombre: &str, etiquetas: &[&str]) -> i64 {
    almacen
        .crear_host(
            &DatosHost {
                nombre: nombre.to_string(),
                direccion: "192.0.2.10".to_string(),
                usuario: Some("usuario".to_string()),
                etiquetas: etiquetas.iter().map(|e| (*e).to_string()).collect(),
                ..DatosHost::default()
            },
            Origen::Manual,
        )
        .expect("host ssh")
}

/// Lo que esta sincronización exportaría del almacén: todos los candidatos
/// (con su versión y su JSON canónico) y el `formato` que se escribiría.
fn lo_que_viaja(almacen: &Almacen) -> (Vec<String>, u32) {
    let candidatos = estado_local(almacen.conexion(), Path::new(HOGAR)).expect("estado local");
    let mut texto: Vec<String> = candidatos.iter().map(|c| format!("{c:?}")).collect();
    texto.sort();
    let formato = formato_a_escribir(almacen.conexion()).expect("formato");
    (texto, formato)
}

#[test]
fn la_clave_y_los_modos_de_agentes_no_cambian_lo_que_se_exporta() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01", &["produccion"]);
    let db = crear_host(&almacen, "db-01", &[]);
    let grupo = almacen.crear_grupo("pruebas").expect("grupo");
    let (antes, formato_antes) = lo_que_viaja(&almacen);
    assert!(!antes.is_empty(), "el estado local lleva los hosts");

    let ahora = fecha_ahora();
    let conexion = almacen.conexion();
    fijar_clave(conexion, &"a".repeat(64), "magi_ag_Ab1Z", &ahora).expect("clave");
    dar_modo(
        conexion,
        ModoAgente::Libre,
        &[
            DestinoModo::Host(web),
            DestinoModo::Etiqueta("produccion".to_string()),
            DestinoModo::Grupo(grupo),
        ],
        60,
        &ahora,
    )
    .expect("modo libre");
    dar_modo(
        conexion,
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(db)],
        24 * 60,
        &ahora,
    )
    .expect("modo con aprobación");
    dar_modo(
        conexion,
        ModoAgente::Mirar,
        &[DestinoModo::Todos],
        8 * 60,
        &ahora,
    )
    .expect("mirar en todos");
    // Rehacer la clave tampoco cambia nada de lo que viaja.
    fijar_clave(conexion, &"b".repeat(64), "magi_ag_Cd2Y", &ahora).expect("clave nueva");

    let (despues, formato_despues) = lo_que_viaja(&almacen);
    assert_eq!(
        antes, despues,
        "la clave y los modos no cambian ni una versión ni un campo de lo que viaja"
    );
    assert_eq!(formato_antes, formato_despues, "el `formato` no cambia");
}

#[test]
fn renovar_quitar_o_cortar_los_modos_tampoco_cambia_lo_que_viaja() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01", &[]);
    let ahora = fecha_ahora();
    let conexion = almacen.conexion();
    let uno = dar_modo(
        conexion,
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(web)],
        60,
        &ahora,
    )
    .expect("modo");
    dar_modo(
        conexion,
        ModoAgente::Libre,
        &[DestinoModo::Host(web)],
        15,
        &ahora,
    )
    .expect("libre");
    dar_modo(
        conexion,
        ModoAgente::Mirar,
        &[DestinoModo::Todos],
        60,
        &ahora,
    )
    .expect("todos");
    let (con_modos, formato) = lo_que_viaja(&almacen);

    assert!(renovar_modo(conexion, uno, 8 * 60, &ahora).expect("renovar"));
    assert!(quitar_modo(conexion, uno, QUITADO_POR_USUARIO, &ahora).expect("quitar"));
    let corte = cortar_modos(conexion, &ahora).expect("cortar");
    assert_eq!((corte.modos, corte.libres), (2, 1));

    let (despues, formato_despues) = lo_que_viaja(&almacen);
    assert_eq!(con_modos, despues);
    assert_eq!(formato, formato_despues);
}

#[test]
fn borrar_un_host_cubierto_por_un_modo_no_deja_rastro_de_agentes_en_lo_que_viaja() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01", &[]);
    let db = crear_host(&almacen, "db-01", &[]);
    let ahora = fecha_ahora();
    fijar_clave(almacen.conexion(), &"d".repeat(64), "magi_ag_Gh4W", &ahora).expect("clave");
    dar_modo(
        almacen.conexion(),
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(web), DestinoModo::Host(db)],
        8 * 60,
        &ahora,
    )
    .expect("modo");

    // La cascada de MODO_DESTINOS al borrar el host no cuenta como una edición
    // de nada que viaje: el borrado deja su lápida como siempre y los demás
    // elementos no cambian.
    almacen.borrar_host(web).expect("borrar host");
    let (texto, _) = lo_que_viaja(&almacen);
    assert!(
        texto
            .iter()
            .all(|t| !t.contains("magi_ag_") && !t.contains("con_aprobacion")),
        "ningún candidato lleva datos de agentes: {texto:?}"
    );
}

#[test]
fn las_tablas_de_agentes_no_estan_entre_las_que_llevan_version() {
    for tabla in Tabla::todas() {
        let nombre = format!("{tabla:?}").to_lowercase();
        assert!(
            !nombre.contains("agente") && !nombre.contains("modo") && !nombre.contains("clave"),
            "{nombre} no debería versionar datos de agentes"
        );
    }
}

#[test]
fn las_tablas_de_agentes_no_tienen_columnas_de_sincronizacion() {
    let almacen = almacen();
    for tabla in ["CLAVE_AGENTES", "MODOS_AGENTES", "MODO_DESTINOS"] {
        let mut consulta = almacen
            .conexion()
            .prepare(&format!("PRAGMA table_info({tabla})"))
            .expect("table_info");
        let columnas: Vec<String> = consulta
            .query_map([], |fila| fila.get::<_, String>(1))
            .expect("columnas")
            .map(|c| c.expect("columna"))
            .collect();
        assert!(!columnas.is_empty(), "{tabla} existe");
        for prohibida in ["uuid", "version", "vector"] {
            assert!(
                !columnas.iter().any(|c| c == prohibida),
                "{tabla} no lleva la columna {prohibida}: {columnas:?}"
            );
        }
    }
}
