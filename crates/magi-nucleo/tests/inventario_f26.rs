//! Pruebas de la Fase 26 en el núcleo: validación compartida, ediciones con
//! versión y vector, etiquetas, grupos y formato 6 de sincronización.

use magi_nucleo::almacen::versiones::Tabla;
use magi_nucleo::almacen::{self, movil as movil_bd, Almacen};
use magi_nucleo::inventario::editar::{self, ExtrasHost};
use magi_nucleo::inventario::validar;
use magi_nucleo::modelo::{DatosHost, DatosTunel, Origen, TipoTunel};
use magi_nucleo::rutas::{Equipo, Rutas};
use magi_nucleo::sincronizacion::formato::{self, AjustesDeliberacionDocumento};
use magi_nucleo::sincronizacion::{documento_propio_con_publicaciones, hash_canonico};
use magi_nucleo::snippets::DatosSnippet;

fn host(nombre: &str, direccion: &str) -> DatosHost {
    DatosHost {
        nombre: nombre.to_string(),
        direccion: direccion.to_string(),
        usuario: Some("usuario".to_string()),
        ..DatosHost::default()
    }
}

fn uuid_de(conexion: &rusqlite::Connection, tabla: Tabla, id: i64) -> String {
    movil_bd::uuid_por_id(conexion, tabla)
        .expect("uuid de la tabla")
        .get(&id)
        .cloned()
        .expect("fila con uuid")
}

fn version_y_vector(conexion: &rusqlite::Connection, tabla: Tabla, id: i64) -> (String, String) {
    conexion
        .query_row(
            &format!(
                "SELECT version, vector FROM {} WHERE id = ?1",
                tabla.nombre()
            ),
            [id],
            |fila| Ok((fila.get(0)?, fila.get(1)?)),
        )
        .expect("versión y vector")
}

#[test]
fn la_validacion_del_host_da_todos_los_campos_y_no_solo_el_primero() {
    let almacen = Almacen::abrir_en_memoria().expect("almacén");
    let c = almacen.conexion();
    let primero = editar::guardar_host(
        c,
        None,
        &host("web-01", "192.0.2.10"),
        &ExtrasHost::default(),
        Origen::Manual,
    )
    .expect("primer host");
    let segundo = editar::guardar_host(
        c,
        None,
        &host("db-01", "192.0.2.11"),
        &ExtrasHost::default(),
        Origen::Manual,
    )
    .expect("segundo host");
    // db-01 salta a web-01 y web-01 intenta saltar a db-01: ciclo.
    let mut datos_db = host("db-01", "192.0.2.11");
    datos_db.salto_host_id = Some(primero);
    editar::guardar_host(
        c,
        Some(&uuid_de(c, Tabla::Hosts, segundo)),
        &datos_db,
        &ExtrasHost::default(),
        Origen::Manual,
    )
    .expect("salto válido");

    let mut malo = host("db-01", "192.0.2.12");
    malo.puerto = 0;
    malo.salto_host_id = Some(segundo);
    let errores = validar::validar_host(c, Some(primero), &mut malo);
    assert!(errores.iter().any(|e| e.campo == "nombre"), "{errores:?}");
    assert!(errores.iter().any(|e| e.campo == "puerto"), "{errores:?}");
    assert!(errores.iter().any(|e| e.campo == "salto"), "{errores:?}");
    // Un puerto 70000 no llega como u16, pero el móvil lo filtra antes de
    // convertir; aquí probamos el resto de reglas compartidas.
    assert!(errores.iter().all(|e| !e.mensaje.is_empty()));

    let mut tunel = DatosTunel {
        host_id: segundo,
        nombre: "web".to_string(),
        tipo: TipoTunel::Local,
        escucha: "127.0.0.1:8080".to_string(),
        destino: Some("127.0.0.1:80".to_string()),
        automatico: false,
    };
    let (errores, avisos) = validar::validar_tunel(c, None, &tunel);
    assert!(errores.is_empty(), "{errores:?}");
    assert!(avisos.is_empty(), "{avisos:?}");
    tunel.escucha = "0.0.0.0:8080".to_string();
    let (_, avisos) = validar::validar_tunel(c, None, &tunel);
    assert!(!avisos.is_empty(), "una escucha no local tiene aviso");
    tunel.host_id = primero;
    tunel.tipo = TipoTunel::Dinamico;
    tunel.destino = None;
    tunel.escucha = "127.0.0.1:8080".to_string();
    let (errores, _) = validar::validar_tunel(c, None, &tunel);
    assert!(errores.is_empty(), "{errores:?}");
    tunel.nombre = " ".to_string();
    let (errores, _) = validar::validar_tunel(c, None, &tunel);
    assert!(errores.iter().any(|e| e.campo == "nombre"), "{errores:?}");

    let snippet = DatosSnippet {
        nombre: "estado".to_string(),
        comando: "systemctl status nginx".to_string(),
        descripcion: String::new(),
        etiquetas: vec![],
        critico: false,
        timeout_seg: 0,
        parar_al_fallo: false,
        destinos: vec![],
    };
    let errores = validar::validar_snippet(c, None, &snippet);
    assert!(errores.iter().any(|e| e.campo == "timeout"), "{errores:?}");
    assert!(errores.iter().any(|e| e.campo == "destinos"), "{errores:?}");
    assert!(
        validar::validar_host(c, None, &mut host("web-01", "192.0.2.10"))
            .iter()
            .any(|e| e.campo == "nombre")
    );
}

#[test]
fn editar_un_host_sube_version_y_vector_y_borrar_grupo_cuenta_como_edicion() {
    let almacen = Almacen::abrir_en_memoria().expect("almacén");
    let c = almacen.conexion();
    let equipo = almacen::equipos::este(c).expect("este equipo").uuid;
    let id = editar::guardar_host(
        c,
        None,
        &host("web-01", "192.0.2.10"),
        &ExtrasHost::default(),
        Origen::Manual,
    )
    .expect("host");
    let uuid = uuid_de(c, Tabla::Hosts, id);
    let (v0, vec0) = version_y_vector(c, Tabla::Hosts, id);

    let mut editado = host("web-01", "192.0.2.20");
    editado.etiquetas = vec!["web".to_string()];
    editar::guardar_host(
        c,
        Some(&uuid),
        &editado,
        &ExtrasHost::default(),
        Origen::Manual,
    )
    .expect("editar host");
    let (v1, vec1) = version_y_vector(c, Tabla::Hosts, id);
    assert_ne!(v0, v1);
    assert_ne!(vec0, vec1);
    let vector: serde_json::Value = serde_json::from_str(&vec1).expect("vector JSON");
    assert!(vector.get(&equipo).is_some(), "{vec1}");

    let grupo_uuid = editar::crear_grupo(c, "producción").expect("grupo");
    let movidos = editar::mover_hosts_a_grupo(c, std::slice::from_ref(&uuid), Some(&grupo_uuid))
        .expect("mover");
    assert_eq!(movidos, 1);
    let (v2, vec2) = version_y_vector(c, Tabla::Hosts, id);
    assert_ne!(v1, v2);
    assert_ne!(vec1, vec2);

    let renombrado = editar::renombrar_grupo(c, &grupo_uuid, "prod");
    assert!(renombrado.is_ok());
    editar::borrar_grupo(c, &grupo_uuid).expect("borrar grupo");
    let host = almacen.obtener_host(id).expect("host");
    assert!(host.grupo_id.is_none());
    let (v3, vec3) = version_y_vector(c, Tabla::Hosts, id);
    assert_ne!(v2, v3, "el SET NULL del grupo es edición del host");
    assert_ne!(vec2, vec3);
}

#[test]
fn renombrar_y_quitar_etiquetas_cuentan_todos_los_usos_y_avisan_de_sin_agentes() {
    let almacen = Almacen::abrir_en_memoria().expect("almacén");
    let c = almacen.conexion();
    let mut datos = host("web-01", "192.0.2.10");
    datos.etiquetas = vec!["web".to_string(), "sin-agentes".to_string()];
    let id = editar::guardar_host(c, None, &datos, &ExtrasHost::default(), Origen::Manual).unwrap();
    let uuid_host = uuid_de(c, Tabla::Hosts, id);
    let mut snippet = DatosSnippet {
        nombre: "despliegue".to_string(),
        comando: "echo hola".to_string(),
        descripcion: String::new(),
        etiquetas: vec!["web".to_string()],
        critico: false,
        timeout_seg: 60,
        parar_al_fallo: false,
        destinos: vec![magi_nucleo::snippets::Destino::Etiqueta("web".to_string())],
    };
    let uuid_snippet = editar::guardar_snippet(c, None, &snippet).expect("snippet");
    let id_snippet = movil_bd::id_por_uuid(c, Tabla::Snippets, &uuid_snippet)
        .unwrap()
        .unwrap();
    let (vs0, vecs0) = version_y_vector(c, Tabla::Snippets, id_snippet);
    let (vh0, _) = version_y_vector(c, Tabla::Hosts, id);

    let resultado = editar::renombrar_etiqueta(c, "web", "frontend").expect("renombrar");
    assert_eq!(resultado.hosts, 1);
    assert_eq!(resultado.snippets, 1);
    assert!(!resultado.aviso_sin_agentes);
    let host_actual = almacen.obtener_host(id).unwrap();
    assert!(host_actual.etiquetas.contains(&"frontend".to_string()));
    assert!(!host_actual.etiquetas.contains(&"web".to_string()));
    let (vh1, _) = version_y_vector(c, Tabla::Hosts, id);
    assert_ne!(vh0, vh1);
    let (vs1, vecs1) = version_y_vector(c, Tabla::Snippets, id_snippet);
    assert_ne!(vs0, vs1);
    assert_ne!(vecs0, vecs1);
    let (etiquetas_destino, etiquetas_snippet): (i64, String) = c
        .query_row(
            "SELECT (SELECT COUNT(*) FROM SNIPPET_DESTINOS WHERE etiqueta = 'frontend'),
                    (SELECT etiquetas FROM SNIPPETS WHERE id = ?1)",
            [id_snippet],
            |fila| Ok((fila.get(0)?, fila.get(1)?)),
        )
        .unwrap();
    assert_eq!(etiquetas_destino, 1);
    assert!(etiquetas_snippet
        .split_whitespace()
        .any(|e| e == "frontend"));

    let aviso =
        editar::renombrar_etiqueta(c, "sin-agentes", "equipo").expect("renombrar sin-agentes");
    assert!(aviso.aviso_sin_agentes);
    let quitado = editar::quitar_etiqueta(c, "frontend").expect("quitar");
    assert_eq!(quitado.hosts, 1);
    assert_eq!(quitado.snippets, 1);
    assert!(
        almacen.obtener_host(id).unwrap().etiquetas.is_empty()
            || !almacen
                .obtener_host(id)
                .unwrap()
                .etiquetas
                .contains(&"frontend".to_string())
    );
    // El snippet sigue existiendo como destino vacío: la etiqueta ya no está.
    let destinos: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM SNIPPET_DESTINOS WHERE snippet_id = ?1 AND etiqueta = 'frontend'",
            [id_snippet],
            |f| f.get(0),
        )
        .unwrap();
    assert_eq!(destinos, 0);
    let _ = &mut snippet;
    let _ = uuid_host;
}

#[test]
fn el_formato_6_solo_sale_con_ajustes_y_conserva_el_minimo() {
    let temporal = tempfile::tempdir().unwrap();
    let rutas = Rutas::nuevas(
        temporal.path().join("datos"),
        temporal.path().join("config"),
        temporal.path().join("estado"),
        temporal.path().join("hogar"),
        temporal.path().join("runtime"),
    );
    std::fs::create_dir_all(&rutas.datos).unwrap();
    std::fs::create_dir_all(rutas.dir_ssh()).unwrap();
    let almacen = Almacen::abrir(
        &rutas.base_datos(),
        &Equipo::nuevo("portatil", "linux"),
        "1.9.0",
    )
    .unwrap();
    let c = almacen.conexion();
    assert_eq!(formato::FORMATO_MAXIMO, 7);

    let sin = documento_propio_con_publicaciones(c, &rutas, "1.9.0", &[], None).unwrap();
    assert_eq!(sin.formato, 1);
    assert!(sin.ajustes_deliberacion.is_none());
    let con_marcas = formato::MarcaSudoDocumento {
        host: "0f1e2d3c-2222-4b3a-9c1d-abcdef012345".to_string(),
        tipo: "via_libre".to_string(),
        motivo: "claude".to_string(),
        desde: 1,
        ptrace: false,
    };
    let con_marca =
        documento_propio_con_publicaciones(c, &rutas, "1.9.0", &[con_marcas], None).unwrap();
    assert_eq!(con_marca.formato, 5);
    assert_eq!(
        magi_nucleo::sincronizacion::elementos::formato_a_escribir_con_marcas_y_ajustes(
            c, true, false
        )
        .unwrap(),
        5
    );
    assert_eq!(
        magi_nucleo::sincronizacion::elementos::formato_a_escribir_con_marcas_y_ajustes(
            c, false, true
        )
        .unwrap(),
        6
    );
    assert_eq!(
        magi_nucleo::sincronizacion::elementos::formato_a_escribir_con_marcas_y_ajustes(
            c, true, true
        )
        .unwrap(),
        6
    );
    assert_eq!(
        magi_nucleo::sincronizacion::elementos::formato_a_escribir_con_marcas_y_ajustes(
            c, false, false
        )
        .unwrap(),
        1
    );

    let ajustes = AjustesDeliberacionDocumento {
        carga_por_nucleo: 0.8,
        memoria_pct: 85.0,
        disco_pct: 80.0,
        backup_horas: 12,
        salud_max_min: 10,
    };
    assert!(!ajustes.es_por_defecto());
    assert!(AjustesDeliberacionDocumento::default().es_por_defecto());
    let con = documento_propio_con_publicaciones(c, &rutas, "1.9.0", &[], Some(&ajustes)).unwrap();
    assert_eq!(con.formato, 6);
    assert_eq!(con.ajustes_deliberacion.as_ref(), Some(&ajustes));
    let json = formato::serializar(&con).unwrap();
    let leido = formato::parsear(&json).unwrap();
    assert_eq!(leido.formato, 6);
    assert_eq!(leido.ajustes_deliberacion, Some(ajustes));
    assert_ne!(hash_canonico(&sin).unwrap(), hash_canonico(&con).unwrap());

    // Un formato más nuevo no se lee; el 5 y el 6 sí.
    let mut futuro = sin.clone();
    futuro.formato = formato::FORMATO_MAXIMO + 1;
    assert!(formato::parsear(&formato::serializar(&futuro).unwrap()).is_err());
    // Los ajustes inválidos se rechazan en el documento.
    let mut invalido = con.clone();
    if let Some(a) = invalido.ajustes_deliberacion.as_mut() {
        a.memoria_pct = 150.0;
    }
    assert!(formato::parsear(&formato::serializar(&invalido).unwrap()).is_err());
}
