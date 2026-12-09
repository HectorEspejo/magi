//! Pruebas de la ficha de host de la Fase 18: la casilla «Nunca para agentes» y
//! el bloque AGENTES, sin hilos, red ni servidor (`App::de_prueba` y el bucle
//! real sobre un `TestBackend`).
//!
//! Cubren que la casilla pone y quita `sin-agentes` en las etiquetas (y que lo
//! escrito a mano la mueve), que se guarda con el guardado de siempre de la
//! ficha (sube la versión y no añade nada más que la etiqueta), que con ella el
//! servidor deja de ver el host, el bloque de permisos por host, grupo y
//! etiqueta contra el formulario sin guardar, caducados, retirados, hosts que no
//! son `ssh`, almacén ilegible, ficha nueva, el foco a la vista a todos los
//! tamaños, que nada secreto llega a la pantalla y, aparte, que el diálogo de
//! nuevo agente sigue copiando la configuración con la clave.
//!
//! Las pruebas de pintado corren con `TZ=UTC`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use zeroize::Zeroizing;

use magi::agentes::claves::{self, ClaveGenerada};
use magi::agentes::config_claude;
use magi::agentes::permisos;
use magi::agentes::protocolo::CodigoError;
use magi::almacen::agentes::{DestinoPermiso, NivelAgente};
use magi::app::{App, CampoFicha, Evento, Ficha, ORDEN_CAMPOS};
use magi::config::{Config, Rutas};
use magi::escritorio::TipoHost;
use magi::modelo::{fecha_ahora, DatosHost, Origen};
use magi::protocolo::MensajeCliente;
use magi::tema::Tema;
use magi::ui::Vista;

struct Entorno {
    _temporal: tempfile::TempDir,
    rutas: Rutas,
    config: Config,
}

fn entorno() -> Entorno {
    let temporal = tempfile::Builder::new()
        .prefix("magifa")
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
        // Sin exportar a `~/.ssh/config`: la prueba no tiene `.ssh`.
        config: Config {
            exportar_al_guardar: false,
            ..Config::default()
        },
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
    dev01: i64,
    escritorio: i64,
    produccion: i64,
}

struct Prueba {
    app: App,
    terminal: Terminal<TestBackend>,
    _enviados: tokio::sync::mpsc::UnboundedReceiver<MensajeCliente>,
    sembrado: Sembrado,
    _entorno: Entorno,
}

/// Una clave de ejemplo (sin ningún valor real) que cambia en cada llamada,
/// construida por concatenación: nada que parezca un secreto literal.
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
        Self::con_tamano(200, 60)
    }

    /// Una app con cinco hosts de ejemplo: `web-01` (etiqueta `staging`),
    /// `web-02` (con `sin-agentes`) y `db-01` en el grupo `produccion`;
    /// `dev-01`, sin grupo y con `web` y `critico`; y un escritorio RDP.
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
                    datos.tipo = TipoHost::Rdp;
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
                dev01: crear("dev-01", &["web", "critico"], None, false),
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
            _enviados: enviados,
            sembrado,
            _entorno: entorno,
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

    fn guardar(&mut self) {
        self.tecla_con(KeyCode::Char('s'), KeyModifiers::CONTROL);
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

    fn host_id(&self, nombre: &str) -> i64 {
        self.app
            .hosts
            .iter()
            .find(|host| host.nombre == nombre)
            .map(|host| host.id)
            .unwrap_or_else(|| panic!("host {nombre} no sembrado"))
    }

    /// F2 (Hosts) y `e` sobre el host: la ficha para editarlo.
    fn editar(&mut self, nombre: &str) {
        let id = self.host_id(nombre);
        self.tecla(KeyCode::F(2));
        self.app.seleccionar_host_id(id);
        self.tecla(KeyCode::Char('e'));
        assert_eq!(self.app.vista, Vista::Ficha);
        assert_eq!(self.ficha().host_id, Some(id));
    }

    /// F2 (Hosts) y `n`: la ficha de un host nuevo (en el grupo del host
    /// elegido, si lo hay).
    fn nuevo(&mut self) {
        self.tecla(KeyCode::F(2));
        self.tecla(KeyCode::Char('n'));
        assert_eq!(self.app.vista, Vista::Ficha);
        assert_eq!(self.ficha().host_id, None);
    }

    fn ficha(&self) -> &Ficha {
        self.app.ficha.as_ref().expect("ficha abierta")
    }

    /// Lleva el foco a `campo` con `Tab`.
    fn ir_a(&mut self, campo: CampoFicha) {
        for _ in 0..ORDEN_CAMPOS.len() + 1 {
            if self.ficha().campo == campo {
                return;
            }
            self.tecla(KeyCode::Tab);
        }
        panic!("no se llega a {campo:?} con Tab");
    }

    /// Crea una ficha de agente como lo haría `n` y devuelve su id.
    fn sembrar_agente(&self, nombre: &str) -> i64 {
        let clave = generar_de_prueba().unwrap();
        self.app
            .almacen
            .crear_agente(nombre, "", &clave.hash, &clave.prefijo)
            .expect("agente de prueba")
    }

    /// Da un permiso por `horas` desde ahora y devuelve su id.
    fn dar(
        &self,
        agente: i64,
        nivel: NivelAgente,
        sensibles: bool,
        destinos: &[DestinoPermiso],
        horas: u32,
    ) -> i64 {
        self.app
            .almacen
            .dar_permiso_agente(agente, nivel, sensibles, destinos, horas)
            .expect("permiso de prueba")
    }

    /// Versión y vector de sincronización del host, tal como están en `magi.db`.
    fn version(&self, id: i64) -> (String, String) {
        self.app
            .almacen
            .conexion()
            .query_row(
                "SELECT version, vector FROM HOSTS WHERE id = ?1",
                [id],
                |fila| Ok((fila.get::<_, String>(0)?, fila.get::<_, String>(1)?)),
            )
            .expect("versión del host")
    }

    fn contar(&self, tabla: &str) -> i64 {
        self.app
            .almacen
            .conexion()
            .query_row(&format!("SELECT COUNT(*) FROM {tabla}"), [], |fila| {
                fila.get(0)
            })
            .expect("recuento")
    }

    fn etiquetas_en_bd(&self, id: i64) -> Vec<String> {
        self.app.almacen.obtener_host(id).expect("host").etiquetas
    }

    /// Las etiquetas que existen en la tabla ETIQUETAS (ordenadas).
    fn etiquetas_existentes(&self) -> Vec<String> {
        let mut nombres: Vec<String> = self
            .app
            .almacen
            .conexion()
            .prepare("SELECT nombre FROM ETIQUETAS ORDER BY nombre")
            .unwrap()
            .query_map([], |fila| fila.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        nombres.sort();
        nombres
    }

    /// Las líneas de la pantalla que contienen `aguja`.
    fn lineas_con(&self, aguja: &str) -> Vec<String> {
        self.texto()
            .lines()
            .filter(|linea| linea.contains(aguja))
            .map(|linea| linea.to_string())
            .collect()
    }
}

/// Lo que dice el servidor de un host con lo que hay en el almacén, con la
/// misma función que usa la puerta.
fn cobertura_del_servidor(prueba: &Prueba, agente: i64, nombre: &str) -> Result<(), CodigoError> {
    let hosts = prueba.app.almacen.listar_hosts().unwrap();
    let permisos = prueba.app.almacen.listar_permisos_agente(agente).unwrap();
    permisos::cobertura_en_host(&permisos, &hosts, nombre, &fecha_ahora()).map(|_| ())
}

/// «quedan 5 h»: con un permiso de 5 h recién dado cuenta «5 h» y, si la
/// prueba tarda más de un minuto, «4 h 59 min».
fn dice_cinco_horas(linea: &str) -> bool {
    linea.contains("quedan 5 h") || linea.contains("quedan 4 h 59 min")
}

// ------------------------------------------------------------ la casilla

#[test]
fn la_casilla_se_marca_con_espacio_y_pone_sin_agentes_en_las_etiquetas() {
    let mut prueba = Prueba::nueva();
    prueba.editar("web-01");
    assert_eq!(prueba.ficha().etiquetas.texto, "staging");
    prueba.ir_a(CampoFicha::SinAgentes);
    let texto = prueba.texto();
    assert!(
        texto.contains("[ ] Nunca para agentes (etiqueta sin-agentes)"),
        "{texto}"
    );
    prueba.tecla(KeyCode::Char(' '));
    assert_eq!(prueba.ficha().etiquetas.texto, "staging sin-agentes");
    assert!(prueba.ficha().sin_agentes());
    let texto = prueba.texto();
    assert!(texto.contains("[x] Nunca para agentes"), "{texto}");
    // El campo de etiquetas lo enseña (son dos vistas de lo mismo).
    assert!(texto.contains("[ staging sin-agentes ]"), "{texto}");
    // Sin guardar, el almacén no se ha enterado.
    assert_eq!(
        prueba.etiquetas_en_bd(prueba.sembrado.web01),
        ["staging"],
        "marcarla no guarda nada"
    );
    // Se desmarca con el mismo espacio.
    prueba.tecla(KeyCode::Char(' '));
    assert_eq!(prueba.ficha().etiquetas.texto, "staging");
    assert!(prueba.texto().contains("[ ] Nunca para agentes"));
    assert!(!prueba.ficha().sucio(), "otra vez como estaba");
}

#[test]
fn desmarcarla_quita_todas_las_variantes_y_deja_las_demas_etiquetas_en_su_orden() {
    let mut prueba = Prueba::nueva();
    prueba.editar("web-01");
    prueba.ir_a(CampoFicha::Etiquetas);
    // Se escribe a mano, con mayúsculas mezcladas y repetida, entre otras.
    prueba.escribir(" Prod SIN-agentes critico Sin-Agentes web");
    assert_eq!(
        prueba.ficha().etiquetas.texto,
        "staging Prod SIN-agentes critico Sin-Agentes web"
    );
    assert!(prueba.ficha().sin_agentes(), "la casilla lo refleja");
    prueba.ir_a(CampoFicha::SinAgentes);
    assert!(prueba.texto().contains("[x] Nunca para agentes"));
    prueba.tecla(KeyCode::Char(' '));
    assert_eq!(prueba.ficha().etiquetas.texto, "staging Prod critico web");
    assert!(prueba.texto().contains("[ ] Nunca para agentes"));
    // Y al marcarla otra vez, una sola y al final.
    prueba.tecla(KeyCode::Char(' '));
    assert_eq!(
        prueba.ficha().etiquetas.texto,
        "staging Prod critico web sin-agentes"
    );
}

#[test]
fn escribir_o_borrar_sin_agentes_a_mano_mueve_la_casilla() {
    let mut prueba = Prueba::nueva();
    prueba.editar("db-01");
    prueba.ir_a(CampoFicha::Etiquetas);
    prueba.escribir("sin-agente");
    prueba.ir_a(CampoFicha::SinAgentes);
    assert!(
        prueba.texto().contains("[ ] Nunca para agentes"),
        "a medias no cuenta"
    );
    prueba.ir_a(CampoFicha::Etiquetas);
    prueba.escribir("s");
    prueba.ir_a(CampoFicha::SinAgentes);
    assert!(prueba.texto().contains("[x] Nunca para agentes"));
    prueba.ir_a(CampoFicha::Etiquetas);
    prueba.tecla(KeyCode::Backspace);
    prueba.ir_a(CampoFicha::SinAgentes);
    assert!(prueba.texto().contains("[ ] Nunca para agentes"));
    // Un host que ya la trae sale con la casilla marcada.
    prueba.tecla(KeyCode::Esc);
    prueba.tecla(KeyCode::Char('s')); // descartar los cambios
    assert_eq!(prueba.app.vista, Vista::Hosts, "{}", prueba.texto());
    prueba.editar("web-02");
    prueba.ir_a(CampoFicha::SinAgentes);
    assert!(prueba.texto().contains("[x] Nunca para agentes"));
    assert!(!prueba.ficha().sucio(), "abrirla no cambia nada");
}

#[test]
fn guardar_persiste_la_etiqueta_sube_la_version_y_no_cambia_nada_mas() {
    let mut prueba = Prueba::nueva();
    let id = prueba.sembrado.web01;
    let antes = prueba.app.almacen.obtener_host(id).unwrap();
    let (version_antes, vector_antes) = prueba.version(id);
    let agentes_antes = (
        prueba.contar("AGENTES"),
        prueba.contar("PERMISOS_AGENTE"),
        prueba.contar("PERMISO_DESTINOS"),
    );
    // `sin-agentes` ya existe en la tabla (la lleva web-02).
    let etiquetas_antes = prueba.etiquetas_existentes();
    assert!(etiquetas_antes.contains(&"sin-agentes".to_string()));

    prueba.editar("web-01");
    prueba.ir_a(CampoFicha::SinAgentes);
    prueba.tecla(KeyCode::Char(' '));
    prueba.guardar();
    assert_eq!(prueba.app.vista, Vista::Hosts, "{}", prueba.texto());

    let despues = prueba.app.almacen.obtener_host(id).unwrap();
    assert_eq!(despues.etiquetas, ["sin-agentes", "staging"]);
    // Todo lo demás del host, igual.
    assert_eq!(despues.nombre, antes.nombre);
    assert_eq!(despues.grupo_id, antes.grupo_id);
    assert_eq!(despues.direccion, antes.direccion);
    assert_eq!(despues.puerto, antes.puerto);
    assert_eq!(despues.tipo, antes.tipo);
    assert_eq!(despues.usuario, antes.usuario);
    assert_eq!(despues.salto_host_id, antes.salto_host_id);
    assert_eq!(despues.multiplexar, antes.multiplexar);
    assert_eq!(despues.keepalive_seg, antes.keepalive_seg);
    assert_eq!(despues.opciones_extra, antes.opciones_extra);
    assert_eq!(despues.servicios, antes.servicios);
    assert_eq!(despues.snippet_al_conectar_id, antes.snippet_al_conectar_id);
    assert_eq!(despues.reconectar, antes.reconectar);
    assert_eq!(despues.portapapeles_remoto, antes.portapapeles_remoto);
    assert_eq!(despues.sesiones_persistentes, antes.sesiones_persistentes);
    // Como cualquier cambio de ficha: viaja (versión y vector nuevos).
    let (version, vector) = prueba.version(id);
    assert_ne!(version, version_antes, "sube la versión del host");
    assert_ne!(vector, vector_antes);
    // No nace ninguna etiqueta más que la suya, y nada de agentes se toca.
    assert_eq!(prueba.etiquetas_existentes(), etiquetas_antes);
    assert_eq!(
        (
            prueba.contar("AGENTES"),
            prueba.contar("PERMISOS_AGENTE"),
            prueba.contar("PERMISO_DESTINOS"),
        ),
        agentes_antes
    );

    // Desmarcarla y guardar la quita (y con ella, la etiqueta huérfana).
    prueba.editar("web-01");
    prueba.ir_a(CampoFicha::SinAgentes);
    assert!(prueba.texto().contains("[x] Nunca para agentes"));
    prueba.tecla(KeyCode::Char(' '));
    prueba.guardar();
    assert_eq!(prueba.app.vista, Vista::Hosts, "{}", prueba.texto());
    assert_eq!(prueba.etiquetas_en_bd(id), ["staging"]);
    assert_eq!(
        prueba.etiquetas_en_bd(prueba.sembrado.web02),
        ["sin-agentes", "staging"],
        "los demás hosts no se tocan"
    );
    assert_ne!(prueba.version(id).0, version);
}

#[test]
fn guardar_sin_tocar_la_casilla_no_sube_la_version() {
    let mut prueba = Prueba::nueva();
    let id = prueba.sembrado.web01;
    let antes = prueba.version(id);
    prueba.editar("web-01");
    prueba.ir_a(CampoFicha::SinAgentes);
    prueba.tecla(KeyCode::Tab);
    prueba.guardar();
    assert_eq!(prueba.app.vista, Vista::Hosts, "{}", prueba.texto());
    assert_eq!(
        prueba.version(id),
        antes,
        "ni la casilla ni el bloque suben la versión"
    );
}

#[test]
fn con_la_casilla_guardada_el_servidor_deja_de_ver_el_host_y_al_quitarla_vuelve() {
    let mut prueba = Prueba::nueva();
    let claude = prueba.sembrar_agente("claude");
    prueba.dar(
        claude,
        NivelAgente::Operar,
        false,
        &[DestinoPermiso::Host(prueba.sembrado.web01)],
        8,
    );
    // Antes: lo ve (con la lógica del servidor).
    assert_eq!(cobertura_del_servidor(&prueba, claude, "web-01"), Ok(()));
    prueba.editar("web-01");
    prueba.ir_a(CampoFicha::SinAgentes);
    prueba.tecla(KeyCode::Char(' '));
    prueba.guardar();
    assert_eq!(
        cobertura_del_servidor(&prueba, claude, "web-01"),
        Err(CodigoError::HostNoDisponible),
        "con `sin-agentes` el host no existe para el agente"
    );
    // Al quitarla vuelve, y el permiso nunca se tocó.
    prueba.editar("web-01");
    prueba.ir_a(CampoFicha::SinAgentes);
    prueba.tecla(KeyCode::Char(' '));
    prueba.guardar();
    assert_eq!(cobertura_del_servidor(&prueba, claude, "web-01"), Ok(()));
    assert_eq!(prueba.contar("PERMISOS_AGENTE"), 1);
}

// --------------------------------------------------------------- el bloque

/// Dos agentes con permisos por host, grupo y etiqueta que cubren `web-01`, y
/// uno que no.
fn con_permisos_en_web01(prueba: &Prueba) -> (i64, i64) {
    let claude = prueba.sembrar_agente("claude");
    let opencode = prueba.sembrar_agente("opencode");
    prueba.dar(
        claude,
        NivelAgente::Shell,
        false,
        &[DestinoPermiso::Host(prueba.sembrado.web01)],
        5,
    );
    prueba.dar(
        claude,
        NivelAgente::Mirar,
        true,
        &[DestinoPermiso::Grupo(prueba.sembrado.produccion)],
        2,
    );
    prueba.dar(
        opencode,
        NivelAgente::Operar,
        false,
        &[DestinoPermiso::Etiqueta("staging".to_string())],
        24,
    );
    // Otro host y otra etiqueta: no cubren `web-01`.
    prueba.dar(
        opencode,
        NivelAgente::Shell,
        false,
        &[
            DestinoPermiso::Host(prueba.sembrado.db01),
            DestinoPermiso::Etiqueta("web".to_string()),
        ],
        8,
    );
    (claude, opencode)
}

#[test]
fn el_bloque_enseña_los_permisos_por_host_grupo_y_etiqueta() {
    let mut prueba = Prueba::nueva();
    con_permisos_en_web01(&prueba);
    prueba.editar("web-01");
    let texto = prueba.texto();
    assert!(texto.contains(" AGENTES"), "{texto}");
    let claude_shell = prueba.lineas_con("claude · shell · por host");
    assert_eq!(claude_shell.len(), 1, "{texto}");
    assert!(dice_cinco_horas(&claude_shell[0]), "{}", claude_shell[0]);
    let grupo = prueba.lineas_con("claude · mirar · por grupo «produccion» · sensibles");
    assert_eq!(grupo.len(), 1, "{texto}");
    assert!(
        grupo[0].contains("quedan 2 h") || grupo[0].contains("quedan 1 h 59 min"),
        "{}",
        grupo[0]
    );
    let etiqueta = prueba.lineas_con("opencode · operar · por etiqueta «staging»");
    assert_eq!(etiqueta.len(), 1, "{texto}");
    assert!(
        etiqueta[0].contains("quedan 1 d") || etiqueta[0].contains("quedan 23 h 59 min"),
        "{}",
        etiqueta[0]
    );
    // El que no cubre este host no sale, y el aviso de «ninguno» tampoco.
    assert!(!texto.contains("opencode · shell"), "{texto}");
    assert!(!texto.contains("ningún agente tiene permiso"), "{texto}");
    // Ni una sola línea de más: tres permisos cubren este host.
    assert_eq!(
        texto
            .lines()
            .filter(|linea| linea.contains("quedan"))
            .count(),
        3,
        "{texto}"
    );
}

#[test]
fn sin_permisos_el_bloque_dice_que_ningun_agente_tiene_permiso() {
    let mut prueba = Prueba::nueva();
    prueba.editar("web-01");
    let texto = prueba.texto();
    assert!(
        texto.contains("ningún agente tiene permiso sobre este host"),
        "{texto}"
    );
    // Con fichas de agente pero sin permisos, lo mismo.
    prueba.tecla(KeyCode::Esc);
    prueba.sembrar_agente("claude");
    prueba.editar("web-01");
    assert!(prueba
        .texto()
        .contains("ningún agente tiene permiso sobre este host"));
}

#[test]
fn con_la_casilla_marcada_el_bloque_dice_que_los_permisos_no_valen_sin_guardar() {
    let mut prueba = Prueba::nueva();
    con_permisos_en_web01(&prueba);
    prueba.editar("web-01");
    assert!(prueba.texto().contains("claude · shell · por host"));
    prueba.ir_a(CampoFicha::SinAgentes);
    prueba.tecla(KeyCode::Char(' '));
    let texto = prueba.texto();
    assert!(
        texto.contains("ningún agente verá este host (sin-agentes)"),
        "{texto}"
    );
    assert!(
        texto.contains("sus permisos no valen mientras la lleve:"),
        "{texto}"
    );
    // Los permisos siguen a la vista, pero como lo que no vale.
    assert!(texto.contains("claude · shell · por host"), "{texto}");
    assert!(!texto.contains("ningún agente tiene permiso"), "{texto}");
    // Nada de esto se ha guardado: el almacén sigue sin la etiqueta.
    assert_eq!(prueba.etiquetas_en_bd(prueba.sembrado.web01), ["staging"]);
    // Al desmarcarla vuelve el bloque de siempre.
    prueba.tecla(KeyCode::Char(' '));
    let texto = prueba.texto();
    assert!(!texto.contains("ningún agente verá este host"), "{texto}");
    assert!(texto.contains("claude · shell · por host"));
}

#[test]
fn un_host_que_ya_lleva_la_etiqueta_sale_marcado_y_sin_agentes_que_lo_vean() {
    let mut prueba = Prueba::nueva();
    let claude = prueba.sembrar_agente("claude");
    prueba.dar(
        claude,
        NivelAgente::Mirar,
        false,
        &[DestinoPermiso::Grupo(prueba.sembrado.produccion)],
        8,
    );
    // web-02 está en `produccion` pero lleva `sin-agentes`: el grupo no lo mete.
    assert_eq!(
        cobertura_del_servidor(&prueba, claude, "web-02"),
        Err(CodigoError::HostNoDisponible)
    );
    prueba.editar("web-02");
    let texto = prueba.texto();
    assert!(texto.contains("[x] Nunca para agentes"), "{texto}");
    assert!(
        texto.contains("ningún agente verá este host (sin-agentes)"),
        "{texto}"
    );
    assert!(
        texto.contains("claude · mirar · por grupo «produccion»"),
        "el permiso por grupo existe pero no vale: {texto}"
    );
    // Quitarla a mano, sin guardar, lo cubre otra vez el grupo.
    prueba.ir_a(CampoFicha::SinAgentes);
    prueba.tecla(KeyCode::Char(' '));
    let texto = prueba.texto();
    assert!(texto.contains("[ ] Nunca para agentes"), "{texto}");
    assert!(!texto.contains("ningún agente verá este host"), "{texto}");
    assert!(texto.contains("claude · mirar · por grupo «produccion»"));
}

#[test]
fn el_bloque_sigue_al_formulario_cuando_cambian_la_etiqueta_o_el_grupo() {
    let mut prueba = Prueba::nueva();
    let claude = prueba.sembrar_agente("claude");
    prueba.dar(
        claude,
        NivelAgente::Operar,
        false,
        &[DestinoPermiso::Etiqueta("canario".to_string())],
        8,
    );
    prueba.dar(
        claude,
        NivelAgente::Mirar,
        false,
        &[DestinoPermiso::Grupo(prueba.sembrado.produccion)],
        8,
    );
    // dev-01 no tiene grupo ni la etiqueta: nadie lo cubre.
    prueba.editar("dev-01");
    assert!(prueba
        .texto()
        .contains("ningún agente tiene permiso sobre este host"));
    // Escribe la etiqueta, sin guardar: el bloque la ve.
    prueba.ir_a(CampoFicha::Etiquetas);
    prueba.escribir(" canario");
    let texto = prueba.texto();
    assert!(
        texto.contains("claude · operar · por etiqueta «canario»"),
        "{texto}"
    );
    // Elige el grupo en el desplegable: también.
    prueba.ir_a(CampoFicha::Grupo);
    prueba.tecla(KeyCode::Enter);
    prueba.tecla(KeyCode::Down);
    prueba.tecla(KeyCode::Enter);
    assert_eq!(prueba.ficha().desplegable_abierto, None);
    let texto = prueba.texto();
    assert!(
        texto.contains("claude · mirar · por grupo «produccion»"),
        "{texto}"
    );
    assert!(texto.contains("claude · operar · por etiqueta «canario»"));
    // Nada de esto se guardó.
    assert_eq!(
        prueba.etiquetas_en_bd(prueba.sembrado.dev01),
        ["critico", "web"]
    );
}

#[test]
fn caducados_retirados_y_fichas_retiradas_no_salen() {
    let mut prueba = Prueba::nueva();
    let claude = prueba.sembrar_agente("claude");
    let viejo = prueba.sembrar_agente("viejo");
    let web01 = DestinoPermiso::Host(prueba.sembrado.web01);
    // Vigente.
    prueba.dar(
        claude,
        NivelAgente::Operar,
        false,
        std::slice::from_ref(&web01),
        8,
    );
    // Caducado: se dio hace 3 h por 1 h.
    let hace_tres_horas = (chrono::Local::now() - chrono::Duration::hours(3))
        .format("%Y-%m-%dT%H:%M:%S%:z")
        .to_string();
    magi::almacen::agentes::dar_permiso(
        prueba.app.almacen.conexion(),
        claude,
        NivelAgente::Shell,
        false,
        std::slice::from_ref(&web01),
        1,
        &hace_tres_horas,
    )
    .unwrap();
    // Retirado por el usuario.
    let retirado = prueba.dar(
        claude,
        NivelAgente::Mirar,
        true,
        std::slice::from_ref(&web01),
        8,
    );
    assert!(prueba.app.almacen.retirar_permiso_agente(retirado).unwrap());
    // La ficha de otro agente, retirada con su permiso.
    prueba.dar(
        viejo,
        NivelAgente::Shell,
        false,
        std::slice::from_ref(&web01),
        8,
    );
    prueba.app.almacen.retirar_agente(viejo).unwrap();

    prueba.editar("web-01");
    let texto = prueba.texto();
    assert_eq!(
        texto
            .lines()
            .filter(|linea| linea.contains("quedan"))
            .count(),
        1,
        "solo el vigente de una ficha activa:\n{texto}"
    );
    assert!(texto.contains("claude · operar · por host"), "{texto}");
    assert!(!texto.contains("claude · shell"), "{texto}");
    assert!(!texto.contains("claude · mirar"), "{texto}");
    assert!(!texto.contains("viejo"), "{texto}");
    assert!(!texto.contains("sensibles"), "{texto}");
}

#[test]
fn una_ficha_nueva_se_cubre_por_grupo_o_etiqueta_con_lo_que_hay_en_el_formulario() {
    let mut prueba = Prueba::nueva();
    let claude = prueba.sembrar_agente("claude");
    // Un permiso por host (el id de otro host no cubre uno que no existe)...
    prueba.dar(
        claude,
        NivelAgente::Shell,
        false,
        &[DestinoPermiso::Host(prueba.sembrado.web01)],
        8,
    );
    // ...uno por grupo y uno por etiqueta.
    prueba.dar(
        claude,
        NivelAgente::Mirar,
        false,
        &[DestinoPermiso::Grupo(prueba.sembrado.produccion)],
        8,
    );
    prueba.dar(
        claude,
        NivelAgente::Operar,
        false,
        &[DestinoPermiso::Etiqueta("canario".to_string())],
        8,
    );
    // En Hosts con el cursor en un host de `produccion`: la ficha nace en ese
    // grupo.
    prueba.tecla(KeyCode::F(2));
    prueba.app.seleccionar_host_id(prueba.sembrado.web01);
    prueba.tecla(KeyCode::Char('n'));
    assert_eq!(prueba.app.vista, Vista::Ficha);
    assert_eq!(prueba.ficha().host_id, None);
    let texto = prueba.texto();
    assert!(
        texto.contains("claude · mirar · por grupo «produccion»"),
        "{texto}"
    );
    assert!(!texto.contains("por host"), "{texto}");
    assert!(!texto.contains("canario"), "{texto}");
    // Con la etiqueta escrita, también por etiqueta.
    prueba.ir_a(CampoFicha::Etiquetas);
    prueba.escribir("canario");
    assert!(prueba
        .texto()
        .contains("claude · operar · por etiqueta «canario»"));
    // Y se puede crear el host con la casilla marcada: la etiqueta se guarda.
    prueba.ir_a(CampoFicha::SinAgentes);
    prueba.tecla(KeyCode::Char(' '));
    assert!(prueba
        .texto()
        .contains("ningún agente verá este host (sin-agentes)"));
    prueba.ir_a(CampoFicha::Nombre);
    prueba.escribir("web-09");
    prueba.ir_a(CampoFicha::Direccion);
    prueba.escribir("192.0.2.99");
    prueba.guardar();
    assert_eq!(prueba.app.vista, Vista::Hosts, "{}", prueba.barra());
    let id = prueba.host_id("web-09");
    assert_eq!(prueba.etiquetas_en_bd(id), ["canario", "sin-agentes"]);
    assert_eq!(
        cobertura_del_servidor(&prueba, claude, "web-09"),
        Err(CodigoError::HostNoDisponible)
    );
}

#[test]
fn los_hosts_de_escritorio_no_tienen_casilla_ni_bloque() {
    let mut prueba = Prueba::nueva();
    con_permisos_en_web01(&prueba);
    prueba.editar("demo-escritorio");
    assert_eq!(prueba.ficha().tipo, TipoHost::Rdp);
    let texto = prueba.texto();
    assert!(!texto.contains("AGENTES"), "{texto}");
    assert!(!texto.contains("Nunca para agentes"), "{texto}");
    assert!(!prueba
        .ficha()
        .orden_campos()
        .contains(&CampoFicha::SinAgentes));
    for _ in 0..40 {
        prueba.tecla(KeyCode::Tab);
        assert_ne!(prueba.ficha().campo, CampoFicha::SinAgentes);
    }
    // Un host nuevo que pasa a escritorio y vuelve a SSH: el bloque va y viene.
    let mut prueba = Prueba::nueva();
    prueba.nuevo();
    assert!(prueba.texto().contains("Nunca para agentes"));
    prueba.ir_a(CampoFicha::Tipo);
    prueba.tecla(KeyCode::Right);
    assert_eq!(prueba.ficha().tipo, TipoHost::Rdp);
    assert!(!prueba.texto().contains("Nunca para agentes"));
    for _ in 0..3 {
        prueba.tecla(KeyCode::Right);
    }
    assert_eq!(prueba.ficha().tipo, TipoHost::Ssh);
    assert!(prueba.texto().contains("Nunca para agentes"));
}

#[test]
fn si_el_almacen_de_agentes_no_se_lee_el_bloque_dice_sin_datos_y_la_ficha_sigue() {
    let mut prueba = Prueba::nueva();
    con_permisos_en_web01(&prueba);
    prueba
        .app
        .almacen
        .conexion()
        .execute_batch("DROP TABLE PERMISO_DESTINOS; DROP TABLE PERMISOS_AGENTE;")
        .unwrap();
    prueba.editar("web-01");
    let texto = prueba.texto();
    assert!(
        texto.contains("sin datos: no se pudieron leer los permisos de los agentes"),
        "{texto}"
    );
    assert!(!texto.contains("ningún agente tiene permiso"), "{texto}");
    // La casilla y el guardado siguen funcionando.
    prueba.ir_a(CampoFicha::SinAgentes);
    prueba.tecla(KeyCode::Char(' '));
    assert!(prueba.texto().contains("[x] Nunca para agentes"));
    assert!(prueba.texto().contains("sin datos"));
    prueba.guardar();
    assert_eq!(prueba.app.vista, Vista::Hosts, "{}", prueba.barra());
    assert_eq!(
        prueba.etiquetas_en_bd(prueba.sembrado.web01),
        ["sin-agentes", "staging"]
    );
}

// ------------------------------------------------- foco, teclado y tamaños

#[test]
fn la_casilla_se_ve_con_el_foco_a_cualquier_tamano_y_las_letras_no_escriben() {
    for (cols, filas) in [(50, 14), (60, 20), (80, 16), (80, 24), (120, 40), (200, 60)] {
        let mut prueba = Prueba::con_tamano(cols, filas);
        con_permisos_en_web01(&prueba);
        prueba.editar("web-01");
        prueba.ir_a(CampoFicha::SinAgentes);
        let texto = prueba.texto();
        assert!(
            texto.contains("Nunca para agentes"),
            "{cols}x{filas}: la casilla enfocada no se ve:\n{texto}"
        );
        // No es un campo de texto: una letra no cambia nada.
        let etiquetas = prueba.ficha().etiquetas.texto.clone();
        prueba.tecla(KeyCode::Char('z'));
        assert_eq!(prueba.app.vista, Vista::Ficha);
        assert_eq!(prueba.ficha().etiquetas.texto, etiquetas);
        assert!(!prueba.ficha().sin_agentes());
        // Con el espacio se marca y se sigue viendo.
        prueba.tecla(KeyCode::Char(' '));
        assert!(prueba.texto().contains("[x] Nunca para agentes"));
        // Y el tamaño puede cambiar con ella enfocada.
        prueba.redimensionar(cols.max(60), filas.max(20));
        assert_eq!(prueba.ficha().campo, CampoFicha::SinAgentes);
        assert!(prueba.texto().contains("Nunca para agentes"));
    }
}

#[test]
fn el_recorrido_de_foco_pasa_por_la_casilla_entre_las_opciones_y_los_tuneles() {
    let mut prueba = Prueba::nueva();
    prueba.editar("web-01");
    prueba.ir_a(CampoFicha::Opciones);
    prueba.tecla(KeyCode::Tab);
    assert_eq!(prueba.ficha().campo, CampoFicha::SinAgentes);
    prueba.tecla(KeyCode::Tab);
    assert_eq!(prueba.ficha().campo, CampoFicha::Tuneles);
    prueba.tecla_con(KeyCode::BackTab, KeyModifiers::SHIFT);
    assert_eq!(prueba.ficha().campo, CampoFicha::SinAgentes);
    // `u` (Servicios) sigue siendo un atajo fuera de los campos de texto, y la
    // casilla no lo cambia.
    assert!(!prueba.ficha().campo_es_texto());
}

// -------------------------------------------------- lo que nunca se enseña

#[test]
fn la_ficha_nunca_enseña_claves_huellas_ni_prefijos() {
    let mut prueba = Prueba::nueva();
    let clave = generar_de_prueba().unwrap();
    let id = prueba
        .app
        .almacen
        .crear_agente("claude", "una nota", &clave.hash, &clave.prefijo)
        .unwrap();
    prueba.dar(
        id,
        NivelAgente::Shell,
        true,
        &[DestinoPermiso::Host(prueba.sembrado.web01)],
        8,
    );
    for (cols, filas) in [(200, 60), (80, 24), (50, 14)] {
        prueba.redimensionar(cols, filas);
        prueba.editar("web-01");
        for campo in [CampoFicha::Nombre, CampoFicha::SinAgentes] {
            prueba.ir_a(campo);
            let texto = prueba.texto();
            assert!(!texto.contains("magi_ag_"), "{cols}x{filas}:\n{texto}");
            assert!(!texto.contains(&clave.hash), "{texto}");
            assert!(!texto.contains(&clave.hash[..16]), "{texto}");
            assert!(!texto.contains("una nota"), "{texto}");
        }
        prueba.tecla(KeyCode::Esc);
    }
    // Ni en lo que guarda la ficha.
    prueba.editar("web-01");
    let guardado = format!("{:?}", prueba.ficha().agentes);
    assert!(!guardado.contains(&clave.hash), "{guardado}");
    assert!(!guardado.contains("magi_ag_"), "{guardado}");
}

#[test]
fn los_caracteres_de_control_de_un_nombre_no_llegan_a_la_pantalla() {
    let mut prueba = Prueba::nueva();
    let claude = prueba.sembrar_agente("claude");
    // Una etiqueta de destino con un escape y un host que la lleva (la base es
    // entrada no fiable: otro equipo puede haberla escrito).
    let hostil = "x\u{1b}[2Jy";
    prueba.dar(
        claude,
        NivelAgente::Mirar,
        false,
        &[DestinoPermiso::Etiqueta(hostil.to_string())],
        8,
    );
    let mut datos = prueba
        .app
        .almacen
        .obtener_host(prueba.sembrado.db01)
        .unwrap();
    datos.etiquetas = vec![hostil.to_string()];
    let editado = DatosHost {
        nombre: datos.nombre.clone(),
        grupo_id: datos.grupo_id,
        direccion: datos.direccion.clone(),
        puerto: datos.puerto,
        etiquetas: datos.etiquetas.clone(),
        ..DatosHost::default()
    };
    prueba
        .app
        .almacen
        .actualizar_host(prueba.sembrado.db01, &editado)
        .unwrap();
    prueba.editar("db-01");
    let lineas = prueba.lineas_con("claude · mirar");
    assert_eq!(lineas.len(), 1, "{}", prueba.texto());
    assert!(!lineas[0].contains('\u{1b}'), "{:?}", lineas[0]);
    // (La base guarda las etiquetas en minúsculas.)
    assert!(
        lineas[0].contains("por etiqueta «x[2jy»"),
        "{:?}",
        lineas[0]
    );
}

// ----------------------------------------- «Nuevo agente»: copiar la configuración

#[test]
fn nuevo_agente_sigue_copiando_la_configuracion_con_la_clave() {
    let mut prueba = Prueba::nueva();
    prueba.tecla(KeyCode::F(11));
    assert_eq!(prueba.app.vista, Vista::Agentes);
    prueba.tecla(KeyCode::Char('n'));
    prueba.escribir("claude");
    prueba.tecla(KeyCode::Enter);
    let texto = prueba.texto();
    assert!(texto.contains("solo se enseña ahora"), "{texto}");
    // La clave entera (la lista de agentes enseña solo su prefijo).
    let inicio = texto.find("magi_ag_EJEMPLO").expect("la clave a la vista");
    let clave: String = texto[inicio..].chars().take(51).collect();
    assert_eq!(clave.chars().count(), 51, "{texto}");

    // Lo que se copia con `c` y con `g` (los bloques que arma el sprint de
    // configuración con esta misma clave) no está vacío y lleva la clave.
    let rutas = prueba.app.rutas.clone();
    for (tecla, bloque, dicho) in [
        (
            'c',
            config_claude::bloque_claude("claude", &clave, &rutas),
            "bloque de Claude Code copiado",
        ),
        (
            'g',
            config_claude::bloque_generico("claude", &clave, &rutas),
            "genérico",
        ),
    ] {
        assert!(
            !bloque.trim().is_empty(),
            "el bloque de «{tecla}» está vacío"
        );
        assert!(bloque.contains(&clave), "el bloque de «{tecla}» sin clave");
        // La acción del diálogo copia ese texto: no dice «no hay nada que
        // copiar», dice que lo copió, y el diálogo sigue abierto con la clave.
        prueba.tecla(KeyCode::Char(tecla));
        let barra = prueba.barra();
        assert!(barra.contains(dicho), "{tecla}: {barra}");
        assert!(!barra.contains("nada que copiar"), "{tecla}: {barra}");
        assert!(prueba.texto().contains(&clave), "sigue a la vista");
    }
    // La clave no se guarda: el almacén solo tiene el hash.
    let fichas = prueba.app.almacen.listar_agentes().unwrap();
    assert_eq!(fichas.len(), 1);
    assert_eq!(fichas[0].clave_hash, claves::hash_de(&clave));
    // Y, como siempre, `Esc` la cierra y no vuelve.
    prueba.tecla(KeyCode::Esc);
    assert!(!prueba.texto().contains(&clave));
}
