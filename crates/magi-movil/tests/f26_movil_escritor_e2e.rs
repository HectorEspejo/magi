//! Fase 26: el móvil escritor exporta su propio fichero, edita sin perder
//! versiones, deshace borrados y lee y sigue los ajustes de deliberación de
//! otro equipo (formato 6).

mod comun;

use std::sync::Arc;

use comun::{consulta, CarpetaEscritura, PruebaNucleo};
use magi_movil::api::{BorradorHostMovil, ElementoBorradoMovil, TipoHostMovil};
use magi_nucleo::almacen::equipos;
use magi_nucleo::almacen::hosts as almacen_hosts;
use magi_nucleo::almacen::Almacen;
use magi_nucleo::modelo::{DatosHost, Origen};
use magi_nucleo::rutas::{Equipo, Rutas};
use magi_nucleo::sincronizacion::cifrado::ClaveSincronizacion;
use magi_nucleo::sincronizacion::formato::{self, AjustesDeliberacionDocumento, Documento};

const CLAVE: &str = "AGE-SECRET-KEY-1TSKT6QRX7APKJPLTTJUKRXVATA8H7DAX3ZZH8D5SEQ94R2G3YRDSZSYMTS";
const FICHERO: &str = "magi-cccccccc-dddd-4eee-8fff-000000000000.age";
const FIXTURE: &[u8] = include_bytes!(
    "../../../android/app/src/androidTest/assets/flota/magi-cccccccc-dddd-4eee-8fff-000000000000.age"
);

fn fichero_cifrado(clave: &ClaveSincronizacion, documento: &Documento) -> Vec<u8> {
    let json = formato::serializar(documento).expect("serializar");
    let firma = clave.firmar(json.as_bytes()).expect("firmar");
    let plano = formato::componer(&json, &firma, documento.formato);
    clave.cifrar(&plano).expect("cifrar")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn exporta_su_fichero_y_deshace_borrados() {
    let mut prueba = PruebaNucleo::nueva(&[]);
    let carpeta = Arc::new(CarpetaEscritura::nueva(vec![(
        FICHERO.to_string(),
        FIXTURE.to_vec(),
    )]));
    prueba.usar_carpeta(carpeta.clone());
    prueba.arrancar();
    let nucleo = prueba.nucleo().clone();

    nucleo
        .elegir_carpeta("content://prueba/f26".to_string())
        .await
        .expect("elegir carpeta");
    nucleo
        .unir_con_clave(CLAVE.to_string())
        .await
        .expect("unir con clave");
    let hosts = nucleo.inventario_hosts(None).expect("hosts");
    assert_eq!(hosts.len(), 3, "la fixture trae tres hosts");

    let este_uuid = consulta(&nucleo, |almacen| {
        equipos::este(almacen.conexion()).expect("este equipo").uuid
    })
    .expect("consulta");
    let propio = format!("magi-{este_uuid}.age");
    let bytes_antes = carpeta
        .leer_archivo(&propio)
        .expect("fichero propio exportado");
    let nombres = carpeta.nombres();
    assert!(nombres.contains(&propio), "{nombres:?}");
    assert!(nombres.contains(&FICHERO.to_string()), "{nombres:?}");
    assert_eq!(nombres.len(), 2, "no toca ficheros ajenos");

    let web = hosts
        .iter()
        .find(|host| host.nombre == "web-01")
        .expect("web-01");
    let mut borrador = nucleo.borrador_host(web.uuid.clone()).expect("borrador");
    borrador.direccion = "192.0.2.55".to_string();
    nucleo
        .editar_host(web.uuid.clone(), borrador)
        .expect("editar host");
    nucleo.sincronizar_ahora().await.expect("pasada");
    let bytes_despues = carpeta
        .leer_archivo(&propio)
        .expect("fichero propio actualizado");
    assert_ne!(
        bytes_antes, bytes_despues,
        "la edición reexporta el fichero"
    );

    // Crear un host nuevo sin sincronización (inventario propio) y borrarlo con
    // «Deshacer»: mientras está pendiente no se aplica ni sale en el fichero.
    let nuevo = BorradorHostMovil {
        nombre: "nuevo-01".to_string(),
        direccion: "192.0.2.60".to_string(),
        puerto: 22,
        tipo: TipoHostMovil::Ssh,
        usuario: Some("usuario".to_string()),
        escritorio_dominio: None,
        escritorio_opciones_json: "{}".to_string(),
        identidad: "auto".to_string(),
        salto_uuid: None,
        grupo_uuid: None,
        multiplexar: false,
        keepalive_seg: Some(30),
        opciones_extra: String::new(),
        servicios: String::new(),
        etiquetas: vec![],
        verificaciones: None,
        snippet_al_conectar_uuid: None,
        sesiones_persistentes: false,
        clave_movil_id: None,
        portapapeles_remoto: false,
    };
    let uuid_nuevo = nucleo.crear_host(nuevo).expect("crear host");
    nucleo.sincronizar_ahora().await.expect("pasada tras crear");
    let bytes_con_nuevo = carpeta.leer_archivo(&propio).expect("fichero con nuevo");

    let pendiente = nucleo
        .borrar(vec![ElementoBorradoMovil {
            tipo: "host".to_string(),
            uuid: uuid_nuevo.clone(),
            extra: None,
        }])
        .expect("borrado pendiente");
    assert_eq!(pendiente.segundos, 10);
    assert!(
        nucleo
            .inventario_hosts(None)
            .expect("hosts")
            .iter()
            .all(|host| host.uuid != uuid_nuevo),
        "el pendiente no se enseña"
    );
    assert_eq!(
        nucleo
            .aplicar_borrados_pendientes()
            .expect("aplicar vencidos"),
        0,
        "aún no han pasado 10 s"
    );
    nucleo.deshacer_borrado(pendiente.id).expect("deshacer");
    assert!(
        nucleo
            .inventario_hosts(None)
            .expect("hosts")
            .iter()
            .any(|host| host.uuid == uuid_nuevo),
        "deshacer devuelve el host"
    );
    nucleo
        .sincronizar_ahora()
        .await
        .expect("pasada tras deshacer");
    assert_eq!(
        carpeta.leer_archivo(&propio).expect("fichero igual"),
        bytes_con_nuevo,
        "deshacer no cambia el fichero"
    );

    // Aplicar al pasar a segundo plano deja la lápida y reexporta.
    let pendiente = nucleo
        .borrar(vec![ElementoBorradoMovil {
            tipo: "host".to_string(),
            uuid: uuid_nuevo.clone(),
            extra: None,
        }])
        .expect("segundo borrado pendiente");
    let _ = pendiente;
    nucleo
        .aplicar_borrados_pendientes_segundo_plano()
        .expect("aplicar al salir");
    assert!(nucleo
        .inventario_hosts(None)
        .expect("hosts")
        .iter()
        .all(|host| host.uuid != uuid_nuevo));
    nucleo.sincronizar_ahora().await.expect("pasada final");
    let bytes_final = carpeta.leer_archivo(&propio).expect("fichero final");
    assert_ne!(bytes_final, bytes_con_nuevo);
}

fn documento_ajeno(clave: &ClaveSincronizacion) -> (Documento, String) {
    let temporal = tempfile::tempdir().expect("temporal");
    let rutas = Rutas::nuevas(
        temporal.path().join("datos"),
        temporal.path().join("config"),
        temporal.path().join("estado"),
        temporal.path().join("hogar"),
        temporal.path().join("runtime"),
    );
    std::fs::create_dir_all(&rutas.datos).unwrap();
    std::fs::create_dir_all(rutas.dir_ssh()).unwrap();
    let equipo = Equipo::nuevo("portatil", "linux");
    let almacen = Almacen::abrir(&rutas.base_datos(), &equipo, "1.9.0").unwrap();
    let conexion = almacen.conexion();
    almacen_hosts::crear(
        conexion,
        &DatosHost {
            nombre: "remoto-01".to_string(),
            direccion: "192.0.2.90".to_string(),
            ..DatosHost::default()
        },
        Origen::Manual,
    )
    .expect("host remoto");
    let ajustes = AjustesDeliberacionDocumento {
        carga_por_nucleo: 0.8,
        memoria_pct: 85.0,
        disco_pct: 80.0,
        backup_horas: 12,
        salud_max_min: 10,
    };
    let documento = magi_nucleo::sincronizacion::documento_propio_con_publicaciones(
        conexion,
        &rutas,
        "1.9.0",
        &[],
        Some(&ajustes),
    )
    .expect("documento");
    let uuid = documento.equipo.uuid.clone();
    let _bytes = fichero_cifrado(clave, &documento);
    (documento, format!("magi-{uuid}.age"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn lee_formato_6_y_guarda_los_ajustes_publicados() {
    let clave = ClaveSincronizacion::generar();
    let (documento, nombre_fichero) = documento_ajeno(&clave);
    let contenido = fichero_cifrado(&clave, &documento);
    let mut prueba = PruebaNucleo::nueva(&[]);
    let carpeta = Arc::new(CarpetaEscritura::nueva(vec![(
        nombre_fichero.clone(),
        contenido,
    )]));
    prueba.usar_carpeta(carpeta.clone());
    prueba.arrancar();
    let nucleo = prueba.nucleo().clone();
    nucleo
        .elegir_carpeta("content://prueba/formato6".to_string())
        .await
        .unwrap();
    nucleo
        .unir_con_clave(clave.texto().to_string())
        .await
        .unwrap();

    let uuid_portatil = documento.equipo.uuid.clone();
    let equipos = nucleo.equipos_para_seguir().expect("equipos para seguir");
    let portatil = equipos
        .iter()
        .find(|equipo| equipo.equipo_uuid == uuid_portatil)
        .expect("portatil publicado");
    assert_eq!(portatil.carga_por_nucleo, Some(0.8));
    assert_eq!(portatil.backup_horas, Some(12));
    assert_eq!(portatil.salud_max_min, Some(10));
    let publicado = nucleo
        .ajustes_publicados(uuid_portatil.clone())
        .expect("ajustes publicados")
        .expect("publica");
    assert_eq!(publicado.memoria_pct, Some(85.0));
    assert_eq!(publicado.disco_pct, Some(80.0));
    let hosts = nucleo.inventario_hosts(None).unwrap();
    assert!(
        hosts.iter().any(|host| host.nombre == "remoto-01"),
        "{hosts:?}"
    );

    // El fichero propio no publica ajustes ni marcas de sudo.
    let este_uuid = consulta(&nucleo, |almacen| {
        equipos::este(almacen.conexion()).expect("este").uuid
    })
    .unwrap();
    let propio = carpeta
        .leer_archivo(&format!("magi-{este_uuid}.age"))
        .expect("propio");
    let plano = clave.descifrar(&propio).expect("descifrar");
    let claro = formato::separar(&plano).expect("separar");
    let doc_propio = formato::parsear(&claro.json).expect("parsear propio");
    assert_eq!(claro.formato, 1);
    assert!(doc_propio.ajustes_deliberacion.is_none());
    assert!(doc_propio.marca_sudo.is_empty());

    // Un fichero ajeno dañado no borra los últimos ajustes buenos.
    carpeta.poner(&nombre_fichero, b"esto no es un fichero de MAGI".to_vec());
    let _ = nucleo.sincronizar_ahora().await;
    let tras = nucleo
        .equipos_para_seguir()
        .expect("equipos tras pasada")
        .into_iter()
        .find(|equipo| equipo.equipo_uuid == uuid_portatil)
        .expect("sigue el equipo");
    assert_eq!(tras.carga_por_nucleo, Some(0.8));
    assert_eq!(tras.backup_horas, Some(12));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn los_borrados_masivos_preguntan_y_aplican_con_copia() {
    use magi_movil::api::{DecisionBorradosMovil, FaseSincronizacion};
    let clave = ClaveSincronizacion::generar();
    let temporal = tempfile::tempdir().expect("temporal");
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
        &Equipo::nuevo("remoto", "linux"),
        "1.9.0",
    )
    .unwrap();
    let conexion = almacen.conexion();
    let mut ids = Vec::new();
    for indice in 0..10 {
        ids.push(
            almacen_hosts::crear(
                conexion,
                &DatosHost {
                    nombre: format!("host-{indice:02}"),
                    direccion: format!("192.0.2.{}", 10 + indice),
                    ..DatosHost::default()
                },
                Origen::Manual,
            )
            .expect("host"),
        );
    }
    let inicial = magi_nucleo::sincronizacion::documento_propio_con_publicaciones(
        conexion,
        &rutas,
        "1.9.0",
        &[],
        None,
    )
    .expect("documento inicial");
    let uuid_remoto = inicial.equipo.uuid.clone();
    let bytes_inicial = fichero_cifrado(&clave, &inicial);
    // El otro equipo borra 7 de los 10 hosts: deja sus lápidas.
    for id in &ids[3..] {
        almacen.borrar_host(*id).expect("borrar remoto");
    }
    let reducido = magi_nucleo::sincronizacion::documento_propio_con_publicaciones(
        conexion,
        &rutas,
        "1.9.0",
        &[],
        None,
    )
    .expect("documento reducido");
    let bytes_reducido = fichero_cifrado(&clave, &reducido);

    let mut prueba = PruebaNucleo::nueva(&[]);
    let carpeta = Arc::new(CarpetaEscritura::nueva(vec![(
        format!("magi-{uuid_remoto}.age"),
        bytes_inicial,
    )]));
    prueba.usar_carpeta(carpeta.clone());
    prueba.arrancar();
    let nucleo = prueba.nucleo().clone();
    nucleo
        .elegir_carpeta("content://prueba/masivo".to_string())
        .await
        .unwrap();
    nucleo
        .unir_con_clave(clave.texto().to_string())
        .await
        .unwrap();
    assert_eq!(nucleo.inventario_hosts(None).unwrap().len(), 10);

    carpeta.poner(&format!("magi-{uuid_remoto}.age"), bytes_reducido);
    nucleo.sincronizar_ahora().await.expect("pasada con umbral");
    let estado = nucleo.sincronizacion_estado().expect("estado");
    assert_eq!(estado.fase, FaseSincronizacion::EnPausa);
    assert_eq!(estado.hosts_borrados_pendientes.len(), 7);
    let copia = estado.copia_borrados.clone().expect("copia previa");
    assert!(
        std::path::Path::new(&copia).is_file(),
        "copia previa en {copia}"
    );
    assert_eq!(
        nucleo.inventario_hosts(None).unwrap().len(),
        10,
        "no aplica nada aún"
    );

    // «Decidir luego» mantiene la pausa y no exporta.
    nucleo
        .decidir_borrados(DecisionBorradosMovil::Luego)
        .await
        .unwrap();
    let estado = nucleo.sincronizacion_estado().unwrap();
    assert_eq!(estado.fase, FaseSincronizacion::EnPausa);
    assert!(estado.en_pausa);
    assert_eq!(nucleo.inventario_hosts(None).unwrap().len(), 10);

    // Aplicar: borra los 7 y deja la copia previa.
    nucleo
        .decidir_borrados(DecisionBorradosMovil::Aplicar)
        .await
        .expect("aplicar");
    assert_eq!(nucleo.inventario_hosts(None).unwrap().len(), 3);
    let estado = nucleo.sincronizacion_estado().unwrap();
    assert_ne!(estado.fase, FaseSincronizacion::EnPausa);
    assert!(estado.copia_borrados.is_none() || estado.hosts_borrados_pendientes.is_empty());
}
