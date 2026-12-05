//! Las fichas de agentes y sus permisos son del equipo y no viajan con la
//! sincronización (Fase 18, §3 y checklist «Fichas y permisos son del equipo:
//! no viajan y el `formato` no cambia»): AGENTES, PERMISOS_AGENTE y
//! PERMISO_DESTINOS no llevan `uuid`, `version` ni `vector`, no entran en lo
//! que se exporta, no suben la versión de los hosts que cubren y no cambian el
//! `formato` que se escribe.
//!
//! Todo va contra almacenes en memoria: no se abre ninguna conexión.

use std::path::Path;

use magi_nucleo::almacen::agentes::{
    cortar_permisos, crear_agente, dar_permiso, retirar_agente, DestinoPermiso, NivelAgente,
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
fn las_fichas_y_los_permisos_de_agentes_no_cambian_lo_que_se_exporta() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01", &["produccion"]);
    let db = crear_host(&almacen, "db-01", &[]);
    let (antes, formato_antes) = lo_que_viaja(&almacen);
    assert!(!antes.is_empty(), "el estado local lleva los hosts");

    let ahora = fecha_ahora();
    let conexion = almacen.conexion();
    let claude = crear_agente(
        conexion,
        "claude",
        "pruebas",
        &"a".repeat(64),
        "magi_ag_Ab1Z",
        &ahora,
    )
    .expect("ficha");
    let otro = crear_agente(
        conexion,
        "otro",
        "",
        &"b".repeat(64),
        "magi_ag_Cd2Y",
        &ahora,
    )
    .expect("otra ficha");
    dar_permiso(
        conexion,
        claude,
        NivelAgente::Shell,
        true,
        &[
            DestinoPermiso::Host(web),
            DestinoPermiso::Etiqueta("produccion".to_string()),
        ],
        8,
        &ahora,
    )
    .expect("permiso");
    dar_permiso(
        conexion,
        otro,
        NivelAgente::Mirar,
        false,
        &[DestinoPermiso::Host(db)],
        24,
        &ahora,
    )
    .expect("otro permiso");

    let (despues, formato_despues) = lo_que_viaja(&almacen);
    assert_eq!(
        antes, despues,
        "dar fichas y permisos no cambia ni una versión ni un campo de lo que viaja"
    );
    assert_eq!(formato_antes, formato_despues, "el `formato` no cambia");
}

#[test]
fn retirar_una_ficha_o_cortar_los_permisos_tampoco_cambia_lo_que_viaja() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01", &[]);
    let ahora = fecha_ahora();
    let conexion = almacen.conexion();
    let ficha = crear_agente(
        conexion,
        "claude",
        "",
        &"c".repeat(64),
        "magi_ag_Ef3X",
        &ahora,
    )
    .expect("ficha");
    dar_permiso(
        conexion,
        ficha,
        NivelAgente::Operar,
        false,
        &[DestinoPermiso::Host(web)],
        1,
        &ahora,
    )
    .expect("permiso");
    let (con_permiso, formato) = lo_que_viaja(&almacen);

    assert_eq!(cortar_permisos(conexion, &ahora).expect("cortar"), 1);
    assert!(retirar_agente(conexion, ficha, &ahora).expect("retirar"));

    let (despues, formato_despues) = lo_que_viaja(&almacen);
    assert_eq!(con_permiso, despues);
    assert_eq!(formato, formato_despues);
}

#[test]
fn borrar_un_host_cubierto_por_un_permiso_no_deja_rastro_de_agentes_en_lo_que_viaja() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01", &[]);
    let db = crear_host(&almacen, "db-01", &[]);
    let ahora = fecha_ahora();
    let ficha = crear_agente(
        almacen.conexion(),
        "claude",
        "",
        &"d".repeat(64),
        "magi_ag_Gh4W",
        &ahora,
    )
    .expect("ficha");
    dar_permiso(
        almacen.conexion(),
        ficha,
        NivelAgente::Mirar,
        false,
        &[DestinoPermiso::Host(web), DestinoPermiso::Host(db)],
        8,
        &ahora,
    )
    .expect("permiso");

    // La cascada de PERMISO_DESTINOS al borrar el host no cuenta como una
    // edición de nada que viaje: el borrado deja su lápida como siempre y los
    // demás elementos no cambian.
    almacen.borrar_host(web).expect("borrar host");
    let (texto, _) = lo_que_viaja(&almacen);
    assert!(
        texto.iter().all(|t| !t.contains("claude")),
        "ningún candidato lleva datos de agentes: {texto:?}"
    );
}

#[test]
fn las_tablas_de_agentes_no_estan_entre_las_que_llevan_version() {
    for tabla in Tabla::todas() {
        let nombre = format!("{tabla:?}").to_lowercase();
        assert!(
            !nombre.contains("agente") && !nombre.contains("permiso"),
            "{nombre} no debería versionar datos de agentes"
        );
    }
}

#[test]
fn las_tablas_de_agentes_no_tienen_columnas_de_sincronizacion() {
    let almacen = almacen();
    for tabla in ["AGENTES", "PERMISOS_AGENTE", "PERMISO_DESTINOS"] {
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
