//! La clave de agentes y los modos son del equipo y no viajan con la
//! sincronización (Fase 18b, §3: «todas propias del equipo: no viajan con la
//! sincronización, no llevan `uuid`, `version` ni `vector`, y el `formato` no
//! cambia»): CLAVE_AGENTES, MODOS_AGENTES y MODO_DESTINOS no entran en lo que
//! se exporta, no suben la versión de los hosts que cubren y no cambian el
//! `formato` que se escribe. La etiqueta `sin-agentes` viaja como siempre, como
//! cualquier etiqueta.
//!
//! Lo que llega de otro equipo tampoco toca estas tablas, salvo por las
//! cascadas de siempre: una lápida de un host o de un grupo quita sus destinos
//! (el modo sigue, sin ellos), y una edición de un host conserva los suyos.
//!
//! Todo va contra almacenes en memoria: no se abre ninguna conexión.

use std::collections::BTreeMap;
use std::path::Path;

use rusqlite::params;
use serde_json::json;

use magi_nucleo::almacen::agentes::{
    cortar_modos, dar_modo, fijar_clave, leer_clave, obtener_modo, quitar_modo, renovar_modo,
    DestinoModo, ModoAgente, QUITADO_POR_USUARIO,
};
use magi_nucleo::almacen::versiones::{self, formatear_version, Tabla};
use magi_nucleo::almacen::Almacen;
use magi_nucleo::escritorio::TipoHost;
use magi_nucleo::modelo::{fecha_ahora, DatosHost, Origen};
use magi_nucleo::sincronizacion::aplicacion::{aplicar, OpcionesAplicacion, ResumenAplicacion};
use magi_nucleo::sincronizacion::elementos::{estado_local, formato_a_escribir};
use magi_nucleo::sincronizacion::formato::{
    Documento, ElementoDocumento, EquipoDocumento, LapidaDocumento,
};
use magi_nucleo::sincronizacion::fusion::fusionar;

/// Hogar de pruebas: el JSON canónico compara rutas bajo este hogar.
const HOGAR: &str = "/home/pruebas-magi";

/// uuid del equipo ajeno que firma los documentos de prueba.
const EQUIPO_AJENO: &str = "bbbbbbbb-bbbb-4bbb-8bbb-bbbbbbbbbbbb";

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

/// Las tres tablas de agentes tal cual están, para comparar antes y después.
fn tablas_de_agentes(almacen: &Almacen) -> Vec<String> {
    let mut filas = Vec::new();
    for tabla in ["CLAVE_AGENTES", "MODOS_AGENTES", "MODO_DESTINOS"] {
        let mut consulta = almacen
            .conexion()
            .prepare(&format!("SELECT * FROM {tabla} ORDER BY id"))
            .expect("consulta");
        let columnas = consulta.column_count();
        let leidas = consulta
            .query_map([], |fila| {
                let valores = (0..columnas)
                    .map(|columna| fila.get::<_, rusqlite::types::Value>(columna))
                    .collect::<rusqlite::Result<Vec<_>>>()?;
                Ok(format!("{tabla} {valores:?}"))
            })
            .expect("filas")
            .collect::<rusqlite::Result<Vec<_>>>()
            .expect("filas");
        filas.extend(leidas);
    }
    filas
}

fn fila_versionada(almacen: &Almacen, tabla: Tabla, id: i64) -> (String, String) {
    almacen
        .conexion()
        .query_row(
            &format!("SELECT uuid, version FROM {} WHERE id = ?1", tabla.nombre()),
            params![id],
            |fila| Ok((fila.get(0)?, fila.get(1)?)),
        )
        .expect("uuid y versión")
}

/// Una versión del equipo ajeno posterior a la local.
fn version_posterior(local: &str) -> (String, BTreeMap<String, i64>) {
    let ms = versiones::ms_de_version(local).expect("versión con la forma esperada") + 1_000;
    (
        formatear_version(ms, EQUIPO_AJENO),
        [(EQUIPO_AJENO.to_string(), ms)].into_iter().collect(),
    )
}

fn datos_host_documento(nombre: &str, direccion: &str) -> serde_json::Value {
    serde_json::to_value(magi_nucleo::sincronizacion::elementos::DatosHost {
        nombre: nombre.to_string(),
        direccion: direccion.to_string(),
        puerto: 22,
        tipo: TipoHost::Ssh,
        escritorio_dominio: None,
        escritorio_opciones: json!({}),
        usuario: Some("usuario".to_string()),
        identidad_ref: None,
        salto: None,
        grupo: None,
        multiplexar: false,
        keepalive_seg: None,
        opciones_extra: String::new(),
        servicios: String::new(),
        origen: "manual".to_string(),
        etiquetas: Vec::new(),
        verificaciones: None,
        snippet_al_conectar: None,
        sesiones_persistentes: false,
    })
    .expect("datos de host a JSON")
}

fn documento_con(elementos: Vec<ElementoDocumento>, lapidas: Vec<LapidaDocumento>) -> Documento {
    Documento {
        formato: 1,
        app: "1.7.0".to_string(),
        equipo: EquipoDocumento {
            uuid: EQUIPO_AJENO.to_string(),
            nombre: "equipo-ajeno".to_string(),
            plataforma: "linux".to_string(),
        },
        generado_en: "2026-12-05T10:00:00+01:00".to_string(),
        reloj_ms: 1_000,
        elementos,
        lapidas,
        huellas: Vec::new(),
        equipos_quitados: Vec::new(),
        marca_sudo: Vec::new(),
        ajustes_deliberacion: None,

        aviso_push: None,
    }
}

/// La lápida, con una versión posterior a la local, de una fila que viaja.
fn lapida_de(
    almacen: &Almacen,
    tabla: Tabla,
    tipo: &str,
    id: i64,
    nombre: &str,
) -> LapidaDocumento {
    let (uuid, version_local) = fila_versionada(almacen, tabla, id);
    let (version, vector) = version_posterior(&version_local);
    LapidaDocumento {
        tipo: tipo.to_string(),
        uuid,
        nombre: nombre.to_string(),
        version,
        vector,
        borrado_en: "2026-12-05T10:00:00+01:00".to_string(),
    }
}

/// Fusiona los documentos con el estado local y aplica el plan, como una
/// pasada de sincronización (sin cifrado ni carpeta).
fn fusionar_y_aplicar(almacen: &Almacen, documentos: &[Documento]) -> ResumenAplicacion {
    let local = estado_local(almacen.conexion(), Path::new(HOGAR)).expect("estado local");
    let plan = fusionar(&local, documentos).expect("fusión");
    aplicar(
        almacen.conexion(),
        &plan,
        &OpcionesAplicacion::default(),
        Path::new(HOGAR),
    )
    .expect("aplicando el plan")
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

/// `sin-agentes` es una etiqueta como cualquier otra: viaja con su host (y en
/// otro equipo lo saca igual de todo modo).
#[test]
fn la_etiqueta_sin_agentes_viaja_como_cualquier_etiqueta() {
    let almacen = almacen();
    crear_host(&almacen, "web-01", &["sin-agentes", "produccion"]);
    let (texto, formato) = lo_que_viaja(&almacen);
    assert!(
        texto
            .iter()
            .any(|t| t.contains("sin-agentes") && t.contains("web-01")),
        "{texto:?}"
    );
    let (_, formato_sin) = {
        let otro = almacen_sin_etiquetas();
        lo_que_viaja(&otro)
    };
    assert_eq!(formato, formato_sin, "la etiqueta no cambia el `formato`");
}

fn almacen_sin_etiquetas() -> Almacen {
    let almacen = almacen();
    crear_host(&almacen, "web-01", &[]);
    almacen
}

/// Una edición de un host que llega de otro equipo lo actualiza en su sitio:
/// conserva su id y, con él, los destinos de los modos que lo nombran. La clave
/// y los modos no cambian.
#[test]
fn una_edicion_de_un_host_que_llega_conserva_sus_destinos_de_modo() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01", &[]);
    let ahora = fecha_ahora();
    fijar_clave(almacen.conexion(), &"c".repeat(64), "magi_ag_Ef3X", &ahora).expect("clave");
    let id = dar_modo(
        almacen.conexion(),
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(web)],
        8 * 60,
        &ahora,
    )
    .expect("modo");
    let antes = tablas_de_agentes(&almacen);

    let (uuid, version_local) = fila_versionada(&almacen, Tabla::Hosts, web);
    let (version, vector) = version_posterior(&version_local);
    let resumen = fusionar_y_aplicar(
        &almacen,
        &[documento_con(
            vec![ElementoDocumento {
                tipo: "host".to_string(),
                uuid,
                version,
                vector,
                datos: datos_host_documento("web-01", "192.0.2.77"),
            }],
            Vec::new(),
        )],
    );
    assert_eq!(resumen.actualizados, 1, "{resumen:?}");
    assert_eq!(
        almacen.obtener_host(web).expect("host").direccion,
        "192.0.2.77"
    );
    assert_eq!(tablas_de_agentes(&almacen), antes, "nada de agentes cambia");
    assert_eq!(
        obtener_modo(almacen.conexion(), id)
            .expect("lectura")
            .expect("modo")
            .destinos,
        vec![DestinoModo::Host(web)]
    );
}

/// Una lápida de un host que llega de otro equipo lo borra y su destino cae en
/// cascada, sin que la importación falle; el modo sigue, con los demás
/// destinos o sin ninguno, y la clave no se toca.
#[test]
fn una_lapida_de_host_que_llega_quita_su_destino_y_no_el_modo() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01", &[]);
    let db = crear_host(&almacen, "db-01", &[]);
    let ahora = fecha_ahora();
    fijar_clave(almacen.conexion(), &"e".repeat(64), "magi_ag_Ij5V", &ahora).expect("clave");
    let ambos = dar_modo(
        almacen.conexion(),
        ModoAgente::Mirar,
        &[DestinoModo::Host(web), DestinoModo::Host(db)],
        8 * 60,
        &ahora,
    )
    .expect("modo");
    let solo_web = dar_modo(
        almacen.conexion(),
        ModoAgente::Libre,
        &[DestinoModo::Host(web)],
        60,
        &ahora,
    )
    .expect("libre");

    let lapida = lapida_de(&almacen, Tabla::Hosts, "host", web, "web-01");
    let resumen = fusionar_y_aplicar(&almacen, &[documento_con(Vec::new(), vec![lapida])]);
    assert_eq!(resumen.borrados, 1, "{resumen:?}");
    assert!(almacen.obtener_host(web).is_err(), "el host ya no existe");

    let modo = |id| {
        obtener_modo(almacen.conexion(), id)
            .expect("lectura")
            .expect("el modo sigue")
    };
    assert_eq!(modo(ambos).destinos, vec![DestinoModo::Host(db)]);
    assert!(modo(solo_web).destinos.is_empty(), "no cubre nada");
    assert!(!modo(solo_web).esta_quitado());
    assert_eq!(
        leer_clave(almacen.conexion())
            .expect("lectura")
            .expect("clave")
            .clave_prefijo,
        "magi_ag_Ij5V"
    );
}

/// Lo mismo con un grupo: su destino cae; sus hosts siguen, sin grupo, y los
/// destinos que los nombran a ellos no cambian.
#[test]
fn una_lapida_de_grupo_que_llega_quita_su_destino() {
    let almacen = almacen();
    let grupo = almacen.crear_grupo("produccion").expect("grupo");
    let web = almacen
        .crear_host(
            &DatosHost {
                nombre: "web-01".to_string(),
                direccion: "192.0.2.10".to_string(),
                usuario: Some("usuario".to_string()),
                grupo_id: Some(grupo),
                ..DatosHost::default()
            },
            Origen::Manual,
        )
        .expect("host en el grupo");
    let ahora = fecha_ahora();
    let por_grupo = dar_modo(
        almacen.conexion(),
        ModoAgente::ConAprobacion,
        &[DestinoModo::Grupo(grupo), DestinoModo::Todos],
        8 * 60,
        &ahora,
    )
    .expect("modo");
    let por_host = dar_modo(
        almacen.conexion(),
        ModoAgente::Mirar,
        &[DestinoModo::Host(web)],
        8 * 60,
        &ahora,
    )
    .expect("modo del host");

    let lapida = lapida_de(&almacen, Tabla::Grupos, "grupo", grupo, "produccion");
    fusionar_y_aplicar(&almacen, &[documento_con(Vec::new(), vec![lapida])]);
    assert!(
        almacen.listar_grupos().expect("grupos").is_empty(),
        "el grupo ya no existe"
    );
    let destinos = |id| {
        obtener_modo(almacen.conexion(), id)
            .expect("lectura")
            .expect("el modo sigue")
            .destinos
    };
    assert_eq!(destinos(por_grupo), vec![DestinoModo::Todos]);
    assert_eq!(destinos(por_host), vec![DestinoModo::Host(web)]);
    assert_eq!(almacen.obtener_host(web).expect("host").grupo_id, None);
}

/// Un host nuevo que llega de otro equipo no trae nada de agentes: las tres
/// tablas quedan igual.
#[test]
fn importar_un_host_nuevo_no_toca_la_clave_ni_los_modos() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01", &["produccion"]);
    let ahora = fecha_ahora();
    fijar_clave(almacen.conexion(), &"f".repeat(64), "magi_ag_Kl6U", &ahora).expect("clave");
    dar_modo(
        almacen.conexion(),
        ModoAgente::Mirar,
        &[
            DestinoModo::Etiqueta("produccion".to_string()),
            DestinoModo::Host(web),
        ],
        60,
        &ahora,
    )
    .expect("modo");
    let antes = tablas_de_agentes(&almacen);
    let (_, version_local) = fila_versionada(&almacen, Tabla::Hosts, web);
    let (version, vector) = version_posterior(&version_local);
    let resumen = fusionar_y_aplicar(
        &almacen,
        &[documento_con(
            vec![ElementoDocumento {
                tipo: "host".to_string(),
                uuid: "99999999-aaaa-4aaa-8aaa-999999999999".to_string(),
                version,
                vector,
                datos: datos_host_documento("demo-remoto", "192.0.2.88"),
            }],
            Vec::new(),
        )],
    );
    assert_eq!(resumen.creados, 1, "{resumen:?}");
    assert_eq!(tablas_de_agentes(&almacen), antes);
}
