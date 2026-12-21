//! Instantáneas de la Fase 18b (Sprint 2), grupo T, a 40×12, 80×24 y 200×60
//! (T45): la barra con la vía libre («LIBRE 42m» a la derecha y, sin nada más
//! urgente, la línea «LIBRE · web-01, db-01 · claude · quedan 42 min»; en
//! Flota, en la Sesión y en ASCII estrecho), el aviso de que una acaba, el de
//! un resumen que espera en la Sesión y el diálogo FIN DE LA VÍA LIBRE (con
//! cambios en rojo, procesos que siguen, «sin comprobar» y sin actividad).
//!
//! Todo con App::de_prueba (AppPrueba), con lo que mandaría el servidor
//! inyectado a mano. Lo que le queda a una vía libre sale del reloj: se da con
//! medio minuto de holgura, porque la barra redondea hacia arriba. Las horas
//! del resumen son de 2020, en UTC: no dependen del día.

use crossterm::event::KeyCode;

use magi::agentes::foto::{Aspectos, CambioFoto, ClaseCambio, Grupo, ProcesoVivo};
use magi::agentes::peticiones::{
    Bloqueo, Comprobacion, EstadoLibre, InfoLibreHost, MotivoFin, RecuentosLibre, ResumenHostLibre,
    ResumenLibre, SudoLibre,
};
use magi::protocolo::MensajeServidor;
use magi::ui::Vista;

use crate::arnes::{self, AppPrueba};
use crate::vistas_r::{app, app_con_tema, instantanea};

/// Los tres tamaños de la fase.
const TAMANOS: [(u16, u16); 3] = [(40, 12), (80, 24), (200, 60)];

/// 2020-01-01 13:20 UTC: cuándo empieza la vía libre del resumen de ejemplo.
const DESDE: i64 = 1_577_884_800;

/// Un host de una vía libre del modo 7 al que le quedan `minutos` (medio
/// minuto menos: la barra redondea hacia arriba).
fn libre(host_id: i64, host: &str, minutos: i64, estado: EstadoLibre) -> InfoLibreHost {
    InfoLibreHost {
        modo_id: 7,
        host_id,
        host: host.to_string(),
        hasta_epoca: chrono::Utc::now().timestamp() + minutos * 60 - 30,
        estado,
        preparado: true,
        aviso_fin: false,
        bloqueo: Some(Bloqueo::Setpriv),
        sudo: SudoLibre::PidePermiso,
        avisos: Vec::new(),
        recuentos: RecuentosLibre::default(),
        agentes: vec!["claude".to_string()],
        ptrace: false,
    }
}

/// web-01 y db-01 abiertas, con 42 minutos la que antes acaba.
fn dos_libres(minutos: i64) -> MensajeServidor {
    MensajeServidor::LibreAgentes {
        lista: vec![
            libre(1, "web-01", minutos + 8, EstadoLibre::Abierta),
            libre(2, "db-01", minutos, EstadoLibre::Abierta),
        ],
    }
}

fn host(host_id: i64, nombre: &str, comprobacion: Comprobacion) -> ResumenHostLibre {
    ResumenHostLibre {
        host_id,
        host: nombre.to_string(),
        recuentos: RecuentosLibre::default(),
        sudo_ventana: false,
        rutas_escritas: Vec::new(),
        acciones: Vec::new(),
        snippets: Vec::new(),
        comprobacion,
        cambios: Vec::new(),
        cambios_mas: 0,
        procesos: Vec::new(),
        procesos_mas: 0,
        procesos_disponibles: true,
        sin_hash: false,
        sin_mirar: 0,
        grupos_sin_comprobar: Vec::new(),
        en_rojo: false,
        retenida: false,
        ptrace: magi::protocolo::Ptrace::Cerrado,
    }
}

/// El resumen de ejemplo, como el del informe (§6.5): web-01 escribió dos
/// ficheros, cambió `~/.bashrc`, dejó un script y un proceso vivo; db-01 no
/// respondió («sin comprobar»); app-01 solo leyó; demo-cache corrió un snippet
/// sin cambios en un host sin `sha256sum` y sin hora de inicio de procesos.
pub(crate) fn resumen_de_ejemplo() -> ResumenLibre {
    let mut web = host(1, "web-01", Comprobacion::ConCambios);
    web.recuentos = RecuentosLibre {
        lecturas: 6,
        ordenes_libres: 14,
        escrituras: 2,
        acciones: 1,
        ..RecuentosLibre::default()
    };
    web.sudo_ventana = true;
    web.rutas_escritas = vec![
        "/etc/nginx/conf.d/app.conf".to_string(),
        "/etc/fail2ban/jail.local".to_string(),
    ];
    web.acciones = vec!["nginx.service · reiniciar".to_string()];
    web.cambios = vec![
        CambioFoto {
            clase: ClaseCambio::Cambiado,
            grupo: Grupo::B,
            ruta: "~/.bashrc".to_string(),
            aspectos: Aspectos {
                contenido: true,
                tamano: true,
                ..Aspectos::default()
            },
        },
        CambioFoto {
            clase: ClaseCambio::Nuevo,
            grupo: Grupo::B,
            ruta: "~/.local/bin/copia.sh".to_string(),
            aspectos: Aspectos::default(),
        },
    ];
    web.procesos = vec![ProcesoVivo {
        pid: 4121,
        inicio_epoca: Some(DESDE + 45 * 60),
        argumentos: "python3 -m http.server 8000".to_string(),
    }];
    web.en_rojo = true;
    let mut db = host(
        2,
        "db-01",
        Comprobacion::SinComprobar {
            motivo: "el host no responde".to_string(),
        },
    );
    db.recuentos.ordenes_libres = 3;
    let mut app = host(3, "app-01", Comprobacion::SoloLectura);
    app.recuentos.lecturas = 9;
    let mut cache = host(4, "demo-cache", Comprobacion::SinCambios);
    cache.recuentos.snippets = 1;
    cache.snippets = vec!["limpiar-cache".to_string()];
    cache.sin_hash = true;
    cache.procesos_disponibles = false;
    cache.grupos_sin_comprobar = vec![Grupo::E];
    ResumenLibre {
        modo_id: 7,
        desde_epoca: DESDE,
        hasta_epoca: DESDE + 3_600,
        motivo: MotivoFin::Caducado,
        agentes: vec!["claude".to_string()],
        hosts: vec![web, db, app, cache],
        generado_epoca: DESDE + 3_610,
    }
}

/// Un resumen sin actividad: los agentes solo leyeron (o nada).
fn resumen_sin_actividad() -> ResumenLibre {
    let mut web = host(1, "web-01", Comprobacion::SoloLectura);
    web.recuentos.lecturas = 5;
    ResumenLibre {
        motivo: MotivoFin::Quitado,
        hosts: vec![web, host(2, "db-01", Comprobacion::Nada)],
        generado_epoca: DESDE + 3_620,
        ..resumen_de_ejemplo()
    }
}

/// La Sesión con la pestaña de web-01.
fn en_sesion(prueba: &mut AppPrueba) {
    let mut sesion = arnes::sesion(1, "web-01");
    sesion.abierta_en = chrono::Utc::now().timestamp() - 7_380;
    prueba.entrar_en_sesion(vec![sesion]);
}

/// La última línea: la barra.
fn barra(prueba: &AppPrueba) -> String {
    prueba
        .texto()
        .lines()
        .last()
        .unwrap_or_default()
        .to_string()
}

// ------------------------------------------------------------- la barra

#[test]
fn instantaneas_de_la_barra_con_via_libre_en_flota() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = app(cols, filas, false);
        prueba.servidor(dos_libres(42));
        assert_eq!(prueba.app.vista, Vista::Flota);
        let barra = barra(&prueba);
        assert!(barra.ends_with("LIBRE 42m"), "{cols}x{filas}: {barra}");
        // A 40 columnas la línea no cabe con los atajos: queda el indicador.
        assert_eq!(
            barra.contains("LIBRE ·"),
            cols > 40,
            "{cols}x{filas}: {barra}"
        );
        instantanea(
            &prueba,
            &format!("agentes_barra_libre_flota_{cols}x{filas}"),
        );
    }
}

#[test]
fn instantaneas_de_la_barra_con_via_libre_en_la_sesion() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = app(cols, filas, false);
        en_sesion(&mut prueba);
        // Detrás de la `Bienvenida`, como la manda el servidor.
        prueba.servidor(dos_libres(42));
        let barra = barra(&prueba);
        assert!(barra.ends_with("LIBRE 42m"), "{cols}x{filas}: {barra}");
        instantanea(
            &prueba,
            &format!("agentes_barra_libre_sesion_{cols}x{filas}"),
        );
    }
}

#[test]
fn instantanea_de_la_barra_con_via_libre_en_ascii_y_estrecha() {
    let (mut prueba, _) = app_con_tema(40, 12, false, arnes::tema_ascii());
    en_sesion(&mut prueba);
    prueba.servidor(dos_libres(42));
    let texto = prueba.texto();
    assert!(
        texto.chars().all(|c| c.is_ascii() || c.is_alphabetic()),
        "{texto}"
    );
    // «LIBRE» siempre con su texto, también en ASCII (T5).
    assert!(barra(&prueba).ends_with("LIBRE 42m"), "{texto}");
    instantanea(&prueba, "agentes_barra_libre_ascii_40x12");
}

#[test]
fn instantaneas_del_aviso_de_que_acaba_la_via_libre() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = app(cols, filas, false);
        prueba.servidor(dos_libres(4));
        let barra = barra(&prueba);
        assert!(barra.contains("4 min"), "{cols}x{filas}: {barra}");
        assert!(barra.ends_with("LIBRE 4m"), "{cols}x{filas}: {barra}");
        instantanea(&prueba, &format!("agentes_barra_fin_libre_{cols}x{filas}"));
    }
}

#[test]
fn instantaneas_del_resumen_que_espera_en_la_sesion() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = app(cols, filas, false);
        en_sesion(&mut prueba);
        prueba.servidor(MensajeServidor::ResumenLibre(resumen_de_ejemplo()));
        assert!(prueba.app.dialogo.is_none(), "{cols}x{filas}");
        assert!(
            barra(&prueba).contains("acabada"),
            "{cols}x{filas}: {}",
            barra(&prueba)
        );
        instantanea(
            &prueba,
            &format!("agentes_barra_resumen_sesion_{cols}x{filas}"),
        );
    }
}

// -------------------------------------------------- FIN DE LA VÍA LIBRE

#[test]
fn instantaneas_del_fin_de_la_via_libre() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = app(cols, filas, false);
        prueba.servidor(MensajeServidor::ResumenLibre(resumen_de_ejemplo()));
        let texto = prueba.texto();
        assert!(
            texto.contains("FIN DE LA VÍA LIBRE"),
            "{cols}x{filas}:\n{texto}"
        );
        instantanea(&prueba, &format!("agentes_fin_libre_{cols}x{filas}"));
    }
}

#[test]
fn instantaneas_del_fin_de_la_via_libre_con_la_ruta_elegida_y_bajando() {
    // A 80×24 no cabe entero: bajando hasta el final, el cuerpo sigue al
    // cursor (y el pie dice lo que vale en la fila elegida).
    let (mut prueba, _) = app(80, 24, false);
    prueba.servidor(MensajeServidor::ResumenLibre(resumen_de_ejemplo()));
    prueba.tecla(KeyCode::Down);
    instantanea(&prueba, "agentes_fin_libre_ruta_80x24");
    prueba.tecla(KeyCode::End);
    instantanea(&prueba, "agentes_fin_libre_final_80x24");
}

#[test]
fn instantaneas_del_fin_de_una_via_libre_sin_actividad() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = app(cols, filas, false);
        prueba.servidor(MensajeServidor::ResumenLibre(resumen_sin_actividad()));
        instantanea(
            &prueba,
            &format!("agentes_fin_libre_sin_actividad_{cols}x{filas}"),
        );
    }
}

#[test]
fn instantanea_del_fin_de_la_via_libre_en_ascii() {
    let (mut prueba, _) = app_con_tema(80, 24, false, arnes::tema_ascii());
    prueba.servidor(MensajeServidor::ResumenLibre(resumen_de_ejemplo()));
    let texto = prueba.texto();
    assert!(
        texto.chars().all(|c| c.is_ascii() || c.is_alphabetic()),
        "{texto}"
    );
    instantanea(&prueba, "agentes_fin_libre_ascii_80x24");
}
