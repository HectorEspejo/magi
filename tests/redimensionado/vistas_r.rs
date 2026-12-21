//! Instantáneas de la Fase 18 (con los modos y la clave única de la 18b),
//! grupo R: la vista Agentes (`F11`) y sus diálogos a 40×12, 80×24 y 200×60
//! (T45), más un ancho intermedio (60×20) para el modo estrecho, la barra
//! global de peticiones y el modo ASCII. Desde el Sprint 2 de la 18b, la vía
//! libre: MODO PARA AGENTES con PREPARADO (las cinco clases, armadas con
//! `puerta_libre::clasificar_preparacion`, la del servidor), MODOS con una vía
//! libre y su sudo (`LibreAgentes`) y ACEPTAR LA VÍA LIBRE.
//!
//! Todo con App::de_prueba (AppPrueba): sin hilos, red ni servidor. Las listas
//! del servidor se inyectan como las mandaría él, y los hosts, la clave y los
//! modos de ejemplo (`web-01`, `demo-escritorio`, `produccion`) se siembran en
//! el almacén antes de arrancar. La clave es una de ejemplo evidente, sin ningún
//! valor real. Las horas absolutas de la actividad y las antigüedades («hace 40
//! s», «desde 13:20») salen del reloj: las instantáneas las normalizan en vez de
//! fiarse del día.

use crossterm::event::{KeyCode, KeyModifiers};

use magi::agentes::clave::EstadoFichero;
use magi::agentes::claves::{self, ClaveGenerada};
use magi::agentes::foto::Calculadora;
use magi::agentes::peticiones::{
    Bloqueo, EstadoLibre, HostPreparado, InfoActividadAgente, InfoAgenteConectado, InfoLibreHost,
    InfoPeticionAgente, NecesidadSudo, RecuentosLibre, SudoLibre,
};
use magi::agentes::protocolo::{ClientePuerta, EstadoPeticion};
use magi::almacen::agentes::{DestinoModo, ModoAgente};
use magi::app::agentes::dialogos::{
    DialogoAgentes, FormularioConfigurar, FormularioModo, Suspendido, VistaAceptar, VistaSalida,
};
use magi::app::agentes::fin_libre::VistaFin;
use magi::app::{Dialogo, Evento};
use magi::config::Rutas;
use magi::modelo::{DatosHost, Origen};
use magi::protocolo::{MensajeCliente, MensajeServidor, RANGO_AGENTES};
use magi::servidor::puerta_libre::{self, FuenteProcesos, SudoPreparado};
use magi::tema::Tema;
use magi::ui::disposicion::Lista;
use zeroize::Zeroizing;

use crate::arnes::{self, AppPrueba};
use crate::vistas_g::FabricaDialogo;

/// Los tres tamaños de la fase.
const TAMANOS: [(u16, u16); 3] = [(40, 12), (80, 24), (200, 60)];
/// Los dos del modo estrecho que se miran bloque a bloque.
const ESTRECHOS: [(u16, u16); 2] = [(40, 12), (60, 20)];

/// Una fecha de partida pasada para el modo caducado de ejemplo.
const PASADO: &str = "2020-01-01T10:00:00+00:00";

/// La clave de ejemplo: nada de ella es un valor real.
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
#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct Ids {
    pub(crate) web01: i64,
    pub(crate) produccion: i64,
}

/// Los hosts y el grupo de ejemplo y, con `con_agentes`, la clave (su fila y
/// su fichero) y cuatro modos: *con aprobación* en web-01, *mirar* en el
/// grupo, la vía libre en la etiqueta `staging` (lo que dice el servidor de
/// ella, `LibreAgentes`, se inyecta aparte) y uno caducado en «todos».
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
    if con_agentes {
        magi::agentes::clave::asegurar(&almacen, rutas, generar_clave_de_ejemplo)
            .expect("clave de ejemplo");
        let dar = |modo, destinos: &[DestinoModo], minutos, desde: &str| {
            magi::almacen::agentes::dar_modo(conexion, modo, destinos, minutos, desde).unwrap()
        };
        let ahora = magi::modelo::fecha_ahora();
        dar(
            ModoAgente::ConAprobacion,
            &[DestinoModo::Host(web01)],
            8 * 60,
            &ahora,
        );
        dar(
            ModoAgente::Mirar,
            &[DestinoModo::Grupo(produccion)],
            24 * 60,
            &ahora,
        );
        // La vía libre se da ahora: lo que le queda («4 h») no depende del
        // día.
        dar(
            ModoAgente::Libre,
            &[DestinoModo::Etiqueta("staging".to_string())],
            240,
            &ahora,
        );
        dar(ModoAgente::Mirar, &[DestinoModo::Todos], 60, PASADO);
    }
    Ids { web01, produccion }
}

/// Una app a este tamaño con la clave y los modos sembrados (o sin ellos).
pub(crate) fn app(cols: u16, filas: u16, con_agentes: bool) -> (AppPrueba, Ids) {
    app_con_tema(cols, filas, con_agentes, Tema::respaldo())
}

pub(crate) fn app_con_tema(
    cols: u16,
    filas: u16,
    con_agentes: bool,
    tema: Tema,
) -> (AppPrueba, Ids) {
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
        modo: ModoAgente::ConAprobacion.como_texto().to_string(),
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

/// Una conexión de la puerta desde hace `segundos`, con su última llamada.
///
/// Nunca desde antes de la medianoche de hoy: de otro día, CONECTADOS dice
/// también la fecha («desde 18/12 23:30»), que ocupa más y cambia el reparto
/// de las columnas, y la normalización de la instantánea cambia el texto pero
/// no los anchos. Así la instantánea sale igual a cualquier hora (también entre
/// las 00:00 y la 01:00, cuando «hace una hora» era ayer).
fn conectado(
    puerta_id: u32,
    nombre: &str,
    cliente: ClientePuerta,
    segundos: i64,
    llamada: Option<i64>,
    vivas: u32,
) -> InfoAgenteConectado {
    let ahora = chrono::Utc::now().timestamp();
    let medianoche = chrono::Local::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .and_then(|inicio| inicio.and_local_timezone(chrono::Local).earliest())
        .map_or(ahora, |inicio| inicio.timestamp());
    InfoAgenteConectado {
        puerta_id,
        nombre: nombre.to_string(),
        cliente,
        pid: Some(4000 + puerta_id),
        desde_epoca: (ahora - segundos).max(medianoche),
        ultima_llamada_epoca: llamada.map(|hace| ahora - hace),
        peticiones_vivas: vivas,
    }
}

/// Dos peticiones pendientes, cinco filas de actividad (una por la vía libre)
/// y dos agentes conectados, como los del informe.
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
    let mut libre = fila(
        11,
        80,
        "claude",
        "web-01",
        "ejecutar",
        "df -h",
        EstadoPeticion::Hecha,
        "0 · 0,2 s",
        Some(200),
    );
    libre.libre = true;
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
            libre,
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
    prueba.servidor(MensajeServidor::AgentesConectados {
        lista: vec![
            conectado(1, "claude", ClientePuerta::Mcp, 3_600, Some(5), 1),
            conectado(2, "cli", ClientePuerta::Cli, 30, None, 0),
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
pub(crate) fn instantanea(prueba: &AppPrueba, nombre: &str) {
    let texto = prueba.texto();
    let mut ajustes = insta::Settings::clone_current();
    ajustes.set_snapshot_path("../snapshots");
    ajustes.set_prepend_module_to_snapshot(false);
    ajustes.set_omit_expression(true);
    ajustes.add_filter(r"/tmp/magi[A-Za-z0-9]{6}", "[tmp]");
    ajustes.add_filter(r"hace \d+ s", "hace NN s");
    ajustes.add_filter(r"hace \d+ m\b", "hace NN m");
    ajustes.add_filter(r"\b\d\d:\d\d:\d\d\b", "HH:MM:SS");
    // Desde cuándo está conectado un agente (hoy: la hora y los minutos).
    ajustes.add_filter(r"desde (\d\d/\d\d )?\d\d:\d\d\b", "desde HH:MM");
    ajustes.add_filter(r"\b\d\d/\d\d \d\d:\d\d\b", "01/01 12:00");
    // Un modo que caduca el mismo día se enseña solo con la hora.
    ajustes.add_filter(r"\b\d\d:\d\d\b", "12:00");
    // Lo que le queda a la vía libre de ejemplo, que se dio por 4 h al
    // sembrar: «4 h» o, si el minuto cambia en medio, «3 h 59 min» (y en la
    // barra, «LIBRE 240m» o «LIBRE 239m»).
    ajustes.add_filter(r"\b3 h \d\d min\b", "4 h");
    ajustes.add_filter(r"\bLIBRE 239m\b", "LIBRE 240m");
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
        for (nombre, tabs) in [("modos", 1), ("conectados", 2), ("actividad", 3)] {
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

/// Con el fichero de la clave borrado: el aviso en rojo sobre CONECTADOS.
#[test]
fn instantaneas_sin_el_fichero_de_la_clave() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = app(cols, filas, true);
        std::fs::remove_file(magi::agentes::clave::ruta(&prueba.app.rutas)).unwrap();
        prueba.tecla(KeyCode::F(11));
        assert_eq!(prueba.app.agentes.fichero, Some(EstadoFichero::Falta));
        instantanea(&prueba, &format!("agentes_sin_fichero_{cols}x{filas}"));
    }
}

/// Con el foco en MODOS, la línea fija con el modo elegido entero (revisión del
/// Sprint 1 de la 18b): dos modos en grupos que solo difieren al final, que la
/// fila recorta igual, y elegido el segundo.
#[test]
fn instantaneas_de_modos_con_el_modo_elegido_entero() {
    for (cols, filas) in [(40, 12), (80, 24)] {
        let entorno = arnes::entorno_fijo();
        sembrar(&entorno.rutas, true);
        {
            let almacen = magi::almacen::abrir(&entorno.rutas.base_datos()).unwrap();
            let conexion = almacen.conexion();
            for nombre in ["produccion-europa-occidental", "produccion-europa-oriental"] {
                let grupo = magi::almacen::grupos::crear(conexion, nombre).unwrap();
                magi::almacen::agentes::dar_modo(
                    conexion,
                    ModoAgente::Mirar,
                    &[DestinoModo::Grupo(grupo)],
                    8 * 60,
                    &magi::modelo::fecha_ahora(),
                )
                .unwrap();
            }
        }
        let mut prueba = AppPrueba::con_entorno_y_tema(entorno, cols, filas, Tema::respaldo());
        prueba.app.agentes.generador = generar_clave_de_ejemplo;
        inyectar_listas(&mut prueba);
        prueba.tecla(KeyCode::F(11));
        prueba.tecla(KeyCode::Tab);
        // La vía libre, *con aprobación* y los dos de *mirar* (por caducidad y
        // luego por id): el cuarto es el del grupo «oriental».
        for _ in 0..3 {
            prueba.tecla(KeyCode::Down);
        }
        let texto = prueba.texto();
        assert!(
            texto.contains("produccion-europa-oriental"),
            "{cols}x{filas}:\n{texto}"
        );
        assert!(
            !texto.contains("produccion-europa-occidental"),
            "{cols}x{filas}:\n{texto}"
        );
        instantanea(&prueba, &format!("agentes_modo_elegido_{cols}x{filas}"));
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
    // La vía libre se dice con su palabra, no solo con el color.
    assert!(texto.contains("libre"), "{texto}");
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

/// Abre MODO PARA AGENTES desde la vista.
fn abrir_modo(prueba: &mut AppPrueba) {
    prueba.tecla(KeyCode::F(11));
    prueba.tecla(KeyCode::Char('m'));
}

#[test]
fn instantaneas_del_modo_para_agentes() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = app(cols, filas, true);
        abrir_modo(&mut prueba);
        // *con aprobación*, dos destinos marcados y el foco en la duración.
        prueba.tecla(KeyCode::BackTab);
        prueba.tecla(KeyCode::Right);
        prueba.tecla(KeyCode::Tab);
        prueba.tecla(KeyCode::Down);
        prueba.tecla(KeyCode::Char(' '));
        prueba.tecla(KeyCode::Down);
        prueba.tecla(KeyCode::Down);
        prueba.tecla(KeyCode::Char(' '));
        prueba.tecla(KeyCode::Tab);
        instantanea(&prueba, &format!("agentes_modo_{cols}x{filas}"));
    }
}

#[test]
fn instantaneas_del_modo_libre() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = app(cols, filas, true);
        abrir_modo(&mut prueba);
        prueba.tecla(KeyCode::BackTab);
        prueba.tecla(KeyCode::Left);
        // «Todos los hosts» no se ofrece (la vista de debajo sí lo nombra: es
        // el destino de un modo caducado).
        let texto = prueba.texto();
        assert!(
            !texto.contains("[ ] todos los hosts"),
            "{cols}x{filas}:\n{texto}"
        );
        instantanea(&prueba, &format!("agentes_modo_libre_{cols}x{filas}"));
    }
}

#[test]
fn instantaneas_del_modo_buscando_un_destino_con_sin_agentes() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = app(cols, filas, true);
        abrir_modo(&mut prueba);
        for caracter in "produccion".chars() {
            prueba.tecla(KeyCode::Char(caracter));
        }
        instantanea(&prueba, &format!("agentes_modo_busqueda_{cols}x{filas}"));
    }
}

#[test]
fn instantaneas_del_modo_con_error() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = app(cols, filas, true);
        abrir_modo(&mut prueba);
        prueba.tecla(KeyCode::Enter);
        instantanea(&prueba, &format!("agentes_modo_error_{cols}x{filas}"));
    }
}

// ------------------------------------------------------- la vía libre (S2)

/// Lo que mira `agentes.sh preparar_libre` en un host.
fn preparacion(
    bloqueo: Bloqueo,
    sudo: SudoPreparado,
    grupos: &[&str],
) -> puerta_libre::Preparacion {
    puerta_libre::Preparacion {
        epoca_host: 1_700_000_000,
        root: false,
        grupos_root: grupos.iter().map(|grupo| (*grupo).to_string()).collect(),
        bloqueo,
        sudo,
        calculadora: Calculadora::Sha256sum,
        procesos: FuenteProcesos::Proc,
        escribibles: Vec::new(),
        ptrace: magi::protocolo::Ptrace::Cerrado,
    }
}

/// Lo preparado de cada host del grupo produccion, las cinco clases, como lo
/// clasifica el servidor: app-01 en rojo (grupo docker), db-01 también en rojo
/// (bloqueo con NOPASSWD: decisión de Hector del 19 dic 2026, con su aviso
/// entero), app-02 en amarillo (sin bloqueo, pero sudo pide contraseña), db-02
/// con verificaciones, web-01 en verde y web-05 sin respuesta.
fn las_cinco_clases(app: &magi::app::App, pedidos: &[i64]) -> Vec<HostPreparado> {
    pedidos
        .iter()
        .map(|id| {
            let nombre = app
                .hosts
                .iter()
                .find(|host| host.id == *id)
                .map(|host| host.nombre.clone())
                .unwrap_or_default();
            let resultado = match nombre.as_str() {
                "app-01" => Ok(preparacion(
                    Bloqueo::Setpriv,
                    SudoPreparado::ConClave,
                    &["docker"],
                )),
                "db-01" => Ok(preparacion(Bloqueo::Python3, SudoPreparado::SinClave, &[])),
                "app-02" => Ok(preparacion(Bloqueo::No, SudoPreparado::ConClave, &[])),
                "web-05" => Err("no respondió en 10 s".to_string()),
                _ => Ok(preparacion(Bloqueo::Setpriv, SudoPreparado::ConClave, &[])),
            };
            puerta_libre::clasificar_preparacion(*id, &nombre, nombre == "db-02", &resultado)
        })
        .collect()
}

/// MODO PARA AGENTES con la vía libre en el grupo produccion (con tres hosts
/// más) y lo preparado ya llegado, con el foco en PREPARADO.
fn con_preparado(cols: u16, filas: u16) -> AppPrueba {
    let entorno = arnes::entorno_fijo();
    let ids = sembrar(&entorno.rutas, true);
    {
        let almacen = magi::almacen::abrir(&entorno.rutas.base_datos()).unwrap();
        for nombre in ["app-01", "app-02", "db-02", "web-05"] {
            magi::almacen::hosts::crear(
                almacen.conexion(),
                &DatosHost {
                    nombre: nombre.to_string(),
                    direccion: "192.0.2.11".to_string(),
                    grupo_id: Some(ids.produccion),
                    ..DatosHost::default()
                },
                Origen::Manual,
            )
            .unwrap();
        }
    }
    let mut prueba = AppPrueba::con_entorno_y_tema(entorno, cols, filas, Tema::respaldo());
    prueba.app.agentes.generador = generar_clave_de_ejemplo;
    abrir_modo(&mut prueba);
    prueba.tecla(KeyCode::BackTab);
    prueba.tecla(KeyCode::Left);
    prueba.tecla(KeyCode::Tab);
    for caracter in "grupo".chars() {
        prueba.tecla(KeyCode::Char(caracter));
    }
    prueba.tecla(KeyCode::Char(' '));
    for _ in 0.."grupo".len() {
        prueba.tecla(KeyCode::Backspace);
    }
    prueba.enviados();
    prueba.tecla(KeyCode::Enter);
    let (peticion_id, pedidos) = prueba
        .enviados()
        .into_iter()
        .find_map(|mensaje| match mensaje {
            MensajeCliente::PrepararLibre { peticion_id, hosts } => Some((peticion_id, hosts)),
            _ => None,
        })
        .expect("PrepararLibre");
    let hosts = las_cinco_clases(&prueba.app, &pedidos);
    prueba.servidor(MensajeServidor::LibrePreparado { peticion_id, hosts });
    prueba
}

#[test]
fn instantaneas_del_modo_con_lo_preparado_de_las_cinco_clases() {
    for (cols, filas) in TAMANOS {
        let prueba = con_preparado(cols, filas);
        let texto = prueba.texto();
        // El foco, en la primera fila de PREPARADO.
        assert!(texto.contains("▸ [ ] ⚠ app-01"), "{cols}x{filas}:\n{texto}");
        instantanea(&prueba, &format!("agentes_modo_preparado_{cols}x{filas}"));
    }
    // Con sitio, cada clase con su texto entero, los rojos sin marcar y los
    // que tienen verificaciones sin casilla.
    let prueba = con_preparado(200, 60);
    let texto = prueba.texto();
    for (host, esperado) in [
        ("app-01", "[ ] ⚠ app-01"),
        ("app-02", "[x] ⚠ app-02"),
        ("db-01", "[ ] ⚠ db-01"),
        ("db-02", "    ✕ db-02"),
        ("web-01", "[x] ✓ web-01"),
        ("web-05", "[x] · web-05"),
    ] {
        assert!(texto.contains(esperado), "{host}:\n{texto}");
    }
    // El rojo de bloqueo con NOPASSWD (decisión de Hector del 19 dic 2026), sin
    // marcar y con su aviso entero (aunque se parta): con NOPASSWD, una orden
    // libre puede llegar a root pese al bloqueo. Ya no es el amarillo que decía
    // que el bloqueo frenaba sudo en las órdenes.
    let junto: String = texto
        .split_whitespace()
        .filter(|palabra| !palabra.chars().all(|c| c == '│'))
        .collect::<Vec<_>>()
        .join(" ");
    assert!(junto.contains("sudo bloqueado (python3)"), "{texto}");
    assert!(
        junto.contains("con sudo sin contraseña, la vía libre puede ser root"),
        "{texto}"
    );
    assert!(!junto.contains("no lo que deje en el arranque"), "{texto}");
    assert!(
        junto.contains("sin bloqueo de sudo, pero sudo pide contraseña"),
        "{texto}"
    );
    assert!(
        texto.contains("grupo docker: con vía libre puede ser root"),
        "{texto}"
    );
}

#[test]
fn lo_preparado_en_ascii_dice_la_clase_con_su_palabra() {
    let entorno = arnes::entorno_fijo();
    sembrar(&entorno.rutas, true);
    let mut prueba = AppPrueba::con_entorno_y_tema(entorno, 100, 40, arnes::tema_ascii());
    prueba.app.agentes.generador = generar_clave_de_ejemplo;
    abrir_modo(&mut prueba);
    prueba.tecla(KeyCode::BackTab);
    prueba.tecla(KeyCode::Left);
    prueba.tecla(KeyCode::Tab);
    for caracter in "grupo".chars() {
        prueba.tecla(KeyCode::Char(caracter));
    }
    prueba.tecla(KeyCode::Char(' '));
    prueba.enviados();
    prueba.tecla(KeyCode::Enter);
    let (peticion_id, pedidos) = prueba
        .enviados()
        .into_iter()
        .find_map(|mensaje| match mensaje {
            MensajeCliente::PrepararLibre { peticion_id, hosts } => Some((peticion_id, hosts)),
            _ => None,
        })
        .expect("PrepararLibre");
    let hosts = las_cinco_clases(&prueba.app, &pedidos);
    prueba.servidor(MensajeServidor::LibrePreparado { peticion_id, hosts });
    let texto = prueba.texto();
    assert!(
        texto.chars().all(|c| c.is_ascii() || c.is_alphabetic()),
        "PREPARADO en ASCII:\n{texto}"
    );
    assert!(texto.contains("[x] ok web-01"), "{texto}");
}

/// Los hosts de la vía libre de ejemplo (la de la etiqueta staging), como los
/// difunde el servidor: web-01 abierta con sudo «hasta que acabe la ventana» y
/// app-01 suspendida.
fn libres_de_ejemplo(prueba: &AppPrueba, web01: i64) -> Vec<InfoLibreHost> {
    let modo_id = prueba
        .app
        .agentes
        .modos
        .iter()
        .find(|modo| modo.modo == ModoAgente::Libre)
        .expect("la vía libre de ejemplo")
        .id;
    let ahora = chrono::Utc::now().timestamp();
    let host = |host_id: i64, host: &str, estado, sudo, avisos: Vec<String>| InfoLibreHost {
        modo_id,
        host_id,
        host: host.to_string(),
        hasta_epoca: ahora + 4 * 3_600,
        estado,
        preparado: true,
        aviso_fin: false,
        bloqueo: Some(Bloqueo::Setpriv),
        sudo,
        avisos,
        recuentos: RecuentosLibre::default(),
        agentes: vec!["claude".to_string()],
        ptrace: false,
    };
    vec![
        host(
            web01,
            "web-01",
            EstadoLibre::Abierta,
            SudoLibre::Permitido,
            Vec::new(),
        ),
        host(
            900,
            "app-01",
            EstadoLibre::Suspendida,
            SudoLibre::PidePermiso,
            vec!["grupo docker: con vía libre puede ser root".to_string()],
        ),
    ]
}

/// La vista con datos, la vía libre de ejemplo con sus hosts y el foco en
/// MODOS (la vía libre es la primera: la mayor).
fn con_via_libre(cols: u16, filas: u16) -> AppPrueba {
    let (mut prueba, ids) = con_datos(cols, filas);
    let lista = libres_de_ejemplo(&prueba, ids.web01);
    prueba.servidor(MensajeServidor::LibreAgentes { lista });
    prueba.tecla(KeyCode::Tab);
    prueba
}

#[test]
fn instantaneas_de_modos_con_una_via_libre_y_su_sudo() {
    for (cols, filas) in TAMANOS {
        let prueba = con_via_libre(cols, filas);
        let texto = prueba.texto();
        assert!(
            texto.contains("sudo: hasta el fin"),
            "{cols}x{filas}:\n{texto}"
        );
        instantanea(&prueba, &format!("agentes_modos_libre_{cols}x{filas}"));
    }
}

#[test]
fn instantaneas_de_aceptar_la_via_libre() {
    for (cols, filas) in TAMANOS {
        // Sin actividad debajo: sus horas, tapadas a medias por el diálogo,
        // dependerían del reloj.
        let (mut prueba, ids) = app(cols, filas, true);
        prueba.tecla(KeyCode::F(11));
        let lista = libres_de_ejemplo(&prueba, ids.web01);
        prueba.servidor(MensajeServidor::LibreAgentes { lista });
        prueba.tecla(KeyCode::Tab);
        prueba.tecla(KeyCode::Char('a'));
        let texto = prueba.texto();
        assert!(
            texto.contains("ACEPTAR LA VÍA LIBRE"),
            "{cols}x{filas}:\n{texto}"
        );
        instantanea(&prueba, &format!("agentes_aceptar_libre_{cols}x{filas}"));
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

/// Regresión (revisión de cierre de la F18, cliente[2]): el diálogo cortaba el
/// nombre de cada destino a 16 columnas (12 en estrecho) y
/// `produccion-web-eu-01` y `produccion-web-eu-02` salían idénticos: se marcaba
/// uno a ciegas (un modo en el host equivocado). Ahora la columna toma el ancho
/// que sobra, los recortes que aun así chocan se desambiguan, y una línea fija
/// dice siempre el nombre completo del destino resaltado.
#[test]
fn instantaneas_del_modo_con_nombres_largos_que_se_parecen() {
    let hosts = hosts_con_nombres_parecidos();
    for (cols, filas) in [(40, 12), (60, 20), (80, 24), (200, 60)] {
        let (mut prueba, _) = app(cols, filas, false);
        let formulario = FormularioModo::nuevo(&hosts, &[], &[], 8, 60);
        prueba
            .app
            .abrir_dialogo(Dialogo::Agentes(Box::new(DialogoAgentes::Modo(Box::new(
                formulario,
            )))));
        prueba.paso_en(std::time::Instant::now());
        // Se resalta el segundo host (tras «todos los hosts») y se marca.
        prueba.tecla(KeyCode::Down);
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
            &format!("agentes_modo_nombres_largos_{cols}x{filas}"),
        );
    }
}

#[test]
fn instantaneas_de_configurar_un_agente() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = app(cols, filas, true);
        prueba.tecla(KeyCode::F(11));
        prueba.tecla(KeyCode::Char('c'));
        let texto = prueba.texto();
        assert!(!texto.contains(&clave_de_ejemplo()[12..]), "{texto}");
        instantanea(&prueba, &format!("agentes_configurar_{cols}x{filas}"));
        // Otro cliente, con un nombre que se normaliza.
        prueba.tecla(KeyCode::Char(' '));
        prueba.tecla(KeyCode::Tab);
        for _ in 0.."agente".len() {
            prueba.tecla(KeyCode::Backspace);
        }
        for caracter in "Mi Agente".chars() {
            prueba.tecla(KeyCode::Char(caracter));
        }
        instantanea(&prueba, &format!("agentes_configurar_otro_{cols}x{filas}"));
    }
}

#[test]
fn instantaneas_de_la_confirmacion_de_rehacer_la_clave() {
    for (cols, filas) in TAMANOS {
        let (mut prueba, _) = app(cols, filas, true);
        prueba.tecla(KeyCode::F(11));
        prueba.tecla(KeyCode::Char('R'));
        instantanea(&prueba, &format!("agentes_rehacer_{cols}x{filas}"));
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
/// `vistas_g` y para los de este fichero.
pub(crate) fn dialogos() -> Vec<(&'static str, FabricaDialogo)> {
    let modo = || {
        Dialogo::Agentes(Box::new(DialogoAgentes::Modo(Box::new(
            FormularioModo::nuevo(&[], &[], &[], 8, 60),
        ))))
    };
    let configurar = || {
        Dialogo::Agentes(Box::new(DialogoAgentes::Configurar(
            FormularioConfigurar::nuevo("magi_ag_EJEM", EstadoFichero::Falta),
        )))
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
    let aceptar = || {
        Dialogo::Agentes(Box::new(DialogoAgentes::Aceptar(VistaAceptar {
            modo_id: 1,
            destinos: "grupo produccion".to_string(),
            hosts: vec![Suspendido {
                host_id: 5,
                host: "app-01".to_string(),
                avisos: vec!["grupo docker: con vía libre puede ser root".to_string()],
            }],
            elegido: 0,
            visto: false,
        })))
    };
    let fin = || {
        Dialogo::Agentes(Box::new(DialogoAgentes::Fin(VistaFin::nueva(
            crate::vistas_t::resumen_de_ejemplo(),
        ))))
    };
    let retencion = || {
        let mut dialogo = crate::vistas_v::dialogo_de_ejemplo();
        dialogo.desplazamiento = 0;
        Dialogo::Retencion(Box::new(dialogo))
    };
    vec![
        ("MODO PARA AGENTES", Box::new(modo) as FabricaDialogo),
        ("ACEPTAR LA VÍA LIBRE", Box::new(aceptar)),
        ("CONFIGURAR UN AGENTE", Box::new(configurar)),
        ("LO QUE VIO EL AGENTE", Box::new(salida)),
        ("FIN DE LA VÍA LIBRE", Box::new(fin)),
        ("SUDO RETENIDO", Box::new(retencion)),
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
                Lista::AgentesModos,
                Lista::AgentesConectados,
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
