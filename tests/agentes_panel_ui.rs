//! Pruebas del panel de agentes de la pestaña (Fase 18b, informe §4.4, §4.6,
//! §6.2 y §6.5; checklist, «Panel de agentes en la pestaña» y los ítems 35, 46
//! y 66) de punta a punta, sin hilos, red ni servidor: `App::de_prueba`, el
//! bucle real (`paso`) sobre un `TestBackend` y los mensajes del servidor
//! inyectados a mano, como `agentes_aprobacion_ui`, más una Sesión con sus
//! pestañas (`Bienvenida` y `F3`, como `terminal_ui`).
//!
//! Cubren lo de T164: `prefijo k` abre el panel encima del terminal y nada lo
//! abre solo; ninguna tecla ni pegado se cuela entre el panel y el terminal
//! (tampoco la de cierre, ni tras un cierre que la persona no pidió, ni con la
//! contraseña a medias y la petición cancelada: «YA NO PENDIENTE»); el ratón
//! no llega al remoto con el panel, otro diálogo o la deliberación encima. Y lo
//! del panel: la petición elegida se ve entera y `Ctrl+K` aprueba solo lo
//! pintado entero, con el número del aviso del arranque; con sudo, la
//! contraseña y las dos opciones de la vía libre; `x` con motivo; la misma cola
//! que la vista Agentes («ya resuelta» para el segundo); `m` con el destino
//! fijo, «también lo cubre», PREPARADO de un host, la vía libre propia que se
//! renueva y `x` que quita el suyo; `t`, `s` y `a`; ÚLTIMO; el resumen FIN en
//! la barra y en el panel, que deja de avisarse visto allí; la barra de la
//! Sesión con `^] k` y `^] a` (nunca la orden ni la ruta); el escritorio; la
//! ayuda y la paleta; y la deliberación MAGI que sale del panel y el panel que
//! vuelve.
//!
//!
//! Desde la revisión de cierre de la 18b, también lo tecleado donde la elegida
//! no tiene campo: mientras carga y con la contraseña de sudo en memoria, la
//! contraseña tecleada de corrido no cae en los atajos (`q`, `t`, `m`…) ni en
//! `x`, cuyo motivo llegaría al agente (C-1 y C-2); y que cerrar el panel solo
//! da por visto el resumen FIN que se pintó entero (C-3). La guarda tras `↵` en
//! la elegida obsoleta, que una prueba documentaba como fallo pendiente, ya
//! está corregida y su prueba es de regresión (C-4).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use ratatui::backend::TestBackend;
use ratatui::Terminal;

use magi::agentes::foto::{Aspectos, Calculadora, CambioFoto, ClaseCambio, Grupo};
use magi::agentes::peticiones::{
    AvisoArranque, Bloqueo, Comprobacion, EstadoLibre, HostPreparado, InfoActividadAgente,
    InfoLibreHost, MotivoFin, NecesidadSudo, RecuentosLibre, ResumenHostLibre, ResumenLibre,
    SudoLibre,
};
use magi::agentes::protocolo::EstadoPeticion;
use magi::almacen::agentes::{DestinoModo, ModoAgente, ModoDado};
use magi::app::agentes::dialogos::DialogoAgentes;
use magi::app::agentes_aprobacion::{DialogoAprobacion, FaseAprobacion};
use magi::app::agentes_panel::{ClaveFila, PanelAgentes};
use magi::app::servicios::MemoriaSudo;
use magi::app::{App, Dialogo, Evento};
use magi::config::{Config, Rutas};
use magi::escritorio::{EstadoEscritorio, InfoEscritorio, TipoHost};
use magi::modelo::{DatosHost, Origen, ResultadoSondeo, Sondeo};
use magi::protocolo::{
    DecisionAgente, DetallePeticionAgente, EstadoSesionRemota, InfoPeticionAgente, InfoSesion,
    MensajeCliente, MensajeServidor, PlanDeliberacionAgente, ResolucionAgente, RANGO_AGENTES,
};
use magi::servidor::puerta_libre::{self, FuenteProcesos, SudoPreparado};
use magi::tema::Tema;
use magi::ui::Vista;
use magi_nucleo::deliberacion::DatosVerificaciones;
use zeroize::Zeroizing;

// ---------------------------------------------------------------- arnés

/// Una ventana de prueba con web-01 (etiqueta `staging`) y db-01 en el grupo
/// `produccion`, app-01 suelto y win-01, un escritorio RDP.
struct Prueba {
    app: App,
    terminal: Terminal<TestBackend>,
    enviados: tokio::sync::mpsc::UnboundedReceiver<MensajeCliente>,
    web: i64,
    db: i64,
    app01: i64,
    win: i64,
    produccion: i64,
    _temporal: tempfile::TempDir,
}

impl Prueba {
    fn nueva(cols: u16, filas: u16) -> Self {
        let temporal = tempfile::Builder::new()
            .prefix("magipnl")
            .tempdir()
            .expect("directorio temporal");
        let raiz = temporal.path().to_path_buf();
        let rutas = Rutas {
            datos: raiz.join("datos"),
            config: raiz.join("config"),
            estado: raiz.join("estado"),
            hogar: raiz.join("hogar"),
            runtime: raiz.join("runtime"),
        };
        let almacen = magi::almacen::abrir(&rutas.base_datos()).expect("almacén");
        let conexion = almacen.conexion();
        let produccion = magi::almacen::grupos::crear(conexion, "produccion").expect("grupo");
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
                datos.direccion = "192.0.2.30".to_string();
                datos.puerto = 3389;
            }
            magi::almacen::hosts::crear(conexion, &datos, Origen::Manual).expect("host de prueba")
        };
        let web = crear("web-01", &["staging"], Some(produccion), false);
        let db = crear("db-01", &[], Some(produccion), false);
        let app01 = crear("app-01", &[], None, false);
        let win = crear("win-01", &[], None, true);
        let (mut app, enviados) =
            App::de_prueba(rutas, Config::default(), Tema::respaldo(), almacen)
                .expect("app de prueba");
        let mut terminal = Terminal::new(TestBackend::new(cols, filas)).expect("terminal");
        app.iniciar_pintado(&mut terminal).expect("pintado");
        Self {
            app,
            terminal,
            enviados,
            web,
            db,
            app01,
            win,
            produccion,
            _temporal: temporal,
        }
    }

    fn paso(&mut self) {
        self.app
            .paso(&mut self.terminal, Instant::now())
            .expect("paso");
    }

    fn tecla(&mut self, codigo: KeyCode) {
        self.tecla_con(codigo, KeyModifiers::NONE);
    }

    fn tecla_con(&mut self, codigo: KeyCode, modificadores: KeyModifiers) {
        self.app
            .procesar(Evento::Tecla(KeyEvent::new(codigo, modificadores)));
        self.paso();
    }

    fn ctrl_k(&mut self) {
        self.tecla_con(KeyCode::Char('k'), KeyModifiers::CONTROL);
    }

    /// El prefijo de siempre (`Ctrl+]`) y una tecla.
    fn prefijo(&mut self, codigo: KeyCode) {
        self.tecla_con(KeyCode::Char(']'), KeyModifiers::CONTROL);
        self.tecla(codigo);
    }

    fn escribir(&mut self, texto: &str) {
        for caracter in texto.chars() {
            self.tecla(KeyCode::Char(caracter));
        }
    }

    fn pegar(&mut self, texto: &str) {
        self.evento(Evento::Pegado(texto.to_string()));
    }

    fn raton(&mut self, kind: MouseEventKind, columna: u16, fila: u16) {
        self.evento(Evento::Raton(MouseEvent {
            kind,
            column: columna,
            row: fila,
            modifiers: KeyModifiers::NONE,
        }));
    }

    /// Un clic, la rueda y un arrastre dentro del primer panel de la Sesión.
    fn raton_en_el_terminal(&mut self) {
        let (_, rect) = self.app.disposicion().panes[0];
        self.raton(
            MouseEventKind::Down(MouseButton::Left),
            rect.x + 2,
            rect.y + 2,
        );
        self.raton(MouseEventKind::ScrollUp, rect.x + 3, rect.y + 3);
        self.raton(
            MouseEventKind::Drag(MouseButton::Left),
            rect.x + 4,
            rect.y + 2,
        );
        self.raton(
            MouseEventKind::Up(MouseButton::Left),
            rect.x + 4,
            rect.y + 2,
        );
    }

    fn evento(&mut self, evento: Evento) {
        self.app.procesar(evento);
        self.paso();
    }

    fn servidor(&mut self, mensaje: MensajeServidor) {
        self.evento(Evento::Servidor(mensaje));
    }

    fn peticiones(&mut self, lista: Vec<InfoPeticionAgente>) {
        self.servidor(MensajeServidor::PeticionesAgente { lista });
    }

    fn drenar(&mut self) -> Vec<MensajeCliente> {
        let mut mensajes = Vec::new();
        while let Ok(mensaje) = self.enviados.try_recv() {
            mensajes.push(mensaje);
        }
        mensajes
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

    fn mensaje(&self) -> String {
        self.app
            .mensaje
            .as_ref()
            .map(|mensaje| mensaje.texto.clone())
            .unwrap_or_default()
    }

    /// La Sesión con estas pestañas de terminal (`(sesion_id, host_id,
    /// nombre)`), la primera enfocada; con dos, lado a lado.
    fn en_sesion(&mut self, pestanas: &[(u32, i64, &str)]) {
        let sesiones = pestanas
            .iter()
            .map(|(id, host_id, nombre)| sesion(*id, *host_id, nombre))
            .collect();
        self.servidor(bienvenida(sesiones));
        self.tecla(KeyCode::F(3));
        self.tecla(KeyCode::Enter);
        assert_eq!(self.app.vista, Vista::Sesion, "{}", self.texto());
        if pestanas.len() > 1 {
            self.prefijo(KeyCode::Char(' '));
            assert_eq!(self.app.paneles_visibles().len(), 2);
        }
        assert_eq!(
            self.app.pestana_enfocada().map(|pestana| pestana.host_id),
            Some(pestanas[0].1)
        );
        self.drenar();
        self.sin_mensaje();
    }

    /// Quita el mensaje de la barra («disposición lado a lado»…), que pasa por
    /// delante de los avisos de agentes, y repinta.
    fn sin_mensaje(&mut self) {
        self.app.mensaje = None;
        self.app
            .iniciar_pintado(&mut self.terminal)
            .expect("pintado");
    }

    /// El remoto de una pestaña escribe estos bytes (activa modos: el pegado
    /// entre corchetes, el ratón…).
    fn volcar(&mut self, sesion_id: u32, bytes: &str) {
        self.app
            .pantallas
            .volcar(sesion_id, 20, 80, bytes.as_bytes());
        self.evento(Evento::Pantallas(vec![sesion_id]));
    }

    /// El panel de agentes de arriba (falla si no lo es).
    fn panel(&self) -> &PanelAgentes {
        match &self.app.dialogo {
            Some(Dialogo::PanelAgentes(panel)) => panel,
            _ => panic!("arriba no está el panel de agentes:\n{}", self.texto()),
        }
    }

    fn panel_arriba(&self) -> bool {
        matches!(self.app.dialogo, Some(Dialogo::PanelAgentes(_)))
    }

    fn elegida(&self) -> Option<&DialogoAprobacion> {
        self.panel().elegida.as_deref()
    }

    fn fase(&self) -> Option<FaseAprobacion> {
        self.elegida().map(|elegida| elegida.fase)
    }

    /// La guarda del panel dura todavía un buen rato, para que lo que se teclea
    /// después caiga dentro aunque la máquina vaya lenta.
    fn alargar_guarda(&mut self) {
        if let Some(Dialogo::PanelAgentes(panel)) = self.app.dialogo.as_mut() {
            assert!(panel.guarda.hasta.is_some(), "la guarda no está armada");
            panel.guarda.hasta = Some(Instant::now() + Duration::from_secs(30));
        }
    }

    /// La guarda del panel vence ya (el reloj es un dato: sin dormir).
    fn vencer_guarda(&mut self) {
        if let Some(Dialogo::PanelAgentes(panel)) = self.app.dialogo.as_mut() {
            panel.guarda.hasta = Some(Instant::now() - Duration::from_millis(1));
        }
    }

    /// Contesta el detalle que la ventana acaba de pedir para esa petición.
    fn contestar(&mut self, detalle: DetallePeticionAgente) {
        let enviados = self.drenar();
        let peticion_id = detalle_pedido(&enviados, detalle.peticion)
            .unwrap_or_else(|| panic!("no se pidió el detalle: {enviados:?}"));
        self.servidor(MensajeServidor::DetallePeticion {
            peticion_id,
            detalle: Some(detalle),
        });
    }

    /// `prefijo k` con esta petición pendiente en el host y su detalle ya
    /// llegado.
    fn abrir_con(&mut self, detalle: DetallePeticionAgente) {
        self.prefijo(KeyCode::Char('k'));
        self.contestar(detalle);
        assert_eq!(
            self.fase(),
            Some(FaseAprobacion::Revisando),
            "{}",
            self.texto()
        );
    }

    /// Apunta los renglones de la región de la petición elegida que se ven
    /// ahora (lo que va debajo de «Orden:» o «Cambios:»), sin el borde ni la marca de
    /// continuación, por su posición en el texto: el desplazamiento de la
    /// elegida más su fila.
    fn apuntar_region(&self, vistos: &mut BTreeMap<usize, String>) {
        let desde = self.elegida().expect("la elegida").desplazamiento;
        let texto = self.texto();
        let lineas: Vec<&str> = texto.lines().collect();
        let Some(etiqueta) = lineas.iter().position(|linea| {
            ["Orden:", "Cambios:", "Comando:"]
                .iter()
                .any(|marca| linea.contains(marca))
        }) else {
            return;
        };
        for (fila, linea) in lineas[etiqueta + 1..].iter().enumerate() {
            let interior = linea.trim_matches(|c: char| c == '│' || c.is_whitespace());
            let fin = ["Permiso", "Contraseña de sudo", "Pedida", "─", "├", "└"];
            if fin.iter().any(|marca| interior.starts_with(marca)) {
                break;
            }
            let sin_marca = interior.trim_start_matches('↪').trim().to_string();
            vistos.insert(desde + fila, sin_marca);
        }
    }

    /// Da un modo por `minutos` desde ahora y devuelve su id.
    fn dar(&self, modo: ModoAgente, destinos: &[DestinoModo], minutos: u32) -> i64 {
        self.app
            .almacen
            .dar_modo_agentes(modo, destinos, minutos)
            .expect("modo de prueba")
    }

    fn modo(&self, id: i64) -> ModoDado {
        self.app
            .almacen
            .obtener_modo_agentes(id)
            .expect("almacén")
            .expect("el modo existe")
    }

    fn vigentes(&self) -> Vec<ModoDado> {
        self.app
            .almacen
            .listar_modos_agentes()
            .expect("modos")
            .into_iter()
            .filter(|modo| !modo.esta_quitado())
            .collect()
    }

    /// ¿Está en rojo (crítico) la celda donde empieza `aguja` en pantalla?
    fn en_rojo(&self, aguja: &str) -> bool {
        let buffer = self.terminal.backend().buffer();
        let critico = Tema::respaldo().paleta.critico;
        for y in 0..buffer.area.height {
            let mut linea = String::new();
            let mut columnas = Vec::new();
            for x in 0..buffer.area.width {
                let simbolo = buffer[(x, y)].symbol();
                for _ in simbolo.chars() {
                    columnas.push(x);
                }
                linea.push_str(simbolo);
            }
            if let Some(byte) = linea.find(aguja) {
                let caracter = linea[..byte].chars().count();
                return buffer[(columnas[caracter], y)].fg == critico;
            }
        }
        false
    }
}

// ------------------------------------------------------------- piezas

fn agente(n: u64) -> u64 {
    RANGO_AGENTES + n
}

/// La hora de las peticiones de prueba: una sola por proceso, porque la lista
/// y el detalle de una petición llevan la misma fecha de creación (la ventana
/// la compara para saber que es la misma petición).
fn ahora() -> i64 {
    static AHORA: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *AHORA.get_or_init(|| chrono::Utc::now().timestamp())
}

/// Una contraseña de sudo de prueba, armada por trozos (no es de nadie).
fn clave_de_prueba() -> String {
    format!("{}{}", "clave-de-", "ejemplo-9")
}

fn bienvenida(sesiones: Vec<InfoSesion>) -> MensajeServidor {
    MensajeServidor::Bienvenida {
        peticiones_agente: Vec::new(),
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

fn sesion(id: u32, host_id: i64, host: &str) -> InfoSesion {
    InfoSesion {
        id,
        nombre: host.to_string(),
        host_id,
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

/// La fila de la lista de un detalle: la misma petición, con los mismos datos
/// (el resumen es lo que el servidor saca de la orden o de la ruta).
fn info_de(detalle: &DetallePeticionAgente, estado: EstadoPeticion) -> InfoPeticionAgente {
    InfoPeticionAgente {
        id: detalle.peticion,
        agente: detalle.agente.clone(),
        host_id: detalle.host_id,
        host: detalle.host.clone(),
        herramienta: detalle.herramienta.clone(),
        modo: detalle.modo.clone(),
        resumen: detalle
            .orden
            .clone()
            .or_else(|| detalle.ruta.clone())
            .or_else(|| detalle.accion.clone())
            .unwrap_or_else(|| "lo que sea".to_string()),
        creada_epoca: detalle.creada_epoca,
        caduca_epoca: detalle.caduca_epoca,
        delibera: detalle.plan.is_some(),
        sudo: detalle.sudo,
        estado,
        libre: detalle.libre,
        sudo_libre: detalle.sudo_libre,
        aviso_arranque: detalle.aviso_arranque.clone(),
    }
}

fn pendiente(detalle: &DetallePeticionAgente) -> InfoPeticionAgente {
    info_de(detalle, EstadoPeticion::Pendiente)
}

fn base(
    peticion: u64,
    host_id: i64,
    host: &str,
    herramienta: &str,
    sudo: NecesidadSudo,
) -> DetallePeticionAgente {
    DetallePeticionAgente {
        ruta_real: None,
        peticion,
        agente: "claude".to_string(),
        host_id,
        host: host.to_string(),
        herramienta: herramienta.to_string(),
        modo: "con_aprobacion".to_string(),
        creada_epoca: ahora() - 100,
        caduca_epoca: ahora() + 500,
        sudo,
        orden: None,
        plazo_seg: None,
        ruta: None,
        cabecera: None,
        diff: None,
        bytes_antes: None,
        bytes_despues: None,
        sha256_actual: None,
        objetivo: None,
        accion: None,
        snippet: None,
        comando: None,
        plan: None,
        libre: false,
        sudo_libre: false,
        aviso_arranque: None,
    }
}

/// Una orden de claude en web-01.
fn orden(peticion: u64, host_id: i64, texto: &str, sudo: NecesidadSudo) -> DetallePeticionAgente {
    DetallePeticionAgente {
        orden: Some(texto.to_string()),
        plazo_seg: Some(60),
        ..base(peticion, host_id, "web-01", "ejecutar", sudo)
    }
}

/// Lo mismo con la vía libre abierta en el host: el permiso de sudo de la vía
/// libre (las dos opciones).
fn con_via_libre(detalle: DetallePeticionAgente) -> DetallePeticionAgente {
    DetallePeticionAgente {
        modo: "libre".to_string(),
        libre: true,
        sudo_libre: true,
        ..detalle
    }
}

/// Una escritura de claude en un host, con su ruta y su diff.
fn escritura(peticion: u64, host_id: i64, host: &str) -> DetallePeticionAgente {
    DetallePeticionAgente {
        ruta: Some("/etc/nginx/sites-available/app.conf".to_string()),
        cabecera: Some("644 root:root".to_string()),
        diff: Some("@@ -1,2 +1,2 @@\n server {\n-    listen 80;\n+    listen 8080;\n".to_string()),
        bytes_antes: Some(1229),
        bytes_despues: Some(1231),
        sha256_actual: Some(
            "4f9c0a1b2c3d4e5f60718293a4b5c6d7e8f9a0b1c2d3e4f5061728394a5be21a".to_string(),
        ),
        ..base(
            peticion,
            host_id,
            host,
            "escribir_fichero",
            NecesidadSudo::No,
        )
    }
}

/// Una acción de servicio que delibera (deja algo parado).
fn servicio_deliberado(peticion: u64, host_id: i64, accion: &str) -> DetallePeticionAgente {
    let mut detalle = DetallePeticionAgente {
        objetivo: Some("unidad nginx.service".to_string()),
        accion: Some(accion.to_string()),
        ..base(
            peticion,
            host_id,
            "web-01",
            "accion_servicio",
            NecesidadSudo::No,
        )
    };
    detalle.plan = Some(PlanDeliberacionAgente {
        accion: format!("{accion} nginx.service → web-01"),
        hosts: vec![(host_id, "web-01".to_string())],
        snippet_id: None,
    });
    detalle
}

/// El aviso de que el arranque de web-01 cambió desde que se abrió la vía
/// libre (va al final de lo que se aprueba).
fn aviso_bashrc(n: u32) -> AvisoArranque {
    AvisoArranque {
        cambios: vec![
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
                ruta: "~/.local/bin/sudo".to_string(),
                aspectos: Aspectos::default(),
            },
        ],
        mas: 3,
        n,
        ..AvisoArranque::default()
    }
}

fn aprobada(peticion_id: u64, peticion: u64) -> MensajeServidor {
    resuelta(peticion_id, peticion, EstadoPeticion::EnCurso, None)
}

fn resuelta(
    peticion_id: u64,
    peticion: u64,
    estado: EstadoPeticion,
    mensaje: Option<&str>,
) -> MensajeServidor {
    MensajeServidor::PeticionAgenteResuelta {
        peticion_id,
        peticion,
        resolucion: ResolucionAgente {
            estado,
            codigo: None,
            mensaje: mensaje.map(str::to_string),
        },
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
        hasta_epoca: ahora() + 3_600,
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

/// Un host ✓ al preparar la vía libre (bloqueo con setpriv, sudo con
/// contraseña), clasificado como lo clasifica el servidor.
fn verde(host_id: i64, host: &str) -> HostPreparado {
    puerta_libre::clasificar_preparacion(
        host_id,
        host,
        false,
        &Ok(puerta_libre::Preparacion {
            epoca_host: 1_700_000_000,
            root: false,
            grupos_root: Vec::new(),
            bloqueo: Bloqueo::Setpriv,
            sudo: SudoPreparado::ConClave,
            calculadora: Calculadora::Sha256sum,
            procesos: FuenteProcesos::Proc,
            escribibles: Vec::new(),
            ptrace: magi::protocolo::Ptrace::Cerrado,
        }),
    )
}

/// Un host del resumen FIN: escribió una ruta y cambió `~/.bashrc`.
fn host_del_resumen(host_id: i64, host: &str, ruta: &str) -> ResumenHostLibre {
    ResumenHostLibre {
        host_id,
        host: host.to_string(),
        recuentos: RecuentosLibre {
            ordenes_libres: 4,
            escrituras: 1,
            ..RecuentosLibre::default()
        },
        sudo_ventana: false,
        rutas_escritas: vec![ruta.to_string()],
        acciones: Vec::new(),
        snippets: Vec::new(),
        comprobacion: Comprobacion::ConCambios,
        cambios: vec![CambioFoto {
            clase: ClaseCambio::Cambiado,
            grupo: Grupo::B,
            ruta: "~/.bashrc".to_string(),
            aspectos: Aspectos {
                contenido: true,
                ..Aspectos::default()
            },
        }],
        cambios_mas: 0,
        procesos: Vec::new(),
        procesos_mas: 0,
        procesos_disponibles: true,
        sin_hash: false,
        sin_mirar: 0,
        grupos_sin_comprobar: Vec::new(),
        en_rojo: true,
        retenida: false,
        ptrace: magi::protocolo::Ptrace::Cerrado,
    }
}

fn resumen(modo_id: i64, hosts: Vec<ResumenHostLibre>) -> ResumenLibre {
    ResumenLibre {
        modo_id,
        desde_epoca: ahora() - 3_600,
        hasta_epoca: ahora() - 60,
        motivo: MotivoFin::Caducado,
        agentes: vec!["claude".to_string()],
        hosts,
        generado_epoca: ahora(),
    }
}

fn verificar_salud(prueba: &mut Prueba, host_id: i64) {
    prueba
        .app
        .almacen
        .guardar_verificaciones(
            host_id,
            &DatosVerificaciones {
                salud: true,
                ..DatosVerificaciones::default()
            },
        )
        .expect("verificaciones");
    prueba.app.procesar(Evento::Sondeo(Sondeo {
        host_id,
        fecha: (chrono::Utc::now() - chrono::Duration::seconds(30))
            .format("%Y-%m-%dT%H:%M:%S+00:00")
            .to_string(),
        resultado: ResultadoSondeo::Ok,
        nucleos: Some(8),
        carga_1m: Some(0.5),
        carga_5m: Some(0.4),
        carga_15m: Some(0.3),
        mem_total_kb: Some(8_000_000),
        mem_disponible_kb: Some(6_000_000),
        disco_total_kb: Some(100_000_000),
        disco_usado_kb: Some(20_000_000),
        uptime_seg: Some(100_000),
        ..Sondeo::default()
    }));
}

fn sin_blancos(texto: &str) -> String {
    texto.chars().filter(|c| !c.is_whitespace()).collect()
}

/// El `peticion_id` con el que la ventana pidió el detalle de `peticion`.
fn detalle_pedido(mensajes: &[MensajeCliente], peticion: u64) -> Option<u64> {
    mensajes.iter().find_map(|mensaje| match mensaje {
        MensajeCliente::PedirDetallePeticion {
            peticion_id,
            peticion: pedida,
        } if *pedida == peticion => Some(*peticion_id),
        _ => None,
    })
}

/// Cuántas escrituras fueron a los remotos y sus bytes, juntos.
fn al_remoto(mensajes: &[MensajeCliente]) -> (usize, Vec<u8>) {
    let mut veces = 0;
    let mut bytes = Vec::new();
    for mensaje in mensajes {
        if let MensajeCliente::Teclas {
            bytes: escritos, ..
        } = mensaje
        {
            veces += 1;
            bytes.extend_from_slice(escritos);
        }
    }
    (veces, bytes)
}

fn cuantos(mensajes: &[MensajeCliente], es: impl Fn(&MensajeCliente) -> bool) -> usize {
    mensajes.iter().filter(|mensaje| es(mensaje)).count()
}

fn modos_cambiados(mensajes: &[MensajeCliente]) -> usize {
    cuantos(mensajes, |mensaje| {
        matches!(mensaje, MensajeCliente::ModosCambiados)
    })
}

struct Resolucion {
    peticion_id: u64,
    peticion: u64,
    decision: DecisionAgente,
    motivo: Option<String>,
    sudo: Option<String>,
    deliberada: bool,
    sudo_hasta_fin: bool,
    aviso_n: Option<u32>,
}

fn resoluciones(mensajes: &[MensajeCliente]) -> Vec<Resolucion> {
    mensajes
        .iter()
        .filter_map(|mensaje| match mensaje {
            MensajeCliente::ResolverPeticionAgente {
                peticion_id,
                peticion,
                decision,
                motivo,
                sudo,
                deliberacion,
                sudo_hasta_fin,
                aviso_n,
            } => Some(Resolucion {
                peticion_id: *peticion_id,
                peticion: *peticion,
                decision: *decision,
                motivo: motivo.clone(),
                sudo: sudo.as_ref().map(|sudo| sudo.como_str().to_string()),
                deliberada: deliberacion.is_some(),
                sudo_hasta_fin: *sudo_hasta_fin,
                aviso_n: *aviso_n,
            }),
            _ => None,
        })
        .collect()
}

/// La única resolución que se mandó (falla si no hay exactamente una).
fn una_resolucion(prueba: &mut Prueba) -> Resolucion {
    let enviados = prueba.drenar();
    let mut todas = resoluciones(&enviados);
    assert_eq!(todas.len(), 1, "{enviados:?}");
    todas.remove(0)
}

// ------------------------------------------- T164: nada se abre ni se cuela

/// AC del ítem 73: una petición que llega mientras se escribe no abre nada y
/// las teclas siguen yendo al host hasta `prefijo k`, que abre el panel encima
/// del terminal; ni el prefijo ni la `k` llegan. La barra lo dice con el
/// agente, la clase y el host, nunca con la orden (T140).
#[test]
fn hasta_prefijo_k_todas_las_teclas_van_al_host_y_nada_se_abre_solo() {
    let mut prueba = Prueba::nueva(80, 24);
    let web = prueba.web;
    prueba.en_sesion(&[(1, web, "web-01")]);
    prueba.escribir("ls");
    let detalle = orden(
        agente(1),
        web,
        "apt install -y fail2ban",
        NecesidadSudo::ConClave,
    );
    prueba.peticiones(vec![pendiente(&detalle)]);
    prueba.escribir(" -la");
    // La lista vuelve a llegar (otra ventana, otro agente): tampoco abre nada.
    prueba.peticiones(vec![pendiente(&detalle)]);
    prueba.tecla(KeyCode::Enter);
    assert!(prueba.app.dialogo.is_none(), "nada se abre solo (T164)");
    assert!(prueba.app.panel_agentes().is_none());
    assert!(!prueba.texto().contains("AGENTES · web-01"));
    let (veces, bytes) = al_remoto(&prueba.drenar());
    assert_eq!(bytes, b"ls -la\r");
    assert_eq!(veces, 7, "una escritura por tecla");
    let barra = prueba.barra();
    assert!(
        barra.contains("⚠ claude pide sudo en web-01 · ^] k"),
        "{barra}"
    );
    assert!(
        !barra.contains("apt") && !barra.contains("fail2ban"),
        "{barra}"
    );

    prueba.prefijo(KeyCode::Char('k'));
    assert_eq!(prueba.panel().host_id, web);
    let texto = prueba.texto();
    assert!(texto.contains("AGENTES · web-01"), "{texto}");
    assert!(texto.contains("PENDIENTE · 1"), "{texto}");
    let enviados = prueba.drenar();
    assert_eq!(al_remoto(&enviados).0, 0, "{enviados:?}");
    assert!(detalle_pedido(&enviados, agente(1)).is_some());
}

/// Con el panel abierto ninguna tecla ni pegado llega al terminal: letras,
/// `↵`, `⇥`, borrar, flechas, teclas de función, `Ctrl` y `Alt`, el prefijo
/// seguido de otra tecla o de sí mismo, el pegado (con el pegado entre
/// corchetes del remoto activo: si se colara, iría tal cual) y la tecla que lo
/// cierra (`Esc`, `q` o `prefijo k`). Cerrado, todo vuelve a ir al host.
#[test]
fn con_el_panel_abierto_ninguna_tecla_ni_pegado_llega_al_terminal() {
    let mut prueba = Prueba::nueva(80, 24);
    let web = prueba.web;
    prueba.en_sesion(&[(1, web, "web-01")]);
    prueba.volcar(1, "\x1b[?2004h");
    let detalle = orden(agente(2), web, "systemctl restart nginx", NecesidadSudo::No);
    prueba.peticiones(vec![pendiente(&detalle)]);
    prueba.drenar();
    for cierre in ["Esc", "q", "prefijo k"] {
        prueba.abrir_con(detalle.clone());
        prueba.escribir("zwybn019 ;|&");
        for codigo in [
            KeyCode::Enter,
            KeyCode::Tab,
            KeyCode::BackTab,
            KeyCode::Backspace,
            KeyCode::Delete,
            KeyCode::Insert,
            KeyCode::Left,
            KeyCode::Right,
            KeyCode::Up,
            KeyCode::Down,
            KeyCode::Home,
            KeyCode::End,
            KeyCode::PageUp,
            KeyCode::PageDown,
            KeyCode::F(1),
            KeyCode::F(2),
            KeyCode::F(3),
            KeyCode::F(11),
            KeyCode::F(12),
        ] {
            prueba.tecla(codigo);
        }
        for letra in ['c', 'd', 'z', 'p', 'l', 'a', 'u'] {
            prueba.tecla_con(KeyCode::Char(letra), KeyModifiers::CONTROL);
        }
        prueba.tecla_con(KeyCode::Char('b'), KeyModifiers::ALT);
        prueba.prefijo(KeyCode::Char('x'));
        prueba.prefijo(KeyCode::Esc);
        prueba.prefijo(KeyCode::Char('q'));
        prueba.prefijo(KeyCode::Char('a'));
        // El prefijo dos veces (fuera del panel manda el prefijo literal).
        prueba.tecla_con(KeyCode::Char(']'), KeyModifiers::CONTROL);
        prueba.tecla_con(KeyCode::Char(']'), KeyModifiers::CONTROL);
        prueba.pegar("rm -rf /tmp/x\n");
        assert!(
            prueba.panel_arriba(),
            "{cierre}: el panel sigue abierto\n{}",
            prueba.texto()
        );
        assert_eq!(prueba.app.vista, Vista::Sesion);
        assert!(prueba.app.paleta.is_none(), "Ctrl+P no abre la paleta");
        assert_eq!(prueba.fase(), Some(FaseAprobacion::Revisando));
        match cierre {
            "Esc" => prueba.tecla(KeyCode::Esc),
            "q" => prueba.tecla(KeyCode::Char('q')),
            _ => prueba.prefijo(KeyCode::Char('k')),
        }
        assert!(prueba.app.panel_agentes().is_none(), "{cierre} lo cierra");
        assert!(prueba.app.dialogo.is_none(), "{cierre}");
        let enviados = prueba.drenar();
        assert_eq!(al_remoto(&enviados).0, 0, "{cierre}: {enviados:?}");
        assert!(resoluciones(&enviados).is_empty(), "{cierre}");
        // Cerrado, lo siguiente vuelve a ir al host.
        prueba.tecla(KeyCode::Char('w'));
        assert_eq!(al_remoto(&prueba.drenar()).1, b"w", "{cierre}");
    }
    // Y el pegado también, entre corchetes.
    prueba.pegar("uptime\n");
    assert_eq!(al_remoto(&prueba.drenar()).1, b"\x1b[200~uptime\r\x1b[201~");
}

/// Tras un cierre que la persona no pidió (el agente cancela la elegida, sin
/// nada escrito), el panel sigue abierto, no carga la siguiente sola y su
/// guarda se traga lo que se seguía tecleando y pegando: ni `q` ni `Esc` lo
/// cierran (lo de detrás iría al terminal), `t` no termina nada y `↵` no abre
/// otra petición. Vencida la guarda, `↵` la abre.
#[test]
fn tras_un_cierre_no_pedido_la_guarda_se_traga_lo_que_se_tecleaba() {
    let mut prueba = Prueba::nueva(80, 24);
    let web = prueba.web;
    let libre = prueba.dar(ModoAgente::Libre, &[DestinoModo::Host(web)], 60);
    prueba.en_sesion(&[(1, web, "web-01")]);
    prueba.volcar(1, "\x1b[?2004h");
    let primera = orden(agente(3), web, "systemctl restart nginx", NecesidadSudo::No);
    let segunda = orden(agente(4), web, "uptime", NecesidadSudo::No);
    prueba.peticiones(vec![pendiente(&primera), pendiente(&segunda)]);
    prueba.abrir_con(primera.clone());
    // El agente cancela la primera.
    prueba.peticiones(vec![pendiente(&segunda)]);
    assert!(prueba.panel_arriba(), "el panel no se cierra solo");
    assert!(prueba.elegida().is_none());
    assert!(prueba.panel().guarda.hasta.is_some(), "guarda armada");
    assert!(
        prueba.mensaje().contains("ya no está pendiente"),
        "{}",
        prueba.mensaje()
    );
    assert!(
        detalle_pedido(&prueba.drenar(), agente(4)).is_none(),
        "no carga la siguiente sola"
    );
    // Lo que sigue se teclea dentro de la guarda aunque la máquina vaya lenta
    // (el reloj es un dato: sin dormir).
    prueba.alargar_guarda();
    prueba.escribir("tq");
    prueba.tecla(KeyCode::Esc);
    prueba.tecla(KeyCode::Enter);
    prueba.pegar("rm -rf /tmp/x\n");
    assert!(prueba.panel_arriba(), "la guarda se traga t, q, Esc y ↵");
    let enviados = prueba.drenar();
    assert_eq!(al_remoto(&enviados).0, 0, "{enviados:?}");
    assert!(detalle_pedido(&enviados, agente(4)).is_none());
    assert_eq!(modos_cambiados(&enviados), 0, "t no terminó la vía libre");
    assert!(!prueba.modo(libre).esta_quitado());
    // Vencida, `Ctrl+K` no aprueba lo que no se ha abierto ni visto (decisión
    // 4 del diseño) y `↵` abre la siguiente (ahora lo pide la persona).
    prueba.vencer_guarda();
    prueba.ctrl_k();
    assert!(resoluciones(&prueba.drenar()).is_empty());
    assert!(
        prueba.mensaje().contains("↵ abre la petición"),
        "{}",
        prueba.mensaje()
    );
    prueba.tecla(KeyCode::Enter);
    prueba.contestar(segunda);
    assert_eq!(prueba.fase(), Some(FaseAprobacion::Revisando));
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.app.panel_agentes().is_none());
    assert_eq!(al_remoto(&prueba.drenar()).0, 0);
}

// ------------------------------------------------------ YA NO PENDIENTE

/// AC del ítem 80: con la contraseña a medias en el panel, el agente cancela la
/// petición: el panel sigue abierto con la elegida en rojo («YA NO
/// PENDIENTE»), lo escrito a cero, y lo que se siga tecleando no hace nada; tras
/// `Esc`, la pestaña no ha recibido ningún carácter.
#[test]
fn con_la_contrasena_a_medias_queda_ya_no_pendiente_y_tras_esc_nada_llega_al_terminal() {
    let mut prueba = Prueba::nueva(80, 24);
    let web = prueba.web;
    prueba.en_sesion(&[(1, web, "web-01")]);
    prueba.volcar(1, "\x1b[?2004h");
    let detalle = orden(
        agente(5),
        web,
        "apt install -y fail2ban",
        NecesidadSudo::ConClave,
    );
    prueba.peticiones(vec![pendiente(&detalle)]);
    prueba.abrir_con(detalle);
    assert!(prueba.elegida().is_some_and(DialogoAprobacion::pide_texto));
    let clave = clave_de_prueba();
    let (mitad, resto) = clave.split_at(6);
    prueba.escribir(mitad);
    assert_eq!(
        prueba
            .elegida()
            .map(|elegida| elegida.sudo.campo.longitud()),
        Some(6)
    );
    assert!(!prueba.texto().contains(mitad), "la contraseña no se pinta");

    // El agente la cancela.
    prueba.peticiones(Vec::new());
    assert!(prueba.panel_arriba(), "el panel no se cierra solo");
    let elegida = prueba.elegida().expect("sigue la elegida");
    assert!(elegida.obsoleta.is_some(), "YA NO PENDIENTE");
    assert!(elegida.sudo.campo.esta_vacio(), "lo escrito, a cero");
    let texto = prueba.texto();
    assert!(texto.contains("YA NO PENDIENTE"), "{texto}");
    assert!(prueba.en_rojo("YA NO PENDIENTE"), "en rojo:\n{texto}");
    assert!(
        prueba.mensaje().contains("tenías algo escrito"),
        "{}",
        prueba.mensaje()
    );
    // Sigue tecleando el resto de la contraseña y algún atajo: nada.
    prueba.escribir(resto);
    prueba.escribir("qtmsax");
    prueba.pegar("mas\n");
    assert!(prueba.panel_arriba());
    assert!(prueba
        .elegida()
        .is_some_and(|elegida| elegida.obsoleta.is_some()));
    assert!(prueba.texto().contains("YA NO PENDIENTE"));

    // `Esc` lo cierra; ni lo escrito ni el `Esc` llegan a la pestaña.
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.app.panel_agentes().is_none());
    assert!(prueba.app.dialogo.is_none());
    let enviados = prueba.drenar();
    assert_eq!(al_remoto(&enviados).0, 0, "{enviados:?}");
    assert!(resoluciones(&enviados).is_empty());
    assert_eq!(modos_cambiados(&enviados), 0);
    assert!(!format!("{enviados:?}").contains(mitad));
    prueba.tecla(KeyCode::Char('w'));
    assert_eq!(al_remoto(&prueba.drenar()).1, b"w");
}

/// Regresión (pista T1 del Sprint 3 y C-4 de la revisión de cierre): con la
/// contraseña a medias y la petición cancelada, quien sigue tecleando el resto
/// de la contraseña y pulsa `↵` suelta la elegida obsoleta
/// (`Siguiente::Cerrar`), y ese cierre no lo pidió la persona: el panel arma
/// su guarda (`tecla_a_la_elegida`, como en todo `Cerrar` de un sitio de panel
/// que no sea `Esc`). Sin ella, lo que se teclea después caía en los atajos del
/// panel: `t` terminaba la vía libre, `q` lo cerraba y lo de detrás iba al
/// terminal.
#[test]
fn tras_intro_en_la_elegida_obsoleta_la_guarda_se_traga_lo_que_sigue() {
    let mut prueba = Prueba::nueva(80, 24);
    let web = prueba.web;
    let libre = prueba.dar(ModoAgente::Libre, &[DestinoModo::Host(web)], 60);
    prueba.en_sesion(&[(1, web, "web-01")]);
    let detalle = orden(
        agente(10),
        web,
        "apt install -y fail2ban",
        NecesidadSudo::ConClave,
    );
    prueba.peticiones(vec![pendiente(&detalle)]);
    prueba.abrir_con(detalle);
    let clave = clave_de_prueba();
    let (mitad, resto) = clave.split_at(6);
    prueba.escribir(mitad);
    prueba.peticiones(Vec::new());
    prueba.escribir(resto);
    prueba.tecla(KeyCode::Enter);
    assert!(prueba.panel_arriba());
    assert!(prueba.panel().guarda.hasta.is_some(), "guarda armada");
    prueba.escribir("tqls");
    assert!(prueba.panel_arriba(), "la q no lo cierra");
    let enviados = prueba.drenar();
    assert_eq!(al_remoto(&enviados).0, 0, "{enviados:?}");
    assert_eq!(modos_cambiados(&enviados), 0);
    assert!(
        !prueba.modo(libre).esta_quitado(),
        "la t no termina la vía libre"
    );
}

/// Lo mismo con el motivo de un rechazo a medias: «YA NO PENDIENTE», no
/// rechaza, y `Esc` cierra sin que nada llegue al terminal.
#[test]
fn con_el_motivo_a_medias_queda_ya_no_pendiente_y_no_rechaza() {
    let mut prueba = Prueba::nueva(80, 24);
    let web = prueba.web;
    prueba.en_sesion(&[(1, web, "web-01")]);
    let detalle = orden(agente(6), web, "systemctl restart nginx", NecesidadSudo::No);
    prueba.peticiones(vec![pendiente(&detalle)]);
    prueba.abrir_con(detalle);
    prueba.tecla(KeyCode::Char('x'));
    assert_eq!(prueba.fase(), Some(FaseAprobacion::Motivo));
    prueba.escribir("usa rel");
    prueba.peticiones(Vec::new());
    assert!(prueba.panel_arriba());
    assert!(
        prueba.texto().contains("YA NO PENDIENTE"),
        "{}",
        prueba.texto()
    );
    prueba.escribir("oad");
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.app.panel_agentes().is_none());
    let enviados = prueba.drenar();
    assert_eq!(al_remoto(&enviados).0, 0);
    assert!(resoluciones(&enviados).is_empty());
}

// ------------------------- lo tecleado sin campo (revisión de cierre, C-1 y C-2)

/// La contraseña de sudo de un host, en la memoria de Servicios (como tras
/// aprobar otra petición con ella).
fn en_memoria(prueba: &mut Prueba, host_id: i64) {
    prueba.app.servicios.memoria_sudo.insert(
        host_id,
        MemoriaSudo {
            contrasena: Zeroizing::new(clave_de_prueba()),
            ultimo_uso: Instant::now(),
        },
    );
}

/// C-1: con la elegida cargando (el detalle aún no ha llegado), quien viene de
/// la barra («pide sudo») teclea su contraseña de corrido: nada cae en los
/// atajos (la `q` no cierra el panel ni manda lo de detrás al terminal, la `t`
/// no termina la vía libre) y, si lo que llega no tiene campo donde
/// escribirlo, la guarda se arma y se traga lo que sigue.
#[test]
fn mientras_carga_lo_tecleado_no_cae_en_los_atajos_ni_en_el_terminal() {
    let mut prueba = Prueba::nueva(80, 24);
    let web = prueba.web;
    let libre = prueba.dar(ModoAgente::Libre, &[DestinoModo::Host(web)], 60);
    prueba.en_sesion(&[(1, web, "web-01")]);
    let detalle = orden(agente(40), web, "uptime", NecesidadSudo::No);
    prueba.peticiones(vec![pendiente(&detalle)]);
    prueba.prefijo(KeyCode::Char('k'));
    assert_eq!(prueba.fase(), Some(FaseAprobacion::Cargando));
    prueba.escribir("qwerty");
    prueba.tecla(KeyCode::Tab);
    prueba.tecla(KeyCode::Enter);
    prueba.pegar("rm -rf /tmp/x\n");
    assert!(
        prueba.panel_arriba(),
        "la q no lo cierra: {}",
        prueba.texto()
    );
    assert_eq!(prueba.fase(), Some(FaseAprobacion::Cargando));
    assert!(
        prueba.mensaje().contains("se está cargando"),
        "{}",
        prueba.mensaje()
    );
    let enviados = prueba.drenar();
    assert_eq!(al_remoto(&enviados).0, 0, "{enviados:?}");
    assert_eq!(
        modos_cambiados(&enviados),
        0,
        "la t no termina la vía libre"
    );
    assert!(!prueba.modo(libre).esta_quitado());
    // Llega una petición sin contraseña: lo tecleado no tenía dónde ir, así
    // que la guarda se arma y lo que sigue tampoco son atajos.
    let peticion_id = detalle_pedido(&enviados, agente(40)).expect("pidió el detalle");
    prueba.servidor(MensajeServidor::DetallePeticion {
        peticion_id,
        detalle: Some(detalle),
    });
    assert_eq!(prueba.fase(), Some(FaseAprobacion::Revisando));
    prueba.alargar_guarda();
    prueba.escribir("tqmx");
    prueba.tecla(KeyCode::Enter);
    assert!(prueba.panel_arriba());
    assert_eq!(
        prueba.fase(),
        Some(FaseAprobacion::Revisando),
        "la x no abre el motivo"
    );
    let enviados = prueba.drenar();
    assert_eq!(al_remoto(&enviados).0, 0, "{enviados:?}");
    assert_eq!(modos_cambiados(&enviados), 0);
    assert!(resoluciones(&enviados).is_empty());
    assert!(!prueba.modo(libre).esta_quitado());
}

/// C-1: mientras carga, `Esc` sí cierra el panel (y no llega al terminal); lo
/// que se teclea después va al host, como siempre.
#[test]
fn mientras_carga_esc_cierra_el_panel() {
    let mut prueba = Prueba::nueva(80, 24);
    let web = prueba.web;
    prueba.en_sesion(&[(1, web, "web-01")]);
    let detalle = orden(agente(43), web, "uptime", NecesidadSudo::ConClave);
    prueba.peticiones(vec![pendiente(&detalle)]);
    prueba.prefijo(KeyCode::Char('k'));
    assert_eq!(prueba.fase(), Some(FaseAprobacion::Cargando));
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.app.panel_agentes().is_none());
    assert_eq!(al_remoto(&prueba.drenar()).0, 0);
    prueba.tecla(KeyCode::Char('w'));
    assert_eq!(al_remoto(&prueba.drenar()).1, b"w");
}

/// C-1: con la contraseña de sudo en la memoria de Servicios, la elegida no
/// tiene campo. Quien teclea su contraseña de corrido al abrir el panel no ve
/// las letras convertidas en atajos: la guarda se arma al llegar el detalle y
/// se renueva con cada una (la `q` no cierra, la `t` no termina la vía libre,
/// la `m` y la `a` no abren nada, la `x` no abre el motivo). La barra dice que
/// no hace falta escribirla, y `Esc` (y `^] k`) sí cierran.
#[test]
fn con_la_contrasena_en_memoria_lo_tecleado_de_corrido_no_cae_en_los_atajos() {
    let mut prueba = Prueba::nueva(80, 24);
    let web = prueba.web;
    let libre = prueba.dar(ModoAgente::Libre, &[DestinoModo::Host(web)], 60);
    prueba.en_sesion(&[(1, web, "web-01")]);
    en_memoria(&mut prueba, web);
    let detalle = con_via_libre(orden(
        agente(41),
        web,
        "sudo -- apt install -y fail2ban",
        NecesidadSudo::ConClave,
    ));
    prueba.peticiones(vec![pendiente(&detalle)]);
    prueba.abrir_con(detalle.clone());
    let elegida = prueba.elegida().expect("elegida");
    assert!(elegida.sudo.en_memoria && !elegida.sudo.campo_visible());
    assert!(
        prueba.panel().guarda.hasta.is_some(),
        "la guarda se arma al llegar el detalle"
    );
    prueba.alargar_guarda();
    prueba.escribir("pqrstmax");
    prueba.tecla(KeyCode::Enter);
    prueba.pegar("resto\n");
    assert!(
        prueba.panel_arriba(),
        "la q no lo cierra: {}",
        prueba.texto()
    );
    assert_eq!(
        prueba.fase(),
        Some(FaseAprobacion::Revisando),
        "la x no abre el motivo"
    );
    assert!(
        prueba.mensaje().contains("no hace falta escribirla"),
        "{}",
        prueba.mensaje()
    );
    let enviados = prueba.drenar();
    assert_eq!(al_remoto(&enviados).0, 0, "{enviados:?}");
    assert_eq!(
        modos_cambiados(&enviados),
        0,
        "la t no termina la vía libre"
    );
    assert!(resoluciones(&enviados).is_empty());
    assert!(!prueba.modo(libre).esta_quitado());
    // `Esc` sí cierra (con la petición de sudo a la vista) y nada llega al
    // terminal; lo de después, sí.
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.app.panel_agentes().is_none());
    assert_eq!(al_remoto(&prueba.drenar()).0, 0);
    prueba.tecla(KeyCode::Char('w'));
    assert_eq!(al_remoto(&prueba.drenar()).1, b"w");
    // `^] k` también cierra con la guarda armada.
    prueba.abrir_con(detalle);
    prueba.alargar_guarda();
    prueba.prefijo(KeyCode::Char('k'));
    assert!(prueba.app.panel_agentes().is_none());
    assert_eq!(al_remoto(&prueba.drenar()).0, 0);
}

/// C-2: con la contraseña en memoria, «Hx9Gk2!w» y `↵` tecleados por costumbre
/// no mandan nada: la `x` no abre el motivo (el resto de la contraseña iría
/// como motivo del rechazo, que llega al agente). Si la guarda ya venció, la
/// primera letra que no hace nada la vuelve a armar antes de la `x`. Vencida y
/// sin teclear, `x` abre el motivo y `↵` rechaza, como siempre.
#[test]
fn con_la_contrasena_en_memoria_una_x_tecleada_no_manda_el_resto_como_motivo() {
    let mut prueba = Prueba::nueva(80, 24);
    let web = prueba.web;
    prueba.en_sesion(&[(1, web, "web-01")]);
    en_memoria(&mut prueba, web);
    let detalle = orden(agente(42), web, "sudo -- id", NecesidadSudo::ConClave);
    prueba.peticiones(vec![pendiente(&detalle)]);
    prueba.abrir_con(detalle);
    prueba.alargar_guarda();
    prueba.escribir("Hx9Gk2!w");
    prueba.tecla(KeyCode::Enter);
    assert_eq!(prueba.fase(), Some(FaseAprobacion::Revisando));
    let enviados = prueba.drenar();
    assert!(resoluciones(&enviados).is_empty(), "{:?}", enviados);
    assert!(!format!("{enviados:?}").contains("9Gk2"));
    // Con la guarda ya vencida al empezar: la `H` no hace nada y la arma.
    prueba.vencer_guarda();
    prueba.tecla(KeyCode::Char('H'));
    assert!(
        prueba.panel().guarda.hasta.is_some(),
        "la H vuelve a armarla"
    );
    prueba.alargar_guarda();
    prueba.escribir("x9Gk2!w");
    prueba.tecla(KeyCode::Enter);
    assert_eq!(prueba.fase(), Some(FaseAprobacion::Revisando));
    assert!(resoluciones(&prueba.drenar()).is_empty());
    // Vencida y sin teclear, `x` abre el motivo.
    prueba.vencer_guarda();
    prueba.tecla(KeyCode::Char('x'));
    assert_eq!(prueba.fase(), Some(FaseAprobacion::Motivo));
    prueba.tecla(KeyCode::Enter);
    let resueltas = resoluciones(&prueba.drenar());
    assert_eq!(resueltas.len(), 1);
    assert_eq!(resueltas[0].decision, DecisionAgente::Rechazar);
    assert_eq!(resueltas[0].motivo, None);
    assert_eq!(al_remoto(&prueba.drenar()).0, 0);
}

// ------------------------------------------------- entera, Ctrl+K y sudo

/// `Ctrl+K` aprueba solo lo pintado entero por el bucle real (ítem 75): con el
/// aviso del arranque de una vía libre, que va al final de lo que se aprueba, y
/// una orden larga, a 80×24 no cabe. `↓` elige fila (no desplaza) y `PgDn`
/// baja; por el camino se ve la orden entera. Visto el final, aprueba una sola
/// vez y lleva el número del aviso que se tenía a la vista.
#[test]
fn ctrl_k_solo_aprueba_lo_visto_entero_y_lleva_el_numero_del_aviso() {
    let mut prueba = Prueba::nueva(80, 24);
    let web = prueba.web;
    prueba.en_sesion(&[(1, web, "web-01")]);
    let paquetes: Vec<String> = (1..=48).map(|n| format!("pkg{n:02}")).collect();
    let larga = format!(
        "sudo -- apt install -y {} FIN-DE-LA-ORDEN",
        paquetes.join(" ")
    );
    let mut detalle = con_via_libre(orden(agente(7), web, &larga, NecesidadSudo::SinClave));
    detalle.aviso_arranque = Some(aviso_bashrc(4));
    let mut fila = pendiente(&detalle);
    fila.resumen = "instalar paquetes".to_string();
    prueba.peticiones(vec![fila]);
    prueba.abrir_con(detalle);
    let mut vistos: BTreeMap<usize, String> = BTreeMap::new();
    prueba.apuntar_region(&mut vistos);

    // Sin bajar, no aprueba: dice que hay que bajar con PgDn.
    prueba.ctrl_k();
    assert!(
        resoluciones(&prueba.drenar()).is_empty(),
        "{}",
        prueba.texto()
    );
    assert!(
        prueba.mensaje().contains("baja hasta el final (PgDn)"),
        "{}",
        prueba.mensaje()
    );
    assert!(!prueba.elegida().unwrap().final_visto);
    // `↓` elige fila (solo hay una): ni desplaza ni aprueba.
    prueba.tecla(KeyCode::Down);
    prueba.ctrl_k();
    assert!(resoluciones(&prueba.drenar()).is_empty());
    assert!(!prueba.elegida().unwrap().final_visto);

    // `PgDn` hasta el final; por el camino se ve la orden entera.
    for _ in 0..80 {
        if prueba.elegida().unwrap().final_visto {
            break;
        }
        prueba.tecla(KeyCode::PageDown);
        prueba.apuntar_region(&mut vistos);
    }
    assert!(
        prueba.elegida().unwrap().final_visto,
        "el final:\n{}",
        prueba.texto()
    );
    let visto = sin_blancos(&vistos.values().cloned().collect::<String>());
    assert!(
        visto.contains(&sin_blancos(&larga)),
        "la orden entera: {visto}"
    );
    assert!(visto.contains("cambió~/.bashrc"), "{visto}");
    assert!(
        prueba.texto().contains("y 3 cambios más"),
        "{}",
        prueba.texto()
    );

    prueba.ctrl_k();
    let aprobacion = una_resolucion(&mut prueba);
    assert_eq!(aprobacion.peticion, agente(7));
    assert_eq!(aprobacion.decision, DecisionAgente::Aprobar);
    assert_eq!(aprobacion.aviso_n, Some(4), "el aviso que se vio");
    assert!(!aprobacion.sudo_hasta_fin, "por defecto, solo esta orden");
    assert_eq!(aprobacion.sudo, None);
    assert_eq!(prueba.fase(), Some(FaseAprobacion::Aprobando));
    // Una sola vez; y en vuelo el panel no se cierra.
    prueba.ctrl_k();
    prueba.tecla(KeyCode::Esc);
    assert!(resoluciones(&prueba.drenar()).is_empty());
    assert!(prueba.panel_arriba());
    assert!(
        prueba.mensaje().contains("esperando"),
        "{}",
        prueba.mensaje()
    );
    prueba.servidor(aprobada(aprobacion.peticion_id, agente(7)));
    prueba.peticiones(Vec::new());
    assert!(prueba.panel_arriba(), "resuelta, el panel sigue");
    assert!(prueba.elegida().is_none());
    assert!(
        prueba.mensaje().contains("aprobada"),
        "{}",
        prueba.mensaje()
    );
    assert!(
        prueba.texto().contains("PENDIENTE · nada que aprobar"),
        "{}",
        prueba.texto()
    );
}

/// La lectura de un sensible se aprueba con lo que hay debajo de la ruta a la
/// vista: sin `PgDn` hasta el final, no.
#[test]
fn la_lectura_de_un_sensible_pide_bajar_hasta_el_final_de_la_ruta() {
    let mut prueba = Prueba::nueva(40, 12);
    let web = prueba.web;
    prueba.en_sesion(&[(1, web, "web-01")]);
    let detalle = DetallePeticionAgente {
        ruta: Some(format!(
            "/home/usuario/{}/.ssh/config",
            "carpeta-larga/".repeat(12)
        )),
        ruta_real: Some("/home/usuario/.ssh/config".to_string()),
        ..base(agente(8), web, "web-01", "leer_fichero", NecesidadSudo::No)
    };
    prueba.peticiones(vec![pendiente(&detalle)]);
    prueba.abrir_con(detalle);
    prueba.ctrl_k();
    assert!(
        resoluciones(&prueba.drenar()).is_empty(),
        "{}",
        prueba.texto()
    );
    assert!(prueba.mensaje().contains("(PgDn)"), "{}", prueba.mensaje());
    prueba.tecla(KeyCode::End);
    assert!(prueba.elegida().unwrap().final_visto, "{}", prueba.texto());
    prueba.ctrl_k();
    assert_eq!(
        una_resolucion(&mut prueba).decision,
        DecisionAgente::Aprobar
    );
}

/// Ítem 75: la petición elegida se ve entera en el panel: un diff largo,
/// desplazando con `PgDn` (las flechas eligen fila), y una acción con su
/// objetivo.
#[test]
fn la_elegida_se_ve_entera_con_su_diff_desplazando_y_la_accion_con_su_objetivo() {
    let mut prueba = Prueba::nueva(80, 24);
    let web = prueba.web;
    prueba.en_sesion(&[(1, web, "web-01")]);
    let mut detalle = escritura(agente(29), web, "web-01");
    let lineas: Vec<String> = (1..=30)
        .map(|n| format!("+    directiva_{n:02} on;"))
        .collect();
    let diff = format!("@@ -1,1 +1,31 @@\n server {{\n{}\n", lineas.join("\n"));
    detalle.diff = Some(diff.clone());
    prueba.peticiones(vec![pendiente(&detalle)]);
    prueba.abrir_con(detalle);
    let texto = prueba.texto();
    assert!(
        texto.contains("web-01:/etc/nginx/sites-available/app.conf"),
        "{texto}"
    );
    assert!(texto.contains("Cambios:"), "{texto}");
    assert!(!texto.contains("directiva_30"), "no cabe entero: {texto}");
    let mut vistos: BTreeMap<usize, String> = BTreeMap::new();
    prueba.apuntar_region(&mut vistos);
    let mut antes = usize::MAX;
    for _ in 0..40 {
        let ahora = prueba.elegida().unwrap().desplazamiento;
        if ahora == antes {
            break;
        }
        antes = ahora;
        prueba.tecla(KeyCode::PageDown);
        prueba.apuntar_region(&mut vistos);
    }
    let visto = sin_blancos(&vistos.values().cloned().collect::<String>());
    assert_eq!(visto, sin_blancos(&diff), "el diff entero");
    prueba.ctrl_k();
    let aprobacion = una_resolucion(&mut prueba);
    assert_eq!(aprobacion.peticion, agente(29));
    prueba.servidor(aprobada(aprobacion.peticion_id, agente(29)));

    let accion = DetallePeticionAgente {
        objetivo: Some("unidad nginx.service".to_string()),
        accion: Some("recargar".to_string()),
        ..base(
            agente(30),
            web,
            "web-01",
            "accion_servicio",
            NecesidadSudo::No,
        )
    };
    prueba.peticiones(vec![pendiente(&accion)]);
    prueba.tecla(KeyCode::Enter);
    prueba.contestar(accion);
    let texto = prueba.texto();
    assert!(texto.contains("recargar"), "{texto}");
    assert!(texto.contains("unidad nginx.service"), "{texto}");
    assert!(
        prueba.barra().contains("claude pide una acción en web-01"),
        "{}",
        prueba.barra()
    );
    assert_eq!(al_remoto(&prueba.drenar()).0, 0);
}

/// Con sudo, la contraseña: va al campo (tecleada o pegada), nunca se pinta ni
/// llega al terminal, y sin ella `Ctrl+K` la pide. Con vía libre, las dos
/// opciones del permiso: «hasta que acabe la ventana» viaja con la aprobación.
#[test]
fn con_sudo_la_contrasena_y_las_dos_opciones_de_la_via_libre_viajan_al_aprobar() {
    let mut prueba = Prueba::nueva(100, 30);
    let web = prueba.web;
    prueba.en_sesion(&[(1, web, "web-01")]);
    prueba.volcar(1, "\x1b[?2004h");
    let detalle = con_via_libre(orden(
        agente(9),
        web,
        "sudo -- systemctl reload nginx",
        NecesidadSudo::ConClave,
    ));
    prueba.peticiones(vec![pendiente(&detalle)]);
    prueba.abrir_con(detalle);
    let texto = prueba.texto();
    assert!(texto.contains("Contraseña de sudo"), "{texto}");
    assert!(texto.contains("(•) solo esta orden"), "{texto}");
    assert!(texto.contains("( ) hasta que acabe la ventana"), "{texto}");
    // Sin contraseña, `Ctrl+K` no aprueba: la pide.
    prueba.ctrl_k();
    assert!(resoluciones(&prueba.drenar()).is_empty());
    assert!(
        prueba
            .texto()
            .contains("escribe la contraseña de sudo de web-01"),
        "{}",
        prueba.texto()
    );
    // Media tecleada y media pegada: al campo, no al terminal.
    let clave = clave_de_prueba();
    let (tecleada, pegada) = clave.split_at(5);
    prueba.escribir(tecleada);
    prueba.pegar(pegada);
    assert_eq!(
        prueba
            .elegida()
            .map(|elegida| elegida.sudo.campo.longitud()),
        Some(clave.chars().count())
    );
    assert!(!prueba.texto().contains(tecleada) && !prueba.texto().contains(pegada));
    // `⇥` saca el foco del campo y `→` elige «hasta que acabe la ventana».
    prueba.tecla(KeyCode::Tab);
    prueba.tecla(KeyCode::Right);
    assert!(
        prueba.texto().contains("(•) hasta que acabe la ventana"),
        "{}",
        prueba.texto()
    );
    prueba.ctrl_k();
    let enviados = prueba.drenar();
    assert_eq!(al_remoto(&enviados).0, 0, "{enviados:?}");
    let mut todas = resoluciones(&enviados);
    assert_eq!(todas.len(), 1);
    let aprobacion = todas.remove(0);
    assert_eq!(aprobacion.decision, DecisionAgente::Aprobar);
    assert_eq!(aprobacion.sudo.as_deref(), Some(clave.as_str()));
    assert!(aprobacion.sudo_hasta_fin);
    assert!(!prueba.texto().contains(&clave));
}

/// `x` rechaza con motivo: sus letras (`t`, `q`, `m`, `s`, `a`) son del motivo,
/// no atajos del panel ni teclas del terminal, y el pegado va al motivo.
#[test]
fn x_rechaza_con_motivo_y_sus_letras_no_son_atajos_ni_van_al_terminal() {
    let mut prueba = Prueba::nueva(80, 24);
    let web = prueba.web;
    let libre = prueba.dar(ModoAgente::Libre, &[DestinoModo::Host(web)], 60);
    prueba.en_sesion(&[(1, web, "web-01")]);
    prueba.volcar(1, "\x1b[?2004h");
    let detalle = orden(
        agente(11),
        web,
        "systemctl restart nginx",
        NecesidadSudo::No,
    );
    prueba.peticiones(vec![pendiente(&detalle)]);
    prueba.abrir_con(detalle);
    prueba.tecla(KeyCode::Char('x'));
    assert_eq!(prueba.fase(), Some(FaseAprobacion::Motivo));
    prueba.escribir("usa reload, no restart: tqmsa");
    prueba.pegar(" (ver ejemplo.org)");
    prueba.tecla(KeyCode::Enter);
    let enviados = prueba.drenar();
    assert_eq!(al_remoto(&enviados).0, 0, "{enviados:?}");
    assert_eq!(modos_cambiados(&enviados), 0);
    assert!(
        !prueba.modo(libre).esta_quitado(),
        "t no terminó la vía libre"
    );
    let mut todas = resoluciones(&enviados);
    assert_eq!(todas.len(), 1, "{enviados:?}");
    let rechazo = todas.remove(0);
    assert_eq!(rechazo.decision, DecisionAgente::Rechazar);
    assert_eq!(
        rechazo.motivo.as_deref(),
        Some("usa reload, no restart: tqmsa (ver ejemplo.org)")
    );
    assert!(prueba.panel_arriba());
    prueba.servidor(resuelta(
        rechazo.peticion_id,
        agente(11),
        EstadoPeticion::Rechazada,
        None,
    ));
    prueba.peticiones(Vec::new());
    assert!(prueba.panel_arriba());
    assert!(prueba.elegida().is_none());
    assert!(
        prueba.mensaje().contains("rechazada"),
        "{}",
        prueba.mensaje()
    );
}

// --------------------------------------------------------- la misma cola

/// El panel y la vista Agentes resuelven la misma cola (ítem 76): lo aprobado
/// en el panel desaparece de la vista, y lo rechazado en la vista, del panel.
#[test]
fn el_panel_y_la_vista_resuelven_la_misma_cola() {
    let mut prueba = Prueba::nueva(100, 30);
    let web = prueba.web;
    prueba.en_sesion(&[(1, web, "web-01")]);
    let reiniciar = orden(
        agente(12),
        web,
        "systemctl restart nginx",
        NecesidadSudo::No,
    );
    let uptime = orden(agente(13), web, "uptime", NecesidadSudo::No);
    let df = orden(agente(14), web, "df -h /var", NecesidadSudo::No);
    prueba.peticiones(vec![
        pendiente(&reiniciar),
        pendiente(&uptime),
        pendiente(&df),
    ]);

    // En el panel se aprueba la primera.
    prueba.abrir_con(reiniciar);
    assert!(
        prueba.texto().contains("PENDIENTE · 3"),
        "{}",
        prueba.texto()
    );
    prueba.ctrl_k();
    let aprobacion = una_resolucion(&mut prueba);
    assert_eq!(aprobacion.peticion, agente(12));
    prueba.servidor(aprobada(aprobacion.peticion_id, agente(12)));
    prueba.peticiones(vec![pendiente(&uptime), pendiente(&df)]);
    assert!(prueba.panel_arriba());
    assert!(
        prueba.texto().contains("PENDIENTE · 2"),
        "{}",
        prueba.texto()
    );

    // En la vista (prefijo a) ya no está.
    prueba.tecla(KeyCode::Esc);
    prueba.prefijo(KeyCode::Char('a'));
    assert_eq!(prueba.app.vista, Vista::Agentes);
    let texto = prueba.texto();
    assert!(texto.contains("PETICIONES · 2"), "{texto}");
    assert!(!texto.contains("systemctl restart nginx"), "{texto}");
    assert!(texto.contains("uptime"), "{texto}");

    // En la vista se rechaza la siguiente (uptime).
    prueba.drenar();
    prueba.tecla(KeyCode::Enter);
    prueba.contestar(uptime);
    prueba.tecla(KeyCode::Char('x'));
    prueba.escribir("no hace falta");
    prueba.tecla(KeyCode::Enter);
    let rechazo = una_resolucion(&mut prueba);
    assert_eq!(rechazo.peticion, agente(13));
    assert_eq!(rechazo.decision, DecisionAgente::Rechazar);
    prueba.servidor(resuelta(
        rechazo.peticion_id,
        agente(13),
        EstadoPeticion::Rechazada,
        None,
    ));
    prueba.peticiones(vec![pendiente(&df)]);

    // De vuelta en la Sesión, el panel solo tiene la que queda.
    prueba.tecla(KeyCode::Char('q'));
    assert_eq!(prueba.app.vista, Vista::Sesion);
    prueba.drenar();
    prueba.prefijo(KeyCode::Char('k'));
    let enviados = prueba.drenar();
    assert!(
        detalle_pedido(&enviados, agente(14)).is_some(),
        "{enviados:?}"
    );
    assert!(detalle_pedido(&enviados, agente(13)).is_none());
    let texto = prueba.texto();
    assert!(texto.contains("PENDIENTE · 1"), "{texto}");
    assert!(!texto.contains("uptime"), "{texto}");
}

/// Lo que resuelve otra ventana mientras el panel lo enseña: sin nada escrito,
/// la elegida se va y lo dice. Si las dos aprueban a la vez, la segunda ve «ya
/// resuelta en otra ventana».
#[test]
fn lo_resuelto_en_otra_ventana_se_va_del_panel_y_el_segundo_ve_ya_resuelta() {
    let mut prueba = Prueba::nueva(100, 30);
    let web = prueba.web;
    prueba.en_sesion(&[(1, web, "web-01")]);
    let reiniciar = orden(
        agente(15),
        web,
        "systemctl restart nginx",
        NecesidadSudo::No,
    );
    let uptime = orden(agente(16), web, "uptime", NecesidadSudo::No);
    prueba.peticiones(vec![pendiente(&reiniciar), pendiente(&uptime)]);
    prueba.abrir_con(reiniciar.clone());
    // Otra ventana la aprueba: la lista la trae en curso.
    prueba.peticiones(vec![
        info_de(&reiniciar, EstadoPeticion::EnCurso),
        pendiente(&uptime),
    ]);
    assert!(prueba.panel_arriba());
    assert!(prueba.elegida().is_none());
    assert!(
        prueba.mensaje().contains("se aprobó en otra ventana"),
        "{}",
        prueba.mensaje()
    );
    assert!(
        prueba.texto().contains("PENDIENTE · 1"),
        "{}",
        prueba.texto()
    );

    // Las dos a la vez: esta aprueba y el servidor ya la tenía resuelta.
    prueba.vencer_guarda();
    prueba.tecla(KeyCode::Enter);
    prueba.contestar(uptime);
    prueba.ctrl_k();
    let aprobacion = una_resolucion(&mut prueba);
    prueba.servidor(resuelta(
        aprobacion.peticion_id,
        agente(16),
        EstadoPeticion::EnCurso,
        Some("ya resuelta en otra ventana"),
    ));
    assert!(
        prueba
            .mensaje()
            .contains("claude en web-01: ya resuelta en otra ventana"),
        "{}",
        prueba.mensaje()
    );
    assert!(prueba.panel_arriba());
    assert!(prueba.elegida().is_none());
}

// ------------------------------------------------- m, t, s y a en el panel

/// `m` abre MODO PARA AGENTES con el destino fijo encima del panel: dice que
/// también lo cubre su grupo (eso se cambia en la vista) y, al dar otro modo,
/// quita el suyo con un solo aviso al servidor; el panel vuelve. `x` en el
/// formulario quita el suyo y deja el del grupo.
#[test]
fn m_cambia_el_modo_del_host_con_el_destino_fijo_y_x_quita_el_suyo() {
    let mut prueba = Prueba::nueva(100, 30);
    let (web, produccion) = (prueba.web, prueba.produccion);
    let suyo = prueba.dar(ModoAgente::Mirar, &[DestinoModo::Host(web)], 60);
    let del_grupo = prueba.dar(ModoAgente::Mirar, &[DestinoModo::Grupo(produccion)], 60);
    prueba.en_sesion(&[(1, web, "web-01")]);
    prueba.prefijo(KeyCode::Char('k'));
    assert!(prueba.panel_arriba());
    prueba.tecla(KeyCode::Char('m'));
    let texto = prueba.texto();
    assert!(texto.contains("MODO PARA AGENTES"), "{texto}");
    assert!(texto.contains("web-01 (este host)"), "{texto}");
    assert!(texto.contains("grupo produccion"), "{texto}");
    assert!(texto.contains("se cambia en la vista"), "{texto}");
    assert!(
        !prueba.panel_arriba() && prueba.app.panel_agentes().is_some(),
        "el panel, debajo"
    );
    // Con aprobación (→ desde mirar) y ↵: primero se da, después se quita.
    prueba.drenar();
    prueba.tecla(KeyCode::Right);
    prueba.tecla(KeyCode::Enter);
    assert!(prueba.panel_arriba(), "{}", prueba.texto());
    let enviados = prueba.drenar();
    assert_eq!(modos_cambiados(&enviados), 1, "{enviados:?}");
    assert_eq!(al_remoto(&enviados).0, 0);
    assert!(prueba.modo(suyo).esta_quitado());
    assert!(!prueba.modo(del_grupo).esta_quitado());
    let nuevo: Vec<ModoDado> = prueba
        .vigentes()
        .into_iter()
        .filter(|modo| modo.destinos == [DestinoModo::Host(web)])
        .collect();
    assert_eq!(nuevo.len(), 1);
    assert_eq!(nuevo[0].modo, ModoAgente::ConAprobacion);
    assert!(
        prueba.texto().contains("con aprobación"),
        "{}",
        prueba.texto()
    );

    // `x` quita el suyo y deja el del grupo.
    prueba.tecla(KeyCode::Char('m'));
    prueba.tecla(KeyCode::Char('x'));
    assert!(prueba.panel_arriba(), "{}", prueba.texto());
    assert!(prueba.modo(nuevo[0].id).esta_quitado());
    assert!(!prueba.modo(del_grupo).esta_quitado());
    assert!(
        prueba.mensaje().contains("quitado en web-01"),
        "{}",
        prueba.mensaje()
    );
    assert_eq!(modos_cambiados(&prueba.drenar()), 1);
    let cabecera = prueba.app.cabecera_panel_agentes(web);
    assert_eq!(cabecera.modo, Some(ModoAgente::Mirar));
    assert_eq!(cabecera.por, vec!["grupo produccion".to_string()]);
    assert!(
        prueba.texto().contains("por grupo produccion"),
        "{}",
        prueba.texto()
    );
}

/// Decisión 3 del orquestador: `m` con *libre* sobre la vía libre propia del
/// host la renueva, sin prepararla otra vez ni cerrarla.
#[test]
fn m_con_libre_sobre_la_via_libre_propia_la_renueva() {
    let mut prueba = Prueba::nueva(100, 30);
    let web = prueba.web;
    let libre = prueba.dar(ModoAgente::Libre, &[DestinoModo::Host(web)], 15);
    prueba.en_sesion(&[(1, web, "web-01")]);
    prueba.prefijo(KeyCode::Char('k'));
    prueba.tecla(KeyCode::Char('m'));
    // Mirar → (←) libre: 15 min, 1 h (la de por defecto) o 4 h.
    prueba.tecla(KeyCode::Left);
    let texto = prueba.texto();
    assert!(texto.contains("(•) libre"), "{texto}");
    let duracion = texto
        .lines()
        .find(|linea| linea.contains("Duración"))
        .unwrap_or_else(|| panic!("la duración:\n{texto}"));
    assert!(duracion.contains("15 min"), "{duracion}");
    assert!(duracion.contains("(•) 1 h"), "{duracion}");
    assert!(duracion.contains("4 h"), "{duracion}");
    prueba.drenar();
    prueba.tecla(KeyCode::Enter);
    let enviados = prueba.drenar();
    assert_eq!(
        cuantos(&enviados, |mensaje| matches!(
            mensaje,
            MensajeCliente::PrepararLibre { .. }
        )),
        0,
        "no se prepara otra vez"
    );
    assert_eq!(modos_cambiados(&enviados), 1);
    let modo = prueba.modo(libre);
    assert!(!modo.esta_quitado(), "la misma vía libre");
    assert!(modo.renovado_en.is_some());
    assert_eq!(prueba.vigentes().len(), 1);
    assert!(
        prueba.mensaje().contains("renovada"),
        "{}",
        prueba.mensaje()
    );
    assert!(prueba.panel_arriba());
}

/// `m` con *libre* sobre un host que tiene otro modo: prepara solo ese host,
/// PREPARADO lo enseña con su clase y `Ctrl+K` abre la vía libre y quita el
/// suyo.
#[test]
fn m_con_libre_prepara_solo_ese_host_y_ctrl_k_la_abre_quitando_el_suyo() {
    let mut prueba = Prueba::nueva(100, 40);
    let web = prueba.web;
    let suyo = prueba.dar(ModoAgente::Mirar, &[DestinoModo::Host(web)], 60);
    prueba.en_sesion(&[(1, web, "web-01")]);
    prueba.prefijo(KeyCode::Char('k'));
    prueba.tecla(KeyCode::Char('m'));
    prueba.tecla(KeyCode::Left);
    prueba.drenar();
    prueba.tecla(KeyCode::Enter);
    let enviados = prueba.drenar();
    let (peticion_id, hosts) = enviados
        .iter()
        .find_map(|mensaje| match mensaje {
            MensajeCliente::PrepararLibre { peticion_id, hosts } => {
                Some((*peticion_id, hosts.clone()))
            }
            _ => None,
        })
        .unwrap_or_else(|| panic!("PrepararLibre: {enviados:?}"));
    assert_eq!(hosts, vec![web], "solo el host del panel");
    prueba.servidor(MensajeServidor::LibrePreparado {
        peticion_id,
        hosts: vec![verde(web, "web-01")],
    });
    let texto = prueba.texto();
    assert!(texto.contains("PREPARADO"), "{texto}");
    prueba.drenar();
    prueba.ctrl_k();
    let enviados = prueba.drenar();
    assert_eq!(modos_cambiados(&enviados), 1, "{enviados:?}");
    assert!(prueba.panel_arriba(), "{}", prueba.texto());
    assert!(prueba.modo(suyo).esta_quitado());
    let vigentes = prueba.vigentes();
    assert_eq!(vigentes.len(), 1);
    assert_eq!(vigentes[0].modo, ModoAgente::Libre);
    assert_eq!(vigentes[0].destinos, vec![DestinoModo::Host(web)]);
}

/// `t` termina, sin confirmar, la vía libre del host (la de su grupo) y dice a
/// qué hosts afecta y que lo que corre termina en su plazo (ítems 46 y 78).
#[test]
fn t_termina_la_via_libre_del_host_sin_confirmar_y_dice_a_que_hosts_afecta() {
    let mut prueba = Prueba::nueva(120, 30);
    let (web, produccion) = (prueba.web, prueba.produccion);
    let libre = prueba.dar(ModoAgente::Libre, &[DestinoModo::Grupo(produccion)], 60);
    let mirar = prueba.dar(ModoAgente::Mirar, &[DestinoModo::Host(web)], 60);
    prueba.en_sesion(&[(1, web, "web-01")]);
    prueba.prefijo(KeyCode::Char('k'));
    assert!(prueba.texto().contains("libre"), "{}", prueba.texto());
    prueba.drenar();
    prueba.tecla(KeyCode::Char('t'));
    assert!(prueba.panel_arriba(), "sin confirmar: {}", prueba.texto());
    assert!(prueba.modo(libre).esta_quitado());
    assert!(!prueba.modo(mirar).esta_quitado());
    let enviados = prueba.drenar();
    assert_eq!(modos_cambiados(&enviados), 1);
    assert_eq!(al_remoto(&enviados).0, 0);
    let mensaje = prueba.mensaje();
    assert!(mensaje.contains("web-01"), "{mensaje}");
    assert!(mensaje.contains("db-01"), "{mensaje}");
    assert!(mensaje.contains("termina en su plazo"), "{mensaje}");
    prueba.tecla(KeyCode::Char('t'));
    assert_eq!(prueba.mensaje(), "web-01 no tiene vía libre");
}

/// La cabecera dice el modo, lo que queda y el sudo de la vía libre; `s` olvida
/// el sudo «hasta que acabe la ventana» del host.
#[test]
fn s_olvida_el_sudo_de_la_via_libre_que_dice_la_cabecera() {
    let mut prueba = Prueba::nueva(100, 30);
    let web = prueba.web;
    let modo = prueba.dar(ModoAgente::Libre, &[DestinoModo::Host(web)], 60);
    prueba.en_sesion(&[(1, web, "web-01")]);
    prueba.servidor(MensajeServidor::LibreAgentes {
        lista: vec![libre(
            modo,
            web,
            "web-01",
            EstadoLibre::Abierta,
            SudoLibre::Permitido,
        )],
    });
    prueba.prefijo(KeyCode::Char('k'));
    let texto = prueba.texto();
    assert!(texto.contains("libre · quedan"), "{texto}");
    assert!(texto.contains("hasta que acabe la ventana"), "{texto}");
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
    assert_eq!(olvidos.len(), 1, "{enviados:?}");
    assert_eq!(olvidos[0].1, web);
    prueba.servidor(MensajeServidor::SudoLibreOlvidado {
        peticion_id: olvidos[0].0,
        host_id: web,
    });
    assert!(
        prueba.mensaje().contains("olvidado en web-01"),
        "{}",
        prueba.mensaje()
    );
    prueba.servidor(MensajeServidor::LibreAgentes {
        lista: vec![libre(
            modo,
            web,
            "web-01",
            EstadoLibre::Abierta,
            SudoLibre::PidePermiso,
        )],
    });
    assert!(
        prueba.texto().contains("pide permiso"),
        "{}",
        prueba.texto()
    );
    prueba.tecla(KeyCode::Char('s'));
    assert!(prueba.drenar().is_empty());
    assert!(
        prueba.mensaje().contains("nada que olvidar"),
        "{}",
        prueba.mensaje()
    );
}

/// Ítem 35, desde el panel: un host suspendido (rojo sin marcar) deja
/// pendiente lo que iba a ser libre y la barra dice «vía libre suspendida»;
/// `a` en el panel abre ACEPTAR LA VÍA LIBRE de ese host con su aviso a la
/// vista, `↵` no acepta y `Ctrl+K` sí, y el panel vuelve.
#[test]
fn a_acepta_desde_el_panel_el_host_suspendido_viendo_su_aviso() {
    let mut prueba = Prueba::nueva(100, 30);
    let web = prueba.web;
    let modo = prueba.dar(ModoAgente::Libre, &[DestinoModo::Host(web)], 60);
    prueba.en_sesion(&[(1, web, "web-01")]);
    prueba.servidor(MensajeServidor::LibreAgentes {
        lista: vec![libre(
            modo,
            web,
            "web-01",
            EstadoLibre::Suspendida,
            SudoLibre::PidePermiso,
        )],
    });
    let barra = prueba.barra();
    assert!(
        barra.contains("vía libre suspendida en web-01 · ^] k"),
        "{barra}"
    );
    // El agente pide una orden que iba a ser libre: queda pendiente.
    let detalle = orden(agente(17), web, "touch /tmp/marca", NecesidadSudo::No);
    prueba.peticiones(vec![pendiente(&detalle)]);
    let barra = prueba.barra();
    assert!(
        barra.contains("⚠ claude pide una orden en web-01 · vía libre suspendida · ^] k"),
        "{barra}"
    );
    prueba.abrir_con(detalle);
    let texto = prueba.texto();
    assert!(texto.contains("suspendida"), "{texto}");
    assert!(texto.contains("a acepta"), "{texto}");
    prueba.drenar();
    prueba.tecla(KeyCode::Char('a'));
    let texto = prueba.texto();
    assert!(texto.contains("ACEPTAR LA VÍA LIBRE"), "{texto}");
    assert!(
        texto.contains("grupo docker: con vía libre puede ser root"),
        "{texto}"
    );
    assert!(
        !prueba.panel_arriba() && prueba.app.panel_agentes().is_some(),
        "el panel, debajo"
    );
    prueba.tecla(KeyCode::Enter);
    assert!(prueba.drenar().is_empty(), "↵ no acepta");
    prueba.ctrl_k();
    let enviados = prueba.drenar();
    let aceptados: Vec<(u64, i64)> = enviados
        .iter()
        .filter_map(|mensaje| match mensaje {
            MensajeCliente::AceptarLibre {
                peticion_id,
                host_id,
            } => Some((*peticion_id, *host_id)),
            _ => None,
        })
        .collect();
    assert_eq!(aceptados.len(), 1, "{enviados:?}");
    assert_eq!(aceptados[0].1, web);
    assert!(resoluciones(&enviados).is_empty(), "no aprueba la petición");
    assert!(
        prueba.panel_arriba(),
        "el panel vuelve:\n{}",
        prueba.texto()
    );
    assert_eq!(prueba.fase(), Some(FaseAprobacion::Revisando));
    prueba.servidor(MensajeServidor::LibreAceptada {
        peticion_id: aceptados[0].0,
        host_id: web,
    });
    assert!(
        prueba.mensaje().contains("vía libre aceptada en web-01"),
        "{}",
        prueba.mensaje()
    );
    assert_eq!(al_remoto(&prueba.drenar()).0, 0);
}

/// ÚLTIMO: lo último que hizo el agente en el host; `↵` pide lo que vio y lo
/// enseña encima del panel, que vuelve al cerrarlo.
#[test]
fn intro_en_ultimo_enseña_lo_que_vio_el_agente_encima_del_panel() {
    let mut prueba = Prueba::nueva(100, 30);
    let web = prueba.web;
    prueba.en_sesion(&[(1, web, "web-01")]);
    let actividad = |n: u64, host: &str, objetivo: &str| InfoActividadAgente {
        id: agente(n),
        epoca: ahora() - 60,
        agente: "claude".to_string(),
        host: host.to_string(),
        herramienta: "ejecutar".to_string(),
        objetivo: objetivo.to_string(),
        estado: EstadoPeticion::Hecha,
        duracion_ms: Some(200),
        resumen: "0".to_string(),
        libre: false,
    };
    prueba.servidor(MensajeServidor::ActividadAgentes {
        lista: vec![
            actividad(18, "web-01", "systemctl status nginx"),
            actividad(19, "db-01", "pg_lsclusters"),
        ],
    });
    prueba.prefijo(KeyCode::Char('k'));
    let texto = prueba.texto();
    assert!(texto.contains("ÚLTIMO"), "{texto}");
    assert!(texto.contains("systemctl status nginx"), "{texto}");
    assert!(
        !texto.contains("pg_lsclusters"),
        "solo lo de este host: {texto}"
    );
    assert_eq!(
        prueba.panel().cursor.id,
        Some(ClaveFila::Ultimo(agente(18)))
    );
    prueba.drenar();
    prueba.tecla(KeyCode::Enter);
    let enviados = prueba.drenar();
    let peticion_id = enviados
        .iter()
        .find_map(|mensaje| match mensaje {
            MensajeCliente::PedirSalidaAgente {
                peticion_id,
                peticion,
            } if *peticion == agente(18) => Some(*peticion_id),
            _ => None,
        })
        .unwrap_or_else(|| panic!("pide lo que vio: {enviados:?}"));
    prueba.servidor(MensajeServidor::SalidaAgente {
        peticion_id,
        peticion: agente(18),
        texto: Some("active (running) since mar 2026-12-01".to_string()),
        truncado: false,
        tapados: 0,
    });
    assert!(matches!(prueba.app.dialogo, Some(Dialogo::Agentes(_))));
    assert!(
        prueba.texto().contains("active (running)"),
        "{}",
        prueba.texto()
    );
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.panel_arriba(), "el panel vuelve");
    assert_eq!(al_remoto(&prueba.drenar()).0, 0);
    // Otra vez, pero el panel se cierra antes de que llegue: no se abre encima
    // del terminal (T164).
    prueba.tecla(KeyCode::Enter);
    let enviados = prueba.drenar();
    let peticion_id = enviados
        .iter()
        .find_map(|mensaje| match mensaje {
            MensajeCliente::PedirSalidaAgente { peticion_id, .. } => Some(*peticion_id),
            _ => None,
        })
        .unwrap_or_else(|| panic!("pide lo que vio: {enviados:?}"));
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.app.panel_agentes().is_none());
    prueba.servidor(MensajeServidor::SalidaAgente {
        peticion_id,
        peticion: agente(18),
        texto: Some("active (running)".to_string()),
        truncado: false,
        tapados: 0,
    });
    assert!(prueba.app.dialogo.is_none(), "nada encima del terminal");
    assert!(
        prueba.mensaje().contains("no se abre"),
        "{}",
        prueba.mensaje()
    );
    prueba.tecla(KeyCode::Char('w'));
    assert_eq!(al_remoto(&prueba.drenar()).1, b"w");
}

// ---------------------------------------------------- el resumen FIN

/// Ítem 66: en la Sesión, el resumen FIN no se abre solo: lo dice la barra
/// (con `^] k`, que abre el panel de ese host) y lo enseña el panel. Visto en
/// el panel, deja de avisarse y no vuelve a salir fuera de la Sesión.
#[test]
fn el_resumen_fin_sale_en_la_barra_y_en_el_panel_y_visto_alli_deja_de_avisarse() {
    let mut prueba = Prueba::nueva(120, 30);
    let web = prueba.web;
    prueba.en_sesion(&[(1, web, "web-01")]);
    prueba.servidor(MensajeServidor::ResumenLibre(resumen(
        7,
        vec![host_del_resumen(
            web,
            "web-01",
            "/etc/nginx/conf.d/app.conf",
        )],
    )));
    assert!(
        prueba.app.dialogo.is_none(),
        "nada se abre sobre el terminal"
    );
    let barra = prueba.barra();
    assert!(barra.contains("vía libre acabada en web-01"), "{barra}");
    assert!(barra.contains("^] k"), "{barra}");
    assert!(
        !barra.contains("nginx") && !barra.contains("bashrc"),
        "{barra}"
    );
    prueba.escribir("ls");
    assert_eq!(al_remoto(&prueba.drenar()).1, b"ls");

    prueba.prefijo(KeyCode::Char('k'));
    let texto = prueba.texto();
    assert!(texto.contains("FIN DE LA VÍA LIBRE · web-01"), "{texto}");
    assert!(texto.contains("/etc/nginx/conf.d/app.conf"), "{texto}");
    assert!(texto.contains("~/.bashrc"), "{texto}");
    assert!(matches!(
        prueba.panel().cursor.id,
        Some(ClaveFila::Fin { modo_id: 7, .. })
    ));
    assert!(prueba.elegida().is_none());
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.app.panel_agentes().is_none());
    assert!(
        prueba.app.agentes.resumenes.pendientes.is_empty(),
        "visto entero en el panel, se olvida (queda en REGISTRO)"
    );
    let barra = prueba.barra();
    assert!(!barra.contains("vía libre acabada"), "{barra}");
    // Fuera de la Sesión tampoco vuelve a salir.
    prueba.prefijo(KeyCode::Char('a'));
    assert_eq!(prueba.app.vista, Vista::Agentes);
    assert!(prueba.app.dialogo.is_none(), "{}", prueba.texto());
    assert_eq!(al_remoto(&prueba.drenar()).0, 0);
}

/// Con un host del resumen que no se ve en ningún panel: visto el de la
/// pestaña, la barra sigue diciendo el otro, con `^] a`, y fuera de la Sesión
/// el resumen sale.
#[test]
fn con_hosts_sin_ver_el_resumen_sigue_y_sale_fuera_de_la_sesion() {
    let mut prueba = Prueba::nueva(120, 30);
    let (web, db) = (prueba.web, prueba.db);
    prueba.en_sesion(&[(1, web, "web-01")]);
    prueba.servidor(MensajeServidor::ResumenLibre(resumen(
        8,
        vec![
            host_del_resumen(web, "web-01", "/etc/nginx/conf.d/app.conf"),
            host_del_resumen(db, "db-01", "/etc/postgresql/16/main/pg_hba.conf"),
        ],
    )));
    let barra = prueba.barra();
    assert!(
        barra.contains("vía libre acabada en web-01, db-01"),
        "{barra}"
    );
    assert!(barra.contains("^] k"), "{barra}");
    prueba.prefijo(KeyCode::Char('k'));
    let texto = prueba.texto();
    assert!(texto.contains("FIN DE LA VÍA LIBRE · web-01"), "{texto}");
    assert!(
        !texto.contains("pg_hba.conf"),
        "solo lo de este host: {texto}"
    );
    prueba.tecla(KeyCode::Esc);
    let barra = prueba.barra();
    assert!(barra.contains("vía libre acabada en db-01"), "{barra}");
    assert!(!barra.contains("web-01,"), "{barra}");
    assert!(barra.contains("^] a"), "{barra}");
    assert_eq!(prueba.app.agentes.resumenes.pendientes.len(), 1);
    prueba.prefijo(KeyCode::Char('a'));
    assert_eq!(prueba.app.vista, Vista::Agentes);
    assert!(
        matches!(
            &prueba.app.dialogo,
            Some(Dialogo::Agentes(dialogo)) if matches!(dialogo.as_ref(), DialogoAgentes::Fin(_))
        ),
        "{}",
        prueba.texto()
    );
}

/// C-3 de la revisión de cierre: cerrar el panel solo da por visto el resumen
/// FIN que se pintó entero. A 50×16 (estrecho: un bloque cada vez), con una
/// petición y un FIN del host, el panel abre en la petición y el FIN no se ve:
/// `Esc` no lo olvida y la barra lo sigue diciendo. Bajando al FIN se pinta
/// entero, y entonces sí. Y un `ResumenLibre` que llega con el panel abierto y
/// se cierra antes de pintarlo sigue esperando.
#[test]
fn cerrar_el_panel_solo_da_por_visto_el_fin_que_se_pinto_entero() {
    let mut prueba = Prueba::nueva(50, 16);
    let web = prueba.web;
    prueba.en_sesion(&[(1, web, "web-01")]);
    prueba.servidor(MensajeServidor::ResumenLibre(resumen(
        7,
        vec![host_del_resumen(
            web,
            "web-01",
            "/etc/nginx/conf.d/app.conf",
        )],
    )));
    let detalle = orden(agente(44), web, "uptime", NecesidadSudo::No);
    prueba.peticiones(vec![pendiente(&detalle)]);
    prueba.abrir_con(detalle.clone());
    let texto = prueba.texto();
    assert!(
        !texto.contains("FIN DE LA VÍA LIBRE"),
        "en estrecho se ve el bloque de la petición: {texto}"
    );
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.app.panel_agentes().is_none());
    assert_eq!(
        prueba.app.agentes.resumenes.pendientes.len(),
        1,
        "no se vio: sigue esperando"
    );
    assert!(prueba.app.agentes.resumenes.pendientes[0]
        .vistos_en_panel
        .is_empty());
    // Bajando al FIN se pinta entero: ahora sí cuenta como visto.
    prueba.abrir_con(detalle);
    prueba.tecla(KeyCode::Down);
    let texto = prueba.texto();
    assert!(texto.contains("FIN DE LA VÍA LIBRE"), "{texto}");
    assert!(texto.contains("~/.bashrc"), "{texto}");
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.app.panel_agentes().is_none());
    assert!(
        prueba.app.agentes.resumenes.pendientes.is_empty(),
        "visto entero en el panel, se olvida"
    );
    // Uno que llega con el panel abierto y se cierra en el mismo paso, sin
    // pintarlo, sigue esperando.
    prueba.prefijo(KeyCode::Char('k'));
    assert!(prueba.panel_arriba());
    prueba
        .app
        .procesar(Evento::Servidor(MensajeServidor::ResumenLibre(resumen(
            8,
            vec![host_del_resumen(web, "web-01", "/etc/hosts")],
        ))));
    prueba.app.procesar(Evento::Tecla(KeyEvent::new(
        KeyCode::Esc,
        KeyModifiers::NONE,
    )));
    prueba.paso();
    assert!(prueba.app.panel_agentes().is_none());
    assert_eq!(prueba.app.agentes.resumenes.pendientes.len(), 1);
    assert_eq!(al_remoto(&prueba.drenar()).0, 0);
}

/// C-3, en ancho: con poco alto, el FIN sale con menos filas de las que
/// tiene; cerrar sin verlas todas no lo olvida. Bajando por él (el cursor
/// recorre sus filas) se ven todas, aunque nunca a la vez, y entonces sí.
#[test]
fn un_fin_que_no_cabe_entero_cuenta_como_visto_al_recorrerlo() {
    let mut prueba = Prueba::nueva(80, 16);
    let web = prueba.web;
    prueba.en_sesion(&[(1, web, "web-01")]);
    let mut host = host_del_resumen(web, "web-01", "/etc/nginx/conf.d/app.conf");
    host.rutas_escritas = (0..12)
        .map(|n| format!("/srv/app/fichero-{n:02}.conf"))
        .collect();
    prueba.servidor(MensajeServidor::ResumenLibre(resumen(9, vec![host])));
    let detalle = orden(agente(45), web, "uptime", NecesidadSudo::No);
    prueba.peticiones(vec![pendiente(&detalle)]);
    prueba.abrir_con(detalle.clone());
    let texto = prueba.texto();
    assert!(texto.contains("FIN DE LA VÍA LIBRE"), "{texto}");
    assert!(!texto.contains("fichero-11"), "no cabe entero: {texto}");
    prueba.tecla(KeyCode::Esc);
    assert_eq!(
        prueba.app.agentes.resumenes.pendientes.len(),
        1,
        "visto a medias: sigue esperando"
    );
    // Recorriéndolo hasta el final, fila a fila.
    prueba.abrir_con(detalle);
    for _ in 0..30 {
        prueba.tecla(KeyCode::Down);
    }
    assert!(prueba.texto().contains("fichero-11"), "{}", prueba.texto());
    prueba.tecla(KeyCode::Esc);
    assert!(
        prueba.app.agentes.resumenes.pendientes.is_empty(),
        "visto entero (bajando), se olvida"
    );
}

// ------------------------------------------------ la barra de la Sesión

/// Ítems 72 y 87: la barra de la Sesión dice la tecla que funciona ahí: `^] k`
/// para el host del panel enfocado y para el de otro panel visible («(otro
/// panel)»), que es el que abre `prefijo k`; `^] a` para los demás; fuera de la
/// Sesión, `F11`. Nunca la orden ni la ruta (T140).
#[test]
fn la_barra_de_la_sesion_dice_la_tecla_que_funciona_y_nunca_la_orden_ni_la_ruta() {
    let mut prueba = Prueba::nueva(120, 30);
    let (web, db, app01) = (prueba.web, prueba.db, prueba.app01);
    prueba.en_sesion(&[(1, web, "web-01"), (2, db, "db-01")]);
    // Una escritura en db-01, que se ve en el otro panel.
    let escribir = escritura(agente(20), db, "db-01");
    prueba.peticiones(vec![pendiente(&escribir)]);
    let barra = prueba.barra();
    assert!(
        barra.contains("⚠ claude pide escribir en db-01 (otro panel) · ^] k"),
        "{barra}"
    );
    assert!(
        !barra.contains("/etc/nginx") && !barra.contains("app.conf"),
        "{barra}"
    );
    // `prefijo k` abre la de ese panel: la del aviso.
    prueba.prefijo(KeyCode::Char('k'));
    assert_eq!(prueba.panel().host_id, db);
    assert!(
        prueba.texto().contains("AGENTES · db-01"),
        "{}",
        prueba.texto()
    );
    prueba.tecla(KeyCode::Esc);

    // La del panel enfocado va antes.
    let sudo = orden(
        agente(21),
        web,
        "apt install -y fail2ban",
        NecesidadSudo::ConClave,
    );
    prueba.peticiones(vec![pendiente(&escribir), pendiente(&sudo)]);
    let barra = prueba.barra();
    assert!(
        barra.contains("⚠ 2 peticiones · claude pide sudo en web-01 · ^] k"),
        "{barra}"
    );
    assert!(
        !barra.contains("apt") && !barra.contains("app.conf"),
        "{barra}"
    );

    // La de un host que no se ve: `^] a` (en la Sesión F11 va al remoto); y
    // `prefijo k` abre el panel del enfocado, sin peticiones.
    let mut otra = orden(agente(22), app01, "reboot", NecesidadSudo::No);
    otra.host = "app-01".to_string();
    prueba.peticiones(vec![pendiente(&otra)]);
    let barra = prueba.barra();
    assert!(
        barra.contains("⚠ 1 petición de agentes · claude en app-01 · ^] a"),
        "{barra}"
    );
    assert!(!barra.contains("reboot"), "{barra}");
    prueba.prefijo(KeyCode::Char('k'));
    assert_eq!(prueba.panel().host_id, web);
    assert!(
        prueba.texto().contains("PENDIENTE · nada que aprobar"),
        "{}",
        prueba.texto()
    );
    prueba.tecla(KeyCode::Esc);

    // Fuera de la Sesión, F11.
    prueba.prefijo(KeyCode::Char('q'));
    assert_ne!(prueba.app.vista, Vista::Sesion);
    prueba.sin_mensaje();
    let barra = prueba.barra();
    assert!(barra.contains("F11"), "{barra}\n{}", prueba.texto());
    assert!(!barra.contains("^] k"), "{barra}");
}

// ------------------------------------- escritorio, paleta y ratón

/// Ítem 81: en una pestaña de escritorio remoto, `prefijo k` dice que los
/// escritorios no tienen agentes y no abre nada; la barra dice `^] a`.
#[test]
fn en_una_pestana_de_escritorio_prefijo_k_dice_que_no_tienen_agentes() {
    let mut prueba = Prueba::nueva(120, 40);
    let (web, win) = (prueba.web, prueba.win);
    let detalle = orden(agente(23), web, "uptime", NecesidadSudo::No);
    prueba.peticiones(vec![pendiente(&detalle)]);
    prueba.tecla(KeyCode::F(2));
    prueba.app.seleccionar_host_id(win);
    prueba.tecla(KeyCode::Enter);
    assert!(prueba
        .drenar()
        .iter()
        .any(|mensaje| matches!(mensaje, MensajeCliente::AbrirEscritorio { host_id, .. } if *host_id == win)));
    prueba.servidor(MensajeServidor::Escritorios {
        lista: vec![InfoEscritorio {
            id: 7,
            host_id: win,
            nombre: "win-01".to_string(),
            tipo: TipoHost::Rdp,
            estado: EstadoEscritorio::Abierto,
            fase: None,
            motivo: None,
            visor: true,
            sin_visor_desde: None,
            ancho: 1920,
            alto: 1080,
            imagen: None,
            fps: 0,
            directo: false,
            a_traves_de: None,
            desde: ahora() - 60,
            redimensionable: false,
        }],
    });
    assert_eq!(prueba.app.vista, Vista::Sesion, "{}", prueba.texto());
    assert_eq!(prueba.app.escritorio_activo_id(), Some(7));
    prueba.sin_mensaje();
    let barra = prueba.barra();
    assert!(barra.contains("^] a"), "{barra}\n{}", prueba.texto());
    assert!(!barra.contains("^] k"), "{barra}");
    prueba.drenar();
    prueba.prefijo(KeyCode::Char('k'));
    assert!(prueba.app.dialogo.is_none());
    assert!(prueba.app.panel_agentes().is_none());
    assert_eq!(prueba.mensaje(), "los escritorios no tienen agentes");
    assert!(detalle_pedido(&prueba.drenar(), agente(23)).is_none());
}

/// Ítem 88: la ayuda de la Sesión (`prefijo ?`) dice `^] k`; la paleta (que
/// no se abre en la Sesión: allí `Ctrl+P` va al remoto) lleva a la Sesión y
/// abre el panel del host de la pestaña; y «terminar la vía libre · …» la
/// termina.
#[test]
fn la_ayuda_dice_prefijo_k_y_la_paleta_abre_el_panel_y_termina_la_via_libre() {
    let mut prueba = Prueba::nueva(120, 40);
    let web = prueba.web;
    let libre = prueba.dar(ModoAgente::Libre, &[DestinoModo::Host(web)], 60);
    prueba.en_sesion(&[(1, web, "web-01")]);
    prueba.prefijo(KeyCode::Char('?'));
    let texto = prueba.texto();
    assert!(texto.contains("panel de agentes del host"), "{texto}");
    assert!(texto.contains("^] k"), "{texto}");
    prueba.tecla(KeyCode::Esc);
    assert!(!prueba.app.ayuda);
    assert_eq!(al_remoto(&prueba.drenar()).0, 0);
    let detalle = orden(agente(24), web, "uptime", NecesidadSudo::No);
    prueba.peticiones(vec![pendiente(&detalle)]);
    prueba.prefijo(KeyCode::Char('q'));
    assert_ne!(prueba.app.vista, Vista::Sesion);
    prueba.drenar();
    prueba.tecla_con(KeyCode::Char('p'), KeyModifiers::CONTROL);
    prueba.escribir("panel de agentes");
    assert!(
        prueba.texto().contains("panel de agentes del host (^] k)"),
        "{}",
        prueba.texto()
    );
    prueba.tecla(KeyCode::Enter);
    assert_eq!(prueba.app.vista, Vista::Sesion);
    assert_eq!(prueba.panel().host_id, web);
    prueba.contestar(detalle);
    assert_eq!(prueba.fase(), Some(FaseAprobacion::Revisando));
    prueba.tecla(KeyCode::Esc);
    assert_eq!(al_remoto(&prueba.drenar()).0, 0);

    prueba.prefijo(KeyCode::Char('q'));
    prueba.tecla_con(KeyCode::Char('p'), KeyModifiers::CONTROL);
    prueba.escribir("terminar la vía libre");
    assert!(
        prueba.texto().contains("terminar la vía libre · web-01"),
        "{}",
        prueba.texto()
    );
    prueba.tecla(KeyCode::Enter);
    assert!(prueba.modo(libre).esta_quitado());
    assert_eq!(modos_cambiados(&prueba.drenar()), 1);
}

/// El ratón no llega al remoto (ni enfoca ni abre el historial) con el panel,
/// otro diálogo o la deliberación encima; sin nada encima, sí.
#[test]
fn el_raton_no_llega_al_remoto_con_el_panel_o_un_dialogo_abiertos() {
    let mut prueba = Prueba::nueva(120, 40);
    let web = prueba.web;
    verificar_salud(&mut prueba, web);
    prueba.en_sesion(&[(1, web, "web-01")]);
    prueba.volcar(1, "\x1b[?1002;1006h");
    prueba.drenar();
    // Sin nada encima llega (la prueba no es del arnés).
    prueba.raton_en_el_terminal();
    assert!(al_remoto(&prueba.drenar()).0 > 0);

    // Con el panel.
    let detalle = orden(agente(25), web, "uptime", NecesidadSudo::No);
    prueba.peticiones(vec![pendiente(&detalle)]);
    prueba.abrir_con(detalle);
    prueba.raton_en_el_terminal();
    assert!(prueba.panel_arriba());
    assert!(prueba.app.historial.is_none());
    assert_eq!(al_remoto(&prueba.drenar()).0, 0);
    prueba.tecla(KeyCode::Esc);

    // Con otro diálogo: el aviso de un pegado de varias líneas sin corchetes.
    prueba.pegar("uno\ndos\n");
    assert!(matches!(
        prueba.app.dialogo,
        Some(Dialogo::Confirmar { .. })
    ));
    prueba.raton_en_el_terminal();
    assert_eq!(al_remoto(&prueba.drenar()).0, 0);
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.app.dialogo.is_none());

    // Con la deliberación que sale del panel (el panel, aparcado).
    let delibera = servicio_deliberado(agente(26), web, "reiniciar");
    prueba.peticiones(vec![pendiente(&delibera)]);
    prueba.prefijo(KeyCode::Char('k'));
    prueba.contestar(delibera);
    assert!(prueba.app.deliberacion.is_some());
    prueba.raton_en_el_terminal();
    assert_eq!(al_remoto(&prueba.drenar()).0, 0);
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.panel_arriba());
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.app.panel_agentes().is_none());

    // Cerrado todo, vuelve a llegar.
    prueba.drenar();
    prueba.raton_en_el_terminal();
    assert!(al_remoto(&prueba.drenar()).0 > 0);
}

// ---------------------------------------- la deliberación encima del panel

/// Lo que delibera abre la deliberación MAGI desde el panel: el panel no se
/// pinta encima ni se lleva sus teclas, y nada llega al terminal. `Ctrl+K` la
/// aprueba (con la deliberación) y el panel vuelve con la petición
/// «aprobando…»; cancelada con `Esc`, el panel vuelve en el mismo paso y la
/// tecla siguiente es suya.
#[test]
fn la_deliberacion_sale_del_panel_y_el_panel_vuelve_al_acabar() {
    let mut prueba = Prueba::nueva(120, 40);
    let web = prueba.web;
    verificar_salud(&mut prueba, web);
    prueba.en_sesion(&[(1, web, "web-01")]);
    prueba.volcar(1, "\x1b[?2004h");
    let reiniciar = servicio_deliberado(agente(27), web, "reiniciar");
    prueba.peticiones(vec![pendiente(&reiniciar)]);
    prueba.prefijo(KeyCode::Char('k'));
    prueba.contestar(reiniciar);
    assert!(prueba.app.deliberacion.is_some(), "deliberación abierta");
    assert!(prueba.app.dialogo.is_none(), "el panel no está encima");
    assert!(
        prueba.app.panel_agentes().is_some(),
        "aparcado, sigue abierto"
    );
    let texto = prueba.texto();
    assert!(texto.contains("DELIBERACIÓN MAGI"), "{texto}");
    assert!(!texto.contains("AGENTES · web-01"), "{texto}");
    // Nada llega al terminal mientras tanto; `↵` no ejecuta.
    prueba.escribir("zw");
    prueba.pegar("ls\n");
    prueba.tecla(KeyCode::Enter);
    let enviados = prueba.drenar();
    assert_eq!(al_remoto(&enviados).0, 0, "{enviados:?}");
    assert!(resoluciones(&enviados).is_empty());
    assert!(prueba.app.deliberacion.is_some());

    prueba.ctrl_k();
    let aprobacion = una_resolucion(&mut prueba);
    assert_eq!(aprobacion.peticion, agente(27));
    assert!(aprobacion.deliberada, "con la deliberación");
    assert!(prueba.app.deliberacion.is_none());
    assert!(
        prueba.panel_arriba(),
        "el panel vuelve:\n{}",
        prueba.texto()
    );
    assert_eq!(prueba.fase(), Some(FaseAprobacion::Aprobando));
    assert!(
        prueba.texto().contains("AGENTES · web-01"),
        "{}",
        prueba.texto()
    );
    prueba.servidor(aprobada(aprobacion.peticion_id, agente(27)));
    assert!(prueba.panel_arriba());
    assert!(prueba.elegida().is_none());

    // Otra, cancelada: el panel vuelve en el mismo paso.
    let parar = servicio_deliberado(agente(28), web, "parar");
    prueba.peticiones(vec![pendiente(&parar)]);
    prueba.tecla(KeyCode::Enter);
    prueba.contestar(parar);
    assert!(prueba.app.deliberacion.is_some());
    prueba.tecla(KeyCode::Esc);
    assert!(prueba.app.deliberacion.is_none());
    assert!(prueba.panel_arriba(), "vuelve en el mismo paso");
    prueba.tecla(KeyCode::Char('w'));
    assert!(prueba.panel_arriba());
    let enviados = prueba.drenar();
    assert_eq!(al_remoto(&enviados).0, 0, "{enviados:?}");
    assert!(resoluciones(&enviados).is_empty());
}
