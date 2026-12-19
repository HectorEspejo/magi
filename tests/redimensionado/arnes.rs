//! Arnés de las pruebas de la Fase 7: una App sin hilos, sin red y sin
//! servidor, pintada sobre un `TestBackend` que cuenta las limpiezas.

use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::backend::{Backend, ClearType, TestBackend, WindowSize};
use ratatui::buffer::Cell;
use ratatui::layout::{Position, Size};
use ratatui::Terminal;
use tokio::sync::mpsc;

use magi::app::{App, Evento};
use magi::protocolo::{EstadoSesionRemota, InfoSesion, MensajeCliente, MensajeServidor};
use magi::tema::Tema;

use crate::comun;

/// `TestBackend` que cuenta las limpiezas de pantalla. Las limpiezas seguidas
/// (ratatui limpia dos veces al encoger en horizontal) cuentan como una.
pub struct BackendContador {
    pub interior: TestBackend,
    pub limpiezas: usize,
    /// Cuándo se limpió por última vez (para medir la tardanza del repintado).
    pub ultima_limpieza: Option<Instant>,
    ultima_fue_limpieza: bool,
}

impl BackendContador {
    pub fn new(cols: u16, filas: u16) -> Self {
        Self {
            interior: TestBackend::new(cols, filas),
            limpiezas: 0,
            ultima_limpieza: None,
            ultima_fue_limpieza: false,
        }
    }

    fn limpieza(&mut self) {
        if !self.ultima_fue_limpieza {
            self.limpiezas += 1;
            self.ultima_limpieza = Some(Instant::now());
        }
        self.ultima_fue_limpieza = true;
    }
}

impl Backend for BackendContador {
    type Error = <TestBackend as Backend>::Error;

    fn draw<'a, I>(&mut self, content: I) -> Result<(), Self::Error>
    where
        I: Iterator<Item = (u16, u16, &'a Cell)>,
    {
        self.ultima_fue_limpieza = false;
        self.interior.draw(content)
    }

    fn hide_cursor(&mut self) -> Result<(), Self::Error> {
        self.interior.hide_cursor()
    }

    fn show_cursor(&mut self) -> Result<(), Self::Error> {
        self.interior.show_cursor()
    }

    fn get_cursor_position(&mut self) -> Result<Position, Self::Error> {
        self.interior.get_cursor_position()
    }

    fn set_cursor_position<P: Into<Position>>(&mut self, position: P) -> Result<(), Self::Error> {
        self.interior.set_cursor_position(position)
    }

    fn clear(&mut self) -> Result<(), Self::Error> {
        self.limpieza();
        self.interior.clear()
    }

    fn clear_region(&mut self, clear_type: ClearType) -> Result<(), Self::Error> {
        if clear_type == ClearType::All {
            self.limpieza();
        }
        self.interior.clear_region(clear_type)
    }

    fn size(&self) -> Result<Size, Self::Error> {
        self.interior.size()
    }

    fn window_size(&mut self) -> Result<WindowSize, Self::Error> {
        self.interior.window_size()
    }

    fn flush(&mut self) -> Result<(), Self::Error> {
        self.interior.flush()
    }
}

/// Una App de prueba con su terminal y lo que envía al servidor.
pub struct AppPrueba {
    pub app: App,
    pub enviados: mpsc::UnboundedReceiver<MensajeCliente>,
    pub terminal: Terminal<BackendContador>,
    /// Directorio temporal de la prueba: vive tanto como la App.
    pub _entorno: comun::Entorno,
}

/// Las fechas absolutas se pintan en hora local: todas las pruebas en UTC.
fn fijar_zona_horaria() {
    static UNA_VEZ: std::sync::Once = std::sync::Once::new();
    UNA_VEZ.call_once(|| std::env::set_var("TZ", "UTC"));
}

/// Entorno aislado con una ruta de longitud fija (`/tmp/magiXXXXXX`): la ruta
/// sale en algunas vistas y no debe mover las columnas de una máquina a otra.
pub fn entorno_fijo() -> comun::Entorno {
    let temporal = tempfile::Builder::new()
        .prefix("magi")
        .rand_bytes(6)
        .tempdir_in("/tmp")
        .expect("directorio temporal");
    let raiz = temporal.path().to_path_buf();
    let mut config = magi::config::Config::default();
    config.servidor.gracia_apagado_seg = 1;
    comun::Entorno {
        _temporal: temporal,
        rutas: magi::config::Rutas {
            datos: raiz.join("datos"),
            config: raiz.join("config"),
            estado: raiz.join("estado"),
            hogar: raiz.join("hogar"),
            runtime: raiz.join("runtime"),
        },
        config,
    }
}

/// Tema ASCII degradado (`MAGI_ASCII=1`).
pub fn tema_ascii() -> Tema {
    let mut tema = Tema::respaldo();
    tema.ascii = true;
    tema.glifos = magi::tema::Glifos::ascii();
    tema
}

impl AppPrueba {
    pub fn nueva(cols: u16, filas: u16) -> Self {
        Self::con_entorno(comun::entorno(), cols, filas)
    }

    /// App con los datos de la semilla (hosts, sondeos, túneles…).
    pub fn con_semilla(cols: u16, filas: u16) -> (Self, crate::semilla::Sembrado) {
        Self::con_semilla_y_tema(cols, filas, Tema::respaldo())
    }

    pub fn con_semilla_y_tema(
        cols: u16,
        filas: u16,
        tema: Tema,
    ) -> (Self, crate::semilla::Sembrado) {
        fijar_zona_horaria();
        let entorno = entorno_fijo();
        let sembrado = crate::semilla::sembrar(&entorno.rutas);
        (
            Self::con_entorno_y_tema(entorno, cols, filas, tema),
            sembrado,
        )
    }

    /// App con la semilla y, además, los escritorios remotos (Fase 12).
    pub fn con_semilla_de_escritorios(
        cols: u16,
        filas: u16,
    ) -> (
        Self,
        crate::semilla::Sembrado,
        crate::semilla::EscritoriosSembrados,
    ) {
        Self::con_semilla_de_escritorios_y_tema(cols, filas, Tema::respaldo())
    }

    pub fn con_semilla_de_escritorios_y_tema(
        cols: u16,
        filas: u16,
        tema: Tema,
    ) -> (
        Self,
        crate::semilla::Sembrado,
        crate::semilla::EscritoriosSembrados,
    ) {
        fijar_zona_horaria();
        let entorno = entorno_fijo();
        let sembrado = crate::semilla::sembrar(&entorno.rutas);
        let escritorios = crate::semilla::sembrar_escritorios(&entorno.rutas);
        (
            Self::con_entorno_y_tema(entorno, cols, filas, tema),
            sembrado,
            escritorios,
        )
    }

    pub fn con_entorno(entorno: comun::Entorno, cols: u16, filas: u16) -> Self {
        Self::con_entorno_y_tema(entorno, cols, filas, Tema::respaldo())
    }

    pub fn con_entorno_y_tema(entorno: comun::Entorno, cols: u16, filas: u16, tema: Tema) -> Self {
        fijar_zona_horaria();
        let almacen = magi::almacen::abrir(&entorno.rutas.base_datos()).expect("almacén");
        let (mut app, enviados) =
            App::de_prueba(entorno.rutas.clone(), entorno.config.clone(), tema, almacen)
                .expect("app de prueba");
        let mut terminal = Terminal::new(BackendContador::new(cols, filas)).expect("terminal");
        app.iniciar_pintado(&mut terminal).expect("primer pintado");
        Self {
            app,
            enviados,
            terminal,
            _entorno: entorno,
        }
    }

    /// La terminal cambia de tamaño (como haría Alacritty) y llega el evento.
    pub fn redimensionar_en(&mut self, cols: u16, filas: u16, ahora: Instant) {
        self.terminal.backend_mut().interior.resize(cols, filas);
        self.app
            .procesar_en(Evento::Redimension(cols, filas), ahora);
    }

    /// Redimensiona y deja pasar la agrupación: el tamaño queda aplicado.
    pub fn redimensionar(&mut self, cols: u16, filas: u16) {
        let ahora = Instant::now();
        self.redimensionar_en(cols, filas, ahora);
        self.paso_en(ahora + Duration::from_millis(60));
    }

    pub fn paso_en(&mut self, ahora: Instant) {
        self.app.paso(&mut self.terminal, ahora).expect("paso");
    }

    /// Procesa un evento y pinta lo que haya cambiado.
    pub fn evento(&mut self, evento: Evento) {
        self.app.procesar(evento);
        self.paso_en(Instant::now());
    }

    pub fn tecla(&mut self, codigo: KeyCode) {
        self.evento(Evento::Tecla(KeyEvent::new(codigo, KeyModifiers::NONE)));
    }

    pub fn tecla_con(&mut self, codigo: KeyCode, modificadores: KeyModifiers) {
        self.evento(Evento::Tecla(KeyEvent::new(codigo, modificadores)));
    }

    pub fn servidor(&mut self, mensaje: MensajeServidor) {
        self.evento(Evento::Servidor(mensaje));
    }

    /// Lo enviado al servidor desde la última llamada.
    pub fn enviados(&mut self) -> Vec<MensajeCliente> {
        let mut mensajes = Vec::new();
        while let Ok(mensaje) = self.enviados.try_recv() {
            mensajes.push(mensaje);
        }
        mensajes
    }

    /// Solo los `Redimensionar` enviados desde la última llamada.
    pub fn redimensionares(&mut self) -> Vec<(u32, u16, u16)> {
        self.enviados()
            .into_iter()
            .filter_map(|mensaje| match mensaje {
                MensajeCliente::Redimensionar {
                    sesion_id,
                    cols,
                    filas,
                } => Some((sesion_id, cols, filas)),
                _ => None,
            })
            .collect()
    }

    /// Tamaño del búfer pintado.
    pub fn tamano_pintado(&self) -> (u16, u16) {
        let area = self.terminal.backend().interior.buffer().area;
        (area.width, area.height)
    }

    /// Texto pintado, una línea por fila.
    pub fn texto(&self) -> String {
        texto_de(&self.terminal.backend().interior)
    }

    /// Compara lo pintado con la instantánea `nombre` de `tests/snapshots/`.
    /// Las rutas temporales se sustituyen por `[tmp]`.
    pub fn instantanea(&self, nombre: &str) {
        let texto = self.texto();
        let mut ajustes = insta::Settings::clone_current();
        ajustes.set_snapshot_path("../snapshots");
        ajustes.set_prepend_module_to_snapshot(false);
        ajustes.set_omit_expression(true);
        ajustes.add_filter(r"/tmp/magi[A-Za-z0-9]{6}", "[tmp]");
        // Antigüedades relativas a la hora real: mismo ancho, sin el número.
        ajustes.add_filter(r"hace \d\d s", "hace NN s");
        ajustes.add_filter(r"hace \d s", "hace N s");
        ajustes.bind(|| insta::assert_snapshot!(nombre, texto));
    }

    /// Redimensiona y comprueba lo que toda vista debe cumplir: sin pánico,
    /// pintado al tamaño nuevo y la selección de las listas a la vista.
    pub fn pasar_por(&mut self, cols: u16, filas: u16) {
        self.redimensionar(cols, filas);
        assert_eq!(self.tamano_pintado(), (cols, filas));
        self.comprobar_listas();
    }

    /// Toda lista pintada deja su selección a la vista y no tiene huecos al
    /// final.
    pub fn comprobar_listas(&self) {
        use magi::ui::disposicion::Lista;
        let disposicion = self.app.disposicion();
        for lista in [
            Lista::Hosts,
            Lista::Flota,
            Lista::Sesiones,
            Lista::Identidades,
            Lista::Registro,
            Lista::ArchivosLocal,
            Lista::ArchivosRemoto,
            Lista::Transferencias,
            Lista::Tuneles,
            Lista::Sincronizacion,
            Lista::Conflictos,
            Lista::Snippets,
            Lista::Paleta,
            Lista::ResultadosEjecuciones,
            Lista::ResultadosHosts,
            Lista::VisorSalida,
            Lista::VisorErrores,
            Lista::DeliberacionHosts,
            Lista::VistaPrevia,
            Lista::Modal,
            Lista::Ayuda,
            Lista::AgentesPeticiones,
            Lista::AgentesModos,
            Lista::AgentesConectados,
            Lista::AgentesActividad,
        ] {
            if let Some(ventana) = disposicion.lista(lista) {
                assert!(
                    ventana.inicio <= ventana.total.saturating_sub(ventana.filas),
                    "{lista:?} con hueco al final: {ventana:?}"
                );
            }
        }
    }

    /// Da al cliente la bienvenida del servidor con estas sesiones abiertas.
    pub fn bienvenida(&mut self, sesiones: Vec<InfoSesion>) {
        self.servidor(bienvenida(1, sesiones));
    }

    /// Entra en la vista Sesión con la primera pestaña adjunta.
    pub fn entrar_en_sesion(&mut self, sesiones: Vec<InfoSesion>) {
        self.bienvenida(sesiones);
        self.tecla(KeyCode::F(3));
        self.tecla(KeyCode::Enter);
        assert_eq!(self.app.vista, magi::ui::Vista::Sesion);
    }
}

pub fn texto_de(backend: &TestBackend) -> String {
    let buffer = backend.buffer();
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

pub fn bienvenida(cliente_id: u32, sesiones: Vec<InfoSesion>) -> MensajeServidor {
    MensajeServidor::Bienvenida {
        peticiones_agente: Vec::new(),
        version: magi::protocolo::VERSION_PROTOCOLO,
        version_app: "1.0.0".to_string(),
        pid: 4242,
        cliente_id,
        clientes: 1,
        sesiones,
        transferencias: Vec::new(),
        tuneles: Vec::new(),
        ejecuciones: Vec::new(),
        acciones_servicio: Vec::new(),
        tuneles_temporales: Vec::new(),
    }
}

/// Una sesión abierta del servidor, tal como llega en la difusión.
pub fn sesion(id: u32, host: &str) -> InfoSesion {
    InfoSesion {
        id,
        nombre: host.to_string(),
        host_id: i64::from(id),
        host_nombre: host.to_string(),
        estado: EstadoSesionRemota::Abierta,
        motivo: None,
        identidad: "clave".to_string(),
        abierta_en: 0,
        ventanas: 1,
        actividad_no_vista: false,
        reconexion: None,
        titulo: None,
        aviso: None,
        tmux: None,
        escritura_varios: false,
    }
}
