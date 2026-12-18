//! Pruebas de la vista Agentes de la Fase 18 sin hilos, red ni servidor:
//! `App::de_prueba`, el bucle real sobre un `TestBackend` y los mensajes del
//! servidor inyectados a mano.
//!
//! Cubren la apertura con `F11`, con `prefijo a` y con la paleta; las listas
//! del servidor (peticiones y actividad) y las fichas y permisos del almacén;
//! cada tecla con su efecto en el almacén, en REGISTRO y en lo que se manda al
//! servidor (`X` manda `CortarAgentes`; `x` y `r` no mandan nada); el alta de un
//! agente y su clave, que se enseña una sola vez y no queda en ninguna parte;
//! dar permiso con su aviso de `sin-agentes`; rehacer la clave y retirar la
//! ficha con confirmación; lo que vio el agente; la barra global en todas las
//! vistas; y entrada hostil (caracteres de control, respuestas que no se
//! esperaban, listas enormes).

use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use zeroize::Zeroizing;

use magi::agentes::claves::{self, ClaveGenerada};
use magi::agentes::peticiones::{InfoActividadAgente, InfoPeticionAgente, NecesidadSudo};
use magi::agentes::protocolo::EstadoPeticion;
use magi::almacen::agentes::{DestinoPermiso, NivelAgente, RETIRADO_POR_CORTE};
use magi::app::agentes::BloqueAgentes;
use magi::app::{App, Dialogo, Evento};
use magi::config::{Config, Rutas};
use magi::modelo::{DatosHost, EntradaRegistro, Origen};
use magi::protocolo::{
    EstadoSesionRemota, InfoSesion, MensajeCliente, MensajeServidor, RANGO_AGENTES,
};
use magi::tema::Tema;
use magi::ui::Vista;

struct Entorno {
    _temporal: tempfile::TempDir,
    rutas: Rutas,
    config: Config,
}

fn entorno() -> Entorno {
    let temporal = tempfile::Builder::new()
        .prefix("magiag")
        .tempdir()
        .expect("directorio temporal");
    let raiz = temporal.path().to_path_buf();
    Entorno {
        rutas: Rutas {
            datos: raiz.join("datos"),
            config: raiz.join("config"),
            estado: raiz.join("estado"),
            hogar: raiz.join("hogar"),
            runtime: raiz.join("runtime"),
        },
        config: Config::default(),
        _temporal: temporal,
    }
}

/// Ids de lo sembrado (no todas las pruebas usan todos).
#[allow(dead_code)]
#[derive(Debug, Clone, Copy)]
struct Sembrado {
    web01: i64,
    web02: i64,
    db01: i64,
    escritorio: i64,
    produccion: i64,
}

struct Prueba {
    app: App,
    terminal: Terminal<TestBackend>,
    enviados: tokio::sync::mpsc::UnboundedReceiver<MensajeCliente>,
    sembrado: Sembrado,
    entorno: Entorno,
}

/// Una clave de ejemplo (sin ningún valor real) que cambia en cada llamada.
/// Se construye por concatenación: nada que parezca un secreto literal.
fn generar_de_prueba() -> Result<ClaveGenerada, String> {
    static CONTADOR: AtomicUsize = AtomicUsize::new(1);
    let n = CONTADOR.fetch_add(1, Ordering::Relaxed);
    let clave = ["magi_ag_", "EJEMPLO", &format!("{n:036}")].concat();
    let hash = claves::hash_de(&clave);
    let prefijo: String = clave.chars().take(12).collect();
    Ok(ClaveGenerada {
        clave: Zeroizing::new(clave),
        hash,
        prefijo,
    })
}

impl Prueba {
    fn nueva() -> Self {
        Self::con_tamano(80, 24)
    }

    /// Una app con cinco hosts de ejemplo: `web-01` (etiqueta `staging`),
    /// `web-02` (con `sin-agentes`), `db-01`, los tres `ssh` y en el grupo
    /// `produccion`, y un escritorio RDP que no tiene agente.
    fn con_tamano(cols: u16, filas: u16) -> Self {
        let entorno = entorno();
        let sembrado = {
            let almacen = magi::almacen::abrir(&entorno.rutas.base_datos()).expect("almacén");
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
            Sembrado {
                web01: crear("web-01", &["staging"], Some(produccion), false),
                web02: crear(
                    "web-02",
                    &["staging", "sin-agentes"],
                    Some(produccion),
                    false,
                ),
                db01: crear("db-01", &[], Some(produccion), false),
                escritorio: crear("demo-escritorio", &["staging"], None, true),
                produccion,
            }
        };
        let almacen = magi::almacen::abrir(&entorno.rutas.base_datos()).expect("almacén");
        let (mut app, enviados) = App::de_prueba(
            entorno.rutas.clone(),
            entorno.config.clone(),
            Tema::respaldo(),
            almacen,
        )
        .expect("app de prueba");
        app.agentes.generador = generar_de_prueba;
        let mut terminal = Terminal::new(TestBackend::new(cols, filas)).expect("terminal");
        app.iniciar_pintado(&mut terminal).expect("pintado");
        Self {
            app,
            terminal,
            enviados,
            sembrado,
            entorno,
        }
    }

    fn tecla(&mut self, codigo: KeyCode) {
        self.tecla_con(codigo, KeyModifiers::NONE);
    }

    fn tecla_con(&mut self, codigo: KeyCode, modificadores: KeyModifiers) {
        self.app
            .procesar(Evento::Tecla(KeyEvent::new(codigo, modificadores)));
        self.paso();
    }

    fn escribir(&mut self, texto: &str) {
        for caracter in texto.chars() {
            self.tecla(KeyCode::Char(caracter));
        }
    }

    fn paso(&mut self) {
        self.app
            .paso(&mut self.terminal, Instant::now())
            .expect("paso");
    }

    fn servidor(&mut self, mensaje: MensajeServidor) {
        self.app.procesar(Evento::Servidor(mensaje));
        self.paso();
    }

    fn evento(&mut self, evento: Evento) {
        self.app.procesar(evento);
        self.paso();
    }

    fn drenar(&mut self) -> Vec<MensajeCliente> {
        let mut mensajes = Vec::new();
        while let Ok(mensaje) = self.enviados.try_recv() {
            mensajes.push(mensaje);
        }
        mensajes
    }

    fn redimensionar(&mut self, cols: u16, filas: u16) {
        self.terminal.backend_mut().resize(cols, filas);
        self.app
            .procesar_en(Evento::Redimension(cols, filas), Instant::now());
        self.app
            .paso(
                &mut self.terminal,
                Instant::now() + std::time::Duration::from_millis(60),
            )
            .expect("paso");
    }

    fn texto(&self) -> String {
        let buffer = self.terminal.backend().buffer();
        let mut lineas = Vec::new();
        for y in 0..buffer.area.height {
            let mut linea = String::new();
            for x in 0..buffer.area.width {
                linea.push_str(buffer[(x, y)].symbol());
            }
            lineas.push(linea.trim_end().to_string());
        }
        lineas.join("\n")
    }

    /// La última fila de la pantalla: la barra.
    fn barra(&self) -> String {
        self.texto().lines().last().unwrap_or_default().to_string()
    }

    fn abrir_vista(&mut self) {
        self.tecla(KeyCode::F(11));
        assert_eq!(self.app.vista, Vista::Agentes);
    }

    /// Crea un agente en el almacén como lo haría `n`, con su clave de ejemplo,
    /// y devuelve su id y su clave.
    fn sembrar_agente(&self, nombre: &str, nota: &str) -> (i64, String) {
        let clave = generar_de_prueba().unwrap();
        let id = self
            .app
            .almacen
            .crear_agente(nombre, nota, &clave.hash, &clave.prefijo)
            .expect("agente de prueba");
        (id, clave.clave.to_string())
    }

    fn registro(&self, tipo: &str) -> Vec<EntradaRegistro> {
        magi::almacen::registro::listar_todas(self.app.almacen.conexion(), None)
            .expect("registro")
            .into_iter()
            .filter(|entrada| entrada.tipo == tipo)
            .collect()
    }

    /// ¿Aparece el texto en algún fichero del entorno (`magi.db`, su WAL, el
    /// log...)? Es la prueba de que algo no se guardó «en ninguna parte».
    fn en_disco(&self, aguja: &str) -> Vec<String> {
        let mut donde = Vec::new();
        fn recorrer(dir: &Path, aguja: &[u8], donde: &mut Vec<String>) {
            let Ok(entradas) = std::fs::read_dir(dir) else {
                return;
            };
            for entrada in entradas.flatten() {
                let ruta = entrada.path();
                if ruta.is_dir() {
                    recorrer(&ruta, aguja, donde);
                } else if let Ok(bytes) = std::fs::read(&ruta) {
                    if bytes.windows(aguja.len()).any(|ventana| ventana == aguja) {
                        donde.push(ruta.display().to_string());
                    }
                }
            }
        }
        if let Some(raiz) = self.entorno.rutas.datos.parent() {
            recorrer(raiz, aguja.as_bytes(), &mut donde);
        }
        donde
    }
}

/// Una fecha RFC 3339 a `horas` de ahora (negativas, en el pasado).
fn fecha(horas: i64) -> String {
    (chrono::Local::now() + chrono::Duration::hours(horas))
        .format("%Y-%m-%dT%H:%M:%S%:z")
        .to_string()
}

fn peticion(
    numero: u64,
    agente: &str,
    host: &str,
    herramienta: &str,
    resumen: &str,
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
        creada_epoca: ahora - 40,
        caduca_epoca: ahora + 560,
        delibera: false,
        sudo: NecesidadSudo::No,
        estado: EstadoPeticion::Pendiente,
        libre: false,
        sudo_libre: false,
        aviso_arranque: None,
    }
}

#[allow(clippy::too_many_arguments)]
fn actividad(
    numero: u64,
    epoca: i64,
    agente: &str,
    host: &str,
    herramienta: &str,
    objetivo: &str,
    estado: EstadoPeticion,
    resumen: &str,
) -> InfoActividadAgente {
    InfoActividadAgente {
        id: RANGO_AGENTES + numero,
        epoca,
        agente: agente.to_string(),
        host: host.to_string(),
        herramienta: herramienta.to_string(),
        objetivo: objetivo.to_string(),
        estado,
        duracion_ms: Some(200),
        resumen: resumen.to_string(),
        libre: false,
    }
}

fn bienvenida(peticiones: Vec<InfoPeticionAgente>, sesiones: Vec<InfoSesion>) -> MensajeServidor {
    MensajeServidor::Bienvenida {
        peticiones_agente: peticiones,
        version: magi::protocolo::VERSION_PROTOCOLO,
        version_app: "1.7.0".to_string(),
        pid: 4242,
        cliente_id: 1,
        clientes: 1,
        sesiones,
        transferencias: Vec::new(),
        tuneles: Vec::new(),
        ejecuciones: Vec::new(),
        acciones_servicio: Vec::new(),
        tuneles_temporales: Vec::new(),
    }
}

fn sesion(id: u32, host: &str) -> InfoSesion {
    InfoSesion {
        id,
        nombre: host.to_string(),
        host_id: i64::from(id),
        host_nombre: host.to_string(),
        estado: EstadoSesionRemota::Abierta,
        motivo: None,
        identidad: "clave".to_string(),
        abierta_en: chrono::Utc::now().timestamp() - 7380,
        ventanas: 1,
        actividad_no_vista: false,
        reconexion: None,
        titulo: None,
        aviso: None,
        tmux: None,
        escritura_varios: false,
    }
}

/// La clave que la pantalla enseña: `magi_ag_` y 43 caracteres.
fn clave_en(texto: &str) -> Option<String> {
    let inicio = texto.find("magi_ag_")?;
    let clave: String = texto[inicio..].chars().take(51).collect();
    (clave.chars().count() == 51).then_some(clave)
}

/// Minutos que faltan para una fecha RFC 3339.
fn minutos_hasta(fecha: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(fecha)
        .unwrap()
        .signed_duration_since(chrono::Local::now())
        .num_minutes()
}

fn ahora_epoca() -> i64 {
    chrono::Utc::now().timestamp()
}

// ------------------------------------------------------------- abrir la vista

#[test]
fn f11_abre_la_vista_con_sus_bloques_vacios_y_q_vuelve() {
    let mut prueba = Prueba::nueva();
    assert_eq!(prueba.app.vista, Vista::Flota);
    prueba.abrir_vista();
    let texto = prueba.texto();
    for esperado in [
        "MAGI · AGENTES",
        "PETICIONES · 0",
        "sin peticiones",
        "AGENTES · 0",
        "sin agentes",
        "PERMISOS",
        "ACTIVIDAD · 0",
    ] {
        assert!(texto.contains(esperado), "falta «{esperado}»:\n{texto}");
    }
    prueba.tecla(KeyCode::Char('q'));
    assert_eq!(prueba.app.vista, Vista::Flota);
}

#[test]
fn la_paleta_lleva_a_agentes_donde_f11_no_llega() {
    let mut prueba = Prueba::nueva();
    prueba.tecla_con(KeyCode::Char('p'), KeyModifiers::CONTROL);
    prueba.escribir("agentes");
    assert!(prueba.texto().contains("agentes de IA (F11)"));
    prueba.tecla(KeyCode::Enter);
    assert_eq!(prueba.app.vista, Vista::Agentes);
}

#[test]
fn prefijo_a_abre_la_vista_desde_una_sesion_y_q_vuelve_a_ella() {
    let mut prueba = Prueba::nueva();
    prueba.servidor(bienvenida(Vec::new(), vec![sesion(1, "web-01")]));
    prueba.tecla(KeyCode::F(3));
    prueba.tecla(KeyCode::Enter);
    assert_eq!(prueba.app.vista, Vista::Sesion);
    prueba.drenar();
    // prefijo (Ctrl+]) y `a`.
    prueba.tecla_con(KeyCode::Char(']'), KeyModifiers::CONTROL);
    prueba.tecla(KeyCode::Char('a'));
    assert_eq!(prueba.app.vista, Vista::Agentes);
    assert!(
        prueba
            .drenar()
            .iter()
            .any(|mensaje| matches!(mensaje, MensajeCliente::Desadjuntar { sesion_id: 1 })),
        "al salir de la sesión se suelta la pestaña"
    );
    prueba.tecla(KeyCode::Char('q'));
    assert_eq!(prueba.app.vista, Vista::Sesion);
}

#[test]
fn f11_en_una_sesion_va_al_remoto_y_no_abre_la_vista() {
    let mut prueba = Prueba::nueva();
    prueba.servidor(bienvenida(Vec::new(), vec![sesion(1, "web-01")]));
    prueba.tecla(KeyCode::F(3));
    prueba.tecla(KeyCode::Enter);
    prueba.drenar();
    prueba.tecla(KeyCode::F(11));
    assert_eq!(prueba.app.vista, Vista::Sesion);
    assert!(
        prueba
            .drenar()
            .iter()
            .any(|mensaje| matches!(mensaje, MensajeCliente::Teclas { .. })),
        "en la sesión, F11 es del programa remoto"
    );
}

#[test]
fn con_cambios_sin_guardar_f11_pregunta_antes_de_irse_de_la_ficha() {
    let mut prueba = Prueba::nueva();
    prueba.tecla(KeyCode::F(2));
    prueba.tecla(KeyCode::Char('n'));
    assert_eq!(prueba.app.vista, Vista::Ficha);
    prueba.escribir("algo");
    prueba.tecla(KeyCode::F(11));
    assert_eq!(prueba.app.vista, Vista::Ficha, "no se va sin preguntar");
    assert!(prueba.texto().contains("DESCARTAR CAMBIOS"));
    prueba.tecla(KeyCode::Char('s'));
    assert_eq!(prueba.app.vista, Vista::Agentes);
    // Y `q` no vuelve a una ficha que ya no existe.
    prueba.tecla(KeyCode::Char('q'));
    assert_ne!(prueba.app.vista, Vista::Ficha);
}

// ---------------------------------------------- listas del servidor y barra

#[test]
fn las_listas_del_servidor_se_pintan_y_la_barra_dice_cuantas_son() {
    let mut prueba = Prueba::nueva();
    prueba.servidor(MensajeServidor::PeticionesAgente {
        lista: vec![
            peticion(1, "claude", "web-01", "ejecutar", "systemctl restart nginx"),
            peticion(
                2,
                "claude",
                "db-01",
                "escribir_fichero",
                "/etc/postgresql/16/main/pg.conf",
            ),
        ],
    });
    let ahora = ahora_epoca();
    prueba.servidor(MensajeServidor::ActividadAgentes {
        lista: vec![
            actividad(
                10,
                ahora - 30,
                "claude",
                "web-01",
                "leer_fichero",
                "/etc/nginx/nginx.conf",
                EstadoPeticion::Hecha,
                "3,1 KiB",
            ),
            actividad(
                11,
                ahora - 10,
                "claude",
                "db-01",
                "leer_fichero",
                "/srv/app/.env",
                EstadoPeticion::Denegada,
                "sensible",
            ),
        ],
    });
    // La barra se ve en cualquier vista: aquí, en Flota.
    let barra = prueba.barra();
    assert!(barra.contains("⚠ 2 peticiones de agentes"), "{barra}");
    assert!(barra.contains("F11"), "{barra}");
    assert!(
        !barra.contains("systemctl") && !barra.contains("/etc/"),
        "la barra no dice la orden ni la ruta: {barra}"
    );
    prueba.abrir_vista();
    let texto = prueba.texto();
    for esperado in [
        "PETICIONES · 2",
        "systemctl restart nginx",
        "hace 40 s",
        "ACTIVIDAD · 2",
        "/etc/nginx/nginx.conf",
        "✓ 3,1 KiB",
        "✕ sensible",
    ] {
        assert!(texto.contains(esperado), "falta «{esperado}»:\n{texto}");
    }
}

#[test]
fn la_barra_de_peticiones_sale_en_todas_las_vistas_y_se_va_con_la_lista() {
    let mut prueba = Prueba::nueva();
    prueba.servidor(MensajeServidor::PeticionesAgente {
        lista: vec![peticion(1, "claude", "web-01", "ejecutar", "df -h")],
    });
    for tecla in [
        KeyCode::F(1),
        KeyCode::F(2),
        KeyCode::F(5),
        KeyCode::F(6),
        KeyCode::F(7),
        KeyCode::F(8),
        KeyCode::F(11),
    ] {
        prueba.tecla(tecla);
        let barra = prueba.barra();
        assert!(
            barra.contains("⚠ 1 petición de agentes") && barra.contains("F11"),
            "en {:?}: {barra}",
            prueba.app.vista
        );
    }
    prueba.servidor(MensajeServidor::PeticionesAgente { lista: Vec::new() });
    assert!(!prueba.barra().contains("petición"), "{}", prueba.barra());
}

#[test]
fn las_en_curso_no_cuentan_como_pendientes_en_la_barra() {
    let mut prueba = Prueba::nueva();
    let mut en_curso = peticion(1, "claude", "web-01", "ejecutar", "sleep 60");
    en_curso.estado = EstadoPeticion::EnCurso;
    prueba.servidor(MensajeServidor::PeticionesAgente {
        lista: vec![en_curso],
    });
    assert!(!prueba.barra().contains("petición"), "{}", prueba.barra());
    prueba.abrir_vista();
    assert!(prueba.texto().contains("PETICIONES · 0"));
}

#[test]
fn en_la_sesion_la_barra_dice_el_agente_y_el_host_de_la_primera() {
    let mut prueba = Prueba::nueva();
    prueba.servidor(bienvenida(
        vec![
            peticion(1, "claude", "web-01", "ejecutar", "rm -rf /tmp/x"),
            peticion(2, "opencode", "db-01", "ejecutar", "reboot"),
        ],
        vec![sesion(1, "web-01")],
    ));
    prueba.tecla(KeyCode::F(3));
    prueba.tecla(KeyCode::Enter);
    assert_eq!(prueba.app.vista, Vista::Sesion);
    let barra = prueba.barra();
    assert!(
        barra.contains("⚠ 2 peticiones de agentes · claude en web-01 · F11"),
        "{barra}"
    );
    assert!(
        !barra.contains("rm -rf") && !barra.contains("reboot"),
        "{barra}"
    );
}

#[test]
fn la_bienvenida_de_una_ventana_nueva_trae_las_peticiones() {
    let mut prueba = Prueba::nueva();
    prueba.servidor(bienvenida(
        vec![peticion(1, "claude", "web-01", "ejecutar", "df -h")],
        Vec::new(),
    ));
    assert_eq!(prueba.app.agentes.pendientes().len(), 1);
    assert!(
        prueba.barra().contains("⚠ 1 petición de agentes"),
        "{}",
        prueba.barra()
    );
}

#[test]
fn un_mensaje_de_la_barra_pasa_por_delante_de_las_peticiones() {
    let mut prueba = Prueba::nueva();
    prueba.servidor(MensajeServidor::PeticionesAgente {
        lista: vec![peticion(1, "claude", "web-01", "ejecutar", "df -h")],
    });
    // Un mensaje (aquí, el de una tecla que no vale en este bloque).
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('x'));
    let barra = prueba.barra();
    assert!(
        barra.contains("elígelo en AGENTES") && !barra.contains("petición"),
        "{barra}"
    );
}

#[test]
fn con_el_servidor_caido_la_barra_no_afirma_lo_que_no_sabe() {
    let mut prueba = Prueba::nueva();
    prueba.servidor(MensajeServidor::PeticionesAgente {
        lista: vec![peticion(1, "claude", "web-01", "ejecutar", "df -h")],
    });
    prueba.servidor(MensajeServidor::ActividadAgentes {
        lista: vec![actividad(
            10,
            ahora_epoca(),
            "claude",
            "web-01",
            "ejecutar",
            "df -h",
            EstadoPeticion::Hecha,
            "0",
        )],
    });
    prueba.evento(Evento::ServidorCaido);
    assert!(prueba.app.agentes.peticiones.is_empty());
    assert!(prueba.app.agentes.actividad.is_empty());
    prueba.tecla(KeyCode::Char('n')); // cierra el diálogo SERVIDOR CAÍDO
    prueba.abrir_vista();
    let texto = prueba.texto();
    assert!(!texto.contains("⚠ 1 petición"), "{texto}");
    assert!(texto.contains("sin conexión con el servidor"), "{texto}");
}

// -------------------------------------------------- bloques, teclas y filtro

#[test]
fn tab_recorre_los_bloques_y_el_intro_de_agentes_pasa_a_sus_permisos() {
    let mut prueba = Prueba::nueva();
    prueba.sembrar_agente("claude", "");
    prueba.abrir_vista();
    assert_eq!(prueba.app.agentes.bloque, BloqueAgentes::Peticiones);
    prueba.tecla(KeyCode::Tab);
    assert_eq!(prueba.app.agentes.bloque, BloqueAgentes::Agentes);
    prueba.tecla(KeyCode::Enter);
    assert_eq!(prueba.app.agentes.bloque, BloqueAgentes::Permisos);
    prueba.tecla(KeyCode::Tab);
    assert_eq!(prueba.app.agentes.bloque, BloqueAgentes::Actividad);
    prueba.tecla(KeyCode::Tab);
    assert_eq!(prueba.app.agentes.bloque, BloqueAgentes::Peticiones);
    prueba.tecla(KeyCode::BackTab);
    assert_eq!(prueba.app.agentes.bloque, BloqueAgentes::Actividad);
}

#[test]
fn las_flechas_mueven_la_eleccion_por_identidad_y_sobrevive_a_la_lista_nueva() {
    let mut prueba = Prueba::nueva();
    let lista = |extra: bool| {
        let mut lista = vec![
            peticion(1, "claude", "web-01", "ejecutar", "uno"),
            peticion(2, "claude", "web-01", "ejecutar", "dos"),
            peticion(3, "claude", "web-01", "ejecutar", "tres"),
        ];
        if extra {
            lista.insert(
                0,
                peticion(9, "claude", "web-01", "ejecutar", "nueva arriba"),
            );
        }
        lista
    };
    prueba.servidor(MensajeServidor::PeticionesAgente {
        lista: lista(false),
    });
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Down);
    assert_eq!(
        prueba
            .app
            .agentes
            .peticion_actual()
            .map(|p| p.resumen.clone()),
        Some("dos".to_string())
    );
    // Llega la lista con una petición nueva arriba: sigue la misma.
    prueba.servidor(MensajeServidor::PeticionesAgente { lista: lista(true) });
    assert_eq!(
        prueba
            .app
            .agentes
            .peticion_actual()
            .map(|p| p.resumen.clone()),
        Some("dos".to_string())
    );
    // Y si desaparece la elegida, cae en una vecina, no en el vacío.
    prueba.servidor(MensajeServidor::PeticionesAgente {
        lista: vec![peticion(1, "claude", "web-01", "ejecutar", "uno")],
    });
    assert_eq!(
        prueba
            .app
            .agentes
            .peticion_actual()
            .map(|p| p.resumen.clone()),
        Some("uno".to_string())
    );
    prueba.tecla(KeyCode::End);
    prueba.tecla(KeyCode::Home);
}

#[test]
fn el_filtro_de_un_bloque_solo_filtra_ese_bloque() {
    let mut prueba = Prueba::nueva();
    let ahora = ahora_epoca();
    prueba.servidor(MensajeServidor::ActividadAgentes {
        lista: vec![
            actividad(
                1,
                ahora - 5,
                "claude",
                "web-01",
                "ejecutar",
                "df -h",
                EstadoPeticion::Hecha,
                "0",
            ),
            actividad(
                2,
                ahora - 4,
                "claude",
                "db-01",
                "logs",
                "postgresql",
                EstadoPeticion::Hecha,
                "200 lín.",
            ),
        ],
    });
    prueba.servidor(MensajeServidor::PeticionesAgente {
        lista: vec![peticion(3, "claude", "web-01", "ejecutar", "reboot")],
    });
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Tab);
    prueba.tecla(KeyCode::Tab);
    prueba.tecla(KeyCode::Tab);
    assert_eq!(prueba.app.agentes.bloque, BloqueAgentes::Actividad);
    prueba.tecla(KeyCode::Char('/'));
    prueba.escribir("postgres");
    let texto = prueba.texto();
    assert!(texto.contains("/ postgres"), "{texto}");
    assert!(
        texto.contains("postgresql") && !texto.contains("df -h"),
        "{texto}"
    );
    assert!(
        texto.contains("reboot"),
        "las peticiones no se filtran: {texto}"
    );
    prueba.tecla(KeyCode::Enter);
    assert!(!prueba.app.agentes.filtrando);
    // `Esc` quita el filtro antes de salir de la vista.
    prueba.tecla(KeyCode::Esc);
    assert_eq!(prueba.app.vista, Vista::Agentes);
    assert!(prueba.texto().contains("df -h"));
    prueba.tecla(KeyCode::Esc);
    assert_eq!(prueba.app.vista, Vista::Flota);
}

#[test]
fn pegar_texto_va_al_filtro_y_sin_saltos() {
    let mut prueba = Prueba::nueva();
    prueba.servidor(MensajeServidor::PeticionesAgente {
        lista: vec![peticion(1, "claude", "web-01", "ejecutar", "df -h")],
    });
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('/'));
    prueba.evento(Evento::Pegado("web\n-01\u{1b}[2J".to_string()));
    assert_eq!(prueba.app.agentes.filtro_del_bloque(), "web-01[2J");
    // Sin escribir el filtro, un pegado no va a ninguna parte.
    prueba.tecla(KeyCode::Esc);
    prueba.evento(Evento::Pegado("otra cosa".to_string()));
    assert_eq!(prueba.app.agentes.filtro_del_bloque(), "");
}

#[test]
fn intro_en_una_peticion_la_revisa_y_nunca_cambia_nada_en_un_host() {
    let mut prueba = Prueba::nueva();
    prueba.servidor(MensajeServidor::PeticionesAgente {
        lista: vec![peticion(1, "claude", "web-01", "ejecutar", "reboot")],
    });
    prueba.abrir_vista();
    prueba.drenar();
    prueba.tecla(KeyCode::Enter);
    for mensaje in prueba.drenar() {
        match mensaje {
            // Lo que pide el diálogo de aprobación (otra pista): el detalle de
            // esa petición, nada más.
            MensajeCliente::PedirDetallePeticion { peticion, .. } => {
                assert_eq!(peticion, RANGO_AGENTES + 1);
            }
            otro => panic!("↵ solo puede pedir el detalle, mandó {otro:?}"),
        }
    }
}

// ---------------------------------------------------------------- nuevo agente

#[test]
fn n_crea_la_ficha_guarda_solo_el_hash_y_el_prefijo_y_ensena_la_clave_una_vez() {
    let mut prueba = Prueba::nueva();
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('n'));
    assert!(prueba.texto().contains("NUEVO AGENTE"));
    prueba.escribir("claude");
    prueba.tecla(KeyCode::Tab);
    prueba.escribir("Claude Code en el portátil");
    prueba.tecla(KeyCode::Enter);

    // La clave se ve, entera, con el aviso de a dónde sale lo que lea.
    let texto = prueba.texto();
    let clave = clave_en(&texto).unwrap_or_else(|| panic!("la clave a la vista:\n{texto}"));
    assert!(texto.contains("solo se enseña ahora"), "{texto}");
    assert!(texto.contains("proveedor"), "{texto}");
    assert!(
        texto.contains("Claude Code") && texto.contains("genérico"),
        "{texto}"
    );

    // En el almacén: el hash y el prefijo, nunca la clave.
    let fichas = prueba.app.almacen.listar_agentes().unwrap();
    assert_eq!(fichas.len(), 1);
    assert_eq!(fichas[0].nombre, "claude");
    assert_eq!(fichas[0].nota, "Claude Code en el portátil");
    assert_eq!(fichas[0].clave_hash, claves::hash_de(&clave));
    assert_eq!(fichas[0].clave_prefijo, clave[..12]);
    assert!(
        prueba.en_disco(&clave).is_empty(),
        "la clave en claro está en disco: {:?}",
        prueba.en_disco(&clave)
    );
    assert!(
        prueba.en_disco(&clave[8..]).is_empty(),
        "el cuerpo de la clave está en disco"
    );

    // REGISTRO: el prefijo, nunca la clave ni su hash.
    let entradas = prueba.registro("agente_creado");
    assert_eq!(entradas.len(), 1);
    assert!(entradas[0].detalle.contains("claude"));
    assert!(entradas[0].detalle.contains(&clave[..12]));
    assert!(!entradas[0].detalle.contains(&clave[12..]));
    assert!(!entradas[0].detalle.contains(&fichas[0].clave_hash));

    // `c` y `g` copian los bloques sin cerrar el diálogo.
    prueba.tecla(KeyCode::Char('c'));
    assert!(
        prueba.barra().contains("bloque de Claude Code copiado"),
        "{}",
        prueba.barra()
    );
    assert!(clave_en(&prueba.texto()).is_some(), "sigue a la vista");
    prueba.tecla(KeyCode::Char('g'));
    assert!(prueba.barra().contains("genérico"), "{}", prueba.barra());
    // `↵` y `q` no la cierran: solo `Esc`.
    prueba.tecla(KeyCode::Enter);
    prueba.tecla(KeyCode::Char('q'));
    assert!(clave_en(&prueba.texto()).is_some());

    // Al cerrarla, la clave no vuelve: ni en pantalla, ni en el estado.
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.app.dialogo.is_none());
    assert!(clave_en(&prueba.texto()).is_none(), "{}", prueba.texto());
    assert!(!format!("{:?}", prueba.app.agentes).contains(&clave[12..]));
    assert!(
        prueba.texto().contains("claude"),
        "la ficha sale en la lista"
    );
    prueba.tecla(KeyCode::Char('c'));
    assert!(clave_en(&prueba.texto()).is_none());
}

#[test]
fn n_rechaza_un_nombre_invalido_o_repetido_sin_crear_nada_y_sin_perder_el_dialogo() {
    let mut prueba = Prueba::nueva();
    prueba.sembrar_agente("claude", "");
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('n'));
    prueba.escribir("Claude");
    prueba.tecla(KeyCode::Enter);
    let texto = prueba.texto();
    assert!(
        texto.contains("NUEVO AGENTE") && texto.contains("minúsculas"),
        "{texto}"
    );
    assert_eq!(prueba.app.almacen.listar_agentes().unwrap().len(), 1);
    assert!(prueba.registro("agente_creado").is_empty());
    // Repetido.
    for _ in 0..6 {
        prueba.tecla(KeyCode::Backspace);
    }
    prueba.escribir("claude");
    prueba.tecla(KeyCode::Enter);
    assert!(prueba.texto().contains("ya existe"), "{}", prueba.texto());
    assert_eq!(prueba.app.almacen.listar_agentes().unwrap().len(), 1);
    // Una nota con caracteres de control tampoco.
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.app.dialogo.is_none());
}

#[test]
fn la_clave_sale_desde_arriba_aunque_el_formulario_estuviera_desplazado() {
    let mut prueba = Prueba::con_tamano(40, 12);
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('n'));
    prueba.escribir("Mal");
    prueba.tecla(KeyCode::Enter); // el error alarga el formulario: se desplaza
    for _ in 0..3 {
        prueba.tecla(KeyCode::Backspace);
    }
    prueba.escribir("bien");
    prueba.tecla(KeyCode::Tab);
    prueba.tecla(KeyCode::Enter);
    let texto = prueba.texto();
    assert!(
        texto.contains("magi_ag_EJEMPLO"),
        "la clave a la vista:\n{texto}"
    );
    assert!(texto.contains("↑↓ 1/"), "empieza arriba:\n{texto}");
    assert_eq!(prueba.app.desplazamiento_modal, 0);
}

#[test]
fn un_nombre_retirado_no_se_reutiliza() {
    let mut prueba = Prueba::nueva();
    let (id, _) = prueba.sembrar_agente("claude", "");
    prueba.app.almacen.retirar_agente(id).unwrap();
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('n'));
    prueba.escribir("claude");
    prueba.tecla(KeyCode::Enter);
    assert!(prueba.texto().contains("retirada"), "{}", prueba.texto());
}

// ---------------------------------------------------------------- dar permiso

#[test]
fn p_da_un_permiso_con_su_nivel_destinos_duracion_y_sensibles() {
    let mut prueba = Prueba::nueva();
    let (agente, _) = prueba.sembrar_agente("claude", "");
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('p'));
    let texto = prueba.texto();
    for esperado in [
        "DAR PERMISO A claude",
        "( ) operar",
        "(•) mirar",
        "web-01",
        "grupo · 3 hosts (1 sin-agentes)",
        "(•) 8 h",
        "proveedor",
    ] {
        assert!(texto.contains(esperado), "falta «{esperado}»:\n{texto}");
    }
    // Los escritorios no tienen agente y `sin-agentes` no es un destino.
    assert!(!texto.contains("demo-escritorio"), "{texto}");
    // Marca web-01 (db-01 es la primera, por orden), elige 24 h, sensibles y
    // operar.
    prueba.tecla(KeyCode::Down);
    prueba.tecla(KeyCode::Char(' '));
    prueba.tecla(KeyCode::Tab); // duración
    prueba.tecla(KeyCode::Right);
    prueba.tecla(KeyCode::Tab); // sensibles
    prueba.tecla(KeyCode::Char(' '));
    prueba.tecla(KeyCode::Tab); // nivel
    prueba.tecla(KeyCode::Right);
    prueba.tecla(KeyCode::Enter);
    assert!(prueba.app.dialogo.is_none(), "{}", prueba.texto());

    let permisos = prueba.app.almacen.listar_permisos_agente(agente).unwrap();
    assert_eq!(permisos.len(), 1);
    assert_eq!(permisos[0].nivel, NivelAgente::Operar);
    assert!(permisos[0].sensibles);
    assert_eq!(
        permisos[0].destinos,
        vec![DestinoPermiso::Host(prueba.sembrado.web01)]
    );
    let creado = chrono::DateTime::parse_from_rfc3339(&permisos[0].creado_en).unwrap();
    let caduca = chrono::DateTime::parse_from_rfc3339(&permisos[0].caduca_en).unwrap();
    assert_eq!((caduca - creado).num_hours(), 24);
    // REGISTRO, con el efecto.
    let entradas = prueba.registro("permiso_agente_dado");
    assert_eq!(entradas.len(), 1);
    for esperado in ["claude", "operar", "web-01", "sensibles: sí"] {
        assert!(
            entradas[0].detalle.contains(esperado),
            "{}",
            entradas[0].detalle
        );
    }
    // La vista lo enseña.
    let texto = prueba.texto();
    assert!(texto.contains("PERMISOS DE claude"), "{texto}");
    assert!(
        texto.contains("operar") && texto.contains("sens."),
        "{texto}"
    );
    assert!(texto.contains("1 permiso"), "{texto}");
    // Dar un permiso no manda nada al servidor.
    assert!(prueba.drenar().is_empty());
}

#[test]
fn p_busca_destinos_cuenta_hosts_y_avisa_de_sin_agentes() {
    let mut prueba = Prueba::nueva();
    prueba.sembrar_agente("claude", "");
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('p'));
    prueba.escribir("etiqueta");
    let texto = prueba.texto();
    assert!(
        texto.contains("etiqueta · 2 hosts (1 sin-agentes)"),
        "{texto}"
    );
    assert!(!texto.contains("web-01   "), "la búsqueda filtra: {texto}");
    // Un host con `sin-agentes` se ve con su aviso.
    for _ in 0..8 {
        prueba.tecla(KeyCode::Backspace);
    }
    prueba.escribir("web-02");
    assert!(
        prueba.texto().contains("host · sin-agentes"),
        "{}",
        prueba.texto()
    );
    assert!(
        prueba.texto().contains("el agente no verá ese host"),
        "{}",
        prueba.texto()
    );
}

#[test]
fn p_sin_destinos_no_da_nada_y_dice_por_que() {
    let mut prueba = Prueba::nueva();
    let (agente, _) = prueba.sembrar_agente("claude", "");
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('p'));
    prueba.tecla(KeyCode::Enter);
    assert!(
        prueba.texto().contains("marca al menos un destino"),
        "{}",
        prueba.texto()
    );
    assert!(prueba
        .app
        .almacen
        .listar_permisos_agente(agente)
        .unwrap()
        .is_empty());
    assert!(prueba.registro("permiso_agente_dado").is_empty());
}

#[test]
fn p_enseña_el_error_del_almacen_si_el_host_ya_no_existe() {
    let mut prueba = Prueba::nueva();
    let (agente, _) = prueba.sembrar_agente("claude", "");
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('p'));
    prueba.tecla(KeyCode::Down);
    prueba.tecla(KeyCode::Char(' ')); // web-01
                                      // Mientras el diálogo está abierto, el host se borra en otro sitio.
    prueba
        .app
        .almacen
        .borrar_host(prueba.sembrado.web01)
        .unwrap();
    prueba.tecla(KeyCode::Enter);
    assert!(
        prueba.texto().contains("ya no existe"),
        "{}",
        prueba.texto()
    );
    assert!(prueba
        .app
        .almacen
        .listar_permisos_agente(agente)
        .unwrap()
        .is_empty());
    assert!(prueba.registro("permiso_agente_dado").is_empty());
    prueba.tecla(KeyCode::Esc);
}

#[test]
fn p_sin_ningun_agente_dice_que_se_cree_uno() {
    let mut prueba = Prueba::nueva();
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('p'));
    assert!(prueba.app.dialogo.is_none());
    assert!(prueba.barra().contains("n crea uno"), "{}", prueba.barra());
}

#[test]
fn la_duracion_por_defecto_es_la_de_modo_horas() {
    let mut entorno_config = Prueba::nueva();
    entorno_config.sembrar_agente("claude", "");
    entorno_config.app.config.agentes.modo_horas = 12;
    entorno_config.abrir_vista();
    entorno_config.tecla(KeyCode::Char('p'));
    let texto = entorno_config.texto();
    assert!(texto.contains("(•) 12 h"), "{texto}");
    assert!(texto.contains("( ) 8 h"), "{texto}");
}

// ----------------------------------------------- renovar, retirar y cortar

/// Un agente con un permiso vigente (8 h) y otro caducado, en web-01.
fn con_dos_permisos(prueba: &mut Prueba) -> (i64, i64, i64) {
    let (agente, _) = prueba.sembrar_agente("claude", "");
    let conexion = prueba.app.almacen.conexion();
    let vigente = magi::almacen::agentes::dar_permiso(
        conexion,
        agente,
        NivelAgente::Shell,
        false,
        &[DestinoPermiso::Host(prueba.sembrado.web01)],
        8,
        &fecha(0),
    )
    .unwrap();
    let caducado = magi::almacen::agentes::dar_permiso(
        conexion,
        agente,
        NivelAgente::Mirar,
        false,
        &[DestinoPermiso::Grupo(prueba.sembrado.produccion)],
        1,
        &fecha(-3),
    )
    .unwrap();
    (agente, vigente, caducado)
}

#[test]
fn r_renueva_un_permiso_caducado_y_anota_su_efecto() {
    let mut prueba = Prueba::nueva();
    let (_, _, caducado) = con_dos_permisos(&mut prueba);
    prueba.abrir_vista();
    let texto = prueba.texto();
    assert!(
        texto.contains("caducado") && !texto.contains("2 permisos"),
        "{texto}"
    );
    assert!(
        texto.contains("1 permiso"),
        "solo cuenta el vigente: {texto}"
    );
    prueba.drenar();
    // Al bloque de permisos y al segundo (el caducado va detrás de los vigentes).
    prueba.tecla(KeyCode::Tab);
    prueba.tecla(KeyCode::Tab);
    prueba.tecla(KeyCode::Down);
    assert_eq!(
        prueba.app.agentes.cursor_permisos.id,
        Some(caducado),
        "el caducado es el segundo"
    );
    prueba.tecla(KeyCode::Char('r'));
    let permiso = prueba
        .app
        .almacen
        .obtener_permiso_agente(caducado)
        .unwrap()
        .unwrap();
    assert!(permiso.renovado_en.is_some());
    assert!(permiso.vigente(&magi::modelo::fecha_ahora()), "ahora vale");
    let minutos = minutos_hasta(&permiso.caduca_en);
    assert!(
        (7 * 60..=8 * 60).contains(&minutos),
        "caduca en 8 h, no suma: {minutos} min"
    );
    let entradas = prueba.registro("permiso_agente_renovado");
    assert_eq!(entradas.len(), 1);
    assert!(entradas[0].detalle.contains("claude"));
    assert!(entradas[0].detalle.contains(&format!("permiso {caducado}")));
    assert!(
        prueba.barra().contains("permiso renovado"),
        "{}",
        prueba.barra()
    );
    // No toca el servidor ni ningún host.
    assert!(prueba.drenar().is_empty());
}

#[test]
fn r_sobre_un_permiso_que_dura_mas_avisa_de_que_lo_acorta() {
    let mut prueba = Prueba::nueva();
    let (agente, _) = prueba.sembrar_agente("claude", "");
    let largo = magi::almacen::agentes::dar_permiso(
        prueba.app.almacen.conexion(),
        agente,
        NivelAgente::Mirar,
        false,
        &[DestinoPermiso::Host(prueba.sembrado.web01)],
        168,
        &fecha(0),
    )
    .unwrap();
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Tab);
    prueba.tecla(KeyCode::Char('r'));
    let barra = prueba.barra();
    assert!(barra.contains("renovar cuenta desde ahora"), "{barra}");
    let permiso = prueba
        .app
        .almacen
        .obtener_permiso_agente(largo)
        .unwrap()
        .unwrap();
    let horas = minutos_hasta(&permiso.caduca_en) / 60;
    assert!(horas <= 8, "fija ahora + duración: {horas} h");
}

#[test]
fn x_retira_el_permiso_elegido_sin_confirmar_y_sin_tocar_el_servidor() {
    let mut prueba = Prueba::nueva();
    let (_, vigente, _) = con_dos_permisos(&mut prueba);
    prueba.abrir_vista();
    prueba.drenar();
    prueba.tecla(KeyCode::Tab);
    prueba.tecla(KeyCode::Char('x'));
    assert!(prueba.app.dialogo.is_none(), "sin confirmar");
    let permiso = prueba
        .app
        .almacen
        .obtener_permiso_agente(vigente)
        .unwrap()
        .unwrap();
    assert!(permiso.esta_retirado());
    assert_eq!(permiso.retirado_por.as_deref(), Some("usuario"));
    let entradas = prueba.registro("permiso_agente_retirado");
    assert_eq!(entradas.len(), 1);
    assert!(entradas[0].detalle.contains("claude"));
    assert!(
        prueba.drenar().is_empty(),
        "retirar un permiso no manda nada"
    );
    // Un retirado no vuelve: ya no sale en la lista.
    assert!(!prueba.texto().contains("shell"), "{}", prueba.texto());
}

#[test]
fn r_y_x_fuera_de_agentes_y_permisos_no_hacen_nada_y_lo_dicen() {
    let mut prueba = Prueba::nueva();
    let (_, vigente, _) = con_dos_permisos(&mut prueba);
    prueba.servidor(MensajeServidor::PeticionesAgente {
        lista: vec![peticion(1, "claude", "web-01", "ejecutar", "df -h")],
    });
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('x'));
    assert!(
        prueba.barra().contains("elígelo en AGENTES o PERMISOS"),
        "{}",
        prueba.barra()
    );
    prueba.tecla(KeyCode::Char('r'));
    let permiso = prueba
        .app
        .almacen
        .obtener_permiso_agente(vigente)
        .unwrap()
        .unwrap();
    assert!(!permiso.esta_retirado() && permiso.renovado_en.is_none());
    assert!(prueba.drenar().is_empty());
}

#[test]
fn x_mayuscula_lo_corta_todo_sin_confirmar_y_manda_cortar_al_servidor() {
    let mut prueba = Prueba::nueva();
    let (agente, vigente, caducado) = con_dos_permisos(&mut prueba);
    let (otro, _) = prueba.sembrar_agente("opencode", "");
    let otro_permiso = magi::almacen::agentes::dar_permiso(
        prueba.app.almacen.conexion(),
        otro,
        NivelAgente::Mirar,
        false,
        &[DestinoPermiso::Host(prueba.sembrado.db01)],
        1,
        &fecha(0),
    )
    .unwrap();
    prueba.abrir_vista();
    prueba.drenar();
    prueba.tecla(KeyCode::Char('X'));
    assert!(
        prueba.app.dialogo.is_none(),
        "X no pide confirmación (D482)"
    );
    // Retira los vigentes de todos los agentes; el caducado no se toca.
    let conexion = prueba.app.almacen.conexion();
    for (id, retirado) in [(vigente, true), (otro_permiso, true), (caducado, false)] {
        let permiso = magi::almacen::agentes::obtener_permiso(conexion, id)
            .unwrap()
            .unwrap();
        assert_eq!(permiso.esta_retirado(), retirado, "permiso {id}");
        if retirado {
            assert_eq!(permiso.retirado_por.as_deref(), Some(RETIRADO_POR_CORTE));
        }
    }
    assert!(prueba
        .app
        .almacen
        .permisos_vigentes_agente(agente)
        .unwrap()
        .is_empty());
    // Y manda `CortarAgentes` al servidor.
    let enviados = prueba.drenar();
    let cortar: Vec<u64> = enviados
        .iter()
        .filter_map(|mensaje| match mensaje {
            MensajeCliente::CortarAgentes { peticion_id } => Some(*peticion_id),
            _ => None,
        })
        .collect();
    assert_eq!(cortar.len(), 1, "{enviados:?}");
    // Aún no se anota: falta lo que diga el servidor.
    assert!(prueba.registro("agentes_cortados").is_empty());
    prueba.servidor(MensajeServidor::AgentesCortados {
        peticion_id: cortar[0],
        pendientes: 2,
        en_curso: 1,
        libres: 0,
    });
    assert!(
        prueba.barra().contains("Cortado: 2 pendientes, 1 en curso"),
        "{}",
        prueba.barra()
    );
    let entradas = prueba.registro("agentes_cortados");
    assert_eq!(entradas.len(), 1);
    assert!(
        entradas[0].detalle.contains("2 permisos retirados"),
        "{}",
        entradas[0].detalle
    );
    assert!(entradas[0].detalle.contains("2 pendientes"));
    assert!(entradas[0].detalle.contains("1 en curso"));
    // Una respuesta repetida o de otro no se anota dos veces.
    prueba.servidor(MensajeServidor::AgentesCortados {
        peticion_id: cortar[0],
        pendientes: 9,
        en_curso: 9,
        libres: 0,
    });
    prueba.servidor(MensajeServidor::AgentesCortados {
        peticion_id: 77,
        pendientes: 9,
        en_curso: 9,
        libres: 0,
    });
    assert_eq!(prueba.registro("agentes_cortados").len(), 1);
}

#[test]
fn x_mayuscula_funciona_desde_cualquier_bloque_y_sin_nada_que_cortar() {
    let mut prueba = Prueba::nueva();
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Tab);
    prueba.tecla(KeyCode::Tab);
    prueba.tecla(KeyCode::Tab);
    prueba.drenar();
    prueba.tecla(KeyCode::Char('X'));
    let cortar = prueba
        .drenar()
        .into_iter()
        .find_map(|mensaje| match mensaje {
            MensajeCliente::CortarAgentes { peticion_id } => Some(peticion_id),
            _ => None,
        })
        .expect("también se corta lo pendiente aunque no haya permisos");
    prueba.servidor(MensajeServidor::AgentesCortados {
        peticion_id: cortar,
        pendientes: 0,
        en_curso: 0,
        libres: 0,
    });
    assert!(
        prueba.barra().contains("Cortado: 0 pendientes, 0 en curso"),
        "{}",
        prueba.barra()
    );
}

#[test]
fn x_mayuscula_con_el_servidor_caido_retira_los_permisos_igual() {
    let mut prueba = Prueba::nueva();
    let (agente, vigente, _) = con_dos_permisos(&mut prueba);
    prueba.evento(Evento::ServidorCaido);
    prueba.tecla(KeyCode::Char('n')); // «seguir sin sesiones»
    prueba.abrir_vista();
    prueba.drenar();
    prueba.tecla(KeyCode::Char('X'));
    assert!(prueba
        .app
        .almacen
        .permisos_vigentes_agente(agente)
        .unwrap()
        .is_empty());
    let permiso = prueba
        .app
        .almacen
        .obtener_permiso_agente(vigente)
        .unwrap()
        .unwrap();
    assert_eq!(permiso.retirado_por.as_deref(), Some("corte"));
    assert!(
        prueba
            .drenar()
            .iter()
            .all(|m| !matches!(m, MensajeCliente::CortarAgentes { .. })),
        "sin servidor no se manda nada"
    );
    // Se anota ya, con lo que hubo: no hay respuesta que esperar.
    let entradas = prueba.registro("agentes_cortados");
    assert_eq!(entradas.len(), 1);
    assert!(
        entradas[0].detalle.contains("1 permisos retirados"),
        "{}",
        entradas[0].detalle
    );
    assert!(
        prueba.barra().contains("sin conexión con el servidor"),
        "{}",
        prueba.barra()
    );
}

#[test]
fn si_el_servidor_cae_con_un_corte_en_vuelo_los_permisos_retirados_se_anotan() {
    let mut prueba = Prueba::nueva();
    let (_, _, _) = con_dos_permisos(&mut prueba);
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('X'));
    assert!(prueba.registro("agentes_cortados").is_empty());
    prueba.evento(Evento::ServidorCaido);
    let entradas = prueba.registro("agentes_cortados");
    assert_eq!(entradas.len(), 1);
    assert!(entradas[0].detalle.contains("sin respuesta del servidor"));
}

#[test]
fn un_error_del_servidor_al_cortar_no_pierde_la_nota_de_los_permisos() {
    let mut prueba = Prueba::nueva();
    con_dos_permisos(&mut prueba);
    prueba.abrir_vista();
    prueba.drenar();
    prueba.tecla(KeyCode::Char('X'));
    let id = prueba
        .drenar()
        .into_iter()
        .find_map(|mensaje| match mensaje {
            MensajeCliente::CortarAgentes { peticion_id } => Some(peticion_id),
            _ => None,
        })
        .unwrap();
    prueba.servidor(MensajeServidor::Error {
        mensaje: "las peticiones de agente aún no están disponibles".to_string(),
        peticion_id: Some(id),
    });
    let entradas = prueba.registro("agentes_cortados");
    assert_eq!(entradas.len(), 1);
    assert!(entradas[0].detalle.contains("1 permisos retirados"));
    assert!(entradas[0].detalle.contains("no pudo cortar"));
    assert_eq!(
        entradas[0].resultado,
        magi::modelo::ResultadoRegistro::Error
    );
}

/// Hace fallar toda escritura en PERMISOS_AGENTE, como un disco lleno o una base
/// ocupada: `X` no puede retirar nada.
fn romper_la_base_de_permisos(prueba: &Prueba) {
    prueba
        .app
        .almacen
        .conexion()
        .execute_batch(
            "CREATE TRIGGER prueba_disco_lleno BEFORE UPDATE ON PERMISOS_AGENTE \
             BEGIN SELECT RAISE(ABORT, 'disco lleno'); END;",
        )
        .expect("trigger de prueba");
}

fn mensaje_de_la_barra(prueba: &Prueba) -> (String, bool) {
    prueba
        .app
        .mensaje
        .as_ref()
        .map(|mensaje| (mensaje.texto.clone(), mensaje.error))
        .unwrap_or_default()
}

#[test]
fn x_con_la_base_rota_no_dice_que_retiro_los_permisos_y_lo_anota_como_error() {
    let mut prueba = Prueba::nueva();
    let (agente, vigente, _) = con_dos_permisos(&mut prueba);
    romper_la_base_de_permisos(&prueba);
    prueba.abrir_vista();
    prueba.drenar();
    prueba.tecla(KeyCode::Char('X'));
    // Los permisos siguen vigentes: el agente conserva el acceso.
    assert_eq!(
        prueba
            .app
            .almacen
            .permisos_vigentes_agente(agente)
            .unwrap()
            .len(),
        1
    );
    // El error no se pisa con «cortando…»: se queda, en rojo.
    let (texto, error) = mensaje_de_la_barra(&prueba);
    assert!(texto.contains("NO se retiraron los permisos"), "{texto}");
    assert!(texto.contains("disco lleno"), "{texto}");
    assert!(error, "en rojo: {texto}");
    // Aun así corta lo pendiente: el freno de emergencia intenta todo.
    let cortar = prueba
        .drenar()
        .into_iter()
        .find_map(|mensaje| match mensaje {
            MensajeCliente::CortarAgentes { peticion_id } => Some(peticion_id),
            _ => None,
        })
        .expect("también se manda cortar al servidor");
    assert!(prueba.registro("agentes_cortados").is_empty());
    prueba.servidor(MensajeServidor::AgentesCortados {
        peticion_id: cortar,
        pendientes: 1,
        en_curso: 0,
        libres: 0,
    });
    // Ni la respuesta del servidor lo da por bueno.
    let (texto, error) = mensaje_de_la_barra(&prueba);
    assert!(texto.contains("NO se retiraron los permisos"), "{texto}");
    assert!(texto.contains("1 pendiente"), "{texto}");
    assert!(error, "{texto}");
    assert!(!texto.contains("0 permisos retirados"), "{texto}");
    let entradas = prueba.registro("agentes_cortados");
    assert_eq!(entradas.len(), 1);
    assert_eq!(
        entradas[0].resultado,
        magi::modelo::ResultadoRegistro::Error,
        "{}",
        entradas[0].detalle
    );
    assert!(
        entradas[0]
            .detalle
            .contains("no se pudieron retirar los permisos"),
        "{}",
        entradas[0].detalle
    );
    assert!(entradas[0].detalle.contains("disco lleno"));
    assert!(!entradas[0].detalle.contains("0 permisos retirados"));
    let permiso = prueba
        .app
        .almacen
        .obtener_permiso_agente(vigente)
        .unwrap()
        .unwrap();
    assert!(!permiso.esta_retirado());
}

#[test]
fn x_con_la_base_rota_y_sin_servidor_lo_dice_y_lo_anota_como_error() {
    let mut prueba = Prueba::nueva();
    con_dos_permisos(&mut prueba);
    romper_la_base_de_permisos(&prueba);
    prueba.evento(Evento::ServidorCaido);
    prueba.tecla(KeyCode::Char('n')); // «seguir sin sesiones»
    prueba.abrir_vista();
    prueba.drenar();
    prueba.tecla(KeyCode::Char('X'));
    let (texto, error) = mensaje_de_la_barra(&prueba);
    assert!(texto.contains("NO se retiraron los permisos"), "{texto}");
    assert!(error, "{texto}");
    assert!(!texto.starts_with("Cortado"), "{texto}");
    let entradas = prueba.registro("agentes_cortados");
    assert_eq!(entradas.len(), 1);
    assert_eq!(
        entradas[0].resultado,
        magi::modelo::ResultadoRegistro::Error
    );
    assert!(entradas[0].detalle.contains("disco lleno"));
}

#[test]
fn x_con_la_base_rota_y_un_error_del_servidor_o_una_caida_lo_anota_como_error() {
    // Un error del servidor al cortar.
    let mut prueba = Prueba::nueva();
    con_dos_permisos(&mut prueba);
    romper_la_base_de_permisos(&prueba);
    prueba.abrir_vista();
    prueba.drenar();
    prueba.tecla(KeyCode::Char('X'));
    let id = prueba
        .drenar()
        .into_iter()
        .find_map(|mensaje| match mensaje {
            MensajeCliente::CortarAgentes { peticion_id } => Some(peticion_id),
            _ => None,
        })
        .unwrap();
    prueba.servidor(MensajeServidor::Error {
        mensaje: "no se pudo cortar".to_string(),
        peticion_id: Some(id),
    });
    let (texto, error) = mensaje_de_la_barra(&prueba);
    assert!(texto.contains("NO se retiraron los permisos"), "{texto}");
    assert!(error);
    let entradas = prueba.registro("agentes_cortados");
    assert_eq!(entradas.len(), 1);
    assert_eq!(
        entradas[0].resultado,
        magi::modelo::ResultadoRegistro::Error
    );
    assert!(entradas[0].detalle.contains("disco lleno"));
    assert!(!entradas[0].detalle.contains(" 0 permisos retirados"));

    // El servidor cae con el corte en vuelo.
    let mut prueba = Prueba::nueva();
    con_dos_permisos(&mut prueba);
    romper_la_base_de_permisos(&prueba);
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('X'));
    prueba.evento(Evento::ServidorCaido);
    let entradas = prueba.registro("agentes_cortados");
    assert_eq!(entradas.len(), 1);
    assert_eq!(
        entradas[0].resultado,
        magi::modelo::ResultadoRegistro::Error
    );
    assert!(entradas[0].detalle.contains("disco lleno"));
}

// ----------------- la clave que se enseña una sola vez no se pierde con la caída

#[test]
fn la_clave_recien_hecha_sobrevive_a_la_caida_del_servidor() {
    let mut prueba = Prueba::nueva();
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('n'));
    prueba.escribir("claude");
    prueba.tecla(KeyCode::Enter);
    let clave = clave_en(&prueba.texto()).expect("la clave a la vista");
    // El servidor cae con la clave en pantalla: arriba, SERVIDOR CAÍDO; la
    // clave (que no se puede volver a ver) queda debajo.
    prueba.evento(Evento::ServidorCaido);
    let texto = prueba.texto();
    assert!(texto.contains("SERVIDOR CAÍDO"), "{texto}");
    assert!(
        matches!(prueba.app.dialogo, Some(Dialogo::ServidorCaido { .. })),
        "arriba, SERVIDOR CAÍDO"
    );
    // `Esc` lo deja de vuelta: la clave sigue ahí, entera.
    prueba.tecla(KeyCode::Esc);
    let texto = prueba.texto();
    assert_eq!(
        clave_en(&texto).as_deref(),
        Some(clave.as_str()),
        "la clave se perdió con la caída:\n{texto}"
    );
    assert!(matches!(prueba.app.dialogo, Some(Dialogo::Agentes(_))));
    // Y al cerrarla ya no vuelve.
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.app.dialogo.is_none());
    assert!(clave_en(&prueba.texto()).is_none());
}

#[test]
fn la_clave_rehecha_sobrevive_a_la_caida_del_servidor() {
    let mut prueba = Prueba::nueva();
    prueba.sembrar_agente("claude", "");
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Tab);
    prueba.tecla(KeyCode::Char('R'));
    prueba.tecla(KeyCode::Enter);
    let clave = clave_en(&prueba.texto()).expect("la clave rehecha a la vista");
    prueba.evento(Evento::ServidorCaido);
    assert!(prueba.texto().contains("SERVIDOR CAÍDO"));
    // `n` (seguir sin sesiones) también deja la clave de vuelta.
    prueba.tecla(KeyCode::Char('n'));
    let texto = prueba.texto();
    assert_eq!(
        clave_en(&texto).as_deref(),
        Some(clave.as_str()),
        "la clave se perdió al seguir sin sesiones:\n{texto}"
    );
}

// ------------------------------------------- rehacer la clave y retirar ficha

#[test]
fn r_mayuscula_pide_confirmacion_y_rehace_la_clave_que_se_enseña_una_vez() {
    let mut prueba = Prueba::nueva();
    let (agente, clave_vieja) = prueba.sembrar_agente("claude", "");
    let hash_viejo = claves::hash_de(&clave_vieja);
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Tab);
    prueba.tecla(KeyCode::Char('R'));
    let texto = prueba.texto();
    assert!(
        texto.contains("REHACER LA CLAVE") && texto.contains("«claude»"),
        "{texto}"
    );
    assert!(
        prueba
            .app
            .almacen
            .obtener_agente(agente)
            .unwrap()
            .unwrap()
            .clave_hash
            == hash_viejo,
        "no cambia nada hasta confirmar"
    );
    // Cancelar no cambia nada.
    prueba.tecla(KeyCode::Char('n'));
    assert_eq!(
        prueba
            .app
            .almacen
            .obtener_agente(agente)
            .unwrap()
            .unwrap()
            .clave_hash,
        hash_viejo
    );
    assert!(prueba.registro("agente_clave_cambiada").is_empty());
    // Confirmar la rehace.
    prueba.tecla(KeyCode::Char('R'));
    prueba.tecla(KeyCode::Char('s'));
    let texto = prueba.texto();
    let clave_nueva =
        clave_en(&texto).unwrap_or_else(|| panic!("clave nueva a la vista:\n{texto}"));
    assert_ne!(clave_nueva, clave_vieja);
    assert!(texto.contains("la anterior ya no vale"), "{texto}");
    let ficha = prueba.app.almacen.obtener_agente(agente).unwrap().unwrap();
    assert_ne!(
        ficha.clave_hash, hash_viejo,
        "la anterior deja de valer al momento"
    );
    assert_eq!(ficha.clave_hash, claves::hash_de(&clave_nueva));
    assert_eq!(ficha.clave_prefijo, clave_nueva[..12]);
    assert!(prueba.en_disco(&clave_nueva).is_empty());
    let entradas = prueba.registro("agente_clave_cambiada");
    assert_eq!(entradas.len(), 1);
    assert!(entradas[0].detalle.contains("claude"));
    assert!(!entradas[0].detalle.contains(&clave_nueva[12..]));
    prueba.tecla(KeyCode::Esc);
    assert!(clave_en(&prueba.texto()).is_none());
}

#[test]
fn d_mayuscula_pide_confirmacion_y_retira_la_ficha_con_sus_permisos() {
    let mut prueba = Prueba::nueva();
    let (agente, vigente, _) = con_dos_permisos(&mut prueba);
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Tab);
    prueba.tecla(KeyCode::Char('D'));
    let texto = prueba.texto();
    assert!(
        texto.contains("RETIRAR LA FICHA") && texto.contains("«claude»"),
        "{texto}"
    );
    assert!(!prueba
        .app
        .almacen
        .obtener_agente(agente)
        .unwrap()
        .unwrap()
        .esta_retirada());
    prueba.tecla(KeyCode::Esc);
    assert!(!prueba
        .app
        .almacen
        .obtener_agente(agente)
        .unwrap()
        .unwrap()
        .esta_retirada());
    assert!(prueba.registro("agente_retirado").is_empty());
    prueba.tecla(KeyCode::Char('D'));
    prueba.tecla(KeyCode::Char('s'));
    assert!(prueba
        .app
        .almacen
        .obtener_agente(agente)
        .unwrap()
        .unwrap()
        .esta_retirada());
    assert!(prueba
        .app
        .almacen
        .obtener_permiso_agente(vigente)
        .unwrap()
        .unwrap()
        .esta_retirado());
    let entradas = prueba.registro("agente_retirado");
    assert_eq!(entradas.len(), 1);
    assert!(entradas[0].detalle.contains("claude"));
    let texto = prueba.texto();
    assert!(texto.contains("AGENTES · 0 · 1 retirada"), "{texto}");
    // R y D sin ningún agente activo no hacen nada.
    prueba.tecla(KeyCode::Char('R'));
    assert!(prueba.app.dialogo.is_none());
}

#[test]
fn la_confirmacion_lleva_fijado_el_agente_aunque_cambie_la_eleccion() {
    let mut prueba = Prueba::nueva();
    let (primero, _) = prueba.sembrar_agente("claude", "");
    let (segundo, _) = prueba.sembrar_agente("opencode", "");
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Tab);
    prueba.tecla(KeyCode::Char('D'));
    // Mientras se pregunta por «claude», la lista llega con otra elección: la
    // acción sigue siendo la de «claude».
    prueba.app.agentes.cursor_fichas.id = Some(segundo);
    prueba.tecla(KeyCode::Char('s'));
    assert!(prueba
        .app
        .almacen
        .obtener_agente(primero)
        .unwrap()
        .unwrap()
        .esta_retirada());
    assert!(!prueba
        .app
        .almacen
        .obtener_agente(segundo)
        .unwrap()
        .unwrap()
        .esta_retirada());
}

#[test]
fn con_el_tiempo_la_vista_relee_el_almacen_por_si_otro_proceso_corta() {
    let mut prueba = Prueba::nueva();
    let (agente, _) = prueba.sembrar_agente("claude", "");
    magi::almacen::agentes::dar_permiso(
        prueba.app.almacen.conexion(),
        agente,
        NivelAgente::Mirar,
        false,
        &[DestinoPermiso::Host(prueba.sembrado.web01)],
        8,
        &fecha(0),
    )
    .unwrap();
    prueba.abrir_vista();
    assert!(prueba.texto().contains("1 permiso"), "{}", prueba.texto());
    // `magi agentes cortar`, desde otro proceso, retira los permisos.
    let otro = magi::almacen::abrir(&prueba.entorno.rutas.base_datos()).unwrap();
    assert_eq!(otro.cortar_permisos_agentes().unwrap(), 1);
    assert!(
        prueba.texto().contains("1 permiso"),
        "aún no se ha enterado"
    );
    prueba.evento(Evento::Tick);
    let texto = prueba.texto();
    assert!(texto.contains("sin permisos"), "{texto}");
    assert!(!texto.contains("1 permiso"), "{texto}");
}

// ------------------------------------------------- lo que vio el agente

fn con_actividad(prueba: &mut Prueba) -> u64 {
    let ahora = ahora_epoca();
    prueba.servidor(MensajeServidor::ActividadAgentes {
        lista: vec![
            actividad(
                10,
                ahora - 30,
                "claude",
                "web-01",
                "ejecutar",
                "df -h",
                EstadoPeticion::Hecha,
                "0",
            ),
            actividad(
                11,
                ahora - 20,
                "claude",
                "web-01",
                "ejecutar",
                "reboot",
                EstadoPeticion::Pendiente,
                "",
            ),
        ],
    });
    RANGO_AGENTES + 10
}

#[test]
fn intro_en_la_actividad_pide_la_salida_y_la_enseña_tapada_y_desplazable() {
    let mut prueba = Prueba::nueva();
    let id = con_actividad(&mut prueba);
    prueba.abrir_vista();
    for _ in 0..3 {
        prueba.tecla(KeyCode::Tab);
    }
    prueba.tecla(KeyCode::Up);
    prueba.drenar();
    prueba.tecla(KeyCode::Enter);
    let pedida = prueba.drenar();
    let (peticion_id, peticion) = match pedida.as_slice() {
        [MensajeCliente::PedirSalidaAgente {
            peticion_id,
            peticion,
        }] => (*peticion_id, *peticion),
        otro => panic!("esperaba un PedirSalidaAgente: {otro:?}"),
    };
    assert_eq!(peticion, id);
    let mut texto: String = (1..=60).map(|n| format!("línea {n}\n")).collect();
    texto.push_str("⟦tapado: token de GitHub⟧\n");
    prueba.servidor(MensajeServidor::SalidaAgente {
        peticion_id,
        peticion,
        texto: Some(texto),
        truncado: true,
        tapados: 1,
    });
    let pantalla = prueba.texto();
    assert!(pantalla.contains("LO QUE VIO EL AGENTE"), "{pantalla}");
    assert!(
        pantalla.contains("claude · web-01 · ejecutar"),
        "{pantalla}"
    );
    assert!(pantalla.contains("línea 1"), "{pantalla}");
    assert!(
        !pantalla.contains("línea 60"),
        "es largo y se desplaza: {pantalla}"
    );
    // Se desplaza hasta el final y se ve el tapado y las notas.
    for _ in 0..4 {
        prueba.tecla(KeyCode::PageDown);
    }
    let pantalla = prueba.texto();
    assert!(pantalla.contains("⟦tapado: token de GitHub⟧"), "{pantalla}");
    assert!(pantalla.contains("1 secreto tapado"), "{pantalla}");
    assert!(pantalla.contains("recortada"), "{pantalla}");
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.app.dialogo.is_none());
}

#[test]
fn si_la_salida_ya_no_esta_en_memoria_lo_dice() {
    let mut prueba = Prueba::nueva();
    con_actividad(&mut prueba);
    prueba.abrir_vista();
    for _ in 0..3 {
        prueba.tecla(KeyCode::Tab);
    }
    prueba.tecla(KeyCode::Up);
    prueba.drenar();
    prueba.tecla(KeyCode::Enter);
    let (peticion_id, peticion) = match prueba.drenar().as_slice() {
        [MensajeCliente::PedirSalidaAgente {
            peticion_id,
            peticion,
        }] => (*peticion_id, *peticion),
        otro => panic!("{otro:?}"),
    };
    prueba.servidor(MensajeServidor::SalidaAgente {
        peticion_id,
        peticion,
        texto: None,
        truncado: false,
        tapados: 0,
    });
    assert!(
        prueba.texto().contains("ya no está en memoria"),
        "{}",
        prueba.texto()
    );
}

#[test]
fn una_fila_pendiente_no_tiene_salida_que_pedir() {
    let mut prueba = Prueba::nueva();
    con_actividad(&mut prueba);
    prueba.abrir_vista();
    for _ in 0..3 {
        prueba.tecla(KeyCode::Tab);
    }
    // La última fila (la pendiente) es la elegida: la actividad sigue lo último.
    prueba.drenar();
    prueba.tecla(KeyCode::Enter);
    assert!(prueba.drenar().is_empty());
    assert!(
        prueba.barra().contains("todavía no hay salida"),
        "{}",
        prueba.barra()
    );
}

#[test]
fn las_respuestas_de_salida_que_no_se_esperaban_se_descartan() {
    let mut prueba = Prueba::nueva();
    con_actividad(&mut prueba);
    prueba.abrir_vista();
    // Sin haber pedido nada.
    prueba.servidor(MensajeServidor::SalidaAgente {
        peticion_id: RANGO_AGENTES + (1 << 44),
        peticion: RANGO_AGENTES + 10,
        texto: Some("no pedida".to_string()),
        truncado: false,
        tapados: 0,
    });
    assert!(prueba.app.dialogo.is_none());
    // Pedida, pero la respuesta es de otra petición.
    for _ in 0..3 {
        prueba.tecla(KeyCode::Tab);
    }
    prueba.tecla(KeyCode::Up);
    prueba.drenar();
    prueba.tecla(KeyCode::Enter);
    let peticion_id = match prueba.drenar().as_slice() {
        [MensajeCliente::PedirSalidaAgente { peticion_id, .. }] => *peticion_id,
        otro => panic!("{otro:?}"),
    };
    prueba.servidor(MensajeServidor::SalidaAgente {
        peticion_id,
        peticion: RANGO_AGENTES + 99,
        texto: Some("de otra".to_string()),
        truncado: false,
        tapados: 0,
    });
    assert!(prueba.app.dialogo.is_none());
    // Y la respuesta ya consumida no abre nada otra vez.
    prueba.servidor(MensajeServidor::SalidaAgente {
        peticion_id,
        peticion: RANGO_AGENTES + 10,
        texto: Some("repetida".to_string()),
        truncado: false,
        tapados: 0,
    });
    assert!(prueba.app.dialogo.is_none());
}

#[test]
fn un_error_del_servidor_al_pedir_la_salida_se_dice_en_la_barra() {
    let mut prueba = Prueba::nueva();
    con_actividad(&mut prueba);
    prueba.abrir_vista();
    for _ in 0..3 {
        prueba.tecla(KeyCode::Tab);
    }
    prueba.tecla(KeyCode::Up);
    prueba.drenar();
    prueba.tecla(KeyCode::Enter);
    let peticion_id = match prueba.drenar().as_slice() {
        [MensajeCliente::PedirSalidaAgente { peticion_id, .. }] => *peticion_id,
        otro => panic!("{otro:?}"),
    };
    prueba.servidor(MensajeServidor::Error {
        mensaje: "no hay nada".to_string(),
        peticion_id: Some(peticion_id),
    });
    assert!(
        prueba
            .barra()
            .contains("no se pudo pedir lo que vio el agente"),
        "{}",
        prueba.barra()
    );
}

// ------------------------------------------------------- entrada hostil

#[test]
fn nada_de_lo_que_llega_del_servidor_manda_secuencias_a_la_terminal() {
    let mut prueba = Prueba::nueva();
    let mala = peticion(
        1,
        "cla\u{1b}[2Jude",
        "web\u{7}-01",
        "ejec\nutar",
        "rm -rf /\u{1b}]52;c;AAAA\u{7} \u{202e}atad",
    );
    prueba.servidor(MensajeServidor::PeticionesAgente { lista: vec![mala] });
    prueba.servidor(MensajeServidor::ActividadAgentes {
        lista: vec![actividad(
            1,
            ahora_epoca(),
            "cla\u{1b}[2Jude",
            "web-01",
            "ejecutar",
            "\u{1b}[31mrojo\u{1b}[0m",
            EstadoPeticion::Hecha,
            "0\u{9b}2J",
        )],
    });
    prueba.abrir_vista();
    for tecla in [KeyCode::Tab, KeyCode::Tab, KeyCode::Tab, KeyCode::Up] {
        prueba.tecla(tecla);
    }
    let buffer = prueba.terminal.backend().buffer().clone();
    for celda in buffer.content() {
        for caracter in celda.symbol().chars() {
            assert!(
                !caracter.is_control() && !matches!(caracter, '\u{202a}'..='\u{202e}'),
                "caracter peligroso en la pantalla: {caracter:?}"
            );
        }
    }
    prueba.drenar();
    prueba.tecla(KeyCode::Enter);
    let peticion_id = match prueba.drenar().as_slice() {
        [MensajeCliente::PedirSalidaAgente { peticion_id, .. }] => *peticion_id,
        otro => panic!("{otro:?}"),
    };
    prueba.servidor(MensajeServidor::SalidaAgente {
        peticion_id,
        peticion: RANGO_AGENTES + 1,
        texto: Some("hola\u{1b}[2J\u{1b}]52;c;AAAA\u{7}\nfin\ttab".to_string()),
        truncado: false,
        tapados: 0,
    });
    let buffer = prueba.terminal.backend().buffer().clone();
    for celda in buffer.content() {
        for caracter in celda.symbol().chars() {
            assert!(
                !caracter.is_control(),
                "control en la pantalla: {caracter:?}"
            );
        }
    }
    assert!(prueba.texto().contains("hola"));
}

#[test]
fn una_lista_enorme_se_acota_y_la_vista_sigue_funcionando() {
    let mut prueba = Prueba::nueva();
    let lista: Vec<InfoPeticionAgente> = (0..5000)
        .map(|n| peticion(n, "claude", "web-01", "ejecutar", &format!("orden {n}")))
        .collect();
    prueba.servidor(MensajeServidor::PeticionesAgente { lista });
    assert!(prueba.app.agentes.peticiones.len() <= 256);
    let actividad_enorme: Vec<InfoActividadAgente> = (0..5000)
        .map(|n| {
            actividad(
                n,
                ahora_epoca() - 5000 + n as i64,
                "claude",
                "web-01",
                "ejecutar",
                "df -h",
                EstadoPeticion::Hecha,
                "0",
            )
        })
        .collect();
    prueba.servidor(MensajeServidor::ActividadAgentes {
        lista: actividad_enorme,
    });
    assert!(prueba.app.agentes.actividad.len() <= 1000);
    prueba.abrir_vista();
    for _ in 0..3 {
        prueba.tecla(KeyCode::Tab);
    }
    prueba.tecla(KeyCode::PageUp);
    prueba.tecla(KeyCode::Home);
    prueba.tecla(KeyCode::End);
    prueba.tecla(KeyCode::PageDown);
}

#[test]
fn textos_enormes_del_servidor_se_acotan() {
    let mut prueba = Prueba::nueva();
    prueba.servidor(MensajeServidor::PeticionesAgente {
        lista: vec![peticion(
            1,
            "claude",
            "web-01",
            "ejecutar",
            &"x".repeat(1_000_000),
        )],
    });
    assert!(prueba.app.agentes.peticiones[0].resumen.chars().count() <= 1024);
    prueba.abrir_vista();
    assert!(prueba.texto().contains("PETICIONES · 1"));
}

// -------------------------------------------------- tamaños y modo estrecho

#[test]
fn por_debajo_de_80_columnas_se_ve_un_bloque_cada_vez_y_tab_cambia() {
    let mut prueba = Prueba::con_tamano(60, 20);
    prueba.sembrar_agente("claude", "");
    prueba.servidor(MensajeServidor::PeticionesAgente {
        lista: vec![peticion(1, "claude", "web-01", "ejecutar", "df -h")],
    });
    prueba.abrir_vista();
    let texto = prueba.texto();
    assert!(
        texto.contains("PETICIONES · 1") && texto.contains("df -h"),
        "{texto}"
    );
    assert!(
        !texto.contains("ACTIVIDAD") && !texto.contains("AGENTES · "),
        "{texto}"
    );
    assert!(
        texto.contains("⇥ 1/4"),
        "dice en cuál de los cuatro está:\n{texto}"
    );
    prueba.tecla(KeyCode::Tab);
    let texto = prueba.texto();
    assert!(
        texto.contains("AGENTES · 1") && !texto.contains("PETICIONES"),
        "{texto}"
    );
    assert!(
        prueba.barra().contains("⚠ 1"),
        "la barra sigue: {}",
        prueba.barra()
    );
    prueba.tecla(KeyCode::Tab);
    assert!(prueba.texto().contains("PERMISOS DE claude"));
    prueba.tecla(KeyCode::Tab);
    assert!(prueba.texto().contains("ACTIVIDAD"));
}

#[test]
fn a_80_columnas_o_mas_se_ven_los_tres_bloques_a_la_vez() {
    for (cols, filas) in [(80, 24), (200, 60), (80, 12)] {
        let mut prueba = Prueba::con_tamano(cols, filas);
        prueba.sembrar_agente("claude", "");
        prueba.abrir_vista();
        let texto = prueba.texto();
        for esperado in [
            "PETICIONES",
            "AGENTES · 1",
            "PERMISOS DE claude",
            "ACTIVIDAD",
        ] {
            assert!(
                texto.contains(esperado),
                "{cols}×{filas} sin «{esperado}»:\n{texto}"
            );
        }
    }
}

#[test]
fn la_vista_y_sus_dialogos_aguantan_cualquier_tamano_sin_panico() {
    let mut prueba = Prueba::con_tamano(80, 24);
    prueba.sembrar_agente("claude", "una nota");
    prueba.servidor(MensajeServidor::PeticionesAgente {
        lista: vec![peticion(1, "claude", "web-01", "ejecutar", "df -h")],
    });
    prueba.abrir_vista();
    for (cols, filas) in [
        (40, 12),
        (30, 10),
        (20, 5),
        (200, 60),
        (60, 14),
        (10, 3),
        (80, 24),
    ] {
        prueba.redimensionar(cols, filas);
    }
    prueba.tecla(KeyCode::Char('p'));
    for (cols, filas) in [(40, 12), (30, 10), (20, 5), (200, 60), (80, 24)] {
        prueba.redimensionar(cols, filas);
    }
    prueba.tecla(KeyCode::Esc);
    prueba.tecla(KeyCode::Char('n'));
    for (cols, filas) in [(40, 12), (30, 10), (20, 5), (80, 24)] {
        prueba.redimensionar(cols, filas);
    }
    prueba.escribir("otro");
    prueba.tecla(KeyCode::Enter);
    for (cols, filas) in [(40, 12), (30, 10), (20, 5), (80, 24)] {
        prueba.redimensionar(cols, filas);
    }
    assert!(clave_en(&prueba.texto()).is_some());
}

#[test]
fn en_ascii_la_vista_no_pinta_ningun_glifo_fuera_de_ascii() {
    let entorno = entorno();
    {
        magi::almacen::abrir(&entorno.rutas.base_datos()).expect("almacén");
    }
    let almacen = magi::almacen::abrir(&entorno.rutas.base_datos()).expect("almacén");
    let mut tema = Tema::respaldo();
    tema.ascii = true;
    tema.glifos = magi::tema::Glifos::ascii();
    let (mut app, _enviados) =
        App::de_prueba(entorno.rutas.clone(), entorno.config.clone(), tema, almacen).unwrap();
    app.agentes.generador = generar_de_prueba;
    let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
    app.iniciar_pintado(&mut terminal).unwrap();
    let mut prueba = Prueba {
        app,
        terminal,
        enviados: tokio::sync::mpsc::unbounded_channel().1,
        sembrado: Sembrado {
            web01: 0,
            web02: 0,
            db01: 0,
            escritorio: 0,
            produccion: 0,
        },
        entorno,
    };
    prueba.sembrar_agente("claude", "nota");
    prueba.servidor(MensajeServidor::PeticionesAgente {
        lista: vec![peticion(1, "claude", "web-01", "ejecutar", "df -h")],
    });
    prueba.servidor(MensajeServidor::ActividadAgentes {
        lista: vec![
            actividad(
                1,
                ahora_epoca(),
                "claude",
                "web-01",
                "ejecutar",
                "df -h",
                EstadoPeticion::Hecha,
                "0",
            ),
            actividad(
                2,
                ahora_epoca(),
                "claude",
                "web-01",
                "ejecutar",
                "x",
                EstadoPeticion::Denegada,
                "sensible",
            ),
            actividad(
                3,
                ahora_epoca(),
                "claude",
                "web-01",
                "ejecutar",
                "y",
                EstadoPeticion::EnCurso,
                "",
            ),
        ],
    });
    prueba.abrir_vista();
    let texto = prueba.texto();
    // Solo letras (con o sin tilde) y ASCII: ningún glifo Unicode.
    let solo_ascii = |texto: &str| texto.chars().all(|c| c.is_ascii() || c.is_alphabetic());
    assert!(solo_ascii(&texto), "glifos fuera de ASCII:\n{texto}");
    assert!(texto.contains("! 1 petición de agentes"), "{texto}");
    prueba.tecla(KeyCode::Char('n'));
    prueba.escribir("otro");
    prueba.tecla(KeyCode::Enter);
    assert!(solo_ascii(&prueba.texto()), "{}", prueba.texto());
}

// --------------------------------------------------- el resto de las teclas

#[test]
fn ninguna_tecla_de_la_vista_manda_nada_que_cambie_un_host() {
    let mut prueba = Prueba::nueva();
    con_dos_permisos(&mut prueba);
    prueba.servidor(MensajeServidor::PeticionesAgente {
        lista: vec![peticion(1, "claude", "web-01", "ejecutar", "reboot")],
    });
    con_actividad(&mut prueba);
    prueba.abrir_vista();
    prueba.drenar();
    // Todo el teclado imprimible y las teclas de movimiento en todos los
    // bloques, salvo las que abren un diálogo (se cierran con Esc).
    let mut teclas: Vec<KeyCode> = ('a'..='z').chain('A'..='Z').map(KeyCode::Char).collect();
    teclas.extend([
        KeyCode::Up,
        KeyCode::Down,
        KeyCode::PageUp,
        KeyCode::PageDown,
        KeyCode::Home,
        KeyCode::End,
        KeyCode::Enter,
    ]);
    for bloque in 0..4 {
        for tecla in &teclas {
            // `q` y `Esc` salen de la vista; `S` no existe aquí pero en otras
            // vistas apaga el servidor: aquí no debe hacer nada.
            if matches!(tecla, KeyCode::Char('q' | 'X' | 'D' | 'R')) {
                continue;
            }
            prueba.app.agentes.filtrando = false;
            prueba.tecla(*tecla);
            // Cierra lo que se haya abierto.
            for _ in 0..3 {
                if prueba.app.dialogo.is_some() {
                    prueba.tecla(KeyCode::Esc);
                }
            }
            if prueba.app.vista != Vista::Agentes {
                prueba.abrir_vista();
            }
            if prueba.app.agentes.filtrando {
                prueba.tecla(KeyCode::Esc);
            }
        }
        let _ = bloque;
        prueba.tecla(KeyCode::Tab);
    }
    for mensaje in prueba.drenar() {
        assert!(
            matches!(
                mensaje,
                MensajeCliente::PedirDetallePeticion { .. }
                    | MensajeCliente::PedirSalidaAgente { .. }
                    | MensajeCliente::Desadjuntar { .. }
            ),
            "una tecla de la vista mandó {mensaje:?}"
        );
    }
}

#[test]
fn ctrl_k_no_aprueba_nada_en_la_vista() {
    let mut prueba = Prueba::nueva();
    prueba.servidor(MensajeServidor::PeticionesAgente {
        lista: vec![peticion(1, "claude", "web-01", "ejecutar", "reboot")],
    });
    prueba.abrir_vista();
    prueba.drenar();
    prueba.tecla_con(KeyCode::Char('k'), KeyModifiers::CONTROL);
    assert!(prueba.drenar().is_empty());
    assert!(prueba.app.dialogo.is_none());
}

#[test]
fn la_ayuda_de_la_vista_lista_sus_teclas() {
    let mut prueba = Prueba::con_tamano(100, 40);
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('?'));
    let texto = prueba.texto();
    for esperado in ["AYUDA · AGENTES", "dar un permiso", "cortarlo todo", "F11"] {
        assert!(texto.contains(esperado), "falta «{esperado}»:\n{texto}");
    }
}

#[test]
fn los_dialogos_de_la_vista_no_pisan_una_pregunta_del_servidor() {
    let mut prueba = Prueba::nueva();
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('n'));
    prueba.escribir("claude");
    // Llega una pregunta del servidor con el diálogo abierto: se apila encima.
    prueba.servidor(MensajeServidor::HuellaDesconocida {
        sesion_id: 1,
        host: "web-01".to_string(),
        tipo_clave: "ssh-ed25519".to_string(),
        huella: "SHA256:ejemplo".to_string(),
    });
    assert!(matches!(
        prueba.app.dialogo,
        Some(Dialogo::HuellaServidor { .. })
    ));
    prueba.tecla(KeyCode::Char('n'));
    // El formulario sigue donde estaba, con lo escrito.
    assert!(
        prueba.texto().contains("NUEVO AGENTE"),
        "{}",
        prueba.texto()
    );
    assert!(prueba.texto().contains("claude"));
}

/// Regresión (revisión de cierre, cliente[0]): la guarda de teclas que arma un
/// cierre que la persona no pidió traga también lo que se pegue en ese rato (el
/// resto de lo que seguía escribiendo), con la misma guarda y el mismo reloj.
#[test]
fn la_guarda_de_teclas_tambien_traga_el_pegado_hasta_que_vence() {
    let mut prueba = Prueba::nueva();
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('/'));
    assert!(prueba.app.agentes.filtrando);
    prueba.app.agentes.guarda.armar(Instant::now());
    prueba.evento(Evento::Pegado("web-01".to_string()));
    assert_eq!(
        prueba.app.agentes.filtro_del_bloque(),
        "",
        "el pegado durante la guarda no entra"
    );
    // Vencida la guarda (el reloj es un dato, sin dormir), el pegado entra.
    prueba.app.agentes.guarda.hasta = Some(Instant::now() - std::time::Duration::from_secs(1));
    prueba.evento(Evento::Pegado("web-01".to_string()));
    assert_eq!(prueba.app.agentes.filtro_del_bloque(), "web-01");
    assert!(prueba.app.agentes.guarda.hasta.is_none(), "desarmada");
}
