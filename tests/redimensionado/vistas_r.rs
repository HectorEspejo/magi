//! Instantáneas de la Fase 18, grupo R: la vista Agentes (`F11`) y sus
//! diálogos a 40×12, 80×24 y 200×60 (T45), más un ancho intermedio (60×20) para
//! el modo estrecho, la barra global de peticiones y el modo ASCII.
//!
//! Todo con App::de_prueba (AppPrueba): sin hilos, red ni servidor. Las listas
//! del servidor se inyectan como las mandaría él, y los hosts y agentes de
//! ejemplo (`web-01`, `demo-escritorio`, `claude`, `opencode`) se siembran en el
//! almacén antes de arrancar. La clave de los diálogos es una de ejemplo
//! evidente, sin ningún valor real. Las horas absolutas de la actividad y las
//! antigüedades («hace 40 s», «20 s») salen del reloj: las instantáneas las
//! normalizan en vez de fiarse del día.

use crossterm::event::{KeyCode, KeyModifiers};

use magi::agentes::claves::{self, ClaveGenerada};
use magi::agentes::peticiones::{InfoActividadAgente, InfoPeticionAgente, NecesidadSudo};
use magi::agentes::protocolo::EstadoPeticion;
use magi::almacen::agentes::{DestinoPermiso, NivelAgente};
use magi::app::agentes::dialogos::{
    ClaveNueva, DialogoAgentes, FormularioNuevo, FormularioPermiso, VistaSalida,
};
use magi::app::{Dialogo, Evento};
use magi::config::Rutas;
use magi::modelo::{DatosHost, Origen};
use magi::protocolo::{MensajeServidor, RANGO_AGENTES};
use magi::tema::Tema;
use magi::ui::disposicion::Lista;
use zeroize::Zeroizing;

use crate::arnes::{self, AppPrueba};
use crate::vistas_g::FabricaDialogo;

/// Los tres tamaños de la fase.
const TAMANOS: [(u16, u16); 3] = [(40, 12), (80, 24), (200, 60)];
/// Los dos del modo estrecho que se miran bloque a bloque.
const ESTRECHOS: [(u16, u16); 2] = [(40, 12), (60, 20)];

/// Una fecha de partida lejana para los permisos: sus caducidades salen en el
/// futuro y sus horas no dependen del día.
const FUTURO: &str = "2099-01-01T10:00:00+00:00";
const PASADO: &str = "2020-01-01T10:00:00+00:00";

/// La clave de ejemplo de los diálogos: nada de ella es un valor real.
fn clave_de_ejemplo() -> String {
    ["magi_ag_", "EJEMPLO", &"0".repeat(36)].concat()
}

fn generar_clave_de_ejemplo() -> Result<ClaveGenerada, String> {
    let clave = clave_de_ejemplo();
    Ok(ClaveGenerada {
        hash: claves::hash_de(&clave),
        prefijo: clave.chars().take(12).collect(),
        clave: Zeroizing::new(clave),
    })
}

/// Lo sembrado, para las pruebas que lo necesiten.
#[derive(Debug, Clone, Copy)]
struct Ids {
    web01: i64,
    produccion: i64,
    claude: i64,
    opencode: i64,
}

/// Los hosts, el grupo, los agentes y los permisos de ejemplo.
fn sembrar(rutas: &Rutas, con_agentes: bool) -> Ids {
    let almacen = magi::almacen::abrir(&rutas.base_datos()).expect("almacén de la semilla");
    let conexion = almacen.conexion();
    let produccion = magi::almacen::grupos::crear(conexion, "produccion").unwrap();
    let crear = |nombre: &str, etiquetas: &[&str], grupo: Option<i64>, rdp: bool| {
        let mut datos = DatosHost {
            nombre: nombre.to_string(),
            direccion: "192.0.2.10".to_string(),
            grupo_id: grupo,
            etiquetas: etiquetas.iter().map(|e| (*e).to_string()).collect(),
            ..DatosHost::default()
        };
        if rdp {
            datos.tipo = magi::escritorio::TipoHost::Rdp;
            datos.puerto = 3389;
        }
        magi::almacen::hosts::crear(conexion, &datos, Origen::Manual).unwrap()
    };
    let web01 = crear("web-01", &["staging"], Some(produccion), false);
    crear(
        "web-02",
        &["staging", "sin-agentes"],
        Some(produccion),
        false,
    );
    crear("db-01", &[], Some(produccion), false);
    crear("demo-escritorio", &[], None, true);
    let (mut claude, mut opencode) = (0, 0);
    if con_agentes {
        let clave = |sufijo: &str| {
            let texto = ["magi_ag_", sufijo, &"0".repeat(43 - sufijo.len())].concat();
            (
                claves::hash_de(&texto),
                texto.chars().take(12).collect::<String>(),
            )
        };
        let (hash, prefijo) = clave("AAAA");
        claude = almacen
            .crear_agente("claude", "Claude Code en el portátil", &hash, &prefijo)
            .unwrap();
        let (hash, prefijo) = clave("BBBB");
        opencode = almacen
            .crear_agente("opencode", "", &hash, &prefijo)
            .unwrap();
        let dar = |nivel, sensibles, destinos: &[DestinoPermiso], horas, desde: &str| {
            magi::almacen::agentes::dar_permiso(
                conexion, claude, nivel, sensibles, destinos, horas, desde,
            )
            .unwrap()
        };
        dar(
            NivelAgente::Shell,
            false,
            &[DestinoPermiso::Host(web01)],
            8,
            FUTURO,
        );
        dar(
            NivelAgente::Mirar,
            true,
            &[DestinoPermiso::Grupo(produccion)],
            24,
            FUTURO,
        );
        dar(
            NivelAgente::Operar,
            false,
            &[DestinoPermiso::Etiqueta("staging".to_string())],
            1,
            PASADO,
        );
    }
    Ids {
        web01,
        produccion,
        claude,
        opencode,
    }
}

/// Una app a este tamaño con los agentes sembrados (o sin ellos).
fn app(cols: u16, filas: u16, con_agentes: bool) -> (AppPrueba, Ids) {
    app_con_tema(cols, filas, con_agentes, Tema::respaldo())
}

fn app_con_tema(cols: u16, filas: u16, con_agentes: bool, tema: Tema) -> (AppPrueba, Ids) {
    let entorno = arnes::entorno_fijo();
    let ids = sembrar(&entorno.rutas, con_agentes);
    let mut prueba = AppPrueba::con_entorno_y_tema(entorno, cols, filas, tema);
    prueba.app.agentes.generador = generar_clave_de_ejemplo;
    (prueba, ids)
}

fn peticion(
    numero: u64,
    agente: &str,
    host: &str,
    herramienta: &str,
    resumen: &str,
    segundos: i64,
) -> InfoPeticionAgente {
    let ahora = chrono::Utc::now().timestamp();
    InfoPeticionAgente {
        id: RANGO_AGENTES + numero,
        agente: agente.to_string(),
        host_id: 1,
        host: host.to_string(),
        herramienta: herramienta.to_string(),
        modo: "shell".to_string(),
        resumen: resumen.to_string(),
        creada_epoca: ahora - segundos,
        caduca_epoca: ahora + 600 - segundos,
        delibera: false,
        sudo: NecesidadSudo::No,
        estado: EstadoPeticion::Pendiente,
        libre: false,
        sudo_libre: false,
        aviso_arranque: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn fila(
    numero: u64,
    segundos: i64,
    agente: &str,
    host: &str,
    herramienta: &str,
    objetivo: &str,
    estado: EstadoPeticion,
    resumen: &str,
    duracion_ms: Option<u64>,
) -> InfoActividadAgente {
    InfoActividadAgente {
        id: RANGO_AGENTES + numero,
        epoca: chrono::Utc::now().timestamp() - segundos,
        agente: agente.to_string(),
        host: host.to_string(),
        herramienta: herramienta.to_string(),
        objetivo: objetivo.to_string(),
        estado,
        duracion_ms,
        resumen: resumen.to_string(),
        libre: false,
    }
}

/// Dos peticiones pendientes y cinco filas de actividad, como las del informe.
fn inyectar_listas(prueba: &mut AppPrueba) {
    prueba.servidor(MensajeServidor::PeticionesAgente {
        lista: vec![
            peticion(
                1,
                "claude",
                "web-01",
                "ejecutar",
                "systemctl restart nginx",
                40,
            ),
            peticion(
                2,
                "claude",
                "db-01",
                "escribir_fichero",
                "/etc/postgresql/16/main/postgresql.conf",
                1_260,
            ),
        ],
    });
    prueba.servidor(MensajeServidor::ActividadAgentes {
        lista: vec![
            fila(
                10,
                100,
                "claude",
                "web-01",
                "leer_fichero",
                "/etc/nginx/nginx.conf",
                EstadoPeticion::Hecha,
                "3,1 KiB",
                Some(310),
            ),
            fila(
                11,
                80,
                "claude",
                "web-01",
                "ejecutar",
                "df -h",
                EstadoPeticion::Hecha,
                "0 · 0,2 s",
                Some(200),
            ),
            fila(
                12,
                60,
                "claude",
                "db-01",
                "logs",
                "postgresql",
                EstadoPeticion::Hecha,
                "200 lín.",
                Some(1_400),
            ),
            fila(
                13,
                40,
                "claude",
                "web-01",
                "ejecutar",
                "systemctl restart nginx",
                EstadoPeticion::Pendiente,
                "",
                None,
            ),
            fila(
                14,
                20,
                "claude",
                "db-01",
                "leer_fichero",
                "/srv/app/.env",
                EstadoPeticion::Denegada,
                "sensible",
                Some(5),
            ),
        ],
    });
}

fn con_datos(cols: u16, filas: u16) -> (AppPrueba, Ids) {
    let (mut prueba, ids) = app(cols, filas, true);
    inyectar_listas(&mut prueba);
    prueba.tecla(KeyCode::F(11));
    (prueba, ids)
}

/// Compara con la instantánea `nombre`, normalizando lo que depende del reloj.
fn instantanea(prueba: &AppPrueba, nombre: &str) {
    let texto = prueba.texto();
    let mut ajustes = insta::Settings::clone_current();
    ajustes.set_snapshot_path("../snapshots");
    ajustes.set_prepend_module_to_snapshot(false);
    ajustes.set_omit_expression(true);
    ajustes.add_filter(r"/tmp/magi[A-Za-z0-9]{6}", "[tmp]");
    ajustes.add_filter(r"hace \d+ s", "hace NN s");
    ajustes.add_filter(r"hace \d+ m\b", "hace NN m");
    ajustes.add_filter(r"\b\d\d:\d\d:\d\d\b", "HH:MM:SS");
    ajustes.add_filter(r"(permisos?\s+)\d{1,2} s\b", "${1}NN s");
    ajustes.add_filter(r"(permisos?\s+)\d{1,2} m\b", "${1}NN m");
    // El tiempo que lleva abierta la sesión, en la barra de estado de Sesión.
    ajustes.add_filter(r"\d+ h \d+ m\b", "N h N m");
    ajustes.bind(|| insta::assert_snapshot!(nombre, texto));
}

// -------------------------------------------------------------- la vista

#[test]
fn instantaneas_de_la_vista_vacia() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = app(cols, filas, false);
        prueba.tecla(KeyCode::F(11));
        instantanea(&prueba, &format!("agentes_vacia_{cols}x{filas}"));
    }
}

#[test]
fn instantaneas_de_la_vista_con_datos() {
    for (cols, filas) in TAMANOS {
        let (prueba, _) = con_datos(cols, filas);
        instantanea(&prueba, &format!("agentes_datos_{cols}x{filas}"));
    }
}

#[test]
fn instantaneas_de_cada_bloque_en_modo_estrecho() {
    for (cols, filas) in ESTRECHOS {
        for (nombre, tabs) in [("agentes", 1), ("permisos", 2), ("actividad", 3)] {
            let (mut prueba, _) = con_datos(cols, filas);
            for _ in 0..tabs {
                prueba.tecla(KeyCode::Tab);
            }
            instantanea(
                &prueba,
                &format!("agentes_estrecho_{nombre}_{cols}x{filas}"),
            );
        }
        let (prueba, _) = con_datos(cols, filas);
        instantanea(
            &prueba,
            &format!("agentes_estrecho_peticiones_{cols}x{filas}"),
        );
    }
}

#[test]
fn instantaneas_con_el_foco_en_la_actividad_y_el_filtro() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = con_datos(cols, filas);
        for _ in 0..3 {
            prueba.tecla(KeyCode::Tab);
        }
        prueba.tecla(KeyCode::Char('/'));
        for caracter in "db-01".chars() {
            prueba.tecla(KeyCode::Char(caracter));
        }
        instantanea(&prueba, &format!("agentes_filtro_{cols}x{filas}"));
    }
}

#[test]
fn instantaneas_sin_conexion_con_el_servidor() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = con_datos(cols, filas);
        prueba.evento(Evento::ServidorCaido);
        prueba.tecla(KeyCode::Char('n'));
        instantanea(&prueba, &format!("agentes_sin_servidor_{cols}x{filas}"));
    }
}

#[test]
fn instantanea_de_la_vista_en_ascii() {
    let (mut prueba, _) = app_con_tema(100, 30, true, arnes::tema_ascii());
    inyectar_listas(&mut prueba);
    prueba.tecla(KeyCode::F(11));
    let texto = prueba.texto();
    assert!(
        texto.chars().all(|c| c.is_ascii() || c.is_alphabetic()),
        "glifos fuera de ASCII:\n{texto}"
    );
    instantanea(&prueba, "agentes_ascii_100x30");
}

// ------------------------------------------------------------- la barra

#[test]
fn instantaneas_de_la_barra_con_peticiones_en_otra_vista() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = app(cols, filas, true);
        inyectar_listas(&mut prueba);
        assert_eq!(prueba.app.vista, magi::ui::Vista::Flota);
        instantanea(&prueba, &format!("agentes_barra_flota_{cols}x{filas}"));
    }
}

#[test]
fn instantaneas_de_la_barra_con_peticiones_en_la_sesion() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = app(cols, filas, true);
        // La `Bienvenida` trae las peticiones del servidor: primero la sesión.
        let mut sesion = arnes::sesion(1, "web-01");
        sesion.abierta_en = chrono::Utc::now().timestamp() - 7_380;
        prueba.entrar_en_sesion(vec![sesion]);
        inyectar_listas(&mut prueba);
        instantanea(&prueba, &format!("agentes_barra_sesion_{cols}x{filas}"));
    }
}

#[test]
fn la_barra_en_ascii_degrada_el_aviso() {
    let (mut prueba, _) = app_con_tema(80, 24, true, arnes::tema_ascii());
    inyectar_listas(&mut prueba);
    let barra = prueba
        .texto()
        .lines()
        .last()
        .unwrap_or_default()
        .to_string();
    assert!(barra.contains("! 2 peticiones de agentes"), "{barra}");
    assert!(
        barra.chars().all(|c| c.is_ascii() || c.is_alphabetic()),
        "{barra}"
    );
}

// -------------------------------------------------------- los diálogos

/// Abre NUEVO AGENTE con el nombre y la nota escritos.
fn abrir_nuevo(prueba: &mut AppPrueba) {
    prueba.tecla(KeyCode::F(11));
    prueba.tecla(KeyCode::Char('n'));
    for caracter in "gemini".chars() {
        prueba.tecla(KeyCode::Char(caracter));
    }
    prueba.tecla(KeyCode::Tab);
    for caracter in "Un agente de prueba".chars() {
        prueba.tecla(KeyCode::Char(caracter));
    }
}

#[test]
fn instantaneas_de_nuevo_agente() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = app(cols, filas, true);
        abrir_nuevo(&mut prueba);
        instantanea(&prueba, &format!("agentes_nuevo_{cols}x{filas}"));
    }
}

#[test]
fn instantaneas_de_nuevo_agente_con_error() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = app(cols, filas, true);
        prueba.tecla(KeyCode::F(11));
        prueba.tecla(KeyCode::Char('n'));
        for caracter in "Claude".chars() {
            prueba.tecla(KeyCode::Char(caracter));
        }
        prueba.tecla(KeyCode::Enter);
        instantanea(&prueba, &format!("agentes_nuevo_error_{cols}x{filas}"));
    }
}

#[test]
fn instantaneas_de_la_clave() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = app(cols, filas, true);
        abrir_nuevo(&mut prueba);
        prueba.tecla(KeyCode::Enter);
        let texto = prueba.texto();
        assert!(texto.contains("magi_ag_EJEMPLO") || cols < 60, "{texto}");
        instantanea(&prueba, &format!("agentes_clave_{cols}x{filas}"));
    }
}

#[test]
fn instantaneas_de_la_clave_rehecha() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, ids) = app(cols, filas, true);
        // Las claves sembradas son otras: la de ejemplo es nueva para `claude`.
        let _ = ids;
        prueba.tecla(KeyCode::F(11));
        prueba.tecla(KeyCode::Tab);
        prueba.tecla(KeyCode::Char('R'));
        prueba.tecla(KeyCode::Char('s'));
        instantanea(&prueba, &format!("agentes_clave_rehecha_{cols}x{filas}"));
    }
}

#[test]
fn instantaneas_de_dar_permiso() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = app(cols, filas, true);
        prueba.tecla(KeyCode::F(11));
        prueba.tecla(KeyCode::Tab);
        prueba.tecla(KeyCode::Char('p'));
        // Marca dos destinos y deja el foco en la duración.
        prueba.tecla(KeyCode::Char(' '));
        prueba.tecla(KeyCode::Down);
        prueba.tecla(KeyCode::Down);
        prueba.tecla(KeyCode::Char(' '));
        instantanea(&prueba, &format!("agentes_permiso_{cols}x{filas}"));
    }
}

#[test]
fn instantaneas_de_dar_permiso_buscando_un_destino_con_sin_agentes() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = app(cols, filas, true);
        prueba.tecla(KeyCode::F(11));
        prueba.tecla(KeyCode::Tab);
        prueba.tecla(KeyCode::Char('p'));
        for caracter in "produccion".chars() {
            prueba.tecla(KeyCode::Char(caracter));
        }
        instantanea(&prueba, &format!("agentes_permiso_busqueda_{cols}x{filas}"));
    }
}

#[test]
fn instantaneas_de_dar_permiso_con_error() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = app(cols, filas, true);
        prueba.tecla(KeyCode::F(11));
        prueba.tecla(KeyCode::Tab);
        prueba.tecla(KeyCode::Char('p'));
        prueba.tecla(KeyCode::Enter);
        instantanea(&prueba, &format!("agentes_permiso_error_{cols}x{filas}"));
    }
}

/// Los nombres de los destinos que se parecen: comparten los 16 primeros
/// caracteres (el ancho de antes de la columna), así que cortados eran iguales.
fn hosts_con_nombres_parecidos() -> Vec<magi::modelo::Host> {
    [
        "produccion-web-eu-01",
        "produccion-web-eu-02",
        "produccion-web-us-01",
        "produccion-web-us-02",
        "staging-web-01",
    ]
    .iter()
    .enumerate()
    .map(|(indice, nombre)| magi::modelo::Host {
        id: i64::try_from(indice).unwrap() + 1,
        nombre: (*nombre).to_string(),
        ..magi::modelo::host_de_prueba()
    })
    .collect()
}

/// Regresión (revisión de cierre, cliente[2]): DAR PERMISO cortaba el nombre de
/// cada destino a 16 columnas (12 en estrecho) y `produccion-web-eu-01` y
/// `produccion-web-eu-02` salían idénticos: se marcaba uno a ciegas (un permiso
/// *shell* en el host equivocado). Ahora la columna toma el ancho que sobra, los
/// recortes que aun así chocan se desambiguan, y una línea fija dice siempre el
/// nombre completo del destino resaltado.
#[test]
fn instantaneas_de_dar_permiso_con_nombres_largos_que_se_parecen() {
    let hosts = hosts_con_nombres_parecidos();
    for (cols, filas) in [(40, 12), (60, 20), (80, 24), (200, 60)] {
        let (mut prueba, _) = app(cols, filas, false);
        let formulario = FormularioPermiso::nuevo(1, "claude", &hosts, &[], &[], 8);
        prueba
            .app
            .abrir_dialogo(Dialogo::Agentes(Box::new(DialogoAgentes::Permiso(
                Box::new(formulario),
            ))));
        prueba.paso_en(std::time::Instant::now());
        // Se resalta el segundo y se marca.
        prueba.tecla(KeyCode::Down);
        prueba.tecla(KeyCode::Char(' '));
        let texto = prueba.texto();
        // La línea fija con el nombre completo del resaltado y su casilla.
        let sin_bordes: String = texto
            .lines()
            .filter(|linea| linea.contains("Destino"))
            .map(|linea| {
                linea
                    .chars()
                    .filter(|c| !matches!(c, '│' | '┌' | '┐' | '└' | '┘'))
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join(" ");
        let sin_blancos =
            |texto: &str| -> String { texto.chars().filter(|c| !c.is_whitespace()).collect() };
        assert!(
            sin_blancos(&sin_bordes).contains("[x]produccion-web-eu-02"),
            "{cols}x{filas}: falta el nombre completo del resaltado:\n{texto}"
        );
        // Ninguna fila de la lista visible repite a otra: se distinguen.
        let filas_de_lista: Vec<String> = texto
            .lines()
            .filter(|linea| linea.contains("[ ] ") || linea.contains("[x] "))
            .filter(|linea| !linea.contains("Destino"))
            .map(|linea| {
                let desde = linea.find("[").unwrap_or(0);
                linea[desde..]
                    .split("  ")
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .replace("[x] ", "")
                    .replace("[ ] ", "")
            })
            .collect();
        for (i, a) in filas_de_lista.iter().enumerate() {
            for b in &filas_de_lista[i + 1..] {
                assert_ne!(a, b, "{cols}x{filas}: dos filas iguales:\n{texto}");
            }
        }
        instantanea(
            &prueba,
            &format!("agentes_permiso_nombres_largos_{cols}x{filas}"),
        );
    }
}

#[test]
fn instantaneas_de_las_confirmaciones() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = app(cols, filas, true);
        prueba.tecla(KeyCode::F(11));
        prueba.tecla(KeyCode::Tab);
        prueba.tecla(KeyCode::Char('R'));
        instantanea(&prueba, &format!("agentes_rehacer_{cols}x{filas}"));
        prueba.tecla(KeyCode::Esc);
        prueba.tecla(KeyCode::Char('D'));
        instantanea(&prueba, &format!("agentes_retirar_{cols}x{filas}"));
    }
}

/// Un agente retirado en la cabecera de AGENTES.
#[test]
fn instantaneas_con_un_agente_retirado() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, ids) = app(cols, filas, true);
        prueba.app.almacen.retirar_agente(ids.opencode).unwrap();
        prueba.tecla(KeyCode::F(11));
        instantanea(&prueba, &format!("agentes_retirada_{cols}x{filas}"));
    }
}

fn texto_largo() -> String {
    let mut texto = String::from("Filesystem      Size  Used Avail Use% Mounted on\n");
    for n in 1..=40 {
        texto.push_str(&format!(
            "/dev/vda{n:<2}        20G  {n:>2}G   {:>2}G  {n:>2}% /srv/datos-{n}\n",
            20 - n / 3
        ));
    }
    texto.push_str("token: ⟦tapado: token de GitHub⟧\n");
    texto
}

#[test]
fn instantaneas_de_lo_que_vio_el_agente() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = con_datos(cols, filas);
        for _ in 0..3 {
            prueba.tecla(KeyCode::Tab);
        }
        // La fila de `df -h`: la segunda empezando por arriba.
        prueba.tecla(KeyCode::Home);
        prueba.tecla(KeyCode::Down);
        prueba.enviados();
        prueba.tecla(KeyCode::Enter);
        let (peticion_id, peticion) = match prueba.enviados().as_slice() {
            [magi::protocolo::MensajeCliente::PedirSalidaAgente {
                peticion_id,
                peticion,
            }] => (*peticion_id, *peticion),
            otro => panic!("esperaba PedirSalidaAgente: {otro:?}"),
        };
        prueba.servidor(MensajeServidor::SalidaAgente {
            peticion_id,
            peticion,
            texto: Some(texto_largo()),
            truncado: true,
            tapados: 1,
        });
        instantanea(&prueba, &format!("agentes_salida_{cols}x{filas}"));
    }
}

#[test]
fn instantaneas_de_lo_que_ya_no_esta_en_memoria() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = con_datos(cols, filas);
        for _ in 0..3 {
            prueba.tecla(KeyCode::Tab);
        }
        prueba.tecla(KeyCode::Home);
        prueba.enviados();
        prueba.tecla(KeyCode::Enter);
        let (peticion_id, peticion) = match prueba.enviados().as_slice() {
            [magi::protocolo::MensajeCliente::PedirSalidaAgente {
                peticion_id,
                peticion,
            }] => (*peticion_id, *peticion),
            otro => panic!("esperaba PedirSalidaAgente: {otro:?}"),
        };
        prueba.servidor(MensajeServidor::SalidaAgente {
            peticion_id,
            peticion,
            texto: None,
            truncado: false,
            tapados: 0,
        });
        instantanea(&prueba, &format!("agentes_salida_olvidada_{cols}x{filas}"));
    }
}

// ------------------------------------------------------ red de seguridad

/// Los diálogos de la vista, hechos a mano, para el barrido de tamaños de
/// `vistas_g` (cuando se registren allí) y para los de este fichero.
pub(crate) fn dialogos() -> Vec<(&'static str, FabricaDialogo)> {
    let formulario = || {
        let mut formulario = FormularioNuevo::default();
        formulario.nombre.insertar_texto("gemini");
        Dialogo::Agentes(Box::new(DialogoAgentes::Nuevo(formulario)))
    };
    let clave = || {
        Dialogo::Agentes(Box::new(DialogoAgentes::Clave(ClaveNueva {
            nombre: "gemini".to_string(),
            clave: Zeroizing::new(clave_de_ejemplo()),
            prefijo: "magi_ag_EJEM".to_string(),
            rehecha: false,
        })))
    };
    let permiso = || {
        Dialogo::Agentes(Box::new(DialogoAgentes::Permiso(Box::new(
            FormularioPermiso::nuevo(1, "claude", &[], &[], &[], 8),
        ))))
    };
    let salida = || {
        Dialogo::Agentes(Box::new(DialogoAgentes::Salida(VistaSalida {
            cabecera: "claude · web-01 · ejecutar".to_string(),
            objetivo: "df -h".to_string(),
            texto: Some(texto_largo()),
            truncado: false,
            tapados: 0,
            en_curso: false,
        })))
    };
    vec![
        ("NUEVO AGENTE", Box::new(formulario) as FabricaDialogo),
        ("NUEVO AGENTE", Box::new(clave)),
        ("DAR PERMISO", Box::new(permiso)),
        ("LO QUE VIO EL AGENTE", Box::new(salida)),
    ]
}

/// Cada diálogo de la vista se ve entero a 40×12, con sus teclas, y no entra en
/// pánico en ningún tamaño ni en ASCII.
#[test]
fn los_dialogos_se_ven_enteros_a_40x12_y_aguantan_cualquier_tamano() {
    for (titulo, fabrica) in dialogos() {
        for (cols, filas) in [
            (40, 12),
            (80, 24),
            (200, 60),
            (30, 10),
            (20, 5),
            (10, 3),
            (48, 20),
        ] {
            let (mut prueba, _) = app(cols, filas, false);
            prueba.app.abrir_dialogo(fabrica());
            prueba.paso_en(std::time::Instant::now());
            let texto = prueba.texto();
            if cols >= 40 && filas >= 12 {
                assert!(
                    texto.contains(titulo),
                    "{titulo} a {cols}×{filas}:\n{texto}"
                );
                assert!(
                    texto.contains('└'),
                    "{titulo} cortado a {cols}×{filas}:\n{texto}"
                );
            }
        }
        // Y en ASCII.
        let (mut prueba, _) = app_con_tema(60, 20, false, arnes::tema_ascii());
        prueba.app.abrir_dialogo(fabrica());
        prueba.paso_en(std::time::Instant::now());
        let texto = prueba.texto();
        assert!(
            texto.chars().all(|c| c.is_ascii() || c.is_alphabetic()),
            "{titulo} en ASCII:\n{texto}"
        );
    }
}

/// La vista a tamaños raros, con datos y con cada bloque enfocado: sin pánico y
/// con la elección a la vista.
#[test]
fn la_vista_aguanta_cualquier_tamano_con_cada_bloque() {
    let (mut prueba, _) = con_datos(80, 24);
    for _ in 0..4 {
        for (cols, filas) in [
            (40, 12),
            (41, 12),
            (79, 13),
            (80, 12),
            (80, 8),
            (81, 24),
            (200, 60),
            (30, 10),
            (20, 5),
            (60, 20),
            (80, 24),
        ] {
            prueba.pasar_por(cols, filas);
            // Las listas de esta vista no dejan huecos al final.
            for lista in [
                Lista::AgentesPeticiones,
                Lista::AgentesFichas,
                Lista::AgentesPermisos,
                Lista::AgentesActividad,
            ] {
                if let Some(ventana) = prueba.app.disposicion().lista(lista) {
                    assert!(
                        ventana.inicio <= ventana.total.saturating_sub(ventana.filas),
                        "{lista:?} con hueco al final a {cols}×{filas}: {ventana:?}"
                    );
                }
            }
        }
        prueba.tecla(KeyCode::Tab);
    }
    prueba.tecla_con(KeyCode::Char('p'), KeyModifiers::CONTROL);
}
