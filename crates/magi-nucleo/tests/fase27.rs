//! Pruebas de la Fase 27 en el núcleo: migración 16, `usada_en`, `formato` 7
//! con `aviso_push`, lectura del estado con `@magi_ficha`, entradas de aviso y
//! contenido de los avisos.

use magi_nucleo::almacen::Almacen;
use magi_nucleo::modelo::{DatosHost, Origen};
use magi_nucleo::rutas::Rutas;
use magi_nucleo::sesiones_persistentes::aviso::parsear;
use magi_nucleo::sesiones_persistentes::avisos::{
    config_para_host, direccion_valida, id_de_equipo, servidor_de_direccion, AvisoPush,
};
use magi_nucleo::sesiones_persistentes::lectura::leer_estado;
use magi_nucleo::sesiones_persistentes::{DatosFicha, OrigenFicha, ServidorTmux};
use magi_nucleo::sincronizacion::documento_propio;

fn host(almacen: &Almacen, nombre: &str) -> i64 {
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
        .expect("host")
}

fn rutas(dir: &std::path::Path) -> Rutas {
    Rutas::nuevas(
        dir.join("datos"),
        dir.join("config"),
        dir.join("estado"),
        dir.join("hogar"),
        dir.join("runtime"),
    )
}

#[test]
fn la_migracion_16_anade_aviso_push_y_usada_en() {
    let almacen = Almacen::abrir_en_memoria().expect("almacén");
    let c = almacen.conexion();
    let columnas = |tabla: &str| -> Vec<String> {
        let mut s = c.prepare(&format!("PRAGMA table_info({tabla})")).unwrap();
        let filas = s.query_map([], |fila| fila.get::<_, String>(1)).unwrap();
        filas.map(Result::unwrap).collect()
    };
    assert!(columnas("EQUIPOS").contains(&"aviso_push_json".to_string()));
    assert!(columnas("SESIONES_PERSISTENTES").contains(&"usada_en".to_string()));
    let version: i64 = c
        .query_row("PRAGMA user_version", [], |fila| fila.get(0))
        .unwrap();
    assert_eq!(version, 16);
}

#[test]
fn usada_en_ordena_las_recientes_y_no_sale_de_este_equipo() {
    let almacen = Almacen::abrir_en_memoria().expect("almacén");
    let host_id = host(&almacen, "db-01");
    let datos = |nombre: &str| DatosFicha {
        nombre: nombre.to_string(),
        carpeta: None,
        comando: None,
        comando_reanudar: None,
        nota: None,
        origen: OrigenFicha::Manual,
        creada_por: "plegable".to_string(),
    };
    let una = almacen.crear_ficha(host_id, &datos("una")).unwrap();
    let otra = almacen.crear_ficha(host_id, &datos("otra")).unwrap();
    almacen.marcar_ficha_usada(una, 100).unwrap();
    almacen.marcar_ficha_usada(otra, 200).unwrap();
    let recientes = almacen.fichas_recientes(4).unwrap();
    assert_eq!(
        recientes
            .iter()
            .map(|f| f.nombre.as_str())
            .collect::<Vec<_>>(),
        vec!["otra", "una"]
    );
    assert_eq!(recientes[0].usada_en, Some(200));
}

#[test]
fn formato_7_solo_mientras_hay_aviso_push() {
    let dir = tempfile::tempdir().unwrap();
    let rutas = rutas(dir.path());
    let almacen = Almacen::abrir_en_memoria().expect("almacén");
    let _ = host(&almacen, "web-01");
    let sin = documento_propio(almacen.conexion(), &rutas, "0.5.0").unwrap();
    assert_eq!(sin.formato, 1);
    assert!(sin.aviso_push.is_none());

    almacen
        .fijar_aviso_push_propio(Some("https://ntfy.sh/upPrueba1"), 123)
        .unwrap();
    let con = documento_propio(almacen.conexion(), &rutas, "0.5.0").unwrap();
    assert_eq!(con.formato, 7);
    let aviso = con.aviso_push.clone().expect("aviso en el documento");
    assert_eq!(aviso.direccion, "https://ntfy.sh/upPrueba1");
    assert_eq!(aviso.desde, 123);
    assert_eq!(con.equipos_quitados.len(), 0);

    // Un documento con formato 7 y aviso inválido se rechaza entero.
    let mut malo = con.clone();
    malo.aviso_push.as_mut().unwrap().direccion = "https://ejemplo.org/a b".to_string();
    assert!(magi_nucleo::sincronizacion::formato::serializar(&malo)
        .and_then(|texto| magi_nucleo::sincronizacion::formato::parsear(&texto))
        .is_err());

    almacen.fijar_aviso_push_propio(None, 456).unwrap();
    let apagado = documento_propio(almacen.conexion(), &rutas, "0.5.0").unwrap();
    assert!(apagado.aviso_push.is_none());
    assert!(apagado.formato < 7);
}

#[test]
fn direcciones_y_equipos_de_aviso() {
    for valida in [
        "https://ntfy.sh/upAbC?up=1",
        "http://192.0.2.10:8080/magi/abc",
        "https://[2001:db8::1]:8443/up/x_y.z~%20-",
    ] {
        assert!(direccion_valida(valida), "{valida}");
    }
    for invalida in [
        "",
        "ftp://ejemplo.org/x",
        "https://ejemplo.org/a b",
        "https://ejemplo.org/a#b",
    ] {
        assert!(!direccion_valida(invalida), "{invalida}");
    }
    assert_eq!(
        servidor_de_direccion("https://ntfy.sh/up/x").as_deref(),
        Some("https://ntfy.sh")
    );
    assert_eq!(
        id_de_equipo("AAAAAAAA-BBBB-4CCC-8DDD-EEEEEEEEEEEE").as_deref(),
        Some("aaaaaaaabbbb4ccc8dddeeeeeeeeeeee")
    );
    assert!(AvisoPush {
        direccion: "https://ntfy.sh/up".to_string(),
        desde: 10,
    }
    .valida());
}

#[test]
fn estado_lee_curl_aviso_y_ficha_y_acepta_salida_antigua() {
    let sep = '\u{1f}';
    let actual = format!(
        "MAGI_TMUX=tmux 3.5\nMAGI_AHORA=1700000000\nMAGI_CURL=si\nMAGI_AVISO=1700000001 429\n\
         MAGI_SES{sep}magi{sep}api{sep}$1{sep}0{sep}plegable{sep}1700000000{sep}1700000000{sep}0{sep}1{sep}claude{sep}12345678-1234-4123-8123-123456789abc\n"
    );
    let leida = leer_estado(&actual).expect("salida leída");
    assert!(leida.curl);
    assert_eq!(leida.aviso, Some((1700000001, "429".to_string())));
    assert_eq!(leida.sesiones.len(), 1);
    assert_eq!(leida.sesiones[0].servidor, ServidorTmux::Magi);
    assert_eq!(
        leida.sesiones[0].ficha.as_deref(),
        Some("12345678-1234-4123-8123-123456789abc")
    );
    // Salida antigua de 10 campos: sigue valiendo y la ficha queda en None.
    let antiguo = format!(
        "MAGI_TMUX=tmux 3.5\nMAGI_AHORA=1700000000\n\
         MAGI_SES{sep}magi{sep}api{sep}$1{sep}0{sep}{sep}1700000000{sep}1700000000{sep}0{sep}1{sep}claude\n"
    );
    let leida = leer_estado(&antiguo).expect("salida antigua");
    assert_eq!(leida.sesiones.len(), 1);
    assert!(leida.sesiones[0].ficha.is_none());
    assert!(!leida.curl);
}

#[test]
fn el_aviso_entrante_solo_admite_el_formato_de_magi() {
    let a = parsear("magi1 a 12345678-1234-4123-8123-123456789abc 42").unwrap();
    assert_eq!(a.ficha, "12345678-1234-4123-8123-123456789abc");
    assert_eq!(a.hora, 42);
    let f = parsear("magi1 f deadbeef 42 7").unwrap();
    assert_eq!(f.salida, Some(7));
    let p = parsear("magi1 p deadbeef 42").unwrap();
    assert!(matches!(
        p.tipo,
        magi_nucleo::sesiones_persistentes::aviso::TipoAviso::Prueba
    ));
    assert!(parsear("magi1 a deadbeef 42; rm -rf /").is_none());
    assert!(parsear("magi1 a deadbeef 42\nmagi1 f deadbeef 43").is_none());
}

#[test]
fn config_para_host_lleva_fichas_y_lapidas() {
    let dir = tempfile::tempdir().unwrap();
    let almacen = Almacen::abrir_en_memoria().expect("almacén");
    let host_id = host(&almacen, "db-01");
    let ficha = almacen
        .crear_ficha(
            host_id,
            &DatosFicha {
                nombre: "api".to_string(),
                carpeta: Some("~/api".to_string()),
                comando: Some("claude".to_string()),
                comando_reanudar: None,
                nota: None,
                origen: OrigenFicha::Manual,
                creada_por: "plegable".to_string(),
            },
        )
        .unwrap();
    almacen
        .fijar_aviso_push_propio(Some("https://ntfy.sh/upX"), 100)
        .unwrap();
    let config = config_para_host(almacen.conexion(), host_id).unwrap();
    let payload = config.payload();
    assert!(payload.contains("F api "), "{payload}");
    assert!(payload.contains("P "), "{payload}");
    assert!(!config.vacia());
    almacen.borrar_ficha(ficha).unwrap();
    let config = config_para_host(almacen.conexion(), host_id).unwrap();
    let payload = config.payload();
    assert!(payload.contains("L "), "{payload}");
    assert!(!payload.contains("F api "), "{payload}");
    let _ = dir;
}
