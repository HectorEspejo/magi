//! Pruebas de la vista Agentes (Fase 18, con los modos y la clave única de la
//! 18b) sin hilos, red ni servidor: `App::de_prueba`, el bucle real sobre un
//! `TestBackend` y los mensajes del servidor inyectados a mano.
//!
//! Cubren la apertura con `F11`, con `prefijo a` y con la paleta; las listas
//! del servidor (peticiones, actividad y conectados) y la clave y los modos del
//! almacén; cada tecla con su efecto en el almacén, en REGISTRO y en lo que se
//! manda al servidor (`m`, `r`, `x` y `X` mandan `ModosCambiados`; `X`, además,
//! `CortarAgentes`); configurar un agente, que crea la clave si no la hay
//! (`agentes.clave`, 600) y copia su bloque sin la clave; rehacerla con
//! confirmación; dar un modo con su frase y sus duraciones; lo que vio el
//! agente; la barra global en todas las vistas; y entrada hostil (caracteres de
//! control, respuestas que no se esperaban, listas enormes). Desde el Sprint 2
//! de la 18b, la vía libre: `↵` la prepara (`PrepararLibre`) y PREPARADO enseña
//! cada host con su clase y su casilla; `Ctrl+K` la abre con lo preparado (de
//! menos de 10 min y visto hasta el final), avisa con `ModosCambiados` y acepta
//! detrás los rojos marcados (`AceptarLibre`); MODOS la pinta con su sudo
//! (`LibreAgentes`), `s` lo olvida y `a` acepta un host suspendido con su aviso
//! a la vista. Lo de la vía libre se construye con
//! `puerta_libre::clasificar_preparacion`, la misma que usa el servidor. Y la
//! barra con la vía libre («LIBRE 42m», su línea y el aviso de que acaba), el
//! resumen FIN DE LA VÍA LIBRE (se apila fuera de la Sesión y en ella espera;
//! `↵` abre Archivos en la carpeta de una ruta y `r` vuelve a comprobar un host
//! «sin comprobar»), `x` sobre una vía libre y las vías libres que cierra `X`.
//! Desde las correcciones del Sprint 2: el resumen no sale encima de un campo
//! en el que se escribe (`App::escribiendo_texto`), recién salido no se cierra
//! con `Esc` ni `q`, vuelve a la espera si la ventana pasa a la Sesión, y las
//! verificaciones previas cuentan en la huella de cobertura.

use std::os::unix::fs::PermissionsExt as _;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::backend::TestBackend;
use ratatui::Terminal;
use zeroize::Zeroizing;

use magi::agentes::claves::{self, ClaveGenerada};
use magi::agentes::foto::{Aspectos, Calculadora, CambioFoto, ClaseCambio, Grupo, ProcesoVivo};
use magi::agentes::peticiones::{
    Bloqueo, ClasePreparado, Comprobacion, EstadoLibre, HostPreparado, InfoActividadAgente,
    InfoAgenteConectado, InfoLibreHost, InfoPeticionAgente, MotivoFin, NecesidadSudo,
    RecuentosLibre, ResumenHostLibre, ResumenLibre, SudoLibre,
};
use magi::agentes::protocolo::{ClientePuerta, EstadoPeticion};
use magi::almacen::agentes::{DestinoModo, ModoAgente, QUITADO_POR_CORTE};
use magi::app::agentes::dialogos::{DialogoAgentes, Preparacion};
use magi::app::agentes::fin_libre::{Fila, VistaFin};
use magi::app::agentes::BloqueAgentes;
use magi::app::{App, Dialogo, Evento};
use magi::config::{Config, Rutas};
use magi::modelo::{DatosHost, EntradaRegistro, Origen};
use magi::protocolo::{
    EstadoSesionRemota, InfoSesion, MensajeCliente, MensajeServidor, RANGO_AGENTES, RANGO_LIBRE,
};
use magi::servidor::puerta_libre::{self, FuenteProcesos, SudoPreparado};
use magi::tema::Tema;
use magi::ui::Vista;
use magi_nucleo::deliberacion::DatosVerificaciones;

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

    /// Una app con cuatro hosts de ejemplo: `web-01` (etiqueta `staging`),
    /// `web-02` (con `sin-agentes`), `db-01`, los tres `ssh` y en el grupo
    /// `produccion`, y un escritorio RDP que no tiene agente.
    fn con_tamano(cols: u16, filas: u16) -> Self {
        Self::con_tema(cols, filas, Tema::respaldo())
    }

    fn con_tema(cols: u16, filas: u16, tema: Tema) -> Self {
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
        let (mut app, enviados) =
            App::de_prueba(entorno.rutas.clone(), entorno.config.clone(), tema, almacen)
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

    /// Lleva el foco al bloque `bloque` con `Tab`.
    fn ir_al_bloque(&mut self, bloque: BloqueAgentes) {
        for _ in 0..BloqueAgentes::TODOS.len() {
            if self.app.agentes.bloque == bloque {
                return;
            }
            self.tecla(KeyCode::Tab);
        }
        assert_eq!(self.app.agentes.bloque, bloque);
    }

    /// Deja una clave de agentes como la de `c` (la fila y el fichero) y
    /// devuelve la clave en claro.
    fn sembrar_clave(&self) -> String {
        let escrita = magi::agentes::clave::asegurar(
            &self.app.almacen,
            &self.entorno.rutas,
            generar_de_prueba,
        )
        .expect("clave de prueba")
        .expect("no había clave");
        self.clave_del_fichero()
            .unwrap_or_else(|| panic!("la clave {} no está en su fichero", escrita.prefijo))
    }

    /// Lo que hay en `agentes.clave`, sin el salto de línea.
    fn clave_del_fichero(&self) -> Option<String> {
        std::fs::read_to_string(magi::agentes::clave::ruta(&self.entorno.rutas))
            .ok()
            .map(|texto| texto.trim().to_string())
    }

    /// Da un modo por `minutos` desde ahora y devuelve su id.
    fn dar(&self, modo: ModoAgente, destinos: &[DestinoModo], minutos: u32) -> i64 {
        self.app
            .almacen
            .dar_modo_agentes(modo, destinos, minutos)
            .expect("modo de prueba")
    }

    /// Da un modo como si se hubiera dado en `ahora` (una fecha RFC 3339).
    fn dar_en(&self, modo: ModoAgente, destinos: &[DestinoModo], minutos: u32, ahora: &str) -> i64 {
        magi::almacen::agentes::dar_modo(
            self.app.almacen.conexion(),
            modo,
            destinos,
            minutos,
            ahora,
        )
        .expect("modo de prueba")
    }

    fn modo(&self, id: i64) -> magi::almacen::agentes::ModoDado {
        self.app
            .almacen
            .obtener_modo_agentes(id)
            .unwrap()
            .expect("el modo existe")
    }

    fn registro(&self, tipo: &str) -> Vec<EntradaRegistro> {
        magi::almacen::registro::listar_todas(self.app.almacen.conexion(), None)
            .expect("registro")
            .into_iter()
            .filter(|entrada| entrada.tipo == tipo)
            .collect()
    }

    /// ¿Aparece el texto en algún fichero del entorno salvo `agentes.clave`
    /// (`magi.db`, su WAL, el log...)? Es la prueba de que la clave no se
    /// guardó en otra parte.
    fn en_disco(&self, aguja: &str) -> Vec<String> {
        let mut donde = Vec::new();
        let fichero_clave = magi::agentes::clave::ruta(&self.entorno.rutas);
        fn recorrer(dir: &Path, aguja: &[u8], salvo: &Path, donde: &mut Vec<String>) {
            let Ok(entradas) = std::fs::read_dir(dir) else {
                return;
            };
            for entrada in entradas.flatten() {
                let ruta = entrada.path();
                if ruta == salvo {
                    continue;
                }
                if ruta.is_dir() {
                    recorrer(&ruta, aguja, salvo, donde);
                } else if let Ok(bytes) = std::fs::read(&ruta) {
                    if bytes.windows(aguja.len()).any(|ventana| ventana == aguja) {
                        donde.push(ruta.display().to_string());
                    }
                }
            }
        }
        if let Some(raiz) = self.entorno.rutas.datos.parent() {
            recorrer(raiz, aguja.as_bytes(), &fichero_clave, &mut donde);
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
        modo: ModoAgente::ConAprobacion.como_texto().to_string(),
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

/// Una conexión de la puerta: `nombre` desde hace `hace_seg` y con su última
/// llamada hace `llamada_seg` (si la hubo).
fn conectado(
    puerta_id: u32,
    nombre: &str,
    cliente: ClientePuerta,
    hace_seg: i64,
    llamada_seg: Option<i64>,
) -> InfoAgenteConectado {
    let ahora = ahora_epoca();
    InfoAgenteConectado {
        puerta_id,
        nombre: nombre.to_string(),
        cliente,
        pid: Some(4000 + puerta_id),
        desde_epoca: ahora - hace_seg,
        ultima_llamada_epoca: llamada_seg.map(|segundos| ahora - segundos),
        peticiones_vivas: 0,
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

/// ¿Mandó esto un `ModosCambiados`? Cuántos.
fn modos_cambiados(enviados: &[MensajeCliente]) -> usize {
    enviados
        .iter()
        .filter(|mensaje| matches!(mensaje, MensajeCliente::ModosCambiados))
        .count()
}

/// El `CortarAgentes` que se mandó.
fn corte_enviado(enviados: &[MensajeCliente]) -> Option<u64> {
    enviados.iter().find_map(|mensaje| match mensaje {
        MensajeCliente::CortarAgentes { peticion_id } => Some(*peticion_id),
        _ => None,
    })
}

/// El `PrepararLibre` que se mandó: su `peticion_id` y los hosts.
fn preparar_enviado(enviados: &[MensajeCliente]) -> Option<(u64, Vec<i64>)> {
    enviados.iter().find_map(|mensaje| match mensaje {
        MensajeCliente::PrepararLibre { peticion_id, hosts } => Some((*peticion_id, hosts.clone())),
        _ => None,
    })
}

/// Los `AceptarLibre` que se mandaron: `(peticion_id, host_id)`.
fn aceptados(enviados: &[MensajeCliente]) -> Vec<(u64, i64)> {
    enviados
        .iter()
        .filter_map(|mensaje| match mensaje {
            MensajeCliente::AceptarLibre {
                peticion_id,
                host_id,
            } => Some((*peticion_id, *host_id)),
            _ => None,
        })
        .collect()
}

fn ctrl_k(prueba: &mut Prueba) {
    prueba.tecla_con(KeyCode::Char('k'), KeyModifiers::CONTROL);
}

/// Lo que mira `agentes.sh preparar_libre` en un host, sin root ni grupos.
fn preparacion(bloqueo: Bloqueo, sudo: SudoPreparado) -> puerta_libre::Preparacion {
    puerta_libre::Preparacion {
        epoca_host: 1_700_000_000,
        root: false,
        grupos_root: Vec::new(),
        bloqueo,
        sudo,
        calculadora: Calculadora::Sha256sum,
        procesos: FuenteProcesos::Proc,
        escribibles: Vec::new(),
        ptrace: magi::protocolo::Ptrace::Cerrado,
    }
}

/// Un host ✓ (bloqueo con setpriv, sudo con contraseña), clasificado como lo
/// clasifica el servidor.
fn verde(host_id: i64, host: &str) -> HostPreparado {
    puerta_libre::clasificar_preparacion(
        host_id,
        host,
        false,
        &Ok(preparacion(Bloqueo::Setpriv, SudoPreparado::ConClave)),
    )
}

/// Un host rojo: su usuario está en el grupo `docker`.
fn rojo_docker(host_id: i64, host: &str) -> HostPreparado {
    let mut con_docker = preparacion(Bloqueo::Setpriv, SudoPreparado::ConClave);
    con_docker.grupos_root = vec!["docker".to_string()];
    puerta_libre::clasificar_preparacion(host_id, host, false, &Ok(con_docker))
}

/// MODO PARA AGENTES con la vía libre, estos destinos buscados y marcados y
/// `↵`: devuelve lo que se mandó a preparar.
fn preparar_libre(prueba: &mut Prueba, buscados: &[&str]) -> (u64, Vec<i64>) {
    abrir_modo(prueba);
    prueba.tecla(KeyCode::BackTab);
    prueba.tecla(KeyCode::Left);
    prueba.tecla(KeyCode::Tab);
    for buscado in buscados {
        prueba.escribir(buscado);
        prueba.tecla(KeyCode::Char(' '));
        for _ in 0..buscado.chars().count() {
            prueba.tecla(KeyCode::Backspace);
        }
    }
    prueba.drenar();
    prueba.tecla(KeyCode::Enter);
    preparar_enviado(&prueba.drenar()).expect("PrepararLibre")
}

/// El MODO PARA AGENTES abierto.
fn formulario_modo(prueba: &mut Prueba) -> &mut magi::app::agentes::FormularioModo {
    match prueba.app.dialogo.as_mut() {
        Some(Dialogo::Agentes(dialogo)) => match dialogo.as_mut() {
            DialogoAgentes::Modo(formulario) => formulario,
            _ => panic!("no es MODO PARA AGENTES"),
        },
        _ => panic!("no hay diálogo de agentes"),
    }
}

/// Un host de una vía libre, como lo difunde el servidor (`LibreAgentes`).
fn libre(
    modo_id: i64,
    host_id: i64,
    host: &str,
    estado: EstadoLibre,
    sudo: SudoLibre,
) -> InfoLibreHost {
    InfoLibreHost {
        modo_id,
        host_id,
        host: host.to_string(),
        hasta_epoca: ahora_epoca() + 3_600,
        estado,
        preparado: true,
        aviso_fin: false,
        bloqueo: Some(Bloqueo::Setpriv),
        sudo,
        avisos: if estado == EstadoLibre::Suspendida {
            vec!["grupo docker: con vía libre puede ser root".to_string()]
        } else {
            Vec::new()
        },
        recuentos: RecuentosLibre::default(),
        agentes: vec!["claude".to_string()],
        ptrace: false,
    }
}

fn mensaje_de_la_barra(prueba: &Prueba) -> (String, bool) {
    prueba
        .app
        .mensaje
        .as_ref()
        .map(|mensaje| (mensaje.texto.clone(), mensaje.error))
        .unwrap_or_default()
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
        "MODOS · 0",
        "sin modos",
        "CONECTADOS · 0",
        // Partido en dos renglones a 80 columnas.
        "Sin clave: pulsa c para",
        "configurar un agente",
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
fn la_paleta_configura_un_agente_y_da_un_modo() {
    let mut prueba = Prueba::nueva();
    prueba.tecla_con(KeyCode::Char('p'), KeyModifiers::CONTROL);
    prueba.escribir("configurar un agente");
    assert!(prueba.texto().contains("configurar un agente"));
    prueba.tecla(KeyCode::Enter);
    assert_eq!(prueba.app.vista, Vista::Agentes);
    assert!(
        prueba.texto().contains("CONFIGURAR UN AGENTE"),
        "{}",
        prueba.texto()
    );
    assert!(prueba.app.almacen.clave_agentes().unwrap().is_some());
    prueba.tecla(KeyCode::Esc);
    prueba.tecla(KeyCode::Char('q'));
    prueba.tecla_con(KeyCode::Char('p'), KeyModifiers::CONTROL);
    prueba.escribir("dar un modo");
    prueba.tecla(KeyCode::Enter);
    assert_eq!(prueba.app.vista, Vista::Agentes);
    assert!(
        prueba.texto().contains("MODO PARA AGENTES"),
        "{}",
        prueba.texto()
    );
}

/// Ítem 88: la paleta ofrece el panel de agentes del host de la pestaña (si
/// hay una de terminal; la paleta no se abre en la Sesión, donde `Ctrl+P` va al
/// remoto) y terminar cada vía libre vigente, con sus destinos.
#[test]
fn la_paleta_ofrece_el_panel_de_agentes_y_terminar_la_via_libre() {
    let mut prueba = Prueba::con_tamano(100, 30);
    // Sin pestaña no hay panel que abrir, ni vías libres que terminar.
    prueba.tecla_con(KeyCode::Char('p'), KeyModifiers::CONTROL);
    let etiquetas = etiquetas_de_la_paleta(&prueba);
    assert!(
        !etiquetas
            .iter()
            .any(|etiqueta| etiqueta.contains("panel de agentes")
                || etiqueta.contains("terminar la vía libre")),
        "{etiquetas:?}"
    );
    prueba.tecla(KeyCode::Esc);
    // Con una pestaña de terminal y una vía libre (y un modo que no es libre).
    prueba.servidor(bienvenida(Vec::new(), vec![sesion(1, "web-01")]));
    prueba.tecla(KeyCode::F(3));
    prueba.tecla(KeyCode::Enter);
    assert_eq!(prueba.app.vista, Vista::Sesion);
    prueba.tecla_con(KeyCode::Char(']'), KeyModifiers::CONTROL);
    prueba.tecla(KeyCode::Char('q'));
    assert_ne!(prueba.app.vista, Vista::Sesion);
    let libre = prueba.dar(
        ModoAgente::Libre,
        &[
            DestinoModo::Host(prueba.sembrado.web01),
            DestinoModo::Host(prueba.sembrado.db01),
        ],
        60,
    );
    prueba.dar(
        ModoAgente::Mirar,
        &[DestinoModo::Grupo(prueba.sembrado.produccion)],
        60,
    );
    prueba.tecla_con(KeyCode::Char('p'), KeyModifiers::CONTROL);
    let etiquetas = etiquetas_de_la_paleta(&prueba);
    assert!(
        etiquetas.contains(&"panel de agentes del host (^] k)".to_string()),
        "{etiquetas:?}"
    );
    let terminar: Vec<&String> = etiquetas
        .iter()
        .filter(|etiqueta| etiqueta.starts_with("terminar la vía libre"))
        .collect();
    assert_eq!(
        terminar,
        vec!["terminar la vía libre · web-01, db-01"],
        "solo las vías libres vigentes"
    );
    let acciones: Vec<&magi::app::AccionPaleta> = prueba
        .app
        .paleta
        .as_ref()
        .expect("paleta")
        .entradas
        .iter()
        .map(|entrada| &entrada.accion)
        .collect();
    assert!(acciones
        .iter()
        .any(|accion| matches!(accion, magi::app::AccionPaleta::PanelAgentes)));
    assert!(acciones.iter().any(|accion| matches!(
        accion,
        magi::app::AccionPaleta::TerminarViaLibre(id) if *id == libre
    )));
}

/// Las etiquetas de todas las entradas de la paleta abierta.
fn etiquetas_de_la_paleta(prueba: &Prueba) -> Vec<String> {
    prueba
        .app
        .paleta
        .as_ref()
        .expect("paleta abierta")
        .entradas
        .iter()
        .map(|entrada| entrada.etiqueta.clone())
        .collect()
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
    // La primera es del host de la pestaña: su clase y `prefijo k`, que abre
    // su panel (Fase 18b, ítems 72 y 87); nunca la orden.
    let barra = prueba.barra();
    assert!(
        barra.contains("⚠ 2 peticiones · claude pide una orden en web-01 · ^] k"),
        "{barra}"
    );
    assert!(
        !barra.contains("rm -rf") && !barra.contains("reboot"),
        "{barra}"
    );
    // La de un host que no se ve en ningún panel: `prefijo a` (en la Sesión,
    // F11 va al remoto).
    let mut otra = peticion(2, "opencode", "db-01", "ejecutar", "reboot");
    otra.host_id = prueba.sembrado.db01;
    prueba.servidor(MensajeServidor::PeticionesAgente { lista: vec![otra] });
    let barra = prueba.barra();
    assert!(
        barra.contains("⚠ 1 petición de agentes · opencode en db-01 · ^] a"),
        "{barra}"
    );
    assert!(!barra.contains("reboot"), "{barra}");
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
        barra.contains("elígelo en MODOS") && !barra.contains("petición"),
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
    prueba.servidor(MensajeServidor::AgentesConectados {
        lista: vec![conectado(1, "claude", ClientePuerta::Mcp, 60, Some(5))],
    });
    prueba.evento(Evento::ServidorCaido);
    assert!(prueba.app.agentes.peticiones.is_empty());
    assert!(prueba.app.agentes.actividad.is_empty());
    assert!(prueba.app.agentes.conectados.is_empty());
    prueba.tecla(KeyCode::Char('n')); // cierra el diálogo SERVIDOR CAÍDO
    prueba.abrir_vista();
    let texto = prueba.texto();
    assert!(!texto.contains("⚠ 1 petición"), "{texto}");
    assert!(texto.contains("sin conexión con el servidor"), "{texto}");
}

// -------------------------------------------------- bloques, teclas y filtro

#[test]
fn tab_recorre_los_cuatro_bloques_en_los_dos_sentidos() {
    let mut prueba = Prueba::nueva();
    prueba.abrir_vista();
    assert_eq!(prueba.app.agentes.bloque, BloqueAgentes::Peticiones);
    for esperado in [
        BloqueAgentes::Modos,
        BloqueAgentes::Conectados,
        BloqueAgentes::Actividad,
        BloqueAgentes::Peticiones,
    ] {
        prueba.tecla(KeyCode::Tab);
        assert_eq!(prueba.app.agentes.bloque, esperado);
    }
    prueba.tecla(KeyCode::BackTab);
    assert_eq!(prueba.app.agentes.bloque, BloqueAgentes::Actividad);
    // `↵` en MODOS y CONECTADOS no hace nada.
    prueba.ir_al_bloque(BloqueAgentes::Modos);
    prueba.drenar();
    prueba.tecla(KeyCode::Enter);
    prueba.ir_al_bloque(BloqueAgentes::Conectados);
    prueba.tecla(KeyCode::Enter);
    assert!(prueba.app.dialogo.is_none());
    assert!(prueba.drenar().is_empty());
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

// ------------------------------------------------------ configurar y la clave

#[test]
fn c_sin_clave_la_crea_con_su_fichero_600_y_la_anota_con_el_prefijo() {
    let mut prueba = Prueba::nueva();
    prueba.abrir_vista();
    assert!(prueba.app.almacen.clave_agentes().unwrap().is_none());
    prueba.tecla(KeyCode::Char('c'));
    // La fila de CLAVE_AGENTES y el fichero, 600.
    let guardada = prueba
        .app
        .almacen
        .clave_agentes()
        .unwrap()
        .expect("c crea la clave");
    let ruta = magi::agentes::clave::ruta(&prueba.entorno.rutas);
    let modo = std::fs::metadata(&ruta)
        .expect("agentes.clave existe")
        .permissions()
        .mode();
    assert_eq!(modo & 0o777, 0o600, "permisos de agentes.clave: {modo:o}");
    let clave = prueba.clave_del_fichero().unwrap();
    assert_eq!(claves::hash_de(&clave), guardada.clave_hash);
    assert_eq!(guardada.clave_prefijo, clave[..12]);
    // REGISTRO: el prefijo, nunca la clave ni su hash.
    let entradas = prueba.registro("clave_agentes_creada");
    assert_eq!(entradas.len(), 1);
    assert!(entradas[0].detalle.contains(&clave[..12]));
    assert!(!entradas[0].detalle.contains(&clave[12..]));
    assert!(!entradas[0].detalle.contains(&guardada.clave_hash));
    // El diálogo enseña el prefijo y nunca la clave entera.
    let texto = prueba.texto();
    assert!(texto.contains("CONFIGURAR UN AGENTE"), "{texto}");
    assert!(texto.contains(&format!("{}…", &clave[..12])), "{texto}");
    assert!(!texto.contains(&clave[12..]), "{texto}");
    assert!(
        prueba.barra().contains("clave de agentes creada"),
        "{}",
        prueba.barra()
    );
    // Ni el estado de la ventana ni otro fichero la guardan.
    assert!(!format!("{:?}", prueba.app.agentes).contains(&clave[12..]));
    assert!(
        prueba.en_disco(&clave).is_empty(),
        "la clave está fuera de agentes.clave: {:?}",
        prueba.en_disco(&clave)
    );
    // Con el diálogo cerrado, CONECTADOS dice la clave por su prefijo.
    prueba.tecla(KeyCode::Esc);
    let texto = prueba.texto();
    assert!(texto.contains(&clave[..12]), "{texto}");
    assert!(!texto.contains("Sin clave"), "{texto}");
}

#[test]
fn c_con_clave_no_la_rehace() {
    let mut prueba = Prueba::nueva();
    let clave = prueba.sembrar_clave();
    let hash = claves::hash_de(&clave);
    prueba.abrir_vista();
    for _ in 0..2 {
        prueba.tecla(KeyCode::Char('c'));
        assert!(prueba.texto().contains("CONFIGURAR UN AGENTE"));
        prueba.tecla(KeyCode::Esc);
    }
    assert_eq!(
        prueba
            .app
            .almacen
            .clave_agentes()
            .unwrap()
            .unwrap()
            .clave_hash,
        hash
    );
    assert_eq!(prueba.clave_del_fichero().as_deref(), Some(clave.as_str()));
    // `sembrar_clave` ya la anotó: `c` no anota nada más.
    assert!(prueba.registro("clave_agentes_creada").is_empty());
    assert!(prueba.registro("clave_agentes_cambiada").is_empty());
}

#[test]
fn c_copia_el_bloque_de_cada_cliente_con_su_nombre_y_sin_la_clave() {
    let mut prueba = Prueba::nueva();
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('c'));
    let clave = prueba.clave_del_fichero().unwrap();
    let texto = prueba.texto();
    assert!(texto.contains("(•) Claude Code"), "{texto}");
    assert!(texto.contains("[ claude"), "{texto}");
    // `c` copia el bloque de Claude Code sin cerrar el diálogo.
    prueba.tecla(KeyCode::Char('c'));
    let barra = prueba.barra();
    assert!(
        barra.contains("bloque de Claude Code para «claude» copiado"),
        "{barra}"
    );
    assert!(prueba.texto().contains("CONFIGURAR UN AGENTE"));
    let Some(Dialogo::Agentes(dialogo)) = &prueba.app.dialogo else {
        panic!("el diálogo sigue abierto");
    };
    let magi::app::agentes::DialogoAgentes::Configurar(formulario) = dialogo.as_ref() else {
        panic!("es CONFIGURAR UN AGENTE");
    };
    let bloque = prueba
        .app
        .bloque_de_configuracion(formulario)
        .expect("el bloque se arma");
    assert!(bloque.contains("MAGI_AGENTE_NOMBRE=claude"), "{}", *bloque);
    if cfg!(target_os = "linux") {
        assert!(!bloque.contains("magi_ag_"), "en Linux sin la clave");
        assert!(!bloque.contains(&clave[12..]));
    }
    // Espacio: otro cliente MCP, con su nombre por defecto.
    prueba.tecla(KeyCode::Char(' '));
    let texto = prueba.texto();
    assert!(texto.contains("(•) otro cliente MCP"), "{texto}");
    assert!(texto.contains("[ agente"), "{texto}");
    prueba.tecla(KeyCode::Char('c'));
    assert!(prueba.barra().contains("genérico"), "{}", prueba.barra());
    // El nombre se escribe (en él, `c` es una letra y `↵` copia) y se
    // normaliza al usarlo.
    prueba.tecla(KeyCode::Tab);
    for _ in 0.."agente".len() {
        prueba.tecla(KeyCode::Backspace);
    }
    prueba.escribir("Claude Code");
    let texto = prueba.texto();
    assert!(texto.contains("se verá como «claude-code»"), "{texto}");
    prueba.tecla(KeyCode::Enter);
    assert!(
        prueba.barra().contains("para «claude-code» copiado"),
        "{}",
        prueba.barra()
    );
    let Some(Dialogo::Agentes(dialogo)) = &prueba.app.dialogo else {
        panic!("el diálogo sigue abierto");
    };
    let magi::app::agentes::DialogoAgentes::Configurar(formulario) = dialogo.as_ref() else {
        panic!("es CONFIGURAR UN AGENTE");
    };
    let bloque = prueba.app.bloque_de_configuracion(formulario).unwrap();
    assert!(bloque.contains("claude-code"), "{}", *bloque);
    assert!(!bloque.contains("magi_ag_"), "el genérico nunca la lleva");
    // `Esc` lo cierra.
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.app.dialogo.is_none());
}

#[test]
fn si_el_fichero_de_la_clave_no_esta_bien_la_vista_y_el_dialogo_lo_dicen() {
    let mut prueba = Prueba::con_tamano(120, 30);
    prueba.sembrar_clave();
    let ruta = magi::agentes::clave::ruta(&prueba.entorno.rutas);
    std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o644)).unwrap();
    prueba.abrir_vista();
    let texto = prueba.texto();
    assert!(texto.contains("agentes.clave tiene permisos"), "{texto}");
    assert!(texto.contains("R la rehace"), "{texto}");
    prueba.tecla(KeyCode::Char('c'));
    let texto = prueba.texto();
    assert!(texto.contains("CONFIGURAR UN AGENTE"), "{texto}");
    assert!(texto.contains("agentes.clave tiene permisos"), "{texto}");
    // `c` no la toca: la fila sigue siendo la misma y el fichero, 644.
    let modo = std::fs::metadata(&ruta).unwrap().permissions().mode();
    assert_eq!(modo & 0o777, 0o644);
    // Sin el fichero, «falta».
    prueba.tecla(KeyCode::Esc);
    std::fs::remove_file(&ruta).unwrap();
    prueba.app.recargar_agentes();
    prueba.paso();
    assert!(
        prueba.texto().contains("falta agentes.clave"),
        "{}",
        prueba.texto()
    );
}

#[test]
fn r_mayuscula_pide_confirmacion_y_rehace_la_clave_del_equipo() {
    let mut prueba = Prueba::nueva();
    let vieja = prueba.sembrar_clave();
    let hash_viejo = claves::hash_de(&vieja);
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('R'));
    let texto = prueba.texto();
    assert!(
        texto.contains("REHACER LA CLAVE") && texto.contains(&vieja[..12]),
        "{texto}"
    );
    // Cancelar no cambia nada.
    prueba.tecla(KeyCode::Char('n'));
    assert_eq!(
        prueba
            .app
            .almacen
            .clave_agentes()
            .unwrap()
            .unwrap()
            .clave_hash,
        hash_viejo
    );
    assert!(prueba.registro("clave_agentes_cambiada").is_empty());
    // Confirmar la rehace: fila y fichero nuevos.
    prueba.tecla(KeyCode::Char('R'));
    prueba.tecla(KeyCode::Char('s'));
    let nueva = prueba.clave_del_fichero().unwrap();
    assert_ne!(nueva, vieja);
    let guardada = prueba.app.almacen.clave_agentes().unwrap().unwrap();
    assert_eq!(guardada.clave_hash, claves::hash_de(&nueva));
    assert_eq!(guardada.clave_prefijo, nueva[..12]);
    let entradas = prueba.registro("clave_agentes_cambiada");
    assert_eq!(entradas.len(), 1);
    assert!(entradas[0].detalle.contains(&nueva[..12]));
    assert!(!entradas[0].detalle.contains(&nueva[12..]));
    let barra = prueba.barra();
    assert!(barra.contains("la anterior ya no vale"), "{barra}");
    // Nada de la clave nueva en pantalla, salvo su prefijo.
    let texto = prueba.texto();
    assert!(!texto.contains(&nueva[12..]), "{texto}");
    assert!(prueba.en_disco(&nueva).is_empty());
}

#[test]
fn r_mayuscula_sin_clave_no_hace_nada_y_dice_que_c_la_crea() {
    let mut prueba = Prueba::nueva();
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('R'));
    assert!(prueba.app.dialogo.is_none());
    assert!(prueba.barra().contains("c la crea"), "{}", prueba.barra());
    assert!(prueba.app.almacen.clave_agentes().unwrap().is_none());
}

// ------------------------------------------------------------- dar un modo

/// Abre MODO PARA AGENTES y lleva el foco al campo del modo (empieza en los
/// destinos).
fn abrir_modo(prueba: &mut Prueba) {
    prueba.tecla(KeyCode::Char('m'));
    assert!(
        prueba.texto().contains("MODO PARA AGENTES"),
        "{}",
        prueba.texto()
    );
}

#[test]
fn m_da_un_modo_con_su_frase_destinos_y_duracion_y_avisa_al_servidor() {
    let mut prueba = Prueba::con_tamano(100, 40);
    prueba.abrir_vista();
    prueba.drenar();
    abrir_modo(&mut prueba);
    let texto = prueba.texto();
    // Empieza por *mirar*, con su frase, y sin casilla de sensibles.
    assert!(texto.contains("(•) mirar"), "{texto}");
    assert!(texto.contains("ni lee ficheros sensibles"), "{texto}");
    assert!(!texto.contains("Sensibles"), "{texto}");
    assert!(texto.contains("(•) 8 h"), "{texto}");
    // Al modo: con aprobación (la frase cambia).
    prueba.tecla(KeyCode::BackTab);
    prueba.tecla(KeyCode::Right);
    let texto = prueba.texto();
    assert!(texto.contains("(•) con aprobación"), "{texto}");
    assert!(texto.contains("Lee sin preguntar."), "{texto}");
    assert!(!texto.contains("ni lee ficheros sensibles"), "{texto}");
    // Destinos: web-01 y el grupo produccion, buscándolos.
    prueba.tecla(KeyCode::Tab);
    prueba.escribir("web-01");
    prueba.tecla(KeyCode::Char(' '));
    for _ in 0.."web-01".len() {
        prueba.tecla(KeyCode::Backspace);
    }
    prueba.escribir("grupo");
    prueba.tecla(KeyCode::Char(' '));
    assert!(prueba.texto().contains("2 marcados"), "{}", prueba.texto());
    // Duración: 24 h.
    prueba.tecla(KeyCode::Tab);
    prueba.tecla(KeyCode::Right);
    assert!(prueba.texto().contains("(•) 24 h"), "{}", prueba.texto());
    prueba.tecla(KeyCode::Enter);
    assert!(prueba.app.dialogo.is_none(), "{}", prueba.texto());

    let modos = prueba.app.almacen.listar_modos_agentes().unwrap();
    assert_eq!(modos.len(), 1);
    let modo = &modos[0];
    assert_eq!(modo.modo, ModoAgente::ConAprobacion);
    assert_eq!(
        modo.destinos,
        vec![
            DestinoModo::Host(prueba.sembrado.web01),
            DestinoModo::Grupo(prueba.sembrado.produccion)
        ]
    );
    let minutos = minutos_hasta(&modo.caduca_en);
    assert!((23 * 60..=24 * 60).contains(&minutos), "{minutos} min");
    let entradas = prueba.registro("modo_agentes_dado");
    assert_eq!(entradas.len(), 1);
    assert!(
        entradas[0]
            .detalle
            .starts_with("con_aprobacion · web-01, grupo produccion · hasta "),
        "{}",
        entradas[0].detalle
    );
    assert_eq!(modos_cambiados(&prueba.drenar()), 1);
    // La vista lo enseña en MODOS, elegido.
    let texto = prueba.texto();
    assert!(texto.contains("MODOS · 1"), "{texto}");
    assert!(texto.contains("web-01, grupo produccion"), "{texto}");
    assert_eq!(prueba.app.agentes.bloque, BloqueAgentes::Modos);
    assert!(
        prueba.barra().contains("modo «con aprobación» dado"),
        "{}",
        prueba.barra()
    );
}

#[test]
fn m_con_la_via_libre_no_ofrece_todos_y_dura_15_60_o_240_minutos() {
    let mut prueba = Prueba::con_tamano(100, 40);
    prueba.abrir_vista();
    abrir_modo(&mut prueba);
    assert!(prueba.texto().contains("todos los hosts"));
    prueba.tecla(KeyCode::Char(' ')); // marca «todos»
    prueba.tecla(KeyCode::BackTab);
    prueba.tecla(KeyCode::Left); // de mirar a libre
    let texto = prueba.texto();
    assert!(texto.contains("(•) libre"), "{texto}");
    assert!(texto.contains("Nada pide permiso salvo sudo"), "{texto}");
    assert!(!texto.contains("todos los hosts"), "{texto}");
    assert!(texto.contains("15 min") && texto.contains("(•) 1 h") && texto.contains("4 h"));
    assert!(!texto.contains("7 días"), "{texto}");
    // «Todos» se desmarcó: sin destinos no se da nada.
    prueba.tecla(KeyCode::Enter);
    assert!(
        prueba.texto().contains("marca al menos un destino"),
        "{}",
        prueba.texto()
    );
    assert!(prueba
        .app
        .almacen
        .listar_modos_agentes()
        .unwrap()
        .is_empty());
    // Con un host, `↵` la prepara (no la da) y `Ctrl+K` la abre.
    prueba.tecla(KeyCode::Tab);
    prueba.escribir("db-01");
    prueba.tecla(KeyCode::Char(' '));
    prueba.drenar();
    prueba.tecla(KeyCode::Enter);
    let (peticion_id, hosts) = preparar_enviado(&prueba.drenar()).expect("PrepararLibre");
    assert_eq!(hosts, vec![prueba.sembrado.db01]);
    assert!(prueba
        .app
        .almacen
        .listar_modos_agentes()
        .unwrap()
        .is_empty());
    assert!(
        prueba.texto().contains("preparando 1 host"),
        "{}",
        prueba.texto()
    );
    prueba.servidor(MensajeServidor::LibrePreparado {
        peticion_id,
        hosts: vec![verde(prueba.sembrado.db01, "db-01")],
    });
    let texto = prueba.texto();
    assert!(texto.contains("PREPARADO"), "{texto}");
    assert!(
        texto.contains("sudo bloqueado (setpriv) · sudo pide contraseña"),
        "{texto}"
    );
    ctrl_k(&mut prueba);
    assert_eq!(modos_cambiados(&prueba.drenar()), 1);
    let modos = prueba.app.almacen.listar_modos_agentes().unwrap();
    assert_eq!(modos.len(), 1);
    assert_eq!(modos[0].modo, ModoAgente::Libre);
    let minutos = minutos_hasta(&modos[0].caduca_en);
    assert!((59..=60).contains(&minutos), "{minutos} min");
    // En la vista, en MODOS, con su nombre y lo que le queda.
    let texto = prueba.texto();
    let fila = texto
        .lines()
        .find(|linea| linea.contains("libre") && linea.contains("db-01"))
        .unwrap_or_else(|| panic!("la fila de la vía libre:\n{texto}"));
    assert!(fila.contains(" 1 h") || fila.contains("59 min"), "{fila}");
}

#[test]
fn m_sin_destinos_no_da_nada_y_dice_por_que() {
    let mut prueba = Prueba::nueva();
    prueba.abrir_vista();
    prueba.drenar();
    abrir_modo(&mut prueba);
    prueba.tecla(KeyCode::Enter);
    assert!(
        prueba.texto().contains("marca al menos un destino"),
        "{}",
        prueba.texto()
    );
    assert!(matches!(prueba.app.dialogo, Some(Dialogo::Agentes(_))));
    assert!(prueba
        .app
        .almacen
        .listar_modos_agentes()
        .unwrap()
        .is_empty());
    assert!(prueba.registro("modo_agentes_dado").is_empty());
    assert_eq!(modos_cambiados(&prueba.drenar()), 0);
}

#[test]
fn m_busca_destinos_cuenta_hosts_y_avisa_de_sin_agentes() {
    let mut prueba = Prueba::con_tamano(100, 40);
    prueba.abrir_vista();
    abrir_modo(&mut prueba);
    let texto = prueba.texto();
    // Los escritorios no tienen agente: no se ofrecen.
    assert!(!texto.contains("demo-escritorio"), "{texto}");
    assert!(texto.contains("grupo · 3 hosts (1 sin-agentes)"), "{texto}");
    prueba.escribir("web-02");
    let texto = prueba.texto();
    assert!(texto.contains("host · sin-agentes"), "{texto}");
    assert!(texto.contains("el agente no verá ese host"), "{texto}");
}

#[test]
fn m_enseña_el_error_del_almacen_si_el_host_ya_no_existe() {
    let mut prueba = Prueba::nueva();
    prueba.abrir_vista();
    abrir_modo(&mut prueba);
    prueba.escribir("db-01");
    prueba.tecla(KeyCode::Char(' '));
    // Otro proceso borra el host con el diálogo abierto.
    let otro = magi::almacen::abrir(&prueba.entorno.rutas.base_datos()).unwrap();
    magi::almacen::hosts::borrar(otro.conexion(), prueba.sembrado.db01).unwrap();
    prueba.tecla(KeyCode::Enter);
    assert!(matches!(prueba.app.dialogo, Some(Dialogo::Agentes(_))));
    assert!(prueba
        .app
        .almacen
        .listar_modos_agentes()
        .unwrap()
        .is_empty());
}

#[test]
fn la_duracion_marcada_es_la_de_modo_horas_y_la_de_libre_min() {
    let mut prueba = Prueba::con_tamano(100, 40);
    prueba.app.config.agentes.modo_horas = 12;
    prueba.app.config.agentes.libre_min = 240;
    prueba.abrir_vista();
    abrir_modo(&mut prueba);
    assert!(prueba.texto().contains("(•) 12 h"), "{}", prueba.texto());
    prueba.tecla(KeyCode::BackTab);
    prueba.tecla(KeyCode::Left);
    assert!(prueba.texto().contains("(•) 4 h"), "{}", prueba.texto());
}

// ------------------------------------------------------- renovar y quitar

/// Un modo vigente en web-01 (8 h) y otro caducado en el grupo (se dio hace
/// 3 h por 1 h). Devuelve los dos ids.
fn con_dos_modos(prueba: &mut Prueba) -> (i64, i64) {
    let vigente = prueba.dar(
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(prueba.sembrado.web01)],
        8 * 60,
    );
    let caducado = prueba.dar_en(
        ModoAgente::Mirar,
        &[DestinoModo::Grupo(prueba.sembrado.produccion)],
        60,
        &fecha(-3),
    );
    (vigente, caducado)
}

#[test]
fn r_renueva_un_modo_caducado_desde_ahora_con_su_duracion_y_lo_anota() {
    let mut prueba = Prueba::nueva();
    let (_, caducado) = con_dos_modos(&mut prueba);
    prueba.abrir_vista();
    let texto = prueba.texto();
    assert!(
        texto.contains("MODOS · 1"),
        "solo cuenta el vigente: {texto}"
    );
    assert!(texto.contains("caducado"), "{texto}");
    prueba.drenar();
    // A MODOS y al segundo (el caducado va detrás de los vigentes).
    prueba.ir_al_bloque(BloqueAgentes::Modos);
    prueba.tecla(KeyCode::Down);
    assert_eq!(prueba.app.agentes.cursor_modos.id, Some(caducado));
    prueba.tecla(KeyCode::Char('r'));
    let modo = prueba.modo(caducado);
    assert!(modo.renovado_en.is_some());
    assert!(modo.vigente(&magi::modelo::fecha_ahora()), "ahora vale");
    let minutos = minutos_hasta(&modo.caduca_en);
    assert!(
        (59..=60).contains(&minutos),
        "la hora con la que se dio, desde ahora: {minutos} min"
    );
    let entradas = prueba.registro("modo_agentes_renovado");
    assert_eq!(entradas.len(), 1);
    assert!(
        entradas[0]
            .detalle
            .starts_with("mirar · grupo produccion · hasta "),
        "{}",
        entradas[0].detalle
    );
    // Y dice dónde: la fila de MODOS recorta los destinos.
    assert!(
        prueba
            .barra()
            .contains("modo «mirar» renovado en grupo produccion hasta"),
        "{}",
        prueba.barra()
    );
    assert_eq!(modos_cambiados(&prueba.drenar()), 1);
}

#[test]
fn r_cuenta_desde_ahora_con_la_duracion_elegida_al_darlo() {
    let mut prueba = Prueba::nueva();
    // Un día, dado hace tres horas: le quedan 21 h.
    let id = prueba.dar_en(
        ModoAgente::Mirar,
        &[DestinoModo::Host(prueba.sembrado.web01)],
        24 * 60,
        &fecha(-3),
    );
    prueba.abrir_vista();
    prueba.ir_al_bloque(BloqueAgentes::Modos);
    prueba.tecla(KeyCode::Char('r'));
    let minutos = minutos_hasta(&prueba.modo(id).caduca_en);
    assert!((23 * 60..=24 * 60).contains(&minutos), "{minutos} min");
}

#[test]
fn una_via_libre_caducada_no_se_renueva() {
    let mut prueba = Prueba::nueva();
    let id = prueba.dar_en(
        ModoAgente::Libre,
        &[DestinoModo::Host(prueba.sembrado.web01)],
        15,
        &fecha(-1),
    );
    prueba.abrir_vista();
    prueba.drenar();
    prueba.ir_al_bloque(BloqueAgentes::Modos);
    prueba.tecla(KeyCode::Char('r'));
    assert!(
        prueba.barra().contains("da otra con m"),
        "{}",
        prueba.barra()
    );
    assert!(prueba.modo(id).renovado_en.is_none());
    assert!(prueba.registro("modo_agentes_renovado").is_empty());
    assert_eq!(modos_cambiados(&prueba.drenar()), 0);
}

#[test]
fn x_quita_el_modo_elegido_sin_confirmar_y_no_vuelve() {
    let mut prueba = Prueba::nueva();
    let (vigente, _) = con_dos_modos(&mut prueba);
    prueba.abrir_vista();
    prueba.drenar();
    prueba.ir_al_bloque(BloqueAgentes::Modos);
    assert_eq!(prueba.app.agentes.cursor_modos.id, Some(vigente));
    prueba.tecla(KeyCode::Char('x'));
    assert!(prueba.app.dialogo.is_none(), "sin confirmar");
    let modo = prueba.modo(vigente);
    assert!(modo.esta_quitado());
    assert_eq!(modo.quitado_por.as_deref(), Some("usuario"));
    let entradas = prueba.registro("modo_agentes_quitado");
    assert_eq!(entradas.len(), 1);
    assert_eq!(
        entradas[0].detalle, "con_aprobacion · web-01 · usuario",
        "modo, destinos y por qué"
    );
    assert_eq!(modos_cambiados(&prueba.drenar()), 1);
    // Un quitado no vuelve: ya no sale en la lista y no se renueva.
    assert!(prueba.app.agentes.modos.iter().all(|m| m.id != vigente));
    assert!(!prueba
        .app
        .almacen
        .renovar_modo_agentes(vigente, 60)
        .unwrap());
}

#[test]
fn r_y_x_fuera_de_modos_no_hacen_nada_y_lo_dicen() {
    let mut prueba = Prueba::nueva();
    let (vigente, _) = con_dos_modos(&mut prueba);
    prueba.servidor(MensajeServidor::PeticionesAgente {
        lista: vec![peticion(1, "claude", "web-01", "ejecutar", "df -h")],
    });
    prueba.abrir_vista();
    prueba.drenar();
    prueba.tecla(KeyCode::Char('x'));
    assert!(
        prueba.barra().contains("elígelo en MODOS"),
        "{}",
        prueba.barra()
    );
    prueba.tecla(KeyCode::Char('r'));
    let modo = prueba.modo(vigente);
    assert!(!modo.esta_quitado() && modo.renovado_en.is_none());
    assert!(prueba.drenar().is_empty());
}

#[test]
fn con_el_servidor_caido_dar_un_modo_no_manda_nada() {
    let mut prueba = Prueba::nueva();
    prueba.evento(Evento::ServidorCaido);
    prueba.tecla(KeyCode::Char('n')); // «seguir sin sesiones»
    prueba.abrir_vista();
    prueba.drenar();
    abrir_modo(&mut prueba);
    prueba.escribir("db-01");
    prueba.tecla(KeyCode::Char(' '));
    prueba.tecla(KeyCode::Enter);
    assert_eq!(prueba.app.almacen.listar_modos_agentes().unwrap().len(), 1);
    assert_eq!(
        modos_cambiados(&prueba.drenar()),
        0,
        "sin servidor no hay a quién avisar: al arrancar los lee"
    );
}

#[test]
fn con_el_tiempo_la_vista_relee_el_almacen_por_si_otro_proceso_corta() {
    let mut prueba = Prueba::nueva();
    prueba.dar(
        ModoAgente::Mirar,
        &[DestinoModo::Host(prueba.sembrado.web01)],
        8 * 60,
    );
    prueba.abrir_vista();
    assert!(prueba.texto().contains("MODOS · 1"), "{}", prueba.texto());
    // `magi agentes cortar`, desde otro proceso, quita los modos.
    let otro = magi::almacen::abrir(&prueba.entorno.rutas.base_datos()).unwrap();
    assert_eq!(otro.cortar_modos_agentes().unwrap().modos, 1);
    assert!(
        prueba.texto().contains("MODOS · 1"),
        "aún no se ha enterado"
    );
    prueba.evento(Evento::Tick);
    let texto = prueba.texto();
    assert!(texto.contains("MODOS · 0"), "{texto}");
    assert!(texto.contains("sin modos"), "{texto}");
}
/// Dos grupos cuyos nombres solo difieren al final, con *mirar* en cada uno
/// (por 8 h, desde ahora). Devuelve los dos modos.
fn modos_en_grupos_parecidos(prueba: &mut Prueba) -> (i64, i64) {
    let conexion = prueba.app.almacen.conexion();
    let occidental =
        magi::almacen::grupos::crear(conexion, "produccion-europa-occidental").unwrap();
    let oriental = magi::almacen::grupos::crear(conexion, "produccion-europa-oriental").unwrap();
    prueba.app.recargar_inventario().unwrap();
    (
        prueba.dar(ModoAgente::Mirar, &[DestinoModo::Grupo(occidental)], 8 * 60),
        prueba.dar(ModoAgente::Mirar, &[DestinoModo::Grupo(oriental)], 8 * 60),
    )
}

/// Regresión (revisión del Sprint 1, interfaz[2]): la fila de MODOS recorta los
/// destinos («grupo producci…») y dos modos en grupos que solo difieren al final
/// salían iguales, con `r` (que amplía el acceso) y `x` actuando sobre uno sin
/// poder leer cuál. Ahora, con el foco en MODOS, una línea fija bajo la lista
/// dice el modo elegido entero, y `r` y `x` dicen a qué destinos afectan.
#[test]
fn con_el_foco_en_modos_se_lee_entero_el_modo_elegido() {
    for (cols, filas) in [(40, 12), (80, 24)] {
        let mut prueba = Prueba::con_tamano(cols, filas);
        let (occidental, oriental) = modos_en_grupos_parecidos(&mut prueba);
        prueba.abrir_vista();
        let contexto = format!("{cols}x{filas}");
        if cols >= 80 {
            // Con el foco en otro bloque no hay línea: solo filas recortadas
            // («grupo produccion-europa-occid…»; si la caducidad cae en otro
            // día, la hora lleva la fecha y el recorte es más corto:
            // «produccion-europa…»).
            let texto = prueba.texto();
            assert!(texto.contains("produccion-europa"), "{contexto}:\n{texto}");
            assert!(
                !texto.contains("produccion-europa-occidental")
                    && !texto.contains("produccion-europa-oriental"),
                "{contexto}:\n{texto}"
            );
        }
        prueba.ir_al_bloque(BloqueAgentes::Modos);
        assert_eq!(prueba.app.agentes.cursor_modos.id, Some(occidental));
        let texto = prueba.texto();
        assert!(
            texto.contains("produccion-europa-occidental"),
            "{contexto}:\n{texto}"
        );
        assert!(!texto.contains("produccion-europa-oriental"), "{contexto}");
        prueba.tecla(KeyCode::Down);
        assert_eq!(prueba.app.agentes.cursor_modos.id, Some(oriental));
        let texto = prueba.texto();
        assert!(
            texto.contains("produccion-europa-oriental"),
            "{contexto}:\n{texto}"
        );
        assert!(
            !texto.contains("produccion-europa-occidental"),
            "{contexto}"
        );
        // `r` y `x` dicen a qué destinos afectan.
        prueba.tecla(KeyCode::Char('r'));
        let (mensaje, _) = mensaje_de_la_barra(&prueba);
        assert!(
            mensaje.contains("renovado en grupo produccion-europa-oriental"),
            "{mensaje}"
        );
        prueba.tecla(KeyCode::Char('x'));
        let (mensaje, _) = mensaje_de_la_barra(&prueba);
        assert!(
            mensaje.contains("quitado en grupo produccion-europa-oriental"),
            "{mensaje}"
        );
        assert!(prueba.modo(oriental).esta_quitado());
        assert!(!prueba.modo(occidental).esta_quitado());
    }
}

/// Regresión (revisión del Sprint 1, interfaz[6]): borrar un host o un grupo,
/// o cambiar el grupo o las etiquetas de un host, cambia a qué hosts llega un
/// modo sin tocar MODOS_AGENTES, y la ventana no avisaba al servidor (relee
/// cada 30 s). Ahora la recarga del inventario manda `ModosCambiados` si cambió
/// lo que decide la cobertura, solo entonces y solo con el servidor vivo.
#[test]
fn cambiar_lo_que_cubre_un_modo_en_el_inventario_avisa_al_servidor() {
    let mut prueba = Prueba::nueva();
    prueba.drenar();
    // Releer sin cambios no avisa.
    prueba.app.recargar_inventario().unwrap();
    assert_eq!(modos_cambiados(&prueba.drenar()), 0);
    // Borrar un host desde Hosts (x y confirmar).
    prueba.tecla(KeyCode::F(2));
    prueba.app.seleccionar_host_id(prueba.sembrado.db01);
    prueba.tecla(KeyCode::Char('x'));
    prueba.tecla(KeyCode::Char('s'));
    assert!(prueba
        .app
        .hosts
        .iter()
        .all(|host| host.id != prueba.sembrado.db01));
    assert_eq!(modos_cambiados(&prueba.drenar()), 1);
    // Renombrar un grupo no cambia a quién cubre nada.
    prueba.app.seleccionar_host_id(prueba.sembrado.web01);
    prueba.tecla(KeyCode::Char('g'));
    prueba.tecla(KeyCode::Down);
    prueba.tecla(KeyCode::Enter);
    prueba.escribir("-nuevo");
    prueba.tecla(KeyCode::Enter);
    assert!(prueba
        .app
        .grupos
        .iter()
        .any(|grupo| grupo.nombre == "produccion-nuevo"));
    assert_eq!(modos_cambiados(&prueba.drenar()), 0);
    // Sacar un host de su grupo (escrito por otra vía y releído).
    prueba
        .app
        .almacen
        .mover_host_a_grupo(prueba.sembrado.web01, None)
        .unwrap();
    prueba.app.recargar_inventario().unwrap();
    assert_eq!(modos_cambiados(&prueba.drenar()), 1);
    // Borrar el grupo (sus hosts pasan a «sin grupo»).
    prueba.app.seleccionar_host_id(prueba.sembrado.web02);
    prueba.tecla(KeyCode::Char('g'));
    for _ in 0..3 {
        prueba.tecla(KeyCode::Down);
    }
    prueba.tecla(KeyCode::Enter);
    prueba.tecla(KeyCode::Char('s'));
    assert!(prueba.app.grupos.is_empty(), "{}", prueba.texto());
    assert_eq!(modos_cambiados(&prueba.drenar()), 1);
    // Con el servidor caído no hay a quién avisar.
    prueba.evento(Evento::ServidorCaido);
    prueba.tecla(KeyCode::Char('n'));
    prueba.drenar();
    prueba.tecla(KeyCode::F(2));
    prueba.app.seleccionar_host_id(prueba.sembrado.web02);
    prueba.tecla(KeyCode::Char('x'));
    prueba.tecla(KeyCode::Char('s'));
    assert!(prueba
        .app
        .hosts
        .iter()
        .all(|host| host.id != prueba.sembrado.web02));
    assert_eq!(modos_cambiados(&prueba.drenar()), 0);
}

/// Regresión (hallazgo 30 de la revisión del Sprint 2 de la 18b): las
/// verificaciones previas se guardan aparte de los hosts y la huella de
/// cobertura no las contaba, así que un host que las ganaba (y con ellas deja
/// de poder ir por la vía libre, §7.8) no avisaba al servidor con
/// `ModosCambiados`: la vía seguía abierta hasta su relectura. Ahora sí, al
/// guardarlas y al quitarlas.
#[test]
fn guardar_o_quitar_verificaciones_previas_avisa_al_servidor() {
    let mut prueba = Prueba::nueva();
    let web = prueba.sembrado.web01;
    prueba.drenar();
    prueba.app.recargar_inventario().unwrap();
    assert_eq!(modos_cambiados(&prueba.drenar()), 0);
    let guardar = |prueba: &mut Prueba, datos: &DatosVerificaciones| {
        prueba
            .app
            .almacen
            .guardar_verificaciones(web, datos)
            .expect("verificaciones");
        // Lo que hace la ficha al guardar: releer el inventario.
        prueba.app.recargar_inventario().unwrap();
    };
    let activas = DatosVerificaciones {
        salud: true,
        ..DatosVerificaciones::default()
    };
    guardar(&mut prueba, &activas);
    assert_eq!(
        modos_cambiados(&prueba.drenar()),
        1,
        "ganar verificaciones no avisó"
    );
    // Releer sin cambios no avisa otra vez.
    prueba.app.recargar_inventario().unwrap();
    assert_eq!(modos_cambiados(&prueba.drenar()), 0);
    // Cambiar cuáles (siguen activas) no cambia en qué hosts entra la vía.
    guardar(
        &mut prueba,
        &DatosVerificaciones {
            tests: true,
            tests_comando: Some("true".to_string()),
            ..activas.clone()
        },
    );
    assert_eq!(modos_cambiados(&prueba.drenar()), 0);
    // Desmarcadas todas es como quitarlas: vuelve a avisar.
    guardar(&mut prueba, &DatosVerificaciones::default());
    assert_eq!(
        modos_cambiados(&prueba.drenar()),
        1,
        "quitar verificaciones no avisó"
    );
}

// ---------------------------------------------------------------- X: cortar

#[test]
fn x_mayuscula_lo_corta_todo_sin_confirmar_y_manda_cortar_al_servidor() {
    let mut prueba = Prueba::nueva();
    let (vigente, caducado) = con_dos_modos(&mut prueba);
    let libre = prueba.dar(
        ModoAgente::Libre,
        &[DestinoModo::Host(prueba.sembrado.db01)],
        15,
    );
    prueba.abrir_vista();
    prueba.drenar();
    prueba.tecla(KeyCode::Char('X'));
    assert!(
        prueba.app.dialogo.is_none(),
        "X no pide confirmación (D482)"
    );
    // Quita los vigentes (también la vía libre); el caducado no se toca.
    for (id, quitado) in [(vigente, true), (libre, true), (caducado, false)] {
        let modo = prueba.modo(id);
        assert_eq!(modo.esta_quitado(), quitado, "modo {id}");
        if quitado {
            assert_eq!(modo.quitado_por.as_deref(), Some(QUITADO_POR_CORTE));
        }
    }
    assert!(prueba
        .app
        .almacen
        .modos_vigentes_agentes()
        .unwrap()
        .is_empty());
    // Y manda `CortarAgentes` y `ModosCambiados` al servidor.
    let enviados = prueba.drenar();
    let cortar = corte_enviado(&enviados).expect("CortarAgentes");
    assert_eq!(
        enviados
            .iter()
            .filter(|m| matches!(m, MensajeCliente::CortarAgentes { .. }))
            .count(),
        1,
        "{enviados:?}"
    );
    assert_eq!(modos_cambiados(&enviados), 1, "{enviados:?}");
    // Aún no se anota: falta lo que diga el servidor.
    assert!(prueba.registro("agentes_cortados").is_empty());
    prueba.servidor(MensajeServidor::AgentesCortados {
        peticion_id: cortar,
        pendientes: 2,
        en_curso: 1,
        libres: 0,
    });
    assert!(
        prueba
            .barra()
            .contains("Cortado: 2 modos (1 vía libre), 2 pendientes, 1 en curso"),
        "{}",
        prueba.barra()
    );
    let entradas = prueba.registro("agentes_cortados");
    assert_eq!(entradas.len(), 1);
    assert!(
        entradas[0]
            .detalle
            .contains("2 modos quitados (1 vía libre)"),
        "{}",
        entradas[0].detalle
    );
    assert!(entradas[0].detalle.contains("2 pendientes"));
    assert!(entradas[0].detalle.contains("1 en curso"));
    // Una respuesta repetida o de otro no se anota dos veces.
    prueba.servidor(MensajeServidor::AgentesCortados {
        peticion_id: cortar,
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

/// Las filas de `modo_agentes_quitado`, ordenadas.
fn quitados_en_registro(prueba: &Prueba) -> Vec<String> {
    let mut detalles: Vec<String> = prueba
        .registro("modo_agentes_quitado")
        .into_iter()
        .map(|entrada| entrada.detalle)
        .collect();
    detalles.sort();
    detalles
}

/// Regresión (revisión del Sprint 1, interfaz[3]; informe §3): `X` solo anotaba
/// `agentes_cortados` («2 modos quitados»), y REGISTRO no decía qué acceso
/// tenía el agente hasta el corte. Ahora anota además un
/// `modo_agentes_quitado` por modo, con sus destinos y «corte», en cuanto está
/// quitado (con el servidor vivo o caído); el caducado no se toca ni se anota.
#[test]
fn x_mayuscula_anota_cada_modo_quitado_con_sus_destinos_y_corte() {
    for con_servidor in [true, false] {
        let mut prueba = Prueba::nueva();
        con_dos_modos(&mut prueba);
        prueba.dar(
            ModoAgente::Libre,
            &[
                DestinoModo::Host(prueba.sembrado.db01),
                DestinoModo::Etiqueta("staging".to_string()),
            ],
            15,
        );
        if !con_servidor {
            prueba.evento(Evento::ServidorCaido);
            prueba.tecla(KeyCode::Char('n')); // «seguir sin sesiones»
        }
        prueba.abrir_vista();
        prueba.tecla(KeyCode::Char('X'));
        assert_eq!(
            quitados_en_registro(&prueba),
            [
                "con_aprobacion · web-01 · corte".to_string(),
                "libre · db-01, etiqueta staging · corte".to_string(),
            ],
            "con servidor: {con_servidor}"
        );
    }
}

#[test]
fn x_mayuscula_funciona_desde_cualquier_bloque_y_sin_nada_que_cortar() {
    let mut prueba = Prueba::nueva();
    prueba.abrir_vista();
    prueba.ir_al_bloque(BloqueAgentes::Actividad);
    prueba.drenar();
    prueba.tecla(KeyCode::Char('X'));
    let enviados = prueba.drenar();
    let cortar =
        corte_enviado(&enviados).expect("también se corta lo pendiente aunque no haya modos");
    assert_eq!(modos_cambiados(&enviados), 0, "no se quitó ningún modo");
    prueba.servidor(MensajeServidor::AgentesCortados {
        peticion_id: cortar,
        pendientes: 0,
        en_curso: 0,
        libres: 0,
    });
    assert!(
        prueba
            .barra()
            .contains("Cortado: 0 modos, 0 pendientes, 0 en curso"),
        "{}",
        prueba.barra()
    );
}

#[test]
fn x_mayuscula_con_el_servidor_caido_quita_los_modos_igual() {
    let mut prueba = Prueba::nueva();
    let (vigente, _) = con_dos_modos(&mut prueba);
    prueba.evento(Evento::ServidorCaido);
    prueba.tecla(KeyCode::Char('n')); // «seguir sin sesiones»
    prueba.abrir_vista();
    prueba.drenar();
    prueba.tecla(KeyCode::Char('X'));
    assert_eq!(
        prueba.modo(vigente).quitado_por.as_deref(),
        Some(QUITADO_POR_CORTE)
    );
    let enviados = prueba.drenar();
    assert!(
        corte_enviado(&enviados).is_none(),
        "sin servidor no se manda nada"
    );
    assert_eq!(modos_cambiados(&enviados), 0);
    // Se anota ya, con lo que hubo: no hay respuesta que esperar.
    let entradas = prueba.registro("agentes_cortados");
    assert_eq!(entradas.len(), 1);
    assert!(
        entradas[0].detalle.contains("1 modo quitado"),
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
fn si_el_servidor_cae_con_un_corte_en_vuelo_los_modos_quitados_se_anotan() {
    let mut prueba = Prueba::nueva();
    con_dos_modos(&mut prueba);
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('X'));
    assert!(prueba.registro("agentes_cortados").is_empty());
    prueba.evento(Evento::ServidorCaido);
    let entradas = prueba.registro("agentes_cortados");
    assert_eq!(entradas.len(), 1);
    assert!(entradas[0].detalle.contains("sin respuesta del servidor"));
}

#[test]
fn un_error_del_servidor_al_cortar_no_pierde_la_nota_de_los_modos() {
    let mut prueba = Prueba::nueva();
    con_dos_modos(&mut prueba);
    prueba.abrir_vista();
    prueba.drenar();
    prueba.tecla(KeyCode::Char('X'));
    let id = corte_enviado(&prueba.drenar()).unwrap();
    prueba.servidor(MensajeServidor::Error {
        mensaje: "las peticiones de agente aún no están disponibles".to_string(),
        peticion_id: Some(id),
    });
    let entradas = prueba.registro("agentes_cortados");
    assert_eq!(entradas.len(), 1);
    assert!(entradas[0].detalle.contains("1 modo quitado"));
    assert!(entradas[0].detalle.contains("no pudo cortar"));
    assert_eq!(
        entradas[0].resultado,
        magi::modelo::ResultadoRegistro::Error
    );
}

/// Hace fallar toda escritura en MODOS_AGENTES, como un disco lleno o una base
/// ocupada: `X` no puede quitar nada.
fn romper_la_base_de_modos(prueba: &Prueba) {
    prueba
        .app
        .almacen
        .conexion()
        .execute_batch(
            "CREATE TRIGGER prueba_disco_lleno BEFORE UPDATE ON MODOS_AGENTES \
             BEGIN SELECT RAISE(ABORT, 'disco lleno'); END;",
        )
        .expect("trigger de prueba");
}

#[test]
fn x_con_la_base_rota_no_dice_que_quito_los_modos_y_lo_anota_como_error() {
    let mut prueba = Prueba::nueva();
    let (vigente, _) = con_dos_modos(&mut prueba);
    romper_la_base_de_modos(&prueba);
    prueba.abrir_vista();
    prueba.drenar();
    prueba.tecla(KeyCode::Char('X'));
    // Los modos siguen vigentes: el agente conserva el acceso.
    assert_eq!(
        prueba.app.almacen.modos_vigentes_agentes().unwrap().len(),
        1
    );
    // El error no se pisa con «cortando…»: se queda, en rojo.
    let (texto, error) = mensaje_de_la_barra(&prueba);
    assert!(texto.contains("NO se quitaron los modos"), "{texto}");
    assert!(texto.contains("disco lleno"), "{texto}");
    assert!(error, "en rojo: {texto}");
    // Aun así corta lo pendiente: el freno de emergencia intenta todo.
    let enviados = prueba.drenar();
    let cortar = corte_enviado(&enviados).expect("también se manda cortar al servidor");
    assert_eq!(modos_cambiados(&enviados), 0);
    assert!(prueba.registro("agentes_cortados").is_empty());
    prueba.servidor(MensajeServidor::AgentesCortados {
        peticion_id: cortar,
        pendientes: 1,
        en_curso: 0,
        libres: 0,
    });
    // Ni la respuesta del servidor lo da por bueno.
    let (texto, error) = mensaje_de_la_barra(&prueba);
    assert!(texto.contains("NO se quitaron los modos"), "{texto}");
    assert!(texto.contains("1 pendiente"), "{texto}");
    assert!(error, "{texto}");
    assert!(!texto.starts_with("Cortado"), "{texto}");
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
            .contains("no se pudieron quitar los modos"),
        "{}",
        entradas[0].detalle
    );
    assert!(entradas[0].detalle.contains("disco lleno"));
    assert!(!prueba.modo(vigente).esta_quitado());
}

#[test]
fn x_con_la_base_rota_y_sin_servidor_lo_dice_y_lo_anota_como_error() {
    let mut prueba = Prueba::nueva();
    con_dos_modos(&mut prueba);
    romper_la_base_de_modos(&prueba);
    prueba.evento(Evento::ServidorCaido);
    prueba.tecla(KeyCode::Char('n')); // «seguir sin sesiones»
    prueba.abrir_vista();
    prueba.drenar();
    prueba.tecla(KeyCode::Char('X'));
    let (texto, error) = mensaje_de_la_barra(&prueba);
    assert!(texto.contains("NO se quitaron los modos"), "{texto}");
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
    con_dos_modos(&mut prueba);
    romper_la_base_de_modos(&prueba);
    prueba.abrir_vista();
    prueba.drenar();
    prueba.tecla(KeyCode::Char('X'));
    let id = corte_enviado(&prueba.drenar()).unwrap();
    prueba.servidor(MensajeServidor::Error {
        mensaje: "no se pudo cortar".to_string(),
        peticion_id: Some(id),
    });
    let (texto, error) = mensaje_de_la_barra(&prueba);
    assert!(texto.contains("NO se quitaron los modos"), "{texto}");
    assert!(error);
    let entradas = prueba.registro("agentes_cortados");
    assert_eq!(entradas.len(), 1);
    assert_eq!(
        entradas[0].resultado,
        magi::modelo::ResultadoRegistro::Error
    );
    assert!(entradas[0].detalle.contains("disco lleno"));

    // El servidor cae con el corte en vuelo.
    let mut prueba = Prueba::nueva();
    con_dos_modos(&mut prueba);
    romper_la_base_de_modos(&prueba);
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

// ------------------------------------------------------------- conectados

#[test]
fn conectados_enseña_nombre_cliente_desde_cuando_y_ultima_llamada() {
    let mut prueba = Prueba::con_tamano(120, 30);
    prueba.sembrar_clave();
    prueba.servidor(MensajeServidor::AgentesConectados {
        lista: vec![
            conectado(2, "claude-code", ClientePuerta::Mcp, 600, Some(5)),
            conectado(3, "cli", ClientePuerta::Cli, 30, None),
        ],
    });
    assert_eq!(prueba.app.agentes.conectados.len(), 2);
    prueba.abrir_vista();
    let texto = prueba.texto();
    for esperado in [
        "CONECTADOS · 2",
        "claude-code",
        "mcp",
        "desde ",
        "hace 5 s",
        "sin llamadas",
    ] {
        assert!(texto.contains(esperado), "falta «{esperado}»:\n{texto}");
    }
    // La lista nueva sustituye a la anterior (lista completa, T27).
    prueba.servidor(MensajeServidor::AgentesConectados {
        lista: vec![conectado(3, "cli", ClientePuerta::Cli, 30, Some(1))],
    });
    let texto = prueba.texto();
    assert!(texto.contains("CONECTADOS · 1"), "{texto}");
    assert!(!texto.contains("claude-code"), "{texto}");
    // Una `Bienvenida` nueva la vacía hasta que llegue la suya.
    prueba.servidor(bienvenida(Vec::new(), Vec::new()));
    assert!(prueba.app.agentes.conectados.is_empty());
    assert!(prueba.texto().contains("ningún agente conectado"));
}

#[test]
fn conectados_sin_clave_dice_que_c_configura_un_agente() {
    let mut prueba = Prueba::nueva();
    prueba.abrir_vista();
    prueba.ir_al_bloque(BloqueAgentes::Conectados);
    assert!(
        prueba.texto().contains("Sin clave: pulsa c"),
        "{}",
        prueba.texto()
    );
    prueba.tecla(KeyCode::Char('c'));
    prueba.tecla(KeyCode::Esc);
    assert!(!prueba.texto().contains("Sin clave"), "{}", prueba.texto());
}

#[test]
fn lo_hecho_por_la_via_libre_sale_marcado_en_la_actividad() {
    let mut prueba = Prueba::con_tamano(120, 30);
    let mut libre = actividad(
        1,
        ahora_epoca(),
        "claude",
        "web-01",
        "ejecutar",
        "systemctl status nginx",
        EstadoPeticion::Hecha,
        "0",
    );
    libre.libre = true;
    prueba.servidor(MensajeServidor::ActividadAgentes { lista: vec![libre] });
    prueba.abrir_vista();
    let fila = prueba
        .texto()
        .lines()
        .find(|linea| linea.contains("systemctl status nginx"))
        .map(str::to_string)
        .expect("la fila");
    assert!(fila.contains("libre"), "{fila}");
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
    prueba.servidor(MensajeServidor::AgentesConectados {
        lista: vec![conectado(
            1,
            "cla\u{1b}[2Jude\u{202e}",
            ClientePuerta::Mcp,
            10,
            Some(1),
        )],
    });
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
    let conectados: Vec<InfoAgenteConectado> = (0..5000)
        .map(|n| conectado(n, "claude", ClientePuerta::Mcp, 10, None))
        .collect();
    prueba.servidor(MensajeServidor::AgentesConectados { lista: conectados });
    assert!(prueba.app.agentes.conectados.len() <= 256);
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
    prueba.sembrar_clave();
    prueba.dar(
        ModoAgente::Mirar,
        &[DestinoModo::Host(prueba.sembrado.web01)],
        8 * 60,
    );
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
        !texto.contains("ACTIVIDAD") && !texto.contains("MODOS · "),
        "{texto}"
    );
    assert!(
        texto.contains("⇥ 1/4"),
        "dice en cuál de los cuatro está:\n{texto}"
    );
    prueba.tecla(KeyCode::Tab);
    let texto = prueba.texto();
    assert!(
        texto.contains("MODOS · 1") && !texto.contains("PETICIONES"),
        "{texto}"
    );
    assert!(texto.contains("⇥ 2/4"), "{texto}");
    assert!(
        prueba.barra().contains("⚠ 1"),
        "la barra sigue: {}",
        prueba.barra()
    );
    prueba.tecla(KeyCode::Tab);
    assert!(prueba.texto().contains("CONECTADOS"));
    prueba.tecla(KeyCode::Tab);
    assert!(prueba.texto().contains("ACTIVIDAD"));
}

#[test]
fn a_80_columnas_o_mas_se_ven_los_cuatro_bloques_a_la_vez() {
    for (cols, filas) in [(80, 24), (200, 60), (80, 12)] {
        let mut prueba = Prueba::con_tamano(cols, filas);
        prueba.dar(
            ModoAgente::Mirar,
            &[DestinoModo::Host(prueba.sembrado.web01)],
            8 * 60,
        );
        prueba.abrir_vista();
        let texto = prueba.texto();
        for esperado in ["PETICIONES", "MODOS · 1", "CONECTADOS", "ACTIVIDAD"] {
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
    prueba.dar(
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(prueba.sembrado.web01)],
        8 * 60,
    );
    prueba.servidor(MensajeServidor::PeticionesAgente {
        lista: vec![peticion(1, "claude", "web-01", "ejecutar", "df -h")],
    });
    prueba.servidor(MensajeServidor::AgentesConectados {
        lista: vec![conectado(1, "claude", ClientePuerta::Mcp, 60, Some(5))],
    });
    prueba.abrir_vista();
    let tamanos = [
        (40, 12),
        (30, 10),
        (20, 5),
        (200, 60),
        (60, 14),
        (10, 3),
        (80, 24),
    ];
    for (cols, filas) in tamanos {
        prueba.redimensionar(cols, filas);
    }
    for tecla in ['m', 'c'] {
        prueba.tecla(KeyCode::Char(tecla));
        assert!(prueba.app.dialogo.is_some());
        for (cols, filas) in tamanos {
            prueba.redimensionar(cols, filas);
        }
        prueba.tecla(KeyCode::Esc);
        assert!(prueba.app.dialogo.is_none());
    }
}

#[test]
fn en_ascii_la_vista_y_sus_dialogos_no_pintan_ningun_glifo_fuera_de_ascii() {
    let mut tema = Tema::respaldo();
    tema.ascii = true;
    tema.glifos = magi::tema::Glifos::ascii();
    let mut prueba = Prueba::con_tema(100, 30, tema);
    prueba.sembrar_clave();
    prueba.dar(
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(prueba.sembrado.web01)],
        8 * 60,
    );
    prueba.dar(
        ModoAgente::Libre,
        &[DestinoModo::Grupo(prueba.sembrado.produccion)],
        60,
    );
    prueba.servidor(MensajeServidor::PeticionesAgente {
        lista: vec![peticion(1, "claude", "web-01", "ejecutar", "df -h")],
    });
    prueba.servidor(MensajeServidor::AgentesConectados {
        lista: vec![conectado(1, "claude", ClientePuerta::Mcp, 60, Some(5))],
    });
    let mut libre = actividad(
        3,
        ahora_epoca(),
        "claude",
        "web-01",
        "ejecutar",
        "y",
        EstadoPeticion::EnCurso,
        "",
    );
    libre.libre = true;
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
            libre,
        ],
    });
    prueba.abrir_vista();
    // Solo letras (con o sin tilde) y ASCII: ningún glifo Unicode.
    let solo_ascii = |texto: &str| texto.chars().all(|c| c.is_ascii() || c.is_alphabetic());
    let texto = prueba.texto();
    assert!(solo_ascii(&texto), "glifos fuera de ASCII:\n{texto}");
    assert!(texto.contains("! 1 petición de agentes"), "{texto}");
    // La vía libre se dice con su palabra, no solo con el color.
    assert!(texto.contains("libre"), "{texto}");
    for tecla in ['m', 'c'] {
        prueba.tecla(KeyCode::Char(tecla));
        assert!(solo_ascii(&prueba.texto()), "{}", prueba.texto());
        prueba.tecla(KeyCode::Esc);
    }
}

// ------------------------------------------------------- la vía libre (S2)

#[test]
fn ctrl_k_abre_la_via_libre_en_lo_marcado_y_detras_acepta_los_rojos_marcados() {
    let mut prueba = Prueba::con_tamano(100, 40);
    prueba.abrir_vista();
    let (peticion_id, hosts) = preparar_libre(&mut prueba, &["grupo"]);
    // web-02 lleva sin-agentes: ni se prepara. Por nombre: db-01 y web-01.
    let (db01, web01) = (prueba.sembrado.db01, prueba.sembrado.web01);
    assert_eq!(hosts, vec![db01, web01]);
    assert!(
        (RANGO_LIBRE..RANGO_LIBRE + (1 << 47)).contains(&peticion_id),
        "{peticion_id}"
    );
    prueba.servidor(MensajeServidor::LibrePreparado {
        peticion_id,
        hosts: vec![verde(db01, "db-01"), rojo_docker(web01, "web-01")],
    });
    let texto = prueba.texto();
    let fila_roja = texto
        .lines()
        .find(|linea| linea.contains("web-01") && linea.contains("docker"))
        .unwrap_or_else(|| panic!("la fila roja:\n{texto}"));
    assert!(
        fila_roja.contains("[ ]"),
        "los rojos, sin marcar: {fila_roja}"
    );
    assert!(
        fila_roja.contains("grupo docker: con vía libre puede ser root"),
        "{fila_roja}"
    );
    assert!(
        texto.contains("Un host en rojo sin marcar queda suspendido"),
        "{texto}"
    );
    // `↵` lo prepararía otra vez; marcar el rojo (el foco ya está en PREPARADO).
    prueba.tecla(KeyCode::Down);
    prueba.tecla(KeyCode::Char(' '));
    prueba.drenar();
    ctrl_k(&mut prueba);
    let enviados = prueba.drenar();
    // Primero que relea los modos y, detrás, la aceptación del rojo.
    let modos = enviados
        .iter()
        .position(|mensaje| matches!(mensaje, MensajeCliente::ModosCambiados))
        .expect("ModosCambiados");
    let aceptacion = enviados
        .iter()
        .position(|mensaje| matches!(mensaje, MensajeCliente::AceptarLibre { .. }))
        .expect("AceptarLibre");
    assert!(modos < aceptacion, "{enviados:?}");
    let aceptados = aceptados(&enviados);
    assert_eq!(aceptados.len(), 1);
    assert_eq!(aceptados[0].1, web01);
    let dados = prueba.app.almacen.listar_modos_agentes().unwrap();
    assert_eq!(dados.len(), 1);
    assert_eq!(dados[0].modo, ModoAgente::Libre);
    assert_eq!(
        dados[0].destinos,
        vec![DestinoModo::Grupo(prueba.sembrado.produccion)]
    );
    let entradas = prueba.registro("modo_agentes_dado");
    assert_eq!(entradas.len(), 1);
    assert!(
        entradas[0]
            .detalle
            .starts_with("libre · grupo produccion · hasta "),
        "{}",
        entradas[0].detalle
    );
    assert!(prueba.app.dialogo.is_none());
    let (barra, error) = mensaje_de_la_barra(&prueba);
    assert!(!error);
    assert!(
        barra.contains("vía libre abierta en grupo produccion"),
        "{barra}"
    );
    assert!(barra.contains("aceptando en rojo: web-01"), "{barra}");
    // Contesta el servidor: se dice. Una respuesta repetida o de otro host no.
    prueba.servidor(MensajeServidor::LibreAceptada {
        peticion_id: aceptados[0].0,
        host_id: web01,
    });
    assert!(
        mensaje_de_la_barra(&prueba)
            .0
            .contains("vía libre aceptada en web-01"),
        "{}",
        prueba.barra()
    );
    prueba.app.mensaje = None;
    prueba.servidor(MensajeServidor::LibreAceptada {
        peticion_id: aceptados[0].0,
        host_id: web01,
    });
    assert!(prueba.app.mensaje.is_none());
}

#[test]
fn un_host_propio_desmarcado_sale_de_los_destinos_y_un_rojo_sin_marcar_se_queda() {
    let mut prueba = Prueba::con_tamano(100, 40);
    prueba.abrir_vista();
    let (peticion_id, hosts) = preparar_libre(&mut prueba, &["db-01", "web-01"]);
    let (db01, web01) = (prueba.sembrado.db01, prueba.sembrado.web01);
    assert_eq!(hosts, vec![db01, web01]);
    prueba.servidor(MensajeServidor::LibrePreparado {
        peticion_id,
        hosts: vec![verde(db01, "db-01"), rojo_docker(web01, "web-01")],
    });
    // Desmarca db-01 (verde y solo por sí mismo) y deja el rojo sin marcar.
    prueba.tecla(KeyCode::Char(' '));
    prueba.drenar();
    ctrl_k(&mut prueba);
    let enviados = prueba.drenar();
    assert!(
        aceptados(&enviados).is_empty(),
        "el rojo sin marcar no se acepta"
    );
    let dados = prueba.app.almacen.listar_modos_agentes().unwrap();
    assert_eq!(dados.len(), 1);
    // web-01 se queda (suspendido); db-01 sale.
    assert_eq!(dados[0].destinos, vec![DestinoModo::Host(web01)]);
}

/// Decisión de Hector del 19 dic 2026 («rojo sin marcar»): un host con
/// bloqueo y con sudo que puede ir sin contraseña (NOPASSWD, requiretty, sin
/// respuesta a tiempo o una respuesta que MAGI no entiende) sale en rojo y sin
/// marcar, con el aviso de que la vía libre puede ser root, y `Ctrl+K` no lo
/// acepta: queda suspendido. Antes salía en amarillo y marcado.
#[test]
fn un_host_con_bloqueo_y_sudo_que_puede_ir_sin_contrasena_sale_rojo_y_sin_marcar() {
    for (bloqueo, sudo) in [
        (Bloqueo::Setpriv, SudoPreparado::SinClave),
        (Bloqueo::Python3, SudoPreparado::NecesitaTty),
        (Bloqueo::Setpriv, SudoPreparado::Plazo),
        (Bloqueo::Python3, SudoPreparado::Desconocido),
    ] {
        let contexto = format!("{bloqueo:?} y {sudo:?}");
        let mut prueba = Prueba::con_tamano(120, 40);
        prueba.abrir_vista();
        let (peticion_id, hosts) = preparar_libre(&mut prueba, &["grupo"]);
        let (db01, web01) = (prueba.sembrado.db01, prueba.sembrado.web01);
        assert_eq!(hosts, vec![db01, web01], "{contexto}");
        let fila = puerta_libre::clasificar_preparacion(
            db01,
            "db-01",
            false,
            &Ok(preparacion(bloqueo, sudo)),
        );
        assert_eq!(fila.clase, ClasePreparado::Rojo, "{contexto}");
        prueba.servidor(MensajeServidor::LibrePreparado {
            peticion_id,
            hosts: vec![fila, verde(web01, "web-01")],
        });
        let texto = prueba.texto();
        let junto: String = texto
            .split_whitespace()
            .filter(|palabra| !palabra.chars().all(|c| c == '│'))
            .collect::<Vec<_>>()
            .join(" ");
        assert!(texto.contains("[ ] ⚠ db-01"), "{contexto}:\n{texto}");
        assert!(texto.contains("[x] ✓ web-01"), "{contexto}:\n{texto}");
        assert!(
            junto.contains("la vía libre puede ser root"),
            "{contexto}:\n{texto}"
        );
        assert!(
            !junto.contains("no lo que deje en el arranque"),
            "{contexto}:\n{texto}"
        );
        assert!(
            texto.contains("Un host en rojo sin marcar queda suspendido"),
            "{contexto}:\n{texto}"
        );
        // Sin marcarlo, `Ctrl+K` abre la vía libre y el rojo queda
        // suspendido, sin aceptar.
        prueba.drenar();
        ctrl_k(&mut prueba);
        let enviados = prueba.drenar();
        assert!(
            enviados
                .iter()
                .any(|mensaje| matches!(mensaje, MensajeCliente::ModosCambiados)),
            "{contexto}: {enviados:?}"
        );
        assert!(aceptados(&enviados).is_empty(), "{contexto}: {enviados:?}");
    }
}

#[test]
fn ctrl_k_sin_preparar_o_con_lo_preparado_viejo_prepara_y_no_abre() {
    let mut prueba = Prueba::con_tamano(100, 40);
    prueba.abrir_vista();
    abrir_modo(&mut prueba);
    prueba.tecla(KeyCode::BackTab);
    prueba.tecla(KeyCode::Left);
    prueba.tecla(KeyCode::Tab);
    prueba.escribir("db-01");
    prueba.tecla(KeyCode::Char(' '));
    prueba.drenar();
    // Sin preparar, `Ctrl+K` prepara.
    ctrl_k(&mut prueba);
    let (primera, _) = preparar_enviado(&prueba.drenar()).expect("prepara");
    assert!(prueba
        .app
        .almacen
        .listar_modos_agentes()
        .unwrap()
        .is_empty());
    assert!(
        mensaje_de_la_barra(&prueba)
            .0
            .contains("antes de abrirla se prepara"),
        "{}",
        prueba.barra()
    );
    // Mientras se prepara, no abre ni pide otra vez.
    ctrl_k(&mut prueba);
    assert!(prueba.drenar().is_empty());
    assert!(
        prueba.texto().contains("todavía se está preparando"),
        "{}",
        prueba.texto()
    );
    prueba.servidor(MensajeServidor::LibrePreparado {
        peticion_id: primera,
        hosts: vec![verde(prueba.sembrado.db01, "db-01")],
    });
    // Lo preparado hace más de 10 min: se pide otra vez y no se abre.
    if let Preparacion::Lista(preparado) = &mut formulario_modo(&mut prueba).preparacion {
        preparado.en = Instant::now() - std::time::Duration::from_secs(11 * 60);
    } else {
        panic!("sin preparar");
    }
    ctrl_k(&mut prueba);
    let (segunda, _) = preparar_enviado(&prueba.drenar()).expect("prepara otra vez");
    assert_ne!(segunda, primera);
    assert!(
        mensaje_de_la_barra(&prueba).0.contains("más de 10 min"),
        "{}",
        prueba.barra()
    );
    assert!(prueba
        .app
        .almacen
        .listar_modos_agentes()
        .unwrap()
        .is_empty());
    // La respuesta de la primera, si llega tarde, se descarta.
    prueba.servidor(MensajeServidor::LibrePreparado {
        peticion_id: primera,
        hosts: vec![verde(prueba.sembrado.db01, "db-01")],
    });
    assert!(matches!(
        formulario_modo(&mut prueba).preparacion,
        Preparacion::Preparando { peticion_id, .. } if peticion_id == segunda
    ));
}

/// Cinco hosts más en el grupo produccion, para que PREPARADO no quepa.
fn mas_hosts(prueba: &mut Prueba) -> Vec<i64> {
    let ids: Vec<i64> = ["app-01", "app-02", "app-03", "app-04", "app-05"]
        .iter()
        .map(|nombre| {
            prueba
                .app
                .almacen
                .crear_host(
                    &DatosHost {
                        nombre: (*nombre).to_string(),
                        direccion: "192.0.2.20".to_string(),
                        grupo_id: Some(prueba.sembrado.produccion),
                        ..DatosHost::default()
                    },
                    Origen::Manual,
                )
                .expect("host de prueba")
        })
        .collect();
    prueba.app.recargar_inventario().unwrap();
    ids
}

#[test]
fn ctrl_k_no_abre_lo_preparado_hasta_que_se_ve_su_ultima_fila() {
    let mut prueba = Prueba::con_tamano(40, 12);
    mas_hosts(&mut prueba);
    prueba.abrir_vista();
    let (peticion_id, hosts) = preparar_libre(&mut prueba, &["grupo"]);
    assert_eq!(hosts.len(), 7);
    let llegados: Vec<HostPreparado> = hosts
        .iter()
        .map(|id| {
            let nombre = prueba
                .app
                .hosts
                .iter()
                .find(|host| host.id == *id)
                .unwrap()
                .nombre
                .clone();
            verde(*id, &nombre)
        })
        .collect();
    prueba.servidor(MensajeServidor::LibrePreparado {
        peticion_id,
        hosts: llegados,
    });
    // A 40×12 no cabe: con el foco en la primera fila, la última no se ve.
    prueba.drenar();
    ctrl_k(&mut prueba);
    assert!(prueba.drenar().is_empty(), "no abre lo que no se ha visto");
    assert!(prueba
        .app
        .almacen
        .listar_modos_agentes()
        .unwrap()
        .is_empty());
    assert!(
        formulario_modo(&mut prueba)
            .error
            .as_deref()
            .is_some_and(|error| error.contains("baja hasta el final de PREPARADO")),
        "{}",
        prueba.texto()
    );
    // Bajando fila a fila hasta la última, se ve entero y abre.
    for _ in 0..hosts.len() {
        prueba.tecla(KeyCode::Down);
    }
    ctrl_k(&mut prueba);
    assert_eq!(modos_cambiados(&prueba.drenar()), 1);
    assert_eq!(prueba.app.almacen.listar_modos_agentes().unwrap().len(), 1);
}

#[test]
fn sin_servidor_no_se_prepara_ni_se_abre_y_si_cae_lo_preparado_no_vale() {
    let mut prueba = Prueba::con_tamano(100, 40);
    prueba.abrir_vista();
    let (peticion_id, _) = preparar_libre(&mut prueba, &["db-01"]);
    prueba.servidor(MensajeServidor::LibrePreparado {
        peticion_id,
        hosts: vec![verde(prueba.sembrado.db01, "db-01")],
    });
    // Una conexión nueva con el servidor: lo preparado era del de antes (en
    // memoria) y ya no vale.
    prueba.servidor(bienvenida(Vec::new(), Vec::new()));
    let formulario = formulario_modo(&mut prueba);
    assert_eq!(formulario.preparacion, Preparacion::Nada);
    assert!(
        formulario
            .error
            .as_deref()
            .is_some_and(|error| error.contains("conexión nueva")),
        "{:?}",
        formulario.error
    );
    // Cae el servidor (su diálogo ocupa el sitio del formulario): sin
    // servidor, ni se prepara ni se abre.
    prueba.evento(Evento::ServidorCaido);
    prueba.tecla(KeyCode::Char('n'));
    prueba.drenar();
    prueba.tecla(KeyCode::F(11));
    abrir_modo(&mut prueba);
    prueba.tecla(KeyCode::BackTab);
    prueba.tecla(KeyCode::Left);
    prueba.tecla(KeyCode::Tab);
    prueba.escribir("db-01");
    prueba.tecla(KeyCode::Char(' '));
    prueba.tecla(KeyCode::Enter);
    ctrl_k(&mut prueba);
    assert!(preparar_enviado(&prueba.drenar()).is_none());
    assert!(
        formulario_modo(&mut prueba)
            .error
            .as_deref()
            .is_some_and(|error| error.contains("sin conexión con el servidor")),
        "{}",
        prueba.texto()
    );
    assert!(prueba
        .app
        .almacen
        .listar_modos_agentes()
        .unwrap()
        .is_empty());
}

#[test]
fn un_error_al_preparar_se_dice_en_el_dialogo_y_no_lo_coge_otro() {
    let mut prueba = Prueba::con_tamano(100, 40);
    prueba.abrir_vista();
    let (peticion_id, _) = preparar_libre(&mut prueba, &["db-01"]);
    prueba.servidor(MensajeServidor::Error {
        mensaje: "la vía libre todavía no está".to_string(),
        peticion_id: Some(peticion_id),
    });
    let formulario = formulario_modo(&mut prueba);
    assert_eq!(formulario.preparacion, Preparacion::Nada);
    assert!(
        formulario
            .error
            .as_deref()
            .is_some_and(|error| error.contains("no se pudo preparar la vía libre")),
        "{:?}",
        formulario.error
    );
    // Un error del tramo que nadie espera se descarta: no sale como si fuera
    // de Archivos ni de los escritorios.
    prueba.app.mensaje = None;
    prueba.servidor(MensajeServidor::Error {
        mensaje: "de nadie".to_string(),
        peticion_id: Some(RANGO_LIBRE + 999_999),
    });
    assert!(prueba.app.mensaje.is_none(), "{}", prueba.barra());
}

/// Da una vía libre en web-01 y devuelve su id.
fn con_via_libre(prueba: &mut Prueba) -> i64 {
    prueba.dar(
        ModoAgente::Libre,
        &[DestinoModo::Host(prueba.sembrado.web01)],
        60,
    )
}

#[test]
fn modos_pinta_la_via_libre_con_su_sudo_y_s_lo_olvida() {
    let mut prueba = Prueba::con_tamano(100, 30);
    let modo_id = con_via_libre(&mut prueba);
    let web01 = prueba.sembrado.web01;
    prueba.servidor(MensajeServidor::LibreAgentes {
        lista: vec![libre(
            modo_id,
            web01,
            "web-01",
            EstadoLibre::Abierta,
            SudoLibre::Permitido,
        )],
    });
    prueba.abrir_vista();
    prueba.ir_al_bloque(BloqueAgentes::Modos);
    let texto = prueba.texto();
    let fila = texto
        .lines()
        .find(|linea| linea.contains("libre") && linea.contains("sudo: hasta el fin"))
        .unwrap_or_else(|| panic!("la fila de la vía libre con su sudo:\n{texto}"));
    assert!(fila.contains("web-01"), "{fila}");
    // Bajo MODOS, cada host con lo suyo.
    assert!(texto.contains("s lo olvida"), "{texto}");
    assert!(
        prueba.barra().contains("olvidar sudo"),
        "{}",
        prueba.barra()
    );
    prueba.drenar();
    prueba.tecla(KeyCode::Char('s'));
    let enviados = prueba.drenar();
    let olvidos: Vec<(u64, i64)> = enviados
        .iter()
        .filter_map(|mensaje| match mensaje {
            MensajeCliente::OlvidarSudoLibre {
                peticion_id,
                host_id,
            } => Some((*peticion_id, *host_id)),
            _ => None,
        })
        .collect();
    assert_eq!(olvidos.len(), 1);
    assert_eq!(olvidos[0].1, web01);
    prueba.servidor(MensajeServidor::SudoLibreOlvidado {
        peticion_id: olvidos[0].0,
        host_id: web01,
    });
    assert!(
        mensaje_de_la_barra(&prueba)
            .0
            .contains("sudo de la vía libre olvidado en web-01"),
        "{}",
        prueba.barra()
    );
    // Sin sudo que olvidar, `s` lo dice y no manda nada.
    prueba.servidor(MensajeServidor::LibreAgentes {
        lista: vec![libre(
            modo_id,
            web01,
            "web-01",
            EstadoLibre::Abierta,
            SudoLibre::PidePermiso,
        )],
    });
    assert!(prueba.texto().contains("sudo: pide permiso"));
    prueba.tecla(KeyCode::Char('s'));
    assert!(prueba.drenar().is_empty());
    assert!(
        mensaje_de_la_barra(&prueba).0.contains("nada que olvidar"),
        "{}",
        prueba.barra()
    );
}

#[test]
fn a_acepta_un_host_suspendido_con_su_aviso_a_la_vista_y_ctrl_k() {
    let mut prueba = Prueba::con_tamano(100, 30);
    let modo_id = con_via_libre(&mut prueba);
    let web01 = prueba.sembrado.web01;
    prueba.servidor(MensajeServidor::LibreAgentes {
        lista: vec![libre(
            modo_id,
            web01,
            "web-01",
            EstadoLibre::Suspendida,
            SudoLibre::PidePermiso,
        )],
    });
    prueba.abrir_vista();
    // Fuera de MODOS, `a` dice dónde.
    prueba.tecla(KeyCode::Char('a'));
    assert!(prueba.app.dialogo.is_none());
    assert!(mensaje_de_la_barra(&prueba).0.contains("MODOS"));
    prueba.ir_al_bloque(BloqueAgentes::Modos);
    assert!(
        prueba.texto().contains("1 suspendida"),
        "{}",
        prueba.texto()
    );
    prueba.tecla(KeyCode::Char('a'));
    let texto = prueba.texto();
    assert!(texto.contains("ACEPTAR LA VÍA LIBRE"), "{texto}");
    assert!(
        texto.contains("grupo docker: con vía libre puede ser root"),
        "{texto}"
    );
    // `↵` no acepta; `Ctrl+K`, sí (con todo a la vista).
    prueba.drenar();
    prueba.tecla(KeyCode::Enter);
    assert!(prueba.drenar().is_empty());
    ctrl_k(&mut prueba);
    let enviados = prueba.drenar();
    let aceptados = aceptados(&enviados);
    assert_eq!(aceptados.len(), 1);
    assert_eq!(aceptados[0].1, web01);
    assert!(prueba.app.dialogo.is_none());
    // Un error a la aceptación se dice con lo que se pidió.
    prueba.servidor(MensajeServidor::Error {
        mensaje: "ya no está suspendida".to_string(),
        peticion_id: Some(aceptados[0].0),
    });
    let (barra, error) = mensaje_de_la_barra(&prueba);
    assert!(error);
    assert!(
        barra.contains("no se pudo aceptar la vía libre en web-01: ya no está suspendida"),
        "{barra}"
    );
}

#[test]
fn a_no_acepta_sin_haber_visto_el_aviso_entero() {
    let mut prueba = Prueba::con_tamano(40, 12);
    let modo_id = con_via_libre(&mut prueba);
    let web01 = prueba.sembrado.web01;
    let mut suspendido = libre(
        modo_id,
        web01,
        "web-01",
        EstadoLibre::Suspendida,
        SudoLibre::PidePermiso,
    );
    suspendido.avisos = (0..6)
        .map(|n| format!("aviso {n}: con vía libre puede ser root"))
        .collect();
    prueba.servidor(MensajeServidor::LibreAgentes {
        lista: vec![suspendido],
    });
    prueba.abrir_vista();
    prueba.ir_al_bloque(BloqueAgentes::Modos);
    prueba.tecla(KeyCode::Char('a'));
    assert!(matches!(prueba.app.dialogo, Some(Dialogo::Agentes(_))));
    prueba.drenar();
    ctrl_k(&mut prueba);
    assert!(
        prueba.drenar().is_empty(),
        "no acepta lo que no se ha visto"
    );
    assert!(
        mensaje_de_la_barra(&prueba)
            .0
            .contains("baja hasta el final"),
        "{}",
        prueba.barra()
    );
    for _ in 0..30 {
        prueba.tecla(KeyCode::Down);
    }
    ctrl_k(&mut prueba);
    assert_eq!(aceptados(&prueba.drenar()).len(), 1);
}

#[test]
fn las_vias_libres_se_sanean_y_se_olvidan_con_el_servidor() {
    let mut prueba = Prueba::con_tamano(100, 30);
    let modo_id = con_via_libre(&mut prueba);
    let mut sucia = libre(
        modo_id,
        prueba.sembrado.web01,
        "web\u{1b}[2J-01",
        EstadoLibre::Suspendida,
        SudoLibre::PidePermiso,
    );
    sucia.avisos = vec!["x\u{202e}y".to_string(); 100];
    prueba.servidor(MensajeServidor::LibreAgentes {
        lista: vec![sucia; 1000],
    });
    assert!(prueba.app.agentes.libres.len() <= 256);
    let primera = &prueba.app.agentes.libres[0];
    assert!(!primera.host.chars().any(char::is_control));
    assert!(primera.avisos.len() <= 16);
    assert!(primera
        .avisos
        .iter()
        .all(|aviso| !aviso.contains('\u{202e}')));
    prueba.abrir_vista();
    prueba.ir_al_bloque(BloqueAgentes::Modos);
    assert!(!prueba.texto().contains('\u{1b}'));
    // Con el servidor caído no se afirma nada de ellas.
    prueba.evento(Evento::ServidorCaido);
    assert!(prueba.app.agentes.libres.is_empty());
    // Ni con una conexión nueva hasta que el servidor las diga.
    prueba.servidor(MensajeServidor::LibreAgentes {
        lista: vec![libre(
            modo_id,
            prueba.sembrado.web01,
            "web-01",
            EstadoLibre::Abierta,
            SudoLibre::PidePermiso,
        )],
    });
    assert_eq!(prueba.app.agentes.libres.len(), 1);
    prueba.servidor(bienvenida(Vec::new(), Vec::new()));
    assert!(prueba.app.agentes.libres.is_empty());
}

// --------------------------------------------------- el resto de las teclas

#[test]
fn ninguna_tecla_de_la_vista_manda_nada_que_cambie_un_host() {
    let mut prueba = Prueba::nueva();
    con_dos_modos(&mut prueba);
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
    for _ in BloqueAgentes::TODOS {
        for tecla in &teclas {
            // `q` sale de la vista; `X` corta y `R` rehace la clave (tienen sus
            // pruebas).
            if matches!(tecla, KeyCode::Char('q' | 'X' | 'R')) {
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
        prueba.tecla(KeyCode::Tab);
    }
    for mensaje in prueba.drenar() {
        assert!(
            matches!(
                mensaje,
                MensajeCliente::PedirDetallePeticion { .. }
                    | MensajeCliente::PedirSalidaAgente { .. }
                    | MensajeCliente::Desadjuntar { .. }
                    | MensajeCliente::ModosCambiados
            ),
            "una tecla de la vista mandó {mensaje:?}"
        );
    }
}

#[test]
fn ctrl_k_no_aprueba_nada_en_la_vista_ni_en_el_dialogo_de_modo() {
    let mut prueba = Prueba::nueva();
    prueba.servidor(MensajeServidor::PeticionesAgente {
        lista: vec![peticion(1, "claude", "web-01", "ejecutar", "reboot")],
    });
    prueba.abrir_vista();
    prueba.drenar();
    prueba.tecla_con(KeyCode::Char('k'), KeyModifiers::CONTROL);
    assert!(prueba.drenar().is_empty());
    assert!(prueba.app.dialogo.is_none());
    abrir_modo(&mut prueba);
    prueba.escribir("db-01");
    prueba.tecla(KeyCode::Char(' '));
    prueba.tecla_con(KeyCode::Char('k'), KeyModifiers::CONTROL);
    assert!(prueba.drenar().is_empty());
    assert!(prueba
        .app
        .almacen
        .listar_modos_agentes()
        .unwrap()
        .is_empty());
}

#[test]
fn la_ayuda_de_la_vista_lista_sus_teclas() {
    let mut prueba = Prueba::con_tamano(100, 40);
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('?'));
    let texto = prueba.texto();
    for esperado in [
        "AYUDA · AGENTES",
        "dar un modo",
        "configurar un agente",
        "rehacer la clave",
        "cortarlo todo",
        "F11",
    ] {
        assert!(texto.contains(esperado), "falta «{esperado}»:\n{texto}");
    }
}

#[test]
fn los_dialogos_de_la_vista_no_pisan_una_pregunta_del_servidor() {
    let mut prueba = Prueba::nueva();
    prueba.abrir_vista();
    abrir_modo(&mut prueba);
    prueba.escribir("db");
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
        prueba.texto().contains("MODO PARA AGENTES"),
        "{}",
        prueba.texto()
    );
    assert!(prueba.texto().contains("[ db"), "{}", prueba.texto());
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

// ------------------------------- la vía libre en la barra y FIN DE LA VÍA LIBRE

/// Un host abierto de una vía libre al que le quedan `minutos` (medio minuto
/// menos: lo que se ve redondea hacia arriba y no depende de lo que tarde la
/// prueba).
fn libre_que_acaba(modo_id: i64, host_id: i64, host: &str, minutos: i64) -> InfoLibreHost {
    InfoLibreHost {
        hasta_epoca: ahora_epoca() + minutos * 60 - 30,
        ..libre(
            modo_id,
            host_id,
            host,
            EstadoLibre::Abierta,
            SudoLibre::PidePermiso,
        )
    }
}

fn host_del_resumen(host_id: i64, host: &str, comprobacion: Comprobacion) -> ResumenHostLibre {
    ResumenHostLibre {
        host_id,
        host: host.to_string(),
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

fn resumen_con(modo_id: i64, hosts: Vec<ResumenHostLibre>, generado: i64) -> ResumenLibre {
    let ahora = ahora_epoca();
    ResumenLibre {
        modo_id,
        desde_epoca: ahora - 3_600,
        hasta_epoca: ahora - 60,
        motivo: MotivoFin::Caducado,
        agentes: vec!["claude".to_string()],
        hosts,
        generado_epoca: generado,
    }
}

/// El resumen de ejemplo del modo 7: web-01 escribió una ruta, cambió
/// `~/.bashrc`, dejó `~/.local/bin/copia.sh` y un proceso vivo; db-01 quedó
/// sin comprobar y app-01 solo leyó.
fn resumen_de_ejemplo(prueba: &Prueba, generado: i64) -> ResumenLibre {
    let mut web = host_del_resumen(prueba.sembrado.web01, "web-01", Comprobacion::ConCambios);
    web.recuentos = RecuentosLibre {
        ordenes_libres: 14,
        escrituras: 2,
        acciones: 1,
        ..RecuentosLibre::default()
    };
    web.sudo_ventana = true;
    web.rutas_escritas = vec!["/etc/nginx/conf.d/app.conf".to_string()];
    web.cambios = vec![
        CambioFoto {
            clase: ClaseCambio::Cambiado,
            grupo: Grupo::B,
            ruta: "~/.bashrc".to_string(),
            aspectos: Aspectos {
                contenido: true,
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
        inicio_epoca: None,
        argumentos: "python3 -m http.server 8000".to_string(),
    }];
    web.en_rojo = true;
    let mut db = host_del_resumen(
        prueba.sembrado.db01,
        "db-01",
        Comprobacion::SinComprobar {
            motivo: "el host no responde".to_string(),
        },
    );
    db.recuentos.ordenes_libres = 3;
    let app = host_del_resumen(900, "app-01", Comprobacion::SoloLectura);
    resumen_con(7, vec![web, db, app], generado)
}

/// El FIN DE LA VÍA LIBRE que está arriba.
fn fin_arriba(prueba: &mut Prueba) -> &mut VistaFin {
    match prueba.app.dialogo.as_mut() {
        Some(Dialogo::Agentes(dialogo)) => match dialogo.as_mut() {
            DialogoAgentes::Fin(vista) => vista,
            _ => panic!("arriba no está FIN DE LA VÍA LIBRE"),
        },
        _ => panic!("no hay diálogo de agentes arriba"),
    }
}

/// Lleva el cursor del resumen a la fila que cumple `es` y quita la guarda de
/// recién salido (el reloj es un dato: sin dormir).
fn elegir_fila(prueba: &mut Prueba, es: impl Fn(&magi::app::agentes::fin_libre::FilaFin) -> bool) {
    let vista = fin_arriba(prueba);
    vista.cursor = vista.filas.iter().position(es).expect("la fila buscada");
    vista.ignorar_hasta = None;
    // Una tecla que el resumen no usa: repinta con el cursor nuevo.
    prueba.tecla(KeyCode::F(12));
}

/// Quita la guarda de recién salido del resumen de arriba (el reloj es un
/// dato: sin dormir), para que `Esc` y `q` lo cierren.
fn sin_guarda(prueba: &mut Prueba) {
    fin_arriba(prueba).ignorar_hasta = None;
}

/// Una ventana en la vista Sesión con la pestaña de web-01.
fn en_sesion(prueba: &mut Prueba) {
    prueba.servidor(bienvenida(Vec::new(), vec![sesion(1, "web-01")]));
    prueba.tecla(KeyCode::F(3));
    prueba.tecla(KeyCode::Enter);
    assert_eq!(prueba.app.vista, Vista::Sesion);
}

#[test]
fn con_via_libre_la_barra_dice_libre_y_lo_que_queda_en_todas_las_vistas() {
    let mut prueba = Prueba::con_tamano(120, 30);
    assert!(!prueba.barra().contains("LIBRE"), "{}", prueba.barra());
    let (web, db) = (prueba.sembrado.web01, prueba.sembrado.db01);
    prueba.servidor(MensajeServidor::LibreAgentes {
        lista: vec![
            libre_que_acaba(7, web, "web-01", 50),
            libre_que_acaba(8, db, "db-01", 42),
        ],
    });
    // A la derecha, lo que le queda a la que antes acaba; y, sin nada más
    // urgente, dónde y quién.
    let barra = prueba.barra();
    assert!(barra.ends_with("LIBRE 42m"), "{barra}");
    assert!(
        barra.contains(" LIBRE · web-01, db-01 · claude · quedan 42 min "),
        "{barra}"
    );
    // En la vista Agentes, MODOS ya lo dice en rojo: la barra deja sitio a
    // sus atajos y se queda con el indicador.
    prueba.abrir_vista();
    let barra = prueba.barra();
    assert!(barra.ends_with("LIBRE 42m"), "{barra}");
    assert!(!barra.contains("LIBRE ·"), "{barra}");
    // La `Bienvenida` de la sesión olvida la lista; la que llega detrás vale.
    en_sesion(&mut prueba);
    prueba.servidor(MensajeServidor::LibreAgentes {
        lista: vec![
            libre_que_acaba(7, web, "web-01", 50),
            libre_que_acaba(8, db, "db-01", 42),
        ],
    });
    let barra = prueba.barra();
    assert!(barra.ends_with("LIBRE 42m"), "{barra}");
    assert!(barra.contains("LIBRE · web-01, db-01"), "{barra}");
    // Sin vías libres, la barra deja el rojo.
    prueba.servidor(MensajeServidor::LibreAgentes { lista: Vec::new() });
    assert!(!prueba.barra().contains("LIBRE"), "{}", prueba.barra());
}

#[test]
fn las_peticiones_mandan_sobre_la_linea_libre_pero_el_indicador_se_queda() {
    let mut prueba = Prueba::con_tamano(120, 30);
    let web = prueba.sembrado.web01;
    prueba.servidor(MensajeServidor::LibreAgentes {
        lista: vec![libre_que_acaba(7, web, "web-01", 42)],
    });
    prueba.servidor(MensajeServidor::PeticionesAgente {
        lista: vec![peticion(1, "claude", "web-01", "ejecutar", "df -h")],
    });
    let barra = prueba.barra();
    assert!(barra.contains("⚠ 1 petición de agentes"), "{barra}");
    assert!(!barra.contains("LIBRE ·"), "{barra}");
    assert!(barra.ends_with("LIBRE 42m"), "{barra}");
}

#[test]
fn una_suspendida_se_cuenta_y_una_que_se_cierra_dice_cerrando() {
    let mut prueba = Prueba::con_tamano(120, 30);
    let web = prueba.sembrado.web01;
    let mut suspendida = libre_que_acaba(7, 900, "app-01", 30);
    suspendida.estado = EstadoLibre::Suspendida;
    prueba.servidor(MensajeServidor::LibreAgentes {
        lista: vec![libre_que_acaba(7, web, "web-01", 30), suspendida],
    });
    assert!(
        prueba
            .barra()
            .contains("LIBRE · web-01 · 1 suspendida · claude · quedan 30 min"),
        "{}",
        prueba.barra()
    );
    let mut cerrando = libre_que_acaba(7, web, "web-01", 0);
    cerrando.estado = EstadoLibre::Cerrando;
    prueba.servidor(MensajeServidor::LibreAgentes {
        lista: vec![cerrando],
    });
    let barra = prueba.barra();
    assert!(barra.ends_with("LIBRE cerrando"), "{barra}");
    assert!(
        barra.contains("LIBRE · cerrando en web-01: mirando lo que cambió"),
        "{barra}"
    );
}

#[test]
fn a_cinco_minutos_del_final_la_barra_avisa_con_la_tecla_que_vale_ahi() {
    let mut prueba = Prueba::con_tamano(120, 30);
    let web = prueba.sembrado.web01;
    prueba.servidor(MensajeServidor::LibreAgentes {
        lista: vec![libre_que_acaba(7, web, "web-01", 4)],
    });
    let barra = prueba.barra();
    assert!(
        barra.contains("⚠ la vía libre de web-01 acaba en 4 min · F11 y r la renueva"),
        "{barra}"
    );
    assert!(barra.ends_with("LIBRE 4m"), "{barra}");
    // En la Sesión, F11 es del remoto (ítem 87): para el host de la pestaña,
    // `prefijo k` (su panel de agentes, que no tiene `r`)…
    en_sesion(&mut prueba);
    prueba.servidor(MensajeServidor::LibreAgentes {
        lista: vec![libre_que_acaba(7, web, "web-01", 4)],
    });
    let barra = prueba.barra();
    assert!(
        barra.contains("⚠ la vía libre de web-01 acaba en 4 min · ^] k"),
        "{barra}"
    );
    assert!(!barra.contains("renueva"), "{barra}");
    // … y para los demás, `prefijo a` (la vista Agentes) y su `r`.
    let db = prueba.sembrado.db01;
    prueba.servidor(MensajeServidor::LibreAgentes {
        lista: vec![libre_que_acaba(8, db, "db-01", 4)],
    });
    assert!(
        prueba
            .barra()
            .contains("acaba en 4 min · ^] a y r la renueva"),
        "{}",
        prueba.barra()
    );
}

#[test]
fn el_aviso_de_fin_sigue_a_aviso_libre_min_y_al_servidor() {
    let mut prueba = Prueba::con_tamano(120, 30);
    let web = prueba.sembrado.web01;
    // A 30 min no avisa, salvo que el servidor diga que ya pasó su aviso.
    prueba.servidor(MensajeServidor::LibreAgentes {
        lista: vec![libre_que_acaba(7, web, "web-01", 30)],
    });
    assert!(!prueba.barra().contains("acaba en"), "{}", prueba.barra());
    let mut avisada = libre_que_acaba(7, web, "web-01", 30);
    avisada.aviso_fin = true;
    prueba.servidor(MensajeServidor::LibreAgentes {
        lista: vec![avisada.clone()],
    });
    assert!(
        prueba.barra().contains("acaba en 30 min"),
        "{}",
        prueba.barra()
    );
    // Con `aviso_libre_min = 0`, nunca.
    prueba.app.config.agentes.aviso_libre_min = 0;
    prueba.servidor(MensajeServidor::LibreAgentes {
        lista: vec![avisada, libre_que_acaba(7, web, "web-01", 2)],
    });
    let barra = prueba.barra();
    assert!(!barra.contains("acaba en"), "{barra}");
    assert!(barra.contains("LIBRE · web-01"), "{barra}");
}

#[test]
fn fuera_de_la_sesion_el_resumen_se_apila_con_cada_host() {
    let mut prueba = Prueba::con_tamano(100, 40);
    let resumen = resumen_de_ejemplo(&prueba, 1);
    prueba.servidor(MensajeServidor::ResumenLibre(resumen));
    let texto = prueba.texto();
    for esperado in [
        "FIN DE LA VÍA LIBRE · claude",
        "caducó",
        "web-01",
        "14 órdenes · 2 escrituras · 1 acción · sudo hasta el fin · ⚠ 2 cambios",
        "escribió  /etc/nginx/conf.d/app.conf",
        "⚠ cambiado ~/.bashrc (contenido)",
        "⚠ nuevo    ~/.local/bin/copia.sh",
        "⚠ sigue    4121 python3 -m http.server 8000",
        "3 órdenes · sin comprobar: el host no responde (r reintenta)",
        "app-01",
        "solo lectura",
    ] {
        assert!(texto.contains(esperado), "falta «{esperado}»:\n{texto}");
    }
    // Nada se manda al servidor ni se anota: el servidor ya lo anotó.
    assert!(prueba.drenar().is_empty());
    assert!(prueba.registro("agente_libre_cerrado").is_empty());
    // Recién salido, `Esc` no lo cierra (era para otra cosa); después, sí.
    prueba.tecla(KeyCode::Esc);
    fin_arriba(&mut prueba);
    sin_guarda(&mut prueba);
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.app.dialogo.is_none());
}

#[test]
fn el_resumen_espera_a_que_se_cierre_un_dialogo_a_medias_sin_quitarle_teclas() {
    let mut prueba = Prueba::nueva();
    prueba.abrir_vista();
    abrir_modo(&mut prueba);
    prueba.escribir("db");
    let resumen = resumen_de_ejemplo(&prueba, 1);
    prueba.servidor(MensajeServidor::ResumenLibre(resumen));
    // El formulario sigue arriba y lo que se escribe sigue llegándole; la
    // barra dice que hay un resumen esperando.
    prueba.escribir("-0");
    let texto = prueba.texto();
    assert!(texto.contains("MODO PARA AGENTES"), "{texto}");
    assert!(texto.contains("[ db-0"), "{texto}");
    assert!(
        prueba.barra().contains("vía libre acabada"),
        "{}",
        prueba.barra()
    );
    // Al cerrarlo, sale el resumen; recién salido, `↵` y `r` no hacen nada.
    prueba.tecla(KeyCode::Esc);
    fin_arriba(&mut prueba);
    prueba.drenar();
    prueba.tecla(KeyCode::Enter);
    prueba.tecla(KeyCode::Char('r'));
    assert!(prueba.drenar().is_empty());
    assert_eq!(prueba.app.vista, Vista::Agentes);
    fin_arriba(&mut prueba);
}

/// Regresión (hallazgo 26 de la revisión del Sprint 2 de la 18b): FIN DE LA VÍA
/// LIBRE salía encima de un filtro a medio escribir y se llevaba sus teclas
/// (en Flota, con `/` y «w», la `e` se perdía, la `q` lo cerraba sin verlo y
/// el filtro se quedaba en «w»). Ahora espera a que se deje de escribir (un
/// solo predicado, `App::escribiendo_texto`) y, recién salido, ni `Esc` ni `q`
/// lo cierran.
#[test]
fn el_resumen_no_sale_encima_de_un_filtro_a_medias_ni_se_cierra_sin_verlo() {
    // (vista, tecla que lleva a ella)
    let vistas: [(Vista, Option<KeyCode>); 3] = [
        (Vista::Flota, None),
        (Vista::Agentes, Some(KeyCode::F(11))),
        (Vista::Registro, Some(KeyCode::F(7))),
    ];
    for (indice, (vista, tecla)) in vistas.into_iter().enumerate() {
        let mut prueba = Prueba::con_tamano(100, 30);
        if let Some(tecla) = tecla {
            prueba.tecla(tecla);
        }
        assert_eq!(prueba.app.vista, vista);
        prueba.tecla(KeyCode::Char('/'));
        prueba.escribir("w");
        assert!(prueba.app.escribiendo_texto(), "{vista:?}");
        let resumen = resumen_de_ejemplo(&prueba, 10 + indice as i64);
        prueba.servidor(MensajeServidor::ResumenLibre(resumen));
        assert!(
            prueba.app.dialogo.is_none(),
            "{vista:?}: FIN salió encima del filtro a medias"
        );
        // Lo que se sigue tecleando es del filtro.
        prueba.escribir("eq");
        assert!(prueba.app.dialogo.is_none(), "{vista:?}");
        assert!(prueba.app.escribiendo_texto(), "{vista:?}");
        assert!(
            prueba.texto().contains("weq"),
            "{vista:?}: el filtro perdió letras\n{}",
            prueba.texto()
        );
        assert_eq!(
            prueba.app.agentes.resumenes.pendientes.len(),
            1,
            "{vista:?}"
        );
        // Al dejar el filtro (↵), sale; recién salido, ni `Esc` ni `q` lo
        // cierran sin verlo.
        prueba.tecla(KeyCode::Enter);
        assert!(!prueba.app.escribiendo_texto(), "{vista:?}");
        fin_arriba(&mut prueba);
        prueba.tecla(KeyCode::Esc);
        prueba.tecla(KeyCode::Char('q'));
        assert_eq!(
            fin_arriba(&mut prueba).resumen.modo_id,
            7,
            "{vista:?}: se cerró sin verlo"
        );
        assert!(
            prueba.app.agentes.resumenes.pendientes.is_empty(),
            "{vista:?}"
        );
        // Pasada la guarda, sí.
        sin_guarda(&mut prueba);
        prueba.tecla(KeyCode::Char('q'));
        assert!(prueba.app.dialogo.is_none(), "{vista:?}");
    }
}

/// La ficha de un host es toda campos: el resumen tampoco sale encima mientras
/// se edita, y sale al dejarla.
#[test]
fn el_resumen_no_sale_encima_de_la_ficha_de_un_host() {
    let mut prueba = Prueba::con_tamano(100, 30);
    prueba.tecla(KeyCode::F(2));
    prueba.app.seleccionar_host_id(prueba.sembrado.db01);
    prueba.tecla(KeyCode::Char('e'));
    assert_eq!(prueba.app.vista, Vista::Ficha, "{}", prueba.texto());
    assert!(prueba.app.escribiendo_texto());
    let resumen = resumen_de_ejemplo(&prueba, 1);
    prueba.servidor(MensajeServidor::ResumenLibre(resumen));
    assert!(prueba.app.dialogo.is_none(), "FIN salió encima de la ficha");
    assert_eq!(prueba.app.agentes.resumenes.pendientes.len(), 1);
    // Sin cambios, `Esc` deja la ficha y el resumen sale.
    prueba.tecla(KeyCode::Esc);
    assert_ne!(prueba.app.vista, Vista::Ficha);
    fin_arriba(&mut prueba);
}

#[test]
fn dos_resumenes_salen_de_uno_en_uno() {
    let mut prueba = Prueba::nueva();
    let primero = resumen_de_ejemplo(&prueba, 1);
    let segundo = resumen_con(
        8,
        vec![host_del_resumen(1, "web-01", Comprobacion::SoloLectura)],
        2,
    );
    prueba.servidor(MensajeServidor::ResumenLibre(primero));
    prueba.servidor(MensajeServidor::ResumenLibre(segundo));
    assert_eq!(fin_arriba(&mut prueba).resumen.modo_id, 7);
    assert_eq!(prueba.app.agentes.resumenes.pendientes.len(), 1);
    sin_guarda(&mut prueba);
    prueba.tecla(KeyCode::Esc);
    assert_eq!(fin_arriba(&mut prueba).resumen.modo_id, 8);
    sin_guarda(&mut prueba);
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.app.dialogo.is_none());
    assert!(prueba.app.agentes.resumenes.pendientes.is_empty());
}

#[test]
fn en_la_sesion_el_resumen_no_se_abre_solo_y_la_barra_lo_dice() {
    let mut prueba = Prueba::con_tamano(120, 30);
    en_sesion(&mut prueba);
    prueba.drenar();
    let resumen = resumen_de_ejemplo(&prueba, 1);
    prueba.servidor(MensajeServidor::ResumenLibre(resumen));
    assert!(
        prueba.app.dialogo.is_none(),
        "nada se abre sobre el terminal"
    );
    // web-01 es el host de la pestaña: `prefijo k` abre su panel, que lo
    // enseña (ítem 87).
    let barra = prueba.barra();
    assert!(
        barra.contains(
            "vía libre acabada en web-01, db-01, app-01 · ⚠ 2 cambios, 1 proceso sigue · ^] k"
        ),
        "{barra}"
    );
    // Solo el host y la cuenta: ni rutas ni órdenes (T140).
    assert!(
        !barra.contains("bashrc") && !barra.contains("python3"),
        "{barra}"
    );
    // Lo que se escribe sigue yendo al host.
    prueba.tecla(KeyCode::Enter);
    prueba.tecla(KeyCode::Char('r'));
    assert!(prueba
        .drenar()
        .iter()
        .all(|mensaje| matches!(mensaje, MensajeCliente::Teclas { .. })));
    assert_eq!(prueba.app.agentes.resumenes.pendientes.len(), 1);
    // `prefijo a` sale de la Sesión y el resumen sale con ella.
    prueba.tecla_con(KeyCode::Char(']'), KeyModifiers::CONTROL);
    prueba.tecla(KeyCode::Char('a'));
    assert_eq!(prueba.app.vista, Vista::Agentes);
    assert_eq!(fin_arriba(&mut prueba).resumen.hosts.len(), 3);
    assert!(prueba.app.agentes.resumenes.pendientes.is_empty());
}

/// Regresión (hallazgo 27 de la revisión del Sprint 2 de la 18b): con FIN DE
/// LA VÍA LIBRE abierto en Flota, la pestaña pedida (`↵` en un host) llegaba
/// sola, la ventana pasaba a la Sesión con FIN pintado encima del terminal y
/// lo que se tecleaba para el shell iba a FIN (la `q` lo cerraba sin verlo).
/// Ahora, al pasar a la Sesión por cualquier camino, FIN vuelve a la espera,
/// el primero, y la barra lo dice con la tecla que lleva fuera (T164).
#[test]
fn un_resumen_abierto_vuelve_a_la_espera_cuando_la_ventana_pasa_a_la_sesion() {
    let mut prueba = Prueba::con_tamano(120, 30);
    prueba.servidor(bienvenida(Vec::new(), Vec::new()));
    // La conexión con web-01 está en curso (↵ en Flota) cuando llega el
    // resumen, y otro resumen ya esperaba.
    prueba.app.aperturas_pendientes.insert(1);
    let resumen = resumen_de_ejemplo(&prueba, 1);
    prueba.servidor(MensajeServidor::ResumenLibre(resumen));
    let otro = resumen_con(
        8,
        vec![host_del_resumen(1, "web-01", Comprobacion::SoloLectura)],
        2,
    );
    prueba.servidor(MensajeServidor::ResumenLibre(otro));
    assert_eq!(fin_arriba(&mut prueba).resumen.modo_id, 7);
    assert_eq!(prueba.app.agentes.resumenes.pendientes.len(), 1);
    // Llega la pestaña pedida: la ventana pasa sola a la Sesión.
    prueba.servidor(MensajeServidor::Sesiones {
        lista: vec![sesion(1, "web-01")],
    });
    assert_eq!(prueba.app.vista, Vista::Sesion);
    assert!(
        prueba.app.dialogo.is_none(),
        "FIN sigue encima del terminal"
    );
    let pendientes: Vec<i64> = prueba
        .app
        .agentes
        .resumenes
        .pendientes
        .iter()
        .map(|pendiente| pendiente.vista.resumen.modo_id)
        .collect();
    assert_eq!(pendientes, vec![7, 8], "el que se veía, el primero");
    assert!(
        !prueba.texto().contains("FIN DE LA VÍA LIBRE"),
        "{}",
        prueba.texto()
    );
    // Sin el mensaje de la sesión abierta, la barra lo dice.
    prueba.app.mensaje = None;
    prueba.servidor(MensajeServidor::PeticionesAgente { lista: Vec::new() });
    // Los dos llevan web-01, el host de la pestaña: `prefijo k` (ítem 87).
    let barra = prueba.barra();
    assert!(
        barra.contains("2 vías libres acabadas") && barra.contains("^] k"),
        "{barra}"
    );
    // Lo que se teclea va al shell.
    prueba.drenar();
    prueba.escribir("lq");
    let enviados = prueba.drenar();
    assert!(
        !enviados.is_empty()
            && enviados
                .iter()
                .all(|mensaje| matches!(mensaje, MensajeCliente::Teclas { .. })),
        "{enviados:?}"
    );
    assert_eq!(prueba.app.agentes.resumenes.pendientes.len(), 2);
    // `prefijo a` sale de la Sesión y el resumen vuelve, entero.
    prueba.tecla_con(KeyCode::Char(']'), KeyModifiers::CONTROL);
    prueba.tecla(KeyCode::Char('a'));
    assert_eq!(prueba.app.vista, Vista::Agentes);
    let vista = fin_arriba(&mut prueba);
    assert_eq!(vista.resumen.modo_id, 7);
    assert_eq!(vista.resumen.hosts.len(), 3);
}

/// Lo mismo con el resumen debajo de otro diálogo (una aprobación abierta
/// encima): al pasar a la Sesión vuelve a la espera y no reaparece sobre el
/// terminal al cerrar el de encima.
#[test]
fn un_resumen_apilado_tampoco_vuelve_encima_del_terminal() {
    let mut prueba = Prueba::con_tamano(120, 30);
    prueba.servidor(bienvenida(Vec::new(), Vec::new()));
    prueba.app.aperturas_pendientes.insert(1);
    let resumen = resumen_de_ejemplo(&prueba, 1);
    prueba.servidor(MensajeServidor::ResumenLibre(resumen));
    fin_arriba(&mut prueba);
    // Una aprobación se apila encima (el resumen queda debajo).
    prueba.app.revisar_peticion_agente(RANGO_AGENTES + 5);
    prueba.paso();
    assert!(matches!(prueba.app.dialogo, Some(Dialogo::Aprobacion(_))));
    prueba.servidor(MensajeServidor::Sesiones {
        lista: vec![sesion(1, "web-01")],
    });
    assert_eq!(prueba.app.vista, Vista::Sesion);
    assert_eq!(prueba.app.agentes.resumenes.pendientes.len(), 1);
    // Al cerrar la aprobación no sale nada encima del terminal.
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.app.dialogo.is_none(), "{}", prueba.texto());
    assert_eq!(prueba.app.agentes.resumenes.pendientes.len(), 1);
    prueba.app.mensaje = None;
    prueba.servidor(MensajeServidor::PeticionesAgente { lista: Vec::new() });
    assert!(prueba.barra().contains("^] k"), "{}", prueba.barra());
}

#[test]
fn intro_sobre_una_ruta_abre_archivos_en_su_carpeta_y_el_resumen_vuelve_al_salir() {
    let mut prueba = Prueba::con_tamano(100, 40);
    let web = prueba.sembrado.web01;
    prueba.abrir_vista();
    let resumen = resumen_de_ejemplo(&prueba, 1);
    prueba.servidor(MensajeServidor::ResumenLibre(resumen));
    prueba.drenar();
    elegir_fila(
        &mut prueba,
        |fila| matches!(&fila.fila, Fila::Cambio(cambio) if cambio.ruta == "~/.local/bin/copia.sh"),
    );
    let elegida = fin_arriba(&mut prueba).cursor;
    assert!(
        prueba.texto().contains("↵ abrir en Archivos"),
        "{}",
        prueba.texto()
    );
    prueba.tecla(KeyCode::Enter);
    assert_eq!(prueba.app.vista, Vista::Archivos);
    assert!(prueba.app.dialogo.is_none(), "{}", prueba.texto());
    assert!(prueba.drenar().iter().any(
        |mensaje| matches!(mensaje, MensajeCliente::AbrirSftp { host_id, .. } if *host_id == web)
    ));
    // Llega el canal: se lista la carpeta pedida, con `~` en el inicio del host.
    prueba.servidor(MensajeServidor::SftpAbierto {
        host_id: web,
        dir_inicio: "/home/usuario".to_string(),
        peticion_id: None,
        usuario_conexion: None,
        uid_conexion: None,
    });
    let listados: Vec<String> = prueba
        .drenar()
        .into_iter()
        .filter_map(|mensaje| match mensaje {
            MensajeCliente::ListarDir { host_id, ruta, .. } if host_id == web => Some(ruta),
            _ => None,
        })
        .collect();
    assert_eq!(listados, ["/home/usuario/.local/bin"]);
    // En Archivos el resumen espera; al volver, sale donde estaba.
    assert!(prueba.app.dialogo.is_none());
    prueba.tecla(KeyCode::Char('q'));
    assert_eq!(prueba.app.vista, Vista::Agentes);
    assert_eq!(fin_arriba(&mut prueba).cursor, elegida);
    // Con el canal ya abierto, `↵` lista la carpeta enseguida.
    elegir_fila(
        &mut prueba,
        |fila| matches!(&fila.fila, Fila::Escrita { ruta, .. } if ruta == "/etc/nginx/conf.d/app.conf"),
    );
    prueba.tecla(KeyCode::Enter);
    let enviados = prueba.drenar();
    assert!(
        enviados.iter().any(|mensaje| matches!(
            mensaje,
            MensajeCliente::ListarDir { ruta, .. } if ruta == "/etc/nginx/conf.d"
        )),
        "{enviados:?}"
    );
    assert!(!enviados
        .iter()
        .any(|mensaje| matches!(mensaje, MensajeCliente::AbrirSftp { .. })));
}

#[test]
fn intro_fuera_de_una_ruta_lo_explica_y_no_abre_nada() {
    let mut prueba = Prueba::con_tamano(100, 40);
    let resumen = resumen_de_ejemplo(&prueba, 1);
    prueba.servidor(MensajeServidor::ResumenLibre(resumen));
    elegir_fila(&mut prueba, |fila| fila.fila == Fila::Host);
    prueba.tecla(KeyCode::Enter);
    assert!(prueba.barra().contains("elige una"), "{}", prueba.barra());
    fin_arriba(&mut prueba);
    assert!(prueba.drenar().is_empty());
}

#[test]
fn r_vuelve_a_comprobar_un_host_sin_comprobar_y_lo_que_vuelve_se_une() {
    let mut prueba = Prueba::con_tamano(100, 40);
    let db = prueba.sembrado.db01;
    let resumen = resumen_de_ejemplo(&prueba, 1);
    prueba.servidor(MensajeServidor::ResumenLibre(resumen));
    prueba.drenar();
    // En web-01 (comprobado) `r` no pide nada.
    elegir_fila(&mut prueba, |fila| {
        fila.fila == Fila::Host && fila.host == 0
    });
    prueba.tecla(KeyCode::Char('r'));
    assert!(prueba.drenar().is_empty());
    elegir_fila(&mut prueba, |fila| {
        fila.fila == Fila::Host && fila.host == 1
    });
    assert!(
        prueba.texto().contains("r reintentar"),
        "{}",
        prueba.texto()
    );
    prueba.tecla(KeyCode::Char('r'));
    let pedidos: Vec<(u64, i64, i64)> = prueba
        .drenar()
        .into_iter()
        .filter_map(|mensaje| match mensaje {
            MensajeCliente::ReintentarComprobacion {
                peticion_id,
                modo_id,
                host_id,
            } => Some((peticion_id, modo_id, host_id)),
            _ => None,
        })
        .collect();
    assert_eq!(pedidos.len(), 1, "{pedidos:?}");
    let (peticion_id, modo_id, host_id) = pedidos[0];
    assert!(peticion_id >= RANGO_LIBRE, "{peticion_id}");
    assert_eq!((modo_id, host_id), (7, db));
    assert!(
        prueba.texto().contains("3 órdenes · comprobando otra vez…"),
        "{}",
        prueba.texto()
    );
    // Otra `r` no pide otra comprobación.
    prueba.tecla(KeyCode::Char('r'));
    assert!(prueba.drenar().is_empty());
    // Vuelve un resumen nuevo del mismo modo con db-01: se une, sin apilar otro.
    let mut comprobado = host_del_resumen(db, "db-01", Comprobacion::SinCambios);
    comprobado.recuentos.ordenes_libres = 3;
    prueba.servidor(MensajeServidor::ResumenLibre(resumen_con(
        7,
        vec![comprobado],
        2,
    )));
    let vista = fin_arriba(&mut prueba);
    assert_eq!(vista.resumen.hosts.len(), 3);
    assert_eq!(
        vista.resumen.hosts[1].comprobacion,
        Comprobacion::SinCambios
    );
    let texto = prueba.texto();
    assert!(texto.contains("3 órdenes · sin cambios"), "{texto}");
    assert!(!texto.contains("· comprobando otra vez"), "{texto}");
    // No quedó otro resumen debajo.
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.app.dialogo.is_none());
}

#[test]
fn si_el_reintento_falla_se_dice_y_se_puede_pedir_otra_vez() {
    let mut prueba = Prueba::con_tamano(100, 40);
    let resumen = resumen_de_ejemplo(&prueba, 1);
    prueba.servidor(MensajeServidor::ResumenLibre(resumen));
    prueba.drenar();
    elegir_fila(&mut prueba, |fila| {
        fila.fila == Fila::Host && fila.host == 1
    });
    prueba.tecla(KeyCode::Char('r'));
    let peticion_id = prueba
        .drenar()
        .into_iter()
        .find_map(|mensaje| match mensaje {
            MensajeCliente::ReintentarComprobacion { peticion_id, .. } => Some(peticion_id),
            _ => None,
        })
        .expect("ReintentarComprobacion");
    prueba.servidor(MensajeServidor::Error {
        mensaje: "el host no responde\u{1b}[2J".to_string(),
        peticion_id: Some(peticion_id),
    });
    let barra = prueba.barra();
    assert!(
        barra.contains("no se pudo volver a comprobar db-01: el host no responde"),
        "{barra}"
    );
    assert!(!barra.contains('\u{1b}'), "{barra:?}");
    assert!(fin_arriba(&mut prueba).se_puede_reintentar());
    // Y con una conexión nueva con el servidor, lo pedido se olvida (no
    // tendrá respuesta); el resumen se queda.
    prueba.tecla(KeyCode::Char('r'));
    assert!(!fin_arriba(&mut prueba).se_puede_reintentar());
    prueba.servidor(bienvenida(Vec::new(), Vec::new()));
    assert!(fin_arriba(&mut prueba).reintentando.is_empty());
    assert!(fin_arriba(&mut prueba).se_puede_reintentar());
}

#[test]
fn un_resumen_repetido_no_sale_dos_veces() {
    let mut prueba = Prueba::nueva();
    let resumen = resumen_de_ejemplo(&prueba, 5);
    prueba.servidor(MensajeServidor::ResumenLibre(resumen.clone()));
    prueba.servidor(MensajeServidor::ResumenLibre(resumen.clone()));
    // Uno solo: al cerrarlo no queda otro debajo.
    sin_guarda(&mut prueba);
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.app.dialogo.is_none());
    prueba.servidor(MensajeServidor::ResumenLibre(resumen));
    assert!(prueba.app.dialogo.is_none());
    // Otro modo sí sale.
    let otro = resumen_con(
        8,
        vec![host_del_resumen(1, "web-01", Comprobacion::Nada)],
        5,
    );
    prueba.servidor(MensajeServidor::ResumenLibre(otro));
    assert_eq!(fin_arriba(&mut prueba).resumen.modo_id, 8);
}

#[test]
fn lo_que_trae_un_resumen_hostil_se_sanea_y_se_acota() {
    let mut prueba = Prueba::con_tamano(100, 40);
    let mut hosts: Vec<ResumenHostLibre> = (0..100)
        .map(|n| host_del_resumen(1000 + n, &format!("h{n}"), Comprobacion::Nada))
        .collect();
    let mut malo = host_del_resumen(1, "web\u{1b}[2J-01\u{202E}", Comprobacion::ConCambios);
    malo.cambios = vec![CambioFoto {
        clase: ClaseCambio::Nuevo,
        grupo: Grupo::A,
        ruta: "~/.ssh/\u{1b}]52;c;AAAA\u{7}x".to_string(),
        aspectos: Aspectos::default(),
    }];
    malo.procesos = vec![ProcesoVivo {
        pid: 1,
        inicio_epoca: Some(i64::MAX),
        argumentos: "sh -c \u{9b}2J".to_string(),
    }];
    hosts.insert(0, malo);
    let mut resumen = resumen_con(7, hosts, 1);
    resumen.agentes = vec!["cla\u{7}ude".to_string()];
    prueba.servidor(MensajeServidor::ResumenLibre(resumen));
    let vista = fin_arriba(&mut prueba);
    assert_eq!(vista.resumen.hosts.len(), 64);
    let texto = prueba.texto();
    assert!(texto.contains("FIN DE LA VÍA LIBRE"), "{texto}");
    for prohibido in ['\u{1b}', '\u{7}', '\u{9b}', '\u{202E}'] {
        assert!(!texto.contains(prohibido), "{prohibido:?} en:\n{texto}");
    }
}

#[test]
fn x_sobre_una_via_libre_dice_a_que_hosts_afecta() {
    let mut prueba = Prueba::con_tamano(160, 30);
    let libre_id = prueba.dar(
        ModoAgente::Libre,
        &[DestinoModo::Etiqueta("staging".to_string())],
        60,
    );
    let mut suspendida = libre_que_acaba(libre_id, 900, "app-01", 50);
    suspendida.estado = EstadoLibre::Suspendida;
    let web = prueba.sembrado.web01;
    prueba.servidor(MensajeServidor::LibreAgentes {
        lista: vec![libre_que_acaba(libre_id, web, "web-01", 50), suspendida],
    });
    prueba.abrir_vista();
    prueba.ir_al_bloque(BloqueAgentes::Modos);
    prueba.drenar();
    prueba.tecla(KeyCode::Char('x'));
    assert!(
        prueba.app.dialogo.is_none(),
        "sin confirmar: solo quita acceso"
    );
    assert!(prueba.modo(libre_id).esta_quitado());
    assert_eq!(modos_cambiados(&prueba.drenar()), 1);
    let barra = prueba.barra();
    assert!(
        barra.contains("vía libre quitada en etiqueta staging: se cierra en web-01, app-01"),
        "{barra}"
    );
    // Sin lo que dice el servidor, los hosts del inventario que cubre (web-02
    // lleva `sin-agentes` y el escritorio no es `ssh`).
    let otra = prueba.dar(
        ModoAgente::Libre,
        &[DestinoModo::Etiqueta("staging".to_string())],
        15,
    );
    prueba.servidor(MensajeServidor::LibreAgentes { lista: Vec::new() });
    prueba.app.recargar_agentes();
    prueba.paso();
    assert_eq!(prueba.app.agentes.cursor_modos.id, Some(otra));
    prueba.tecla(KeyCode::Char('x'));
    assert!(
        prueba
            .barra()
            .contains("vía libre quitada en etiqueta staging: se cierra en web-01;"),
        "{}",
        prueba.barra()
    );
}

#[test]
fn x_mayuscula_anota_las_vias_libres_que_cerro_el_servidor() {
    let mut prueba = Prueba::nueva();
    prueba.dar(
        ModoAgente::Libre,
        &[DestinoModo::Host(prueba.sembrado.db01)],
        15,
    );
    prueba.abrir_vista();
    prueba.drenar();
    prueba.tecla(KeyCode::Char('X'));
    let cortar = corte_enviado(&prueba.drenar()).expect("CortarAgentes");
    prueba.servidor(MensajeServidor::AgentesCortados {
        peticion_id: cortar,
        pendientes: 0,
        en_curso: 0,
        libres: 1,
    });
    assert!(
        prueba
            .barra()
            .contains("Cortado: 1 modo (1 vía libre), 0 pendientes, 0 en curso"),
        "{}",
        prueba.barra()
    );
    let entradas = prueba.registro("agentes_cortados");
    assert_eq!(entradas.len(), 1);
    assert!(
        entradas[0].detalle.ends_with(" · 1 vía libre cerrada"),
        "{}",
        entradas[0].detalle
    );
}

#[test]
fn la_ayuda_dice_como_preparar_aceptar_y_olvidar_el_sudo_de_la_via_libre() {
    let mut prueba = Prueba::con_tamano(100, 50);
    prueba.abrir_vista();
    prueba.tecla(KeyCode::Char('?'));
    // Las descripciones largas continúan en la línea siguiente: se leen
    // seguidas, sin los bordes.
    let texto = prueba
        .texto()
        .lines()
        .map(|linea| linea.replace('│', " ").trim().to_string())
        .collect::<Vec<_>>()
        .join(" ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for esperado in [
        "preparar la vía libre",
        "Ctrl+K la abre",
        "aceptar un host suspendido",
        "olvidar el sudo",
        "a qué hosts afecta",
    ] {
        assert!(texto.contains(esperado), "falta «{esperado}»:\n{texto}");
    }
}
