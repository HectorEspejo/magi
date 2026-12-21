use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use anyhow::{Context, Result};
use crossterm::event::{KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config as ConfigNucleo, Matcher};
use tokio::sync::mpsc;
use tokio::sync::oneshot;
use tracing::warn;
use zeroize::Zeroizing;

use crate::almacen::Almacen;
use crate::app::sesion::PeticionTerminal;
use crate::cliente;
use crate::conexion::{self, ComandoConexion, EventoConexion, PlanConexion};
use crate::config::{Config, Rutas};
use crate::flota::{self, PeticionSondeo};
use crate::identidades::Identidades;
use crate::modelo::{
    self, fecha_ahora, DatosHost, DatosTunel, EntradaRegistro, Grupo, Host, IdentidadRef, Origen,
    ResultadoRegistro, Sondeo, TipoTunel, Tunel, UltimoEstado,
};
use crate::protocolo::{self, EstadoSesionRemota};
use crate::registro::FiltroRegistro;
use crate::sshconfig;
use crate::tema::Tema;
use crate::ui::componentes::{AreaTexto, CampoTexto, Desplegable, Opcion, ValorOpcion};
use crate::ui::disposicion::{Disposicion, Lista};
use crate::ui::Vista;
use magi_nucleo::escritorio::{InfoEscritorio, OpcionesEscritorio, TamanoEscritorio, TipoHost};
use ratatui::backend::Backend;
use ratatui::layout::Rect;
use ratatui::Terminal;

pub mod agentes;
pub mod agentes_aprobacion;
pub mod agentes_panel;
pub mod agentes_retencion;
pub mod dialogo_magi;
pub mod edicion;
pub mod enlaces;
pub mod escritorios;
pub mod escritura_varios;
pub mod ficha_agentes;
pub mod formulario_snippet;
pub mod geometria;
pub mod guardadas;
pub mod historial;
pub mod lanzar;
pub mod llavero;
pub mod paneles;
pub mod pegado;
pub mod permisos;
pub mod persistentes;
pub mod persistentes_nueva;
pub mod portapapeles;
pub mod raton;
pub mod rejilla;
mod resultados;
pub mod servicios;
pub mod servidor_anterior;
pub mod sesion;
pub mod sincronizacion;
pub mod sincronizar;
mod snippets;
pub mod teclado;
pub mod termux;
pub mod termux_teclas;

pub use dialogo_magi::DeliberacionAbierta;
pub use geometria::Geometria;
pub use lanzar::{AccionLanzar, AccionPaletaLanzar, DialogoEjecutar, EstadoLanzar};
pub use persistentes::{
    AccionPaletaPersistentes, AccionPersistentes, DialogoPersistentes, EstadoPersistentes,
};
pub use resultados::{AccionResultados, EstadoResultados};
pub use snippets::{AccionPaletaSnippets, AccionSnippets, DialogoSnippets, EstadoSnippets};

/// Entradas que carga cada página de la vista Registro.
pub const REGISTRO_PAGINA: i64 = 200;

/// Primer `peticion_id` de las operaciones de Archivos que viven en la `App`
/// (edición, permisos y sincronización, Fase 8): su rango no se cruza con el
/// del panel (desde 0, se reinicia al cambiar de host), los túneles (2^40) ni
/// las ejecuciones (2^44).
pub const RANGO_ARCHIVOS_APP: u64 = 1 << 42;

/// Primer `peticion_id` de las peticiones del terminal (capturas, tmux y
/// túneles temporales, Fase 15): por encima de todos los demás rangos.
pub const RANGO_TERMINAL: u64 = 1 << 49;

/// Operación de Archivos de la Fase 8 en vuelo, por `peticion_id`. Cada
/// módulo define la suya y recibe aquí su respuesta.
#[derive(Debug)]
pub enum PeticionArchivos {
    Edicion(edicion::PeticionEdicion),
    Permisos(permisos::PeticionPermisosCliente),
    Sincronizacion(sincronizar::PeticionSincronizacion),
}

/// Lo que el servidor contesta a una `PeticionArchivos`.
#[derive(Debug)]
pub enum RespuestaArchivos {
    Hecho(Option<String>),
    Error(String),
    Stat(Option<crate::archivos::Entrada>),
    Arbol {
        entradas: Vec<protocolo::EntradaArbol>,
        magiignore: Option<String>,
        excluidos: u32,
        fin: bool,
    },
    RutaTemporal(String),
}

/// Resultado de un hilo de la vista Archivos (recorridos y `chmod` locales).
#[derive(Debug)]
pub enum EventoArchivos {
    Permisos(permisos::EventoPermisos),
    Sincronizacion(sincronizar::EventoSincronizacion),
}

pub struct EstadoRegistro {
    pub entradas: Vec<EntradaRegistro>,
    pub total: i64,
    pub filtro: FiltroRegistro,
    pub campo: CampoTexto,
    pub texto_activo: bool,
    pub seleccion: usize,
    /// Primera entrada visible (la reescribe cada pintado).
    pub desplazamiento: usize,
}

impl EstadoRegistro {
    pub fn nuevo() -> Self {
        Self {
            entradas: Vec::new(),
            total: 0,
            filtro: FiltroRegistro::default(),
            campo: CampoTexto::default(),
            texto_activo: false,
            seleccion: 0,
            desplazamiento: 0,
        }
    }

    pub fn entrada_seleccionada(&self) -> Option<&EntradaRegistro> {
        self.entradas.get(self.seleccion)
    }
}

pub struct ExportacionRegistro {
    pub json: bool,
    pub campo: CampoTexto,
    /// 0 = formato, 1 = ruta.
    pub foco: usize,
}

/// Campos del diálogo de generación de clave.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampoGeneracion {
    Fichero,
    Tipo,
    Comentario,
    Frase,
    Repetir,
    Agente,
    Copiar,
}

pub const ORDEN_GENERACION: [CampoGeneracion; 7] = [
    CampoGeneracion::Fichero,
    CampoGeneracion::Tipo,
    CampoGeneracion::Comentario,
    CampoGeneracion::Frase,
    CampoGeneracion::Repetir,
    CampoGeneracion::Agente,
    CampoGeneracion::Copiar,
];

pub struct EstadoGeneracion {
    pub campo: CampoGeneracion,
    pub fichero: CampoTexto,
    pub rsa: bool,
    pub comentario: CampoTexto,
    pub frase: CampoTexto,
    pub repetir: CampoTexto,
    pub agente: bool,
    pub copiar: bool,
}

pub enum AccionGeneracion {
    Nada,
    Generar,
    Cancelar,
}

impl EstadoGeneracion {
    pub fn nuevo() -> Self {
        let comentario = std::env::var("USER").unwrap_or_default();
        Self {
            campo: CampoGeneracion::Fichero,
            fichero: CampoTexto::nuevo("id_ed25519"),
            rsa: false,
            comentario: CampoTexto::nuevo(comentario),
            frase: CampoTexto::default(),
            repetir: CampoTexto::default(),
            agente: true,
            copiar: true,
        }
    }

    fn avanzar(&mut self, paso: i32) {
        let posicion = ORDEN_GENERACION
            .iter()
            .position(|campo| *campo == self.campo)
            .unwrap_or(0) as i32;
        let total = ORDEN_GENERACION.len() as i32;
        self.campo = ORDEN_GENERACION[(posicion + paso).rem_euclid(total) as usize];
    }

    fn editar(&mut self, tecla: &KeyEvent) {
        match self.campo {
            CampoGeneracion::Fichero => {
                self.fichero.manejar_tecla(tecla);
            }
            CampoGeneracion::Comentario => {
                self.comentario.manejar_tecla(tecla);
            }
            CampoGeneracion::Frase => {
                self.frase.manejar_tecla(tecla);
            }
            CampoGeneracion::Repetir => {
                self.repetir.manejar_tecla(tecla);
            }
            _ => {}
        }
    }

    pub fn manejar_tecla(&mut self, tecla: &KeyEvent) -> AccionGeneracion {
        if tecla.modifiers.contains(KeyModifiers::CONTROL) {
            if tecla.code == KeyCode::Char('s') {
                return AccionGeneracion::Generar;
            }
            return AccionGeneracion::Nada;
        }
        match tecla.code {
            KeyCode::Esc => return AccionGeneracion::Cancelar,
            KeyCode::Tab => {
                self.avanzar(1);
                return AccionGeneracion::Nada;
            }
            KeyCode::BackTab => {
                self.avanzar(-1);
                return AccionGeneracion::Nada;
            }
            KeyCode::Char(' ') => match self.campo {
                CampoGeneracion::Tipo => self.rsa = !self.rsa,
                CampoGeneracion::Agente => self.agente = !self.agente,
                CampoGeneracion::Copiar => self.copiar = !self.copiar,
                _ => self.editar(tecla),
            },
            _ => self.editar(tecla),
        }
        AccionGeneracion::Nada
    }
}

// ---------------------------------------------------------------- túneles

/// Campos del diálogo de túnel, en el orden en el que los recorre `Tab`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampoTunel {
    Host,
    Nombre,
    Tipo,
    EscuchaDireccion,
    EscuchaPuerto,
    DestinoDireccion,
    DestinoPuerto,
    Automatico,
}

pub const ORDEN_TUNELES: [CampoTunel; 8] = [
    CampoTunel::Host,
    CampoTunel::Nombre,
    CampoTunel::Tipo,
    CampoTunel::EscuchaDireccion,
    CampoTunel::EscuchaPuerto,
    CampoTunel::DestinoDireccion,
    CampoTunel::DestinoPuerto,
    CampoTunel::Automatico,
];

/// Estado del diálogo de alta y edición de un túnel.
pub struct FormularioTunel {
    /// `Some` cuando se edita una fila de `TUNELES`.
    pub id: Option<i64>,
    /// Desplegable de hosts: `ValorOpcion::Salto` es la única variante que
    /// lleva un id de host, y aquí es justo lo que hace falta.
    pub host: Desplegable,
    pub nombre: CampoTexto,
    pub tipo: TipoTunel,
    pub escucha_direccion: CampoTexto,
    pub escucha_puerto: CampoTexto,
    pub destino_direccion: CampoTexto,
    pub destino_puerto: CampoTexto,
    pub automatico: bool,
    pub foco: CampoTunel,
    /// El túnel estaba en marcha al abrir la edición: al guardar se ofrece
    /// volver a levantarlo.
    pub relanzar_al_guardar: bool,
}

pub enum AccionTunel {
    Nada,
    Guardar,
    Cancelar,
}

/// Operación de túnel pedida al servidor y aún sin respuesta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeticionTunel {
    Activar,
    Parar,
    Relanzar,
}

impl PeticionTunel {
    fn etiqueta(self) -> &'static str {
        match self {
            PeticionTunel::Activar => "no se pudo activar el túnel",
            PeticionTunel::Parar => "no se pudo parar el túnel",
            PeticionTunel::Relanzar => "no se pudo relanzar el túnel",
        }
    }
}

impl FormularioTunel {
    /// Formulario de alta, con `host_id` preseleccionado si está en la lista.
    pub fn nuevo(hosts: &[Host], host_id: Option<i64>) -> Self {
        let mut host = desplegable_hosts(hosts);
        if let Some(id) = host_id {
            host.seleccionar_valor(&ValorOpcion::Salto(id));
        }
        Self {
            id: None,
            host,
            nombre: CampoTexto::default(),
            tipo: TipoTunel::Local,
            escucha_direccion: CampoTexto::nuevo("127.0.0.1"),
            escucha_puerto: CampoTexto::default(),
            destino_direccion: CampoTexto::default(),
            destino_puerto: CampoTexto::default(),
            automatico: false,
            foco: CampoTunel::Host,
            relanzar_al_guardar: false,
        }
    }

    /// Formulario de edición, con los datos de la fila ya fijados.
    pub fn desde(tunel: &Tunel, hosts: &[Host]) -> Self {
        let mut formulario = Self::nuevo(hosts, Some(tunel.host_id));
        formulario.id = Some(tunel.id);
        formulario.nombre = CampoTexto::nuevo(tunel.nombre.clone());
        formulario.tipo = tunel.tipo;
        if let Some((direccion, puerto)) = modelo::partir_direccion_puerto(&tunel.escucha) {
            formulario.escucha_direccion = CampoTexto::nuevo(direccion);
            formulario.escucha_puerto = CampoTexto::nuevo(puerto.to_string());
        }
        if let Some(destino) = tunel.destino.as_deref() {
            if let Some((direccion, puerto)) = modelo::partir_direccion_puerto(destino) {
                formulario.destino_direccion = CampoTexto::nuevo(direccion);
                formulario.destino_puerto = CampoTexto::nuevo(puerto.to_string());
            }
        }
        formulario.automatico = tunel.automatico;
        formulario
    }

    /// Datos del túnel tal y como los valida y guarda el almacén.
    pub fn datos(&self) -> DatosTunel {
        let host_id = match self.host.valor_seleccionado() {
            ValorOpcion::Salto(id) => id,
            _ => 0,
        };
        DatosTunel {
            host_id,
            nombre: self.nombre.texto.trim().to_string(),
            tipo: self.tipo,
            escucha: self.escucha(),
            destino: if self.tipo.lleva_destino() && !self.destino_direccion.texto.trim().is_empty()
            {
                match puerto(&self.destino_puerto.texto) {
                    Some(puerto) => Some(modelo::juntar_direccion_puerto(
                        self.destino_direccion.texto.trim(),
                        puerto,
                    )),
                    // Sin puerto legible no hay destino: se avisa al guardar.
                    None => Some(self.destino_direccion.texto.trim().to_string()),
                }
            } else {
                None
            },
            automatico: self.automatico,
        }
    }

    /// Escucha compuesta con los dos campos del formulario.
    /// Escucha tal cual la escribió el usuario, sin arreglar puertos: si el
    /// puerto no se puede leer, se queda el texto para poder avisar.
    pub fn escucha(&self) -> String {
        match puerto(&self.escucha_puerto.texto) {
            Some(puerto) => {
                modelo::juntar_direccion_puerto(self.escucha_direccion.texto.trim(), puerto)
            }
            None => self.escucha_puerto.texto.trim().to_string(),
        }
    }

    /// Aviso en ámbar del diálogo, si la escucha lo merece.
    pub fn aviso(&self) -> Option<String> {
        modelo::aviso_escucha(self.tipo, &self.escucha())
    }

    /// Siguiente campo alcanzable en el orden del `Tab`.
    fn avanzar(&mut self, paso: i32) {
        let total = ORDEN_TUNELES.len() as i32;
        let mut posicion = ORDEN_TUNELES
            .iter()
            .position(|campo| *campo == self.foco)
            .unwrap_or(0) as i32;
        for _ in 0..total {
            posicion = (posicion + paso).rem_euclid(total);
            let campo = ORDEN_TUNELES[posicion as usize];
            if self.alcanzable(campo) {
                self.foco = campo;
                return;
            }
        }
    }

    /// El destino no se visita cuando el tipo es dinámico.
    fn alcanzable(&self, campo: CampoTunel) -> bool {
        match campo {
            CampoTunel::DestinoDireccion | CampoTunel::DestinoPuerto => self.tipo.lleva_destino(),
            _ => true,
        }
    }

    fn cambiar_tipo(&mut self, paso: i32) {
        let tipos = [TipoTunel::Local, TipoTunel::Remoto, TipoTunel::Dinamico];
        let actual = tipos
            .iter()
            .position(|tipo| *tipo == self.tipo)
            .unwrap_or(0) as i32;
        self.tipo = tipos[(actual + paso).rem_euclid(tipos.len() as i32) as usize];
        if !self.tipo.lleva_destino()
            && matches!(
                self.foco,
                CampoTunel::DestinoDireccion | CampoTunel::DestinoPuerto
            )
        {
            self.foco = CampoTunel::Tipo;
        }
    }

    fn editar(&mut self, tecla: &KeyEvent) {
        match self.foco {
            CampoTunel::Nombre => {
                self.nombre.manejar_tecla(tecla);
            }
            CampoTunel::EscuchaDireccion => {
                self.escucha_direccion.manejar_tecla(tecla);
            }
            CampoTunel::EscuchaPuerto if es_edicion_de_puerto(tecla) => {
                self.escucha_puerto.manejar_tecla(tecla);
            }
            CampoTunel::DestinoDireccion => {
                self.destino_direccion.manejar_tecla(tecla);
            }
            CampoTunel::DestinoPuerto if es_edicion_de_puerto(tecla) => {
                self.destino_puerto.manejar_tecla(tecla);
            }
            _ => {}
        }
    }

    pub fn manejar_tecla(&mut self, tecla: &KeyEvent) -> AccionTunel {
        // Guardar y cancelar valen siempre, también con el desplegable abierto:
        // si no, `^s` se perdería dentro del filtro de hosts.
        if tecla.modifiers.contains(KeyModifiers::CONTROL) && tecla.code == KeyCode::Char('s') {
            return AccionTunel::Guardar;
        }
        // El desplegable abierto se queda con las teclas (filtro, ↑↓, ↵, esc).
        if self.host.abierto {
            self.host.manejar_tecla(tecla);
            return AccionTunel::Nada;
        }
        if tecla.modifiers.contains(KeyModifiers::CONTROL) {
            if tecla.code == KeyCode::Char('s') {
                return AccionTunel::Guardar;
            }
            return AccionTunel::Nada;
        }
        match tecla.code {
            KeyCode::Esc => return AccionTunel::Cancelar,
            KeyCode::Tab => {
                self.avanzar(1);
                return AccionTunel::Nada;
            }
            KeyCode::BackTab => {
                self.avanzar(-1);
                return AccionTunel::Nada;
            }
            KeyCode::Char(' ') => match self.foco {
                CampoTunel::Tipo => self.cambiar_tipo(1),
                CampoTunel::Automatico => self.automatico = !self.automatico,
                // En los campos de texto el espacio es un carácter más.
                _ => self.editar(tecla),
            },
            KeyCode::Left | KeyCode::Right if self.foco == CampoTunel::Tipo => {
                self.cambiar_tipo(if tecla.code == KeyCode::Left { -1 } else { 1 });
            }
            KeyCode::Enter if self.foco == CampoTunel::Host => self.host.abrir(),
            _ => self.editar(tecla),
        }
        AccionTunel::Nada
    }
}

/// Desplegable de hosts del diálogo de túnel. Solo hosts SSH (Fase 12: un
/// escritorio no tiene terminal, SFTP ni túneles).
fn desplegable_hosts(hosts: &[Host]) -> Desplegable {
    Desplegable::nuevo(
        hosts
            .iter()
            .filter(|host| host.tipo.es_ssh())
            .map(|host| Opcion {
                etiqueta: host.nombre.clone(),
                valor: ValorOpcion::Salto(host.id),
            })
            .collect(),
    )
}

/// Puerto de un campo de texto: vacío o ilegible es el 0 («el que asigne el
/// sistema»).
/// Puerto de un campo del formulario. `None` si lo escrito no es un puerto
/// (vacío, letras, fuera de rango): quien llama tiene que decirlo, no quedarse
/// con un 0 que cambiaría el significado del túnel.
fn puerto(texto: &str) -> Option<u16> {
    texto.trim().parse::<u16>().ok()
}

/// En los campos de puerto solo entran dígitos.
fn es_edicion_de_puerto(tecla: &KeyEvent) -> bool {
    match tecla.code {
        KeyCode::Char(caracter) => {
            caracter.is_ascii_digit() && !tecla.modifiers.contains(KeyModifiers::CONTROL)
        }
        _ => true,
    }
}

/// Eventos que llegan al bucle principal de la UI.
pub enum Evento {
    Tecla(KeyEvent),
    Redimension(u16, u16),
    Tick,
    Conexion(EventoConexion),
    /// Mensaje del servidor de sesiones (sesiones, estados, diálogos…).
    Servidor(crate::protocolo::MensajeServidor),
    /// EOF del socket sin `Adios`: el servidor ha caído.
    ServidorCaido,
    /// La conexión con el servidor se ha restablecido (relanzado).
    ServidorConectado(Result<cliente::Cliente, String>),
    /// Resultado de sustituir el servidor de sesiones anterior (Fase 9): no
    /// bloquea la UI mientras se espera a que libere socket y lock.
    Sustitucion(Result<cliente::Cliente, cliente::FalloSustitucion>),
    /// Pestañas con pantalla repintada (coalescido a ~30 fps por el cliente).
    Pantallas(Vec<u32>),
    Identidades(Identidades),
    Sondeo(Sondeo),
    /// Resultado de una comprobación de la deliberación MAGI.
    Deliberacion(crate::deliberacion::ResultadoComprobacion),
    /// Pegado del terminal exterior (Fase 15): ya saneado en el despacho.
    Pegado(String),
    /// Evento de ratón del terminal exterior (Fase 15).
    Raton(crossterm::event::MouseEvent),
    /// La terminal exterior gana o pierde el foco (Fase 15, modo 1004).
    FocoExterior(bool),
    /// Resultado de un hilo de Archivos (Fase 8).
    Archivos(EventoArchivos),
    ClaveGenerada(Result<crate::identidades::ClaveGenerada, String>),
    /// Eventos de la sincronización del inventario (Fase 10): el bucle es el
    /// único escritor de SQLite y aquí llegan las esperas ya cumplidas.
    Inventario(sincronizacion::EventoInventario),
    /// Resultado de una tarea de scrypt del llavero de fichero (Fase 17).
    Llavero(llavero::EventoLlavero),
    /// Lo que vuelve de una tarea de Termux: portapapeles, enlaces, visor y
    /// estado del servidor (Fase 17).
    Termux(termux::EventoTermux),
}

#[derive(Debug, Clone)]
pub struct Mensaje {
    pub texto: String,
    pub error: bool,
    pub creado: Instant,
}

/// Panel de Flota que se ve en modo estrecho (en normal se ven los dos).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PanelFlota {
    Lista,
    Detalle,
}

#[derive(Debug, Clone)]
pub enum Fila {
    Grupo {
        grupo_id: Option<i64>,
        nombre: String,
        plegado: bool,
        total: usize,
        filtrado: bool,
    },
    Host {
        indice: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampoFicha {
    Nombre,
    Direccion,
    Puerto,
    Grupo,
    Etiquetas,
    Usuario,
    Identidad,
    Salto,
    /// «Snippet al conectar» (desplegable del bloque «Al conectar»).
    Snippet,
    Multiplexar,
    Mantener,
    Keepalive,
    /// Bloque «Verificaciones previas»: casilla de salud (MELCHIOR-1).
    Salud,
    /// Casilla de backup reciente (BALTHASAR-2) y sus dos campos.
    Backup,
    BackupRuta,
    BackupPatron,
    /// Casilla de tests en verde (CASPER-3) y su comando local.
    Tests,
    TestsComando,
    Servicios,
    Opciones,
    /// Bloque de túneles del host (no es un campo de texto).
    Tuneles,
    /// Bloque de comprobaciones de servicio propias (Fase 13).
    Comprobaciones,
    // ------------------------------------------------ escritorios (Fase 12)
    /// Selector de tipo de host: solo al crear uno (después es fijo).
    Tipo,
    /// Dominio de Windows (RDP).
    Dominio,
    /// Modo de la contraseña: guardar en el llavero, pedir siempre o, en VNC,
    /// sin contraseña.
    ContrasenaModo,
    /// Contraseña que se guardará en el llavero al guardar la ficha.
    Contrasena,
    /// Tamaño del escritorio: ventana o fijo.
    Tamano,
    /// Tamaño fijo (AxH), cuando toca.
    TamanoFijo,
    /// Distribución de teclado que se anuncia a Windows (RDP).
    Teclado,
    /// Texto en los dos sentidos.
    Portapapeles,
    /// Pantalla X11 de voxl.
    Pantalla,
    /// Programa de voxl.
    Programa,
    /// Olvidar la huella del certificado (con confirmación).
    OlvidarHuella,
    /// Olvidar la contraseña del llavero (con confirmación).
    OlvidarContrasena,
    // ------------------------------------------------ sesiones (Fase 16)
    /// «Todas las sesiones persistentes» del bloque SESIONES: la marca del
    /// host, que viaja a los demás equipos.
    SesionesPersistentes,
    // ------------------------------------------------ terminal (Fase 15)
    /// Reconexión automática de las pestañas de este host.
    Reconectar,
    /// Permitir que el host escriba en el portapapeles (OSC 52).
    PortapapelesRemoto,
    // ------------------------------------------------ agentes (Fase 18)
    /// Casilla «Nunca para agentes» del bloque AGENTES: pone o quita la
    /// etiqueta `sin-agentes` del campo de etiquetas.
    SinAgentes,
}

pub const ORDEN_CAMPOS: [CampoFicha; 26] = [
    CampoFicha::Nombre,
    CampoFicha::Direccion,
    CampoFicha::Puerto,
    CampoFicha::Grupo,
    CampoFicha::Etiquetas,
    CampoFicha::Usuario,
    CampoFicha::Identidad,
    CampoFicha::Salto,
    CampoFicha::Snippet,
    CampoFicha::Multiplexar,
    CampoFicha::Mantener,
    CampoFicha::Keepalive,
    CampoFicha::Salud,
    CampoFicha::Backup,
    CampoFicha::BackupRuta,
    CampoFicha::BackupPatron,
    CampoFicha::Tests,
    CampoFicha::TestsComando,
    CampoFicha::Servicios,
    CampoFicha::Opciones,
    // Fase 18: la casilla «Nunca para agentes», que pinta el bloque AGENTES al
    // final del formulario. Va aquí y no al final del recorrido para no mover
    // el final que ya conocen las demás casillas (SESIONES y TERMINAL).
    CampoFicha::SinAgentes,
    CampoFicha::Tuneles,
    CampoFicha::Comprobaciones,
    // Fase 16: bloque SESIONES (la marca viaja) y, tras él, el bloque TERMINAL
    // de la Fase 15 (propio del equipo). Los dos, solo en hosts SSH.
    CampoFicha::SesionesPersistentes,
    CampoFicha::Reconectar,
    CampoFicha::PortapapelesRemoto,
];

pub enum AccionFicha {
    Nada,
    Guardar,
    Probar,
    Cerrar,
    DescartarConCambios,
    /// Bloque Túneles: alta, edición, borrado, automático e importación de los
    /// reenvíos que sigan en `opciones_extra`.
    TunelNuevo,
    TunelEditar,
    TunelBorrar,
    TunelAutomatico,
    TunelImportar,
    /// Ficha de un escritorio: olvidar la huella del certificado.
    OlvidarHuella,
    /// Ficha de un escritorio: olvidar la contraseña del llavero.
    OlvidarContrasena,
    /// Bloque de comprobaciones de servicio: alta, edición y borrado.
    ComprobacionNueva,
    ComprobacionEditar,
    ComprobacionBorrar,
}

/// Desplegable «Snippet al conectar» de la ficha: «ninguno» y los snippets
/// aptos (no críticos y sin variables).
///
/// `ValorOpcion` no tiene variante para un snippet, así que el id de cada
/// opción va en `ids`, en paralelo a `desplegable.opciones` (mismo índice).
pub struct SelectorSnippet {
    pub desplegable: Desplegable,
    ids: Vec<Option<i64>>,
    /// Posición de la opción «(no apto)»: el snippet que el host ya tenía y
    /// ha dejado de ser apto o ya no existe. Se ve para poder quitarlo, pero
    /// en cuanto se elige otra cosa desaparece y no se puede volver a elegir.
    no_apto: Option<usize>,
    /// Ids de los snippets aptos cuyo comando arranca tmux (Fase 16, R143).
    arrancan_tmux: Vec<i64>,
}

impl SelectorSnippet {
    /// `snippets` es la lista completa (se filtran aquí los aptos) y
    /// `actual`, el `snippet_al_conectar_id` del host.
    pub fn nuevo(snippets: &[crate::snippets::Snippet], actual: Option<i64>) -> Self {
        let mut opciones = vec![Opcion {
            etiqueta: "ninguno".to_string(),
            valor: ValorOpcion::Ninguno,
        }];
        let mut ids = vec![None];
        let mut arrancan_tmux = Vec::new();
        for snippet in snippets.iter().filter(|snippet| snippet.apto_al_conectar()) {
            opciones.push(Opcion {
                etiqueta: crate::ui::snippets::limpio(&snippet.nombre),
                valor: ValorOpcion::Ninguno,
            });
            ids.push(Some(snippet.id));
            if comando_arranca_tmux(&snippet.comando) {
                arrancan_tmux.push(snippet.id);
            }
        }
        let mut no_apto = None;
        let seleccion = match actual {
            None => 0,
            Some(id) => match ids.iter().position(|opcion| *opcion == Some(id)) {
                Some(indice) => indice,
                None => {
                    // El que tiene el host ya no vale (o ya no existe): se
                    // enseña marcado justo detrás de «ninguno».
                    let etiqueta = match snippets.iter().find(|snippet| snippet.id == id) {
                        Some(snippet) => {
                            format!("{} (no apto)", crate::ui::snippets::limpio(&snippet.nombre))
                        }
                        None => format!("snippet #{id} · ya no existe (no apto)"),
                    };
                    opciones.insert(
                        1,
                        Opcion {
                            etiqueta,
                            valor: ValorOpcion::Ninguno,
                        },
                    );
                    ids.insert(1, Some(id));
                    no_apto = Some(1);
                    1
                }
            },
        };
        let mut desplegable = Desplegable::nuevo(opciones);
        desplegable.seleccion = seleccion;
        Self {
            desplegable,
            ids,
            no_apto,
            arrancan_tmux,
        }
    }

    /// Nombre del snippet elegido si arranca tmux (R143): MAGI lo escribe en
    /// cada pestaña del host, también en las de una sesión persistente, y
    /// quedaría tmux dentro de tmux. El «(no apto)» no cuenta: no se ejecuta.
    pub fn arranca_tmux(&self) -> Option<&str> {
        let id = self.seleccionado()?;
        if self.en_no_apto() || !self.arrancan_tmux.contains(&id) {
            return None;
        }
        self.desplegable
            .opciones
            .get(self.desplegable.seleccion)
            .map(|opcion| opcion.etiqueta.as_str())
    }

    /// Id del snippet elegido; `None` es «ninguno».
    pub fn seleccionado(&self) -> Option<i64> {
        self.ids.get(self.desplegable.seleccion).copied().flatten()
    }

    /// ¿La opción elegida es la «(no apto)» que traía el host?
    pub fn en_no_apto(&self) -> bool {
        self.no_apto == Some(self.desplegable.seleccion)
    }

    /// Tras elegir en el desplegable: si ya no está en la opción «(no apto)»,
    /// esa opción se quita para que no se pueda volver a elegir.
    fn tras_elegir(&mut self) {
        let Some(indice) = self.no_apto else {
            return;
        };
        if self.desplegable.seleccion == indice {
            return;
        }
        self.desplegable.opciones.remove(indice);
        self.ids.remove(indice);
        if self.desplegable.seleccion > indice {
            self.desplegable.seleccion -= 1;
        }
        self.desplegable.resaltado = 0;
        self.no_apto = None;
    }
}

/// ¿Este comando arranca tmux? (Fase 16, R143: la ficha avisa de tmux dentro
/// de tmux cuando el snippet al conectar del host lo arranca).
///
/// Es un criterio de lectura, no un intérprete de shell: cuenta si alguna
/// orden del texto (tras `;`, `&&`, `||`, `|`, paréntesis o un salto de
/// línea, y saltándose asignaciones de entorno y envoltorios como `exec`,
/// `sudo` o `env`) es `tmux`, con o sin ruta, y abre un cliente: sin orden
/// (`tmux`), `new`/`new-session` o `attach`/`attach-session` (o sus
/// abreviaturas). Las demás órdenes de tmux (`ls`, `send-keys`, `-V`…) no
/// cuentan.
#[must_use]
pub fn comando_arranca_tmux(comando: &str) -> bool {
    const ENVOLTORIOS: [&str; 10] = [
        "exec", "sudo", "command", "env", "nohup", "time", "then", "do", "else", "!",
    ];
    // Opciones de `tmux` que llevan un valor detrás.
    const OPCIONES_CON_VALOR: [&str; 5] = ["-L", "-f", "-S", "-c", "-T"];
    fn abre_cliente(orden: &str) -> bool {
        "attach-session".starts_with(orden)
            || (orden.len() >= 3 && "new-session".starts_with(orden))
    }
    /// Las opciones de `new-session` tras su nombre: con `-d` y sin `-A`, la
    /// sesión se crea sin engancharse (con `-A`, `-d` solo suelta a los demás
    /// y sí engancha). Solo cuentan las opciones previas al comando que corre
    /// dentro: lo que va detrás (`top -d 1`) no es de tmux.
    fn crea_sin_enganchar<'a>(mut argumentos: impl Iterator<Item = &'a str>) -> bool {
        // Opciones de `new-session` que llevan un valor.
        const CON_VALOR: &str = "cefFnstxy";
        let (mut sin_enganchar, mut reutiliza) = (false, false);
        while let Some(argumento) = argumentos.next() {
            let Some(banderas) = argumento.strip_prefix('-') else {
                break;
            };
            for (indice, bandera) in banderas.char_indices() {
                if CON_VALOR.contains(bandera) {
                    // El valor es el resto del argumento o, si no queda, el
                    // siguiente.
                    if indice + bandera.len_utf8() == banderas.len() {
                        argumentos.next();
                    }
                    break;
                }
                sin_enganchar |= bandera == 'd';
                reutiliza |= bandera == 'A';
            }
        }
        sin_enganchar && !reutiliza
    }
    comando.lines().any(|linea| {
        if linea.trim_start().starts_with('#') {
            return false;
        }
        linea
            .split([';', '&', '|', '(', ')', '{', '}', '`'])
            .any(|orden| {
                let mut palabras = orden.split_whitespace();
                let mut tras_envoltorio = false;
                while let Some(palabra) = palabras.next() {
                    if ENVOLTORIOS.contains(&palabra) {
                        tras_envoltorio = true;
                        continue;
                    }
                    // `VAR=valor orden` y las opciones de `sudo` o `env`.
                    let asignacion = palabra.split_once('=').is_some_and(|(nombre, _)| {
                        !nombre.is_empty()
                            && nombre
                                .chars()
                                .all(|c| c.is_ascii_alphanumeric() || c == '_')
                    });
                    if asignacion || (tras_envoltorio && palabra.starts_with('-')) {
                        continue;
                    }
                    if palabra.rsplit('/').next() != Some("tmux") {
                        return false;
                    }
                    // La primera palabra que no es opción (ni valor de una) es
                    // la orden de tmux; sin ninguna, tmux abre una sesión nueva.
                    let mut resto = palabras.clone();
                    while let Some(siguiente) = resto.next() {
                        if siguiente == "-V" {
                            return false;
                        }
                        if OPCIONES_CON_VALOR.contains(&siguiente) {
                            resto.next();
                            continue;
                        }
                        if siguiente.starts_with('-') {
                            continue;
                        }
                        // `new -d` crea la sesión sin engancharse: no hay
                        // tmux dentro de tmux.
                        return abre_cliente(siguiente)
                            && !(siguiente.starts_with('n') && crea_sin_enganchar(resto));
                    }
                    return true;
                }
                false
            })
    })
}

pub struct Ficha {
    pub host_id: Option<i64>,
    pub original: DatosHost,
    pub titulo: String,
    pub campo: CampoFicha,
    pub nombre: CampoTexto,
    pub direccion: CampoTexto,
    pub puerto: CampoTexto,
    pub etiquetas: CampoTexto,
    pub usuario: CampoTexto,
    pub keepalive: CampoTexto,
    pub servicios: AreaTexto,
    pub opciones: AreaTexto,
    pub grupo: Desplegable,
    pub identidad: Desplegable,
    pub salto: Desplegable,
    pub multiplexar: bool,
    pub mantener: bool,
    /// «Snippet al conectar» (va aparte de `DatosHost`: la importación de
    /// `~/.ssh/config` no lo pisa).
    pub snippet: SelectorSnippet,
    /// `snippet_al_conectar_id` con el que se abrió la ficha.
    pub snippet_original: Option<i64>,
    /// Bloque «Verificaciones previas (deliberación MAGI)». Ruta, patrón y
    /// comando se editan y se conservan aunque su casilla esté desmarcada.
    pub salud: bool,
    pub backup: bool,
    pub backup_ruta: CampoTexto,
    pub backup_patron: CampoTexto,
    pub tests: bool,
    pub tests_comando: CampoTexto,
    /// Verificaciones con las que se abrió la ficha, normalizadas.
    pub verificaciones_original: crate::deliberacion::DatosVerificaciones,
    pub desplegable_abierto: Option<CampoFicha>,
    pub sugerencias: Vec<String>,
    pub indice_sugerencia: usize,
    /// Túnel seleccionado dentro del bloque «Túneles» de esta ficha.
    pub indice_tunel: usize,
    // ------------------------------------------------ escritorios (Fase 12)
    /// Tipo del formulario. Un host existente conserva el suyo.
    pub tipo: magi_nucleo::escritorio::TipoHost,
    /// Tipo con el que se creó (None si la ficha es nueva): no se cambia.
    pub tipo_guardado: Option<magi_nucleo::escritorio::TipoHost>,
    pub dominio: CampoTexto,
    /// Contraseña que se escribió en la ficha (nunca se pinta en claro).
    pub contrasena: CampoTexto,
    /// true: guardar la contraseña en el llavero; false: pedirla siempre.
    pub contrasena_modo: bool,
    /// VNC sin contraseña (no se pide ninguna).
    pub sin_contrasena: bool,
    /// Tamaño: true = fijo (lo que haya en tamano), false = a la ventana.
    pub tamano_fijo: bool,
    pub tamano: CampoTexto,
    /// Distribución de teclado que se anuncia a Windows (RDP).
    pub teclado: Desplegable,
    pub portapapeles: bool,
    /// Pantalla X11 de voxl (:N o :N.M).
    pub pantalla: CampoTexto,
    /// Programa de voxl (voxl o una ruta absoluta).
    pub programa: CampoTexto,
    /// VNC directo ya confirmado en esta edición.
    pub directo_confirmado: bool,
    /// Huella del certificado aceptada (solo lectura; se olvida con una
    /// acción aparte).
    pub huella: Option<String>,
    /// Última conexión del host (solo lectura).
    pub ultima_conexion: Option<String>,
    /// Hay una contraseña guardada en el llavero.
    pub contrasena_guardada: bool,
    // ------------------------------------------------ servicios (Fase 13)
    /// Comprobaciones de configuración propias del host.
    pub comprobaciones: Vec<magi_nucleo::modelo::ComprobacionServicio>,
    /// Comprobación seleccionada en su bloque.
    pub indice_comprobacion: usize,
    // ------------------------------------------------ sesiones (Fase 16)
    /// «Todas las sesiones persistentes»: la marca del host
    /// (`HOSTS.sesiones_persistentes`). A diferencia del bloque TERMINAL,
    /// viaja a los demás equipos y sube la versión del host.
    pub sesiones_persistentes: bool,
    /// Valor con el que se abrió la ficha, para saber si cambió.
    pub sesiones_original: bool,
    /// Etiqueta de este equipo, para enseñar cómo se llamarán las sesiones
    /// automáticas (`<etiqueta>-1`, `<etiqueta>-2`…). Vacía: «equipo».
    pub etiqueta_equipo: String,
    /// La sincronización del inventario está configurada en este equipo: solo
    /// entonces la cabecera del bloque SESIONES dice que viaja a los demás
    /// equipos (D370).
    pub sincronizacion_activa: bool,
    // ------------------------------------------------ terminal (Fase 15)
    /// Reconectar solo si se cae la red (propio del equipo).
    pub reconectar: bool,
    /// Permitir que el host copie al portapapeles con OSC 52 (propio del
    /// equipo; leerlo, nunca).
    pub portapapeles_remoto: bool,
    /// Valores con los que se abrió la ficha (reconectar y portapapeles
    /// remoto), para saber si cambiaron.
    pub terminal_original: (bool, bool),
    // ------------------------------------------- agentes (Fase 18 y 18b)
    /// Los modos para agentes sin quitar, leídos al abrir la ficha
    /// (`construir_ficha`). Alimentan el bloque AGENTES, que se evalúa contra
    /// el formulario tal como está (`vista_de_agentes`).
    pub agentes: ficha_agentes::AgentesDeFicha,
}

impl Ficha {
    /// ¿El campo con el foco es de escritura? (en la ficha, u abre Servicios
    /// solo fuera de un campo).
    pub fn campo_es_texto(&self) -> bool {
        matches!(
            self.campo,
            CampoFicha::Nombre
                | CampoFicha::Direccion
                | CampoFicha::Puerto
                | CampoFicha::Etiquetas
                | CampoFicha::Usuario
                | CampoFicha::Keepalive
                | CampoFicha::BackupRuta
                | CampoFicha::BackupPatron
                | CampoFicha::TestsComando
                | CampoFicha::Dominio
                | CampoFicha::Contrasena
                | CampoFicha::TamanoFijo
                | CampoFicha::Pantalla
                | CampoFicha::Programa
                | CampoFicha::Servicios
                | CampoFicha::Opciones
        )
    }

    pub fn datos(&self) -> DatosHost {
        let puerto = self.puerto.texto.trim().parse::<u16>().unwrap_or(0);
        let keepalive = if self.mantener {
            self.keepalive.texto.trim().parse::<u32>().ok()
        } else {
            None
        };
        let usuario = self.usuario.texto.trim();
        let grupo_id = match self.grupo.valor_seleccionado() {
            ValorOpcion::Grupo(id) => Some(id),
            _ => None,
        };
        let salto_host_id = match self.salto.valor_seleccionado() {
            ValorOpcion::Salto(id) => Some(id),
            _ => None,
        };
        let identidad_ref = match self.identidad.valor_seleccionado() {
            ValorOpcion::Identidad(identidad) => identidad,
            _ => IdentidadRef::Auto,
        };
        let etiquetas: Vec<String> = self
            .etiquetas
            .texto
            .split_whitespace()
            .map(str::to_string)
            .collect();
        if !self.tipo.es_escritorio() {
            return DatosHost {
                nombre: self.nombre.texto.trim().to_string(),
                grupo_id,
                direccion: self.direccion.texto.trim().to_string(),
                puerto,
                tipo: self.tipo,
                escritorio_dominio: None,
                escritorio_opciones: OpcionesEscritorio::default(),
                usuario: if usuario.is_empty() {
                    None
                } else {
                    Some(usuario.to_string())
                },
                identidad_ref,
                salto_host_id,
                multiplexar: self.multiplexar,
                keepalive_seg: keepalive,
                opciones_extra: self.opciones.texto(),
                servicios: self.servicios.texto(),
                etiquetas,
            };
        }
        // Escritorio: el tipo manda qué campos valen y los campos SSH se
        // quedan vacíos (se guardan sin uso, §3.1).
        let direccion = if self.tipo == TipoHost::Voxl {
            "127.0.0.1".to_string()
        } else {
            self.direccion.texto.trim().to_string()
        };
        // Llavero solo si de verdad hay (o habrá) contraseña guardada: se
        // escribe ahora, ya estaba, o el host venía así.
        let guarda_llavero = self.contrasena_modo
            && (!self.contrasena.texto.is_empty()
                || self.contrasena_guardada
                || self.original.identidad_ref.usa_llavero());
        let estado_contrasena = if self.sin_contrasena {
            IdentidadRef::Auto
        } else if guarda_llavero {
            IdentidadRef::ContrasenaLlavero
        } else {
            IdentidadRef::Contrasena
        };
        let (usuario, escritorio_dominio, identidad_ref) = match self.tipo {
            TipoHost::Voxl => (None, None, IdentidadRef::Auto),
            TipoHost::Vnc => (None, None, estado_contrasena),
            _ => {
                let dominio = self.dominio.texto.trim();
                (
                    if usuario.is_empty() {
                        None
                    } else {
                        Some(usuario.to_string())
                    },
                    if dominio.is_empty() {
                        None
                    } else {
                        Some(dominio.to_string())
                    },
                    estado_contrasena,
                )
            }
        };
        DatosHost {
            nombre: self.nombre.texto.trim().to_string(),
            grupo_id,
            direccion,
            puerto,
            tipo: self.tipo,
            escritorio_dominio,
            escritorio_opciones: self.opciones_de_escritorio(),
            usuario,
            identidad_ref,
            salto_host_id,
            multiplexar: false,
            keepalive_seg: None,
            opciones_extra: String::new(),
            servicios: String::new(),
            etiquetas,
        }
    }

    /// Opciones del escritorio tal como están en la ficha (se validan al
    /// guardar; las claves desconocidas del host se conservan).
    pub fn opciones_de_escritorio(&self) -> OpcionesEscritorio {
        let tamano = if self.tamano_fijo {
            // Guardar falla antes si el texto no es válido; aquí se usa lo que
            // se pueda leer para que la ficha siga siendo comparable.
            TamanoEscritorio::desde_texto(&self.tamano.texto).unwrap_or(TamanoEscritorio::Ventana)
        } else {
            TamanoEscritorio::Ventana
        };
        let mut opciones = OpcionesEscritorio {
            tamano,
            portapapeles: self.portapapeles,
            teclado: None,
            pantalla: None,
            programa: None,
            directo: self.directo_confirmado || self.original.escritorio_opciones.directo,
            extra: self.original.escritorio_opciones.extra.clone(),
        };
        if self.tipo == TipoHost::Rdp {
            // «auto» se guarda como ausencia de clave (el servidor resuelve la
            // distribución de [escritorio] distribucion_teclado).
            let teclado = self.teclado.etiqueta_seleccionada();
            opciones.teclado = (teclado != "auto").then(|| teclado.to_string());
        }
        if self.tipo == TipoHost::Voxl {
            let pantalla = self.pantalla.texto.trim();
            let programa = self.programa.texto.trim();
            opciones.pantalla = Some(if pantalla.is_empty() {
                ":0".to_string()
            } else {
                pantalla.to_string()
            });
            opciones.programa = Some(if programa.is_empty() {
                "voxl".to_string()
            } else {
                programa.to_string()
            });
        }
        opciones
    }

    /// Snippet al conectar elegido en la ficha.
    pub fn snippet_al_conectar(&self) -> Option<i64> {
        self.snippet.seleccionado()
    }

    /// Bloque «Verificaciones previas» tal como está en el formulario,
    /// normalizado (textos recortados, vacíos en `None`).
    pub fn datos_verificaciones(&self) -> crate::deliberacion::DatosVerificaciones {
        let texto = |campo: &CampoTexto| Some(campo.texto.clone());
        crate::deliberacion::DatosVerificaciones {
            salud: self.salud,
            backup: self.backup,
            backup_ruta: texto(&self.backup_ruta),
            backup_patron: texto(&self.backup_patron),
            tests: self.tests,
            tests_comando: texto(&self.tests_comando),
        }
        .normalizada()
    }

    pub fn sucio(&self) -> bool {
        self.datos() != self.original
            || self.snippet_al_conectar() != self.snippet_original
            || self.datos_verificaciones() != self.verificaciones_original
            || self.terminal_actual() != self.terminal_original
            // La marca solo se ve (y solo se guarda) en un host SSH.
            || (self.tipo.es_ssh() && self.sesiones_persistentes != self.sesiones_original)
    }

    /// Los dos ajustes del bloque TERMINAL (propios del equipo), en el orden
    /// del formulario. La marca de sesiones persistentes ya no va aquí: viaja
    /// y se guarda por otro camino.
    #[must_use]
    pub fn terminal_actual(&self) -> (bool, bool) {
        (self.reconectar, self.portapapeles_remoto)
    }

    fn campo_texto_mut(&mut self, campo: CampoFicha) -> Option<&mut CampoTexto> {
        match campo {
            CampoFicha::Nombre => Some(&mut self.nombre),
            CampoFicha::Direccion => Some(&mut self.direccion),
            CampoFicha::Puerto => Some(&mut self.puerto),
            CampoFicha::Etiquetas => Some(&mut self.etiquetas),
            CampoFicha::Usuario => Some(&mut self.usuario),
            CampoFicha::Keepalive => Some(&mut self.keepalive),
            CampoFicha::BackupRuta => Some(&mut self.backup_ruta),
            CampoFicha::BackupPatron => Some(&mut self.backup_patron),
            CampoFicha::TestsComando => Some(&mut self.tests_comando),
            // Escritorios (Fase 12).
            CampoFicha::Dominio => Some(&mut self.dominio),
            CampoFicha::Contrasena => Some(&mut self.contrasena),
            CampoFicha::TamanoFijo => Some(&mut self.tamano),
            CampoFicha::Pantalla => Some(&mut self.pantalla),
            CampoFicha::Programa => Some(&mut self.programa),
            _ => None,
        }
    }

    fn desplegable_mut(&mut self, campo: CampoFicha) -> Option<&mut Desplegable> {
        match campo {
            CampoFicha::Grupo => Some(&mut self.grupo),
            CampoFicha::Identidad => Some(&mut self.identidad),
            CampoFicha::Salto => Some(&mut self.salto),
            CampoFicha::Snippet => Some(&mut self.snippet.desplegable),
            CampoFicha::Teclado => Some(&mut self.teclado),
            _ => None,
        }
    }

    fn es_casilla(campo: CampoFicha) -> bool {
        matches!(
            campo,
            CampoFicha::Multiplexar
                | CampoFicha::Mantener
                | CampoFicha::Salud
                | CampoFicha::Backup
                | CampoFicha::Tests
                | CampoFicha::Portapapeles
                | CampoFicha::SesionesPersistentes
                | CampoFicha::Reconectar
                | CampoFicha::PortapapelesRemoto
                | CampoFicha::SinAgentes
        )
    }

    fn es_desplegable(campo: CampoFicha) -> bool {
        matches!(
            campo,
            CampoFicha::Grupo
                | CampoFicha::Identidad
                | CampoFicha::Salto
                | CampoFicha::Snippet
                | CampoFicha::Teclado
        )
    }

    /// Campos que recorre el tabulador según el tipo de host y lo que
    /// aplique (un escritorio no tiene campos SSH y al revés).
    pub fn orden_campos(&self) -> Vec<CampoFicha> {
        use CampoFicha::*;
        if !self.tipo.es_escritorio() {
            let mut campos = ORDEN_CAMPOS.to_vec();
            // En un host nuevo el tipo se elige antes que nada y solo entonces
            // aparece el formulario de su tipo (Fase 12).
            if self.tipo_guardado.is_none() {
                campos.insert(0, Tipo);
            }
            return campos;
        }
        let mut campos: Vec<CampoFicha> = Vec::new();
        if self.tipo_guardado.is_none() {
            campos.push(Tipo);
        }
        campos.push(Nombre);
        if self.tipo != TipoHost::Voxl {
            campos.push(Direccion);
        }
        campos.extend([Puerto, Grupo, Etiquetas, Salto]);
        match self.tipo {
            TipoHost::Rdp => {
                campos.extend([Usuario, Dominio, ContrasenaModo]);
                if self.contrasena_modo {
                    campos.push(Contrasena);
                }
            }
            TipoHost::Vnc => {
                campos.push(ContrasenaModo);
                if !self.sin_contrasena && self.contrasena_modo {
                    campos.push(Contrasena);
                }
            }
            TipoHost::Voxl => {}
            TipoHost::Ssh => {}
        }
        campos.extend([Tamano]);
        if self.tamano_fijo {
            campos.push(TamanoFijo);
        }
        if self.tipo == TipoHost::Rdp {
            campos.push(Teclado);
        }
        campos.push(Portapapeles);
        if self.tipo == TipoHost::Voxl {
            campos.extend([Pantalla, Programa]);
        }
        if self.contrasena_guardada {
            campos.push(OlvidarContrasena);
        }
        if self.huella.is_some() {
            campos.push(OlvidarHuella);
        }
        campos
    }

    fn avanzar(&mut self, paso: i32) {
        let campos = self.orden_campos();
        let posicion = campos
            .iter()
            .position(|campo| *campo == self.campo)
            .unwrap_or(0) as i32;
        let total = campos.len() as i32;
        let nueva = (posicion + paso).rem_euclid(total.max(1)) as usize;
        self.campo = campos[nueva];
        self.sugerencias.clear();
        self.indice_sugerencia = 0;
    }

    /// Índice del túnel seleccionado acotado a la lista actual del host: la
    /// lista puede haber menguado (un borrado) con la ficha abierta.
    pub fn indice_tunel_visible(&self, total: usize) -> usize {
        self.indice_tunel.min(total.saturating_sub(1))
    }

    /// Mueve la selección del bloque de túneles. El total lo conoce `App`.
    fn mover_tunel(&mut self, paso: i32, total: usize) {
        if total == 0 {
            self.indice_tunel = 0;
            return;
        }
        self.indice_tunel = (self.indice_tunel as i32 + paso).clamp(0, total as i32 - 1) as usize;
    }

    /// Índice de la comprobación seleccionada, dentro de lo que hay.
    pub fn indice_comprobacion_visible(&self, total: usize) -> usize {
        self.indice_comprobacion.min(total.saturating_sub(1))
    }

    /// Mueve la selección del bloque de comprobaciones propias.
    fn mover_comprobacion(&mut self, paso: i32) {
        let total = self.comprobaciones.len();
        if total == 0 {
            self.indice_comprobacion = 0;
            return;
        }
        self.indice_comprobacion =
            (self.indice_comprobacion as i32 + paso).clamp(0, total as i32 - 1) as usize;
    }

    /// Comprobación seleccionada en el bloque, si la hay.
    pub fn comprobacion_seleccionada(&self) -> Option<&magi_nucleo::modelo::ComprobacionServicio> {
        self.comprobaciones
            .get(self.indice_comprobacion_visible(self.comprobaciones.len()))
    }

    fn actualizar_sugerencias(&mut self, disponibles: &[String]) {
        let token = self
            .etiquetas
            .texto
            .split_whitespace()
            .last()
            .unwrap_or("")
            .to_lowercase();
        let ya_puestas: Vec<String> = self
            .etiquetas
            .texto
            .split_whitespace()
            .map(str::to_lowercase)
            .collect();
        self.sugerencias = disponibles
            .iter()
            .filter(|etiqueta| {
                etiqueta.starts_with(&token) && !ya_puestas.iter().any(|p| p == *etiqueta)
            })
            .take(6)
            .cloned()
            .collect();
        self.indice_sugerencia = 0;
    }

    fn aceptar_sugerencia(&mut self) -> bool {
        if self.sugerencias.is_empty() {
            return false;
        }
        let sugerencia = self.sugerencias[self.indice_sugerencia].clone();
        let texto = self.etiquetas.texto.clone();
        let mut tokens: Vec<String> = texto.split_whitespace().map(str::to_string).collect();
        if let Some(ultimo) = tokens.last_mut() {
            *ultimo = sugerencia;
        } else {
            tokens.push(sugerencia);
        }
        self.etiquetas = CampoTexto::nuevo(format!("{} ", tokens.join(" ")));
        self.sugerencias.clear();
        true
    }

    /// Procesa una tecla del formulario. `total_tuneles` es el número de
    /// túneles definidos del host, que vive en `App`.
    pub fn manejar_tecla(
        &mut self,
        tecla: KeyEvent,
        disponibles: &[String],
        total_tuneles: usize,
    ) -> AccionFicha {
        if let Some(campo) = self.desplegable_abierto {
            if let Some(desplegable) = self.desplegable_mut(campo) {
                match desplegable.manejar_tecla(&tecla) {
                    crate::ui::componentes::ResultadoDesplegable::Seleccionado(_) => {
                        self.desplegable_abierto = None;
                        if campo == CampoFicha::Snippet {
                            self.snippet.tras_elegir();
                        }
                    }
                    crate::ui::componentes::ResultadoDesplegable::Cerrado => {
                        self.desplegable_abierto = None;
                    }
                    crate::ui::componentes::ResultadoDesplegable::SinCambio => {}
                }
            }
            return AccionFicha::Nada;
        }
        if tecla.modifiers.contains(KeyModifiers::CONTROL) {
            return match tecla.code {
                KeyCode::Char('s') => AccionFicha::Guardar,
                KeyCode::Char('t') => AccionFicha::Probar,
                _ => AccionFicha::Nada,
            };
        }
        match tecla.code {
            KeyCode::Esc => {
                if self.sucio() {
                    AccionFicha::DescartarConCambios
                } else {
                    AccionFicha::Cerrar
                }
            }
            KeyCode::Tab => {
                self.avanzar(1);
                AccionFicha::Nada
            }
            KeyCode::BackTab => {
                self.avanzar(-1);
                AccionFicha::Nada
            }
            KeyCode::Enter => {
                if self.campo == CampoFicha::Etiquetas && self.aceptar_sugerencia() {
                    return AccionFicha::Nada;
                }
                if let Some(accion) = self.enter_de_escritorio() {
                    return accion;
                }
                if Self::es_desplegable(self.campo) {
                    if let Some(desplegable) = self.desplegable_mut(self.campo) {
                        desplegable.abrir();
                        self.desplegable_abierto = Some(self.campo);
                    }
                    return AccionFicha::Nada;
                }
                self.editar(tecla, disponibles)
            }
            KeyCode::Up if self.campo == CampoFicha::Etiquetas && !self.sugerencias.is_empty() => {
                self.indice_sugerencia = self.indice_sugerencia.saturating_sub(1);
                AccionFicha::Nada
            }
            KeyCode::Down
                if self.campo == CampoFicha::Etiquetas && !self.sugerencias.is_empty() =>
            {
                if self.indice_sugerencia + 1 < self.sugerencias.len() {
                    self.indice_sugerencia += 1;
                }
                AccionFicha::Nada
            }
            KeyCode::Up if self.campo == CampoFicha::Tuneles => {
                self.mover_tunel(-1, total_tuneles);
                AccionFicha::Nada
            }
            KeyCode::Down if self.campo == CampoFicha::Tuneles => {
                self.mover_tunel(1, total_tuneles);
                AccionFicha::Nada
            }
            KeyCode::Up if self.campo == CampoFicha::Comprobaciones => {
                self.mover_comprobacion(-1);
                AccionFicha::Nada
            }
            KeyCode::Down if self.campo == CampoFicha::Comprobaciones => {
                self.mover_comprobacion(1);
                AccionFicha::Nada
            }
            // En el bloque de comprobaciones las letras son órdenes.
            KeyCode::Char(caracter) if self.campo == CampoFicha::Comprobaciones => match caracter {
                'j' => {
                    self.mover_comprobacion(1);
                    AccionFicha::Nada
                }
                'k' => {
                    self.mover_comprobacion(-1);
                    AccionFicha::Nada
                }
                'n' => AccionFicha::ComprobacionNueva,
                'e' => AccionFicha::ComprobacionEditar,
                'x' => AccionFicha::ComprobacionBorrar,
                _ => AccionFicha::Nada,
            },
            // En el bloque de túneles las letras son órdenes, no texto.
            KeyCode::Char(caracter) if self.campo == CampoFicha::Tuneles => match caracter {
                'j' => {
                    self.mover_tunel(1, total_tuneles);
                    AccionFicha::Nada
                }
                'k' => {
                    self.mover_tunel(-1, total_tuneles);
                    AccionFicha::Nada
                }
                'n' => AccionFicha::TunelNuevo,
                'e' => AccionFicha::TunelEditar,
                'x' => AccionFicha::TunelBorrar,
                'a' => AccionFicha::TunelAutomatico,
                // Solo con el foco aquí: en `Opciones` la `i` es una letra más.
                'i' => AccionFicha::TunelImportar,
                _ => AccionFicha::Nada,
            },
            KeyCode::Char(' ') if Self::es_casilla(self.campo) => {
                match self.campo {
                    CampoFicha::Multiplexar => self.multiplexar = !self.multiplexar,
                    CampoFicha::Mantener => {
                        self.mantener = !self.mantener;
                        if self.mantener && self.keepalive.texto.trim().is_empty() {
                            self.keepalive = CampoTexto::nuevo("30");
                        }
                    }
                    CampoFicha::Salud => self.salud = !self.salud,
                    CampoFicha::Backup => self.backup = !self.backup,
                    CampoFicha::Tests => self.tests = !self.tests,
                    CampoFicha::Portapapeles => self.portapapeles = !self.portapapeles,
                    CampoFicha::Reconectar => self.reconectar = !self.reconectar,
                    CampoFicha::SesionesPersistentes => {
                        self.sesiones_persistentes = !self.sesiones_persistentes
                    }
                    CampoFicha::PortapapelesRemoto => {
                        self.portapapeles_remoto = !self.portapapeles_remoto
                    }
                    // No tiene estado propio: toca `sin-agentes` en las etiquetas.
                    CampoFicha::SinAgentes => self.alternar_sin_agentes(),
                    _ => {}
                }
                AccionFicha::Nada
            }
            // Escritorios (Fase 12): el tipo se elige al crear y después es
            // fijo; los demás van en ciclo con espacio, ← y →.
            KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right
                if self.campo == CampoFicha::Tipo =>
            {
                self.cambiar_tipo(tecla.code);
                AccionFicha::Nada
            }
            KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right
                if self.campo == CampoFicha::ContrasenaModo =>
            {
                self.cambiar_modo_contrasena(tecla.code);
                AccionFicha::Nada
            }
            KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right
                if self.campo == CampoFicha::Tamano =>
            {
                self.tamano_fijo = !self.tamano_fijo;
                if self.tamano_fijo && self.tamano.texto.trim().is_empty() {
                    self.tamano = CampoTexto::nuevo("1920x1080");
                }
                AccionFicha::Nada
            }
            KeyCode::Char('x') if self.campo == CampoFicha::OlvidarHuella => {
                AccionFicha::OlvidarHuella
            }
            KeyCode::Char('x') if self.campo == CampoFicha::OlvidarContrasena => {
                AccionFicha::OlvidarContrasena
            }
            _ => self.editar(tecla, disponibles),
        }
    }

    /// Enter en los campos de escritorio que no son de texto: selector de
    /// tipo, modo de contraseña, tamaño y las dos acciones de olvidar.
    fn enter_de_escritorio(&mut self) -> Option<AccionFicha> {
        match self.campo {
            CampoFicha::Tipo => {
                self.cambiar_tipo(KeyCode::Right);
                Some(AccionFicha::Nada)
            }
            CampoFicha::ContrasenaModo => {
                self.cambiar_modo_contrasena(KeyCode::Right);
                Some(AccionFicha::Nada)
            }
            CampoFicha::Tamano => {
                self.tamano_fijo = !self.tamano_fijo;
                if self.tamano_fijo && self.tamano.texto.trim().is_empty() {
                    self.tamano = CampoTexto::nuevo("1920x1080");
                }
                Some(AccionFicha::Nada)
            }
            CampoFicha::OlvidarHuella => Some(AccionFicha::OlvidarHuella),
            CampoFicha::OlvidarContrasena => Some(AccionFicha::OlvidarContrasena),
            _ => None,
        }
    }

    /// Tipo del host nuevo: cicla por los cuatro (después de crear es fijo).
    fn cambiar_tipo(&mut self, code: KeyCode) {
        if self.tipo_guardado.is_some() {
            return;
        }
        let total = TipoHost::TODOS.len();
        let actual = TipoHost::TODOS
            .iter()
            .position(|tipo| *tipo == self.tipo)
            .unwrap_or(0);
        let nuevo = if code == KeyCode::Left {
            (actual + total - 1) % total
        } else {
            (actual + 1) % total
        };
        self.tipo = TipoHost::TODOS[nuevo];
        // Puerto y opciones por defecto del tipo nuevo, sin pisar lo que el
        // usuario ya haya escrito en los campos comunes.
        let defectos: Vec<String> = TipoHost::TODOS
            .iter()
            .map(|tipo| tipo.puerto_por_defecto().to_string())
            .collect();
        let puerto = self.puerto.texto.trim();
        if puerto.is_empty() || defectos.iter().any(|defecto| defecto == puerto) {
            self.puerto = CampoTexto::nuevo(self.tipo.puerto_por_defecto().to_string());
        }
        let opciones = OpcionesEscritorio::por_defecto(self.tipo);
        self.tamano_fijo = false;
        self.portapapeles = opciones.portapapeles;
        self.sin_contrasena = false;
        self.contrasena_modo = true;
        self.teclado.seleccionar_etiqueta("auto");
        self.pantalla = CampoTexto::nuevo(
            opciones
                .pantalla
                .clone()
                .unwrap_or_else(|| ":0".to_string()),
        );
        self.programa = CampoTexto::nuevo(
            opciones
                .programa
                .clone()
                .unwrap_or_else(|| "voxl".to_string()),
        );
    }

    /// Contraseña del escritorio: guardar en el llavero, pedir siempre o, en
    /// VNC, sin contraseña.
    fn cambiar_modo_contrasena(&mut self, code: KeyCode) {
        if self.tipo == TipoHost::Vnc {
            let actual = match (self.contrasena_modo, self.sin_contrasena) {
                (true, _) => 0,
                (false, false) => 1,
                (false, true) => 2,
            };
            let nuevo = if code == KeyCode::Left {
                (actual + 2) % 3
            } else {
                (actual + 1) % 3
            };
            self.contrasena_modo = nuevo == 0;
            self.sin_contrasena = nuevo == 2;
        } else {
            self.contrasena_modo = !self.contrasena_modo;
            self.sin_contrasena = false;
        }
    }

    fn editar(&mut self, tecla: KeyEvent, disponibles: &[String]) -> AccionFicha {
        match self.campo {
            CampoFicha::Opciones => {
                self.opciones.manejar_tecla(&tecla);
                return AccionFicha::Nada;
            }
            CampoFicha::Servicios => {
                self.servicios.manejar_tecla(&tecla);
                return AccionFicha::Nada;
            }
            _ => {}
        }
        if let Some(campo) = self.campo_texto_mut(self.campo) {
            campo.manejar_tecla(&tecla);
            if self.campo == CampoFicha::Etiquetas {
                self.actualizar_sugerencias(disponibles);
            }
        }
        AccionFicha::Nada
    }
}

/// Qué ha pasado con las escrituras de la ficha que van aparte de
/// `DatosHost` (snippet al conectar y verificaciones previas).
struct EscriturasAparte {
    /// Un texto por escritura fallida, listo para el mensaje.
    fallos: Vec<String>,
    /// Se ha escrito el snippet al conectar.
    snippet: bool,
    /// Se han escrito las verificaciones previas.
    verificaciones: bool,
}

/// Escribe lo que la ficha guarda aparte de `DatosHost`, cada cosa por su
/// lado para que el fallo de una no se lleve la otra. `None` es «sin
/// cambios»: no se toca.
fn guardar_aparte_de_host(
    almacen: &Almacen,
    host_id: i64,
    snippet: Option<Option<i64>>,
    verificaciones: Option<&crate::deliberacion::DatosVerificaciones>,
) -> EscriturasAparte {
    let mut escrito = EscriturasAparte {
        fallos: Vec::new(),
        snippet: false,
        verificaciones: false,
    };
    if let Some(snippet) = snippet {
        match almacen.fijar_snippet_al_conectar(host_id, snippet) {
            Ok(()) => escrito.snippet = true,
            Err(error) => escrito.fallos.push(format!(
                "no se pudo guardar el snippet al conectar: {error}"
            )),
        }
    }
    if let Some(verificaciones) = verificaciones {
        match almacen.guardar_verificaciones(host_id, verificaciones) {
            Ok(()) => escrito.verificaciones = true,
            Err(error) => escrito.fallos.push(format!(
                "no se pudieron guardar las verificaciones previas: {error}"
            )),
        }
    }
    escrito
}

#[cfg(test)]
pub(crate) mod pruebas_ficha {
    use super::*;
    use crate::deliberacion::{validar_verificaciones, DatosVerificaciones};
    use crate::snippets::Snippet;

    pub(crate) fn snippet(id: i64, nombre: &str, comando: &str, critico: bool) -> Snippet {
        Snippet {
            id,
            nombre: nombre.to_string(),
            comando: comando.to_string(),
            descripcion: String::new(),
            etiquetas: Vec::new(),
            critico,
            timeout_seg: 60,
            parar_al_fallo: false,
            usado_veces: 0,
            ultimo_uso_en: None,
            creado_en: String::new(),
            actualizado_en: String::new(),
            destinos: Vec::new(),
        }
    }

    /// Aptos: 1 y 4. No aptos: 2 (crítico) y 3 (con variables).
    pub(crate) fn snippets() -> Vec<Snippet> {
        vec![
            snippet(1, "limpiar tmp", "rm -rf /tmp/cache", false),
            snippet(2, "reiniciar", "systemctl restart nginx", true),
            snippet(3, "ver servicio", "systemctl status {{servicio}}", false),
            snippet(4, "tail log", "tail -f /var/log/syslog", false),
        ]
    }

    pub(crate) fn verificaciones() -> DatosVerificaciones {
        DatosVerificaciones {
            salud: true,
            backup: true,
            backup_ruta: Some("/var/backups/pg".to_string()),
            backup_patron: Some("*.sql.gz".to_string()),
            tests: true,
            tests_comando: Some("true".to_string()),
        }
    }

    /// Ficha de `host` con los snippets y verificaciones dados; sin grupos
    /// ni más hosts, y con solo «auto» en Identidad.
    pub(crate) fn ficha_con(
        host: Option<&Host>,
        snippets: &[Snippet],
        verificaciones: Option<DatosVerificaciones>,
    ) -> Ficha {
        let identidad = vec![Opcion {
            etiqueta: "auto".to_string(),
            valor: ValorOpcion::Identidad(IdentidadRef::Auto),
        }];
        App::ficha_de(host, None, &[], &[], identidad, snippets, verificaciones)
    }

    fn pulsar(ficha: &mut Ficha, codigo: KeyCode) -> AccionFicha {
        ficha.manejar_tecla(KeyEvent::new(codigo, KeyModifiers::NONE), &[], 0)
    }

    fn escribir(ficha: &mut Ficha, texto: &str) {
        for caracter in texto.chars() {
            pulsar(ficha, KeyCode::Char(caracter));
        }
    }

    fn ir_a(ficha: &mut Ficha, campo: CampoFicha) {
        for _ in 0..ORDEN_CAMPOS.len() {
            if ficha.campo == campo {
                return;
            }
            pulsar(ficha, KeyCode::Tab);
        }
        panic!("{campo:?} no está en el orden de la ficha");
    }

    fn etiquetas(ficha: &Ficha) -> Vec<String> {
        ficha
            .snippet
            .desplegable
            .opciones
            .iter()
            .map(|opcion| opcion.etiqueta.clone())
            .collect()
    }

    #[test]
    fn la_ficha_trae_el_snippet_al_conectar_y_las_verificaciones_del_host() {
        let mut host = crate::modelo::host_de_prueba();
        host.snippet_al_conectar_id = Some(4);
        let ficha = ficha_con(Some(&host), &snippets(), Some(verificaciones()));
        assert_eq!(ficha.snippet_al_conectar(), Some(4));
        assert_eq!(
            ficha.snippet.desplegable.etiqueta_seleccionada(),
            "tail log"
        );
        assert!(!ficha.snippet.en_no_apto());
        assert!(ficha.salud && ficha.backup && ficha.tests);
        assert_eq!(ficha.backup_ruta.texto, "/var/backups/pg");
        assert_eq!(ficha.backup_patron.texto, "*.sql.gz");
        assert_eq!(ficha.tests_comando.texto, "true");
        assert_eq!(ficha.datos_verificaciones(), verificaciones());
        assert!(!ficha.sucio(), "recién abierta no hay nada que descartar");
    }

    #[test]
    fn una_identidad_que_no_esta_en_la_lista_se_conserva_seleccionada() {
        let mut host = crate::modelo::host_de_prueba();
        host.identidad_ref = IdentidadRef::Fichero("/ya/no/existe".to_string());
        let ficha = ficha_con(Some(&host), &snippets(), None);
        assert_eq!(
            ficha.identidad.valor_seleccionado(),
            ValorOpcion::Identidad(IdentidadRef::Fichero("/ya/no/existe".to_string()))
        );
        assert!(!ficha.sucio(), "abrirla no puede cambiar la identidad");
    }

    #[test]
    fn una_ficha_nueva_no_tiene_snippet_ni_verificaciones() {
        let ficha = ficha_con(None, &snippets(), None);
        assert_eq!(ficha.snippet_al_conectar(), None);
        assert_eq!(ficha.snippet.desplegable.etiqueta_seleccionada(), "ninguno");
        assert_eq!(ficha.datos_verificaciones(), DatosVerificaciones::default());
        assert!(!ficha.sucio());
    }

    #[test]
    fn el_desplegable_solo_ofrece_snippets_no_criticos_y_sin_variables() {
        let ficha = ficha_con(None, &snippets(), None);
        assert_eq!(etiquetas(&ficha), ["ninguno", "limpiar tmp", "tail log"]);
        assert_eq!(ficha.snippet.ids, [None, Some(1), Some(4)]);
    }

    /// El que ya tenía el host y ha dejado de ser apto se ve (para quitarlo),
    /// pero al elegir otro desaparece y no se puede volver a él.
    #[test]
    fn un_snippet_que_dejo_de_ser_apto_se_ve_y_no_se_puede_volver_a_elegir() {
        let mut host = crate::modelo::host_de_prueba();
        host.snippet_al_conectar_id = Some(2);
        let mut ficha = ficha_con(Some(&host), &snippets(), None);
        assert_eq!(
            etiquetas(&ficha),
            ["ninguno", "reiniciar (no apto)", "limpiar tmp", "tail log"]
        );
        assert_eq!(ficha.snippet_al_conectar(), Some(2));
        assert!(ficha.snippet.en_no_apto());
        assert!(!ficha.sucio(), "enseñarlo no es cambiarlo");

        ir_a(&mut ficha, CampoFicha::Snippet);
        pulsar(&mut ficha, KeyCode::Enter);
        assert_eq!(ficha.desplegable_abierto, Some(CampoFicha::Snippet));
        pulsar(&mut ficha, KeyCode::Down);
        pulsar(&mut ficha, KeyCode::Down);
        pulsar(&mut ficha, KeyCode::Enter);
        assert_eq!(ficha.desplegable_abierto, None);
        assert_eq!(ficha.snippet_al_conectar(), Some(1));
        assert_eq!(etiquetas(&ficha), ["ninguno", "limpiar tmp", "tail log"]);
        assert!(!ficha.snippet.en_no_apto());
        assert!(ficha.sucio());

        // Quitarlo del todo: «ninguno».
        pulsar(&mut ficha, KeyCode::Enter);
        pulsar(&mut ficha, KeyCode::Enter);
        assert_eq!(ficha.snippet_al_conectar(), None);
    }

    #[test]
    fn un_snippet_que_ya_no_existe_se_marca_no_apto() {
        let mut host = crate::modelo::host_de_prueba();
        host.snippet_al_conectar_id = Some(99);
        let ficha = ficha_con(Some(&host), &snippets(), None);
        assert_eq!(
            ficha.snippet.desplegable.etiqueta_seleccionada(),
            "snippet #99 · ya no existe (no apto)"
        );
        assert_eq!(ficha.snippet_al_conectar(), Some(99));
        assert!(!ficha.sucio());
    }

    #[test]
    fn el_tabulador_recorre_los_campos_nuevos_en_orden() {
        let mut ficha = ficha_con(None, &snippets(), None);
        ir_a(&mut ficha, CampoFicha::Salto);
        let esperados = [
            CampoFicha::Snippet,
            CampoFicha::Multiplexar,
            CampoFicha::Mantener,
            CampoFicha::Keepalive,
            CampoFicha::Salud,
            CampoFicha::Backup,
            CampoFicha::BackupRuta,
            CampoFicha::BackupPatron,
            CampoFicha::Tests,
            CampoFicha::TestsComando,
            CampoFicha::Servicios,
        ];
        for esperado in esperados {
            pulsar(&mut ficha, KeyCode::Tab);
            assert_eq!(ficha.campo, esperado);
        }
        pulsar(&mut ficha, KeyCode::BackTab);
        assert_eq!(ficha.campo, CampoFicha::TestsComando);
    }

    #[test]
    fn marcar_una_casilla_de_verificacion_ensucia_la_ficha() {
        let mut host = crate::modelo::host_de_prueba();
        host.snippet_al_conectar_id = None;
        let mut ficha = ficha_con(Some(&host), &snippets(), None);
        for campo in [CampoFicha::Salud, CampoFicha::Backup, CampoFicha::Tests] {
            ir_a(&mut ficha, campo);
            pulsar(&mut ficha, KeyCode::Char(' '));
            assert!(ficha.sucio(), "{campo:?} marcada");
            pulsar(&mut ficha, KeyCode::Char(' '));
            assert!(!ficha.sucio(), "{campo:?} desmarcada otra vez");
        }
        // El texto de una verificación desmarcada también es un cambio: se
        // conserva aunque no se exija.
        ir_a(&mut ficha, CampoFicha::BackupRuta);
        escribir(&mut ficha, "/srv/copias");
        assert!(!ficha.backup);
        assert_eq!(
            ficha.datos_verificaciones().backup_ruta.as_deref(),
            Some("/srv/copias")
        );
        assert!(ficha.sucio());
        // Esc con cambios pregunta antes de descartar.
        assert!(matches!(
            pulsar(&mut ficha, KeyCode::Esc),
            AccionFicha::DescartarConCambios
        ));
    }

    #[test]
    fn en_los_campos_de_verificacion_el_espacio_es_texto() {
        let mut ficha = ficha_con(None, &snippets(), None);
        ir_a(&mut ficha, CampoFicha::TestsComando);
        escribir(&mut ficha, "make test");
        assert!(!ficha.tests);
        assert_eq!(ficha.tests_comando.texto, "make test");
    }

    #[test]
    fn backup_sin_ruta_y_tests_sin_comando_no_validan() {
        let mut ficha = ficha_con(None, &snippets(), None);
        // Desmarcadas no se exige nada.
        assert!(validar_verificaciones(&ficha.datos_verificaciones()).is_ok());

        ir_a(&mut ficha, CampoFicha::Backup);
        pulsar(&mut ficha, KeyCode::Char(' '));
        let error = validar_verificaciones(&ficha.datos_verificaciones()).unwrap_err();
        assert!(error.contains("backup"), "{error}");
        // Solo espacios es lo mismo que nada.
        ir_a(&mut ficha, CampoFicha::BackupRuta);
        escribir(&mut ficha, "   ");
        assert!(validar_verificaciones(&ficha.datos_verificaciones()).is_err());
        escribir(&mut ficha, "/var/backups/pg");
        assert!(validar_verificaciones(&ficha.datos_verificaciones()).is_ok());

        ir_a(&mut ficha, CampoFicha::Tests);
        pulsar(&mut ficha, KeyCode::Char(' '));
        let error = validar_verificaciones(&ficha.datos_verificaciones()).unwrap_err();
        assert!(error.contains("comando"), "{error}");
        ir_a(&mut ficha, CampoFicha::TestsComando);
        escribir(&mut ficha, "true");
        assert!(validar_verificaciones(&ficha.datos_verificaciones()).is_ok());
    }

    fn almacen_con_host() -> (Almacen, i64) {
        let almacen = crate::almacen::abrir_en_memoria().unwrap();
        let datos = DatosHost {
            nombre: "db1".to_string(),
            direccion: "192.0.2.5".to_string(),
            ..DatosHost::default()
        };
        let id = almacen.crear_host(&datos, Origen::Manual).unwrap();
        (almacen, id)
    }

    #[test]
    fn lo_que_va_aparte_del_host_se_guarda_y_sin_cambios_no_se_toca() {
        let (almacen, host_id) = almacen_con_host();
        let snippet_id = almacen
            .crear_snippet(&crate::snippets::DatosSnippet {
                nombre: "tail log".to_string(),
                comando: "tail -f /var/log/syslog".to_string(),
                destinos: vec![crate::snippets::Destino::Etiqueta("web".to_string())],
                ..crate::snippets::DatosSnippet::default()
            })
            .unwrap();
        let escrito = guardar_aparte_de_host(
            &almacen,
            host_id,
            Some(Some(snippet_id)),
            Some(&verificaciones()),
        );
        assert!(escrito.fallos.is_empty(), "{:?}", escrito.fallos);
        assert!(escrito.snippet && escrito.verificaciones);
        let host = almacen.obtener_host(host_id).unwrap();
        assert_eq!(host.snippet_al_conectar_id, Some(snippet_id));
        let guardadas = almacen.verificaciones_de_host(host_id).unwrap().unwrap();
        assert_eq!(guardadas.datos(), verificaciones());

        let escrito = guardar_aparte_de_host(&almacen, host_id, None, None);
        assert!(escrito.fallos.is_empty());
        assert!(!escrito.snippet && !escrito.verificaciones);
        assert_eq!(
            almacen
                .obtener_host(host_id)
                .unwrap()
                .snippet_al_conectar_id,
            Some(snippet_id)
        );

        // Quitarlo es escribir `None`.
        let escrito = guardar_aparte_de_host(&almacen, host_id, Some(None), None);
        assert!(escrito.snippet);
        assert_eq!(
            almacen
                .obtener_host(host_id)
                .unwrap()
                .snippet_al_conectar_id,
            None
        );
    }

    /// Si una escritura falla se dice (la ficha no se cierra como si todo
    /// hubiera ido bien) y la otra no se pierde.
    #[test]
    fn un_fallo_de_una_escritura_se_informa_y_no_se_lleva_la_otra() {
        let (almacen, host_id) = almacen_con_host();
        // Un snippet que no existe (borrado desde otra ventana): la clave
        // ajena lo rechaza.
        let escrito =
            guardar_aparte_de_host(&almacen, host_id, Some(Some(999)), Some(&verificaciones()));
        assert_eq!(escrito.fallos.len(), 1, "{:?}", escrito.fallos);
        assert!(escrito.fallos[0].contains("snippet al conectar"));
        assert!(!escrito.snippet);
        assert!(escrito.verificaciones);
        assert_eq!(
            almacen
                .obtener_host(host_id)
                .unwrap()
                .snippet_al_conectar_id,
            None
        );
        assert!(almacen.verificaciones_de_host(host_id).unwrap().is_some());

        let invalidas = DatosVerificaciones {
            backup: true,
            ..DatosVerificaciones::default()
        };
        let escrito = guardar_aparte_de_host(&almacen, host_id, None, Some(&invalidas));
        assert_eq!(escrito.fallos.len(), 1);
        assert!(escrito.fallos[0].contains("verificaciones previas"));
        assert!(!escrito.verificaciones);
        // Lo que había se queda.
        assert_eq!(
            almacen
                .verificaciones_de_host(host_id)
                .unwrap()
                .unwrap()
                .datos(),
            verificaciones()
        );
    }

    // ---------------------------------------- «Nunca para agentes» (Fase 18)

    use crate::almacen::agentes::{DestinoModo, ModoAgente, ModoDado};
    use crate::app::ficha_agentes::{leer, texto_de_restante, AgentesDeFicha, VistaAgentesFicha};

    /// El instante de las pruebas del bloque de modos.
    const AHORA: &str = "2026-12-06T12:00:00+00:00";

    /// Un host `ssh` con estas etiquetas.
    fn host_con_etiquetas(etiquetas: &[&str]) -> Host {
        let mut host = crate::modelo::host_de_prueba();
        host.etiquetas = etiquetas.iter().map(|e| (*e).to_string()).collect();
        host
    }

    fn texto_de_etiquetas(ficha: &Ficha) -> &str {
        &ficha.etiquetas.texto
    }

    #[test]
    fn la_casilla_pone_y_quita_sin_agentes_en_las_etiquetas() {
        let host = host_con_etiquetas(&["web", "crítico"]);
        let mut ficha = ficha_con(Some(&host), &snippets(), None);
        assert!(!ficha.sin_agentes());
        assert!(!ficha.sucio());
        ir_a(&mut ficha, CampoFicha::SinAgentes);
        pulsar(&mut ficha, KeyCode::Char(' '));
        assert!(ficha.sin_agentes());
        assert_eq!(texto_de_etiquetas(&ficha), "web crítico sin-agentes");
        assert_eq!(
            ficha.datos().etiquetas,
            ["web", "crítico", "sin-agentes"],
            "es lo que se guardará: las demás etiquetas, en su orden"
        );
        assert!(ficha.sucio(), "marcarla es un cambio sin guardar");
        pulsar(&mut ficha, KeyCode::Char(' '));
        assert!(!ficha.sin_agentes());
        assert_eq!(texto_de_etiquetas(&ficha), "web crítico");
        assert!(
            !ficha.sucio(),
            "desmarcarla otra vez deja la ficha como estaba"
        );
    }

    #[test]
    fn la_casilla_quita_todas_las_variantes_y_no_toca_las_demas_etiquetas() {
        let host = host_con_etiquetas(&["Prod", "SIN-agentes", "web", "Sin-Agentes", "crítico"]);
        let mut ficha = ficha_con(Some(&host), &snippets(), None);
        assert!(ficha.sin_agentes(), "sin distinguir mayúsculas");
        ir_a(&mut ficha, CampoFicha::SinAgentes);
        pulsar(&mut ficha, KeyCode::Char(' '));
        assert!(!ficha.sin_agentes());
        assert_eq!(texto_de_etiquetas(&ficha), "Prod web crítico");
        // Y al volver a marcarla, una sola vez, al final.
        pulsar(&mut ficha, KeyCode::Char(' '));
        assert_eq!(texto_de_etiquetas(&ficha), "Prod web crítico sin-agentes");
        assert_eq!(
            texto_de_etiquetas(&ficha)
                .split_whitespace()
                .filter(|etiqueta| etiqueta.eq_ignore_ascii_case("sin-agentes"))
                .count(),
            1
        );
    }

    #[test]
    fn marcar_con_la_etiqueta_ya_puesta_no_la_duplica() {
        let host = host_con_etiquetas(&["web", "Sin-Agentes"]);
        let mut ficha = ficha_con(Some(&host), &snippets(), None);
        ficha.fijar_sin_agentes(true);
        assert_eq!(texto_de_etiquetas(&ficha), "web Sin-Agentes");
        assert!(!ficha.sucio(), "no hay nada que cambiar");
        ficha.fijar_sin_agentes(false);
        ficha.fijar_sin_agentes(false);
        assert_eq!(texto_de_etiquetas(&ficha), "web");
    }

    #[test]
    fn la_casilla_con_las_etiquetas_vacias_o_con_espacios_de_mas() {
        let mut ficha = ficha_con(None, &snippets(), None);
        assert_eq!(texto_de_etiquetas(&ficha), "");
        ficha.fijar_sin_agentes(true);
        assert_eq!(texto_de_etiquetas(&ficha), "sin-agentes");
        ficha.fijar_sin_agentes(false);
        assert_eq!(texto_de_etiquetas(&ficha), "");
        assert!(!ficha.sucio());
        // Con espacios de cola (como deja aceptar una sugerencia): se queda
        // lo escrito y la etiqueta nueva va detrás, con un solo espacio.
        ficha.etiquetas = CampoTexto::nuevo("web   ");
        ficha.fijar_sin_agentes(true);
        assert_eq!(texto_de_etiquetas(&ficha), "web sin-agentes");
        assert_eq!(ficha.etiquetas.cursor, "web sin-agentes".chars().count());
    }

    #[test]
    fn escribir_o_borrar_sin_agentes_a_mano_mueve_la_casilla() {
        let mut ficha = ficha_con(None, &snippets(), None);
        ir_a(&mut ficha, CampoFicha::Etiquetas);
        escribir(&mut ficha, "web sin-agente");
        assert!(!ficha.sin_agentes(), "a medias no es la etiqueta");
        escribir(&mut ficha, "s");
        assert!(ficha.sin_agentes());
        pulsar(&mut ficha, KeyCode::Backspace);
        assert!(!ficha.sin_agentes());
        // En mayúsculas también.
        for caracter in "S".chars() {
            pulsar(&mut ficha, KeyCode::Char(caracter));
        }
        ficha.etiquetas = CampoTexto::nuevo("web SIN-AGENTES");
        assert!(ficha.sin_agentes());
        // Pegada con otra cosa pegada a ella, no vale.
        ficha.etiquetas = CampoTexto::nuevo("web sin-agentesx xsin-agentes");
        assert!(!ficha.sin_agentes());
        // Borrada del todo.
        ficha.etiquetas = CampoTexto::nuevo("web sin-agentes");
        for _ in 0.."sin-agentes".len() {
            pulsar(&mut ficha, KeyCode::Backspace);
        }
        assert!(!ficha.sin_agentes());
        assert_eq!(texto_de_etiquetas(&ficha), "web ");
        // La casilla lo refleja sin que nadie la toque.
        assert_eq!(ficha.datos().etiquetas, ["web"]);
    }

    #[test]
    fn la_casilla_esta_en_el_recorrido_de_foco_de_los_hosts_ssh_y_no_en_los_de_escritorio() {
        let ficha = ficha_con(Some(&crate::modelo::host_de_prueba()), &snippets(), None);
        let orden = ficha.orden_campos();
        let posicion = |campo| orden.iter().position(|c| *c == campo).unwrap();
        assert!(ORDEN_CAMPOS.contains(&CampoFicha::SinAgentes));
        assert_eq!(orden.len(), ORDEN_CAMPOS.len());
        // El final del recorrido (SESIONES y TERMINAL) no se mueve.
        assert_eq!(
            &orden[orden.len() - 3..],
            [
                CampoFicha::SesionesPersistentes,
                CampoFicha::Reconectar,
                CampoFicha::PortapapelesRemoto
            ]
        );
        assert_eq!(
            posicion(CampoFicha::SinAgentes),
            posicion(CampoFicha::Opciones) + 1
        );
        assert_eq!(
            posicion(CampoFicha::Tuneles),
            posicion(CampoFicha::SinAgentes) + 1
        );
        // Un escritorio no tiene la casilla.
        for tipo in [TipoHost::Rdp, TipoHost::Vnc, TipoHost::Voxl] {
            let mut ficha = ficha_con(Some(&crate::modelo::host_de_prueba()), &snippets(), None);
            ficha.tipo = tipo;
            assert!(
                !ficha.orden_campos().contains(&CampoFicha::SinAgentes),
                "{tipo:?}"
            );
            assert_eq!(ficha.vista_de_agentes(AHORA), None, "{tipo:?}");
        }
    }

    #[test]
    fn en_la_casilla_solo_el_espacio_hace_algo() {
        let host = host_con_etiquetas(&["web"]);
        let mut ficha = ficha_con(Some(&host), &snippets(), None);
        ir_a(&mut ficha, CampoFicha::SinAgentes);
        assert!(!ficha.campo_es_texto());
        for codigo in [
            KeyCode::Char('z'),
            KeyCode::Char('x'),
            KeyCode::Enter,
            KeyCode::Left,
            KeyCode::Char('s'),
        ] {
            assert!(matches!(pulsar(&mut ficha, codigo), AccionFicha::Nada));
            assert_eq!(texto_de_etiquetas(&ficha), "web", "{codigo:?}");
            assert!(!ficha.sin_agentes());
            assert!(!ficha.sucio());
        }
        assert_eq!(ficha.campo, CampoFicha::SinAgentes);
        assert_eq!(ficha.nombre.texto, host.nombre);
        // Tab y Esc siguen siendo lo de siempre.
        pulsar(&mut ficha, KeyCode::Tab);
        assert_eq!(ficha.campo, CampoFicha::Tuneles);
        pulsar(&mut ficha, KeyCode::BackTab);
        assert_eq!(ficha.campo, CampoFicha::SinAgentes);
        assert!(matches!(
            pulsar(&mut ficha, KeyCode::Esc),
            AccionFicha::Cerrar
        ));
    }

    #[test]
    fn marcar_la_casilla_quita_las_sugerencias_del_texto_anterior() {
        let mut ficha = ficha_con(None, &snippets(), None);
        ir_a(&mut ficha, CampoFicha::Etiquetas);
        let disponibles = vec!["web".to_string(), "sin-agentes".to_string()];
        ficha.manejar_tecla(
            KeyEvent::new(KeyCode::Char('s'), KeyModifiers::NONE),
            &disponibles,
            0,
        );
        assert!(!ficha.sugerencias.is_empty());
        ficha.fijar_sin_agentes(true);
        assert!(ficha.sugerencias.is_empty());
        assert_eq!(ficha.indice_sugerencia, 0);
    }

    // ---- el bloque de modos, contra el formulario y sin guardar

    fn modo(id: i64, modo: ModoAgente, caduca: &str, destinos: Vec<DestinoModo>) -> ModoDado {
        ModoDado {
            id,
            modo,
            creado_en: "2026-12-06T08:00:00+00:00".to_string(),
            caduca_en: caduca.to_string(),
            renovado_en: None,
            quitado_en: None,
            quitado_por: None,
            destinos,
        }
    }

    const CADUCA_5H: &str = "2026-12-06T17:00:00+00:00";

    fn filas(vista: Option<VistaAgentesFicha>) -> Vec<(ModoAgente, String, u64)> {
        let filas = match vista.expect("un host ssh tiene bloque") {
            VistaAgentesFicha::Cubierto { filas } => filas,
            otra => panic!("se esperaba Cubierto: {otra:?}"),
        };
        filas
            .into_iter()
            .map(|f| (f.modo, f.origen, f.restante_min))
            .collect()
    }

    /// La ficha del host 1 con las etiquetas dadas y estos modos leídos.
    fn ficha_con_modos(etiquetas: &[&str], modos: Vec<ModoDado>) -> Ficha {
        let mut ficha = ficha_con(Some(&host_con_etiquetas(etiquetas)), &snippets(), None);
        ficha.agentes = AgentesDeFicha::Leidos(modos);
        ficha
    }

    fn en_el_grupo(ficha: &mut Ficha, id: i64) {
        ficha.grupo = Desplegable::nuevo(vec![
            Opcion {
                etiqueta: "sin grupo".to_string(),
                valor: ValorOpcion::Ninguno,
            },
            Opcion {
                etiqueta: "produccion".to_string(),
                valor: ValorOpcion::Grupo(id),
            },
        ]);
        ficha.grupo.seleccionar_valor(&ValorOpcion::Grupo(id));
    }

    #[test]
    fn el_bloque_cuenta_los_modos_por_host_grupo_etiqueta_y_todos() {
        let mut ficha = ficha_con_modos(
            &["web"],
            vec![
                modo(
                    1,
                    ModoAgente::ConAprobacion,
                    CADUCA_5H,
                    vec![DestinoModo::Host(1)],
                ),
                modo(
                    2,
                    ModoAgente::Mirar,
                    "2026-12-06T13:30:00+00:00",
                    vec![DestinoModo::Grupo(7)],
                ),
                // Otro host, otro grupo, otra etiqueta: no cubren.
                modo(
                    3,
                    ModoAgente::ConAprobacion,
                    CADUCA_5H,
                    vec![
                        DestinoModo::Host(2),
                        DestinoModo::Grupo(8),
                        DestinoModo::Etiqueta("staging".to_string()),
                    ],
                ),
                modo(
                    4,
                    ModoAgente::Libre,
                    "2026-12-06T12:45:00+00:00",
                    vec![DestinoModo::Etiqueta("WEB ".to_string())],
                ),
                modo(
                    5,
                    ModoAgente::Mirar,
                    "2026-12-06T12:15:00+00:00",
                    vec![DestinoModo::Todos],
                ),
            ],
        );
        en_el_grupo(&mut ficha, 7);
        assert_eq!(
            filas(ficha.vista_de_agentes(AHORA)),
            [
                (ModoAgente::Libre, "por etiqueta «WEB»".to_string(), 45),
                (ModoAgente::ConAprobacion, "por host".to_string(), 300),
                (ModoAgente::Mirar, "por todos los hosts".to_string(), 15),
                (ModoAgente::Mirar, "por grupo «produccion»".to_string(), 90),
            ],
            "del mayor al menor y, a igualdad, el que antes caduca; la etiqueta sin \
             distinguir mayúsculas"
        );
    }

    #[test]
    fn el_bloque_sigue_al_formulario_sin_guardar() {
        let mut ficha = ficha_con_modos(
            &[],
            vec![
                modo(
                    1,
                    ModoAgente::Mirar,
                    CADUCA_5H,
                    vec![DestinoModo::Etiqueta("web".to_string())],
                ),
                modo(
                    2,
                    ModoAgente::ConAprobacion,
                    CADUCA_5H,
                    vec![DestinoModo::Grupo(7)],
                ),
            ],
        );
        assert!(filas(ficha.vista_de_agentes(AHORA)).is_empty());
        // Escribe la etiqueta: sin guardar, ya lo cubre por etiqueta.
        ir_a(&mut ficha, CampoFicha::Etiquetas);
        escribir(&mut ficha, "web");
        let cubierto = filas(ficha.vista_de_agentes(AHORA));
        assert_eq!(cubierto.len(), 1);
        assert_eq!(cubierto[0].0, ModoAgente::Mirar);
        // Cambia el grupo en el desplegable: también por grupo.
        en_el_grupo(&mut ficha, 7);
        let cubierto = filas(ficha.vista_de_agentes(AHORA));
        assert_eq!(
            cubierto.iter().map(|f| f.0).collect::<Vec<_>>(),
            [ModoAgente::ConAprobacion, ModoAgente::Mirar]
        );
        // Borra la etiqueta: queda el grupo.
        for _ in 0..3 {
            pulsar(&mut ficha, KeyCode::Backspace);
        }
        assert_eq!(filas(ficha.vista_de_agentes(AHORA)).len(), 1);
        // Nada de esto ha tocado el almacén ni ha guardado nada.
        assert!(ficha.sucio());
    }

    #[test]
    fn con_la_casilla_marcada_sus_modos_no_valen() {
        let mut ficha = ficha_con_modos(
            &["web"],
            vec![
                modo(
                    1,
                    ModoAgente::ConAprobacion,
                    CADUCA_5H,
                    vec![DestinoModo::Host(1)],
                ),
                modo(2, ModoAgente::Mirar, CADUCA_5H, vec![DestinoModo::Todos]),
            ],
        );
        assert_eq!(filas(ficha.vista_de_agentes(AHORA)).len(), 2);
        ir_a(&mut ficha, CampoFicha::SinAgentes);
        pulsar(&mut ficha, KeyCode::Char(' '));
        let vista = ficha.vista_de_agentes(AHORA).unwrap();
        let VistaAgentesFicha::Oculto { anulados } = vista else {
            panic!("se esperaba Oculto: {vista:?}");
        };
        // También el de «todos», que sin la etiqueta lo cubriría.
        assert_eq!(anulados.len(), 2, "los modos están, pero no valen");
        assert_eq!(anulados[0].modo, ModoAgente::ConAprobacion);
        assert_eq!(anulados[1].origen, "por todos los hosts");
        // Escribirla a mano en mayúsculas es lo mismo.
        pulsar(&mut ficha, KeyCode::Char(' '));
        ficha.etiquetas = CampoTexto::nuevo("web SIN-AGENTES");
        assert!(matches!(
            ficha.vista_de_agentes(AHORA),
            Some(VistaAgentesFicha::Oculto { .. })
        ));
        // Y sin modos que anular, sigue sin verlo nadie.
        ficha.agentes = AgentesDeFicha::default();
        assert_eq!(
            ficha.vista_de_agentes(AHORA),
            Some(VistaAgentesFicha::Oculto {
                anulados: Vec::new()
            })
        );
    }

    #[test]
    fn un_host_nuevo_solo_queda_cubierto_por_grupo_etiqueta_o_todos() {
        let modos = vec![
            // El id 1 es el de otro host: un host sin guardar no lo tiene.
            modo(
                1,
                ModoAgente::ConAprobacion,
                CADUCA_5H,
                vec![DestinoModo::Host(1)],
            ),
            modo(
                2,
                ModoAgente::ConAprobacion,
                CADUCA_5H,
                vec![DestinoModo::Grupo(7)],
            ),
            modo(
                3,
                ModoAgente::Mirar,
                CADUCA_5H,
                vec![DestinoModo::Etiqueta("web".to_string())],
            ),
        ];
        let mut ficha = ficha_con(None, &snippets(), None);
        ficha.agentes = AgentesDeFicha::Leidos(modos);
        assert_eq!(ficha.host_id, None);
        assert!(filas(ficha.vista_de_agentes(AHORA)).is_empty());
        en_el_grupo(&mut ficha, 7);
        ir_a(&mut ficha, CampoFicha::Etiquetas);
        escribir(&mut ficha, "web");
        let modos: Vec<ModoAgente> = filas(ficha.vista_de_agentes(AHORA))
            .iter()
            .map(|f| f.0)
            .collect();
        assert_eq!(modos, [ModoAgente::ConAprobacion, ModoAgente::Mirar]);
        // «Todos» cubre también a los que se añaden después.
        let AgentesDeFicha::Leidos(leidos) = &mut ficha.agentes else {
            unreachable!()
        };
        leidos.push(modo(
            4,
            ModoAgente::Mirar,
            CADUCA_5H,
            vec![DestinoModo::Todos],
        ));
        assert_eq!(filas(ficha.vista_de_agentes(AHORA)).len(), 3);
    }

    #[test]
    fn caducados_y_quitados_no_salen_y_los_que_caducan_con_la_ficha_abierta_se_van() {
        let mut quitado = modo(
            2,
            ModoAgente::ConAprobacion,
            CADUCA_5H,
            vec![DestinoModo::Host(1)],
        );
        quitado.quitado_en = Some("2026-12-06T11:00:00+00:00".to_string());
        quitado.quitado_por = Some("usuario".to_string());
        let ficha = ficha_con_modos(
            &[],
            vec![
                // Caducado hace una hora.
                modo(
                    1,
                    ModoAgente::ConAprobacion,
                    "2026-12-06T11:00:00+00:00",
                    vec![DestinoModo::Host(1)],
                ),
                quitado,
                // Caduca justo ahora: ya no vale.
                modo(3, ModoAgente::Libre, AHORA, vec![DestinoModo::Host(1)]),
                // Una fecha ilegible no autoriza nada.
                modo(
                    4,
                    ModoAgente::ConAprobacion,
                    "mañana",
                    vec![DestinoModo::Host(1)],
                ),
                // Sin destinos (el host o el grupo se borraron).
                modo(5, ModoAgente::ConAprobacion, CADUCA_5H, Vec::new()),
                modo(
                    6,
                    ModoAgente::Mirar,
                    "2026-12-06T12:30:00+00:00",
                    vec![DestinoModo::Host(1)],
                ),
            ],
        );
        let vigentes = filas(ficha.vista_de_agentes(AHORA));
        assert_eq!(vigentes.len(), 1, "{vigentes:?}");
        assert_eq!(vigentes[0].0, ModoAgente::Mirar);
        assert_eq!(vigentes[0].2, 30);
        // Con la ficha abierta, el reloj sigue: a las 13:00 ya no vale.
        assert!(filas(ficha.vista_de_agentes("2026-12-06T13:00:00+00:00")).is_empty());
        // Y un reloj que no se entiende no enseña nada vigente.
        assert!(filas(ficha.vista_de_agentes("ahora")).is_empty());
    }

    #[test]
    fn sin_datos_el_bloque_lo_dice_y_la_ficha_sigue_funcionando() {
        let mut ficha = ficha_con_modos(&["web"], Vec::new());
        ficha.agentes = AgentesDeFicha::SinDatos;
        assert_eq!(
            ficha.vista_de_agentes(AHORA),
            Some(VistaAgentesFicha::SinDatos)
        );
        // La casilla sigue funcionando.
        ir_a(&mut ficha, CampoFicha::SinAgentes);
        pulsar(&mut ficha, KeyCode::Char(' '));
        assert!(ficha.sin_agentes());
        assert_eq!(
            ficha.vista_de_agentes(AHORA),
            Some(VistaAgentesFicha::SinDatos)
        );
    }

    #[test]
    fn el_tiempo_que_queda_se_redondea_hacia_arriba_y_se_dice_corto() {
        for (minutos, texto) in [
            (0, "1 min"),
            (1, "1 min"),
            (45, "45 min"),
            (59, "59 min"),
            (60, "1 h"),
            (90, "1 h 30 min"),
            (300, "5 h"),
            (23 * 60 + 59, "23 h 59 min"),
            (24 * 60, "1 d"),
            (28 * 60, "1 d 4 h"),
            (52 * 60, "2 d 4 h"),
            (7 * 24 * 60, "7 d"),
        ] {
            assert_eq!(texto_de_restante(minutos), texto, "{minutos}");
        }
        // Un modo que caduca dentro de un segundo aún dice «1 min».
        let ficha = ficha_con_modos(
            &[],
            vec![modo(
                1,
                ModoAgente::Mirar,
                "2026-12-06T12:00:01+00:00",
                vec![DestinoModo::Host(1)],
            )],
        );
        assert_eq!(filas(ficha.vista_de_agentes(AHORA))[0].2, 1);
    }

    // ---- lo que se lee del almacén al abrir la ficha

    /// Un almacén con un host, un modo vigente, uno caducado y uno quitado.
    /// Devuelve el almacén y los ids de los tres.
    fn almacen_con_modos() -> (Almacen, [i64; 3]) {
        let almacen = crate::almacen::abrir_en_memoria().unwrap();
        let host = almacen
            .crear_host(
                &DatosHost {
                    nombre: "web-01".to_string(),
                    direccion: "192.0.2.5".to_string(),
                    ..DatosHost::default()
                },
                Origen::Manual,
            )
            .unwrap();
        let destinos = [DestinoModo::Host(host)];
        let conexion = almacen.conexion();
        let vigente = crate::almacen::agentes::dar_modo(
            conexion,
            ModoAgente::ConAprobacion,
            &destinos,
            8 * 60,
            &fecha_ahora(),
        )
        .unwrap();
        // Caducado: dado hace un día por una hora.
        let ayer = (chrono::Local::now() - chrono::Duration::hours(24))
            .format("%Y-%m-%dT%H:%M:%S%:z")
            .to_string();
        let caducado =
            crate::almacen::agentes::dar_modo(conexion, ModoAgente::Mirar, &destinos, 60, &ayer)
                .unwrap();
        let quitado = almacen
            .dar_modo_agentes(ModoAgente::Mirar, &destinos, 60)
            .unwrap();
        almacen.quitar_modo_agentes(quitado).unwrap();
        almacen
            .fijar_clave_agentes(
                &crate::agentes::claves::hash_de(&format!("magi_ag_EJEMPLO{:036}", 1)),
                "magi_ag_EJEM",
            )
            .unwrap();
        (almacen, [vigente, caducado, quitado])
    }

    #[test]
    fn se_leen_los_modos_sin_quitar() {
        let (almacen, [vigente, caducado, _]) = almacen_con_modos();
        let AgentesDeFicha::Leidos(leidos) = leer(&almacen) else {
            panic!("el almacén se lee");
        };
        let ids: Vec<i64> = leidos.iter().map(|m| m.id).collect();
        assert_eq!(ids, [vigente, caducado], "el quitado no sale");
    }

    #[test]
    fn lo_leido_no_lleva_ninguna_huella_ni_clave() {
        let (almacen, _) = almacen_con_modos();
        let texto = format!("{:?}", leer(&almacen));
        let clave = almacen.clave_agentes().unwrap().unwrap();
        assert!(!texto.contains(&clave.clave_hash), "{texto}");
        assert!(!texto.contains("magi_ag_"), "{texto}");
    }

    #[test]
    fn si_el_almacen_no_se_puede_leer_el_bloque_dice_sin_datos() {
        // Sin la tabla de destinos.
        let (almacen, _) = almacen_con_modos();
        almacen
            .conexion()
            .execute_batch("DROP TABLE MODO_DESTINOS;")
            .unwrap();
        assert_eq!(leer(&almacen), AgentesDeFicha::SinDatos);
        // Sin la de modos.
        let (almacen, _) = almacen_con_modos();
        almacen
            .conexion()
            .execute_batch("DROP TABLE MODO_DESTINOS; DROP TABLE MODOS_AGENTES;")
            .unwrap();
        assert_eq!(leer(&almacen), AgentesDeFicha::SinDatos);
        // Y un almacén sin modos es «ninguno», no «sin datos».
        let vacio = crate::almacen::abrir_en_memoria().unwrap();
        assert_eq!(leer(&vacio), AgentesDeFicha::Leidos(Vec::new()));
    }
}

pub enum AccionDialogo {
    Nada,
    BorrarHost(i64),
    BorrarGrupo(i64),
    RenombrarGrupo {
        id: i64,
        nombre: String,
    },
    CrearGrupo {
        nombre: String,
    },
    MoverHost {
        host_id: i64,
        grupo_id: Option<i64>,
    },
    CerrarSesion,
    CerrarPestana(u32),
    /// Volver a una pestaña soltada (`r` y «reconectar»), ya confirmado: se
    /// engancha de nuevo soltando al otro equipo (D370, R164).
    VolverASesion {
        sesion_id: u32,
    },
    ApagarServidor,
    CerrarSesionYAbrir(i64),
    Salir,
    DescartarFicha,
    DescartarFichaHacia(Vista),
    InsertarInclude,
    PurgarRegistro(String),
    RevocarIdentidad(i64),
    OlvidarContrasena {
        host_id: i64,
        nombre: String,
        usuario: String,
    },
    /// Borrar lo marcado en un panel de Archivos (local o remoto). Las rutas
    /// van completas y fijadas al abrir el diálogo.
    BorrarArchivos {
        lado: crate::archivos::Lado,
        rutas: Vec<String>,
    },
    /// Ver un fichero remoto que pasa del tamaño de aviso.
    VerRemotoGrande {
        host_id: i64,
        ruta: String,
        bytes: u64,
    },
    /// Cancelar una transferencia que está en curso.
    CancelarTransferencia(u32),
    /// Cerrar la vista Archivos volviendo a la anterior.
    VolverDeArchivos,
    /// Volver a levantar el túnel que se acaba de editar y parar.
    ActivarTunel(i64),
    /// Parar un túnel con conexiones abiertas, ya confirmado.
    PararTunel(i64),
    /// Editar un túnel que está en marcha: hay que pararlo antes.
    EditarTunelActivo(i64),
    /// Borrar un túnel (el servidor lo parará si estaba vivo).
    BorrarTunel {
        id: i64,
        host_id: i64,
    },
    /// Acciones confirmadas de las sesiones persistentes (Fase 16).
    Persistentes(AccionPersistentes),
    /// Acciones confirmadas de la vista Agentes (Fase 18b): rehacer la clave
    /// de agentes del equipo.
    Agentes(agentes::AccionAgentes),
    /// Acciones confirmadas de la vista Snippets (Fase 6).
    Snippets(AccionSnippets),
    /// Lanzamiento de snippets (Fase 6): `p` con más de cinco hosts.
    Lanzar(AccionLanzar),
    /// Vista Resultados (Fase 6): cancelar, sobrescribir la salida.
    Resultados(AccionResultados),
    /// Edición remota (Fase 8): descartar, sobrescribir tras un conflicto…
    Edicion(edicion::AccionEdicion),
    /// `chmod` recursivo (Fase 8).
    Permisos(permisos::AccionPermisos),
    /// Sincronizar directorio (Fase 8).
    Sincronizar(sincronizar::AccionSincronizar),
    /// Sincronizaciones guardadas (Fase 8): borrar una.
    Guardadas(guardadas::AccionGuardadas),
    /// Acciones confirmadas de la sincronización del inventario (Fase 10).
    Inventario(AccionInventario),
    /// Fase 12: cerrar un escritorio (ya confirmado).
    CerrarEscritorio(u32),
    /// Fase 12: olvidar la huella del certificado de un host (ya confirmado).
    OlvidarHuellaEscritorio(i64),
    /// Fase 12: olvidar la contraseña del llavero (ya confirmado).
    OlvidarContrasenaEscritorio {
        host_id: i64,
        usuario: String,
    },
    /// Fase 12: el usuario aceptó guardar un VNC directo sin cifrar: se fija
    /// directo y se guarda la ficha.
    GuardarEscritorioDirecto,
    // ------------------------------------------------ terminal (Fase 15)
    /// Confirmación simple de la escritura en varios (un host sin
    /// comprobaciones activas).
    IniciarEscrituraVarios(Vec<u32>),
    /// Confirmado el aviso: pegar varias líneas.
    PegarVariasLineas,
    /// Cerrar la pestaña y terminar también su sesión de tmux.
    CerrarPestanaTerminandoTmux {
        sesion_id: u32,
        host_id: i64,
        /// El servidor de tmux de la pestaña (el propio de MAGI o el habitual).
        servidor: protocolo::ServidorTmux,
        nombre: String,
    },
}

/// Acciones de la Fase 10 que sobreviven al cierre del diálogo (se ejecutan en
/// ejecutar_accion).
pub enum AccionInventario {
    /// k: mostrar la clave del llavero (texto y QR).
    MostrarClave,
    /// x: quitar un equipo de la carpeta (cambia la clave).
    QuitarEquipo(String),
    /// r: cambiar la clave sin quitar equipos.
    RotarClave,
    /// d: desactivar la sincronización en este equipo.
    Desactivar,
    /// a del diálogo de borrados: aplicar.
    AplicarBorrados,
    /// m del diálogo de borrados: mantener los míos.
    MantenerMios,
    /// r de CONFLICTOS: recuperar mi versión.
    RecuperarConflicto(i64),
    /// a de CONFLICTOS: aceptar la del otro equipo.
    AceptarConflicto(i64),
    /// d de CONFLICTOS: descartar el conflicto.
    DescartarConflicto(i64),
    /// Este equipo fue quitado: reincorporarse como equipo nuevo y unir con
    /// la clave nueva.
    ReunirEquipo,
}

pub enum EntradaTextoAccion {
    /// `g` en Archivos: ir a una ruta del panel activo.
    IrARuta,
    /// `r` en Archivos: renombrar lo marcado (o la fila actual). Lleva la ruta
    /// y el directorio fijados al abrir el diálogo.
    RenombrarArchivo {
        de: String,
        dir: String,
        lado: crate::archivos::Lado,
    },
    /// `d` en Archivos: crear un directorio en el panel activo.
    CrearDirectorio,
    CrearGrupo,
    RenombrarGrupo(i64),
    ImportarClave,
    EditarAliasIdentidad(i64),
    /// `s` en Resultados: guardar la salida de estos hosts (fijados al abrir).
    GuardarSalida {
        ejecucion_id: u32,
        host_ids: Vec<i64>,
    },
    /// n en SINCRONIZACIÓN: elegir la carpeta compartida.
    CarpetaSincronizacion,
    /// `,` en Sesión: renombrar una pestaña (para todas las ventanas).
    RenombrarSesion(u32),
    /// `w` en el modo historial: guardar la captura en un fichero.
    GuardarHistorial,
}

pub enum Dialogo {
    /// Aprobación de una petición de agente (Fase 18, §6.4 y §6.5).
    Aprobacion(Box<agentes_aprobacion::DialogoAprobacion>),
    /// Diálogos de la vista Agentes (Fase 18b): dar un modo, configurar un
    /// agente y lo que vio el agente.
    Agentes(Box<agentes::DialogoAgentes>),
    /// El panel de agentes de la pestaña (Fase 18b, §6.2): `prefijo k` en la
    /// Sesión. Coge todas las teclas y el pegado antes que el remoto.
    PanelAgentes(Box<agentes_panel::PanelAgentes>),
    /// SUDO RETENIDO (Fase 18c): liberar la contraseña de sudo retenida de un
    /// host viendo antes el aviso entero.
    Retencion(Box<agentes_retencion::DialogoRetencion>),
    /// Diálogos de las sesiones persistentes (Fase 16): nueva, ficha,
    /// renombrar, terminar, borrar y limpiar.
    Persistentes(DialogoPersistentes),
    /// Diálogos de la vista Snippets (formulario).
    Snippets(DialogoSnippets),
    /// Edición remota (Fase 8): subir, conflicto, fallo de la subida…
    Edicion(edicion::DialogoEdicion),
    /// Diálogo PERMISOS (Fase 8).
    Permisos(permisos::DialogoPermisos),
    /// SINCRONIZAR y vista previa del plan (Fase 8).
    Sincronizar(sincronizar::DialogoSincronizar),
    /// Lista de sincronizaciones guardadas y su formulario (Fase 8).
    Guardadas(guardadas::DialogoGuardadas),
    /// Diálogo EJECUTAR: hosts, variables y «parar al primer fallo».
    Ejecutar(DialogoEjecutar),
    Confirmar {
        titulo: String,
        lineas: Vec<String>,
        peligro: bool,
        accion: AccionDialogo,
    },
    /// Diálogo SERVIDOR CAÍDO: `s` relanza, `n` sigue sin sesiones.
    ServidorCaido {
        perdidas: usize,
    },
    /// Diálogo SERVIDOR DE SESIONES ANTERIOR (Fase 9, §6.2): aviso con lo que
    /// custodia, confirmación de la parada, sustitución en curso o su error.
    ServidorAnterior(servidor_anterior::DialogoServidorAnterior),
    HuellaServidor {
        sesion_id: u32,
        host: String,
        tipo: String,
        huella: String,
    },
    HuellaCambiadaServidor {
        sesion_id: u32,
        host: String,
        tipo: String,
        anterior: String,
        nueva: String,
        campo: CampoTexto,
    },
    FraseServidor {
        sesion_id: u32,
        host: String,
        intento: u8,
        campo: CampoTexto,
    },
    ContrasenaServidor {
        sesion_id: u32,
        host: String,
        intento: u8,
        campo: CampoTexto,
        recordar: bool,
        foco_casilla: bool,
    },
    HuellaDesconocida {
        host: String,
        tipo: String,
        huella: String,
        responder: oneshot::Sender<bool>,
    },
    HuellaCambiada {
        host: String,
        tipo: String,
        anterior: String,
        nueva: String,
        campo: CampoTexto,
        responder: oneshot::Sender<bool>,
    },
    Frase {
        host: String,
        intento: u8,
        campo: CampoTexto,
        responder: oneshot::Sender<Option<Zeroizing<String>>>,
    },
    Contrasena {
        host: String,
        intento: u8,
        campo: CampoTexto,
        recordar: bool,
        foco_casilla: bool,
        responder: oneshot::Sender<Option<(Zeroizing<String>, bool)>>,
    },
    MenuGrupo {
        seleccion: usize,
    },
    EntradaTexto {
        titulo: String,
        etiqueta: String,
        campo: CampoTexto,
        accion: EntradaTextoAccion,
    },
    MoverHost {
        host_id: i64,
        host_nombre: String,
        desplegable: Desplegable,
    },
    ResumenImportacion {
        titulo: String,
        lineas: Vec<String>,
    },
    ConflictoImportacion {
        nombre: String,
        restantes: usize,
    },
    /// Ya existe algo con ese nombre en el destino.
    Conflicto {
        nombre: String,
        es_dir: bool,
        lado_origen: crate::archivos::Lado,
        tamano_origen: u64,
        fecha_origen: i64,
        tamano_destino: u64,
        fecha_destino: i64,
    },
    Detalle {
        titulo: String,
        lineas: Vec<String>,
        /// Túnel caído al que se refiere el detalle, si es de uno: dentro del
        /// detalle, `r` lo relanza y `espacio` descarta el error.
        tunel_caido: Option<i64>,
    },
    ExportarRegistro {
        estado: ExportacionRegistro,
    },
    GenerarClave {
        estado: EstadoGeneracion,
    },
    /// Alta y edición de un túnel de `TUNELES`.
    Tunel {
        estado: FormularioTunel,
    },
    FraseImportacion {
        ruta: std::path::PathBuf,
        campo: CampoTexto,
    },
    /// CLAVE DE SINCRONIZACIÓN (Fase 10): texto completo y QR si cabe.
    ClaveSincronizacion {
        clave: Zeroizing<String>,
        qr: Option<crate::sincronizacion::qr::QrClave>,
        /// Al confirmar con s, lanzar una pasada (crear, rotar o quitar).
        sincronizar_al_cerrar: bool,
    },
    /// UNIR ESTE EQUIPO (Fase 10): clave pegada para abrir los ficheros.
    UnirEquipo {
        carpeta: std::path::PathBuf,
        equipos: Vec<String>,
        campo: CampoTexto,
        visible: bool,
        error: Option<String>,
    },
    /// IMPORTACIÓN CON BORRADOS (Fase 10): a aplicar, m mantener, esc en pausa.
    ImportacionBorrados {
        pendientes: crate::sincronizacion::BorradosPendientes,
    },
    /// Escritorios remotos (Fase 12): certificado RDP, credenciales que pide
    /// el servidor y aviso de VNC directo sin cifrar.
    Escritorio(escritorios::DialogoEscritorio),
    // ------------------------------------------------ terminal (Fase 15)
    /// Elegir entre dos acciones (por ejemplo, cerrar una pestaña con tmux).
    Elegir {
        titulo: String,
        lineas: Vec<String>,
        peligro: bool,
        /// Cada opción: tecla, texto y acción.
        opciones: Vec<(char, String, AccionDialogo)>,
    },
    /// Diálogo de un enlace visible (Fase 15).
    Enlace(enlaces::DialogoEnlace),
    /// Paleta «abrir en rejilla…»: hasta 4 hosts con casillas o un grupo.
    Rejilla(rejilla::EstadoRejilla),
    /// Llavero con frase maestra (Fase 17, Termux): LLAVERO DE MAGI, CREAR LA
    /// FRASE MAESTRA, CAMBIAR LA FRASE MAESTRA, BORRAR EL LLAVERO y LLAVERO
    /// DAÑADO.
    Llavero(Box<llavero::DialogoLlavero>),
    /// FILA DE TECLAS DE TERMUX (Fase 17, §6.4): instalar la fila `extra-keys`
    /// de MAGI en `termux.properties`, con copia.
    TeclasTermux(Box<termux_teclas::DialogoTeclasTermux>),
}

impl Dialogo {
    /// Pega texto en el campo de texto con foco del diálogo, si lo tiene
    /// (§4.3). Devuelve si el pegado lo ha consumido un campo.
    pub fn pegar_texto(&mut self, texto: &str) -> bool {
        if texto.is_empty() {
            return false;
        }
        match self {
            Dialogo::HuellaCambiadaServidor { campo, .. }
            | Dialogo::FraseServidor { campo, .. }
            | Dialogo::HuellaCambiada { campo, .. }
            | Dialogo::Frase { campo, .. }
            | Dialogo::EntradaTexto { campo, .. }
            | Dialogo::FraseImportacion { campo, .. }
            | Dialogo::UnirEquipo { campo, .. } => {
                campo.insertar_texto(texto);
                true
            }
            Dialogo::ContrasenaServidor {
                campo,
                foco_casilla,
                ..
            }
            | Dialogo::Contrasena {
                campo,
                foco_casilla,
                ..
            } => {
                if *foco_casilla {
                    return false;
                }
                campo.insertar_texto(texto);
                true
            }
            Dialogo::Persistentes(dialogo) => dialogo.pegar_texto(texto),
            Dialogo::Aprobacion(dialogo) => dialogo.pegar_texto(texto),
            Dialogo::Agentes(dialogo) => dialogo.pegar_texto(texto),
            Dialogo::PanelAgentes(panel) => panel.pegar_texto(texto),
            Dialogo::Retencion(_) => true,
            Dialogo::Llavero(dialogo) => dialogo.pegar_texto(texto),
            Dialogo::ExportarRegistro { estado } => {
                estado.campo.insertar_texto(texto);
                true
            }
            Dialogo::GenerarClave { estado } => {
                let campo = match estado.campo {
                    CampoGeneracion::Fichero => &mut estado.fichero,
                    CampoGeneracion::Comentario => &mut estado.comentario,
                    CampoGeneracion::Frase => &mut estado.frase,
                    CampoGeneracion::Repetir => &mut estado.repetir,
                    CampoGeneracion::Tipo | CampoGeneracion::Agente | CampoGeneracion::Copiar => {
                        return false
                    }
                };
                campo.insertar_texto(texto);
                true
            }
            Dialogo::Tunel { estado } => {
                let campo = match estado.foco {
                    CampoTunel::Nombre => &mut estado.nombre,
                    CampoTunel::EscuchaDireccion => &mut estado.escucha_direccion,
                    CampoTunel::EscuchaPuerto => &mut estado.escucha_puerto,
                    CampoTunel::DestinoDireccion => &mut estado.destino_direccion,
                    CampoTunel::DestinoPuerto => &mut estado.destino_puerto,
                    CampoTunel::Host | CampoTunel::Tipo | CampoTunel::Automatico => return false,
                };
                campo.insertar_texto(texto);
                true
            }
            _ => false,
        }
    }
}
pub struct ImportacionPendiente {
    pub analisis: sshconfig::importar::Analisis,
    pub decisiones: HashMap<String, bool>,
    pub conflictos: Vec<String>,
    pub indice: usize,
}

/// Una pestaña de la vista Sesión: espejo local de una sesión del servidor.
pub struct PestanaUI {
    /// Id de la sesión de terminal (Fase 12: 0 en una pestaña de escritorio).
    pub sesion_id: u32,
    /// Id de la sesión de escritorio del servidor; None en una terminal.
    pub escritorio_id: Option<u32>,
    /// Tipo de host del escritorio (Fase 12); None en una terminal.
    pub tipo: Option<TipoHost>,
    pub nombre: String,
    pub host_id: i64,
    pub host_nombre: String,
    pub estado: EstadoSesionRemota,
    pub motivo: Option<String>,
    pub identidad: String,
    pub pantalla: crate::cliente::pantallas::Pantalla,
    pub actividad_no_vista: bool,
    pub abierta_en: i64,
    pub ventanas: u32,
    /// Tamaño remoto vigente (0 mientras no se sepa).
    pub cols_remoto: u16,
    pub filas_remoto: u16,
    /// Cliente que impone el tamaño mínimo (aviso «mín. ventana N»).
    pub ventana_minima: Option<u32>,
    // ------------------------------------------------ terminal (Fase 15)
    /// Estado de la reconexión automática, si está reconectando.
    pub reconexion: Option<protocolo::InfoReconexion>,
    /// Título que puso el programa remoto (OSC 0 y 2), saneado.
    pub titulo: Option<String>,
    /// Último aviso del remoto sin ver (campana, OSC 9 u OSC 777).
    pub aviso: Option<protocolo::InfoAviso>,
    /// La sesión de tmux de la pestaña, tal como la difunde el servidor:
    /// servidor (`magi` o habitual), nombre, versión de tmux y si está soltada.
    pub tmux: Option<protocolo::TmuxPestana>,
    /// La pestaña está en una escritura en varios de alguna ventana (la
    /// marca `»`; también la ven las demás ventanas).
    pub escritura_varios: bool,
}

impl PestanaUI {
    /// ¿Está viva (abierta o abriéndose)?
    pub fn viva(&self) -> bool {
        matches!(
            self.estado,
            EstadoSesionRemota::Abierta | EstadoSesionRemota::Abriendo
        )
    }

    /// Una pestaña vacía para las pruebas del núcleo de paneles.
    #[doc(hidden)]
    pub fn de_prueba(sesion_id: u32) -> Self {
        Self {
            sesion_id,
            escritorio_id: None,
            tipo: None,
            nombre: format!("sesion-{sesion_id}"),
            host_id: i64::from(sesion_id),
            host_nombre: String::new(),
            estado: EstadoSesionRemota::Abierta,
            motivo: None,
            identidad: String::new(),
            pantalla: crate::cliente::pantallas::nuevo(24, 80),
            actividad_no_vista: false,
            abierta_en: 0,
            ventanas: 1,
            cols_remoto: 0,
            filas_remoto: 0,
            ventana_minima: None,
            reconexion: None,
            titulo: None,
            aviso: None,
            tmux: None,
            escritura_varios: false,
        }
    }

    /// Tiempo conectado (segundos desde la apertura que reporta el servidor).
    pub fn segundos(&self) -> u64 {
        let ahora = chrono::Utc::now().timestamp();
        (ahora - self.abierta_en).max(0) as u64
    }
}

pub struct EntradaPaleta {
    pub etiqueta: String,
    pub categoria: &'static str,
    pub accion: AccionPaleta,
}

impl AsRef<str> for EntradaPaleta {
    fn as_ref(&self) -> &str {
        &self.etiqueta
    }
}

pub enum AccionPaleta {
    Conectar(i64),
    Editar(i64),
    Nuevo,
    Importar,
    Exportar,
    IrASesion,
    IrARegistro,
    ExportarRegistro,
    IrAIdentidades,
    GenerarClave,
    SondearHost(i64),
    SondearTodos,
    IrAFlota,
    /// Paleta: ir a la vista AGENTES (`F11`, que en Termux no llega).
    IrAAgentes,
    /// Paleta: configurar un agente (Fase 18b): la vista Agentes con su
    /// diálogo, que crea la clave si no la hay.
    ConfigurarAgente,
    /// Paleta: dar un modo para agentes (Fase 18b).
    DarModoAgentes,
    /// Paleta: el panel de agentes del host de la pestaña (`prefijo k`, Fase
    /// 18b, §6.2).
    PanelAgentes,
    /// Paleta: terminar la vía libre de ese modo (Fase 18b, §4.6), sin
    /// confirmar: solo quita acceso.
    TerminarViaLibre(i64),
    OlvidarContrasena(i64),
    /// Fase 12: olvidar la huella del certificado de un escritorio.
    OlvidarHuella(i64),
    /// Fase 12: cerrar la pestaña de un escritorio (con confirmación).
    CerrarEscritorio(u32),
    /// Fase 12: reconectar la sesión caída de un escritorio.
    ReconectarEscritorio(u32),
    NuevaVentana,
    CerrarPestana(u32),
    ReconectarPestana(u32),
    ApagarServidor,
    /// `sftp · <host>`: abrir la vista Archivos con ese host.
    AbrirSftp(i64),
    /// Ver la cola de transferencias.
    IrATransferencias,
    /// Cancelar todas las transferencias que no hayan terminado.
    CancelarTransferencias,
    /// `túnel · <host> · <nombre>`: activa o para ese túnel.
    Tunel(i64),
    /// Ir a la vista Túneles.
    IrATuneles,
    /// Abrir el diálogo de túnel nuevo.
    NuevoTunel,
    /// Entradas de las sesiones persistentes (Fase 16).
    Persistentes(AccionPaletaPersistentes),
    /// Entradas de la vista Snippets (Fase 6).
    Snippets(AccionPaletaSnippets),
    /// `snippet · <nombre>` y `snippet · <nombre> · <host>`.
    Lanzar(AccionPaletaLanzar),
    /// `sync · <host> · <nombre>`, `sincronizar directorio`, `editar fichero`.
    Archivos(guardadas::AccionPaletaArchivos),
    /// Paleta: ir a la vista SINCRONIZACIÓN.
    IrASincronizacion,
    /// Paleta: lanzar una pasada ahora mismo.
    SincronizarAhora,
    /// Paleta: ir a la vista CONFLICTOS.
    IrAConflictos,
    // ------------------------------------------------ terminal (Fase 15)
    /// Paleta: abrir de 2 a 4 hosts en la disposición que toque.
    AbrirEnRejilla,
    /// Paleta: siguiente disposición de paneles.
    Disposicion,
    /// Paleta: modo historial del panel enfocado.
    Historial,
    /// Paleta: modo historial con la búsqueda abierta.
    BuscarHistorial,
    /// Paleta: enlaces de lo visible.
    Enlaces,
    /// Paleta: activar o parar la escritura en varios.
    EscrituraVarios,
    /// Paleta: sesiones de tmux del host de la pestaña elegida.
    SesionesTmux,
    // ------------------------------------------------ llavero (Fase 17)
    /// Paleta: «Desbloquear el llavero» (solo con el de fichero cerrado).
    DesbloquearLlavero,
    /// Paleta: «Bloquear el llavero» (borra la frase y las entradas de la
    /// memoria).
    BloquearLlavero,
    /// Paleta: «Cambiar la frase maestra».
    CambiarFraseLlavero,
    /// Paleta: «Borrar el llavero» (pide escribir `borrar`).
    BorrarLlavero,
    /// Paleta, solo en Termux: «Instalar la fila de teclas de Termux».
    InstalarFilaDeTeclas,
}

pub struct PaletaCmd {
    pub consulta: CampoTexto,
    pub entradas: Vec<EntradaPaleta>,
    pub filtradas: Vec<usize>,
    pub seleccion: usize,
    /// Primera entrada visible (la reescribe cada pintado).
    pub desplazamiento: usize,
    matcher: Matcher,
}

impl PaletaCmd {
    pub fn recalcular(&mut self) {
        let patron = Pattern::parse(
            &self.consulta.texto,
            CaseMatching::Ignore,
            Normalization::Smart,
        );
        let referencias: Vec<&EntradaPaleta> = self.entradas.iter().collect();
        let coincidencias = patron.match_list(referencias, &mut self.matcher);
        self.filtradas = coincidencias
            .into_iter()
            .map(|(entrada, _)| {
                self.entradas
                    .iter()
                    .position(|otra| std::ptr::eq(otra, entrada))
                    .unwrap_or(0)
            })
            .collect();
        self.seleccion = 0;
    }

    pub fn entrada_seleccionada(&self) -> Option<&EntradaPaleta> {
        self.filtradas
            .get(self.seleccion)
            .and_then(|indice| self.entradas.get(*indice))
    }
}

pub struct App {
    pub rutas: Rutas,
    pub config: Config,
    /// El llavero de este equipo: el del sistema o, en Termux, el de fichero
    /// con frase maestra (Fase 17). Se inyecta en la construcción y es el
    /// único sitio de la TUI que lo elige.
    pub llavero: Arc<dyn crate::llavero::LlaveroCliente>,
    /// Interfaz del llavero de fichero (Fase 17): peticiones de scrypt en
    /// vuelo y la marca «llavero bloqueado» de la barra.
    pub llavero_ui: llavero::UiLlavero,
    /// Órdenes `termux-*` del cliente y avisos del servidor en la barra (Fase
    /// 17). Inerte fuera de Termux.
    pub termux: termux::EstadoTermuxApp,
    /// Lo propio de la fila de teclas de Termux en esta ventana (Fase 17): qué
    /// instalación espera la recarga.
    pub teclas_termux: termux_teclas::EstadoTeclasTermux,
    pub tema: Tema,
    pub almacen: Almacen,
    pub runtime: tokio::runtime::Runtime,
    pub eventos_tx: mpsc::UnboundedSender<Evento>,
    eventos_rx: mpsc::UnboundedReceiver<Evento>,
    /// Mando del hilo de teclas (pausa del visor y salida).
    teclado: Arc<teclado::ControlTeclas>,
    /// Tamaño de la terminal: aplicado, pendiente y agrupación (Fase 7).
    geometria: Geometria,
    /// Disposición del último pintado: modo, aviso de tamaño y ventanas de
    /// las listas. Es la única copia de «filas visibles» que usan las teclas.
    disposicion: Disposicion,
    /// Sondeos SSH y escaneo del agente al entrar en las vistas. Las pruebas
    /// de pintado lo apagan para no salir a la red.
    efectos_externos: bool,
    pub salir: bool,
    abrir_al_cerrar: Option<i64>,
    /// Mensaje sobre sesiones que siguen abiertas, mostrado al salir.
    pub aviso_al_salir: Option<String>,
    /// Lo que se abre nada más conectar con el servidor.
    pub abrir_al_arrancar: Option<AperturaInicial>,
    pub vista: Vista,
    /// Vista desde la que se entró en Sesión (para `prefijo q`).
    pub vista_previa: Option<Vista>,
    pub filtro: String,
    pub filtro_activo: bool,
    pub hosts: Vec<Host>,
    pub grupos: Vec<Grupo>,
    pub etiquetas: Vec<String>,
    pub filas: Vec<Fila>,
    pub seleccion: usize,
    pub desplazamiento: usize,
    pub columna_etiquetas: bool,
    pub ficha: Option<Ficha>,
    /// Deliberación MAGI abierta (modal sobre cualquier vista).
    pub deliberacion: Option<DeliberacionAbierta>,
    pub paleta: Option<PaletaCmd>,
    pub ayuda: bool,
    pub dialogo: Option<Dialogo>,
    importacion: Option<ImportacionPendiente>,
    /// Pestañas espejo de las sesiones del servidor, en orden de apertura.
    pub pestanas: Vec<PestanaUI>,
    /// Índice de la pestaña activa dentro de `pestanas`.
    pub pestana_activa: Option<usize>,
    /// Conexión con el servidor de sesiones.
    pub servidor: cliente::Cliente,
    /// El servidor habla otra versión de protocolo: el rechazo leído del JSON
    /// genérico, mientras no se sustituya. La barra avisa con él y las
    /// operaciones que necesitan servidor se rechazan.
    pub servidor_incompatible: Option<cliente::RechazoVersion>,
    /// El servidor ha caído (pendiente del diálogo de relanzado).
    pub servidor_caido: bool,
    /// Sesiones que el servidor perdió al caer (para el diálogo).
    pub sesiones_perdidas: usize,
    /// Pantallas por pestaña compartidas con la tarea de lectura.
    pub pantallas: cliente::pantallas::Pantallas,
    /// Hosts cuyo `AbrirSesion` está en vuelo (se activa al aparecer).
    pub aperturas_pendientes: HashSet<i64>,
    /// Hora del último aviso que el usuario ya vio en cada pestaña (por
    /// `sesion_id`). El servidor conserva el aviso hasta que una ventana
    /// enfoca la pestaña; sin esto, la siguiente difusión devolvería a la
    /// pestaña un aviso que ya se vio aquí (Fase 16, pista C).
    avisos_vistos: HashMap<u32, i64>,
    /// Contraseñas a guardar en el llavero cuando la sesión abra.
    contrasenas_pendientes: HashMap<u32, (protocolo::Secreto, bool)>,
    /// Datos de la bienvenida del servidor para la vista Sesiones.
    pub servidor_pid: Option<u32>,
    /// Id que el servidor dio a ESTA ventana (para «mín. ventana N»).
    pub cliente_id: Option<u32>,
    servidor_desde: Option<Instant>,
    comandos_sesion: Option<mpsc::UnboundedSender<ComandoConexion>>,
    pub host_conectando: Option<i64>,
    pub prefijo: (KeyCode, KeyModifiers),
    pub modo_prefijo: bool,
    pub mensaje: Option<Mensaje>,
    pub destello: Option<(i64, Instant)>,
    pub identidades: Identidades,
    pub contador_ticks: u64,
    sucio: bool,
    pub registro_sesiones: conexion::RegistroSesiones,
    pub registro: EstadoRegistro,
    pub sondeos: HashMap<i64, Sondeo>,
    pub tasas_red: HashMap<i64, (f64, f64)>,
    pub sondeando: HashSet<i64>,
    pub sondeo_total: usize,
    /// Selección en la vista Sesiones (lista).
    pub seleccion_sesiones: usize,
    pub sondeo_hechos: usize,
    pub seleccion_flota: usize,
    /// Primera fila visible de la lista de Flota (la reescribe cada pintado).
    pub desplazamiento_flota: usize,
    /// Panel visible de Flota en modo estrecho (`Tab` alterna).
    pub panel_flota: PanelFlota,
    /// Primera fila visible de la lista de Sesiones.
    pub desplazamiento_sesiones: usize,
    /// Primera fila visible de Identidades.
    pub desplazamiento_identidades: usize,
    /// Desplazamiento del diálogo abierto que no cabe (↑ ↓ PgUp PgDn); vuelve
    /// a 0 al cambiar de diálogo.
    pub desplazamiento_modal: usize,
    /// Desplazamiento de la ayuda `?`.
    pub desplazamiento_ayuda: usize,
    /// Diálogo a la vista la última vez, para reiniciar su desplazamiento.
    modal_visto: Option<(std::mem::Discriminant<Dialogo>, usize)>,
    pub auto_refresco: bool,
    ultimo_auto: Instant,
    pub identidades_bd: Vec<crate::modelo::Identidad>,
    pub uso_identidades: HashMap<i64, Vec<String>>,
    pub huellas_escaneadas: HashSet<String>,
    pub seleccion_identidad: usize,
    pub ver_revocadas: bool,
    /// Vista Archivos: dos paneles, cola y peticiones en vuelo.
    pub archivos: Option<crate::archivos::EstadoArchivos>,
    /// La carpeta remota en la que abrir Archivos cuando llegue su canal SFTP
    /// (`abrir_archivos_en`, desde el resumen de una vía libre), con su host.
    archivos_carpeta_pendiente: Option<(i64, String)>,
    /// Selección en la vista Transferencias (cola ampliada).
    pub seleccion_cola: usize,
    /// Desplazamiento de la vista Transferencias.
    pub desplazamiento_cola: usize,
    /// Fichero que hay que abrir con el paginador en cuanto el bucle pueda
    /// suspender la TUI (la UI nunca bloquea mientras despacha una tecla).
    pub peticion_pager: Option<crate::visor::Peticion>,
    /// Orígenes locales de los «mover» que aún no se han asociado a su
    /// transferencia, por (host, primer origen): el id lo da el servidor en la
    /// difusión. Emparejar por posición sería frágil con dos hosts a la vez.
    pub borrados_locales_pendientes: HashMap<(i64, String), Vec<String>>,
    /// Rutas locales que hay que borrar cuando su transferencia llegue a
    /// `hecha`.
    pub borrados_locales: HashMap<u32, Vec<String>>,
    /// Transferencias ya vistas, para no refrescar dos veces por lo mismo.
    pub transferencias_refrescadas: HashSet<u32>,
    /// Túneles definidos en `TUNELES`; los lee y los escribe este cliente.
    pub tuneles: Vec<Tunel>,
    /// Estado en vivo de los túneles que custodia el servidor, por `tunel_id`.
    /// Una fila que no esté aquí está inactiva.
    pub tuneles_activos: HashMap<i64, protocolo::InfoTunel>,
    /// Selección en la vista Túneles (sobre `tuneles_visibles`).
    pub seleccion_tunel: usize,
    /// Desplazamiento de la vista Túneles.
    pub desplazamiento_tuneles: usize,
    /// Filtro incremental propio de la vista Túneles.
    pub filtro_tuneles: String,
    pub filtro_tuneles_activo: bool,
    /// Operaciones de túnel en vuelo, por `peticion_id`.
    peticiones_tunel: HashMap<u64, PeticionTunel>,
    siguiente_peticion_tunel: u64,
    /// Vista Snippets (F8, Fase 6).
    pub snippets: EstadoSnippets,
    /// Vista Resultados (subvista de F8).
    pub resultados: EstadoResultados,
    /// Lanzamiento de snippets: atajos de Flota y pestañas en seguimiento.
    pub lanzar: EstadoLanzar,
    /// Diálogos tapados por una pregunta del servidor (huella, frase,
    /// contraseña): vuelven al cerrarse la de encima, en vez de perderse.
    pila_dialogos: Vec<Dialogo>,
    /// Ediciones remotas en marcha (Fase 8).
    pub ediciones: edicion::Ediciones,
    /// Fichero que hay que abrir con el editor en cuanto el bucle pueda
    /// suspender la TUI (como `peticion_pager`).
    pub peticion_editor: Option<edicion::PeticionEditor>,
    /// Planes de sincronización y sincronizaciones lanzadas (Fase 8).
    pub sincronizar: sincronizar::EstadoSincronizar,
    /// Operaciones de Archivos de la Fase 8 en vuelo, por `peticion_id`.
    pub peticiones_archivos: HashMap<u64, PeticionArchivos>,
    siguiente_peticion_archivos: u64,
    /// Sincronización del inventario (Fase 10): vista, conflictos e indicador.
    pub sincronizacion: sincronizacion::EstadoSincronizacion,
    // ------------------------------------------------ escritorios (Fase 12)
    /// Sesiones de escritorio que difunde el servidor, por id.
    pub escritorios: HashMap<u32, InfoEscritorio>,
    /// Peticiones de escritorio en vuelo, por peticion_id (desde 2^46).
    pub peticiones_escritorio: HashMap<u64, escritorios::PeticionEscritorio>,
    siguiente_peticion_escritorio: u64,
    /// Hosts cuya apertura de escritorio está en vuelo (se activa la pestaña
    /// cuando aparece en la difusión).
    pub aperturas_escritorio: HashSet<i64>,
    /// Enlace del visor que no se pudo abrir en el navegador: id del
    /// escritorio, url y momento (vale 60 s y se copia con y).
    pub enlace_visible: Option<(u32, String, Instant)>,
    /// Contraseñas de escritorio que el usuario pidió recordar y aún no se
    /// guardan en el llavero: solo cuando la sesión llega a abierta, para no
    /// guardar una que no autentica (m5 de la revisión).
    contrasenas_escritorio_pendientes: HashMap<u32, (String, Zeroizing<String>)>,
    // ------------------------------------------------ servicios (Fase 13)
    /// Estado de la vista Servicios: listados, selecciones, logs y sudo.
    pub servicios: servicios::EstadoServicios,
    /// Marcas de sudo de otros equipos (Fase 25, v14).
    pub marcas_sudo: Vec<protocolo::InfoMarcaSudo>,
    /// Peticiones de servicios en vuelo, por peticion_id (desde 2^45).
    pub peticiones_servicio: HashMap<u64, servicios::PeticionServicio>,
    siguiente_peticion_servicios: u64,
    // ------------------------------------------------ terminal (Fase 15)
    /// Paneles de la vista Sesión: disposición, foco y pestaña de cada uno.
    pub paneles: paneles::Paneles,
    /// Modo historial abierto, si lo hay (captura congelada del servidor).
    pub historial: Option<historial::EstadoHistorial>,
    /// Modo enlaces y su diálogo.
    pub enlaces: enlaces::EstadoEnlaces,
    /// Escritura en varios paneles.
    pub escritura_varios: escritura_varios::EscrituraVarios,
    /// Peticiones pendientes del portapapeles del remoto (OSC 52).
    pub portapapeles_remoto: portapapeles::EstadoPortapapelesRemoto,
    /// Sesiones persistentes (Fase 16): lista del servidor, bloque, vista
    /// previa y creaciones pendientes.
    pub persistentes: EstadoPersistentes,
    /// Los agentes de IA: sus listas y la vista (Fase 18).
    pub agentes: agentes::EstadoAgentes,
    /// Peticiones del terminal en vuelo, por peticion_id (desde 2^49).
    pub peticiones_terminal: HashMap<u64, PeticionTerminal>,
    siguiente_peticion_terminal: u64,
    /// ¿La terminal exterior tiene el foco? (modo 1004 del remoto).
    pub foco_exterior: bool,
    /// Último `Foco` enviado, para no repetirlo.
    foco_enviado: Option<(u32, bool)>,
    /// ¿El ratón del terminal exterior está capturado ahora mismo?
    raton_capturado: bool,
    /// Sesiones con `Adjuntar` vigente (para soltarlas al dejar la vista).
    paneles_adjuntados: HashSet<u32>,
    /// Pegado pendiente de la confirmación de varias líneas.
    pegado_en_espera: Option<pegado::PendientePegado>,
    /// Túneles temporales de los enlaces, tal como los difunde el servidor.
    pub tuneles_temporales: Vec<protocolo::InfoTunelTemporal>,
    /// Hosts de una «abrir en rejilla» cuyas pestañas aún no han aparecido.
    rejilla_pendiente: Option<Vec<i64>>,
    /// Sesiones que ha abierto la rejilla, en orden.
    rejilla_sesiones: Vec<u32>,
}

impl App {
    pub fn nuevo(
        rutas: Rutas,
        config: Config,
        tema: Tema,
        almacen: Almacen,
        runtime: tokio::runtime::Runtime,
        aviso_inicial: Option<String>,
    ) -> Result<Self> {
        let mut app = Self::construir(rutas, config, tema, almacen, runtime, aviso_inicial)?;
        teclado::lanzar(app.eventos_tx.clone(), app.teclado.clone());
        lanzar_tick(&app.runtime, app.eventos_tx.clone());
        app.refrescar_identidades();
        app.cargar_sondeos();
        app.entrar_en_flota();
        // Conexión con el servidor de sesiones (autolanzado si hace falta).
        app.conectar_con_servidor();
        // Sincronización del inventario (Fase 10): primera pasada al abrir.
        app.iniciar_sincronizacion();
        Ok(app)
    }

    /// App para pruebas de pintado y de la tubería de tamaño: sin hilo de
    /// teclas, sin tick, sin servidor y sin salir a la red. Devuelve también
    /// lo que la App envía al servidor.
    #[doc(hidden)]
    pub fn de_prueba(
        rutas: Rutas,
        config: Config,
        tema: Tema,
        almacen: Almacen,
    ) -> Result<(Self, mpsc::UnboundedReceiver<protocolo::MensajeCliente>)> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let mut app = Self::construir(rutas, config, tema, almacen, runtime, None)?;
        app.efectos_externos = false;
        let (servidor, enviados) = cliente::Cliente::de_prueba();
        app.pantallas = servidor.pantallas();
        app.servidor = servidor;
        app.cargar_sondeos();
        app.entrar_en_flota();
        Ok((app, enviados))
    }

    /// App de prueba conectada al servidor de sesiones real que ya está
    /// corriendo (el del escenario de pruebas): sin hilo de teclas ni tick,
    /// para la prueba de extremo a extremo de Servicios. No la uses fuera de
    /// las pruebas.
    #[doc(hidden)]
    pub fn de_prueba_conectada(
        rutas: Rutas,
        config: Config,
        tema: Tema,
        almacen: Almacen,
    ) -> Result<Self> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()?;
        let mut app = Self::construir(rutas, config, tema, almacen, runtime, None)?;
        app.efectos_externos = false;
        app.cargar_sondeos();
        app.entrar_en_flota();
        app.conectar_con_servidor();
        Ok(app)
    }

    /// Estado inicial, sin efectos: ni hilos, ni red, ni servidor.
    fn construir(
        rutas: Rutas,
        config: Config,
        tema: Tema,
        almacen: Almacen,
        runtime: tokio::runtime::Runtime,
        aviso_inicial: Option<String>,
    ) -> Result<Self> {
        let (eventos_tx, eventos_rx) = mpsc::unbounded_channel();
        let prefijo = crate::teclas::parsear_prefijo(&config.prefijo_escape)
            .map_err(|error| anyhow::anyhow!("prefijo_escape no válido: {error}"))?;
        let auto_refresco = config.flota.auto_refresco_seg >= 15;
        let llavero = crate::llavero::del_equipo(&rutas);
        let plazo_termux = config.termux.api_plazo();
        let mut app = Self {
            rutas,
            config,
            llavero,
            llavero_ui: llavero::UiLlavero::default(),
            termux: termux::EstadoTermuxApp::nuevo(plazo_termux),
            teclas_termux: termux_teclas::EstadoTeclasTermux::default(),
            tema,
            almacen,
            runtime,
            eventos_tx,
            eventos_rx,
            teclado: Arc::new(teclado::ControlTeclas::default()),
            geometria: Geometria::nueva((80, 24), Instant::now()),
            disposicion: Disposicion::default(),
            efectos_externos: true,
            salir: false,
            abrir_al_cerrar: None,
            aviso_al_salir: None,
            abrir_al_arrancar: None,
            vista: Vista::Hosts,
            vista_previa: None,
            filtro: String::new(),
            filtro_activo: false,
            hosts: Vec::new(),
            grupos: Vec::new(),
            etiquetas: Vec::new(),
            filas: Vec::new(),
            seleccion: 0,
            desplazamiento: 0,
            columna_etiquetas: false,
            ficha: None,
            deliberacion: None,
            paleta: None,
            ayuda: false,
            dialogo: None,
            importacion: None,
            pestanas: Vec::new(),
            pestana_activa: None,
            servidor: cliente::Cliente::sin_servidor(),
            servidor_incompatible: None,
            servidor_caido: false,
            sesiones_perdidas: 0,
            pantallas: cliente::pantallas::Pantallas::default(),
            aperturas_pendientes: HashSet::new(),
            avisos_vistos: HashMap::new(),
            contrasenas_pendientes: HashMap::new(),
            servidor_pid: None,
            cliente_id: None,
            servidor_desde: None,
            comandos_sesion: None,
            host_conectando: None,
            prefijo,
            modo_prefijo: false,
            mensaje: None,
            destello: None,
            identidades: Identidades::default(),
            contador_ticks: 0,
            sucio: true,
            registro_sesiones: conexion::registro_sesiones(),
            registro: EstadoRegistro::nuevo(),
            sondeos: HashMap::new(),
            tasas_red: HashMap::new(),
            sondeando: HashSet::new(),
            seleccion_sesiones: 0,
            sondeo_total: 0,
            sondeo_hechos: 0,
            seleccion_flota: 0,
            desplazamiento_flota: 0,
            panel_flota: PanelFlota::Lista,
            desplazamiento_sesiones: 0,
            desplazamiento_identidades: 0,
            desplazamiento_modal: 0,
            desplazamiento_ayuda: 0,
            modal_visto: None,
            auto_refresco,
            ultimo_auto: Instant::now(),
            identidades_bd: Vec::new(),
            uso_identidades: HashMap::new(),
            huellas_escaneadas: HashSet::new(),
            seleccion_identidad: 0,
            ver_revocadas: false,
            archivos: None,
            archivos_carpeta_pendiente: None,
            seleccion_cola: 0,
            desplazamiento_cola: 0,
            peticion_pager: None,
            borrados_locales_pendientes: HashMap::new(),
            borrados_locales: HashMap::new(),
            transferencias_refrescadas: HashSet::new(),
            tuneles: Vec::new(),
            tuneles_activos: HashMap::new(),
            seleccion_tunel: 0,
            desplazamiento_tuneles: 0,
            filtro_tuneles: String::new(),
            filtro_tuneles_activo: false,
            peticiones_tunel: HashMap::new(),
            // Los túneles y el panel de Archivos resuelven `Hecho`/`Error` por
            // `peticion_id`, y son dos contadores distintos: el de Archivos
            // empieza en 0, así que el de túneles arranca muy por encima para
            // que no puedan confundirse nunca (nadie llega a 2^40 peticiones).
            siguiente_peticion_tunel: 1 << 40,
            snippets: EstadoSnippets::default(),
            resultados: EstadoResultados::default(),
            lanzar: EstadoLanzar::default(),
            pila_dialogos: Vec::new(),
            ediciones: edicion::Ediciones::default(),
            peticion_editor: None,
            sincronizar: sincronizar::EstadoSincronizar::default(),
            peticiones_archivos: HashMap::new(),
            siguiente_peticion_archivos: RANGO_ARCHIVOS_APP,
            sincronizacion: sincronizacion::EstadoSincronizacion::default(),
            escritorios: HashMap::new(),
            peticiones_escritorio: HashMap::new(),
            siguiente_peticion_escritorio: protocolo::RANGO_ESCRITORIOS,
            aperturas_escritorio: HashSet::new(),
            enlace_visible: None,
            contrasenas_escritorio_pendientes: HashMap::new(),
            servicios: servicios::EstadoServicios::default(),
            marcas_sudo: Vec::new(),
            peticiones_servicio: HashMap::new(),
            siguiente_peticion_servicios: protocolo::RANGO_SERVICIOS,
            paneles: paneles::Paneles::nueva(),
            historial: None,
            enlaces: enlaces::EstadoEnlaces::default(),
            escritura_varios: escritura_varios::EscrituraVarios::default(),
            portapapeles_remoto: portapapeles::EstadoPortapapelesRemoto::default(),
            persistentes: EstadoPersistentes::default(),
            agentes: agentes::EstadoAgentes::default(),
            peticiones_terminal: HashMap::new(),
            siguiente_peticion_terminal: RANGO_TERMINAL,
            foco_exterior: true,
            foco_enviado: None,
            raton_capturado: false,
            paneles_adjuntados: HashSet::new(),
            pegado_en_espera: None,
            tuneles_temporales: Vec::new(),
            rejilla_pendiente: None,
            rejilla_sesiones: Vec::new(),
        };
        app.recargar_inventario()?;
        app.recargar_tuneles();
        app.recargar_snippets();
        // Atajos de Flota: los que no valen se ignoran con aviso al arrancar.
        let mut avisos: Vec<String> = aviso_inicial.into_iter().collect();
        avisos.extend(app.validar_atajos_flota());
        if !avisos.is_empty() {
            app.mensaje(avisos.join(" · "), true);
        }
        Ok(app)
    }

    /// Conecta con el servidor de sesiones (lo lanza si no hay socket). Las
    /// pruebas de extremo a extremo lo llaman con el servidor ya arrancado.
    #[doc(hidden)]
    pub fn conectar_con_servidor(&mut self) {
        let tx_conexion = self.eventos_tx.clone();
        let rutas_cliente = self.rutas.clone();
        match self
            .runtime
            .block_on(cliente::conectar(&rutas_cliente, tx_conexion))
        {
            Ok(servidor) => {
                self.pantallas = servidor.pantallas();
                self.servidor = servidor;
                self.servidor_desde = Some(Instant::now());
            }
            Err(cliente::FalloConexion::VersionIncompatible(rechazo)) => {
                self.rechazo_del_servidor(rechazo);
            }
            Err(cliente::FalloConexion::Inaccesible(motivo)) => {
                self.mensaje(motivo, true);
            }
        }
    }

    /// Decide qué hacer con un servidor que rechazó el saludo (Fase 9,
    /// §7.2): uno más nuevo se avisa y no se toca nunca; uno sin trabajo ni
    /// ventanas se sustituye sin preguntar; con trabajo o recuento
    /// desconocido decide el usuario en el diálogo.
    /// Motivo por el que las operaciones que necesitan servidor no pueden
    /// seguir, o `None` si el servidor es de la misma versión.
    fn motivo_servidor_incompatible(&self) -> Option<String> {
        servidor_anterior::motivo_sin_servidor(self.servidor_incompatible.as_ref())
    }

    fn rechazo_del_servidor(&mut self, rechazo: cliente::RechazoVersion) {
        self.servidor_incompatible = Some(rechazo.clone());
        match servidor_anterior::decidir(&rechazo) {
            // La barra avisa mientras el servidor siga siendo de otra
            // versión: este binario es el viejo y nunca lo para.
            servidor_anterior::Decision::MasNuevo => {}
            servidor_anterior::Decision::Sustituir => {
                self.sustituir_servidor_anterior(rechazo);
            }
            servidor_anterior::Decision::Preguntar => {
                self.mostrar_sin_perder_el_llavero(Dialogo::ServidorAnterior(
                    servidor_anterior::DialogoServidorAnterior::Aviso(rechazo),
                ));
            }
        }
    }

    /// Sustituye el servidor anterior sin diálogo (arranque): se puede
    /// bloquear aquí porque la TUI aún no está pintada.
    fn sustituir_servidor_anterior(&mut self, rechazo: cliente::RechazoVersion) {
        let tx = self.eventos_tx.clone();
        let rutas = self.rutas.clone();
        match self
            .runtime
            .block_on(cliente::sustituir_servidor(&rutas, &rechazo, tx))
        {
            Ok(servidor) => {
                self.pantallas = servidor.pantallas();
                self.servidor = servidor;
                self.servidor_desde = Some(Instant::now());
                self.servidor_incompatible = None;
                // La versión que corre ahora es la de este binario; la del
                // rechazo era la del servidor viejo.
                self.mensaje(
                    format!("servidor de sesiones actualizado a {}", crate::VERSION_APP),
                    false,
                );
            }
            Err(fallo) => {
                let anterior_parado = matches!(fallo, cliente::FalloSustitucion::Parado(_));
                if anterior_parado {
                    // El viejo ya no está: la barra no puede seguir diciendo
                    // que hay un servidor anterior sin sustituir.
                    self.servidor_incompatible = None;
                }
                self.mostrar_sin_perder_el_llavero(Dialogo::ServidorAnterior(
                    servidor_anterior::DialogoServidorAnterior::Error {
                        rechazo,
                        motivo: fallo.texto(),
                        anterior_parado,
                    },
                ));
            }
        }
    }

    /// `s` en la confirmación del diálogo: lanza la sustitución en una tarea
    /// para no bloquear la UI y deja el diálogo en «sustituyendo».
    fn confirmar_sustitucion_servidor_anterior(&mut self, rechazo: cliente::RechazoVersion) {
        self.dialogo = Some(Dialogo::ServidorAnterior(
            servidor_anterior::DialogoServidorAnterior::Sustituyendo(rechazo.clone()),
        ));
        let tx = self.eventos_tx.clone();
        let rutas = self.rutas.clone();
        self.runtime.spawn(async move {
            let resultado = cliente::sustituir_servidor(&rutas, &rechazo, tx.clone()).await;
            let _ = tx.send(Evento::Sustitucion(resultado));
        });
    }

    /// Resultado de una sustitución lanzada desde el diálogo: con éxito se
    /// conecta al servidor nuevo; si no, el diálogo enseña el motivo y el
    /// servidor anterior sigue donde estaba.
    fn evento_sustitucion(
        &mut self,
        resultado: Result<cliente::Cliente, cliente::FalloSustitucion>,
    ) {
        let rechazo = self.dialogo.as_ref().and_then(|dialogo| match dialogo {
            Dialogo::ServidorAnterior(
                servidor_anterior::DialogoServidorAnterior::Sustituyendo(rechazo),
            ) => Some(rechazo.clone()),
            _ => None,
        });
        match resultado {
            Ok(servidor) => {
                self.pantallas = servidor.pantallas();
                self.servidor = servidor;
                self.servidor_desde = Some(Instant::now());
                self.servidor_incompatible = None;
                self.servidor_caido = false;
                self.dialogo = None;
                // La versión nueva es la de este binario (la del rechazo era
                // la del servidor anterior).
                self.mensaje(
                    format!("servidor de sesiones actualizado a {}", crate::VERSION_APP),
                    false,
                );
            }
            Err(fallo) => {
                let anterior_parado = matches!(fallo, cliente::FalloSustitucion::Parado(_));
                if anterior_parado {
                    self.servidor_incompatible = None;
                }
                match rechazo {
                    Some(rechazo) => {
                        self.dialogo = Some(Dialogo::ServidorAnterior(
                            servidor_anterior::DialogoServidorAnterior::Error {
                                rechazo,
                                motivo: fallo.texto(),
                                anterior_parado,
                            },
                        ));
                    }
                    None => self.mensaje(fallo.texto(), true),
                }
            }
        }
    }

    /// Abre lo que pidió la línea de órdenes al arrancar (`magi conectar
    /// <host>` y `magi sesion <nombre>`), una sola vez.
    #[doc(hidden)]
    pub fn abrir_lo_del_arranque(&mut self) {
        // Con el llavero de fichero (Termux) cerrado o dañado, lo primero que
        // se ve es su diálogo; lo que abra la línea de órdenes se apila encima
        // cuando el servidor pregunte (Fase 17).
        self.abrir_llavero_del_arranque();
        // Primer arranque en Termux (Fase 17): ofrece la fila de teclas una
        // vez, sin pisar el diálogo del llavero.
        self.ofrecer_fila_en_el_primer_arranque();
        match self.abrir_al_arrancar.take() {
            Some(AperturaInicial::Host(host_id)) => self.conectar(host_id),
            // `magi sesion <nombre>`: engancharse soltando a los demás.
            Some(AperturaInicial::Sesion { host_id, nombre }) => {
                let host = self
                    .hosts
                    .iter()
                    .find(|host| host.id == host_id)
                    .map_or_else(|| "el host".to_string(), |host| host.nombre.clone());
                let hecho = self.abrir_sesion_persistente(sesion::DestinoPersistente {
                    host_id,
                    servidor: protocolo::ServidorTmux::Magi,
                    nombre: nombre.clone(),
                    crear: None,
                    compartir: false,
                });
                // Informe §3.3: `sesion_persistente_enganchada` vale también
                // para la CLI. Se anota cuando aparece la pestaña (el efecto),
                // como con `↵` en la lista. Al arrancar no se sabe quién la
                // tenía: el detalle solo dice que se suelta a los demás.
                if hecho {
                    let detalle = format!("«{host}» · {nombre} · soltando a los demás");
                    self.apuntar_enganche(host_id, protocolo::ServidorTmux::Magi, &nombre, detalle);
                }
            }
            None => {}
        }
    }

    pub fn ejecutar(mut self) -> Result<()> {
        let mut terminal = crate::ui::iniciar_terminal()?;
        // MAGI pide al terminal exterior pegado entre corchetes, foco y, si se
        // admite, la desambiguación de kitty (Fase 15).
        crate::ui::activar_extras(&self.config.terminal);
        // Primero el tamaño: la pestaña que se abra al arrancar lo necesita.
        self.iniciar_pintado(&mut terminal)?;
        self.abrir_lo_del_arranque();
        while !self.salir {
            if !self.ciclo(&mut terminal)? {
                break;
            }
            // El visor suspende la TUI: se hace aquí, con el terminal a mano,
            // y no dentro del despacho de la tecla.
            if let Some(peticion) = self.peticion_pager.take() {
                self.ver_en_paginador(&mut terminal, &peticion)?;
            }
            // Lo mismo con el editor de `E`.
            if let Some(peticion) = self.peticion_editor.take() {
                self.ver_en_editor(&mut terminal, peticion)?;
            }
        }
        // Una exportación pendiente se hace antes de cerrar (Fase 10).
        self.exportar_al_salir();
        // La frase y las entradas del llavero de fichero no sobreviven a la
        // ventana (Fase 17); después de exportar, que las necesita.
        self.bloquear_llavero_al_salir();
        crate::ui::desactivar_extras();
        crate::ui::restaurar_terminal();
        self.teclado.salir();
        self.cerrar_al_salir()
    }

    /// Lo último de `ejecutar`, con la terminal ya devuelta: el adiós al
    /// servidor, el aviso de salida, el almacén y el runtime. Aparte para
    /// probarlo sin tocar la terminal real.
    ///
    /// El runtime no se suelta sin más: soltarlo espera a las tareas
    /// bloqueantes (las órdenes `termux-*` y la lectura del estado del
    /// servidor van en `spawn_blocking`), y el proceso no terminaría hasta que
    /// la última agotase su plazo (hasta `[termux] api_plazo_seg`, 30 s como
    /// mucho). Se apaga con un plazo corto (Fase 17, revisión de cierre).
    #[doc(hidden)]
    pub fn cerrar_al_salir(mut self) -> Result<()> {
        // Las sesiones sobreviven a la ventana; el servidor se entera del
        // adiós antes de que termine el proceso.
        self.servidor.enviar(protocolo::MensajeCliente::Adios);
        if let Some(aviso) = self.aviso_al_salir.take() {
            println!("{aviso}");
        }
        let cierre = self.almacen.cerrar();
        termux::apagar_runtime(&mut self.runtime, termux::PLAZO_APAGADO_RUNTIME);
        cierre
    }

    /// Toma el tamaño real del terminal como aplicado y hace el primer pintado.
    #[doc(hidden)]
    pub fn iniciar_pintado<B>(&mut self, terminal: &mut Terminal<B>) -> Result<()>
    where
        B: Backend,
        B::Error: Send + Sync + 'static,
    {
        let area = terminal.size()?;
        self.geometria = Geometria::nueva((area.width, area.height), Instant::now());
        self.sucio = true;
        self.pintar(terminal)
    }

    /// Una vuelta del bucle: aplicar el tamaño si toca o pintar si hay algo
    /// nuevo, esperar un evento (sin plazo, o ≤ 16 ms con un tamaño pendiente)
    /// y procesarlo. Devuelve `false` si el canal de eventos se cerró.
    #[doc(hidden)]
    pub fn ciclo<B>(&mut self, terminal: &mut Terminal<B>) -> Result<bool>
    where
        B: Backend,
        B::Error: Send + Sync + 'static,
    {
        self.paso(terminal, Instant::now())?;
        let evento = match self.geometria.espera(Instant::now()) {
            None => self.eventos_rx.blocking_recv(),
            Some(plazo) => {
                // El `timeout` se crea dentro del runtime: fuera no hay reloj.
                let (runtime, eventos) = (&self.runtime, &mut self.eventos_rx);
                match runtime.block_on(async { tokio::time::timeout(plazo, eventos.recv()).await })
                {
                    Ok(evento) => evento,
                    // Plazo cumplido: el siguiente paso aplica el tamaño.
                    Err(_) => return Ok(true),
                }
            }
        };
        match evento {
            Some(evento) => {
                self.procesar(evento);
                Ok(true)
            }
            None => Ok(false),
        }
    }

    /// Recibe y procesa eventos durante `plazo`, aplicando tamaños y pintando
    /// como el bucle. Para las pruebas de extremo a extremo.
    #[doc(hidden)]
    pub fn bombear<B>(&mut self, terminal: &mut Terminal<B>, plazo: Duration) -> Result<usize>
    where
        B: Backend,
        B::Error: Send + Sync + 'static,
    {
        let fin = Instant::now() + plazo;
        let mut procesados = 0;
        loop {
            self.paso(terminal, Instant::now())?;
            let restante = fin.saturating_duration_since(Instant::now());
            if restante.is_zero() {
                return Ok(procesados);
            }
            let espera = self
                .geometria
                .espera(Instant::now())
                .map_or(restante, |tick| tick.min(restante));
            let (runtime, eventos) = (&self.runtime, &mut self.eventos_rx);
            if let Ok(Some(evento)) =
                runtime.block_on(async { tokio::time::timeout(espera, eventos.recv()).await })
            {
                self.procesar(evento);
                procesados += 1;
            }
        }
    }

    /// Aplica el tamaño vencido, si lo hay, y pinta si hay algo nuevo. Con un
    /// tamaño pendiente no se pinta: el terminal ya cambió y un pintado con el
    /// tamaño viejo limpiaría la pantalla una vez de más.
    #[doc(hidden)]
    pub fn paso<B>(&mut self, terminal: &mut Terminal<B>, ahora: Instant) -> Result<()>
    where
        B: Backend,
        B::Error: Send + Sync + 'static,
    {
        match self.geometria.vencido(ahora) {
            Some(geometria::Vencido::Aplicar(tamano)) => self.aplicar_tamano(terminal, tamano)?,
            // Ida y vuelta al mismo tamaño: el terminal truncó lo pintado y lo
            // volvió a crecer en blanco; el búfer anterior no lo sabe.
            Some(geometria::Vencido::Repintar) => {
                terminal.clear()?;
                self.sucio = true;
                self.pintar(terminal)?;
            }
            None => {}
        }
        if self.sucio && self.geometria.pendiente().is_none() {
            self.pintar(terminal)?;
        }
        Ok(())
    }

    /// Aplica un tamaño nuevo: terminal (`resize` limpia la pantalla y el
    /// búfer anterior), disposición recalculada en el pintado y, en la vista
    /// Sesión, el tamaño del PTY de la pestaña adjunta. Es el único sitio que
    /// envía `Redimensionar`.
    fn aplicar_tamano<B>(&mut self, terminal: &mut Terminal<B>, tamano: (u16, u16)) -> Result<()>
    where
        B: Backend,
        B::Error: Send + Sync + 'static,
    {
        terminal.resize(Rect::new(0, 0, tamano.0, tamano.1))?;
        self.geometria.confirmar(tamano);
        self.sucio = true;
        self.pintar(terminal)?;
        // Los `Redimensionar` de los paneles los manda `pintar` con la
        // geometría del último pintado (uno por panel, Fase 15).
        Ok(())
    }

    fn pintar<B>(&mut self, terminal: &mut Terminal<B>) -> Result<()>
    where
        B: Backend,
        B::Error: Send + Sync + 'static,
    {
        let app: &App = self;
        let mut disposicion = Disposicion::default();
        terminal.draw(|marco| disposicion = crate::ui::dibujar(marco, app))?;
        let panes = disposicion.panes.clone();
        if let Some(alto) = disposicion.historial_alto {
            if let Some(historial) = &mut self.historial {
                historial.alto = alto.max(1);
                historial.ajustar_vista();
            }
        }
        self.sincronizar_con(&disposicion);
        self.disposicion = disposicion;
        if self.vista == Vista::Sesion {
            self.aplicar_geometria_paneles(&panes);
            self.sincronizar_terminal_exterior();
        }
        self.sincronizar_resultados();
        self.sucio = false;
        Ok(())
    }

    /// Tras pintar, los desplazamientos guardados pasan a ser los que se
    /// pintaron: la selección sigue a la vista y no hay huecos al final aunque
    /// el tamaño haya cambiado.
    fn sincronizar_con(&mut self, disposicion: &Disposicion) {
        let inicio = |lista| disposicion.lista(lista).map(|ventana| ventana.inicio);
        if let Some(inicio) = inicio(Lista::Hosts) {
            self.desplazamiento = inicio;
        }
        if let Some(inicio) = inicio(Lista::Flota) {
            self.desplazamiento_flota = inicio;
        }
        if let Some(inicio) = inicio(Lista::Sesiones) {
            self.desplazamiento_sesiones = inicio;
        }
        if let Some(inicio) = inicio(Lista::Persistentes) {
            self.persistentes.desplazamiento = inicio;
        }
        if let Some(inicio) = inicio(Lista::Identidades) {
            self.desplazamiento_identidades = inicio;
        }
        if let Some(inicio) = inicio(Lista::Registro) {
            self.registro.desplazamiento = inicio;
        }
        if let Some(inicio) = inicio(Lista::Transferencias) {
            self.desplazamiento_cola = inicio;
        }
        if let Some(inicio) = inicio(Lista::Tuneles) {
            self.desplazamiento_tuneles = inicio;
        }
        if let Some(inicio) = inicio(Lista::Sincronizacion) {
            self.sincronizacion.desplazamiento = inicio;
        }
        if let Some(inicio) = inicio(Lista::Conflictos) {
            self.sincronizacion.desplazamiento_conflicto = inicio;
        }
        if let Some(inicio) = inicio(Lista::Snippets) {
            self.snippets.desplazamiento = inicio;
        }
        if let Some(inicio) = inicio(Lista::ServiciosHosts) {
            self.servicios.desplazamiento_hosts = inicio;
        }
        if let Some(inicio) = inicio(Lista::ServiciosLista) {
            self.servicios.desplazamiento_lista = inicio;
        }
        if let Some(inicio) = inicio(Lista::ServiciosTodaLaFlota) {
            self.servicios.desplazamiento_flota = inicio;
        }
        if let (Some(inicio), Some(paleta)) = (inicio(Lista::Paleta), self.paleta.as_mut()) {
            paleta.desplazamiento = inicio;
        }
        if let Some(archivos) = self.archivos.as_mut() {
            if let Some(inicio) = inicio(Lista::ArchivosLocal) {
                archivos.local.desplazamiento = inicio;
            }
            if let Some(inicio) = inicio(Lista::ArchivosRemoto) {
                archivos.remoto.desplazamiento = inicio;
            }
        }
        if let Some(inicio) = inicio(Lista::Modal) {
            self.desplazamiento_modal = inicio;
        }
        if let Some(inicio) = inicio(Lista::Ayuda) {
            self.desplazamiento_ayuda = inicio;
        }
        self.sincronizar_agentes(disposicion);
    }

    /// Disposición del último pintado.
    #[doc(hidden)]
    pub fn disposicion(&self) -> &Disposicion {
        &self.disposicion
    }

    /// Vuelta de una suspensión de la TUI (visor): el terminal pudo cambiar de
    /// tamaño mientras tanto, así que se aplica el real.
    #[doc(hidden)]
    pub fn volver_de_suspension<B>(
        &mut self,
        terminal: &mut Terminal<B>,
        real: (u16, u16),
    ) -> Result<()>
    where
        B: Backend,
        B::Error: Send + Sync + 'static,
    {
        self.geometria.descartar_pendiente();
        if real != self.geometria.aplicado() {
            self.aplicar_tamano(terminal, real)
        } else {
            self.sucio = true;
            self.pintar(terminal)
        }
    }

    fn ver_en_paginador(
        &mut self,
        terminal: &mut crate::ui::TerminalMagi,
        peticion: &crate::visor::Peticion,
    ) -> Result<()> {
        // El hilo de teclas deja el tty antes de que el paginador lo tome y
        // el terminal exterior queda como estaba mientras lo usa (D314).
        self.teclado.pausar_y_esperar(Duration::from_millis(200));
        if self.efectos_externos {
            crate::ui::desactivar_extras();
        }
        let aviso = crate::ui::pager::suspender_y_ver(terminal, &self.tema, &self.config, peticion);
        self.teclado.reanudar();
        if self.efectos_externos {
            crate::ui::activar_extras(&self.config.terminal);
        }
        if peticion.temporal {
            self.servidor
                .enviar(protocolo::MensajeCliente::BorrarTemporal {
                    ruta: peticion.ruta.clone(),
                });
        }
        if let Some(aviso) = aviso {
            self.mensaje(aviso, true);
        }
        let real = terminal
            .size()
            .map(|area| (area.width, area.height))
            .unwrap_or(self.geometria.aplicado());
        self.volver_de_suspension(terminal, real)
    }

    /// Tamaño aplicado.
    #[doc(hidden)]
    pub fn geometria(&self) -> &Geometria {
        &self.geometria
    }

    /// Tamaño del PTY remoto para el tamaño aplicado: el único origen de
    /// `AbrirSesion`, `Adjuntar` y `Redimensionar`. Saneado a 2×1 (T28).
    pub fn tamano_pty(&self) -> (u16, u16) {
        let (cols, filas) = self.geometria.aplicado();
        (cols.max(2), alto_pty(filas))
    }

    /// Procesa un evento como si llegase ahora.
    #[doc(hidden)]
    pub fn procesar(&mut self, evento: Evento) {
        self.procesar_en(evento, Instant::now());
    }

    /// Procesa un evento; `ahora` solo cuenta para agrupar los `Resize`.
    #[doc(hidden)]
    pub fn procesar_en(&mut self, evento: Evento, ahora: Instant) {
        self.despachar(evento, ahora);
        self.vigilar_modales();
        // Sesiones persistentes (Fase 16): con la lista a la vista, consulta al
        // abrirla y cada `[persistentes] refresco_seg`.
        self.vigilar_persistentes();
    }

    /// Un diálogo nuevo (o la ayuda recién abierta) empieza sin desplazar.
    fn vigilar_modales(&mut self) {
        let visto = self
            .dialogo
            .as_ref()
            .map(|dialogo| (std::mem::discriminant(dialogo), self.pila_dialogos.len()));
        if visto != self.modal_visto {
            self.modal_visto = visto;
            self.desplazamiento_modal = 0;
        }
        if !self.ayuda {
            self.desplazamiento_ayuda = 0;
        }
    }

    fn despachar(&mut self, evento: Evento, ahora: Instant) {
        match evento {
            Evento::Tecla(tecla) => {
                self.sucio = true;
                self.procesar_tecla(tecla);
            }
            // Solo se anota: `Geometria` agrupa y el bucle lo aplica.
            Evento::Redimension(cols, filas) => self.geometria.registrar((cols, filas), ahora),
            Evento::Pegado(texto) => {
                self.sucio = true;
                // El filtro de la vista Agentes (Fase 18) es un campo más.
                if self.dialogo.is_none()
                    && self.paleta.is_none()
                    && !self.ayuda
                    && self.pegar_en_filtro_agentes(&texto)
                {
                    return;
                }
                self.despachar_pegado(texto);
            }
            Evento::Raton(raton) => {
                self.sucio = true;
                self.despachar_raton(raton);
            }
            Evento::FocoExterior(enfocado) => {
                self.despachar_foco_exterior(enfocado);
            }
            Evento::Tick => self.tick(),
            Evento::Conexion(evento) => {
                self.sucio = true;
                self.evento_conexion(evento);
            }
            Evento::Servidor(mensaje) => {
                self.sucio = true;
                self.evento_servidor(mensaje);
            }
            Evento::ServidorCaido => {
                self.sucio = true;
                self.servidor_caido();
            }
            Evento::Archivos(evento) => {
                self.sucio = true;
                match evento {
                    EventoArchivos::Permisos(evento) => self.evento_permisos(evento),
                    EventoArchivos::Sincronizacion(evento) => self.evento_sincronizacion(evento),
                }
            }
            Evento::ServidorConectado(resultado) => {
                self.sucio = true;
                match resultado {
                    Ok(servidor) => {
                        self.pantallas = servidor.pantallas();
                        self.servidor = servidor;
                        self.servidor_desde = Some(Instant::now());
                        self.servidor_caido = false;
                        self.servicios.servidor_caido = false;
                        self.mensaje("servidor relanzado", false);
                        // Si se reconectó desde Servicios, se reintenta el
                        // listado del host que estaba «desconectado».
                        if self.vista == Vista::Servicios {
                            if let Some(host_id) = self.servicios_host_seleccionado() {
                                if let Some(listado) = self.servicios.listados.get_mut(&host_id) {
                                    listado.estado = servicios::EstadoListado::Ok;
                                }
                                self.pedir_listado(host_id);
                            }
                        }
                    }
                    Err(motivo) => self.mensaje(motivo, true),
                }
            }
            Evento::Sustitucion(resultado) => {
                self.sucio = true;
                self.evento_sustitucion(resultado);
            }
            Evento::Pantallas(ids) => {
                // Las pantallas ya se alimentaron en la tarea de lectura
                // (registro compartido); aquí solo se decide el repintado y el
                // indicador ◐ de actividad sin ver.
                let visible = if self.vista == Vista::Sesion {
                    self.pestana_activa_id()
                } else {
                    None
                };
                for sesion_id in ids {
                    if self
                        .historial
                        .as_ref()
                        .is_some_and(|historial| historial.sesion_id == sesion_id)
                    {
                        // La captura está congelada: la salida nueva solo se
                        // cuenta en la barra.
                        if let Some(historial) = &mut self.historial {
                            historial.nueva_salida = true;
                        }
                        self.sucio = true;
                        continue;
                    }
                    if Some(sesion_id) == visible {
                        self.sucio = true;
                        self.limpiar_actividad(sesion_id);
                    } else if let Some(pestaña) = self
                        .pestanas
                        .iter_mut()
                        .find(|pestaña| pestaña.sesion_id == sesion_id)
                    {
                        pestaña.actividad_no_vista = true;
                    }
                }
            }
            Evento::Identidades(identidades) => {
                self.sucio = true;
                self.identidades = identidades;
                let claves = crate::identidades::claves_sincronizables(&self.identidades);
                if let Err(error) = self.almacen.sincronizar_identidades(&claves) {
                    warn!("no se pudieron sincronizar las identidades: {error}");
                }
                self.huellas_escaneadas = claves.iter().map(|clave| clave.huella.clone()).collect();
                self.recargar_identidades();
            }
            Evento::Sondeo(sondeo) => {
                self.sucio = true;
                self.sondeo_recibido(sondeo);
            }
            Evento::Deliberacion(resultado) => {
                self.sucio = true;
                self.resultado_deliberacion(resultado);
            }
            Evento::ClaveGenerada(resultado) => {
                self.sucio = true;
                self.evento_clave_generada(resultado);
            }
            Evento::Inventario(evento) => {
                self.sucio = true;
                self.evento_inventario(evento);
            }
            Evento::Llavero(evento) => {
                self.sucio = true;
                self.evento_llavero(evento);
            }
            Evento::Termux(evento) => {
                self.sucio = true;
                self.evento_termux(evento);
            }
        }
        // Si el evento cambió de vista (una sesión que aparece, un aviso que
        // lleva a otra vista), se para lo que quedara de Servicios.
        self.vigilar_salida_de_servicios();
        // Y, si dejó la Sesión (o Archivos), salen los resúmenes de las vías
        // libres que esperaban.
        self.mostrar_resumenes_pendientes();
    }

    fn tick(&mut self) {
        self.tick_sincronizacion();
        self.tick_servicios();
        self.tick_agentes();
        self.tick_llavero();
        self.tick_termux();
        // Las aperturas de sesiones persistentes que nunca recibieron pestaña
        // ni fallo caducan (Fase 16).
        self.caducar_creaciones(Instant::now());
        if self.vista == Vista::Servicios && self.contador_ticks % 4 == 0 {
            // «hace N s» de la cabecera cambia solo.
            self.sucio = true;
        }
        // Con vía libre, lo que le queda en la barra («LIBRE 42m») y su aviso
        // de fin cambian solos.
        if !self.agentes.libres.is_empty() && self.contador_ticks % 25 == 0 {
            self.sucio = true;
        }
        self.mostrar_resumenes_pendientes();
        if let Some(estado) = &mut self.archivos {
            estado.muestrear(Instant::now());
        }
        if self.tick_resultados() | self.tick_lanzar() {
            self.sucio = true;
        }
        self.contador_ticks += 1;
        if let Some(mensaje) = &self.mensaje {
            // Un aviso de la cola de la barra (Termux) dura su mínimo (Fase 17).
            if mensaje.creado.elapsed() > Duration::from_secs(4)
                && !self.aviso_vigente_en_la_barra()
            {
                self.mensaje = None;
                self.sucio = true;
            }
        }
        if let Some((_, momento)) = &self.destello {
            if momento.elapsed() > Duration::from_millis(800) {
                self.destello = None;
                self.sucio = true;
            }
        }
        // Escritura en varios: se apaga sola a los 10 min sin escribir.
        if self.escritura_varios.activa() && self.escritura_varios.inactiva(Instant::now()) {
            self.terminar_escritura_varios(escritura_varios::MotivoFin::Inactividad);
            self.sucio = true;
        }
        // La petición de portapapeles del remoto caduca a los 60 s.
        if self.portapapeles_remoto.limpiar(Instant::now()) {
            self.sucio = true;
        }
        if self.filtro_activo && self.contador_ticks % 3 == 0 {
            self.sucio = true;
        }
        if matches!(self.vista, Vista::Sesion | Vista::Sesiones) {
            // El tiempo conectado cambia cada segundo.
            self.sucio = true;
        }
        if matches!(self.vista, Vista::Sincronizacion | Vista::Conflictos) {
            // «hace N» y el aviso de la barra cambian solos.
            self.sucio = true;
        }
        if self.vista == Vista::Flota {
            if !self.sondeando.is_empty() {
                self.sucio = true;
            }
            if self.auto_refresco
                && self.sondeando.is_empty()
                && self.ultimo_auto.elapsed().as_secs()
                    >= self.config.flota.auto_refresco_seg.max(15)
            {
                self.ultimo_auto = Instant::now();
                let ids: Vec<i64> = self
                    .hosts_flota()
                    .iter()
                    .filter_map(|indice| self.hosts.get(*indice).map(|host| host.id))
                    .collect();
                self.sondear_hosts(ids);
            }
        }
    }

    pub fn mensaje(&mut self, texto: impl Into<String>, error: bool) {
        self.mensaje = Some(Mensaje {
            texto: texto.into(),
            error,
            creado: Instant::now(),
        });
    }

    /// Única vía de escritura en REGISTRO desde la UI.
    pub fn anotar(
        &self,
        tipo: &str,
        host_id: Option<i64>,
        identidad_id: Option<i64>,
        detalle: &str,
        resultado: crate::modelo::ResultadoRegistro,
    ) {
        if let Err(error) = crate::registro::anotar(
            self.almacen.conexion(),
            tipo,
            host_id,
            identidad_id,
            detalle,
            resultado,
        ) {
            warn!("no se pudo anotar en el registro: {error}");
        }
    }

    fn marcar_ultimo_uso(&self, huella: Option<&str>) {
        if let Some(huella) = huella {
            if let Err(error) = self.almacen.marcar_uso_identidad(huella) {
                warn!("no se pudo marcar el último uso de la identidad: {error}");
            }
        }
    }

    // ---------------------------------------------------------------- almacén

    pub fn recargar_inventario(&mut self) -> Result<()> {
        let seleccionado = self.host_seleccionado_id();
        self.hosts = self.almacen.listar_hosts()?;
        self.grupos = self.almacen.listar_grupos()?;
        self.etiquetas = self
            .almacen
            .listar_etiquetas()?
            .into_iter()
            .map(|etiqueta| etiqueta.nombre)
            .collect();
        self.reconstruir_filas();
        if let Some(id) = seleccionado {
            self.seleccionar_host_id(id);
        }
        // Un host o un grupo borrado, otro grupo u otras etiquetas cambian a
        // qué hosts llega un modo: el servidor relee.
        self.cobertura_tras_recargar();
        Ok(())
    }

    fn host_seleccionado_id(&self) -> Option<i64> {
        match self.filas.get(self.seleccion) {
            Some(Fila::Host { indice }) => self.hosts.get(*indice).map(|host| host.id),
            _ => None,
        }
    }

    pub fn host_seleccionado(&self) -> Option<&Host> {
        match self.filas.get(self.seleccion) {
            Some(Fila::Host { indice }) => self.hosts.get(*indice),
            _ => None,
        }
    }

    pub fn seleccionar_host_id(&mut self, id: i64) {
        for (indice, fila) in self.filas.iter().enumerate() {
            if let Fila::Host { indice: host } = fila {
                if self.hosts.get(*host).is_some_and(|host| host.id == id) {
                    self.seleccion = indice;
                    return;
                }
            }
        }
    }

    pub fn reconstruir_filas(&mut self) {
        let consulta = if self.filtro.trim().is_empty() {
            None
        } else {
            Some(self.filtro.clone())
        };
        let mut por_grupo: HashMap<Option<i64>, Vec<usize>> = HashMap::new();
        for (indice, host) in self.hosts.iter().enumerate() {
            if consulta
                .as_deref()
                .is_none_or(|texto| modelo::coincide(host, texto))
            {
                por_grupo.entry(host.grupo_id).or_default().push(indice);
            }
        }
        let mut filas = Vec::new();
        for grupo in &self.grupos {
            let indices = por_grupo.get(&Some(grupo.id)).cloned().unwrap_or_default();
            if consulta.is_some() && indices.is_empty() {
                continue;
            }
            let plegado = grupo.plegado && consulta.is_none();
            filas.push(Fila::Grupo {
                grupo_id: Some(grupo.id),
                nombre: grupo.nombre.clone(),
                plegado,
                total: indices.len(),
                filtrado: consulta.is_some(),
            });
            if !plegado {
                for indice in indices {
                    filas.push(Fila::Host { indice });
                }
            }
        }
        if let Some(indices) = por_grupo.get(&None) {
            if !indices.is_empty() {
                filas.push(Fila::Grupo {
                    grupo_id: None,
                    nombre: "sin grupo".to_string(),
                    plegado: false,
                    total: indices.len(),
                    filtrado: consulta.is_some(),
                });
                for indice in indices {
                    filas.push(Fila::Host { indice: *indice });
                }
            }
        }
        self.filas = filas;
        if self.seleccion >= self.filas.len() {
            self.seleccion = self.filas.len().saturating_sub(1);
        }
    }

    fn mover_seleccion(&mut self, delta: i32) {
        if self.filas.is_empty() {
            return;
        }
        let total = self.filas.len() as i32;
        let nueva = (self.seleccion as i32 + delta).clamp(0, total - 1);
        self.seleccion = nueva as usize;
    }

    fn grupo_fila_actual(&self) -> Option<i64> {
        match self.filas.get(self.seleccion) {
            Some(Fila::Grupo { grupo_id, .. }) => *grupo_id,
            Some(Fila::Host { indice }) => self.hosts.get(*indice).and_then(|h| h.grupo_id),
            None => None,
        }
    }

    fn alternar_plegado(&mut self) -> Result<()> {
        if let Some(grupo_id) = self.grupo_fila_actual() {
            if let Some(grupo) = self.grupos.iter().find(|g| g.id == grupo_id) {
                self.almacen.alternar_plegado(grupo_id, !grupo.plegado)?;
                self.recargar_inventario()?;
            }
        }
        Ok(())
    }

    // ------------------------------------------------------------- inventario

    fn tecla_hosts(&mut self, tecla: KeyEvent) {
        if tecla.code == KeyCode::Char('u') && !self.filtro_activo {
            match self.host_seleccionado() {
                Some(host) if host.tipo.es_ssh() => {
                    let host_id = host.id;
                    self.abrir_servicios(Some(host_id));
                }
                Some(host) => self.mensaje(
                    format!("«{}» es un escritorio: no tiene servicios", host.nombre),
                    true,
                ),
                None => self.abrir_servicios(None),
            }
            return;
        }
        if tecla.code == KeyCode::Char('s') && !self.filtro_activo {
            match self.host_seleccionado() {
                Some(host) if host.tipo.es_ssh() => self.abrir_archivos(Some(host.id)),
                Some(host) => self.mensaje(
                    format!("«{}» es un escritorio: no tiene SFTP", host.nombre),
                    true,
                ),
                None => self.abrir_archivos(None),
            }
            return;
        }
        if tecla.code == KeyCode::Char('!') && !self.filtro_activo {
            match self.host_seleccionado() {
                Some(host) if host.tipo.es_ssh() => self.paleta_snippets_de_host(host.id),
                Some(host) => self.mensaje(
                    format!("«{}» es un escritorio: no ejecuta snippets", host.nombre),
                    true,
                ),
                None => {}
            }
            return;
        }
        if self.filtro_activo {
            match tecla.code {
                KeyCode::Esc => {
                    self.filtro.clear();
                    self.filtro_activo = false;
                    self.reconstruir_filas();
                    return;
                }
                KeyCode::Enter => {
                    self.filtro_activo = false;
                    return;
                }
                KeyCode::Up => {
                    self.mover_seleccion(-1);
                    return;
                }
                KeyCode::Down => {
                    self.mover_seleccion(1);
                    return;
                }
                _ => {
                    if manejar_texto(&mut self.filtro, tecla) {
                        self.reconstruir_filas();
                    }
                    return;
                }
            }
        }
        match tecla.code {
            KeyCode::Char('j') | KeyCode::Down => self.mover_seleccion(1),
            KeyCode::Char('k') | KeyCode::Up => self.mover_seleccion(-1),
            KeyCode::PageDown => {
                let pagina = self.disposicion.filas(Lista::Hosts) as i32;
                self.mover_seleccion(pagina);
            }
            KeyCode::PageUp => {
                let pagina = self.disposicion.filas(Lista::Hosts) as i32;
                self.mover_seleccion(-pagina);
            }
            KeyCode::Home => self.seleccion = 0,
            KeyCode::End => self.seleccion = self.filas.len().saturating_sub(1),
            KeyCode::Char('h') | KeyCode::Left | KeyCode::Char('l') | KeyCode::Right => {
                if let Err(error) = self.alternar_plegado() {
                    self.mensaje(error.to_string(), true);
                }
            }
            KeyCode::Char('/') => {
                self.filtro_activo = true;
                self.filtro.clear();
                self.reconstruir_filas();
            }
            KeyCode::Esc => {
                if !self.filtro.is_empty() {
                    self.filtro.clear();
                    self.filtro_activo = false;
                    self.reconstruir_filas();
                }
            }
            KeyCode::Tab => self.columna_etiquetas = !self.columna_etiquetas,
            KeyCode::Enter => {
                if let Some(host) = self.host_seleccionado() {
                    self.conectar(host.id);
                }
            }
            KeyCode::Char('e') => {
                if let Some(id) = self.host_seleccionado().map(|host| host.id) {
                    self.abrir_ficha(Some(id));
                }
            }
            KeyCode::Char('n') => {
                let grupo = self.grupo_fila_actual();
                self.abrir_ficha_nueva(grupo);
            }
            KeyCode::Char('x') => {
                if let Some(host) = self.host_seleccionado() {
                    let id = host.id;
                    let nombre = host.nombre.clone();
                    let dependientes = self.almacen.dependientes_de_salto(id).unwrap_or(0);
                    let mut lineas = vec![format!("¿Borrar el host «{nombre}»?")];
                    if dependientes > 0 {
                        lineas.push(format!(
                            "{dependientes} host(s) lo usan como salto y quedarán sin salto."
                        ));
                    }
                    self.dialogo = Some(Dialogo::Confirmar {
                        titulo: "BORRAR HOST".to_string(),
                        lineas,
                        peligro: true,
                        accion: AccionDialogo::BorrarHost(id),
                    });
                }
            }
            KeyCode::Char('g') => self.abrir_menu_grupo(),
            // Nueva sesión persistente en el host de la fila (Fase 16).
            KeyCode::Char('N') => match self.host_seleccionado() {
                Some(host) if host.tipo.es_ssh() => {
                    let host_id = host.id;
                    self.abrir_dialogo_nueva_sesion(Some(host_id));
                }
                Some(host) => self.mensaje(
                    format!(
                        "«{}» es un escritorio: no tiene sesiones persistentes",
                        host.nombre
                    ),
                    true,
                ),
                None => self.abrir_dialogo_nueva_sesion(None),
            },
            KeyCode::Char('?') => self.ayuda = true,
            KeyCode::Char('I') => self.importar_ssh_config(),
            KeyCode::Char('E') => self.exportar(true, false),
            KeyCode::Char('q') => self.intentar_salir(),
            _ => {}
        }
    }

    fn intentar_salir(&mut self) {
        // Las sesiones sobreviven a la ventana: salir no cierra nada.
        let vivas = self
            .pestanas
            .iter()
            .filter(|pestaña| pestaña.viva())
            .count();
        if vivas > 0 {
            self.aviso_al_salir =
                Some(format!("{vivas} sesión(es) siguen abiertas en el servidor"));
        }
        self.salir = true;
    }

    // ------------------------------------------------------------------ conexión

    /// Pide al servidor una sesión nueva al host (↵ en Hosts y Flota,
    /// paleta, magi conectar); siempre abre una nueva. En un escritorio abre
    /// su pestaña y el visor (Fase 12).
    fn conectar(&mut self, host_id: i64) {
        let tipo = self
            .hosts
            .iter()
            .find(|host| host.id == host_id)
            .map(|host| host.tipo);
        match tipo {
            Some(tipo) if tipo.es_escritorio() => self.abrir_escritorio(host_id),
            Some(_) => {
                let comandos = self.comandos_al_conectar(host_id);
                self.abrir_sesion_con(host_id, comandos);
            }
            None => self.mensaje("no hay host seleccionado", true),
        }
    }

    /// Pide una pestaña al host con sus comandos iniciales (snippet al
    /// conectar, «abrir en pestaña»); devuelve si se pidió.
    fn abrir_sesion_con(
        &mut self,
        host_id: i64,
        comandos_iniciales: Vec<protocolo::ComandoInicial>,
    ) -> bool {
        self.abrir_sesion_con_opciones(host_id, comandos_iniciales, None, true)
    }

    /// Igual, con la orden de la Fase 13 (pestañas con orden) y pudiendo
    /// abrirla en segundo plano (sin pasar a Sesión).
    fn abrir_sesion_con_orden(
        &mut self,
        host_id: i64,
        comandos_iniciales: Vec<protocolo::ComandoInicial>,
        orden: Option<magi_nucleo::servicios::OrdenPestana>,
        activar: bool,
    ) -> bool {
        self.abrir_sesion_con_opciones(host_id, comandos_iniciales, orden, activar)
    }

    fn abrir_sesion_con_opciones(
        &mut self,
        host_id: i64,
        comandos_iniciales: Vec<protocolo::ComandoInicial>,
        orden: Option<magi_nucleo::servicios::OrdenPestana>,
        activar: bool,
    ) -> bool {
        if let Some(motivo) = self.motivo_servidor_incompatible() {
            self.mensaje(motivo, true);
            return false;
        }
        if self.servidor_caido {
            self.mensaje("el servidor de sesiones ha caído; relánzalo primero", true);
            return false;
        }
        if activar && self.aperturas_pendientes.contains(&host_id) {
            self.mensaje("ya hay una conexión en curso con ese host", true);
            return false;
        }
        let (cols, filas) = self.tamano_pty_inicial();
        self.servidor
            .enviar(protocolo::MensajeCliente::AbrirSesion {
                host_id,
                cols,
                filas,
                comandos_iniciales,
                orden,
                tmux: None,
            });
        if activar {
            self.aperturas_pendientes.insert(host_id);
        }
        if activar {
            let nombre = self
                .hosts
                .iter()
                .find(|host| host.id == host_id)
                .map(|host| host.nombre.clone())
                .unwrap_or_default();
            self.mensaje(format!("conectando con «{nombre}»…"), false);
        }
        self.sucio = true;
        true
    }

    fn iniciar_conexion(&mut self, host: Host, solo_prueba: bool) {
        let todos_los_hosts: HashMap<i64, Host> = self
            .hosts
            .iter()
            .cloned()
            .map(|host| (host.id, host))
            .collect();
        let (cols, filas) = if solo_prueba {
            (80, 24)
        } else {
            self.tamano_pty()
        };
        let usuario_local = usuario_local();
        let plan = PlanConexion {
            host: host.clone(),
            todos_los_hosts,
            known_hosts: self.rutas.fichero_known_hosts(),
            dir_ssh: self.rutas.dir_ssh(),
            hogar: self.rutas.hogar.clone(),
            usuario_local,
            solo_prueba,
            cols,
            filas,
            registro: self.registro_sesiones.clone(),
            llavero: self.llavero.clone(),
        };
        let comandos = conexion::lanzar(&self.runtime, plan, self.eventos_tx.clone());
        self.comandos_sesion = Some(comandos);
        self.host_conectando = Some(host.id);
        if !solo_prueba {
            self.mensaje(format!("conectando con «{}»…", host.nombre), false);
        }
        self.sucio = true;
    }

    /// Eventos de la conexión efímera del cliente (solo la prueba de la
    /// ficha y el sondeo); las sesiones vivas van por el servidor.
    fn evento_conexion(&mut self, evento: EventoConexion) {
        match evento {
            EventoConexion::Estado {
                host_id: _,
                estado: _,
            } => {}
            EventoConexion::HuellaDesconocida {
                host,
                tipo,
                huella,
                responder,
            } => {
                self.dialogo = Some(Dialogo::HuellaDesconocida {
                    host,
                    tipo,
                    huella,
                    responder,
                });
            }
            EventoConexion::HuellaCambiada {
                host,
                tipo,
                anterior,
                nueva,
                responder,
            } => {
                self.dialogo = Some(Dialogo::HuellaCambiada {
                    host,
                    tipo,
                    anterior,
                    nueva,
                    campo: CampoTexto::default(),
                    responder,
                });
            }
            EventoConexion::PideFrase {
                host,
                intento,
                responder,
            } => {
                self.dialogo = Some(Dialogo::Frase {
                    host,
                    intento,
                    campo: CampoTexto::default(),
                    responder,
                });
            }
            EventoConexion::PideContrasena {
                host,
                intento,
                recordar_por_defecto,
                responder,
            } => {
                self.dialogo = Some(Dialogo::Contrasena {
                    host,
                    intento,
                    campo: CampoTexto::default(),
                    recordar: recordar_por_defecto && self.llavero.disponible(),
                    foco_casilla: false,
                    responder,
                });
            }
            // Solo lo emiten las conexiones automáticas del servidor; una
            // conexión de la TUI nunca lo pide. Por si acaso, «no la tengo».
            EventoConexion::PideContrasenaLlavero { responder, .. } => {
                let _ = responder.send(None);
            }
            EventoConexion::ContrasenaGuardada {
                host_id,
                ok,
                motivo,
            } => {
                if ok {
                    if host_id != 0 {
                        if let Err(error) = self
                            .almacen
                            .marcar_identidad_ref(host_id, &IdentidadRef::ContrasenaLlavero)
                        {
                            warn!("no se pudo marcar la identidad de llavero: {error}");
                        } else if let Err(error) = self.recargar_inventario() {
                            warn!("no se pudo recargar el inventario: {error}");
                        }
                    }
                    self.mensaje("contraseña guardada en el llavero del sistema", false);
                } else {
                    let motivo = motivo.unwrap_or_else(|| "error del llavero".to_string());
                    self.mensaje(format!("no se pudo guardar la contraseña: {motivo}"), true);
                }
            }
            EventoConexion::HuellaRegistrada {
                host_id,
                anterior,
                nueva,
            } => {
                let (tipo, detalle) = match anterior {
                    Some(anterior) => (
                        crate::registro::HUELLA_SUSTITUIDA,
                        format!("anterior {anterior} · nueva {nueva}"),
                    ),
                    None => (
                        crate::registro::HUELLA_ACEPTADA,
                        format!("huella nueva {nueva}"),
                    ),
                };
                self.anotar(
                    tipo,
                    (host_id != 0).then_some(host_id),
                    None,
                    &detalle,
                    crate::modelo::ResultadoRegistro::Ok,
                );
            }
            EventoConexion::Abierta { .. } => {}
            EventoConexion::Pantalla => {}
            EventoConexion::PruebaOk {
                host_id,
                identidad,
                huella,
            } => {
                if host_id != 0 {
                    let _ = self.almacen.marcar_estado(host_id, Some(UltimoEstado::Ok));
                    self.destello = Some((host_id, Instant::now()));
                }
                self.host_conectando = None;
                self.comandos_sesion = None;
                self.marcar_ultimo_uso(huella.as_deref());
                let _ = self.recargar_inventario();
                self.mensaje(format!("conexión correcta · {identidad}"), false);
            }
            EventoConexion::Cerrada { host_id, motivo: _ } => {
                self.host_conectando = None;
                self.comandos_sesion = None;
                let _ = self.recargar_inventario();
                let _ = host_id;
            }
            EventoConexion::Error { host_id, motivo } => {
                if host_id != 0 {
                    let _ = self
                        .almacen
                        .marcar_estado(host_id, Some(UltimoEstado::Error));
                    self.destello = Some((host_id, Instant::now()));
                }
                self.comandos_sesion = None;
                self.host_conectando = None;
                self.anotar(
                    crate::registro::CONEXION_FALLIDA,
                    (host_id != 0).then_some(host_id),
                    None,
                    &motivo,
                    crate::modelo::ResultadoRegistro::Error,
                );
                self.mensaje(motivo, true);
            }
            EventoConexion::Cancelada { .. } => {
                self.comandos_sesion = None;
                self.host_conectando = None;
                self.mensaje("conexión cancelada", false);
            }
        }
    }

    /// Id de la sesión de terminal de la pestaña activa, si la hay (None en
    /// una pestaña de escritorio: su canal lo custodia el servidor).
    pub fn pestana_activa_id(&self) -> Option<u32> {
        self.pestana_activa
            .and_then(|indice| self.pestanas.get(indice))
            .filter(|pestaña| pestaña.escritorio_id.is_none())
            .map(|pestaña| pestaña.sesion_id)
    }

    /// Los datos han llegado y la pestaña ya no está sin ver.
    pub fn limpiar_actividad(&mut self, sesion_id: u32) {
        if let Some(pestaña) = self
            .pestanas
            .iter_mut()
            .find(|pestaña| pestaña.sesion_id == sesion_id)
        {
            // Al verla se limpian también la marca de actividad y el aviso.
            pestaña.actividad_no_vista = false;
            // Se recuerda la hora del aviso visto: el servidor lo conserva
            // hasta que una ventana enfoca la pestaña y la difusión siguiente
            // lo traería de vuelta (`reconciliar_sesiones`).
            if let Some(aviso) = pestaña.aviso.take() {
                self.avisos_vistos.insert(sesion_id, aviso.hora);
            }
        }
    }

    /// Adjunta todos los paneles visibles: es lo que hace que el servidor
    /// mande los datos de cada pestaña a la vista.
    fn adjuntar_pestaña_activa(&mut self) {
        if self.vista == Vista::Sesion {
            self.sincronizar_paneles();
        }
        self.adjuntar_paneles();
    }

    fn desadjuntar_pestaña_activa(&mut self) {
        self.desadjuntar_paneles();
    }

    /// Activa la pestaña por posición de pestaña (1..=9) de la lista.
    fn ir_a_pestaña(&mut self, numero: usize) {
        if self.pestanas.is_empty() {
            return;
        }
        let indice = numero.saturating_sub(1).min(self.pestanas.len() - 1);
        self.activar_pestaña(indice);
    }

    fn activar_pestaña(&mut self, indice: usize) {
        if indice >= self.pestanas.len() {
            return;
        }
        let clave = paneles::ClavePestana::de(&self.pestanas[indice]);
        self.pestana_activa = Some(indice);
        self.paneles.poner(clave);
        if self.vista == Vista::Sesion {
            self.tras_cambiar_paneles();
            if let Some(sesion_id) = self.pestana_activa_id() {
                self.limpiar_actividad(sesion_id);
            }
        } else if self.vista == Vista::Sesiones {
            self.seleccion_sesiones = indice;
        }
        self.sucio = true;
    }

    /// Pestaña siguiente (1) o anterior (-1), con vuelta circular.
    fn navegar_pestañas(&mut self, direccion: i32) {
        if self.pestanas.is_empty() {
            return;
        }
        let total = self.pestanas.len();
        let actual = self.pestana_activa.unwrap_or(0) as i32;
        let destino = (actual + direccion).rem_euclid(total as i32) as usize;
        self.activar_pestaña(destino);
    }

    fn cerrar_pestaña_activa(&mut self) {
        if let Some(sesion_id) = self.pestana_activa_id() {
            self.servidor
                .enviar(protocolo::MensajeCliente::Cerrar { sesion_id });
        }
    }

    /// Reconecta una sesión caída (pestaña o lista). `r` de Sesiones, la
    /// entrada «reconectar» de la paleta y `prefijo r` pasan por aquí.
    ///
    /// Una pestaña **soltada** no está caída: otro equipo tiene su sesión y
    /// volver se la quita. Con `↵` en la propia pestaña el usuario lo ve en el
    /// recuadro SOLTADA antes de pulsar; aquí no, así que se pregunta con lo
    /// mismo que dice ese recuadro (D370, R164) y solo `↵` o `s` vuelven.
    fn reconectar_sesion(&mut self, sesion_id: u32) {
        let soltada = self
            .pestanas
            .iter()
            .find(|pestana| pestana.escritorio_id.is_none() && pestana.sesion_id == sesion_id)
            .and_then(|pestana| {
                let soltada = pestana.soltada()?;
                let nombre = pestana.tmux.as_ref().map(|tmux| tmux.nombre.clone())?;
                Some((
                    nombre,
                    pestana.host_nombre.clone(),
                    soltada.por_equipo.clone(),
                ))
            });
        if let Some((nombre, host, por_equipo)) = soltada {
            let quien = por_equipo.as_deref().unwrap_or("otro equipo");
            self.dialogo = Some(Dialogo::Confirmar {
                titulo: "VOLVER A LA SESIÓN".to_string(),
                lineas: vec![
                    format!("La sesión «{nombre}» de {host} la usa ahora {quien}."),
                    "Volver se la quita: allí se suelta y esta pestaña la recupera.".to_string(),
                ],
                peligro: false,
                accion: AccionDialogo::VolverASesion { sesion_id },
            });
            self.sucio = true;
            return;
        }
        self.servidor.enviar(protocolo::MensajeCliente::Reconectar {
            sesion_id,
            compartir: false,
        });
        self.mensaje("reconectando…", false);
    }

    /// Mensajes del servidor de sesiones que no resuelve la tarea de lectura.
    fn evento_servidor(&mut self, mensaje: protocolo::MensajeServidor) {
        // Las aprobaciones de agente (Fase 18) van las primeras: sus
        // `SudoComprobado` y `Error` llevan ids propios, y Servicios consume todos
        // los `SudoComprobado`; y la lista de peticiones la mira antes de que la
        // vista la consuma.
        if self.evento_aprobacion_agente(&mensaje) {
            return;
        }
        if self.evento_servicios(&mensaje) {
            return;
        }
        // Los agentes de IA (Fase 18): las peticiones y la actividad, y lo que
        // piden la vista y los diálogos de aprobación.
        if self.evento_agentes(&mensaje) {
            return;
        }
        // Las sesiones persistentes van antes que el terminal: la terminación de
        // una sesión pedida desde su lista y los errores de sus peticiones son
        // suyos; los demás mensajes pasan de largo.
        if self.evento_persistentes(&mensaje) {
            return;
        }
        if self.evento_terminal(&mensaje) {
            return;
        }
        match mensaje {
            protocolo::MensajeServidor::Sesiones { lista } => {
                self.reconciliar_sesiones(lista);
            }
            protocolo::MensajeServidor::Estado {
                sesion_id,
                estado,
                motivo,
            } => self.estado_de_sesion(sesion_id, estado, motivo),
            protocolo::MensajeServidor::Redimensionada {
                sesion_id,
                cols,
                filas,
                ventana_minima,
            } => {
                if let Some(pestaña) = self
                    .pestanas
                    .iter_mut()
                    .find(|pestaña| pestaña.sesion_id == sesion_id)
                {
                    crate::cliente::pantallas::redimensionar(&pestaña.pantalla, filas, cols);
                    pestaña.cols_remoto = cols;
                    pestaña.filas_remoto = filas;
                    pestaña.ventana_minima = ventana_minima;
                }
            }
            protocolo::MensajeServidor::HuellaDesconocida {
                sesion_id,
                host,
                tipo_clave: tipo,
                huella,
            } => {
                self.mostrar_dialogo_servidor(Dialogo::HuellaServidor {
                    sesion_id,
                    host,
                    tipo,
                    huella,
                });
            }
            protocolo::MensajeServidor::HuellaCambiada {
                sesion_id,
                host,
                tipo_clave: tipo,
                anterior,
                nueva,
            } => {
                self.mostrar_dialogo_servidor(Dialogo::HuellaCambiadaServidor {
                    sesion_id,
                    host,
                    tipo,
                    anterior,
                    nueva,
                    campo: CampoTexto::default(),
                });
            }
            protocolo::MensajeServidor::PideFrase {
                sesion_id,
                host,
                intento,
            } => {
                self.mostrar_dialogo_servidor(Dialogo::FraseServidor {
                    sesion_id,
                    host,
                    intento,
                    campo: CampoTexto::default(),
                });
            }
            protocolo::MensajeServidor::PideContrasena {
                sesion_id,
                host,
                intento,
                recordar_por_defecto,
            } => {
                // El llavero lo resuelve este cliente: si el host usa
                // contraseña guardada, se intenta primero sin diálogo. Con el
                // llavero de fichero cerrado, antes se pide la frase
                // (Fase 17).
                self.pedir_contrasena_interactiva(sesion_id, host, intento, recordar_por_defecto);
            }
            protocolo::MensajeServidor::Bienvenida {
                pid,
                cliente_id,
                sesiones,
                tuneles,
                ejecuciones,
                acciones_servicio,
                ..
            } => {
                self.actualizar_ejecuciones(ejecuciones);
                self.servicios.acciones = acciones_servicio;
                self.servidor_pid = Some(pid);
                self.cliente_id = Some(cliente_id);
                self.servidor_desde = Some(Instant::now());
                if self.servidor_incompatible.is_some() {
                    self.servidor_incompatible = None;
                }
                // Al abrir una ventana nueva, las sesiones que ya custodia el
                // servidor aparecen como pestañas; pero ninguna debe robar la
                // activación de una apertura en curso.
                let pendientes = std::mem::take(&mut self.aperturas_pendientes);
                // Lo que ya había al conectar no lo creó esta ventana ante sus
                // ojos: sin `creada` no se guarda ninguna ficha de host marcado
                // (la guarda la ventana que vio abrirse la pestaña, D369).
                let sesiones = sesiones
                    .into_iter()
                    .map(|mut info| {
                        if let Some(tmux) = info.tmux.as_mut() {
                            tmux.creada = None;
                        }
                        info
                    })
                    .collect();
                self.reconciliar_sesiones(sesiones);
                self.aperturas_pendientes = pendientes;
                self.actualizar_tuneles(tuneles);
            }
            protocolo::MensajeServidor::Error {
                mensaje,
                peticion_id,
            } => {
                // Una operación de túnel con respuesta pendiente no es un
                // error de la vista Archivos.
                if let Some(peticion_id) = peticion_id {
                    if peticion_id >= RANGO_TERMINAL
                        && self.resolver_error_terminal(peticion_id, &mensaje)
                    {
                        return;
                    }
                    if self
                        .respuesta_archivos(peticion_id, RespuestaArchivos::Error(mensaje.clone()))
                    {
                        return;
                    }
                    if let Some(peticion) = self.peticiones_tunel.remove(&peticion_id) {
                        self.mensaje(format!("{}: {mensaje}", peticion.etiqueta()), true);
                        return;
                    }
                    // Las de escritorios llevan su propio rango (Fase 12).
                    if self.resolver_error_escritorio(peticion_id, &mensaje) {
                        return;
                    }
                    if peticion_id >= protocolo::RANGO_ESCRITORIOS {
                        // Petición de escritorio que já no está en vuelo (por
                        // ejemplo, una apertura cancelada): solo el aviso.
                        self.mensaje(format!("escritorio: {mensaje}"), true);
                        return;
                    }
                    // Tampoco lo es una ejecución de snippets (su rango).
                    if self.error_de_ejecucion(peticion_id, &mensaje) {
                        return;
                    }
                }
                self.error_de_archivos(mensaje, peticion_id);
            }
            // ------------------------------------------------ escritorios (F12)
            protocolo::MensajeServidor::Escritorios { lista } => {
                self.evento_escritorios(lista);
            }
            protocolo::MensajeServidor::EscritorioAbierto {
                peticion_id,
                escritorio_id,
                enlace,
            } => {
                self.escritorio_abierto(peticion_id, escritorio_id, enlace);
            }
            protocolo::MensajeServidor::Enlace {
                peticion_id,
                escritorio_id,
                enlace,
            } => {
                self.enlace_escritorio(peticion_id, escritorio_id, enlace);
            }
            protocolo::MensajeServidor::PideHuellaEscritorio {
                peticion_id,
                escritorio_id,
                host_id,
                host_nombre,
                datos,
            } => {
                self.pedir_huella_escritorio(
                    peticion_id,
                    escritorio_id,
                    host_id,
                    host_nombre,
                    datos,
                );
            }
            protocolo::MensajeServidor::PideCredenciales {
                peticion_id,
                escritorio_id,
                host_nombre,
                peticion,
            } => {
                self.pedir_credenciales_escritorio(
                    peticion_id,
                    escritorio_id,
                    host_nombre,
                    peticion,
                );
            }
            protocolo::MensajeServidor::VersionIncompatible { .. } => {}
            protocolo::MensajeServidor::PideLlavero {
                sesion_id,
                host,
                usuario,
            } => {
                self.responder_con_llavero(sesion_id, host, usuario);
            }
            // Con `peticion_id` es de una comprobación (lo recoge quien espera).
            protocolo::MensajeServidor::SftpAbierto {
                host_id,
                dir_inicio,
                peticion_id: None,
                usuario_conexion,
                uid_conexion,
            } => {
                self.sftp_abierto(host_id, dir_inicio, usuario_conexion, uid_conexion);
            }
            protocolo::MensajeServidor::SftpAbierto { .. } => {}
            protocolo::MensajeServidor::DirListado {
                host_id,
                ruta,
                entradas,
                peticion_id,
            } => {
                self.dir_listado(host_id, ruta, entradas, peticion_id);
            }
            protocolo::MensajeServidor::Transferencias { lista } => {
                // Ediciones y sincronizaciones viven fuera de la vista: miran
                // la cola aunque Archivos esté cerrada.
                self.cola_de_ediciones(&lista);
                self.cola_de_sincronizaciones(&lista);
                self.actualizar_cola(lista);
            }
            protocolo::MensajeServidor::Tuneles { lista } => {
                self.actualizar_tuneles(lista);
            }
            protocolo::MensajeServidor::Hecho {
                peticion_id,
                detalle,
            } => {
                if self.respuesta_archivos(peticion_id, RespuestaArchivos::Hecho(detalle)) {
                    return;
                }
                // Las peticiones de túnel se resuelven aquí; el resto son de
                // la vista Archivos.
                if self.peticiones_tunel.remove(&peticion_id).is_none()
                    && !self.hecho_de_ejecucion(peticion_id)
                {
                    self.hecho_de_archivos(peticion_id);
                }
            }
            protocolo::MensajeServidor::Stat {
                peticion_id,
                entrada,
            } => {
                self.respuesta_archivos(peticion_id, RespuestaArchivos::Stat(entrada));
            }
            protocolo::MensajeServidor::Arbol {
                peticion_id,
                entradas,
                magiignore,
                excluidos,
                fin,
            } => {
                self.respuesta_archivos(
                    peticion_id,
                    RespuestaArchivos::Arbol {
                        entradas,
                        magiignore,
                        excluidos,
                        fin,
                    },
                );
            }
            protocolo::MensajeServidor::RutaTemporal { ruta, peticion_id }
                if self.peticiones_archivos.contains_key(&peticion_id) =>
            {
                self.respuesta_archivos(peticion_id, RespuestaArchivos::RutaTemporal(ruta));
            }
            protocolo::MensajeServidor::RutaTemporal { ruta, peticion_id } => {
                let es_lo_que_esperaba = self
                    .archivos
                    .as_mut()
                    .map(|estado| {
                        matches!(
                            estado.resolver_peticion(peticion_id),
                            Some(crate::archivos::Peticion::VerRemoto(_))
                        )
                    })
                    .unwrap_or(false);
                if let Some(estado) = &mut self.archivos {
                    estado.viendo = None;
                }
                // Si ya no se está en Archivos o la petición se quedó atrás
                // (cambio de host), el visor no se abre y el temporal no se
                // queda tirado en el servidor.
                if !es_lo_que_esperaba || self.vista != Vista::Archivos {
                    self.servidor
                        .enviar(protocolo::MensajeCliente::BorrarTemporal { ruta });
                    return;
                }
                self.peticion_pager = Some(crate::visor::Peticion::temporal(&ruta));
            }
            protocolo::MensajeServidor::Ejecuciones { lista } => {
                self.actualizar_ejecuciones(lista);
            }
            protocolo::MensajeServidor::Salida {
                ejecucion_id,
                host_id,
                stdout,
                stderr,
                truncada,
            } => {
                self.salida_recibida(ejecucion_id, host_id, stdout.0, stderr.0, truncada);
            }
            // ------------------------------------------------ servicios (F13)
            // La pista de la vista implementa estos mensajes en
            // `evento_servicios`; de momento se descartan.
            protocolo::MensajeServidor::Servicios { .. }
            | protocolo::MensajeServidor::Consumo { .. }
            | protocolo::MensajeServidor::Detalle { .. }
            | protocolo::MensajeServidor::SudoComprobado { .. }
            | protocolo::MensajeServidor::AccionServicioHecha { .. }
            | protocolo::MensajeServidor::AccionesServicio { .. }
            | protocolo::MensajeServidor::LineasLog { .. }
            | protocolo::MensajeServidor::FinLog { .. } => {}
            protocolo::MensajeServidor::Ejecutado { .. }
            | protocolo::MensajeServidor::SinSesion { .. }
            | protocolo::MensajeServidor::PantallaCompleta { .. }
            | protocolo::MensajeServidor::Datos { .. } => {}
            // Las sesiones persistentes las resuelve `evento_persistentes`.
            protocolo::MensajeServidor::SesionesPersistentes { .. }
            | protocolo::MensajeServidor::VistaPrevia { .. }
            | protocolo::MensajeServidor::TmuxRenombrada { .. } => {}
            // `SesionesTmux` responde a `ListarTmux`, que el cliente ya no manda
            // (Fase 16: sondea con `ConsultarSesionesPersistentes`); el protocolo
            // lo conserva y aquí se ignora.
            protocolo::MensajeServidor::SesionesTmux { .. } => {}
            // Los del terminal (F15) los resuelve `evento_terminal`.
            protocolo::MensajeServidor::AperturaTmuxFallida { .. }
            | protocolo::MensajeServidor::HistorialLote { .. }
            | protocolo::MensajeServidor::EscrituraVariosIniciada { .. }
            | protocolo::MensajeServidor::EscrituraVariosTerminada { .. }
            | protocolo::MensajeServidor::TunelTemporal { .. }
            | protocolo::MensajeServidor::TunelesTemporales { .. }
            | protocolo::MensajeServidor::TmuxTerminada { .. }
            | protocolo::MensajeServidor::Portapapeles { .. }
            | protocolo::MensajeServidor::PortapapelesPedido { .. } => {}
            // Los de los agentes de IA (Fase 18; los conectados, Fase 18b) los
            // resuelven `evento_agentes` y `evento_aprobacion_agente`; lo que no
            // reclama nadie (la respuesta de algo que ya no está en vuelo) se
            // descarta.
            // La vía libre (Fase 18b, v12) también: `LibrePreparado` va al MODO
            // PARA AGENTES que lo pidió, `LibreAceptada` y `SudoLibreOlvidado`
            // a la barra, y `LibreAgentes` queda en `agentes.libres` (MODOS en
            // rojo, la barra y el panel de la pestaña la leen de ahí).
            protocolo::MensajeServidor::MarcasSudo { lista } => {
                for marca in &lista {
                    self.servicios.olvidar_sudo(marca.host_id);
                }
                self.marcas_sudo = lista;
            }
            protocolo::MensajeServidor::PeticionesAgente { .. }
            | protocolo::MensajeServidor::ActividadAgentes { .. }
            | protocolo::MensajeServidor::AgentesConectados { .. }
            | protocolo::MensajeServidor::DetallePeticion { .. }
            | protocolo::MensajeServidor::PeticionAgenteResuelta { .. }
            | protocolo::MensajeServidor::SalidaAgente { .. }
            | protocolo::MensajeServidor::AgentesCortados { .. }
            | protocolo::MensajeServidor::LibrePreparado { .. }
            | protocolo::MensajeServidor::LibreAceptada { .. }
            | protocolo::MensajeServidor::LibreAgentes { .. }
            | protocolo::MensajeServidor::SudoLibreOlvidado { .. }
            | protocolo::MensajeServidor::RetencionesSudo { .. }
            | protocolo::MensajeServidor::AvisoRetencion { .. }
            | protocolo::MensajeServidor::RetencionLiberada { .. } => {}
            // El resumen de una vía libre que acaba: FIN DE LA VÍA LIBRE fuera
            // de la Sesión; en ella, espera y la barra lo dice (T164).
            protocolo::MensajeServidor::ResumenLibre(resumen) => {
                self.resumen_libre_recibido(&resumen);
            }
        }
    }

    /// Una conexión automática del servidor (una ejecución, una reconexión)
    /// pide la contraseña del llavero: se contesta sin diálogo, desde una tarea
    /// (el llavero puede tardar), con la contraseña o con `Cerrar` si no la hay.
    /// Con el llavero de fichero cerrado nunca hay diálogo (Fase 17): la barra
    /// lo dice y, si es una pestaña que se reconecta, no se contesta (un
    /// `Cerrar` la cerraría) y vence el plazo del servidor; si el usuario lo
    /// desbloquea antes, se contesta entonces (`llavero_abierto_ahora`).
    fn responder_con_llavero(&mut self, sesion_id: u32, host: String, usuario: String) {
        if self.automatica_con_llavero_cerrado(sesion_id, &host, &usuario) {
            return;
        }
        self.contestar_con_llavero(sesion_id, host, usuario);
    }

    /// La contestación de `PideLlavero` con el llavero abierto: la busca desde
    /// una tarea y responde con la contraseña o, si no la hay y no es una
    /// pestaña que se reconecta, con `Cerrar`.
    pub(crate) fn contestar_con_llavero(&mut self, sesion_id: u32, host: String, usuario: String) {
        let cerrar_si_no_hay = self.cerrar_si_no_hay_contrasena(sesion_id);
        let servidor = self.servidor.clone();
        let llavero = self.llavero.clone();
        self.runtime.spawn(async move {
            let encontrada = tokio::task::spawn_blocking(move || {
                llavero.recuperar_contrasena(&host, &usuario).ok().flatten()
            })
            .await
            .ok()
            .flatten();
            match encontrada {
                Some(contrasena) => servidor.enviar(protocolo::MensajeCliente::Contrasena {
                    sesion_id,
                    contrasena: protocolo::Secreto::nuevo(contrasena.as_str()),
                    recordar: false,
                }),
                None if cerrar_si_no_hay => {
                    servidor.enviar(protocolo::MensajeCliente::Cerrar { sesion_id });
                }
                None => {}
            }
        });
    }

    /// Reconstruye las pestañas a partir de la lista difundida por el
    /// servidor, conservando pantallas, orden y la activa.
    fn reconciliar_sesiones(&mut self, lista: Vec<protocolo::InfoSesion>) {
        let vivos: HashSet<u32> = lista.iter().map(|info| info.id).collect();
        // Solo las terminales: las pestañas de escritorio las recompone
        // Escritorios{lista} (Fase 12).
        let desaparecidas: Vec<u32> = self
            .pestanas
            .iter()
            .filter(|pestaña| pestaña.escritorio_id.is_none())
            .filter(|pestaña| !vivos.contains(&pestaña.sesion_id))
            .map(|pestaña| pestaña.sesion_id)
            .collect();
        for sesion_id in desaparecidas {
            self.quitar_pestaña(sesion_id);
        }
        // Pestañas que acaban de enseñar una sesión persistente (Fase 16): la
        // ficha de un host marcado y la creación pendiente se resuelven al verla.
        let mut persistentes_nuevas: Vec<(i64, String, Option<bool>)> = Vec::new();
        for info in lista {
            // La pestaña que se está mirando ya ve sus avisos (como con los
            // datos, `Evento::Pantallas`).
            let viendo = self.vista == Vista::Sesion && self.pestana_activa_id() == Some(info.id);
            let persistente = info
                .tmux
                .as_ref()
                .filter(|tmux| tmux.servidor == protocolo::ServidorTmux::Magi)
                .map(|tmux| (info.host_id, tmux.nombre.clone(), tmux.creada));
            let mut aviso_del_servidor: Option<String> = None;
            if let Some(pestaña) = self
                .pestanas
                .iter_mut()
                .find(|pestaña| pestaña.sesion_id == info.id)
            {
                // Un aviso nuevo que llega a la pestaña que se mira mientras aún
                // se abre (o está caída) no sale del remoto, sino del servidor
                // («no tiene tmux: esta pestaña no es persistente»): se enseña
                // aunque se esté mirando, porque en pantalla no hay nada que lo
                // diga.
                if viendo
                    && (pestaña.estado != EstadoSesionRemota::Abierta
                        || info.estado != EstadoSesionRemota::Abierta)
                {
                    let visto = self.avisos_vistos.get(&info.id).copied();
                    if let Some(aviso) = &info.aviso {
                        if visto.is_none_or(|hora| aviso.hora > hora) {
                            aviso_del_servidor = Some(aviso.texto.clone());
                        }
                    }
                }
                let ya_persistente = pestaña.sesion_persistente().is_some();
                // Lo que cambia con la pestaña ya abierta lo difunde el
                // servidor en cada lista: nombre (`RenombrarSesion`), estado,
                // reconexión, título, aviso y la sesión de tmux (con la
                // pestaña soltada), y se copia aquí en cada una.
                pestaña.nombre = info.nombre;
                pestaña.estado = info.estado;
                pestaña.motivo = info.motivo;
                pestaña.identidad = info.identidad;
                pestaña.ventanas = info.ventanas;
                // El indicador local (◐ de esta ventana) no se borra con la
                // difusión: se limpia al entrar en la pestaña.
                pestaña.actividad_no_vista = pestaña.actividad_no_vista || info.actividad_no_vista;
                pestaña.abierta_en = info.abierta_en;
                pestaña.escritura_varios = info.escritura_varios;
                pestaña.reconexion = info.reconexion;
                pestaña.titulo = info.titulo;
                pestaña.tmux = info.tmux;
                if !ya_persistente {
                    persistentes_nuevas.extend(persistente);
                }
                let mut visto = self.avisos_vistos.get(&info.id).copied();
                conciliar_aviso(&mut pestaña.aviso, &mut visto, info.aviso, viendo);
                if let Some(hora) = visto {
                    self.avisos_vistos.insert(info.id, hora);
                }
            } else {
                persistentes_nuevas.extend(persistente);
                let pantalla = self.pantallas.crear(info.id, 24, 80);
                let activar = self.aperturas_pendientes.contains(&info.host_id);
                self.pestanas.push(PestanaUI {
                    sesion_id: info.id,
                    escritorio_id: None,
                    tipo: None,
                    nombre: info.nombre,
                    host_id: info.host_id,
                    host_nombre: info.host_nombre,
                    estado: info.estado,
                    motivo: info.motivo,
                    identidad: info.identidad,
                    pantalla,
                    actividad_no_vista: info.actividad_no_vista,
                    abierta_en: info.abierta_en,
                    ventanas: info.ventanas,
                    cols_remoto: 0,
                    filas_remoto: 0,
                    ventana_minima: None,
                    reconexion: info.reconexion.clone(),
                    titulo: info.titulo.clone(),
                    aviso: info.aviso.clone(),
                    tmux: info.tmux.clone(),
                    escritura_varios: info.escritura_varios,
                });
                self.aperturas_pendientes.remove(&info.host_id);
                self.rejilla_sesion_nueva(info.id, info.host_id);
                if activar {
                    // La sesión nueva pasa a ser la visible: la anterior deja
                    // de recibir datos.
                    if self.vista == Vista::Sesion {
                        self.desadjuntar_pestaña_activa();
                    }
                    self.pestana_activa = Some(self.pestanas.len() - 1);
                    self.vista_previa = Some(self.vista);
                    self.vista = Vista::Sesion;
                    self.adjuntar_pestaña_activa();
                    if let Some(sesion_id) = self.pestana_activa_id() {
                        self.limpiar_actividad(sesion_id);
                    }
                    let nombre = self
                        .pestanas
                        .last()
                        .map(|pestaña| pestaña.host_nombre.clone())
                        .unwrap_or_default();
                    self.mensaje(format!("sesión abierta con «{nombre}»"), false);
                }
            }
            if let Some(texto) = aviso_del_servidor {
                self.mensaje(texto, true);
            }
        }
        for (host_id, nombre, creada) in persistentes_nuevas {
            self.pestana_persistente_abierta(host_id, &nombre, creada);
        }
        if self.pestanas.is_empty() {
            self.pestana_activa = None;
        } else if self
            .pestana_activa
            .is_some_and(|indice| indice >= self.pestanas.len())
        {
            self.pestana_activa = Some(self.pestanas.len() - 1);
        }
        // Contraseñas a guardar cuando la sesión quedó abierta.
        let abiertas: Vec<u32> = self
            .pestanas
            .iter()
            .filter(|pestaña| pestaña.estado == EstadoSesionRemota::Abierta)
            .map(|pestaña| pestaña.sesion_id)
            .collect();
        for sesion_id in abiertas {
            if let Some((contrasena, recordar)) = self.contrasenas_pendientes.remove(&sesion_id) {
                if recordar {
                    self.guardar_contrasena_pendiente(sesion_id, contrasena);
                }
            }
        }
        self.revisar_pestanas_snippet();
        self.purgar_dialogos_sin_sesion();
        self.normalizar_motivos_llavero();
        self.sucio = true;
    }

    /// Una pregunta del servidor (huella, frase, contraseña) no pisa el
    /// diálogo abierto: lo aparta a la pila y vuelve cuando esta se cierre.
    fn mostrar_dialogo_servidor(&mut self, dialogo: Dialogo) {
        if let Some(abierto) = self.dialogo.take() {
            self.pila_dialogos.push(abierto);
        }
        self.dialogo = Some(dialogo);
    }

    /// Tras cerrar un diálogo, vuelve el que se apartó (el más reciente).
    fn restaurar_dialogo_apilado(&mut self) {
        if self.dialogo.is_none() {
            self.dialogo = self.pila_dialogos.pop();
            // La fila de teclas del primer arranque empieza a ignorar `↵`
            // desde que sale de debajo de otro diálogo (Fase 17).
            if let Some(Dialogo::TeclasTermux(dialogo)) = self.dialogo.as_mut() {
                dialogo.visto_en(Instant::now());
            }
            // El resumen de una vía libre, igual con `↵` y `r` (Fase 18b).
            self.fin_libre_visto_de_nuevo();
        }
    }

    /// Las preguntas apartadas de una sesión que ya no existe no se enseñan.
    fn purgar_dialogos_sin_sesion(&mut self) {
        let vivas: HashSet<u32> = self.pestanas.iter().map(|p| p.sesion_id).collect();
        self.pila_dialogos.retain(|dialogo| match dialogo {
            Dialogo::HuellaServidor { sesion_id, .. }
            | Dialogo::HuellaCambiadaServidor { sesion_id, .. }
            | Dialogo::FraseServidor { sesion_id, .. }
            | Dialogo::ContrasenaServidor { sesion_id, .. } => vivas.contains(sesion_id),
            _ => true,
        });
    }

    /// Tras abrir con «recordar»: guarda en el llavero y marca la identidad.
    fn guardar_contrasena_pendiente(&mut self, sesion_id: u32, contrasena: protocolo::Secreto) {
        let Some((host_id, host)) = self
            .pestanas
            .iter()
            .find(|pestaña| pestaña.sesion_id == sesion_id)
            .map(|pestaña| (pestaña.host_id, pestaña.host_nombre.clone()))
        else {
            return;
        };
        let usuario = self
            .hosts
            .iter()
            .find(|ficha| ficha.id == host_id)
            .and_then(|ficha| ficha.usuario.clone())
            .unwrap_or_else(usuario_local);
        // El llavero de fichero reescribe el fichero con scrypt: en un hilo,
        // con el resultado por `Evento::Llavero` (Fase 17).
        if self.guardar_contrasena_en_segundo_plano(
            host_id,
            host.clone(),
            usuario.clone(),
            &contrasena,
        ) {
            return;
        }
        match self
            .llavero
            .guardar_contrasena(&host, &usuario, contrasena.como_str())
        {
            Ok(()) => {
                if let Err(error) = self
                    .almacen
                    .marcar_identidad_ref(host_id, &IdentidadRef::ContrasenaLlavero)
                {
                    warn!("no se pudo marcar la identidad de llavero: {error}");
                }
                self.mensaje("contraseña guardada en el llavero del sistema", false);
            }
            Err(error) => self.mensaje(format!("no se pudo guardar la contraseña: {error}"), true),
        }
    }

    /// Quita la pestaña de una sesión que ya no existe, deja el foco en la
    /// anterior (re-adjuntándola al servidor) y, si era la última, sale de la
    /// vista Sesión: nunca se queda una vista Sesión sin pestaña que pintar.
    fn quitar_pestaña(&mut self, sesion_id: u32) {
        self.pantallas.quitar(sesion_id);
        self.avisos_vistos.remove(&sesion_id);
        let Some(indice) = self
            .pestanas
            .iter()
            .position(|pestaña| pestaña.sesion_id == sesion_id)
        else {
            return;
        };
        let activa = self.pestana_activa_id();
        self.pestanas.remove(indice);
        if self.seleccion_sesiones >= self.pestanas.len() {
            self.seleccion_sesiones = self.pestanas.len().saturating_sub(1);
        }
        if self.pestanas.is_empty() {
            self.pestana_activa = None;
            if self.vista == Vista::Sesion {
                self.volver_tras_cierre();
                self.mensaje("sesión cerrada", false);
            }
            return;
        }
        if activa == Some(sesion_id) {
            // El foco pasa a la anterior (o al principio si era la primera).
            self.pestana_activa = Some(indice.saturating_sub(1).min(self.pestanas.len() - 1));
            if self.vista == Vista::Sesion {
                self.adjuntar_pestaña_activa();
            }
        } else if let Some(activa) = activa {
            // La activa sigue viva: su índice pudo desplazarse.
            self.pestana_activa = self
                .pestanas
                .iter()
                .position(|pestaña| pestaña.sesion_id == activa);
        }
    }

    /// Vuelve a la vista desde la que se entró en Sesión (o a la lista) cuando
    /// la última pestaña desaparece.
    fn volver_tras_cierre(&mut self) {
        let destino = self.vista_previa.unwrap_or(Vista::Sesiones);
        self.vista = if destino == Vista::Sesion {
            Vista::Sesiones
        } else {
            destino
        };
    }

    /// Estado difundido de una sesión (abriendo, caída, cierre).
    fn estado_de_sesion(
        &mut self,
        sesion_id: u32,
        estado: EstadoSesionRemota,
        motivo: Option<String>,
    ) {
        match estado {
            EstadoSesionRemota::Cerrada => {
                if let Some(motivo) = motivo.filter(|motivo| !motivo.is_empty()) {
                    self.mensaje(motivo, true);
                }
                self.quitar_pestaña(sesion_id);
            }
            EstadoSesionRemota::Caida => {
                if let Some(pestaña) = self
                    .pestanas
                    .iter_mut()
                    .find(|pestaña| pestaña.sesion_id == sesion_id)
                {
                    pestaña.estado = EstadoSesionRemota::Caida;
                    pestaña.motivo = motivo;
                }
            }
            EstadoSesionRemota::Abierta => {
                if let Some(pestaña) = self
                    .pestanas
                    .iter_mut()
                    .find(|pestaña| pestaña.sesion_id == sesion_id)
                {
                    pestaña.estado = EstadoSesionRemota::Abierta;
                    pestaña.motivo = None;
                }
            }
            EstadoSesionRemota::Abriendo => {
                if let Some(pestaña) = self
                    .pestanas
                    .iter_mut()
                    .find(|pestaña| pestaña.sesion_id == sesion_id)
                {
                    pestaña.estado = EstadoSesionRemota::Abriendo;
                    pestaña.motivo = motivo;
                }
            }
        }
        // Con el llavero cerrado, el motivo de una pestaña caída lo dice así
        // (Fase 17): en un solo sitio, sin tocar el protocolo.
        self.normalizar_motivos_llavero();
        self.sucio = true;
    }

    /// EOF del socket sin `Adios`: el servidor ha caído.
    /// Registra una operación de Archivos de la Fase 8 y devuelve su
    /// `peticion_id` (rango propio, ver `RANGO_ARCHIVOS_APP`).
    pub(crate) fn nueva_peticion_archivos(&mut self, peticion: PeticionArchivos) -> u64 {
        self.siguiente_peticion_archivos += 1;
        let id = self.siguiente_peticion_archivos;
        self.peticiones_archivos.insert(id, peticion);
        id
    }

    /// Entrega una respuesta del servidor a la operación de Archivos que la
    /// espera. Devuelve `false` si no es de ninguna (la trata otro). La
    /// petición sale del mapa: quien espere más bloques (`Arbol`) la vuelve a
    /// meter con el mismo id.
    fn respuesta_archivos(&mut self, peticion_id: u64, respuesta: RespuestaArchivos) -> bool {
        let Some(peticion) = self.peticiones_archivos.remove(&peticion_id) else {
            return false;
        };
        match peticion {
            PeticionArchivos::Edicion(peticion) => {
                self.respuesta_edicion(peticion_id, peticion, respuesta)
            }
            PeticionArchivos::Permisos(peticion) => {
                self.respuesta_permisos(peticion_id, peticion, respuesta)
            }
            PeticionArchivos::Sincronizacion(peticion) => {
                self.respuesta_sincronizacion(peticion_id, peticion, respuesta)
            }
        }
        true
    }

    fn servidor_caido(&mut self) {
        self.servidor = cliente::Cliente::sin_servidor();
        self.servidor_caido = true;
        // Lo que el llavero guardaba para contestar al servidor (la contraseña
        // o las credenciales de una sesión o un escritorio) ya no tiene a quién
        // llegar: se cancela, incluido lo de los diálogos apilados.
        self.cancelar_continuaciones_del_servidor();
        self.sesiones_perdidas = self.pestanas.len();
        // Los túneles se van con el servidor: sin esto la vista seguiría
        // enseñándolos activos y los glifos de Hosts y Flota mentirían.
        self.tuneles_activos.clear();
        self.peticiones_tunel.clear();
        self.resultados_servidor_caido();
        // Ediciones y sincronizaciones: ninguna respuesta va a llegar.
        self.ediciones_servidor_caido();
        self.sincronizaciones_servidor_caido();
        self.peticiones_archivos.clear();
        // Servicios: los listados se conservan con su hora y se marcan
        // «desconectado»; ninguna respuesta de servicios va a llegar.
        self.servicios_desconectado();
        self.peticiones_servicio.clear();
        // Sesiones persistentes: su lista y lo que estaba en vuelo (Fase 16).
        self.persistentes_servidor_caido();
        // Agentes de IA (Fase 18): sus peticiones y su actividad eran del
        // servidor; la barra no puede seguir diciendo que hay peticiones.
        self.agentes_servidor_caido();
        // Las peticiones de escritorio en vuelo y sus enlaces ya no valen.
        self.peticiones_escritorio.clear();
        self.aperturas_escritorio.clear();
        self.enlace_visible = None;
        self.contrasenas_escritorio_pendientes.clear();
        // Las preguntas del servidor ya no tienen a quién contestar (también
        // las de escritorio: certificado y credenciales).
        self.pila_dialogos.retain(|dialogo| {
            !matches!(
                dialogo,
                Dialogo::HuellaServidor { .. }
                    | Dialogo::HuellaCambiadaServidor { .. }
                    | Dialogo::FraseServidor { .. }
                    | Dialogo::ContrasenaServidor { .. }
                    | Dialogo::Escritorio(_)
            )
        });
        self.anotar(
            crate::registro::SERVIDOR_CAIDO,
            None,
            None,
            "el servidor de sesiones ha caído",
            crate::modelo::ResultadoRegistro::Error,
        );
        // Un diálogo del llavero a la vista no se descarta: pasa a la pila con
        // lo que le queda por continuar (rotar, quitar, unir…).
        self.mostrar_sin_perder_el_llavero(Dialogo::ServidorCaido {
            perdidas: self.sesiones_perdidas,
        });
        self.sucio = true;
    }

    /// Respuesta al diálogo SERVIDOR CAÍDO: `s` relanza, `n` sigue sin sesiones.
    fn resolver_servidor_caido(&mut self, relanzar: bool) {
        self.pestanas.clear();
        self.avisos_vistos.clear();
        self.escritorios.clear();
        self.peticiones_escritorio.clear();
        self.aperturas_escritorio.clear();
        self.enlace_visible = None;
        self.contrasenas_escritorio_pendientes.clear();
        self.pestana_activa = None;
        if self.vista == Vista::Sesion {
            self.volver_tras_cierre();
        }
        // La marca de «sin servidor» se levanta cuando el relanzamiento cuaje,
        // no al contestar el diálogo: si no, las órdenes de túnel dejarían de
        // avisar de que no hay nadie al otro lado.
        if relanzar {
            let rutas = self.rutas.clone();
            let tx = self.eventos_tx.clone();
            self.runtime.spawn(async move {
                match cliente::conectar(&rutas, tx.clone()).await {
                    Ok(cliente) => {
                        let _ = tx.send(Evento::ServidorConectado(Ok(cliente)));
                    }
                    Err(fallo) => {
                        let _ = tx.send(Evento::ServidorConectado(Err(cliente::describe_fallo(
                            &fallo,
                        ))));
                    }
                }
            });
        } else {
            self.servidor_caido = false;
        }
        self.sucio = true;
    }

    /// Teclas del diálogo SERVIDOR DE SESIONES ANTERIOR (Fase 9, §6.2). El
    /// estado lleva fijado el rechazo desde que se abrió: no se relee nada al
    /// confirmar. Mientras sustituye se ignora el teclado.
    fn tecla_servidor_anterior(
        &mut self,
        estado: servidor_anterior::DialogoServidorAnterior,
        tecla: KeyEvent,
    ) {
        use servidor_anterior::DialogoServidorAnterior as Estado;
        match estado {
            Estado::Aviso(rechazo) => match tecla.code {
                KeyCode::Char('p') | KeyCode::Char('P') => {
                    self.dialogo = Some(Dialogo::ServidorAnterior(Estado::Confirmacion(rechazo)));
                }
                // Esc cierra el diálogo y deja la TUI sin sesiones: el
                // servidor anterior sigue ahí y la barra lo recuerda.
                KeyCode::Esc => self.dialogo = None,
                KeyCode::Char('q') | KeyCode::Char('Q') => self.intentar_salir(),
                _ => {
                    self.dialogo = Some(Dialogo::ServidorAnterior(Estado::Aviso(rechazo)));
                }
            },
            Estado::Confirmacion(rechazo) => match tecla.code {
                KeyCode::Char('s') | KeyCode::Char('S') | KeyCode::Enter => {
                    self.confirmar_sustitucion_servidor_anterior(rechazo);
                }
                KeyCode::Char('n') | KeyCode::Char('N') => {
                    self.dialogo = Some(Dialogo::ServidorAnterior(Estado::Aviso(rechazo)));
                }
                KeyCode::Esc => self.dialogo = None,
                KeyCode::Char('q') | KeyCode::Char('Q') => self.intentar_salir(),
                _ => {
                    self.dialogo = Some(Dialogo::ServidorAnterior(Estado::Confirmacion(rechazo)));
                }
            },
            // Sustituyendo: no se atiende ninguna tecla hasta que llegue el
            // resultado; el diálogo se queda como está.
            Estado::Sustituyendo(rechazo) => {
                self.dialogo = Some(Dialogo::ServidorAnterior(Estado::Sustituyendo(rechazo)));
            }
            Estado::Error {
                rechazo,
                motivo,
                anterior_parado,
            } => match tecla.code {
                KeyCode::Esc => self.dialogo = None,
                KeyCode::Char('q') | KeyCode::Char('Q') => self.intentar_salir(),
                _ => {
                    self.dialogo = Some(Dialogo::ServidorAnterior(Estado::Error {
                        rechazo,
                        motivo,
                        anterior_parado,
                    }));
                }
            },
        }
    }

    /// Datos de la bienvenida y reconexión, para la barra y la vista Sesiones.
    pub fn servidor_desde(&self) -> Option<Instant> {
        self.servidor_desde
    }

    // -------------------------------------------------------------------- ficha

    fn abrir_ficha(&mut self, host_id: Option<i64>) {
        let host = match host_id {
            Some(id) => match self.almacen.obtener_host(id) {
                Ok(host) => host,
                Err(error) => {
                    self.mensaje(error.to_string(), true);
                    return;
                }
            },
            None => {
                self.mensaje("no hay host seleccionado", true);
                return;
            }
        };
        // Sin saber qué verificaciones tiene el host no se abre: la ficha las
        // enseñaría desmarcadas y `^s` las borraría.
        let verificaciones = match self.almacen.verificaciones_de_host(host.id) {
            Ok(verificaciones) => verificaciones.map(|verificaciones| verificaciones.datos()),
            Err(error) => {
                self.mensaje(
                    format!("no se pudieron leer las verificaciones previas: {error}"),
                    true,
                );
                return;
            }
        };
        let mut ficha = self.construir_ficha(Some(&host), host.grupo_id, verificaciones);
        // La contraseña del llavero se mira aquí y no en cada pintado.
        if host.tipo.es_escritorio() && host.identidad_ref.usa_llavero() {
            ficha.contrasena_guardada = self.contrasena_guardada(&host);
        }
        self.ficha = Some(ficha);
        self.vista = Vista::Ficha;
        self.refrescar_identidades();
    }

    fn abrir_ficha_nueva(&mut self, grupo_id: Option<i64>) {
        self.ficha = Some(self.construir_ficha(None, grupo_id, None));
        self.vista = Vista::Ficha;
        self.refrescar_identidades();
    }

    fn construir_ficha(
        &self,
        host: Option<&Host>,
        grupo_id: Option<i64>,
        verificaciones: Option<crate::deliberacion::DatosVerificaciones>,
    ) -> Ficha {
        // La lista se relee: otra ventana puede haber tocado los snippets. Si
        // no se puede, vale la de la vista Snippets (solo da las opciones).
        let snippets = self
            .almacen
            .listar_snippets()
            .unwrap_or_else(|_| self.snippets.lista.clone());
        let mut ficha = Self::ficha_de(
            host,
            grupo_id,
            &self.grupos,
            &self.hosts,
            self.opciones_identidad(),
            &snippets,
            verificaciones,
        );
        // Las comprobaciones propias del host se leen al abrir la ficha.
        if let Some(host) = host.filter(|host| host.tipo.es_ssh()) {
            ficha.comprobaciones = self
                .almacen
                .comprobaciones_de_host(host.id)
                .unwrap_or_default();
        }
        ficha.etiqueta_equipo = self.etiqueta_equipo_para_ficha();
        ficha.sincronizacion_activa = self.config.sincronizacion.activa();
        // Los modos para agentes, para el bloque AGENTES.
        ficha.agentes = ficha_agentes::leer(&self.almacen);
        ficha
    }

    /// Etiqueta de este equipo con la que se nombran las sesiones persistentes
    /// automáticas (`<etiqueta>-1`…): la misma que calcula el servidor a
    /// partir del nombre del equipo de la sincronización o, sin él, el del
    /// sistema. La ficha la enseña en el bloque SESIONES.
    fn etiqueta_equipo_para_ficha(&self) -> String {
        let nombre = crate::almacen::equipos::este(self.almacen.conexion())
            .ok()
            .map(|equipo| equipo.nombre)
            .filter(|nombre| !nombre.trim().is_empty())
            .unwrap_or_else(crate::config::nombre_actual);
        magi_nucleo::terminal::tmux::etiqueta_equipo(&nombre)
    }

    /// La ficha de `host` (o una nueva en `grupo_id`) a partir de lo que la
    /// rodea, sin tocar la `App`. `verificaciones` es lo que hay en
    /// `VERIFICACIONES_HOST` (`None`: sin fila, ninguna).
    pub(crate) fn ficha_de(
        host: Option<&Host>,
        grupo_id: Option<i64>,
        grupos: &[Grupo],
        hosts: &[Host],
        opciones_identidad: Vec<Opcion>,
        snippets: &[crate::snippets::Snippet],
        verificaciones: Option<crate::deliberacion::DatosVerificaciones>,
    ) -> Ficha {
        let datos = host
            .map(|host| DatosHost {
                nombre: host.nombre.clone(),
                grupo_id: host.grupo_id,
                direccion: host.direccion.clone(),
                puerto: host.puerto,
                tipo: host.tipo,
                escritorio_dominio: host.escritorio_dominio.clone(),
                escritorio_opciones: host.escritorio_opciones.clone(),
                usuario: host.usuario.clone(),
                identidad_ref: host.identidad_ref.clone(),
                salto_host_id: host.salto_host_id,
                multiplexar: host.multiplexar,
                keepalive_seg: host.keepalive_seg,
                opciones_extra: host.opciones_extra.clone(),
                servicios: host.servicios.clone(),
                etiquetas: host.etiquetas.clone(),
            })
            .unwrap_or_else(|| DatosHost {
                grupo_id,
                ..DatosHost::default()
            });
        let mut grupo = Desplegable::nuevo(opciones_grupo(grupos));
        grupo.seleccionar_valor(&match datos.grupo_id {
            Some(id) => ValorOpcion::Grupo(id),
            None => ValorOpcion::Ninguno,
        });
        let mut identidad = Desplegable::nuevo(opciones_identidad);
        identidad.seleccionar_valor(&ValorOpcion::Identidad(datos.identidad_ref.clone()));
        if !identidad
            .opciones
            .iter()
            .any(|opcion| opcion.valor == ValorOpcion::Identidad(datos.identidad_ref.clone()))
        {
            identidad.opciones.insert(
                1,
                Opcion {
                    etiqueta: etiqueta_identidad(&datos.identidad_ref),
                    valor: ValorOpcion::Identidad(datos.identidad_ref.clone()),
                },
            );
            // Seleccionada, no solo añadida: si no, la ficha enseñaba «auto» y
            // guardar cambiaba la identidad del host sin que nadie la tocara.
            identidad.seleccionar_valor(&ValorOpcion::Identidad(datos.identidad_ref.clone()));
        }
        let mut salto = Desplegable::nuevo(opciones_salto(hosts, host.map(|h| h.id)));
        salto.seleccionar_valor(&match datos.salto_host_id {
            Some(id) => ValorOpcion::Salto(id),
            None => ValorOpcion::Ninguno,
        });
        let snippet_original = host.and_then(|host| host.snippet_al_conectar_id);
        let verificaciones = verificaciones.unwrap_or_default().normalizada();
        let texto = |valor: &Option<String>| CampoTexto::nuevo(valor.clone().unwrap_or_default());
        // Escritorios (Fase 12): opciones y campos propios del tipo.
        let opciones = datos.escritorio_opciones.clone();
        let mut teclado = Desplegable::nuevo(
            ["auto", "es-ES", "en-US", "fr-FR", "de-DE", "pt-BR", "it-IT"]
                .into_iter()
                .map(|etiqueta| Opcion {
                    etiqueta: etiqueta.to_string(),
                    valor: ValorOpcion::Ninguno,
                })
                .collect(),
        );
        teclado.seleccionar_etiqueta(opciones.teclado.as_deref().unwrap_or("auto"));
        let (tamano_fijo, tamano) = match opciones.tamano {
            TamanoEscritorio::Ventana => (false, String::new()),
            TamanoEscritorio::Fijo { ancho, alto } => (true, format!("{ancho}x{alto}")),
        };
        let sin_contrasena =
            host.is_some() && datos.tipo == TipoHost::Vnc && datos.identidad_ref.es_auto();
        let contrasena_modo = host.is_none() || datos.identidad_ref.usa_llavero();
        let pantalla = opciones
            .pantalla
            .clone()
            .unwrap_or_else(|| ":0".to_string());
        let programa = opciones
            .programa
            .clone()
            .unwrap_or_else(|| "voxl".to_string());
        Ficha {
            host_id: host.map(|host| host.id),
            original: datos.clone(),
            titulo: if datos.nombre.is_empty() {
                "nuevo".to_string()
            } else {
                datos.nombre.clone()
            },
            campo: CampoFicha::Nombre,
            nombre: CampoTexto::nuevo(datos.nombre.clone()),
            direccion: CampoTexto::nuevo(datos.direccion.clone()),
            puerto: CampoTexto::nuevo(datos.puerto.to_string()),
            etiquetas: CampoTexto::nuevo(datos.etiquetas.join(" ")),
            usuario: CampoTexto::nuevo(datos.usuario.clone().unwrap_or_default()),
            keepalive: CampoTexto::nuevo(
                datos
                    .keepalive_seg
                    .map(|valor| valor.to_string())
                    .unwrap_or_default(),
            ),
            servicios: AreaTexto::nuevo(&datos.servicios),
            opciones: AreaTexto::nuevo(&datos.opciones_extra),
            grupo,
            identidad,
            salto,
            multiplexar: datos.multiplexar,
            mantener: datos.keepalive_seg.is_some(),
            snippet: SelectorSnippet::nuevo(snippets, snippet_original),
            snippet_original,
            salud: verificaciones.salud,
            backup: verificaciones.backup,
            backup_ruta: texto(&verificaciones.backup_ruta),
            backup_patron: texto(&verificaciones.backup_patron),
            tests: verificaciones.tests,
            tests_comando: texto(&verificaciones.tests_comando),
            verificaciones_original: verificaciones,
            desplegable_abierto: None,
            sugerencias: Vec::new(),
            indice_sugerencia: 0,
            indice_tunel: 0,
            tipo: datos.tipo,
            tipo_guardado: host.map(|host| host.tipo),
            dominio: texto(&datos.escritorio_dominio),
            contrasena: CampoTexto::default(),
            contrasena_modo,
            sin_contrasena,
            tamano_fijo,
            tamano: CampoTexto::nuevo(tamano),
            teclado,
            portapapeles: opciones.portapapeles,
            pantalla: CampoTexto::nuevo(pantalla),
            programa: CampoTexto::nuevo(programa),
            directo_confirmado: false,
            huella: host.and_then(|host| host.huella_escritorio.clone()),
            ultima_conexion: host.and_then(|host| host.ultima_conexion_en.clone()),
            contrasena_guardada: false,
            comprobaciones: Vec::new(),
            indice_comprobacion: 0,
            sesiones_persistentes: host.is_some_and(|host| host.sesiones_persistentes),
            sesiones_original: host.is_some_and(|host| host.sesiones_persistentes),
            // `construir_ficha` la pone con la de este equipo.
            etiqueta_equipo: String::new(),
            sincronizacion_activa: false,
            reconectar: host.is_none_or(|host| host.reconectar),
            portapapeles_remoto: host.is_some_and(|host| host.portapapeles_remoto),
            terminal_original: (
                host.is_none_or(|host| host.reconectar),
                host.is_some_and(|host| host.portapapeles_remoto),
            ),
            // `construir_ficha` lo lee del almacén.
            agentes: ficha_agentes::AgentesDeFicha::default(),
        }
    }

    fn opciones_identidad(&self) -> Vec<Opcion> {
        let mut opciones = vec![Opcion {
            etiqueta: "auto".to_string(),
            valor: ValorOpcion::Identidad(IdentidadRef::Auto),
        }];
        opciones.push(Opcion {
            etiqueta: "contraseña · se pide al conectar".to_string(),
            valor: ValorOpcion::Identidad(IdentidadRef::Contrasena),
        });
        opciones.push(Opcion {
            etiqueta: "contraseña · llavero del sistema".to_string(),
            valor: ValorOpcion::Identidad(IdentidadRef::ContrasenaLlavero),
        });
        for identidad in self.identidades_bd.iter().filter(|i| !i.revocada()) {
            let valor = match identidad.origen {
                crate::modelo::OrigenIdentidad::Agente | crate::modelo::OrigenIdentidad::Token => {
                    IdentidadRef::Agente(identidad.huella.clone())
                }
                crate::modelo::OrigenIdentidad::Fichero => {
                    IdentidadRef::Fichero(identidad.ruta.clone().unwrap_or_default())
                }
            };
            opciones.push(Opcion {
                etiqueta: format!(
                    "{} · {} · {}",
                    identidad.alias,
                    identidad.tipo,
                    identidad.origen.como_texto()
                ),
                valor: ValorOpcion::Identidad(valor),
            });
        }
        opciones
    }

    fn refrescar_opciones_identidad(&mut self) {
        let opciones = self.opciones_identidad();
        if let Some(ficha) = &mut self.ficha {
            let seleccion = ficha.identidad.valor_seleccionado();
            ficha.identidad.opciones = opciones;
            ficha.identidad.seleccionar_valor(&seleccion);
        }
    }

    fn refrescar_identidades(&mut self) {
        if !self.efectos_externos {
            return;
        }
        let dir_ssh = self.rutas.dir_ssh();
        let tx = self.eventos_tx.clone();
        self.runtime.spawn(async move {
            let identidades = crate::identidades::escanear(&dir_ssh).await;
            let _ = tx.send(Evento::Identidades(identidades));
        });
    }

    fn tecla_ficha(&mut self, tecla: KeyEvent) {
        // u abre Servicios con el host de la ficha, fuera de un campo de
        // texto (dentro de un campo, u es una letra más).
        if tecla.code == KeyCode::Char('u')
            && !tecla
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
            && self
                .ficha
                .as_ref()
                .is_some_and(|ficha| !ficha.campo_es_texto())
        {
            match self.ficha.as_ref().and_then(|ficha| ficha.host_id) {
                Some(host_id) => self.abrir_servicios(Some(host_id)),
                None => self.mensaje("guarda el host antes de ver sus servicios", true),
            }
            return;
        }
        let disponibles = self.etiquetas.clone();
        // El bloque de túneles necesita saber cuántos hay: la lista vive aquí.
        let total_tuneles = self
            .ficha
            .as_ref()
            .and_then(|ficha| ficha.host_id)
            .map(|host_id| self.tuneles_de_host(host_id).len())
            .unwrap_or(0);
        let Some(ficha) = &mut self.ficha else {
            return;
        };
        match ficha.manejar_tecla(tecla, &disponibles, total_tuneles) {
            AccionFicha::Nada => {}
            AccionFicha::Guardar => self.guardar_ficha(),
            AccionFicha::Probar => self.probar_ficha(),
            AccionFicha::Cerrar => {
                self.ficha = None;
                self.vista = Vista::Hosts;
            }
            AccionFicha::DescartarConCambios => {
                self.dialogo = Some(Dialogo::Confirmar {
                    titulo: "DESCARTAR CAMBIOS".to_string(),
                    lineas: vec!["Hay cambios sin guardar. ¿Descartarlos?".to_string()],
                    peligro: true,
                    accion: AccionDialogo::DescartarFicha,
                });
            }
            AccionFicha::TunelNuevo => self.tunel_nuevo_en_ficha(),
            AccionFicha::TunelEditar => self.tunel_editar_en_ficha(),
            AccionFicha::TunelBorrar => self.tunel_borrar_en_ficha(),
            AccionFicha::TunelAutomatico => self.tunel_automatico_en_ficha(),
            AccionFicha::TunelImportar => self.importar_reenvios_ficha(),
            AccionFicha::OlvidarHuella => {
                if let Some(host_id) = self.ficha.as_ref().and_then(|ficha| ficha.host_id) {
                    self.preguntar_olvidar_huella(host_id);
                }
            }
            AccionFicha::OlvidarContrasena => {
                if let Some(host_id) = self.ficha.as_ref().and_then(|ficha| ficha.host_id) {
                    self.preguntar_olvidar_contrasena_escritorio(host_id);
                }
            }
            AccionFicha::ComprobacionNueva => self.ficha_comprobacion_nueva(),
            AccionFicha::ComprobacionEditar => self.ficha_comprobacion_editar(),
            AccionFicha::ComprobacionBorrar => self.ficha_comprobacion_borrar(),
        }
        self.ajustar_indice_tunel();
        self.ajustar_indice_comprobacion();
    }

    /// Túnel seleccionado en el bloque «Túneles» de la ficha abierta.
    fn tunel_de_ficha(&self) -> Option<Tunel> {
        let ficha = self.ficha.as_ref()?;
        let tuneles = self.tuneles_de_host(ficha.host_id?);
        let indice = ficha.indice_tunel_visible(tuneles.len());
        tuneles.get(indice).map(|tunel| (*tunel).clone())
    }

    /// `n` en el bloque: túnel nuevo con el host de la ficha ya elegido.
    fn tunel_nuevo_en_ficha(&mut self) {
        let Some(host_id) = self.ficha.as_ref().and_then(|ficha| ficha.host_id) else {
            // Host sin guardar: no hay a qué colgarle el túnel, y callarse
            // dejaría al usuario pulsando `n` sin saber por qué no pasa nada.
            self.mensaje("guarda el host antes de darle túneles", true);
            return;
        };
        self.dialogo = Some(Dialogo::Tunel {
            estado: FormularioTunel::nuevo(&self.hosts, Some(host_id)),
        });
    }

    fn tunel_editar_en_ficha(&mut self) {
        if let Some(tunel) = self.tunel_de_ficha() {
            self.editar_tunel(tunel);
        }
    }

    fn tunel_borrar_en_ficha(&mut self) {
        if let Some(tunel) = self.tunel_de_ficha() {
            self.confirmar_borrado_tunel(tunel);
        }
    }

    fn tunel_automatico_en_ficha(&mut self) {
        if let Some(tunel) = self.tunel_de_ficha() {
            self.alternar_automatico_de(tunel);
        }
    }

    /// Deja el índice del bloque dentro de la lista del host; tras borrar el
    /// último túnel quedaría apuntando fuera.
    fn ajustar_indice_tunel(&mut self) {
        let Some(host_id) = self.ficha.as_ref().and_then(|ficha| ficha.host_id) else {
            return;
        };
        let total = self.tuneles_de_host(host_id).len();
        if let Some(ficha) = &mut self.ficha {
            ficha.indice_tunel = ficha.indice_tunel_visible(total);
        }
    }

    /// `i` en el bloque Túneles: crea las filas de los reenvíos que sigan en
    /// `opciones_extra` y quita esas líneas del host, en una sola operación.
    ///
    /// Una línea que MAGI no sepa representar se queda donde estaba. Una cuyo
    /// túnel no se pueda crear (ya hay otro escuchando en ese puerto) tampoco
    /// se guarda: dejarla sería dejar en opciones extra una directiva que está
    /// gestionada y que la próxima validación de la ficha rechazaría; además,
    /// el reenvío que pedía ya lo cubre el túnel que existe.
    fn importar_reenvios_ficha(&mut self) {
        let Some(ficha) = self.ficha.as_ref() else {
            return;
        };
        let Some(host_id) = ficha.host_id else {
            self.mensaje("guarda el host antes de importar sus reenvíos", true);
            return;
        };
        let lineas = ficha.opciones.lineas.clone();
        let original = ficha.original.clone();
        let mut conservadas: Vec<String> = Vec::with_capacity(lineas.len());
        let mut candidatas: Vec<(DatosTunel, String)> = Vec::new();
        for (posicion, linea) in lineas.into_iter().enumerate() {
            match reenvio_de_linea(&linea, posicion + 1) {
                Some(datos) => candidatas.push((datos, linea)),
                None => conservadas.push(linea),
            }
        }
        if candidatas.is_empty() {
            self.mensaje(
                "no hay reenvíos que importar: revisa las líneas de opciones extra",
                true,
            );
            return;
        }
        // Lo que se queda tiene que seguir siendo válido: si no, no se toca
        // nada (ni filas nuevas ni `opciones_extra`).
        let nuevo = conservadas.join("\n");
        if let Err(motivo) = modelo::validar_opciones_extra(&nuevo) {
            self.mensaje(motivo, true);
            return;
        }
        let mut importados = 0usize;
        let mut repetidos = 0usize;
        let mut creados: Vec<i64> = Vec::new();
        for (mut datos, _linea) in candidatas {
            datos.host_id = host_id;
            match self.almacen.crear_tunel(&datos) {
                Ok(id) => {
                    creados.push(id);
                    importados += 1;
                }
                // Ya hay un túnel con esa escucha: el reenvío está cubierto y
                // la línea no se queda en opciones extra.
                Err(_) => repetidos += 1,
            }
        }
        if importados > 0 {
            let mut datos = original;
            // Mismo recorte de final que hace `AreaTexto::texto`, para que la
            // ficha no quede «sucia» por el propio import.
            datos.opciones_extra = conservadas.join("\n").trim_end().to_string();
            if let Err(error) = self.almacen.actualizar_host(host_id, &datos) {
                // Si el host no se puede guardar, los túneles recién creados se
                // deshacen: dejarlos sería tener el reenvío dos veces (como
                // túnel y como línea).
                for id in &creados {
                    let _ = self.almacen.borrar_tunel(*id);
                }
                self.mensaje(
                    format!("no se pudo importar, no se ha tocado nada: {error}"),
                    true,
                );
                return;
            }
            // El formulario queda con lo que acaba de guardarse, para que el
            // aviso desaparezca y `^s` no reescriba las líneas importadas.
            if let Some(ficha) = &mut self.ficha {
                ficha.opciones = AreaTexto::nuevo(&datos.opciones_extra);
                ficha.original = datos;
                ficha.indice_tunel = 0;
            }
            self.recargar_tuneles();
            self.avisar_recarga_tuneles(host_id);
            self.mensaje(
                format!("{importados} reenvío(s) importados · {repetidos} ya estaban cubiertos"),
                false,
            );
            self.mensaje(
                format!("{importados} reenvío(s) importados a túneles"),
                false,
            );
            return;
        }
        self.mensaje(
            "no se pudo importar ningún reenvío: ya hay túneles iguales en ese host",
            true,
        );
    }

    /// Valida y normaliza la ficha. El tipo manda: un escritorio valida sus
    /// opciones y no arrastra los campos SSH (y al revés).
    fn validar_ficha(&self, datos: &mut DatosHost, host_id: Option<i64>) -> Result<(), String> {
        modelo::validar_nombre(&datos.nombre)?;
        if self
            .almacen
            .existe_nombre_host(&datos.nombre, host_id)
            .map_err(|error| error.to_string())?
        {
            return Err(format!(
                "ya existe un host con el nombre «{}»",
                datos.nombre
            ));
        }
        let tipo_guardado = host_id.and_then(|id| {
            self.hosts
                .iter()
                .find(|host| host.id == id)
                .map(|host| host.tipo)
        });
        let mapa: HashMap<i64, Host> = self
            .hosts
            .iter()
            .cloned()
            .map(|host| (host.id, host))
            .collect();
        modelo::validar_y_normalizar_host(datos, host_id, tipo_guardado, &mapa)?;
        if datos.tipo.es_ssh() {
            modelo::validar_keepalive(datos.keepalive_seg)?;
            modelo::validar_opciones_extra(&datos.opciones_extra)?;
            validar_reenvios_gestionados(&datos.opciones_extra)?;
            modelo::normalizar_servicios(&datos.servicios)?;
        }
        Ok(())
    }

    fn guardar_ficha(&mut self) {
        let Some(ficha) = &self.ficha else {
            return;
        };
        let host_id = ficha.host_id;
        let tipo = ficha.tipo;
        let es_ssh = tipo.es_ssh();
        let tamano_texto = ficha.tamano.texto.clone();
        let tamano_fijo = ficha.tamano_fijo;
        let contrasena_modo = ficha.contrasena_modo;
        let contrasena_texto = ficha.contrasena.texto.clone();
        // Lo que va aparte de `DatosHost`: solo se escribe si ha cambiado.
        let snippet = ficha.snippet_al_conectar();
        let snippet_original = ficha.snippet_original;
        let verificaciones = ficha.datos_verificaciones();
        let verificaciones_original = ficha.verificaciones_original.clone();
        let terminal = ficha.terminal_actual();
        let terminal_original = ficha.terminal_original;
        // La marca de sesiones persistentes viaja: tiene su propio camino.
        let sesiones = ficha.sesiones_persistentes;
        let sesiones_original = ficha.sesiones_original;
        let mut datos = ficha.datos();
        let datos_formulario = datos.clone();
        if tipo.es_escritorio() && tamano_fijo {
            if let Err(motivo) = TamanoEscritorio::desde_texto(&tamano_texto) {
                self.mensaje(motivo, true);
                return;
            }
        }
        if let Err(motivo) = self.validar_ficha(&mut datos, host_id) {
            self.mensaje(motivo, true);
            return;
        }
        if es_ssh {
            if let Err(motivo) = crate::deliberacion::validar_verificaciones(&verificaciones) {
                self.mensaje(motivo, true);
                return;
            }
            if let Ok(normalizados) = modelo::normalizar_servicios(&datos.servicios) {
                datos.servicios = normalizados;
            }
        }
        // Un VNC directo sin cifrar pide confirmación al guardarlo (§6.2); al
        // aceptar se marca en la ficha y se vuelve a guardar.
        if let Some(aviso) = modelo::aviso_vnc_directo(
            datos.tipo,
            &datos.direccion,
            datos.salto_host_id,
            datos.escritorio_opciones.directo,
        ) {
            self.dialogo = Some(Dialogo::Confirmar {
                titulo: "VNC DIRECTO SIN CIFRAR".to_string(),
                lineas: vec![aviso, "¿Guardar el host así, sin cifrar?".to_string()],
                peligro: true,
                accion: AccionDialogo::GuardarEscritorioDirecto,
            });
            return;
        }
        let resultado = match host_id {
            Some(id) => self.almacen.actualizar_host(id, &datos).map(|_| id),
            None => self.almacen.crear_host(&datos, Origen::Manual),
        };
        let id = match resultado {
            Ok(id) => id,
            Err(error) => {
                self.mensaje(error.to_string(), true);
                return;
            }
        };
        // Contraseña del escritorio: al llavero, nunca a magi.db (T19).
        let mut avisos: Vec<String> = Vec::new();
        let mut fallo_contrasena = false;
        if datos.tipo.es_escritorio()
            && datos.tipo != TipoHost::Voxl
            && contrasena_modo
            && !contrasena_texto.is_empty()
        {
            let usuario = match datos.tipo {
                TipoHost::Vnc => String::new(),
                _ => datos.usuario.clone().unwrap_or_else(usuario_local),
            };
            match self.guardar_contrasena_escritorio(id, &usuario, &contrasena_texto) {
                Ok(()) => avisos.push("contraseña guardada en el llavero".to_string()),
                Err(error) => {
                    fallo_contrasena = true;
                    avisos.push(format!("no se pudo guardar la contraseña: {error}"));
                }
            }
        }
        if datos.tipo == TipoHost::Vnc && contrasena_texto.chars().count() > 8 {
            avisos.push("VNC solo usa los 8 primeros caracteres de la contraseña".to_string());
        }
        // Un host nuevo ya tiene id: el snippet y las verificaciones van
        // detrás, cada uno con su escritura (solo en un host SSH).
        let mut fallos_aparte: Vec<String> = Vec::new();
        if es_ssh {
            let escrito = guardar_aparte_de_host(
                &self.almacen,
                id,
                (snippet != snippet_original).then_some(snippet),
                (verificaciones != verificaciones_original).then_some(&verificaciones),
            );
            if let Some(ficha) = &mut self.ficha {
                if escrito.snippet {
                    ficha.snippet_original = snippet;
                }
                if escrito.verificaciones {
                    ficha.verificaciones_original = verificaciones;
                }
            }
            if escrito.verificaciones {
                // La vista Snippets dice con ellas si una ejecución pasará por
                // la deliberación.
                self.recargar_snippets();
            }
            fallos_aparte = escrito.fallos;
            // Bloque SESIONES: la marca viaja, así que sube la versión del
            // host (`fijar_sesiones_persistentes`). Es la única que lo hace;
            // la reconexión y el portapapeles remoto, de abajo, son propios
            // del equipo y no la tocan.
            if sesiones != sesiones_original {
                match crate::almacen::hosts::fijar_sesiones_persistentes(
                    self.almacen.conexion(),
                    id,
                    sesiones,
                ) {
                    Ok(()) => {
                        if let Some(ficha) = &mut self.ficha {
                            ficha.sesiones_original = sesiones;
                        }
                    }
                    Err(error) => fallos_aparte.push(format!(
                        "no se pudo guardar la marca de sesiones persistentes: {error}"
                    )),
                }
            }
            if terminal != terminal_original {
                let (reconectar, portapapeles) = terminal;
                let conexion = self.almacen.conexion();
                let mut fallos = Vec::new();
                if reconectar != terminal_original.0 {
                    if let Err(error) =
                        crate::almacen::hosts::fijar_reconectar(conexion, id, reconectar)
                    {
                        fallos.push(format!("no se pudo guardar la reconexión: {error}"));
                    }
                }
                if portapapeles != terminal_original.1 {
                    if let Err(error) =
                        crate::almacen::hosts::fijar_portapapeles_remoto(conexion, id, portapapeles)
                    {
                        fallos.push(format!(
                            "no se pudo guardar el portapapeles remoto: {error}"
                        ));
                    }
                }
                fallos_aparte.extend(fallos.clone());
                if fallos.is_empty() {
                    if let Some(ficha) = &mut self.ficha {
                        ficha.terminal_original = terminal;
                    }
                }
            }
        }
        if !fallos_aparte.is_empty() {
            self.ficha_guardada_a_medias(id, datos_formulario, &fallos_aparte);
            return;
        }
        let aviso_clave = if es_ssh {
            match &datos.identidad_ref {
                IdentidadRef::Agente(huella) => {
                    let cargada = self
                        .identidades
                        .agente
                        .as_ref()
                        .is_some_and(|agente| agente.iter().any(|c| &c.huella == huella));
                    if cargada {
                        None
                    } else {
                        Some(format!(
                            "la clave {} no está en el agente ahora mismo",
                            acorta_huella(huella)
                        ))
                    }
                }
                _ => None,
            }
        } else {
            None
        };
        self.ficha = None;
        self.vista = Vista::Hosts;
        if let Err(error) = self.recargar_inventario() {
            self.mensaje(error.to_string(), true);
            return;
        }
        self.seleccionar_host_id(id);
        let mut texto = "host guardado".to_string();
        if let Some(aviso) = aviso_clave {
            texto.push_str(" · ");
            texto.push_str(&aviso);
        }
        for aviso in avisos {
            texto.push_str(" · ");
            texto.push_str(&aviso);
        }
        self.mensaje(texto, fallo_contrasena);
        if self.config.exportar_al_guardar {
            self.exportar(true, true);
        }
    }

    /// `^s` con el host guardado pero sin alguna de las escrituras que van
    /// aparte (snippet al conectar, verificaciones previas): la ficha no se
    /// cierra como si todo hubiera ido bien. Sigue abierta sobre el host ya
    /// guardado —un segundo `^s` no lo crea otra vez— y solo queda «sucio»
    /// lo que ha fallado. `formulario` es la parte `DatosHost` tal como está
    /// en la ficha (sin normalizar), que ya es lo guardado.
    fn ficha_guardada_a_medias(&mut self, id: i64, formulario: DatosHost, fallos: &[String]) {
        if let Some(ficha) = &mut self.ficha {
            ficha.host_id = Some(id);
            ficha.titulo = formulario.nombre.clone();
            ficha.original = formulario;
        }
        let mut texto = format!("host guardado · {}", fallos.join(" · "));
        if let Err(error) = self.recargar_inventario() {
            texto.push_str(&format!(" · {error}"));
        }
        // El host sí ha cambiado: `magi_config` lo sigue, sin preguntar por el
        // Include para no tapar el error con un diálogo.
        if self.config.exportar_al_guardar {
            self.exportar(false, true);
        }
        self.mensaje(texto, true);
    }

    fn probar_ficha(&mut self) {
        if self.comandos_sesion.is_some() {
            self.mensaje("ya hay una conexión en curso", true);
            return;
        }
        let Some(ficha) = &self.ficha else {
            return;
        };
        if ficha.tipo.es_escritorio() {
            self.mensaje(
                "un escritorio se prueba abriéndolo con ↵ en Hosts; ^t es solo para SSH",
                true,
            );
            return;
        }
        let host_id = ficha.host_id.unwrap_or(0);
        let datos = ficha.datos();
        if modelo::validar_direccion(&datos.direccion).is_err() || datos.puerto == 0 {
            self.mensaje(
                "dirección y puerto válidos son necesarios para probar",
                true,
            );
            return;
        }
        let host = Host {
            id: host_id,
            nombre: if datos.nombre.is_empty() {
                "(sin guardar)".to_string()
            } else {
                datos.nombre.clone()
            },
            grupo_id: datos.grupo_id,
            direccion: datos.direccion.clone(),
            puerto: datos.puerto,
            tipo: datos.tipo,
            escritorio_dominio: datos.escritorio_dominio.clone(),
            escritorio_opciones: datos.escritorio_opciones.clone(),
            huella_escritorio: None,
            usuario: datos.usuario.clone(),
            identidad_ref: datos.identidad_ref.clone(),
            salto_host_id: datos.salto_host_id,
            multiplexar: datos.multiplexar,
            keepalive_seg: datos.keepalive_seg,
            opciones_extra: datos.opciones_extra.clone(),
            servicios: datos.servicios.clone(),
            origen: Origen::Manual,
            ultimo_estado: None,
            ultima_conexion_en: None,
            creado_en: fecha_ahora(),
            actualizado_en: fecha_ahora(),
            etiquetas: datos.etiquetas.clone(),
            grupo_nombre: None,
            salto_nombre: None,
            sftp_dir_local: None,
            sftp_dir_remoto: None,
            snippet_al_conectar_id: None,
            reconectar: true,
            tmux_persistente: false,
            portapapeles_remoto: false,
            sesiones_persistentes: false,
        };
        self.mensaje("probando la conexión…", false);
        self.iniciar_conexion(host, true);
    }

    // -------------------------------------------------------------------- grupos

    fn abrir_menu_grupo(&mut self) {
        self.dialogo = Some(Dialogo::MenuGrupo { seleccion: 0 });
    }

    fn ejecutar_menu_grupo(&mut self, seleccion: usize) {
        match seleccion {
            0 => {
                self.dialogo = Some(Dialogo::EntradaTexto {
                    titulo: "NUEVO GRUPO".to_string(),
                    etiqueta: "Nombre".to_string(),
                    campo: CampoTexto::default(),
                    accion: EntradaTextoAccion::CrearGrupo,
                });
            }
            1 => {
                let Some(grupo_id) = self.grupo_fila_actual() else {
                    self.mensaje("selecciona un grupo o un host con grupo", true);
                    self.dialogo = None;
                    return;
                };
                let nombre = self
                    .grupos
                    .iter()
                    .find(|grupo| grupo.id == grupo_id)
                    .map(|grupo| grupo.nombre.clone())
                    .unwrap_or_default();
                self.dialogo = Some(Dialogo::EntradaTexto {
                    titulo: "RENOMBRAR GRUPO".to_string(),
                    etiqueta: "Nombre".to_string(),
                    campo: CampoTexto::nuevo(nombre),
                    accion: EntradaTextoAccion::RenombrarGrupo(grupo_id),
                });
            }
            2 => {
                let Some(host) = self.host_seleccionado() else {
                    self.mensaje("selecciona un host para moverlo", true);
                    self.dialogo = None;
                    return;
                };
                let host_id = host.id;
                let host_nombre = host.nombre.clone();
                let mut desplegable = Desplegable::nuevo(opciones_grupo(&self.grupos));
                desplegable.seleccionar_valor(&match host.grupo_id {
                    Some(id) => ValorOpcion::Grupo(id),
                    None => ValorOpcion::Ninguno,
                });
                self.dialogo = Some(Dialogo::MoverHost {
                    host_id,
                    host_nombre,
                    desplegable,
                });
            }
            3 => {
                let Some(grupo_id) = self.grupo_fila_actual() else {
                    self.mensaje("selecciona un grupo para borrarlo", true);
                    self.dialogo = None;
                    return;
                };
                let nombre = self
                    .grupos
                    .iter()
                    .find(|grupo| grupo.id == grupo_id)
                    .map(|grupo| grupo.nombre.clone())
                    .unwrap_or_default();
                let hosts = self.almacen.hosts_en_grupo(grupo_id).unwrap_or(0);
                self.dialogo = Some(Dialogo::Confirmar {
                    titulo: "BORRAR GRUPO".to_string(),
                    lineas: vec![
                        format!("¿Borrar el grupo «{nombre}»?"),
                        format!("{hosts} host(s) pasarán a «sin grupo»."),
                    ],
                    peligro: true,
                    accion: AccionDialogo::BorrarGrupo(grupo_id),
                });
            }
            4 => self.mover_grupo(-1),
            5 => self.mover_grupo(1),
            _ => {}
        }
    }

    fn mover_grupo(&mut self, direccion: i8) {
        self.dialogo = None;
        let Some(grupo_id) = self.grupo_fila_actual() else {
            self.mensaje("selecciona un grupo para reordenarlo", true);
            return;
        };
        if let Err(error) = self.almacen.mover_grupo(grupo_id, direccion) {
            self.mensaje(error.to_string(), true);
            return;
        }
        if let Err(error) = self.recargar_inventario() {
            self.mensaje(error.to_string(), true);
        }
    }

    // ------------------------------------------------------------- import/export

    fn importar_ssh_config(&mut self) {
        let ruta = self.rutas.fichero_ssh_config();
        match sshconfig::importar::analizar_fichero(&ruta, &self.rutas.hogar) {
            Ok(analisis) => self.iniciar_importacion(analisis),
            Err(error) => self.mensaje(error.to_string(), true),
        }
    }

    fn iniciar_importacion(&mut self, analisis: sshconfig::importar::Analisis) {
        let conflictos = match sshconfig::importar::conflictos(self.almacen.conexion(), &analisis) {
            Ok(conflictos) => conflictos,
            Err(error) => {
                self.mensaje(error.to_string(), true);
                return;
            }
        };
        if conflictos.is_empty() {
            let decisiones = HashMap::new();
            self.aplicar_importacion(analisis, decisiones);
            return;
        }
        self.importacion = Some(ImportacionPendiente {
            analisis,
            decisiones: HashMap::new(),
            conflictos,
            indice: 0,
        });
        self.mostrar_conflicto_actual();
    }

    fn mostrar_conflicto_actual(&mut self) {
        let Some(importacion) = &self.importacion else {
            return;
        };
        if importacion.indice >= importacion.conflictos.len() {
            let importacion = self.importacion.take().expect("importación pendiente");
            self.aplicar_importacion(importacion.analisis, importacion.decisiones);
            return;
        }
        let nombre = importacion.conflictos[importacion.indice].clone();
        self.dialogo = Some(Dialogo::ConflictoImportacion {
            nombre,
            restantes: importacion.conflictos.len() - importacion.indice,
        });
    }

    fn aplicar_importacion(
        &mut self,
        analisis: sshconfig::importar::Analisis,
        decisiones: HashMap<String, bool>,
    ) {
        match sshconfig::importar::aplicar(self.almacen.conexion(), &analisis, &decisiones) {
            Ok(resumen) => {
                let mut lineas = vec![
                    format!("Importados: {}", resumen.importados),
                    format!("Sobrescritos: {}", resumen.sobrescritos),
                    format!(
                        "Omitidos: {}",
                        resumen.omitidos.len() + analisis.avisos.len()
                    ),
                ];
                for omitido in resumen.omitidos.iter().take(12) {
                    lineas.push(format!("· {}: {}", omitido.descripcion, omitido.motivo));
                }
                for aviso in analisis.avisos.iter().take(6) {
                    lineas.push(format!("· aviso: {aviso}"));
                }
                self.anotar(
                    crate::registro::IMPORTACION,
                    None,
                    None,
                    &format!(
                        "importados {} · sobrescritos {} · omitidos {}",
                        resumen.importados,
                        resumen.sobrescritos,
                        resumen.omitidos.len() + analisis.avisos.len()
                    ),
                    ResultadoRegistro::Ok,
                );
                if let Err(error) = self.recargar_inventario() {
                    self.mensaje(error.to_string(), true);
                    return;
                }
                self.dialogo = Some(Dialogo::ResumenImportacion {
                    titulo: "RESUMEN DE IMPORTACIÓN".to_string(),
                    lineas,
                });
            }
            Err(error) => self.mensaje(error.to_string(), true),
        }
    }

    fn exportar(&mut self, comprobar_include: bool, silencioso: bool) {
        match sshconfig::exportar::exportar(self.almacen.conexion(), &self.rutas.dir_ssh()) {
            Ok(resultado) => {
                if !silencioso {
                    self.mensaje(
                        format!(
                            "exportados {} hosts a {}",
                            resultado.hosts,
                            resultado.ruta.display()
                        ),
                        false,
                    );
                    self.anotar(
                        crate::registro::EXPORTACION,
                        None,
                        None,
                        &format!("{} hosts → {}", resultado.hosts, resultado.ruta.display()),
                        ResultadoRegistro::Ok,
                    );
                }
                if comprobar_include && !resultado.include_presente {
                    self.dialogo = Some(Dialogo::Confirmar {
                        titulo: "INCLUDE".to_string(),
                        lineas: vec![
                            "~/.ssh/config no incluye todavía magi_config.".to_string(),
                            "¿Añadir «Include ~/.ssh/magi_config» al principio?".to_string(),
                            "(se guardará una copia config.bak-<fecha>)".to_string(),
                        ],
                        peligro: false,
                        accion: AccionDialogo::InsertarInclude,
                    });
                }
            }
            Err(error) => self.mensaje(error.to_string(), true),
        }
    }

    // -------------------------------------------------------------------- paleta

    fn abrir_paleta(&mut self) {
        let mut entradas = Vec::new();
        for host in &self.hosts {
            let es_escritorio = host.tipo.es_escritorio();
            entradas.push(EntradaPaleta {
                etiqueta: if es_escritorio {
                    format!(
                        "abrir escritorio · {} · {}",
                        host.nombre,
                        host.tipo.etiqueta()
                    )
                } else {
                    format!("conectar · {}", host.nombre)
                },
                categoria: if es_escritorio { "escritorio" } else { "host" },
                accion: AccionPaleta::Conectar(host.id),
            });
            entradas.push(EntradaPaleta {
                etiqueta: format!("editar host · {}", host.nombre),
                categoria: "acción",
                accion: AccionPaleta::Editar(host.id),
            });
            if !es_escritorio {
                entradas.push(EntradaPaleta {
                    etiqueta: format!("sftp · {}", host.nombre),
                    categoria: "archivos",
                    accion: AccionPaleta::AbrirSftp(host.id),
                });
            }
            if host.huella_escritorio.is_some() {
                entradas.push(EntradaPaleta {
                    etiqueta: format!("olvidar huella del certificado · {}", host.nombre),
                    categoria: "seguridad",
                    accion: AccionPaleta::OlvidarHuella(host.id),
                });
            }
        }
        entradas.push(EntradaPaleta {
            etiqueta: "nuevo host".to_string(),
            categoria: "acción",
            accion: AccionPaleta::Nuevo,
        });
        entradas.push(EntradaPaleta {
            etiqueta: "importar ~/.ssh/config".to_string(),
            categoria: "acción",
            accion: AccionPaleta::Importar,
        });
        entradas.push(EntradaPaleta {
            etiqueta: "exportar magi_config".to_string(),
            categoria: "acción",
            accion: AccionPaleta::Exportar,
        });
        entradas.push(EntradaPaleta {
            etiqueta: "ir a sesión".to_string(),
            categoria: "acción",
            accion: AccionPaleta::IrASesion,
        });
        // Terminal (Fase 15): paneles, historial, enlaces y escritura en varios.
        entradas.push(EntradaPaleta {
            etiqueta: "abrir en rejilla…".to_string(),
            categoria: "terminal",
            accion: AccionPaleta::AbrirEnRejilla,
        });
        entradas.push(EntradaPaleta {
            etiqueta: "disposición de paneles".to_string(),
            categoria: "terminal",
            accion: AccionPaleta::Disposicion,
        });
        entradas.push(EntradaPaleta {
            etiqueta: "historial del panel".to_string(),
            categoria: "terminal",
            accion: AccionPaleta::Historial,
        });
        entradas.push(EntradaPaleta {
            etiqueta: "buscar en el historial".to_string(),
            categoria: "terminal",
            accion: AccionPaleta::BuscarHistorial,
        });
        entradas.push(EntradaPaleta {
            etiqueta: "enlaces de lo visible".to_string(),
            categoria: "terminal",
            accion: AccionPaleta::Enlaces,
        });
        entradas.push(EntradaPaleta {
            etiqueta: "escritura en varios".to_string(),
            categoria: "terminal",
            accion: AccionPaleta::EscrituraVarios,
        });
        entradas.push(EntradaPaleta {
            etiqueta: "sesiones de tmux".to_string(),
            categoria: "terminal",
            accion: AccionPaleta::SesionesTmux,
        });
        entradas.push(EntradaPaleta {
            etiqueta: "transferencias".to_string(),
            categoria: "archivos",
            accion: AccionPaleta::IrATransferencias,
        });
        entradas.push(EntradaPaleta {
            etiqueta: "cancelar transferencias".to_string(),
            categoria: "archivos",
            accion: AccionPaleta::CancelarTransferencias,
        });
        // Túneles: uno por fila definida (activa o para según su estado).
        for tunel in &self.tuneles {
            entradas.push(EntradaPaleta {
                etiqueta: format!("túnel · {} · {}", tunel.host_nombre, tunel.nombre),
                categoria: "túneles",
                accion: AccionPaleta::Tunel(tunel.id),
            });
        }
        entradas.push(EntradaPaleta {
            etiqueta: "ir a túneles".to_string(),
            categoria: "túneles",
            accion: AccionPaleta::IrATuneles,
        });
        entradas.push(EntradaPaleta {
            etiqueta: "nuevo túnel".to_string(),
            categoria: "túneles",
            accion: AccionPaleta::NuevoTunel,
        });
        entradas.extend(self.entradas_paleta_snippets());
        entradas.extend(self.entradas_paleta_persistentes());
        entradas.extend(self.entradas_paleta_lanzar());
        entradas.extend(self.entradas_paleta_archivos());
        entradas.push(EntradaPaleta {
            etiqueta: "ir a registro".to_string(),
            categoria: "acción",
            accion: AccionPaleta::IrARegistro,
        });
        entradas.push(EntradaPaleta {
            etiqueta: "exportar registro".to_string(),
            categoria: "acción",
            accion: AccionPaleta::ExportarRegistro,
        });
        for host in &self.hosts {
            // Un escritorio no se sondea: su estado es el de su última
            // apertura (Fase 12).
            if !host.tipo.es_escritorio() {
                entradas.push(EntradaPaleta {
                    etiqueta: format!("sondear · {}", host.nombre),
                    categoria: "flota",
                    accion: AccionPaleta::SondearHost(host.id),
                });
            }
            if host.identidad_ref.usa_llavero() {
                entradas.push(EntradaPaleta {
                    etiqueta: format!("olvidar contraseña · {}", host.nombre),
                    categoria: "seguridad",
                    accion: AccionPaleta::OlvidarContrasena(host.id),
                });
            }
        }
        entradas.push(EntradaPaleta {
            etiqueta: "sondear todos".to_string(),
            categoria: "flota",
            accion: AccionPaleta::SondearTodos,
        });
        entradas.push(EntradaPaleta {
            etiqueta: "ir a flota".to_string(),
            categoria: "acción",
            accion: AccionPaleta::IrAFlota,
        });
        entradas.push(EntradaPaleta {
            etiqueta: "agentes de IA (F11)".to_string(),
            categoria: "agentes",
            accion: AccionPaleta::IrAAgentes,
        });
        entradas.push(EntradaPaleta {
            etiqueta: "configurar un agente".to_string(),
            categoria: "agentes",
            accion: AccionPaleta::ConfigurarAgente,
        });
        entradas.push(EntradaPaleta {
            etiqueta: "dar un modo para agentes".to_string(),
            categoria: "agentes",
            accion: AccionPaleta::DarModoAgentes,
        });
        // El panel de agentes del host de la pestaña (`prefijo k`, Fase 18b,
        // §6.2), si el panel enfocado de la Sesión tiene una pestaña de
        // terminal (los escritorios no tienen agentes). La paleta no se abre
        // en la Sesión (allí `Ctrl+P` va al remoto): se ofrece desde las demás
        // vistas mientras haya esa pestaña.
        if self
            .pestana_enfocada()
            .is_some_and(|pestana| pestana.escritorio_id.is_none())
        {
            entradas.push(EntradaPaleta {
                etiqueta: format!(
                    "panel de agentes del host ({} k)",
                    crate::ui::disposicion::prefijo_corto(&self.config.prefijo_escape)
                ),
                categoria: "agentes",
                accion: AccionPaleta::PanelAgentes,
            });
        }
        // Terminar la vía libre (Fase 18b, §4.6): una por modo libre vigente,
        // con sus destinos. Los modos se leen del almacén: fuera de la vista
        // Agentes, `agentes.modos` puede no estar al día. Si no se pueden
        // leer, la paleta sale sin ellas.
        let libres = self
            .almacen
            .modos_vigentes_agentes()
            .unwrap_or_default()
            .into_iter()
            .filter(|modo| modo.modo == crate::almacen::agentes::ModoAgente::Libre);
        for modo in libres {
            entradas.push(EntradaPaleta {
                etiqueta: format!(
                    "terminar la vía libre · {}",
                    agentes::texto_de_destinos(&modo.destinos, &self.hosts, &self.grupos)
                ),
                categoria: "agentes",
                accion: AccionPaleta::TerminarViaLibre(modo.id),
            });
        }
        entradas.push(EntradaPaleta {
            etiqueta: "ir a identidades".to_string(),
            categoria: "acción",
            accion: AccionPaleta::IrAIdentidades,
        });
        entradas.push(EntradaPaleta {
            etiqueta: "generar clave".to_string(),
            categoria: "acción",
            accion: AccionPaleta::GenerarClave,
        });
        // Acciones de sesión y servidor (Fase 3).
        entradas.push(EntradaPaleta {
            etiqueta: "nueva ventana".to_string(),
            categoria: "pestañas",
            accion: AccionPaleta::NuevaVentana,
        });
        for pestaña in &self.pestanas {
            if let Some(escritorio_id) = pestaña.escritorio_id {
                entradas.push(EntradaPaleta {
                    etiqueta: format!("cerrar escritorio · {}", pestaña.nombre),
                    categoria: "pestañas",
                    accion: AccionPaleta::CerrarEscritorio(escritorio_id),
                });
                if pestaña.estado == EstadoSesionRemota::Caida {
                    entradas.push(EntradaPaleta {
                        etiqueta: format!("reconectar · {}", pestaña.nombre),
                        categoria: "pestañas",
                        accion: AccionPaleta::ReconectarEscritorio(escritorio_id),
                    });
                }
                continue;
            }
            entradas.push(EntradaPaleta {
                etiqueta: format!("cerrar sesión · {}", pestaña.nombre),
                categoria: "pestañas",
                accion: AccionPaleta::CerrarPestana(pestaña.sesion_id),
            });
            if pestaña.estado == EstadoSesionRemota::Caida {
                entradas.push(EntradaPaleta {
                    etiqueta: format!("reconectar · {}", pestaña.nombre),
                    categoria: "pestañas",
                    accion: AccionPaleta::ReconectarPestana(pestaña.sesion_id),
                });
            }
        }
        entradas.push(EntradaPaleta {
            etiqueta: "apagar servidor".to_string(),
            categoria: "servidor",
            accion: AccionPaleta::ApagarServidor,
        });
        // Sincronización del inventario (Fase 10, §5.5).
        entradas.push(EntradaPaleta {
            etiqueta: "sincronización".to_string(),
            categoria: "sync",
            accion: AccionPaleta::IrASincronizacion,
        });
        entradas.push(EntradaPaleta {
            etiqueta: "sincronizar ahora".to_string(),
            categoria: "sync",
            accion: AccionPaleta::SincronizarAhora,
        });
        entradas.push(EntradaPaleta {
            etiqueta: "conflictos de sincronización".to_string(),
            categoria: "sync",
            accion: AccionPaleta::IrAConflictos,
        });
        // Llavero con frase maestra (Fase 17): solo con el de fichero.
        entradas.extend(self.entradas_paleta_llavero());
        // Fila de teclas de Termux (Fase 17): solo en Termux.
        entradas.extend(self.entradas_paleta_teclas());
        let mut paleta = PaletaCmd {
            desplazamiento: 0,
            consulta: CampoTexto::default(),
            entradas,
            filtradas: Vec::new(),
            seleccion: 0,
            matcher: Matcher::new(ConfigNucleo::DEFAULT),
        };
        paleta.recalcular();
        self.paleta = Some(paleta);
    }

    /// Paleta filtrada a «conectar · <host>»: prefijo c y `n` en Sesiones.
    fn abrir_paleta_conectar(&mut self) {
        let mut entradas = Vec::new();
        for host in &self.hosts {
            entradas.push(EntradaPaleta {
                etiqueta: if host.tipo.es_escritorio() {
                    format!(
                        "abrir escritorio · {} · {}",
                        host.nombre,
                        host.tipo.etiqueta()
                    )
                } else {
                    format!("conectar · {}", host.nombre)
                },
                categoria: if host.tipo.es_escritorio() {
                    "escritorio"
                } else {
                    "host"
                },
                accion: AccionPaleta::Conectar(host.id),
            });
        }
        self.abrir_paleta_con(entradas, "");
    }

    /// Abre la paleta con una lista de entradas y una consulta ya puesta.
    fn abrir_paleta_con(&mut self, entradas: Vec<EntradaPaleta>, consulta: &str) {
        let mut paleta = PaletaCmd {
            desplazamiento: 0,
            consulta: CampoTexto::nuevo(consulta.to_string()),
            entradas,
            filtradas: Vec::new(),
            seleccion: 0,
            matcher: Matcher::new(ConfigNucleo::DEFAULT),
        };
        paleta.recalcular();
        self.paleta = Some(paleta);
    }

    /// Paleta filtrada a los hosts para la vista Archivos (`h`).
    fn abrir_paleta_con_consulta(&mut self, consulta: &str) {
        let mut entradas = Vec::new();
        for host in &self.hosts {
            // Solo los hosts SSH tienen SFTP (Fase 12).
            if !host.tipo.es_ssh() {
                continue;
            }
            entradas.push(EntradaPaleta {
                etiqueta: format!("sftp · {}", host.nombre),
                categoria: "sftp",
                accion: AccionPaleta::AbrirSftp(host.id),
            });
        }
        self.abrir_paleta_con(entradas, consulta);
    }

    fn tecla_paleta(&mut self, tecla: KeyEvent) {
        // Página: las entradas que se vieron en el último pintado.
        let pagina = self.disposicion.filas(Lista::Paleta);
        let ventana = self.disposicion.lista(Lista::Paleta);
        let Some(paleta) = &mut self.paleta else {
            return;
        };
        match tecla.code {
            KeyCode::Esc => self.paleta = None,
            // Solo se ejecuta la entrada seleccionada si se veía: con la
            // paleta encogida a la línea de la consulta no hay nada a la vista.
            KeyCode::Enter
                if !ventana.is_some_and(|ventana| {
                    (ventana.inicio..ventana.inicio + ventana.filas).contains(&paleta.seleccion)
                }) => {}
            KeyCode::Enter => {
                let accion = paleta.entrada_seleccionada().map(|entrada| &entrada.accion);
                match accion {
                    Some(AccionPaleta::Conectar(id)) => {
                        let id = *id;
                        self.paleta = None;
                        self.conectar(id);
                    }
                    Some(AccionPaleta::Editar(id)) => {
                        let id = *id;
                        self.paleta = None;
                        self.abrir_ficha(Some(id));
                    }
                    Some(AccionPaleta::Nuevo) => {
                        self.paleta = None;
                        self.abrir_ficha_nueva(None);
                    }
                    Some(AccionPaleta::Importar) => {
                        self.paleta = None;
                        self.importar_ssh_config();
                    }
                    Some(AccionPaleta::Exportar) => {
                        self.paleta = None;
                        self.exportar(true, false);
                    }
                    Some(AccionPaleta::IrASesion) => {
                        self.paleta = None;
                        self.ir_a_sesion();
                    }
                    Some(AccionPaleta::IrARegistro) => {
                        self.paleta = None;
                        self.ir_a_vista(Vista::Registro);
                    }
                    Some(AccionPaleta::ExportarRegistro) => {
                        self.paleta = None;
                        self.abrir_exportacion_registro();
                    }
                    Some(AccionPaleta::IrAIdentidades) => {
                        self.paleta = None;
                        self.ir_a_vista(Vista::Identidades);
                    }
                    Some(AccionPaleta::GenerarClave) => {
                        self.paleta = None;
                        self.abrir_generacion();
                    }
                    Some(AccionPaleta::SondearHost(id)) => {
                        let id = *id;
                        self.paleta = None;
                        self.ir_a_vista(Vista::Flota);
                        self.sondear_hosts(vec![id]);
                    }
                    Some(AccionPaleta::OlvidarHuella(id)) => {
                        let id = *id;
                        self.paleta = None;
                        self.preguntar_olvidar_huella(id);
                    }
                    Some(AccionPaleta::CerrarEscritorio(escritorio_id)) => {
                        let escritorio_id = *escritorio_id;
                        self.paleta = None;
                        self.preguntar_cerrar_escritorio(escritorio_id);
                    }
                    Some(AccionPaleta::ReconectarEscritorio(escritorio_id)) => {
                        let escritorio_id = *escritorio_id;
                        self.paleta = None;
                        self.reconectar_escritorio(escritorio_id);
                    }
                    Some(AccionPaleta::SondearTodos) => {
                        self.paleta = None;
                        self.ir_a_vista(Vista::Flota);
                        let ids: Vec<i64> = self.hosts.iter().map(|host| host.id).collect();
                        self.sondear_hosts(ids);
                    }
                    Some(AccionPaleta::IrAFlota) => {
                        self.paleta = None;
                        self.ir_a_vista(Vista::Flota);
                    }
                    Some(AccionPaleta::IrAAgentes) => {
                        self.paleta = None;
                        self.ir_a_vista(Vista::Agentes);
                    }
                    Some(AccionPaleta::ConfigurarAgente) => {
                        self.paleta = None;
                        self.ir_a_vista(Vista::Agentes);
                        if self.vista == Vista::Agentes {
                            self.abrir_configurar_agente();
                        }
                    }
                    Some(AccionPaleta::DarModoAgentes) => {
                        self.paleta = None;
                        self.ir_a_vista(Vista::Agentes);
                        if self.vista == Vista::Agentes {
                            self.abrir_dar_modo();
                        }
                    }
                    Some(AccionPaleta::PanelAgentes) => {
                        self.paleta = None;
                        // La paleta nunca se abre en la Sesión (Ctrl+P va al
                        // remoto): primero a la Sesión, y el panel, si se llegó
                        // (una ficha con cambios pregunta antes de salir).
                        if self.vista != Vista::Sesion {
                            self.ir_a_vista(Vista::Sesion);
                        }
                        if self.vista == Vista::Sesion && self.dialogo.is_none() {
                            self.abrir_panel_agentes();
                        }
                    }
                    Some(AccionPaleta::TerminarViaLibre(modo_id)) => {
                        let modo_id = *modo_id;
                        self.paleta = None;
                        self.terminar_via_libre_de_modo(modo_id);
                    }
                    Some(AccionPaleta::OlvidarContrasena(id)) => {
                        let id = *id;
                        self.paleta = None;
                        self.abrir_olvido_contrasena(id);
                    }
                    Some(AccionPaleta::NuevaVentana) => {
                        self.paleta = None;
                        self.abrir_ventana_nueva();
                    }
                    Some(AccionPaleta::CerrarPestana(sesion_id)) => {
                        let sesion_id = *sesion_id;
                        self.paleta = None;
                        self.dialogo = Some(Dialogo::Confirmar {
                            titulo: "CERRAR PESTAÑA".to_string(),
                            lineas: vec!["¿Cerrar la sesión remota?".to_string()],
                            peligro: true,
                            accion: AccionDialogo::CerrarPestana(sesion_id),
                        });
                    }
                    Some(AccionPaleta::ReconectarPestana(sesion_id)) => {
                        let sesion_id = *sesion_id;
                        self.paleta = None;
                        self.reconectar_sesion(sesion_id);
                    }
                    Some(AccionPaleta::AbrirSftp(host_id)) => {
                        let host_id = *host_id;
                        self.paleta = None;
                        self.abrir_archivos(Some(host_id));
                    }
                    Some(AccionPaleta::IrATransferencias) => {
                        self.paleta = None;
                        if self.archivos.is_some() {
                            self.seleccion_cola = 0;
                            self.desplazamiento_cola = 0;
                            self.vista = Vista::Transferencias;
                        } else {
                            self.mensaje("abre Archivos con un host para ver la cola", true);
                        }
                    }
                    Some(AccionPaleta::CancelarTransferencias) => {
                        self.paleta = None;
                        self.cancelar_todas_las_transferencias();
                    }
                    Some(AccionPaleta::Tunel(id)) => {
                        let id = *id;
                        self.paleta = None;
                        // La misma lógica que `Espacio` en la vista: activa si
                        // estaba inactivo y, al parar con conexiones abiertas,
                        // avisa antes.
                        self.alternar_tunel(id);
                    }
                    Some(AccionPaleta::IrATuneles) => {
                        self.paleta = None;
                        self.ir_a_vista(Vista::Tuneles);
                    }
                    Some(AccionPaleta::NuevoTunel) => {
                        self.paleta = None;
                        self.ir_a_vista(Vista::Tuneles);
                        self.nuevo_tunel();
                    }
                    Some(AccionPaleta::Persistentes(accion)) => {
                        let accion = accion.clone();
                        self.paleta = None;
                        self.accion_paleta_persistentes(accion);
                    }
                    Some(AccionPaleta::Snippets(accion)) => {
                        let accion = accion.clone();
                        self.paleta = None;
                        self.accion_paleta_snippets(accion);
                    }
                    Some(AccionPaleta::Lanzar(accion)) => {
                        let accion = accion.clone();
                        self.paleta = None;
                        self.accion_paleta_lanzar(accion);
                    }
                    Some(AccionPaleta::Archivos(accion)) => {
                        let accion = accion.clone();
                        self.paleta = None;
                        self.accion_paleta_archivos(accion);
                    }
                    Some(AccionPaleta::ApagarServidor) => {
                        self.paleta = None;
                        self.dialogo = Some(Dialogo::Confirmar {
                            titulo: "APAGAR SERVIDOR".to_string(),
                            lineas: self.lineas_de_apagar_servidor(),
                            peligro: true,
                            accion: AccionDialogo::ApagarServidor,
                        });
                    }
                    Some(AccionPaleta::IrASincronizacion) => {
                        self.paleta = None;
                        self.ir_a_sincronizacion();
                    }
                    Some(AccionPaleta::SincronizarAhora) => {
                        self.paleta = None;
                        self.sincronizar_ahora();
                    }
                    Some(AccionPaleta::IrAConflictos) => {
                        self.paleta = None;
                        self.ir_a_conflictos();
                    }
                    Some(AccionPaleta::AbrirEnRejilla) => {
                        self.paleta = None;
                        self.dialogo = Some(Dialogo::Rejilla(rejilla::EstadoRejilla::nuevo(
                            &self.hosts,
                            &self.grupos,
                        )));
                    }
                    Some(AccionPaleta::Disposicion) => {
                        self.paleta = None;
                        if self.vista != Vista::Sesion && !self.pestanas.is_empty() {
                            self.ir_a_sesion();
                        }
                        if self.vista == Vista::Sesion {
                            self.cambiar_disposicion_paneles();
                        }
                    }
                    Some(AccionPaleta::Historial) => {
                        self.paleta = None;
                        self.ir_a_sesion();
                        if self.vista == Vista::Sesion {
                            self.abrir_historial(false);
                        }
                    }
                    Some(AccionPaleta::BuscarHistorial) => {
                        self.paleta = None;
                        self.ir_a_sesion();
                        if self.vista == Vista::Sesion {
                            self.abrir_historial(true);
                        }
                    }
                    Some(AccionPaleta::Enlaces) => {
                        self.paleta = None;
                        self.ir_a_sesion();
                        if self.vista == Vista::Sesion {
                            self.abrir_enlaces();
                        }
                    }
                    Some(AccionPaleta::EscrituraVarios) => {
                        self.paleta = None;
                        self.ir_a_sesion();
                        if self.vista == Vista::Sesion {
                            self.alternar_escritura_varios();
                        }
                    }
                    Some(AccionPaleta::SesionesTmux) => {
                        self.paleta = None;
                        if self.pestanas.is_empty() {
                            self.mensaje("no hay ninguna sesión abierta", true);
                        } else {
                            self.ir_a_vista(Vista::Sesiones);
                            self.pedir_lista_tmux();
                        }
                    }
                    Some(AccionPaleta::DesbloquearLlavero) => {
                        self.paleta = None;
                        self.paleta_desbloquear_llavero();
                    }
                    Some(AccionPaleta::BloquearLlavero) => {
                        self.paleta = None;
                        self.bloquear_llavero();
                    }
                    Some(AccionPaleta::CambiarFraseLlavero) => {
                        self.paleta = None;
                        self.paleta_dialogo_llavero(llavero::ModoLlavero::Cambiar);
                    }
                    Some(AccionPaleta::BorrarLlavero) => {
                        self.paleta = None;
                        self.paleta_dialogo_llavero(llavero::ModoLlavero::Borrar);
                    }
                    Some(AccionPaleta::InstalarFilaDeTeclas) => {
                        self.paleta = None;
                        self.paleta_instalar_fila_de_teclas();
                    }
                    None => {}
                }
            }
            KeyCode::Up => {
                paleta.seleccion = paleta.seleccion.saturating_sub(1);
            }
            KeyCode::Down => {
                if paleta.seleccion + 1 < paleta.filtradas.len() {
                    paleta.seleccion += 1;
                }
            }
            KeyCode::PageUp => {
                paleta.seleccion = paleta.seleccion.saturating_sub(pagina);
            }
            KeyCode::PageDown => {
                paleta.seleccion =
                    (paleta.seleccion + pagina).min(paleta.filtradas.len().saturating_sub(1));
            }
            _ => {
                if paleta.consulta.manejar_tecla(&tecla) {
                    paleta.recalcular();
                }
            }
        }
    }

    fn ir_a_hosts(&mut self) {
        self.salir_de_sesion_si_hace_falta();
        self.vista = Vista::Hosts;
        self.ficha = None;
        self.paleta = None;
    }

    /// F3: con pestaña activa va a la última usada; sin ella, a la lista de
    /// sesiones del servidor para retomar la que se quiera.
    fn ir_a_sesion(&mut self) {
        if self.servidor_caido || self.servidor_incompatible.is_some() {
            self.vista_previa = Some(self.vista);
            self.vista = Vista::Sesiones;
            return;
        }
        match self.pestana_activa {
            Some(_) if !self.pestanas.is_empty() => {
                self.vista_previa = Some(self.vista);
                self.vista = Vista::Sesion;
                if let Some(sesion_id) = self.pestana_activa_id() {
                    self.limpiar_actividad(sesion_id);
                }
                self.adjuntar_pestaña_activa();
            }
            _ => {
                self.vista_previa = Some(self.vista);
                self.vista = Vista::Sesiones;
                if self.seleccion_sesiones >= self.pestanas.len() {
                    self.seleccion_sesiones = self.pestanas.len().saturating_sub(1);
                }
            }
        }
    }

    /// Salir de la vista Sesión deja la pestaña en el servidor.
    fn salir_de_sesion_si_hace_falta(&mut self) {
        if self.vista == Vista::Sesion {
            self.dejar_vista_sesion();
        }
    }

    /// Cambia de vista comprobando antes si la ficha tiene cambios.
    fn ir_a_vista(&mut self, vista: Vista) {
        if self.ficha.as_ref().is_some_and(|ficha| ficha.sucio()) {
            self.dialogo = Some(Dialogo::Confirmar {
                titulo: "DESCARTAR CAMBIOS".to_string(),
                lineas: vec!["Hay cambios sin guardar. ¿Descartarlos?".to_string()],
                peligro: true,
                accion: AccionDialogo::DescartarFichaHacia(vista),
            });
            return;
        }
        self.salir_de_sesion_si_hace_falta();
        match vista {
            Vista::Flota => self.entrar_en_flota(),
            Vista::Hosts => self.ir_a_hosts(),
            Vista::Sesion => self.ir_a_sesion(),
            Vista::Sesiones => self.vista = Vista::Sesiones,
            Vista::Identidades => self.ir_a_identidades(),
            Vista::Registro => self.ir_a_registro(),
            Vista::Ficha => self.vista = vista,
            // Archivos y Transferencias se abren con `abrir_archivos`, que
            // necesita saber con qué host.
            Vista::Archivos | Vista::Transferencias => self.abrir_archivos(None),
            Vista::Tuneles => self.ir_a_tuneles(),
            Vista::Snippets => self.ir_a_snippets(),
            Vista::Resultados => self.ir_a_resultados(),
            Vista::Sincronizacion => self.ir_a_sincronizacion(),
            Vista::Conflictos => self.ir_a_conflictos(),
            Vista::Servicios => self.abrir_servicios(None),
            Vista::Agentes => self.abrir_agentes(),
        }
    }

    // ---------------------------------------------------------------- túneles

    /// Entra en la vista Túneles releyendo las filas de `TUNELES`.
    fn ir_a_tuneles(&mut self) {
        self.salir_de_sesion_si_hace_falta();
        // Volver a pulsar F6 no debe pisar el destino al que vuelve `q`.
        if self.vista != Vista::Tuneles {
            self.vista_previa = Some(self.vista);
        }
        self.vista = Vista::Tuneles;
        self.ficha = None;
        self.paleta = None;
        self.recargar_tuneles();
    }

    /// `q`/`Esc`: vuelve a la vista de la que se salió sin tocar el servidor.
    fn volver_de_tuneles(&mut self) {
        let destino = match self.vista_previa {
            // La ficha se cierra al entrar en Túneles, así que volver a ella
            // sin ficha dejaría la pantalla en blanco y el teclado mudo.
            Some(Vista::Ficha) if self.ficha.is_none() => Vista::Hosts,
            Some(vista)
                if !matches!(
                    vista,
                    Vista::Tuneles | Vista::Archivos | Vista::Transferencias
                ) =>
            {
                vista
            }
            _ => Vista::Hosts,
        };
        match destino {
            Vista::Flota => self.entrar_en_flota(),
            Vista::Hosts => self.ir_a_hosts(),
            Vista::Sesion => self.ir_a_sesion(),
            otro => self.vista = otro,
        }
    }

    /// Relee `TUNELES` y ajusta la selección a lo que quede.
    pub fn recargar_tuneles(&mut self) {
        // La tabla va ordenada por host y nombre: renombrar un túnel lo mueve
        // de sitio, así que la selección se reancla por id (como en Hosts) y no
        // por índice, o el resaltado acabaría sobre otro túnel.
        let seleccionado = self.tunel_seleccionado().map(|tunel| tunel.id);
        match self.almacen.listar_tuneles() {
            Ok(tuneles) => self.tuneles = tuneles,
            Err(error) => {
                self.mensaje(error.to_string(), true);
                return;
            }
        }
        // El mapa de estados solo guarda lo que sigue definido.
        let definidos: HashSet<i64> = self.tuneles.iter().map(|tunel| tunel.id).collect();
        self.tuneles_activos
            .retain(|tunel_id, _| definidos.contains(tunel_id));
        if let Some(id) = seleccionado {
            self.seleccionar_tunel_id(id);
        }
        let total = self.tuneles_visibles().len();
        if self.seleccion_tunel >= total {
            self.seleccion_tunel = total.saturating_sub(1);
        }
        let altura = self.disposicion.filas(Lista::Tuneles);
        self.ajustar_tuneles(altura, total);
    }

    /// Deja seleccionado el túnel con ese id, si sigue en la lista visible.
    fn seleccionar_tunel_id(&mut self, tunel_id: i64) {
        if let Some(indice) = self
            .tuneles_visibles()
            .iter()
            .position(|tunel| tunel.id == tunel_id)
        {
            self.seleccion_tunel = indice;
        }
    }

    /// Túneles definidos que pasan el filtro incremental de la vista.
    pub fn tuneles_visibles(&self) -> Vec<&Tunel> {
        let consulta = modelo::normalizar_busqueda(&self.filtro_tuneles);
        let tokens: Vec<&str> = consulta.split_whitespace().collect();
        if tokens.is_empty() {
            return self.tuneles.iter().collect();
        }
        self.tuneles
            .iter()
            .filter(|tunel| {
                let pajar = modelo::normalizar_busqueda(&format!(
                    "{} {} {} {} {} {}",
                    tunel.nombre,
                    tunel.host_nombre,
                    tunel.escucha,
                    tunel.destino.as_deref().unwrap_or(""),
                    tunel.tipo.etiqueta(),
                    tunel.tipo.como_texto(),
                ));
                tokens.iter().all(|token| pajar.contains(token))
            })
            .collect()
    }

    pub fn tunel_seleccionado(&self) -> Option<&Tunel> {
        self.tuneles_visibles().get(self.seleccion_tunel).copied()
    }

    /// Túneles definidos de un host, en el orden de la tabla. Es lo que pinta
    /// el bloque «Túneles» de la ficha.
    pub fn tuneles_de_host(&self, host_id: i64) -> Vec<&Tunel> {
        self.tuneles
            .iter()
            .filter(|tunel| tunel.host_id == host_id)
            .collect()
    }

    /// Estado en vivo de un túnel: sin entrada en el mapa, inactivo.
    pub fn estado_de(&self, tunel_id: i64) -> protocolo::EstadoTunelRemoto {
        self.tuneles_activos
            .get(&tunel_id)
            .map(|info| info.estado)
            .unwrap_or(protocolo::EstadoTunelRemoto::Inactivo)
    }

    /// Guarda la lista difundida por el servidor: es completa, así que
    /// sustituye a la anterior.
    fn actualizar_tuneles(&mut self, lista: Vec<protocolo::InfoTunel>) {
        self.tuneles_activos = lista
            .into_iter()
            .map(|info| (info.tunel_id, info))
            .collect();
        self.sucio = true;
    }

    /// Pide una operación de túnel al servidor y la deja anotada como en vuelo.
    pub fn pedir_tunel(&mut self, tunel_id: i64, que: PeticionTunel) {
        if let Some(motivo) = self.motivo_servidor_incompatible() {
            self.mensaje(motivo, true);
            return;
        }
        if self.servidor_caido {
            self.mensaje("el servidor de sesiones ha caído; relánzalo primero", true);
            return;
        }
        self.siguiente_peticion_tunel += 1;
        let peticion_id = self.siguiente_peticion_tunel;
        self.peticiones_tunel.insert(peticion_id, que);
        let mensaje = match que {
            PeticionTunel::Activar => protocolo::MensajeCliente::ActivarTunel {
                tunel_id,
                peticion_id,
            },
            PeticionTunel::Parar => protocolo::MensajeCliente::PararTunel {
                tunel_id,
                peticion_id,
            },
            PeticionTunel::Relanzar => protocolo::MensajeCliente::RelanzarTunel {
                tunel_id,
                peticion_id,
            },
        };
        self.servidor.enviar(mensaje);
    }

    /// Avisa al servidor de que `TUNELES` ha cambiado en este host: relee la
    /// tabla y para lo que ya no exista o haya cambiado.
    fn avisar_recarga_tuneles(&mut self, host_id: i64) {
        self.servidor
            .enviar(protocolo::MensajeCliente::RecargarTuneles { host_id });
    }

    /// Deja la fila seleccionada de la lista de túneles dentro de la ventana.
    fn ajustar_tuneles(&mut self, altura: usize, total: usize) {
        let altura = altura.max(1);
        if self.seleccion_tunel < self.desplazamiento_tuneles {
            self.desplazamiento_tuneles = self.seleccion_tunel;
        }
        if self.seleccion_tunel >= self.desplazamiento_tuneles + altura {
            self.desplazamiento_tuneles = self.seleccion_tunel + 1 - altura;
        }
        if self.desplazamiento_tuneles + altura > total {
            self.desplazamiento_tuneles = total.saturating_sub(altura);
        }
    }

    /// Teclas de la vista Túneles.
    fn tecla_tuneles(&mut self, tecla: KeyEvent) {
        let total = self.tuneles_visibles().len();
        let altura = self.disposicion.filas(Lista::Tuneles);
        if self.filtro_tuneles_activo {
            match tecla.code {
                KeyCode::Esc => {
                    self.filtro_tuneles.clear();
                    self.filtro_tuneles_activo = false;
                    self.seleccion_tunel = 0;
                    self.desplazamiento_tuneles = 0;
                    return;
                }
                KeyCode::Enter => {
                    self.filtro_tuneles_activo = false;
                    return;
                }
                KeyCode::Up => {
                    self.seleccion_tunel = self.seleccion_tunel.saturating_sub(1);
                    self.ajustar_tuneles(altura, total);
                    return;
                }
                KeyCode::Down => {
                    if total > 0 {
                        self.seleccion_tunel = (self.seleccion_tunel + 1).min(total - 1);
                    }
                    self.ajustar_tuneles(altura, total);
                    return;
                }
                _ => {
                    if manejar_texto(&mut self.filtro_tuneles, tecla) {
                        self.seleccion_tunel = 0;
                        self.desplazamiento_tuneles = 0;
                    }
                    return;
                }
            }
        }
        match tecla.code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.seleccion_tunel = self.seleccion_tunel.saturating_sub(1);
                self.ajustar_tuneles(altura, total);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if total > 0 {
                    self.seleccion_tunel = (self.seleccion_tunel + 1).min(total - 1);
                }
                self.ajustar_tuneles(altura, total);
            }
            KeyCode::PageUp => {
                self.seleccion_tunel = self.seleccion_tunel.saturating_sub(altura);
                self.ajustar_tuneles(altura, total);
            }
            KeyCode::PageDown => {
                self.seleccion_tunel = (self.seleccion_tunel + altura).min(total.saturating_sub(1));
                self.ajustar_tuneles(altura, total);
            }
            KeyCode::Home => {
                self.seleccion_tunel = 0;
                self.ajustar_tuneles(altura, total);
            }
            KeyCode::End => {
                self.seleccion_tunel = total.saturating_sub(1);
                self.ajustar_tuneles(altura, total);
            }
            KeyCode::Char(' ') => self.alternar_tunel_seleccionado(),
            KeyCode::Char('r') => self.relanzar_tunel_seleccionado(),
            KeyCode::Char('n') => self.nuevo_tunel(),
            KeyCode::Char('e') => self.editar_tunel_seleccionado(),
            KeyCode::Char('x') => self.borrar_tunel_seleccionado(),
            KeyCode::Char('a') => self.alternar_automatico_tunel(),
            KeyCode::Enter => self.detalle_tunel(),
            KeyCode::Char('/') => {
                self.filtro_tuneles_activo = true;
                self.filtro_tuneles.clear();
                self.seleccion_tunel = 0;
                self.desplazamiento_tuneles = 0;
            }
            KeyCode::Esc => {
                if self.filtro_tuneles.is_empty() {
                    self.volver_de_tuneles();
                } else {
                    self.filtro_tuneles.clear();
                    self.seleccion_tunel = 0;
                    self.desplazamiento_tuneles = 0;
                }
            }
            KeyCode::Char('q') => self.volver_de_tuneles(),
            KeyCode::Char('?') => self.ayuda = true,
            _ => {}
        }
    }

    /// `Espacio`: activa un inactivo, para lo que esté en marcha y descarta el
    /// error de un caído (la fila vuelve a inactivo).
    fn alternar_tunel_seleccionado(&mut self) {
        let Some(tunel) = self.tunel_seleccionado().cloned() else {
            return;
        };
        self.alternar_tunel(tunel.id);
    }

    /// Activa un túnel inactivo o para el que está en marcha. Parar corta las
    /// conexiones abiertas, así que con alguna en curso se avisa antes.
    fn alternar_tunel(&mut self, tunel_id: i64) {
        if self.estado_de(tunel_id) == protocolo::EstadoTunelRemoto::Inactivo {
            self.pedir_tunel(tunel_id, PeticionTunel::Activar);
            return;
        }
        let conexiones = self
            .tuneles_activos
            .get(&tunel_id)
            .map(|info| info.conexiones)
            .unwrap_or(0);
        if conexiones > 0 {
            let nombre = self
                .tuneles
                .iter()
                .find(|tunel| tunel.id == tunel_id)
                .map(|tunel| tunel.nombre.clone())
                .unwrap_or_default();
            self.dialogo = Some(Dialogo::Confirmar {
                titulo: "Parar túnel".to_string(),
                lineas: vec![
                    format!("«{nombre}» tiene {conexiones} conexión(es) abierta(s)."),
                    "Se cortarán al pararlo. ¿Seguir?".to_string(),
                ],
                peligro: true,
                accion: AccionDialogo::PararTunel(tunel_id),
            });
            return;
        }
        self.pedir_tunel(tunel_id, PeticionTunel::Parar);
    }

    /// `r`: relanza un túnel caído.
    fn relanzar_tunel_seleccionado(&mut self) {
        let Some(tunel) = self.tunel_seleccionado().cloned() else {
            return;
        };
        if self.estado_de(tunel.id) != protocolo::EstadoTunelRemoto::Caido {
            self.mensaje("ese túnel no está caído: espacio lo activa o lo para", true);
            return;
        }
        self.pedir_tunel(tunel.id, PeticionTunel::Relanzar);
    }

    /// `n`: diálogo de túnel nuevo, con el host que esté seleccionado.
    fn nuevo_tunel(&mut self) {
        if self.hosts.is_empty() {
            self.mensaje("no hay hosts: crea uno antes de definir un túnel", true);
            return;
        }
        let host_id = self
            .host_seleccionado()
            .map(|host| host.id)
            .or_else(|| self.hosts.first().map(|host| host.id));
        self.dialogo = Some(Dialogo::Tunel {
            estado: FormularioTunel::nuevo(&self.hosts, host_id),
        });
    }

    /// Abre el formulario de un túnel ya definido (`e`).
    fn abrir_formulario_tunel(&mut self, id: i64, relanzar_al_guardar: bool) {
        let Some(tunel) = self.tuneles.iter().find(|tunel| tunel.id == id) else {
            return;
        };
        let mut estado = FormularioTunel::desde(tunel, &self.hosts);
        estado.relanzar_al_guardar = relanzar_al_guardar;
        self.dialogo = Some(Dialogo::Tunel { estado });
    }

    /// `e`: si el túnel está en marcha hay que pararlo antes de editarlo.
    fn editar_tunel_seleccionado(&mut self) {
        if let Some(tunel) = self.tunel_seleccionado().cloned() {
            self.editar_tunel(tunel);
        }
    }

    /// Lo comparten la vista Túneles (`e`) y el bloque Túneles de la ficha.
    fn editar_tunel(&mut self, tunel: Tunel) {
        if self.estado_de(tunel.id).en_marcha() {
            self.dialogo = Some(Dialogo::Confirmar {
                titulo: "EDITAR TÚNEL".to_string(),
                lineas: vec![
                    format!(
                        "«{}» está en marcha y hay que pararlo para editarlo.",
                        tunel.nombre
                    ),
                    "Al guardar se ofrecerá volver a levantarlo.".to_string(),
                ],
                peligro: false,
                accion: AccionDialogo::EditarTunelActivo(tunel.id),
            });
        } else {
            self.abrir_formulario_tunel(tunel.id, false);
        }
    }

    /// `x`: borra la fila; el servidor para el túnel si estaba vivo.
    fn borrar_tunel_seleccionado(&mut self) {
        if let Some(tunel) = self.tunel_seleccionado().cloned() {
            self.confirmar_borrado_tunel(tunel);
        }
    }

    /// Lo comparten la vista Túneles (`x`) y el bloque Túneles de la ficha.
    fn confirmar_borrado_tunel(&mut self, tunel: Tunel) {
        let mut lineas = vec![format!("¿Borrar el túnel «{}»?", tunel.nombre)];
        match self.estado_de(tunel.id) {
            protocolo::EstadoTunelRemoto::Inactivo => {}
            protocolo::EstadoTunelRemoto::Caido => {
                lineas.push("Está caído: se descartará su error.".to_string());
            }
            estado => lineas.push(format!("Está {}: se parará antes.", estado.texto())),
        }
        self.dialogo = Some(Dialogo::Confirmar {
            titulo: "BORRAR TÚNEL".to_string(),
            lineas,
            peligro: true,
            accion: AccionDialogo::BorrarTunel {
                id: tunel.id,
                host_id: tunel.host_id,
            },
        });
    }

    /// `a`: alterna el alta automática del túnel seleccionado.
    fn alternar_automatico_tunel(&mut self) {
        if let Some(tunel) = self.tunel_seleccionado().cloned() {
            self.alternar_automatico_de(tunel);
        }
    }

    /// Lo comparten la vista Túneles (`a`) y el bloque Túneles de la ficha.
    fn alternar_automatico_de(&mut self, tunel: Tunel) {
        let automatico = !tunel.automatico;
        match self.almacen.alternar_tunel_automatico(tunel.id, automatico) {
            Ok(()) => {
                self.recargar_tuneles();
                self.avisar_recarga_tuneles(tunel.host_id);
                self.mensaje(
                    format!(
                        "«{}» {}",
                        tunel.nombre,
                        if automatico {
                            "se levantará con la primera sesión"
                        } else {
                            "ya no se levanta solo"
                        }
                    ),
                    false,
                );
            }
            Err(error) => self.mensaje(error.to_string(), true),
        }
    }

    /// `↵`: detalle del túnel seleccionado.
    fn detalle_tunel(&mut self) {
        let Some(tunel) = self.tunel_seleccionado().cloned() else {
            return;
        };
        let info = self.tuneles_activos.get(&tunel.id).cloned();
        let estado = info
            .as_ref()
            .map(|info| info.estado)
            .unwrap_or(protocolo::EstadoTunelRemoto::Inactivo);
        let mut lineas = vec![
            format!(
                "Host        {}",
                crate::ui::snippets::limpio(&tunel.host_nombre)
            ),
            format!(
                "Tipo        {} · {}",
                tunel.tipo.etiqueta(),
                tunel.tipo.directiva()
            ),
            format!(
                "Escucha     {}",
                crate::ui::tuneles::tramo(&tunel, info.as_ref())
            ),
            format!(
                "Estado      {}",
                if info.is_some() {
                    estado.texto().to_string()
                } else {
                    "inactivo (no está en el servidor)".to_string()
                }
            ),
            format!(
                "Origen      {}",
                info.as_ref()
                    .map(crate::ui::tuneles::texto_origen)
                    .unwrap_or_else(|| "\u{2014}".to_string())
            ),
            format!("Automático  {}", if tunel.automatico { "sí" } else { "no" }),
        ];
        match info.as_ref().and_then(|info| info.desde) {
            Some(desde) => lineas.push(format!(
                "Desde       {} · {}",
                crate::ui::tuneles::hora_de(desde),
                crate::ui::sesion::formatear_duracion(
                    (chrono::Utc::now().timestamp() - desde).max(0) as u64
                )
            )),
            None => lineas.push("Desde       \u{2014}".to_string()),
        }
        if let Some(info) = &info {
            lineas.push(format!(
                "Conexiones  {} abiertas ({} aceptadas)",
                info.conexiones, info.aceptadas
            ));
            lineas.push(format!(
                "Tráfico     \u{2193} {}   \u{2191} {}",
                crate::archivos::tamano_legible(info.bytes_bajados),
                crate::archivos::tamano_legible(info.bytes_subidos)
            ));
            // El error viene del servidor y puede ser largo: saneado y partido
            // a lo ancho del diálogo (que no parte líneas), para que se vea
            // entero como en el panel inferior.
            let error = info
                .ultimo_error
                .as_deref()
                .map(crate::ui::snippets::limpio)
                .unwrap_or_else(|| "\u{2014}".to_string());
            for (indice, trozo) in crate::ui::snippets::partir(&error, 68 - 14)
                .into_iter()
                .enumerate()
            {
                let rotulo = if indice == 0 { "Último error" } else { "" };
                lineas.push(format!("{rotulo:<14}{trozo}"));
            }
        }
        if estado == protocolo::EstadoTunelRemoto::Caido {
            lineas.push(String::new());
            lineas.push("r relanzar   espacio descartar el error".to_string());
        }
        // En modo ASCII, sin flechas, puntos medios ni rayas.
        let ascii = self.tema.ascii;
        self.dialogo = Some(Dialogo::Detalle {
            titulo: crate::ui::disposicion::adaptar(
                &format!("TÚNEL · {}", crate::ui::snippets::limpio(&tunel.nombre)),
                ascii,
            ),
            lineas: lineas
                .iter()
                .map(|linea| crate::ui::disposicion::adaptar(linea, ascii))
                .collect(),
            tunel_caido: (estado == protocolo::EstadoTunelRemoto::Caido).then_some(tunel.id),
        });
    }

    /// Guarda el formulario. Devuelve `false` si hay que dejarlo abierto.
    fn guardar_tunel(&mut self, estado: &FormularioTunel) -> bool {
        // Un puerto que no se pueda leer no se convierte en 0 a espaldas del
        // usuario: el 0 significa «el que quede libre» y cambiaría el túnel.
        if puerto(&estado.escucha_puerto.texto).is_none() {
            self.mensaje(
                "el puerto de la escucha tiene que estar entre 1 y 65535 (0 = el que quede libre)",
                true,
            );
            return false;
        }
        if estado.tipo.lleva_destino() && !estado.destino_direccion.texto.trim().is_empty() {
            match puerto(&estado.destino_puerto.texto) {
                Some(puerto) if puerto > 0 => {}
                _ => {
                    self.mensaje(
                        "el puerto del destino tiene que estar entre 1 y 65535",
                        true,
                    );
                    return false;
                }
            }
        }
        let datos = estado.datos();
        if let Err(motivo) = modelo::validar_tunel(&datos) {
            self.mensaje(motivo, true);
            return false;
        }
        let guardado = match estado.id {
            Some(id) => self.almacen.actualizar_tunel(id, &datos).map(|()| id),
            None => self.almacen.crear_tunel(&datos),
        };
        let id = match guardado {
            Ok(id) => id,
            Err(error) => {
                self.mensaje(error.to_string(), true);
                return false;
            }
        };
        self.recargar_tuneles();
        self.avisar_recarga_tuneles(datos.host_id);
        if estado.relanzar_al_guardar {
            self.dialogo = Some(Dialogo::Confirmar {
                titulo: "TÚNEL EDITADO".to_string(),
                lineas: vec!["¿volver a levantarlo ahora?".to_string()],
                peligro: false,
                accion: AccionDialogo::ActivarTunel(id),
            });
        } else {
            self.mensaje(format!("túnel «{}» guardado", datos.nombre), false);
        }
        true
    }

    // ------------------------------------------------------------- identidades

    fn ir_a_identidades(&mut self) {
        self.vista = Vista::Identidades;
        self.ficha = None;
        self.paleta = None;
        self.refrescar_identidades();
        self.recargar_identidades();
    }

    fn recargar_identidades(&mut self) {
        match self.almacen.listar_identidades(true) {
            Ok(identidades) => self.identidades_bd = identidades,
            Err(error) => warn!("no se pudieron cargar las identidades: {error}"),
        }
        self.uso_identidades.clear();
        for identidad in &self.identidades_bd {
            if let Ok(nombres) = self
                .almacen
                .hosts_que_usan_identidad(identidad, &self.rutas.hogar)
            {
                self.uso_identidades.insert(identidad.id, nombres);
            }
        }
        let total = self.identidades_visibles().len();
        if self.seleccion_identidad >= total && total > 0 {
            self.seleccion_identidad = total - 1;
        }
        self.refrescar_opciones_identidad();
    }

    pub fn identidades_visibles(&self) -> Vec<&crate::modelo::Identidad> {
        self.identidades_bd
            .iter()
            .filter(|identidad| self.ver_revocadas || !identidad.revocada())
            .collect()
    }

    pub fn identidad_seleccionada(&self) -> Option<&crate::modelo::Identidad> {
        self.identidades_visibles()
            .get(self.seleccion_identidad)
            .copied()
    }

    fn mover_seleccion_identidad(&mut self, delta: i32) {
        let total = self.identidades_visibles().len() as i32;
        if total == 0 {
            return;
        }
        let nueva = (self.seleccion_identidad as i32 + delta).clamp(0, total - 1);
        self.seleccion_identidad = nueva as usize;
    }

    fn tecla_identidades(&mut self, tecla: KeyEvent) {
        let total = self.identidades_visibles().len();
        match tecla.code {
            KeyCode::Char('j') | KeyCode::Down => self.mover_seleccion_identidad(1),
            KeyCode::Char('k') | KeyCode::Up => self.mover_seleccion_identidad(-1),
            KeyCode::PageDown => {
                let pagina = self.disposicion.filas(Lista::Identidades) as i32;
                self.mover_seleccion_identidad(pagina);
            }
            KeyCode::PageUp => {
                let pagina = self.disposicion.filas(Lista::Identidades) as i32;
                self.mover_seleccion_identidad(-pagina);
            }
            KeyCode::Home => self.seleccion_identidad = 0,
            KeyCode::End => self.seleccion_identidad = total.saturating_sub(1),
            KeyCode::Enter => {
                // El detalle completo en diálogo: con la vista baja el panel
                // inferior está plegado y esta es la forma de verlo.
                let ascii = self.tema.ascii;
                let detalle = self.identidad_seleccionada().map(|identidad| {
                    (
                        crate::ui::identidades::titulo_detalle(identidad, ascii),
                        crate::ui::identidades::lineas_detalle(self, identidad, ascii),
                    )
                });
                if let Some((titulo, lineas)) = detalle {
                    self.dialogo = Some(Dialogo::Detalle {
                        titulo,
                        lineas,
                        tunel_caido: None,
                    });
                }
            }
            KeyCode::Char('n') => {
                self.dialogo = Some(Dialogo::GenerarClave {
                    estado: EstadoGeneracion::nuevo(),
                });
            }
            KeyCode::Char('i') => {
                if self.identidad_seleccionada().is_some_and(|identidad| {
                    identidad.origen == crate::modelo::OrigenIdentidad::Token
                }) {
                    self.mensaje(
                        "las claves -sk se usan a través del agente; no se importan como fichero",
                        true,
                    );
                } else {
                    self.dialogo = Some(Dialogo::EntradaTexto {
                        titulo: "IMPORTAR CLAVE".to_string(),
                        etiqueta: "Ruta".to_string(),
                        campo: CampoTexto::nuevo("~/.ssh/"),
                        accion: EntradaTextoAccion::ImportarClave,
                    });
                }
            }
            KeyCode::Char('c') => self.copiar_publica_identidad(),
            KeyCode::Char('e') => {
                if let Some(identidad) = self.identidad_seleccionada() {
                    self.dialogo = Some(Dialogo::EntradaTexto {
                        titulo: "ALIAS DE LA IDENTIDAD".to_string(),
                        etiqueta: "Alias".to_string(),
                        campo: CampoTexto::nuevo(identidad.alias.clone()),
                        accion: EntradaTextoAccion::EditarAliasIdentidad(identidad.id),
                    });
                }
            }
            KeyCode::Char('x') => self.alternar_revocacion_identidad(),
            KeyCode::Char('s') => {
                self.refrescar_identidades();
                self.mensaje("reescaneando ~/.ssh y el agente…", false);
            }
            KeyCode::Char('v') => {
                self.ver_revocadas = !self.ver_revocadas;
                let total = self.identidades_visibles().len();
                if self.seleccion_identidad >= total {
                    self.seleccion_identidad = total.saturating_sub(1);
                }
            }
            KeyCode::Char('?') => self.ayuda = true,
            KeyCode::Char('q') => self.intentar_salir(),
            _ => {}
        }
    }

    fn alternar_revocacion_identidad(&mut self) {
        let Some(identidad) = self.identidad_seleccionada() else {
            return;
        };
        let id = identidad.id;
        let alias = identidad.alias.clone();
        if identidad.revocada() {
            match self.almacen.reactivar_identidad(id) {
                Ok(()) => {
                    self.mensaje(format!("identidad «{alias}» reactivada"), false);
                    self.recargar_identidades();
                }
                Err(error) => self.mensaje(error.to_string(), true),
            }
            return;
        }
        let hosts = self
            .almacen
            .hosts_que_usan_identidad(identidad, &self.rutas.hogar)
            .unwrap_or_default();
        self.dialogo = Some(Dialogo::Confirmar {
            titulo: "REVOCAR IDENTIDAD".to_string(),
            lineas: vec![
                format!("¿Revocar «{alias}»?"),
                format!("{} host(s) pasarán a identidad auto.", hosts.len()),
                "La clave seguirá en ~/.ssh y en el agente.".to_string(),
                "MAGI no borra ficheros ni quita claves del agente.".to_string(),
            ],
            peligro: true,
            accion: AccionDialogo::RevocarIdentidad(id),
        });
    }

    fn copiar_publica_identidad(&mut self) {
        let Some(identidad) = self.identidad_seleccionada() else {
            return;
        };
        let huella = identidad.huella.clone();
        let ruta = identidad.ruta.clone();
        let texto = ruta
            .as_deref()
            .and_then(|ruta| crate::identidades::publica_de(std::path::Path::new(ruta)))
            .or_else(|| {
                self.identidades.agente.as_ref().and_then(|claves| {
                    claves
                        .iter()
                        .find(|clave| clave.huella == huella)
                        .and_then(|clave| clave.clave.to_openssh().ok())
                })
            });
        match texto {
            // Por la única vía de copia; si no se puede, ella abre el diálogo
            // con la línea para copiarla a mano.
            Some(texto) => self.copiar(texto, portapapeles::ParaQue::ClavePublica),
            None => self.mensaje("no se pudo obtener la clave pública", true),
        }
    }

    fn abrir_olvido_contrasena(&mut self, host_id: i64) {
        let host = match self.almacen.obtener_host(host_id) {
            Ok(host) => host,
            Err(error) => {
                self.mensaje(error.to_string(), true);
                return;
            }
        };
        if !host.identidad_ref.usa_llavero() {
            self.mensaje("ese host no usa el llavero del sistema", true);
            return;
        }
        let usuario = host.usuario.clone().unwrap_or_else(usuario_local);
        self.dialogo = Some(Dialogo::Confirmar {
            titulo: "OLVIDAR CONTRASEÑA".to_string(),
            lineas: vec![
                format!(
                    "¿Borrar la contraseña de «{}» del llavero del sistema?",
                    host.nombre
                ),
                "El host volverá a pedirla en la próxima conexión.".to_string(),
            ],
            peligro: true,
            accion: AccionDialogo::OlvidarContrasena {
                host_id,
                nombre: host.nombre,
                usuario,
            },
        });
    }

    fn abrir_generacion(&mut self) {
        self.dialogo = Some(Dialogo::GenerarClave {
            estado: EstadoGeneracion::nuevo(),
        });
    }

    /// Devuelve `true` si la generación se lanzó (el diálogo se puede cerrar).
    fn lanzar_generacion(&mut self, estado: &EstadoGeneracion) -> bool {
        let nombre = estado.fichero.texto.trim().to_string();
        if nombre.is_empty() {
            self.mensaje("el nombre de fichero no puede estar vacío", true);
            return false;
        }
        if estado.frase.texto != estado.repetir.texto {
            self.mensaje("las frases no coinciden", true);
            return false;
        }
        let ruta = self.rutas.dir_ssh().join(&nombre);
        if ruta.exists() || crate::identidades::ruta_publica(&ruta).exists() {
            self.mensaje(
                format!("ya existe {}; elige otro nombre", ruta.display()),
                true,
            );
            return false;
        }
        let peticion = crate::identidades::PeticionGeneracion {
            dir_ssh: self.rutas.dir_ssh(),
            nombre,
            tipo: if estado.rsa {
                crate::identidades::TipoClave::Rsa4096
            } else {
                crate::identidades::TipoClave::Ed25519
            },
            comentario: estado.comentario.texto.clone(),
            frase: Zeroizing::new(estado.frase.texto.clone()),
            anadir_agente: estado.agente,
            copiar_publica: estado.copiar,
        };
        let tx = self.eventos_tx.clone();
        self.runtime.spawn(async move {
            let resultado = crate::identidades::generar(peticion).await;
            let _ = tx.send(Evento::ClaveGenerada(resultado));
        });
        self.mensaje("generando clave…", false);
        true
    }

    fn evento_clave_generada(
        &mut self,
        resultado: Result<crate::identidades::ClaveGenerada, String>,
    ) {
        let clave = match resultado {
            Ok(clave) => clave,
            Err(motivo) => {
                self.mensaje(motivo, true);
                return;
            }
        };
        let origen = if clave.en_agente {
            crate::modelo::OrigenIdentidad::Agente
        } else {
            crate::modelo::OrigenIdentidad::Fichero
        };
        let ruta = clave.ruta.display().to_string();
        match self.almacen.crear_identidad(
            &clave.tipo,
            &clave.huella,
            origen,
            Some(&ruta),
            clave.comentario.as_deref(),
        ) {
            Ok(id) => self.anotar(
                crate::registro::CLAVE_GENERADA,
                None,
                Some(id),
                &format!("{} {} → {ruta}", clave.tipo, acorta_huella(&clave.huella)),
                ResultadoRegistro::Ok,
            ),
            Err(error) => self.mensaje(error.to_string(), true),
        }
        self.recargar_identidades();
        let mut texto = format!("clave {} generada en {ruta}", clave.tipo);
        if let Some(aviso) = &clave.aviso_agente {
            texto.push_str(" · ");
            texto.push_str(aviso);
        } else if clave.en_agente {
            texto.push_str(" · añadida al agente");
        }
        let aviso = clave.aviso_agente.is_some();
        self.mensaje(texto.clone(), aviso);
        if clave.solicito_copia {
            // Añade «pública copiada al portapapeles» al resumen o, si no se
            // pudo, abre el diálogo con la línea para copiarla a mano. En el
            // escritorio la copia ya la intentó la tarea de generación (la
            // interfaz no espera a la herramienta del sistema); en Termux va
            // por la única vía de copia.
            self.publica_generada(
                clave.publica,
                clave.copiada,
                clave.fallo_copia,
                texto,
                aviso,
            );
        }
    }

    fn importar_clave(&mut self, ruta: std::path::PathBuf, frase: Option<Zeroizing<String>>) {
        match crate::identidades::leer_clave(&ruta, frase.as_deref().map(String::as_str)) {
            crate::identidades::LecturaClave::Ok(clave) => {
                let origen = if clave.tipo.ends_with("-sk") {
                    crate::modelo::OrigenIdentidad::Token
                } else {
                    crate::modelo::OrigenIdentidad::Fichero
                };
                let sincronizada = crate::almacen::identidades::ClaveSincronizada {
                    tipo: clave.tipo.clone(),
                    huella: clave.huella.clone(),
                    origen,
                    ruta: Some(clave.ruta.display().to_string()),
                    comentario: clave.comentario.clone(),
                };
                if let Err(error) = self.almacen.sincronizar_identidades(&[sincronizada]) {
                    self.mensaje(error.to_string(), true);
                    return;
                }
                let identidad_id = self
                    .almacen
                    .identidad_por_huella(&clave.huella)
                    .ok()
                    .flatten()
                    .map(|identidad| identidad.id);
                self.anotar(
                    crate::registro::CLAVE_IMPORTADA,
                    None,
                    identidad_id,
                    &format!(
                        "{} {} ← {}",
                        clave.tipo,
                        acorta_huella(&clave.huella),
                        clave.ruta.display()
                    ),
                    ResultadoRegistro::Ok,
                );
                self.recargar_identidades();
                self.mensaje(
                    format!("clave importada: {} ({})", clave.ruta.display(), clave.tipo),
                    false,
                );
            }
            crate::identidades::LecturaClave::NecesitaFrase => {
                self.dialogo = Some(Dialogo::FraseImportacion {
                    ruta,
                    campo: CampoTexto::default(),
                });
            }
            crate::identidades::LecturaClave::Error(motivo) => self.mensaje(motivo, true),
        }
    }

    // ------------------------------------------------------------------- flota

    fn cargar_sondeos(&mut self) {
        match self.almacen.sondeos_por_host() {
            Ok(mapa) => self.sondeos = mapa,
            Err(error) => warn!("no se pudieron cargar los sondeos: {error}"),
        }
        let ids: Vec<i64> = self.hosts.iter().map(|host| host.id).collect();
        for id in ids {
            if let Ok(ultimos) = self.almacen.ultimos_sondeos(id, 2) {
                if ultimos.len() == 2 {
                    if let Some(tasa) = flota::estado::tasa_red(&ultimos[0], &ultimos[1]) {
                        self.tasas_red.insert(id, tasa);
                    }
                }
            }
        }
    }

    fn entrar_en_flota(&mut self) {
        self.vista = Vista::Flota;
        self.ficha = None;
        self.paleta = None;
        self.ultimo_auto = Instant::now();
        let ids: Vec<i64> = self
            .hosts
            .iter()
            .filter(|host| self.necesita_sondeo(host.id))
            .map(|host| host.id)
            .collect();
        if !ids.is_empty() {
            self.sondear_hosts(ids);
        }
    }

    fn necesita_sondeo(&self, host_id: i64) -> bool {
        // Un escritorio no se sondea: su estado es el de la última apertura.
        if self
            .hosts
            .iter()
            .find(|host| host.id == host_id)
            .is_some_and(|host| host.tipo.es_escritorio())
        {
            return false;
        }
        match self.sondeos.get(&host_id) {
            Some(sondeo) => flota::estado::antiguedad_segundos(&sondeo.fecha)
                .is_none_or(|segundos| segundos > 60.0),
            None => true,
        }
    }

    fn sondear_hosts(&mut self, ids: Vec<i64>) {
        if ids.is_empty() || !self.efectos_externos {
            return;
        }
        let todos: HashMap<i64, Host> = self
            .hosts
            .iter()
            .cloned()
            .map(|host| (host.id, host))
            .collect();
        let mut peticiones = Vec::new();
        for id in ids {
            if self.sondeando.contains(&id) {
                continue;
            }
            let Some(host) = todos.get(&id).cloned() else {
                continue;
            };
            // Los escritorios no se sondean (Fase 12).
            if host.tipo.es_escritorio() {
                continue;
            }
            self.sondeando.insert(id);
            peticiones.push(self.peticion_de_sondeo(host, &todos));
        }
        if peticiones.is_empty() {
            return;
        }
        self.sondeo_total = peticiones.len();
        self.sondeo_hechos = 0;
        let (tx, mut rx) = mpsc::unbounded_channel::<Sondeo>();
        let eventos = self.eventos_tx.clone();
        self.runtime.spawn(async move {
            while let Some(sondeo) = rx.recv().await {
                if eventos.send(Evento::Sondeo(sondeo)).is_err() {
                    break;
                }
            }
        });
        // Los hosts con sesión viva van por el servidor; el resto, efímeros.
        let con_sesion: HashSet<i64> = self
            .pestanas
            .iter()
            .filter(|pestaña| pestaña.estado == EstadoSesionRemota::Abierta)
            .map(|pestaña| pestaña.host_id)
            .collect();
        flota::lanzar_lote(
            &self.runtime,
            peticiones,
            tx,
            con_sesion,
            self.servidor.clone(),
        );
    }

    /// Todo lo necesario para sondear un host (Flota y MELCHIOR-1).
    fn peticion_de_sondeo(&self, host: Host, todos: &HashMap<i64, Host>) -> PeticionSondeo {
        PeticionSondeo {
            servicios: modelo::servicios_de(&host),
            host,
            todos_los_hosts: todos.clone(),
            known_hosts: self.rutas.fichero_known_hosts(),
            dir_ssh: self.rutas.dir_ssh(),
            hogar: self.rutas.hogar.clone(),
            usuario_local: usuario_local(),
            motores: self.config.servicios.contenedores.clone(),
            llavero: self.llavero.clone(),
        }
    }

    /// Sondeo de un lote de Flota: cuenta para el progreso y se registra.
    fn sondeo_recibido(&mut self, sondeo: Sondeo) {
        // Un sondeo que falló por el llavero cerrado deja la marca (Fase 17).
        self.nota_llavero_necesitado(sondeo.error.as_deref());
        self.sondeando.remove(&sondeo.host_id);
        self.sondeo_hechos = self.sondeo_hechos.saturating_add(1);
        self.registrar_sondeo(sondeo);
    }

    /// Guarda un sondeo (de Flota o de la deliberación): tasa de red,
    /// anotaciones de caída y recuperación, base de datos y último conocido.
    fn registrar_sondeo(&mut self, sondeo: Sondeo) {
        if let Some(anterior) = self.sondeos.get(&sondeo.host_id) {
            if let Some(tasa) = flota::estado::tasa_red(&sondeo, anterior) {
                self.tasas_red.insert(sondeo.host_id, tasa);
            }
        }
        // R12: el registro solo anota las transiciones de caída, no cada
        // refresco de un host caído.
        let (estado_previo, _) = flota::estado::evaluar(
            self.sondeos.get(&sondeo.host_id),
            &self.config.flota.umbrales,
        );
        let (estado_nuevo, _) = flota::estado::evaluar(Some(&sondeo), &self.config.flota.umbrales);
        if estado_nuevo == flota::estado::EstadoFlota::Caida
            && estado_previo != flota::estado::EstadoFlota::Caida
        {
            let motivo = sondeo
                .error
                .clone()
                .unwrap_or_else(|| "error de sondeo".to_string());
            self.anotar(
                crate::registro::SONDEO_FALLIDO,
                Some(sondeo.host_id),
                None,
                &motivo,
                ResultadoRegistro::Error,
            );
        } else if estado_previo == flota::estado::EstadoFlota::Caida
            && estado_nuevo != flota::estado::EstadoFlota::Caida
        {
            self.anotar(
                crate::registro::SONDEO_RECUPERADO,
                Some(sondeo.host_id),
                None,
                "el host responde de nuevo",
                ResultadoRegistro::Ok,
            );
        }
        if let Err(error) = self.almacen.guardar_sondeo(&sondeo) {
            warn!("no se pudo guardar el sondeo: {error}");
        }
        self.sondeos.insert(sondeo.host_id, sondeo);
    }

    /// Índices de `hosts` visibles en Flota con el filtro actual.
    pub fn hosts_flota(&self) -> Vec<usize> {
        self.hosts
            .iter()
            .enumerate()
            .filter(|(_, host)| {
                self.filtro.trim().is_empty() || modelo::coincide(host, &self.filtro)
            })
            .map(|(indice, _)| indice)
            .collect()
    }

    pub fn host_flota_seleccionado(&self) -> Option<&Host> {
        let indices = self.hosts_flota();
        indices
            .get(self.seleccion_flota)
            .and_then(|indice| self.hosts.get(*indice))
    }

    fn tecla_flota(&mut self, tecla: KeyEvent) {
        if tecla.code == KeyCode::Char('u') && !self.filtro_activo {
            match self.host_flota_seleccionado() {
                Some(host) if host.tipo.es_ssh() => {
                    let host_id = host.id;
                    self.abrir_servicios(Some(host_id));
                }
                Some(host) => self.mensaje(
                    format!("«{}» es un escritorio: no tiene servicios", host.nombre),
                    true,
                ),
                None => {}
            }
            return;
        }
        if tecla.code == KeyCode::Char('s') && !self.filtro_activo {
            if let Some(host_id) = self.host_flota_seleccionado().map(|host| host.id) {
                self.abrir_archivos(Some(host_id));
            }
            return;
        }
        if !self.filtro_activo
            && !tecla
                .modifiers
                .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
        {
            if tecla.code == KeyCode::Char('!') {
                match self.host_flota_seleccionado() {
                    Some(host) if host.tipo.es_ssh() => {
                        self.paleta_snippets_de_host(host.id);
                    }
                    Some(host) => self.mensaje(
                        format!("«{}» es un escritorio: no ejecuta snippets", host.nombre),
                        true,
                    ),
                    None => {}
                }
                return;
            }
            // Atajos de `[flota.atajos]` (solo teclas que Flota no usa y solo
            // en hosts SSH: un escritorio no ejecuta snippets).
            if let KeyCode::Char(caracter) = tecla.code {
                let con_atajo = self
                    .atajos_flota()
                    .iter()
                    .any(|(tecla, _)| *tecla == caracter);
                let ssh = self
                    .host_flota_seleccionado()
                    .is_some_and(|host| host.tipo.es_ssh());
                if con_atajo && !ssh {
                    self.mensaje("los atajos de Flota no se ejecutan en un escritorio", true);
                    return;
                }
                if self.ejecutar_atajo_flota(caracter) {
                    return;
                }
            }
        }
        if self.filtro_activo {
            match tecla.code {
                KeyCode::Esc => {
                    self.filtro.clear();
                    self.filtro_activo = false;
                    self.seleccion_flota = 0;
                    return;
                }
                KeyCode::Enter => {
                    self.filtro_activo = false;
                    return;
                }
                KeyCode::Up => {
                    self.seleccion_flota = self.seleccion_flota.saturating_sub(1);
                    return;
                }
                KeyCode::Down => {
                    let total = self.hosts_flota().len();
                    if self.seleccion_flota + 1 < total {
                        self.seleccion_flota += 1;
                    }
                    return;
                }
                _ => {
                    if manejar_texto(&mut self.filtro, tecla) {
                        self.seleccion_flota = 0;
                    }
                    return;
                }
            }
        }
        let total = self.hosts_flota().len();
        match tecla.code {
            KeyCode::Char('j') | KeyCode::Down => {
                if self.seleccion_flota + 1 < total {
                    self.seleccion_flota += 1;
                }
            }
            KeyCode::Char('k') | KeyCode::Up => {
                self.seleccion_flota = self.seleccion_flota.saturating_sub(1);
            }
            KeyCode::PageDown => {
                let pagina = self.disposicion.filas(Lista::Flota);
                self.seleccion_flota = (self.seleccion_flota + pagina).min(total.saturating_sub(1));
            }
            KeyCode::PageUp => {
                let pagina = self.disposicion.filas(Lista::Flota);
                self.seleccion_flota = self.seleccion_flota.saturating_sub(pagina);
            }
            KeyCode::Home => self.seleccion_flota = 0,
            KeyCode::End => self.seleccion_flota = total.saturating_sub(1),
            KeyCode::Enter => {
                if let Some(host) = self.host_flota_seleccionado() {
                    self.conectar(host.id);
                }
            }
            KeyCode::Char('r') => match self.host_flota_seleccionado() {
                Some(host) if host.tipo.es_escritorio() => self.mensaje(
                    "un escritorio no se sondea: su estado es el de la última apertura",
                    false,
                ),
                Some(host) => {
                    let id = host.id;
                    self.sondear_hosts(vec![id]);
                    self.mensaje("sondeando…", false);
                }
                None => {}
            },
            KeyCode::Char('R') => {
                let ids: Vec<i64> = self
                    .hosts_flota()
                    .iter()
                    .filter_map(|indice| self.hosts.get(*indice))
                    .filter(|host| !host.tipo.es_escritorio())
                    .map(|host| host.id)
                    .collect();
                if !ids.is_empty() {
                    self.mensaje(format!("sondeando {} hosts…", ids.len()), false);
                    self.sondear_hosts(ids);
                }
            }
            KeyCode::Char('/') => {
                self.filtro_activo = true;
                self.filtro.clear();
                self.seleccion_flota = 0;
                // El filtro se escribe en la lista: en estrecho se queda a la
                // vista también al terminar.
                if self.disposicion.estrecho() {
                    self.panel_flota = PanelFlota::Lista;
                }
            }
            // En estrecho se ve un solo panel: `Tab` alterna lista y detalle.
            // En normal se ven los dos y no hace nada.
            KeyCode::Tab | KeyCode::BackTab if self.disposicion.estrecho() => {
                self.panel_flota = match self.panel_flota {
                    PanelFlota::Lista => PanelFlota::Detalle,
                    PanelFlota::Detalle => PanelFlota::Lista,
                };
            }
            KeyCode::Char('e') => {
                if let Some(id) = self.host_flota_seleccionado().map(|host| host.id) {
                    self.abrir_ficha(Some(id));
                }
            }
            KeyCode::Char('a') => {
                self.auto_refresco = !self.auto_refresco;
                self.ultimo_auto = Instant::now();
                if self.auto_refresco {
                    let segundos = self.config.flota.auto_refresco_seg.max(15);
                    self.mensaje(format!("auto-refresco cada {segundos} s"), false);
                } else {
                    self.mensaje("auto-refresco desactivado", false);
                }
            }
            // Nueva sesión persistente en el host seleccionado (Fase 16).
            KeyCode::Char('N') => match self.host_flota_seleccionado() {
                Some(host) if host.tipo.es_ssh() => {
                    let host_id = host.id;
                    self.abrir_dialogo_nueva_sesion(Some(host_id));
                }
                Some(host) => self.mensaje(
                    format!(
                        "«{}» es un escritorio: no tiene sesiones persistentes",
                        host.nombre
                    ),
                    true,
                ),
                None => self.abrir_dialogo_nueva_sesion(None),
            },
            KeyCode::Char('?') => self.ayuda = true,
            KeyCode::Char('q') => self.intentar_salir(),
            KeyCode::Esc if !self.filtro.is_empty() => {
                self.filtro.clear();
                self.seleccion_flota = 0;
            }
            _ => {}
        }
    }

    // ----------------------------------------------------------------- registro

    fn ir_a_registro(&mut self) {
        self.vista = Vista::Registro;
        self.ficha = None;
        self.paleta = None;
        self.recargar_registro();
    }

    fn recargar_registro(&mut self) {
        let filtro = self.registro.filtro.clone();
        match self.almacen.listar_registro(&filtro, REGISTRO_PAGINA, 0) {
            Ok(entradas) => self.registro.entradas = entradas,
            Err(error) => {
                self.mensaje(error.to_string(), true);
                return;
            }
        }
        match self.almacen.contar_registro(&filtro) {
            Ok(total) => self.registro.total = total,
            Err(error) => self.mensaje(error.to_string(), true),
        }
        if self.registro.seleccion >= self.registro.entradas.len() {
            self.registro.seleccion = self.registro.entradas.len().saturating_sub(1);
        }
    }

    fn cargar_mas_registro(&mut self) {
        let cargadas = self.registro.entradas.len() as i64;
        if cargadas >= self.registro.total || self.registro.total == 0 {
            return;
        }
        let filtro = self.registro.filtro.clone();
        match self
            .almacen
            .listar_registro(&filtro, REGISTRO_PAGINA, cargadas)
        {
            Ok(mas) => self.registro.entradas.extend(mas),
            Err(error) => self.mensaje(error.to_string(), true),
        }
    }

    fn mover_seleccion_registro(&mut self, delta: i32) {
        if self.registro.entradas.is_empty() {
            return;
        }
        let total = self.registro.entradas.len() as i32;
        let nueva = (self.registro.seleccion as i32 + delta).clamp(0, total - 1) as usize;
        self.registro.seleccion = nueva;
        if self.registro.seleccion + 1 >= self.registro.entradas.len() {
            self.cargar_mas_registro();
        }
    }

    fn tecla_registro(&mut self, tecla: KeyEvent) {
        if self.registro.texto_activo {
            match tecla.code {
                KeyCode::Esc => {
                    self.registro.filtro.texto.clear();
                    self.registro.campo.limpiar();
                    self.registro.texto_activo = false;
                    self.recargar_registro();
                }
                KeyCode::Enter => {
                    self.registro.filtro.texto = self.registro.campo.texto.clone();
                    self.registro.texto_activo = false;
                    self.recargar_registro();
                }
                KeyCode::Up => self.mover_seleccion_registro(-1),
                KeyCode::Down => self.mover_seleccion_registro(1),
                _ => {
                    if self.registro.campo.manejar_tecla(&tecla) {
                        self.registro.filtro.texto = self.registro.campo.texto.clone();
                        self.recargar_registro();
                    }
                }
            }
            return;
        }
        match tecla.code {
            KeyCode::Char('j') | KeyCode::Down => self.mover_seleccion_registro(1),
            KeyCode::Char('k') | KeyCode::Up => self.mover_seleccion_registro(-1),
            KeyCode::PageDown => {
                let pagina = self.disposicion.filas(Lista::Registro) as i32;
                self.mover_seleccion_registro(pagina);
            }
            KeyCode::PageUp => {
                let pagina = self.disposicion.filas(Lista::Registro) as i32;
                self.mover_seleccion_registro(-pagina);
            }
            KeyCode::Home => {
                self.registro.seleccion = 0;
            }
            KeyCode::End => {
                self.registro.seleccion = self.registro.entradas.len().saturating_sub(1);
                self.cargar_mas_registro();
            }
            KeyCode::Enter => self.abrir_detalle_registro(),
            KeyCode::Char('/') => {
                self.registro.texto_activo = true;
                self.registro.campo = CampoTexto::nuevo(self.registro.filtro.texto.clone());
            }
            KeyCode::Char('t') => {
                self.registro.filtro.ciclo_tipo();
                self.recargar_registro();
            }
            KeyCode::Char('p') => self.abrir_purga_registro(),
            KeyCode::Char('x') => self.abrir_exportacion_registro(),
            KeyCode::Char('?') => self.ayuda = true,
            KeyCode::Esc if !self.registro.filtro.texto.is_empty() => {
                self.registro.filtro.texto.clear();
                self.recargar_registro();
            }
            _ => {}
        }
    }

    fn abrir_detalle_registro(&mut self) {
        use crate::ui::snippets::{limpio, partir};
        let Some(entrada) = self.registro.entrada_seleccionada() else {
            return;
        };
        let opcional = |texto: Option<&str>| texto.map(limpio).unwrap_or_else(|| "—".to_string());
        let mut lineas = vec![
            format!(
                "Fecha:     {}",
                crate::ui::registro::formatear_fecha_larga(&entrada.fecha)
            ),
            format!("Tipo:      {}", limpio(&entrada.tipo)),
            format!("Host:      {}", opcional(entrada.host_nombre.as_deref())),
            format!(
                "Identidad: {}",
                opcional(entrada.identidad_alias.as_deref())
            ),
            format!("Resultado: {}", entrada.resultado.como_texto()),
            String::new(),
        ];
        // El detalle entero, saneado y partido a lo ancho del diálogo (que no
        // parte líneas): el panel inferior enseña varias líneas y el diálogo
        // no puede enseñar menos. Se respetan sus saltos de línea.
        let detalle = crate::snippets::salida::texto_limpio(entrada.detalle.as_bytes());
        for parrafo in detalle.lines() {
            lineas.extend(partir(parrafo, 68));
        }
        // Una deliberación enseña sus comprobaciones, de `DELIBERACIONES`.
        if entrada.tipo.starts_with("deliberacion_") {
            if let Some(id) = crate::deliberacion::id_en_detalle(&entrada.detalle) {
                lineas.push(String::new());
                match self.almacen.obtener_deliberacion(id) {
                    Ok(deliberacion) => {
                        lineas.extend(crate::deliberacion::lineas_detalle(&deliberacion, 68))
                    }
                    Err(_) => lineas.push(format!("La deliberación #{id} ya no existe.")),
                }
            }
        }
        // En modo ASCII, sin flechas, puntos medios, rayas ni marcas.
        let ascii = self.tema.ascii;
        self.dialogo = Some(Dialogo::Detalle {
            tunel_caido: None,
            titulo: "DETALLE DEL REGISTRO".to_string(),
            lineas: lineas
                .iter()
                .map(|linea| crate::ui::disposicion::adaptar(linea, ascii))
                .collect(),
        });
    }

    fn abrir_purga_registro(&mut self) {
        let corte = corte_purga();
        let total = self.almacen.contar_registro_anterior(&corte).unwrap_or(0);
        let legible = crate::ui::registro::formatear_fecha_larga(&corte);
        self.dialogo = Some(Dialogo::Confirmar {
            titulo: "PURGAR REGISTRO".to_string(),
            lineas: vec![
                format!("Se borrarán {total} entradas anteriores a {legible}."),
                "Las entradas del registro nunca se editan; solo se purgan.".to_string(),
                "¿Purgar?".to_string(),
            ],
            peligro: true,
            accion: AccionDialogo::PurgarRegistro(corte),
        });
    }

    fn abrir_exportacion_registro(&mut self) {
        let nombre = format!(
            "magi-registro-{}.csv",
            chrono::Local::now().format("%Y%m%d")
        );
        let ruta = self.rutas.hogar.join(nombre);
        self.dialogo = Some(Dialogo::ExportarRegistro {
            estado: ExportacionRegistro {
                json: false,
                campo: CampoTexto::nuevo(ruta.display().to_string()),
                foco: 1,
            },
        });
    }

    fn ejecutar_exportacion_registro(&mut self, json: bool, ruta: &str) {
        let ruta = conexion::cliente::expandir_home(ruta, &self.rutas.hogar);
        let entradas = match self.almacen.registro_para_exportar(None) {
            Ok(entradas) => entradas,
            Err(error) => {
                self.mensaje(error.to_string(), true);
                return;
            }
        };
        let resultado = if json {
            crate::registro::exportar_json(&ruta, &entradas)
        } else {
            crate::registro::exportar_csv(&ruta, &entradas)
        };
        match resultado {
            Ok(total) => {
                self.anotar(
                    crate::registro::EXPORTACION,
                    None,
                    None,
                    &format!("{total} entradas → {}", ruta.display()),
                    ResultadoRegistro::Ok,
                );
                self.mensaje(
                    format!("exportadas {total} entradas a {}", ruta.display()),
                    false,
                );
                if self.vista == Vista::Registro {
                    self.recargar_registro();
                }
            }
            Err(error) => self.mensaje(error.to_string(), true),
        }
    }

    // -------------------------------------------------------------------- teclas

    /// ¿Se está escribiendo en un campo de texto de la vista (no de un
    /// diálogo)? Los filtros en línea de Flota, Hosts, Agentes, Snippets,
    /// Servicios y sus logs, Registro, los paneles de Archivos y las sesiones
    /// persistentes; la búsqueda del historial; y la ficha de un host, que es
    /// toda campos. Es el único sitio que lo sabe: lo que llega sin que nadie
    /// lo pida (FIN DE LA VÍA LIBRE) no sale encima mientras tanto, porque se
    /// llevaría las teclas.
    #[must_use]
    pub fn escribiendo_texto(&self) -> bool {
        let en_la_vista = match self.vista {
            Vista::Flota | Vista::Hosts => self.filtro_activo,
            Vista::Ficha => self.ficha.is_some(),
            Vista::Agentes => self.agentes.filtrando,
            Vista::Snippets => self.snippets.filtro_activo,
            Vista::Servicios => {
                self.servicios.filtro_activo
                    || self
                        .servicios
                        .logs
                        .as_ref()
                        .is_some_and(|logs| logs.filtro_activo)
            }
            Vista::Registro => self.registro.texto_activo,
            Vista::Archivos => self
                .archivos
                .as_ref()
                .is_some_and(|estado| estado.local.filtro_activo || estado.remoto.filtro_activo),
            Vista::Sesiones => self.persistentes.filtrando,
            _ => false,
        };
        en_la_vista
            || self
                .historial
                .as_ref()
                .is_some_and(|historial| historial.editando)
    }

    fn procesar_tecla(&mut self, tecla: KeyEvent) {
        if tecla.kind == KeyEventKind::Release {
            return;
        }
        // Un aviso de la cola de la barra (Termux) sobrevive a las teclas
        // hasta su visibilidad mínima (Fase 17).
        self.borrar_mensaje_por_tecla();
        if self.dialogo.is_some() {
            self.tecla_dialogo(tecla);
            self.restaurar_dialogo_apilado();
            return;
        }
        if self.paleta.is_some() {
            self.tecla_paleta(tecla);
            return;
        }
        if self.ayuda {
            let pagina = self.disposicion.filas(Lista::Ayuda);
            match tecla.code {
                KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q') => self.ayuda = false,
                KeyCode::Up | KeyCode::Char('k') => {
                    self.desplazamiento_ayuda = self.desplazamiento_ayuda.saturating_sub(1);
                }
                KeyCode::Down | KeyCode::Char('j') => self.desplazamiento_ayuda += 1,
                KeyCode::PageUp => {
                    self.desplazamiento_ayuda = self.desplazamiento_ayuda.saturating_sub(pagina);
                }
                KeyCode::PageDown => self.desplazamiento_ayuda += pagina,
                _ => {}
            }
            return;
        }
        // Los diálogos propios de Servicios son modales sobre la vista (también
        // cuando se abren desde la ficha) y se atienden antes del aviso de
        // tamaño (el aviso se pinta debajo).
        if let Some(dialogo) = self.servicios.dialogo.take() {
            self.tecla_dialogo_servicio(dialogo, tecla);
            self.vigilar_salida_de_servicios();
            return;
        }
        // Por debajo del mínimo se ve el aviso en lugar de la vista: solo
        // valen `q`, `F1`-`F8` y `Ctrl+P` (en Sesión todo va al remoto). Los
        // diálogos, la paleta y la ayuda se pintan encima y ya se han atendido.
        // Una deliberación tapada por el aviso solo se puede cancelar con
        // `Esc`, también en Sesión: cualquier otra tecla iría a un diálogo que
        // no se ve (y `Ctrl+K` ejecuta).
        let tecla = if self.disposicion.aviso && self.deliberacion.is_some() {
            if tecla.code != KeyCode::Esc {
                return;
            }
            tecla
        } else if self.disposicion.aviso && self.vista != Vista::Sesion {
            let permitida = match tecla.code {
                KeyCode::Char('q') | KeyCode::F(1..=8) => true,
                KeyCode::Char('p') => tecla.modifiers.contains(KeyModifiers::CONTROL),
                _ => false,
            };
            if !permitida {
                return;
            }
            if self.vista == Vista::Ficha && tecla.code == KeyCode::Char('q') {
                // En la ficha `q` es un carácter: con el aviso significa salir,
                // salvo con cambios sin guardar, que se perderían con una `s`
                // o un `↵` tecleados a ciegas en la confirmación. Para salir
                // con cambios quedan `F1`-`F8`, que confirman igual.
                if self.ficha.as_ref().is_some_and(|ficha| ficha.sucio()) {
                    return;
                }
                KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE)
            } else {
                tecla
            }
        } else {
            tecla
        };
        if self.deliberacion.is_some() {
            self.tecla_deliberacion(tecla);
            // Si la deliberación salió del panel de agentes de la pestaña y
            // acaba de cerrarse, el panel vuelve en el mismo paso.
            self.desaparcar_panel_agentes();
            return;
        }
        if self.vista == Vista::Sesion {
            self.tecla_sesion(tecla);
            return;
        }
        match tecla.code {
            KeyCode::F(2) => {
                if self.ficha.as_ref().is_some_and(|ficha| ficha.sucio()) {
                    self.dialogo = Some(Dialogo::Confirmar {
                        titulo: "DESCARTAR CAMBIOS".to_string(),
                        lineas: vec!["Hay cambios sin guardar. ¿Descartarlos?".to_string()],
                        peligro: true,
                        accion: AccionDialogo::DescartarFicha,
                    });
                } else {
                    self.ir_a_hosts();
                }
                return;
            }
            KeyCode::F(3) => {
                if self.ficha.as_ref().is_some_and(|ficha| ficha.sucio()) {
                    self.dialogo = Some(Dialogo::Confirmar {
                        titulo: "DESCARTAR CAMBIOS".to_string(),
                        lineas: vec!["Hay cambios sin guardar. ¿Descartarlos?".to_string()],
                        peligro: true,
                        accion: AccionDialogo::DescartarFicha,
                    });
                } else {
                    self.ir_a_sesion();
                }
                return;
            }
            KeyCode::F(1) => {
                self.ir_a_vista(Vista::Flota);
                return;
            }
            KeyCode::F(5) => {
                self.ir_a_vista(Vista::Identidades);
                return;
            }
            KeyCode::F(7) => {
                self.ir_a_vista(Vista::Registro);
                return;
            }
            KeyCode::F(4) => {
                self.abrir_archivos(None);
                return;
            }
            KeyCode::F(6) => {
                self.ir_a_vista(Vista::Tuneles);
                return;
            }
            KeyCode::F(8) => {
                self.ir_a_vista(Vista::Snippets);
                return;
            }
            KeyCode::F(9) => {
                self.abrir_servicios(None);
                return;
            }
            // Agentes de IA (Fase 18). En Termux `F11` no llega: `prefijo a` y
            // la paleta.
            KeyCode::F(11) => {
                self.ir_a_vista(Vista::Agentes);
                return;
            }
            KeyCode::Char('p') if tecla.modifiers.contains(KeyModifiers::CONTROL) => {
                self.abrir_paleta();
                return;
            }
            _ => {}
        }
        // `?` abre la ayuda también en Archivos, Transferencias y Sesiones: la
        // barra termina en «? más» cuando no caben todos los atajos. En
        // Archivos no mientras se escribe un filtro o hay aviso pendiente.
        if tecla.code == KeyCode::Char('?')
            && match self.vista {
                Vista::Transferencias | Vista::Sesiones => true,
                Vista::Agentes => !self.agentes.filtrando,
                Vista::Servicios => {
                    !self.servicios.filtro_activo
                        && self
                            .servicios
                            .logs
                            .as_ref()
                            .is_none_or(|logs| !logs.filtro_activo)
                }
                Vista::Archivos => self.archivos.as_ref().is_some_and(|estado| {
                    estado.aviso.is_none()
                        && !estado.local.filtro_activo
                        && !estado.remoto.filtro_activo
                }),
                _ => false,
            }
        {
            self.ayuda = true;
            return;
        }
        match self.vista {
            Vista::Archivos => self.tecla_archivos(tecla),
            Vista::Transferencias => self.tecla_transferencias(tecla),
            Vista::Flota => self.tecla_flota(tecla),
            Vista::Hosts => self.tecla_hosts(tecla),
            Vista::Ficha => self.tecla_ficha(tecla),
            Vista::Sesion => {}
            Vista::Sesiones => self.tecla_sesiones(tecla),
            Vista::Identidades => self.tecla_identidades(tecla),
            Vista::Registro => self.tecla_registro(tecla),
            Vista::Tuneles => self.tecla_tuneles(tecla),
            Vista::Snippets => self.tecla_snippets(tecla),
            Vista::Resultados => self.tecla_resultados(tecla),
            Vista::Sincronizacion => self.tecla_sincronizacion(tecla),
            Vista::Conflictos => self.tecla_conflictos(tecla),
            Vista::Servicios => self.tecla_servicios(tecla),
            Vista::Agentes => self.tecla_agentes(tecla),
        }
    }

    /// Vista Sesiones: lista de sesiones del servidor (F3 sin pestaña activa).
    fn tecla_sesiones(&mut self, tecla: KeyEvent) {
        // El bloque «Persistentes» (Fase 16) maneja sus teclas si tiene el foco.
        if self.tecla_persistentes_sesiones(tecla) {
            return;
        }
        match tecla.code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.seleccion_sesiones = self.seleccion_sesiones.saturating_sub(1);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if self.seleccion_sesiones + 1 < self.pestanas.len() {
                    self.seleccion_sesiones += 1;
                }
            }
            KeyCode::Enter => {
                // Adjuntar y entrar en la pestaña.
                if self.seleccion_sesiones < self.pestanas.len() {
                    self.pestana_activa = Some(self.seleccion_sesiones);
                    self.vista_previa = Some(Vista::Sesiones);
                    self.vista = Vista::Sesion;
                    self.adjuntar_pestaña_activa();
                    if let Some(sesion_id) = self.pestana_activa_id() {
                        self.limpiar_actividad(sesion_id);
                    }
                }
            }
            KeyCode::Char('t') => self.pedir_lista_tmux(),
            KeyCode::Char('n') => self.abrir_paleta_conectar(),
            KeyCode::Char('r') => match self.pestana_seleccionada() {
                Some(pestana) if pestana.escritorio_id.is_some() => {
                    if let Some(escritorio_id) = pestana.escritorio_id {
                        self.reconectar_escritorio(escritorio_id);
                    }
                }
                Some(pestana) => self.reconectar_sesion(pestana.sesion_id),
                None => {}
            },
            KeyCode::Char('x') => match self.pestana_seleccionada() {
                Some(pestana) if pestana.escritorio_id.is_some() => {
                    if let Some(escritorio_id) = pestana.escritorio_id {
                        self.preguntar_cerrar_escritorio(escritorio_id);
                    }
                }
                Some(pestana) => {
                    let sesion_id = pestana.sesion_id;
                    self.dialogo = Some(Dialogo::Confirmar {
                        titulo: "CERRAR PESTAÑA".to_string(),
                        lineas: vec!["¿Cerrar la sesión remota?".to_string()],
                        peligro: true,
                        accion: AccionDialogo::CerrarPestana(sesion_id),
                    });
                }
                None => {}
            },
            KeyCode::Char('S') => {
                self.dialogo = Some(Dialogo::Confirmar {
                    titulo: "APAGAR SERVIDOR".to_string(),
                    lineas: self.lineas_de_apagar_servidor(),
                    peligro: true,
                    accion: AccionDialogo::ApagarServidor,
                });
            }
            KeyCode::Char('q') | KeyCode::Esc => {
                // Vuelta a la vista previa: si se abrió la lista desde una
                // pestaña, vuelve a ella (re-adjuntándola); si no, a Flota.
                let destino = self.vista_previa.unwrap_or(Vista::Flota);
                self.vista = match destino {
                    Vista::Sesion if !self.pestanas.is_empty() => {
                        if self.pestana_activa.is_none() {
                            self.pestana_activa = Some(self.pestanas.len() - 1);
                        }
                        self.adjuntar_pestaña_activa();
                        Vista::Sesion
                    }
                    Vista::Sesiones => Vista::Flota,
                    otro => otro,
                };
            }
            _ => {}
        }
    }

    /// Pestaña seleccionada en la vista Sesiones.
    fn pestana_seleccionada(&self) -> Option<&PestanaUI> {
        self.pestanas.get(self.seleccion_sesiones)
    }

    /// Abre un diálogo y lo deja listo para el próximo pintado (pruebas de
    /// pintado: los diálogos que no tienen un camino de teclas sencillo).
    #[doc(hidden)]
    pub fn abrir_dialogo(&mut self, dialogo: Dialogo) {
        self.dialogo = Some(dialogo);
        self.sucio = true;
        self.vigilar_modales();
    }

    /// Los diálogos informativos se desplazan con ↑ ↓ PgUp PgDn cuando no
    /// caben; los de formulario siguen al foco y se quedan con sus teclas.
    fn dialogo_desplazable(dialogo: &Dialogo) -> bool {
        matches!(
            dialogo,
            Dialogo::Confirmar { .. }
                | Dialogo::ServidorCaido { .. }
                | Dialogo::ServidorAnterior(_)
                | Dialogo::HuellaServidor { .. }
                | Dialogo::HuellaCambiadaServidor { .. }
                | Dialogo::HuellaDesconocida { .. }
                | Dialogo::HuellaCambiada { .. }
                | Dialogo::ResumenImportacion { .. }
                | Dialogo::ConflictoImportacion { .. }
                | Dialogo::Conflicto { .. }
                | Dialogo::Detalle { .. }
                | Dialogo::ImportacionBorrados { .. }
                | Dialogo::Edicion(_)
                // Certificado y credenciales también se desplazan con ↑↓
                // (el campo del certificado va fijo en el pie).
                | Dialogo::Escritorio(_)
                // La fila de teclas de Termux no tiene campos: si su texto no
                // cabe (a 40×12, por ejemplo), `↵` no puede instalar sin que
                // se pueda leer lo que va a hacer.
                | Dialogo::TeclasTermux(_)
        ) || matches!(dialogo, Dialogo::Llavero(llavero) if llavero.es_informativo())
            || matches!(dialogo, Dialogo::Agentes(agentes) if agentes.es_informativo())
    }

    /// ↑ ↓ PgUp PgDn sobre un diálogo informativo: mueven su desplazamiento
    /// dentro de lo que se vio en el último pintado. Devuelve si la tecla
    /// era de desplazamiento.
    fn desplazar_dialogo(&mut self, tecla: &KeyEvent) -> bool {
        if !self.dialogo.as_ref().is_some_and(Self::dialogo_desplazable) {
            return false;
        }
        let ventana = self.disposicion.lista(Lista::Modal).unwrap_or_default();
        let maximo = ventana.total.saturating_sub(ventana.filas);
        let pagina = self.disposicion.filas(Lista::Modal);
        let actual = self.desplazamiento_modal.min(maximo);
        self.desplazamiento_modal = match tecla.code {
            KeyCode::Up => actual.saturating_sub(1),
            KeyCode::Down => (actual + 1).min(maximo),
            KeyCode::PageUp => actual.saturating_sub(pagina),
            KeyCode::PageDown => (actual + pagina).min(maximo),
            _ => return false,
        };
        true
    }

    fn tecla_dialogo(&mut self, tecla: KeyEvent) {
        if self.desplazar_dialogo(&tecla) {
            return;
        }
        let Some(dialogo) = self.dialogo.take() else {
            return;
        };
        match dialogo {
            Dialogo::Aprobacion(dialogo) => self.tecla_dialogo_aprobacion(dialogo, tecla),
            Dialogo::Agentes(dialogo) => self.tecla_dialogo_agentes(*dialogo, tecla),
            Dialogo::PanelAgentes(panel) => self.tecla_panel_agentes(panel, tecla),
            Dialogo::Retencion(dialogo) => self.tecla_retencion(dialogo, tecla),
            Dialogo::Persistentes(dialogo) => self.tecla_dialogo_persistentes(dialogo, tecla),
            Dialogo::Llavero(dialogo) => self.tecla_dialogo_llavero(dialogo, tecla),
            Dialogo::TeclasTermux(dialogo) => self.tecla_dialogo_de_teclas(dialogo, tecla),
            Dialogo::Snippets(dialogo) => self.tecla_dialogo_snippets(dialogo, tecla),
            Dialogo::Ejecutar(dialogo) => self.tecla_dialogo_ejecutar(dialogo, tecla),
            Dialogo::Edicion(dialogo) => self.tecla_dialogo_edicion(dialogo, tecla),
            Dialogo::Permisos(dialogo) => self.tecla_dialogo_permisos(dialogo, tecla),
            Dialogo::Sincronizar(dialogo) => self.tecla_dialogo_sincronizar(dialogo, tecla),
            Dialogo::Guardadas(dialogo) => self.tecla_dialogo_guardadas(dialogo, tecla),
            Dialogo::ClaveSincronizacion {
                clave,
                qr,
                sincronizar_al_cerrar,
            } => match tecla.code {
                KeyCode::Char('s') | KeyCode::Char('S') | KeyCode::Enter => {
                    if sincronizar_al_cerrar {
                        self.solicitar_pasada();
                    }
                }
                KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                    // La operación (crear, quitar, rotar) ya se aplicó: al
                    // cerrar hay que exportar igualmente con la clave nueva y
                    // el estado de equipos al día.
                    if sincronizar_al_cerrar {
                        self.solicitar_pasada();
                    }
                }
                _ => {
                    self.dialogo = Some(Dialogo::ClaveSincronizacion {
                        clave,
                        qr,
                        sincronizar_al_cerrar,
                    });
                }
            },
            Dialogo::UnirEquipo {
                carpeta,
                equipos,
                mut campo,
                mut visible,
                error,
            } => match tecla.code {
                KeyCode::Esc => {}
                KeyCode::Tab | KeyCode::BackTab => {
                    visible = !visible;
                    self.dialogo = Some(Dialogo::UnirEquipo {
                        carpeta,
                        equipos,
                        campo,
                        visible,
                        error,
                    });
                }
                KeyCode::Enter => {
                    let texto = campo.texto.trim().to_string();
                    let equipos_dialogo = equipos.clone();
                    let carpeta_dialogo = carpeta.clone();
                    let error_dialogo = error.clone();
                    if texto.is_empty() {
                        self.dialogo = Some(Dialogo::UnirEquipo {
                            carpeta: carpeta_dialogo,
                            equipos: equipos_dialogo,
                            campo,
                            visible,
                            error: Some("pega la clave de sincronización".to_string()),
                        });
                    } else {
                        let _ = error_dialogo;
                        self.unir_equipo(&carpeta, &texto);
                    }
                }
                _ => {
                    campo.manejar_tecla(&tecla);
                    self.dialogo = Some(Dialogo::UnirEquipo {
                        carpeta,
                        equipos,
                        campo,
                        visible,
                        error,
                    });
                }
            },
            Dialogo::ImportacionBorrados { pendientes } => match tecla.code {
                KeyCode::Char('a') | KeyCode::Char('A') => {
                    self.solicitar_pasada_con(crate::sincronizacion::PoliticaBorrados::Aplicar);
                }
                KeyCode::Char('m') | KeyCode::Char('M') => {
                    self.solicitar_pasada_con(crate::sincronizacion::PoliticaBorrados::Mantener);
                }
                KeyCode::Esc => {
                    // Queda en pausa hasta que se decida desde la vista.
                }
                _ => {
                    self.dialogo = Some(Dialogo::ImportacionBorrados { pendientes });
                }
            },
            Dialogo::Conflicto {
                nombre,
                es_dir,
                lado_origen,
                tamano_origen,
                fecha_origen,
                tamano_destino,
                fecha_destino,
            } => {
                let decision = match tecla.code {
                    KeyCode::Char('s') => Some((protocolo::Politica::Sobrescribir, false)),
                    KeyCode::Char('o') => Some((protocolo::Politica::Omitir, false)),
                    KeyCode::Char('S') => Some((protocolo::Politica::Sobrescribir, true)),
                    KeyCode::Char('O') => Some((protocolo::Politica::Omitir, true)),
                    KeyCode::Esc => {
                        // Cancelar cancela toda la operación, no solo el
                        // elemento: no se encola nada.
                        if let Some(estado) = &mut self.archivos {
                            estado.operacion = None;
                        }
                        self.mensaje("operación cancelada", false);
                        self.dialogo = None;
                        return;
                    }
                    _ => {
                        self.dialogo = Some(Dialogo::Conflicto {
                            nombre,
                            es_dir,
                            lado_origen,
                            tamano_origen,
                            fecha_origen,
                            tamano_destino,
                            fecha_destino,
                        });
                        return;
                    }
                };
                self.dialogo = None;
                // El conflicto siguiente es otro diálogo aunque sea de la
                // misma variante: empieza arriba, con el nombre a la vista.
                self.desplazamiento_modal = 0;
                if let Some((politica, todos)) = decision {
                    let mut operacion = self
                        .archivos
                        .as_mut()
                        .and_then(|estado| estado.operacion.take());
                    if let Some(operacion) = &mut operacion {
                        if let Some(elemento) = operacion.elementos.get_mut(operacion.indice) {
                            elemento.politica = Some(politica);
                        }
                        if todos {
                            operacion.politica_global = Some(politica);
                        }
                        operacion.indice += 1;
                    }
                    if let Some(operacion) = operacion {
                        self.continuar_operacion(operacion);
                    }
                }
            }
            Dialogo::Confirmar {
                titulo,
                lineas,
                peligro,
                accion,
            } => match tecla.code {
                KeyCode::Char('s') | KeyCode::Char('S') | KeyCode::Enter => {
                    // Si la acción abre otra confirmación, empieza arriba.
                    self.desplazamiento_modal = 0;
                    self.ejecutar_accion(accion);
                }
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                    if matches!(accion, AccionDialogo::PegarVariasLineas) {
                        self.cancelar_pegado_en_espera();
                    }
                }
                _ => {
                    self.dialogo = Some(Dialogo::Confirmar {
                        titulo,
                        lineas,
                        peligro,
                        accion,
                    });
                }
            },
            Dialogo::Rejilla(mut estado) => match estado.manejar_tecla(&tecla) {
                rejilla::AccionRejilla::Nada => {
                    self.dialogo = Some(Dialogo::Rejilla(estado));
                }
                rejilla::AccionRejilla::Cancelar => {}
                rejilla::AccionRejilla::Abrir(host_ids) => {
                    self.abrir_en_rejilla(host_ids);
                }
            },
            Dialogo::Elegir {
                titulo,
                lineas,
                peligro,
                mut opciones,
            } => {
                let elegida = opciones.iter().position(|(caracter, _, _)| {
                    matches!(tecla.code, KeyCode::Char(pulsada) if pulsada == *caracter)
                });
                match elegida {
                    Some(indice) => {
                        self.desplazamiento_modal = 0;
                        let (_, _, accion) = opciones.remove(indice);
                        self.ejecutar_accion(accion);
                    }
                    None if matches!(tecla.code, KeyCode::Esc | KeyCode::Char('q')) => {}
                    None => {
                        self.dialogo = Some(Dialogo::Elegir {
                            titulo,
                            lineas,
                            peligro,
                            opciones,
                        });
                    }
                }
            }
            Dialogo::Enlace(dialogo) => self.tecla_dialogo_enlace(dialogo, tecla),
            Dialogo::ServidorCaido { perdidas } => match tecla.code {
                KeyCode::Char('s') | KeyCode::Char('S') => {
                    self.resolver_servidor_caido(true);
                }
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                    let _ = perdidas;
                    self.resolver_servidor_caido(false);
                }
                _ => {
                    self.dialogo = Some(Dialogo::ServidorCaido { perdidas });
                }
            },
            Dialogo::ServidorAnterior(estado) => {
                self.tecla_servidor_anterior(estado, tecla);
            }
            Dialogo::HuellaServidor {
                sesion_id,
                host,
                tipo,
                huella,
            } => match tecla.code {
                KeyCode::Char('a') | KeyCode::Char('A') | KeyCode::Enter => {
                    self.servidor
                        .enviar(protocolo::MensajeCliente::DecisionHuella {
                            sesion_id,
                            decision: true,
                        });
                }
                KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                    self.servidor
                        .enviar(protocolo::MensajeCliente::DecisionHuella {
                            sesion_id,
                            decision: false,
                        });
                }
                KeyCode::Char('x') => {
                    // Cancelar la apertura por completo.
                    self.servidor
                        .enviar(protocolo::MensajeCliente::Cerrar { sesion_id });
                }
                _ => {
                    self.dialogo = Some(Dialogo::HuellaServidor {
                        sesion_id,
                        host,
                        tipo,
                        huella,
                    });
                }
            },
            Dialogo::HuellaCambiadaServidor {
                sesion_id,
                host,
                tipo,
                anterior,
                nueva,
                mut campo,
            } => match tecla.code {
                KeyCode::Char('r') | KeyCode::Char('R') if campo.texto.trim() == host => {
                    self.servidor
                        .enviar(protocolo::MensajeCliente::DecisionHuella {
                            sesion_id,
                            decision: true,
                        });
                }
                KeyCode::Esc => {
                    self.servidor
                        .enviar(protocolo::MensajeCliente::DecisionHuella {
                            sesion_id,
                            decision: false,
                        });
                }
                _ => {
                    campo.manejar_tecla(&tecla);
                    self.dialogo = Some(Dialogo::HuellaCambiadaServidor {
                        sesion_id,
                        host,
                        tipo,
                        anterior,
                        nueva,
                        campo,
                    });
                }
            },
            Dialogo::FraseServidor {
                sesion_id,
                host,
                intento,
                mut campo,
            } => match tecla.code {
                KeyCode::Enter => {
                    let frase = protocolo::Secreto::nuevo(campo.texto.clone());
                    campo.limpiar();
                    self.servidor
                        .enviar(protocolo::MensajeCliente::Frase { sesion_id, frase });
                }
                KeyCode::Esc => {
                    // Sin frase: la apertura se cancela cerrando la pestaña.
                    self.servidor
                        .enviar(protocolo::MensajeCliente::Cerrar { sesion_id });
                }
                _ => {
                    campo.manejar_tecla(&tecla);
                    self.dialogo = Some(Dialogo::FraseServidor {
                        sesion_id,
                        host,
                        intento,
                        campo,
                    });
                }
            },
            Dialogo::ContrasenaServidor {
                sesion_id,
                host,
                intento,
                mut campo,
                mut recordar,
                mut foco_casilla,
            } => match tecla.code {
                KeyCode::Enter => {
                    let contrasena = protocolo::Secreto::nuevo(campo.texto.clone());
                    campo.limpiar();
                    // Con «recordar» y el llavero de fichero sin abrir, antes
                    // se pide la frase (o se crea): la contraseña espera en la
                    // continuación y, con Esc, se usa sin guardarse (Fase 17).
                    if !self.diferir_contrasena_por_llavero(sesion_id, &contrasena, recordar) {
                        if recordar {
                            self.contrasenas_pendientes
                                .insert(sesion_id, (contrasena.clone(), true));
                        }
                        self.servidor.enviar(protocolo::MensajeCliente::Contrasena {
                            sesion_id,
                            contrasena,
                            recordar,
                        });
                    }
                }
                KeyCode::Esc => {
                    self.servidor
                        .enviar(protocolo::MensajeCliente::Cerrar { sesion_id });
                }
                KeyCode::Tab | KeyCode::BackTab => {
                    foco_casilla = !foco_casilla;
                    self.dialogo = Some(Dialogo::ContrasenaServidor {
                        sesion_id,
                        host,
                        intento,
                        campo,
                        recordar,
                        foco_casilla,
                    });
                }
                KeyCode::Char(' ') if foco_casilla => {
                    recordar = !recordar;
                    self.dialogo = Some(Dialogo::ContrasenaServidor {
                        sesion_id,
                        host,
                        intento,
                        campo,
                        recordar,
                        foco_casilla,
                    });
                }
                _ => {
                    foco_casilla = false;
                    campo.manejar_tecla(&tecla);
                    self.dialogo = Some(Dialogo::ContrasenaServidor {
                        sesion_id,
                        host,
                        intento,
                        campo,
                        recordar,
                        foco_casilla,
                    });
                }
            },
            Dialogo::HuellaDesconocida {
                host,
                tipo,
                huella,
                responder,
            } => match tecla.code {
                KeyCode::Char('a') | KeyCode::Char('A') | KeyCode::Enter => {
                    let _ = responder.send(true);
                }
                KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
                    let _ = responder.send(false);
                }
                _ => {
                    self.dialogo = Some(Dialogo::HuellaDesconocida {
                        host,
                        tipo,
                        huella,
                        responder,
                    });
                }
            },
            Dialogo::HuellaCambiada {
                host,
                tipo,
                anterior,
                nueva,
                mut campo,
                responder,
            } => match tecla.code {
                KeyCode::Char('r') | KeyCode::Char('R') if campo.texto.trim() == host => {
                    let _ = responder.send(true);
                }
                KeyCode::Esc => {
                    let _ = responder.send(false);
                }
                _ => {
                    campo.manejar_tecla(&tecla);
                    self.dialogo = Some(Dialogo::HuellaCambiada {
                        host,
                        tipo,
                        anterior,
                        nueva,
                        campo,
                        responder,
                    });
                }
            },
            Dialogo::Frase {
                host,
                intento,
                mut campo,
                responder,
            } => match tecla.code {
                KeyCode::Enter => {
                    let frase = Zeroizing::new(campo.texto.clone());
                    campo.limpiar();
                    let _ = responder.send(Some(frase));
                }
                KeyCode::Esc => {
                    let _ = responder.send(None);
                }
                _ => {
                    campo.manejar_tecla(&tecla);
                    self.dialogo = Some(Dialogo::Frase {
                        host,
                        intento,
                        campo,
                        responder,
                    });
                }
            },
            Dialogo::Contrasena {
                host,
                intento,
                mut campo,
                mut recordar,
                mut foco_casilla,
                responder,
            } => match tecla.code {
                KeyCode::Enter => {
                    let contrasena = Zeroizing::new(campo.texto.clone());
                    campo.limpiar();
                    // Igual que con el servidor: «recordar» con el llavero de
                    // fichero sin abrir pide antes la frase (Fase 17).
                    if recordar
                        && self
                            .necesidad_llavero(llavero::UsoLlavero::Escribir)
                            .is_some()
                    {
                        self.pedir_llavero(Some(llavero::Continuacion::ContrasenaLocal {
                            contrasena,
                            responder,
                        }));
                    } else {
                        let _ = responder.send(Some((contrasena, recordar)));
                    }
                }
                KeyCode::Esc => {
                    let _ = responder.send(None);
                }
                KeyCode::Tab | KeyCode::BackTab => {
                    foco_casilla = !foco_casilla;
                    self.dialogo = Some(Dialogo::Contrasena {
                        host,
                        intento,
                        campo,
                        recordar,
                        foco_casilla,
                        responder,
                    });
                }
                KeyCode::Char(' ') if foco_casilla => {
                    recordar = !recordar;
                    self.dialogo = Some(Dialogo::Contrasena {
                        host,
                        intento,
                        campo,
                        recordar,
                        foco_casilla,
                        responder,
                    });
                }
                _ => {
                    foco_casilla = false;
                    campo.manejar_tecla(&tecla);
                    self.dialogo = Some(Dialogo::Contrasena {
                        host,
                        intento,
                        campo,
                        recordar,
                        foco_casilla,
                        responder,
                    });
                }
            },
            Dialogo::MenuGrupo { mut seleccion } => match tecla.code {
                KeyCode::Esc | KeyCode::Char('q') => {}
                KeyCode::Up | KeyCode::Char('k') => {
                    seleccion = seleccion.saturating_sub(1);
                    self.dialogo = Some(Dialogo::MenuGrupo { seleccion });
                }
                KeyCode::Down | KeyCode::Char('j') => {
                    seleccion = (seleccion + 1).min(5);
                    self.dialogo = Some(Dialogo::MenuGrupo { seleccion });
                }
                KeyCode::Enter => self.ejecutar_menu_grupo(seleccion),
                _ => {
                    self.dialogo = Some(Dialogo::MenuGrupo { seleccion });
                }
            },
            Dialogo::EntradaTexto {
                titulo,
                etiqueta,
                mut campo,
                accion,
            } => match tecla.code {
                KeyCode::Esc => {}
                KeyCode::Enter => {
                    let nombre = campo.texto.trim().to_string();
                    if nombre.is_empty() {
                        self.mensaje("el nombre no puede estar vacío", true);
                    } else {
                        match accion {
                            EntradaTextoAccion::CrearGrupo => {
                                self.ejecutar_accion(AccionDialogo::CrearGrupo { nombre });
                            }
                            EntradaTextoAccion::RenombrarGrupo(id) => {
                                self.ejecutar_accion(AccionDialogo::RenombrarGrupo { id, nombre });
                            }
                            EntradaTextoAccion::ImportarClave => {
                                let ruta =
                                    conexion::cliente::expandir_home(&nombre, &self.rutas.hogar);
                                self.importar_clave(ruta, None);
                            }
                            EntradaTextoAccion::IrARuta => {
                                self.ir_a_ruta(&nombre);
                            }
                            EntradaTextoAccion::RenombrarArchivo { de, dir, lado } => {
                                self.renombrar_archivo(&de, &dir, lado, &nombre);
                            }
                            EntradaTextoAccion::CrearDirectorio => {
                                self.crear_directorio(&nombre);
                            }
                            EntradaTextoAccion::GuardarSalida {
                                ejecucion_id,
                                host_ids,
                            } => {
                                self.guardar_salida_en(nombre, ejecucion_id, host_ids);
                            }
                            EntradaTextoAccion::CarpetaSincronizacion => {
                                self.configurar_carpeta(&nombre);
                            }
                            EntradaTextoAccion::RenombrarSesion(sesion_id) => {
                                self.servidor
                                    .enviar(protocolo::MensajeCliente::RenombrarSesion {
                                        sesion_id,
                                        nombre,
                                    });
                            }
                            EntradaTextoAccion::GuardarHistorial => {
                                self.guardar_historial_en(&nombre);
                            }
                            EntradaTextoAccion::EditarAliasIdentidad(id) => {
                                match self.almacen.renombrar_identidad(id, &nombre) {
                                    Ok(()) => {
                                        self.recargar_identidades();
                                        self.mensaje("alias actualizado", false);
                                    }
                                    Err(error) => self.mensaje(error.to_string(), true),
                                }
                            }
                        }
                    }
                }
                _ => {
                    campo.manejar_tecla(&tecla);
                    self.dialogo = Some(Dialogo::EntradaTexto {
                        titulo,
                        etiqueta,
                        campo,
                        accion,
                    });
                }
            },
            Dialogo::MoverHost {
                host_id,
                host_nombre,
                mut desplegable,
            } => match desplegable.manejar_tecla(&tecla) {
                crate::ui::componentes::ResultadoDesplegable::Seleccionado(valor) => {
                    let grupo_id = match valor {
                        ValorOpcion::Grupo(id) => Some(id),
                        _ => None,
                    };
                    let nombre = desplegable.etiqueta_seleccionada().to_string();
                    self.ejecutar_accion(AccionDialogo::MoverHost { host_id, grupo_id });
                    self.mensaje(format!("«{host_nombre}» movido a {nombre}"), false);
                }
                crate::ui::componentes::ResultadoDesplegable::Cerrado => {}
                crate::ui::componentes::ResultadoDesplegable::SinCambio => {
                    self.dialogo = Some(Dialogo::MoverHost {
                        host_id,
                        host_nombre,
                        desplegable,
                    });
                }
            },
            Dialogo::ResumenImportacion { titulo, lineas } => {
                if !matches!(tecla.code, KeyCode::Enter | KeyCode::Esc) {
                    self.dialogo = Some(Dialogo::ResumenImportacion { titulo, lineas });
                }
            }
            Dialogo::Detalle {
                titulo,
                lineas,
                tunel_caido,
            } => match (tunel_caido, tecla.code) {
                // Lo que el propio detalle anuncia: `r` relanza y `espacio`
                // descarta el error del túnel caído.
                (Some(id), KeyCode::Char('r')) => {
                    self.dialogo = None;
                    self.pedir_tunel(id, PeticionTunel::Relanzar);
                }
                (Some(id), KeyCode::Char(' ')) => {
                    self.dialogo = None;
                    self.pedir_tunel(id, PeticionTunel::Parar);
                }
                _ => {
                    if !matches!(tecla.code, KeyCode::Enter | KeyCode::Esc) {
                        self.dialogo = Some(Dialogo::Detalle {
                            titulo,
                            lineas,
                            tunel_caido,
                        });
                    }
                }
            },
            Dialogo::GenerarClave { mut estado } => match estado.manejar_tecla(&tecla) {
                AccionGeneracion::Cancelar => {}
                AccionGeneracion::Generar => {
                    if !self.lanzar_generacion(&estado) {
                        self.dialogo = Some(Dialogo::GenerarClave { estado });
                    }
                }
                AccionGeneracion::Nada => {
                    self.dialogo = Some(Dialogo::GenerarClave { estado });
                }
            },
            Dialogo::Tunel { mut estado } => match estado.manejar_tecla(&tecla) {
                AccionTunel::Cancelar => {
                    // Editar un túnel en marcha lo para antes: si el usuario se
                    // arrepiente, hay que decirle que se ha quedado parado y
                    // ofrecerle volver a levantarlo.
                    if estado.relanzar_al_guardar {
                        if let Some(id) = estado.id {
                            self.dialogo = Some(Dialogo::Confirmar {
                                titulo: "Túnel parado".to_string(),
                                lineas: vec![
                                    "Se paró para editarlo y no se ha guardado nada.".to_string(),
                                    "¿Volver a levantarlo?".to_string(),
                                ],
                                peligro: false,
                                accion: AccionDialogo::ActivarTunel(id),
                            });
                        }
                    }
                }
                // Si la validación falla, el diálogo sigue abierto para
                // corregir el campo.
                AccionTunel::Guardar => {
                    if !self.guardar_tunel(&estado) {
                        self.dialogo = Some(Dialogo::Tunel { estado });
                    }
                }
                AccionTunel::Nada => self.dialogo = Some(Dialogo::Tunel { estado }),
            },
            Dialogo::FraseImportacion { ruta, mut campo } => match tecla.code {
                KeyCode::Esc => {}
                KeyCode::Enter => {
                    let frase = Zeroizing::new(campo.texto.clone());
                    campo.limpiar();
                    self.importar_clave(ruta, Some(frase));
                }
                _ => {
                    campo.manejar_tecla(&tecla);
                    self.dialogo = Some(Dialogo::FraseImportacion { ruta, campo });
                }
            },
            Dialogo::ExportarRegistro { mut estado } => match tecla.code {
                KeyCode::Esc => {}
                KeyCode::Tab | KeyCode::BackTab => {
                    estado.foco = (estado.foco + 1) % 2;
                    self.dialogo = Some(Dialogo::ExportarRegistro { estado });
                }
                KeyCode::Enter => {
                    self.ejecutar_exportacion_registro(estado.json, &estado.campo.texto.clone());
                }
                _ if estado.foco == 0 => {
                    if matches!(
                        tecla.code,
                        KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right
                    ) {
                        estado.json = !estado.json;
                        let actual = estado.campo.texto.clone();
                        estado.campo.texto = cambiar_extension(&actual, estado.json);
                        estado.campo.cursor = estado.campo.texto.chars().count();
                    }
                    self.dialogo = Some(Dialogo::ExportarRegistro { estado });
                }
                _ => {
                    estado.campo.manejar_tecla(&tecla);
                    self.dialogo = Some(Dialogo::ExportarRegistro { estado });
                }
            },
            Dialogo::Escritorio(dialogo) => {
                self.tecla_dialogo_escritorio(dialogo, tecla);
            }
            Dialogo::ConflictoImportacion { nombre, restantes } => {
                let decision = match tecla.code {
                    KeyCode::Char('s') => Some(true),
                    KeyCode::Char('o') => Some(false),
                    KeyCode::Char('S') => {
                        if let Some(importacion) = &mut self.importacion {
                            for conflicto in &importacion.conflictos {
                                importacion.decisiones.insert(conflicto.clone(), true);
                            }
                            importacion.indice = importacion.conflictos.len();
                        }
                        self.mostrar_conflicto_actual();
                        return;
                    }
                    KeyCode::Char('O') => {
                        if let Some(importacion) = &mut self.importacion {
                            for conflicto in &importacion.conflictos {
                                importacion.decisiones.insert(conflicto.clone(), false);
                            }
                            importacion.indice = importacion.conflictos.len();
                        }
                        self.mostrar_conflicto_actual();
                        return;
                    }
                    KeyCode::Esc => {
                        self.importacion = None;
                        self.mensaje("importación cancelada", false);
                        return;
                    }
                    _ => {
                        self.dialogo = Some(Dialogo::ConflictoImportacion { nombre, restantes });
                        return;
                    }
                };
                if let Some(importacion) = &mut self.importacion {
                    importacion
                        .decisiones
                        .insert(nombre, decision.unwrap_or(false));
                    importacion.indice += 1;
                }
                // El conflicto siguiente es otro diálogo de la misma
                // variante: empieza arriba, con el nombre del host a la vista.
                self.desplazamiento_modal = 0;
                self.mostrar_conflicto_actual();
            }
        }
    }

    // ------------------------------------------------- sincronización (F10)

    /// Entra en la vista SINCRONIZACIÓN releyendo equipos, conflictos y la
    /// huella de la clave.
    pub(crate) fn ir_a_sincronizacion(&mut self) {
        self.salir_de_sesion_si_hace_falta();
        if !matches!(self.vista, Vista::Sincronizacion | Vista::Conflictos) {
            self.sincronizacion.vista_previa = Some(self.vista);
        }
        self.vista = Vista::Sincronizacion;
        self.ficha = None;
        self.paleta = None;
        self.recargar_sincronizacion();
        // Si un fichero de un equipo conocido no se abre con la clave, se
        // ofrece unir este equipo con la clave nueva.
        if let crate::sincronizacion::EstadoPasada::EsperandoClave(nombre) =
            &self.sincronizacion.estado
        {
            let nombre = nombre.clone();
            self.abrir_unir_equipo(vec![nombre]);
        } else if matches!(
            self.sincronizacion.estado,
            crate::sincronizacion::EstadoPasada::Quitado
        ) && self.dialogo.is_none()
        {
            self.avisar_quitado();
        }
        // En Termux, lo que llegó a la carpeta mientras no se miraba se ve ya.
        self.pedir_pasada_al_volver();
    }

    /// Entra en la vista CONFLICTOS.
    pub(crate) fn ir_a_conflictos(&mut self) {
        self.salir_de_sesion_si_hace_falta();
        if !matches!(self.vista, Vista::Sincronizacion | Vista::Conflictos) {
            self.sincronizacion.vista_previa = Some(self.vista);
        }
        self.vista = Vista::Conflictos;
        self.ficha = None;
        self.paleta = None;
        self.recargar_conflictos();
    }

    /// Relee EQUIPOS, los conflictos pendientes y la huella de la clave.
    pub fn recargar_sincronizacion(&mut self) {
        let seleccionado = self
            .sincronizacion
            .equipo_seleccionado()
            .map(|equipo| equipo.uuid.clone());
        match crate::almacen::equipos::listar(self.almacen.conexion()) {
            Ok(equipos) => self.sincronizacion.equipos = equipos,
            Err(error) => {
                self.mensaje(error.to_string(), true);
                self.sincronizacion.equipos.clear();
            }
        }
        if let Some(uuid) = seleccionado {
            if let Some(indice) = self
                .sincronizacion
                .equipos
                .iter()
                .position(|equipo| equipo.uuid == uuid)
            {
                self.sincronizacion.seleccion = indice;
            }
        }
        self.actualizar_huella();
        self.recargar_conflictos();
    }

    /// Huella corta de la clave del llavero (solo lectura; no descifra nada).
    fn actualizar_huella(&mut self) {
        // En las pruebas de pintado no se toca el llavero del sistema: la
        // huella es una constante para que las instantáneas no dependan de
        // la clave real de quien ejecuta los tests.
        if !self.efectos_externos {
            self.sincronizacion.huella = Some("7f3a·91c2".to_string());
            return;
        }
        let llavero = self.llavero.clone();
        self.sincronizacion.huella = crate::sincronizacion::equipos::clave_del_llavero(&*llavero)
            .ok()
            .flatten()
            .map(|clave| clave.huella_corta());
    }

    /// Relee los conflictos pendientes y reajusta la selección.
    pub fn recargar_conflictos(&mut self) {
        let seleccionado = self
            .sincronizacion
            .conflicto_seleccionado()
            .map(|conflicto| conflicto.id);
        match crate::almacen::conflictos::listar_pendientes(self.almacen.conexion()) {
            Ok(conflictos) => {
                self.sincronizacion.conflictos = conflictos;
                self.sincronizacion.conflictos_pendientes =
                    self.sincronizacion.conflictos.len() as i64;
            }
            Err(error) => self.mensaje(error.to_string(), true),
        }
        if let Some(id) = seleccionado {
            if let Some(indice) = self
                .sincronizacion
                .conflictos
                .iter()
                .position(|conflicto| conflicto.id == id)
            {
                self.sincronizacion.seleccion_conflicto = indice;
            }
        }
        self.sincronizacion.ajustar_selecciones();
        self.actualizar_detalle_conflicto();
    }

    /// Vuelve del área de sincronización a la vista de la que se entró.
    fn volver_de_sincronizacion(&mut self) {
        let destino = match self.sincronizacion.vista_previa {
            Some(Vista::Ficha) if self.ficha.is_none() => Vista::Hosts,
            Some(vista) if !matches!(vista, Vista::Sincronizacion | Vista::Conflictos) => vista,
            _ => Vista::Hosts,
        };
        self.sincronizacion.vista_previa = None;
        match destino {
            Vista::Flota => self.entrar_en_flota(),
            Vista::Hosts => self.ir_a_hosts(),
            Vista::Sesion => self.ir_a_sesion(),
            Vista::Identidades => self.ir_a_identidades(),
            Vista::Registro => self.ir_a_registro(),
            Vista::Tuneles => self.ir_a_tuneles(),
            Vista::Snippets => self.ir_a_snippets(),
            Vista::Resultados => self.ir_a_resultados(),
            otro => self.vista = otro,
        }
    }

    /// Deja la fila seleccionada de la lista de equipos dentro de la ventana.
    fn ajustar_equipos(&mut self, altura: usize, total: usize) {
        let altura = altura.max(1);
        if self.sincronizacion.seleccion < self.sincronizacion.desplazamiento {
            self.sincronizacion.desplazamiento = self.sincronizacion.seleccion;
        }
        if self.sincronizacion.seleccion >= self.sincronizacion.desplazamiento + altura {
            self.sincronizacion.desplazamiento = self.sincronizacion.seleccion + 1 - altura;
        }
        if self.sincronizacion.desplazamiento + altura > total {
            self.sincronizacion.desplazamiento = total.saturating_sub(altura);
        }
    }

    /// Deja la fila seleccionada de la lista de conflictos a la vista.
    fn ajustar_conflictos(&mut self, altura: usize, total: usize) {
        let altura = altura.max(1);
        if self.sincronizacion.seleccion_conflicto < self.sincronizacion.desplazamiento_conflicto {
            self.sincronizacion.desplazamiento_conflicto = self.sincronizacion.seleccion_conflicto;
        }
        if self.sincronizacion.seleccion_conflicto
            >= self.sincronizacion.desplazamiento_conflicto + altura
        {
            self.sincronizacion.desplazamiento_conflicto =
                self.sincronizacion.seleccion_conflicto + 1 - altura;
        }
        if self.sincronizacion.desplazamiento_conflicto + altura > total {
            self.sincronizacion.desplazamiento_conflicto = total.saturating_sub(altura);
        }
    }

    /// Teclas de la vista SINCRONIZACIÓN (informe §5.3).
    fn tecla_sincronizacion(&mut self, tecla: KeyEvent) {
        let total = self.sincronizacion.equipos.len();
        let altura = self.disposicion.filas(Lista::Sincronizacion);
        match tecla.code {
            KeyCode::Up => {
                self.sincronizacion.seleccion = self.sincronizacion.seleccion.saturating_sub(1);
                self.ajustar_equipos(altura, total);
            }
            KeyCode::Down => {
                if total > 0 {
                    self.sincronizacion.seleccion =
                        (self.sincronizacion.seleccion + 1).min(total - 1);
                }
                self.ajustar_equipos(altura, total);
            }
            KeyCode::PageUp => {
                self.sincronizacion.seleccion =
                    self.sincronizacion.seleccion.saturating_sub(altura);
                self.ajustar_equipos(altura, total);
            }
            KeyCode::PageDown => {
                self.sincronizacion.seleccion =
                    (self.sincronizacion.seleccion + altura).min(total.saturating_sub(1));
                self.ajustar_equipos(altura, total);
            }
            KeyCode::Home => {
                self.sincronizacion.seleccion = 0;
                self.ajustar_equipos(altura, total);
            }
            KeyCode::End => {
                self.sincronizacion.seleccion = total.saturating_sub(1);
                self.ajustar_equipos(altura, total);
            }
            KeyCode::Char('s') => self.sincronizar_ahora(),
            KeyCode::Char('c') => self.ir_a_conflictos(),
            KeyCode::Char('k') => self.confirmar_mostrar_clave(),
            KeyCode::Char('x') => self.confirmar_quitar_equipo(),
            KeyCode::Char('r') => self.confirmar_rotar_clave(),
            KeyCode::Char('d') => self.confirmar_desactivar(),
            KeyCode::Char('n') => {
                if !self.config.sincronizacion.activa() {
                    self.pedir_carpeta();
                }
            }
            KeyCode::Char('?') => self.ayuda = true,
            KeyCode::Esc | KeyCode::Char('q') => self.volver_de_sincronizacion(),
            _ => {}
        }
    }

    /// Teclas de la vista CONFLICTOS (informe §5.4).
    fn tecla_conflictos(&mut self, tecla: KeyEvent) {
        let total = self.sincronizacion.conflictos.len();
        let altura = self.disposicion.filas(Lista::Conflictos);
        match tecla.code {
            KeyCode::Up | KeyCode::Char('k') => {
                self.sincronizacion.seleccion_conflicto =
                    self.sincronizacion.seleccion_conflicto.saturating_sub(1);
                self.ajustar_conflictos(altura, total);
                self.actualizar_detalle_conflicto();
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if total > 0 {
                    self.sincronizacion.seleccion_conflicto =
                        (self.sincronizacion.seleccion_conflicto + 1).min(total - 1);
                }
                self.ajustar_conflictos(altura, total);
                self.actualizar_detalle_conflicto();
            }
            KeyCode::PageUp => {
                self.sincronizacion.seleccion_conflicto = self
                    .sincronizacion
                    .seleccion_conflicto
                    .saturating_sub(altura);
                self.ajustar_conflictos(altura, total);
                self.actualizar_detalle_conflicto();
            }
            KeyCode::PageDown => {
                self.sincronizacion.seleccion_conflicto =
                    (self.sincronizacion.seleccion_conflicto + altura).min(total.saturating_sub(1));
                self.ajustar_conflictos(altura, total);
                self.actualizar_detalle_conflicto();
            }
            KeyCode::Home => {
                self.sincronizacion.seleccion_conflicto = 0;
                self.ajustar_conflictos(altura, total);
                self.actualizar_detalle_conflicto();
            }
            KeyCode::End => {
                self.sincronizacion.seleccion_conflicto = total.saturating_sub(1);
                self.ajustar_conflictos(altura, total);
                self.actualizar_detalle_conflicto();
            }
            KeyCode::Enter => self.detalle_conflicto_seleccionado(),
            KeyCode::Char('r') => self.confirmar_recuperar_conflicto(),
            KeyCode::Char('a') => self.confirmar_aceptar_conflicto(),
            KeyCode::Char('d') => self.confirmar_descartar_conflicto(),
            KeyCode::Char('?') => self.ayuda = true,
            KeyCode::Esc | KeyCode::Char('q') => self.volver_de_sincronizacion(),
            _ => {}
        }
    }

    // ------------------------------------------------------ pasada y diálogos

    /// Primera pasada al abrir MAGI (solo con efectos externos y carpeta).
    pub(crate) fn iniciar_sincronizacion(&mut self) {
        // Con el llavero de fichero (Termux) cerrado al arrancar esto no puede
        // y se repite al abrirlo (`resultado_de_frase`).
        self.olvidar_clave_anterior_vencida();
        self.sincronizacion.reloj_visto = self.reloj_de_este();
        if !self.efectos_externos || !self.config.sincronizacion.activa() {
            return;
        }
        self.iniciar_vigilancia();
        self.solicitar_pasada();
    }

    /// (Re)lanza la vigilancia de la carpeta y descarta la anterior.
    fn iniciar_vigilancia(&mut self) {
        self.sincronizacion.generacion_vigilancia += 1;
        if let Some(tarea) = self.sincronizacion.vigilancia.take() {
            tarea.abort();
        }
        let Some(carpeta) = self.config.sincronizacion.ruta_carpeta(&self.rutas.hogar) else {
            return;
        };
        let generacion = self.sincronizacion.generacion_vigilancia;
        let eventos = self.eventos_tx.clone();
        // En Termux no hay `notify` (Android no garantiza los avisos de lo que
        // otra app cambia en el almacenamiento compartido): se sondea cada
        // `[termux] sincronizacion_sondeo_seg` (Fase 17, §4.3).
        let sondeo_termux =
            crate::termux::es_termux().then(|| self.config.termux.sincronizacion_sondeo());
        self.sincronizacion.sondeo_vigilancia = sondeo_termux;
        self.sincronizacion.vigilancia = Some(self.runtime.spawn(async move {
            crate::app::sincronizacion::vigilar_carpeta(
                carpeta,
                generacion,
                eventos,
                sondeo_termux,
            )
            .await;
        }));
    }

    /// Reloj híbrido de este equipo (señal de que viaja un cambio local).
    fn reloj_de_este(&self) -> Option<i64> {
        self.almacen
            .conexion()
            .query_row(
                "SELECT reloj_ms FROM EQUIPOS WHERE es_este = 1",
                [],
                |fila| fila.get::<_, Option<i64>>(0),
            )
            .ok()
            .flatten()
    }

    /// Un cambio local que viaja se exporta retraso_seg segundos después del
    /// último; la señal es el reloj híbrido del equipo.
    fn tick_sincronizacion(&mut self) {
        if !self.config.sincronizacion.activa() {
            self.sincronizacion.cambio_desde = None;
            self.sincronizacion.pasada_aplazada = None;
            return;
        }
        let reloj = self.reloj_de_este();
        if self.sincronizacion.reloj_visto.is_none() {
            self.sincronizacion.reloj_visto = reloj;
        } else if reloj != self.sincronizacion.reloj_visto {
            self.sincronizacion.reloj_visto = reloj;
            self.sincronizacion.cambio_desde = Some(Instant::now());
        }
        let retraso = self.config.sincronizacion.retraso_seg.max(1);
        let vencido = self
            .sincronizacion
            .cambio_desde
            .is_some_and(|instante| instante.elapsed().as_secs() >= retraso);
        if vencido && !self.sincronizacion.sincronizando && self.sincronizacion.pausa.is_none() {
            self.sincronizacion.cambio_desde = None;
            self.solicitar_pasada();
        }
        // Una pasada aplazada por tener la carpeta colgada (solo Termux) se
        // reintenta en cuanto responde.
        self.reintentar_pasada_aplazada();
    }

    /// Al salir: si queda un cambio local sin exportar (o la última pasada no
    /// llegó a escribir el fichero), se hace una pasada más antes de cerrar.
    /// Es lo único bloqueante del cierre y espera al cerrojo como máximo 3 s.
    fn exportar_al_salir(&mut self) {
        if !self.efectos_externos || !self.config.sincronizacion.activa() {
            return;
        }
        let pendiente = self.sincronizacion.cambio_desde.is_some()
            || self.reloj_de_este() != self.sincronizacion.reloj_visto;
        if !pendiente {
            return;
        }
        let llavero = self.llavero.clone();
        // Otra ventana pudo rotar la clave: se relee antes de exportar. Al
        // salir se puede esperar (como mucho, el cerrojo y un scrypt si el
        // fichero cambió); si ya no abre con la frase, la exportación se omite.
        if llavero.refrescar().is_err() {
            return;
        }
        let Ok(claves) = crate::sincronizacion::equipos::claves_para_leer(&self.config, &*llavero)
        else {
            return;
        };
        let Ok(Some(cerrojo)) = crate::sincronizacion::carpeta::adquirir_cerrojo(
            &self.rutas,
            Some(std::time::Duration::from_secs(3)),
        ) else {
            return;
        };
        let opciones = crate::sincronizacion::OpcionesPasada {
            politica_borrados: crate::sincronizacion::PoliticaBorrados::Preguntar,
            trabajo_vivo: &|tipo, uuid| self.hay_trabajo_vivo(tipo, uuid),
            marcas_sudo: &[],
            conservar_marcas_propias: true,
        };
        let _ = crate::sincronizacion::pasada(
            self.almacen.conexion(),
            &self.rutas,
            &self.config,
            &claves,
            &opciones,
        );
        drop(cerrojo);
    }

    /// Pide una pasada con la política normal (preguntar los borrados).
    fn solicitar_pasada(&mut self) {
        self.solicitar_pasada_con(crate::sincronizacion::PoliticaBorrados::Preguntar);
    }

    /// Pide una pasada con una política concreta; las esperas (llavero y
    /// cerrojo) van en tokio y la pasada la hace el bucle.
    pub(crate) fn solicitar_pasada_con(
        &mut self,
        politica: crate::sincronizacion::PoliticaBorrados,
    ) {
        self.sincronizacion.pasadas_pedidas += 1;
        if !self.efectos_externos || !self.config.sincronizacion.activa() {
            return;
        }
        if self.sincronizacion.sincronizando {
            self.sincronizacion.reintentar = true;
            return;
        }
        // En Termux, con el almacenamiento compartido sin responder, la pasada
        // leería la carpeta en este hilo sin plazo y congelaría la TUI: se
        // aplaza hasta que responda (el tick la reintenta; no se pierde).
        if crate::termux::es_termux() && self.carpeta_de_sincronizacion_colgada() {
            self.aplazar_pasada_por_carpeta_colgada(politica);
            return;
        }
        self.sincronizacion.sincronizando = true;
        // Esta pasada cubre la que quedó aplazada; si lo aplazado era una
        // decisión del usuario sobre unos borrados, no se pierde.
        self.sincronizacion.politica = match (politica, self.sincronizacion.pasada_aplazada.take())
        {
            (crate::sincronizacion::PoliticaBorrados::Preguntar, Some(aplazada)) => aplazada,
            (politica, _) => politica,
        };
        self.sucio = true;
        crate::app::sincronizacion::lanzar_espera(
            &self.runtime,
            self.eventos_tx.clone(),
            self.rutas.clone(),
            self.config.clone(),
            self.llavero.clone(),
        );
    }

    /// Llega de la tarea de fondo: cerrojo tomado, error al tomarlo o cambio
    /// en la carpeta.
    fn evento_inventario(&mut self, evento: crate::app::sincronizacion::EventoInventario) {
        use crate::app::sincronizacion::EventoInventario;
        match evento {
            EventoInventario::Listo { cerrojo, claves } => {
                self.ejecutar_pasada(cerrojo, claves);
            }
            EventoInventario::Error(motivo) => {
                // Una pasada que no pudo leer la clave por el llavero cerrado
                // deja la marca de la barra (Fase 17).
                self.nota_llavero_necesitado(Some(&motivo));
                self.sincronizacion.sincronizando = false;
                self.anotar_error_sincronizacion(&motivo, true);
                self.sincronizacion.estado = crate::sincronizacion::EstadoPasada::Error(motivo);
                self.sucio = true;
            }
            EventoInventario::CarpetaCambiada { generacion } => {
                if generacion == self.sincronizacion.generacion_vigilancia {
                    self.solicitar_pasada();
                }
            }
        }
    }

    /// Ejecuta la pasada en el hilo de la UI (único escritor de SQLite).
    fn ejecutar_pasada(
        &mut self,
        cerrojo: crate::sincronizacion::carpeta::Cerrojo,
        claves: Vec<crate::sincronizacion::cifrado::ClaveSincronizacion>,
    ) {
        let politica = self.sincronizacion.politica;
        self.sincronizacion.politica = crate::sincronizacion::PoliticaBorrados::Preguntar;
        let resultado = {
            let opciones = crate::sincronizacion::OpcionesPasada {
                politica_borrados: politica,
                trabajo_vivo: &|tipo, uuid| self.hay_trabajo_vivo(tipo, uuid),
                marcas_sudo: &[],
                conservar_marcas_propias: true,
            };
            crate::sincronizacion::pasada(
                self.almacen.conexion(),
                &self.rutas,
                &self.config,
                &claves,
                &opciones,
            )
        };
        drop(cerrojo);
        self.sincronizacion.sincronizando = false;
        self.sincronizacion.reloj_visto = self.reloj_de_este();
        self.sucio = true;
        match resultado {
            Ok(resultado) => self.resultado_pasada(resultado),
            Err(error) => {
                let motivo = format!("{error:#}");
                self.resultado_pasada(crate::sincronizacion::ResultadoPasada::nuevo(
                    crate::sincronizacion::EstadoPasada::Error(motivo),
                ));
            }
        }
        if self.sincronizacion.reintentar {
            self.sincronizacion.reintentar = false;
            self.solicitar_pasada();
        }
    }

    /// Aplica el resultado de una pasada: estado, pausa, diálogos y recargas.
    fn resultado_pasada(&mut self, resultado: crate::sincronizacion::ResultadoPasada) {
        use crate::sincronizacion::EstadoPasada;
        let habia_error = matches!(self.sincronizacion.estado, EstadoPasada::Error(_));
        self.sincronizacion.terminada_en = Some(chrono::Local::now());
        self.sincronizacion.conflictos_pendientes = resultado.conflictos_pendientes;
        if let Some(resumen) = &resultado.resumen {
            self.sincronizacion.resumen = Some(resumen.clone());
        }
        self.sincronizacion.avisos = resultado.avisos.clone();
        self.sincronizacion.pausa = match &resultado.estado {
            EstadoPasada::DecisionPendiente(pendientes) => Some(pendientes.clone()),
            _ => None,
        };
        self.sincronizacion.estado = resultado.estado.clone();
        match &resultado.estado {
            EstadoPasada::DecisionPendiente(pendientes) => {
                if self.dialogo.is_none() {
                    self.dialogo = Some(Dialogo::ImportacionBorrados {
                        pendientes: pendientes.clone(),
                    });
                }
            }
            EstadoPasada::EsperandoClave(nombre) => {
                let nombre = nombre.clone();
                if self.dialogo.is_none() {
                    self.abrir_unir_equipo(vec![nombre]);
                } else {
                    self.mensaje(
                        format!("el fichero de «{nombre}» no se abre con la clave de este equipo"),
                        true,
                    );
                }
            }
            EstadoPasada::Quitado => {
                if self.dialogo.is_none() {
                    self.avisar_quitado();
                }
            }
            EstadoPasada::Error(motivo) => {
                if !habia_error {
                    self.anotar_error_sincronizacion(motivo, false);
                }
                self.mensaje(motivo.clone(), true);
            }
            EstadoPasada::SinClave => {
                self.mensaje("falta la clave de sincronización en el llavero", true);
            }
            EstadoPasada::SinConfigurar | EstadoPasada::AlDia => {}
        }
        if resultado.resumen.is_some() {
            if let Err(error) = self.recargar_inventario() {
                warn!("no se pudo recargar el inventario: {error}");
            }
            self.recargar_tuneles();
            self.recargar_snippets();
            self.recargar_identidades();
        }
        if matches!(self.vista, Vista::Sincronizacion | Vista::Conflictos) {
            self.recargar_sincronizacion();
        }
    }

    /// Anota el fallo de la sincronización en REGISTRO solo al cambiar de
    /// estado de error.
    fn anotar_error_sincronizacion(&mut self, motivo: &str, ya_anotado: bool) {
        if ya_anotado {
            return;
        }
        self.anotar(
            crate::registro::INVENTARIO_SINC_ERROR,
            None,
            None,
            motivo,
            ResultadoRegistro::Error,
        );
    }

    /// Aviso y oferta de reunirse cuando este equipo fue quitado.
    fn avisar_quitado(&mut self) {
        self.dialogo = Some(Dialogo::Confirmar {
            titulo: "EQUIPO QUITADO".to_string(),
            lineas: vec![
                "Otro equipo ha quitado este de la sincronización.".to_string(),
                "Puede reincorporarse como equipo nuevo y unirse con la clave".to_string(),
                "nueva que te dé un equipo activo.".to_string(),
            ],
            peligro: false,
            accion: AccionDialogo::Inventario(AccionInventario::ReunirEquipo),
        });
        self.mensaje("este equipo ha sido quitado de la sincronización", true);
    }

    /// n sin configurar: pide la carpeta compartida.
    fn pedir_carpeta(&mut self) {
        self.dialogo = Some(Dialogo::EntradaTexto {
            titulo: "CARPETA DE SINCRONIZACIÓN".to_string(),
            etiqueta: "Carpeta".to_string(),
            campo: CampoTexto::nuevo("~/Sync/magi"),
            accion: EntradaTextoAccion::CarpetaSincronizacion,
        });
    }

    /// Valida la carpeta elegida y abre CREAR (sin ficheros) o UNIR (con
    /// ficheros de otros equipos). Si no vale, se vuelve a pedir.
    fn configurar_carpeta(&mut self, texto: &str) {
        let texto = texto.trim().to_string();
        // En Termux la carpeta se guarda resuelta con realpath y, sin
        // `~/storage`, se da la instrucción (Fase 17, §4.3); fuera de Termux
        // sigue siendo la de siempre.
        let ruta = match crate::sincronizacion::almacenamiento::resolver_carpeta(
            &texto,
            &self.rutas.hogar,
            crate::termux::es_termux(),
        ) {
            Ok(ruta) => ruta,
            Err(motivo) => {
                self.mensaje(motivo, true);
                self.reabrir_carpeta(&texto);
                return;
            }
        };
        match crate::sincronizacion::carpeta::hay_ficheros(&ruta) {
            Ok(true) => self.abrir_unir_equipo_para(&ruta),
            Ok(false) => self.crear_sincronizacion(&ruta, &texto),
            Err(error) => {
                self.mensaje(error.to_string(), true);
                self.reabrir_carpeta(&texto);
            }
        }
    }

    /// Crea la sincronización en una carpeta sin ficheros de MAGI. La clave
    /// nueva va al llavero: con el de fichero cerrado o sin crear, antes se
    /// pide la frase (Fase 17). La escritura (que gasta ~1 s de scrypt con el
    /// llavero de fichero) se queda en el hilo de la UI: va bajo el cerrojo de
    /// la carpeta, como en el escritorio.
    fn crear_sincronizacion(&mut self, ruta: &std::path::Path, texto: &str) {
        if self.aplazar_por_llavero(llavero::UsoLlavero::Escribir, || {
            llavero::Continuacion::CrearSincronizacion {
                carpeta: ruta.to_path_buf(),
                texto: texto.to_string(),
            }
        }) {
            return;
        }
        let llavero = self.llavero.clone();
        match crate::sincronizacion::equipos::crear(
            self.almacen.conexion(),
            &self.rutas,
            ruta,
            &mut self.config,
            &*llavero,
        ) {
            Ok(clave) => {
                self.iniciar_vigilancia();
                self.abrir_clave(&clave, true);
                self.recargar_sincronizacion();
            }
            Err(error) => {
                self.mensaje(error.to_string(), true);
                self.reabrir_carpeta(texto);
            }
        }
    }

    /// Vuelve a pedir la carpeta conservando lo escrito.
    fn reabrir_carpeta(&mut self, texto: &str) {
        self.dialogo = Some(Dialogo::EntradaTexto {
            titulo: "CARPETA DE SINCRONIZACIÓN".to_string(),
            etiqueta: "Carpeta".to_string(),
            campo: CampoTexto::nuevo(texto),
            accion: EntradaTextoAccion::CarpetaSincronizacion,
        });
    }

    /// Abre UNIR ESTE EQUIPO para la carpeta ya configurada.
    fn abrir_unir_equipo(&mut self, equipos: Vec<String>) {
        let Some(carpeta) = self.config.sincronizacion.ruta_carpeta(&self.rutas.hogar) else {
            self.mensaje("la sincronización no está configurada", true);
            return;
        };
        self.dialogo = Some(Dialogo::UnirEquipo {
            carpeta,
            equipos,
            campo: CampoTexto::nuevo(""),
            visible: false,
            error: None,
        });
    }

    /// Abre UNIR ESTE EQUIPO para una carpeta recién elegida, con los nombres
    /// de los equipos que ya conocemos de ella.
    fn abrir_unir_equipo_para(&mut self, carpeta: &std::path::Path) {
        let mut nombres = Vec::new();
        if let Ok(ficheros) = crate::sincronizacion::carpeta::listar(carpeta) {
            for fichero in ficheros {
                if let Ok(Some(equipo)) =
                    crate::almacen::equipos::por_uuid(self.almacen.conexion(), &fichero.uuid)
                {
                    if !equipo.es_este && equipo.estado != crate::almacen::equipos::ESTADO_QUITADO {
                        nombres.push(equipo.nombre);
                    }
                }
            }
        }
        self.dialogo = Some(Dialogo::UnirEquipo {
            carpeta: carpeta.to_path_buf(),
            equipos: nombres,
            campo: CampoTexto::nuevo(""),
            visible: false,
            error: None,
        });
    }

    /// Intenta unir este equipo con la clave pegada. Si la clave no abre los
    /// ficheros, el diálogo sigue abierto con el motivo.
    fn unir_equipo(&mut self, carpeta: &std::path::Path, texto: &str) {
        let llavero = self.llavero.clone();
        match crate::sincronizacion::equipos::unir(
            self.almacen.conexion(),
            &self.rutas,
            carpeta,
            texto,
            &mut self.config,
            &*llavero,
        ) {
            Ok(_clave) => {
                self.iniciar_vigilancia();
                self.recargar_sincronizacion();
                self.mensaje("este equipo se ha unido a la sincronización", false);
                self.solicitar_pasada();
            }
            // La clave ya abrió los ficheros y lo único que falta es el
            // llavero (cerrado o sin crear): se pide y se vuelve a intentar
            // (Fase 17, §4.3). Esc: «sin llavero no se puede guardar la clave».
            Err(error)
                if Self::es_error_de_llavero(&error.to_string())
                    && self
                        .necesidad_llavero(llavero::UsoLlavero::Escribir)
                        .is_some() =>
            {
                self.pedir_llavero(Some(llavero::Continuacion::UnirEquipo {
                    carpeta: carpeta.to_path_buf(),
                    clave: Zeroizing::new(texto.to_string()),
                }));
            }
            Err(error) => {
                let equipos = match &self.dialogo {
                    Some(Dialogo::UnirEquipo { equipos, .. }) => equipos.clone(),
                    _ => Vec::new(),
                };
                self.dialogo = Some(Dialogo::UnirEquipo {
                    carpeta: carpeta.to_path_buf(),
                    equipos,
                    campo: CampoTexto::nuevo(texto),
                    visible: false,
                    error: Some(error.to_string()),
                });
            }
        }
    }

    /// Abre el diálogo CLAVE con el texto y el QR si cabe.
    fn abrir_clave(
        &mut self,
        clave: &crate::sincronizacion::cifrado::ClaveSincronizacion,
        sincronizar_al_cerrar: bool,
    ) {
        let texto = clave.texto();
        let qr = crate::sincronizacion::qr::lineas(texto.as_str()).ok();
        self.dialogo = Some(Dialogo::ClaveSincronizacion {
            clave: texto,
            qr,
            sincronizar_al_cerrar,
        });
    }

    /// k: muestra la clave guardada en el llavero.
    fn mostrar_clave(&mut self) {
        // Con el llavero de fichero cerrado, antes se pide la frase (Fase 17);
        // sin fichero no hay clave que mostrar y se dice como siempre.
        if self.aplazar_por_llavero(llavero::UsoLlavero::Leer, || {
            llavero::Continuacion::MostrarClave
        }) {
            return;
        }
        let llavero = self.llavero.clone();
        match crate::sincronizacion::equipos::clave_del_llavero(&*llavero) {
            Ok(Some(clave)) => self.abrir_clave(&clave, false),
            Ok(None) => self.mensaje("no hay clave de sincronización en el llavero", true),
            Err(error) => self.mensaje(error, true),
        }
    }

    /// s: pasada inmediata, o el diálogo de borrados si está en pausa.
    fn sincronizar_ahora(&mut self) {
        if !self.config.sincronizacion.activa() {
            self.mensaje(
                "la sincronización no está configurada: n para elegir la carpeta",
                true,
            );
            return;
        }
        if let Some(pendientes) = self.sincronizacion.pausa.clone() {
            self.dialogo = Some(Dialogo::ImportacionBorrados { pendientes });
            return;
        }
        self.solicitar_pasada();
    }

    fn confirmar_mostrar_clave(&mut self) {
        self.dialogo = Some(Dialogo::Confirmar {
            titulo: "MOSTRAR CLAVE".to_string(),
            lineas: vec![
                "Se mostrará la clave de sincronización en pantalla.".to_string(),
                "No la guardes en un fichero ni la envíes por un canal inseguro.".to_string(),
            ],
            peligro: false,
            accion: AccionDialogo::Inventario(AccionInventario::MostrarClave),
        });
    }

    fn confirmar_quitar_equipo(&mut self) {
        let Some(equipo) = self.sincronizacion.equipo_seleccionado().cloned() else {
            return;
        };
        if equipo.es_este {
            self.mensaje("este equipo no se puede quitar a sí mismo", true);
            return;
        }
        if equipo.estado == crate::almacen::equipos::ESTADO_QUITADO {
            self.mensaje("ese equipo ya está quitado", true);
            return;
        }
        self.dialogo = Some(Dialogo::Confirmar {
            titulo: "QUITAR EQUIPO".to_string(),
            lineas: vec![
                format!(
                    "Se quitará «{}» de la sincronización y se borrará su fichero",
                    equipo.nombre
                ),
                "de la carpeta. La clave cambiará: los demás equipos tendrán que".to_string(),
                "introducir la nueva.".to_string(),
            ],
            peligro: true,
            accion: AccionDialogo::Inventario(AccionInventario::QuitarEquipo(equipo.uuid)),
        });
    }

    fn confirmar_rotar_clave(&mut self) {
        self.dialogo = Some(Dialogo::Confirmar {
            titulo: "CAMBIAR LA CLAVE".to_string(),
            lineas: vec![
                "Se generará una clave nueva y este equipo volverá a cifrar su".to_string(),
                "fichero. Los demás equipos tendrán que introducirla.".to_string(),
            ],
            peligro: true,
            accion: AccionDialogo::Inventario(AccionInventario::RotarClave),
        });
    }

    fn confirmar_desactivar(&mut self) {
        self.dialogo = Some(Dialogo::Confirmar {
            titulo: "DESACTIVAR AQUÍ".to_string(),
            lineas: vec![
                "Se borrará el fichero de este equipo de la carpeta y la clave del".to_string(),
                "llavero. magi.db y los datos de este equipo quedan intactos.".to_string(),
            ],
            peligro: true,
            accion: AccionDialogo::Inventario(AccionInventario::Desactivar),
        });
    }

    fn confirmar_recuperar_conflicto(&mut self) {
        let Some(conflicto) = self.sincronizacion.conflicto_seleccionado().cloned() else {
            return;
        };
        use crate::almacen::conflictos as conflictos_bd;
        if conflicto.tipo == conflictos_bd::TIPO_BORRADO {
            self.mensaje(
                "un borrado aplazado no se recupera: a lo acepta o d lo descarta",
                true,
            );
            return;
        }
        if conflicto.tipo == conflictos_bd::TIPO_HUERFANO {
            self.mensaje("un huérfano no se recupera: d lo descarta", true);
            return;
        }
        self.dialogo = Some(Dialogo::Confirmar {
            titulo: "RECUPERAR MI VERSIÓN".to_string(),
            lineas: vec![
                format!(
                    "Se volverá a escribir {} «{}» con tu versión perdedora,",
                    crate::ui::sincronizacion::etiqueta_de_elemento(&conflicto.elemento_tipo),
                    conflicto.nombre
                ),
                "con una edición nueva que ganará en todos los equipos.".to_string(),
            ],
            peligro: false,
            accion: AccionDialogo::Inventario(AccionInventario::RecuperarConflicto(conflicto.id)),
        });
    }

    fn confirmar_aceptar_conflicto(&mut self) {
        let Some(conflicto) = self.sincronizacion.conflicto_seleccionado().cloned() else {
            return;
        };
        use crate::almacen::conflictos as conflictos_bd;
        let (titulo, lineas, peligro) = match conflicto.tipo.as_str() {
            conflictos_bd::TIPO_HUELLA => (
                "ACEPTAR LA HUELLA DEL OTRO EQUIPO",
                vec![
                    format!(
                        "Se sustituirá la huella de «{}» por la que aceptó el otro",
                        conflicto.nombre
                    ),
                    "equipo, con copia previa de known_hosts.".to_string(),
                ],
                true,
            ),
            conflictos_bd::TIPO_BORRADO => {
                if self.hay_trabajo_vivo(&conflicto.elemento_tipo, &conflicto.uuid) {
                    self.mensaje(
                        "no se puede aceptar el borrado: hay sesiones o túneles en marcha",
                        true,
                    );
                    return;
                }
                (
                    "ACEPTAR EL BORRADO APLAZADO",
                    vec![
                        format!(
                            "Se borrará {} «{}» de este equipo (la copia ya existe).",
                            crate::ui::sincronizacion::etiqueta_de_elemento(
                                &conflicto.elemento_tipo
                            ),
                            conflicto.nombre
                        ),
                        "El borrado ya se aplicó en el otro equipo.".to_string(),
                    ],
                    true,
                )
            }
            _ => {
                self.mensaje(
                    "ese conflicto no se acepta: r recupera tu versión o d lo descarta",
                    true,
                );
                return;
            }
        };
        self.dialogo = Some(Dialogo::Confirmar {
            titulo: titulo.to_string(),
            lineas: lineas.into_iter().collect(),
            peligro,
            accion: AccionDialogo::Inventario(AccionInventario::AceptarConflicto(conflicto.id)),
        });
    }

    fn confirmar_descartar_conflicto(&mut self) {
        let Some(conflicto) = self.sincronizacion.conflicto_seleccionado().cloned() else {
            return;
        };
        self.dialogo = Some(Dialogo::Confirmar {
            titulo: "DESCARTAR CONFLICTO".to_string(),
            lineas: vec![
                format!(
                    "Se descartará el conflicto de {} «{}».",
                    crate::ui::sincronizacion::etiqueta_de_elemento(&conflicto.elemento_tipo),
                    conflicto.nombre
                ),
                "Se conservará 90 días en el registro de conflictos.".to_string(),
            ],
            peligro: true,
            accion: AccionDialogo::Inventario(AccionInventario::DescartarConflicto(conflicto.id)),
        });
    }

    /// Muestra el detalle de los campos que difieren del conflicto elegido.
    fn detalle_conflicto_seleccionado(&mut self) {
        let Some(conflicto) = self.sincronizacion.conflicto_seleccionado().cloned() else {
            return;
        };
        let lineas = self.detalle_de_conflicto(&conflicto);
        self.dialogo = Some(Dialogo::Detalle {
            titulo: "CONFLICTO DE SINCRONIZACIÓN".to_string(),
            lineas,
            tunel_caido: None,
        });
    }

    /// Detalle legible de un conflicto: quién ganó y en qué campos difieren.
    fn detalle_de_conflicto(
        &self,
        conflicto: &crate::almacen::conflictos::Conflicto,
    ) -> Vec<String> {
        use crate::almacen::conflictos as conflictos_bd;
        let cuando = crate::app::sincronizacion::hace(&conflicto.detectado_en)
            .unwrap_or_else(|| conflicto.detectado_en.clone());
        let equipo = conflicto
            .equipo_ganador
            .as_deref()
            .map(|uuid| {
                self.sincronizacion
                    .equipos
                    .iter()
                    .find(|equipo| equipo.uuid == uuid)
                    .map(|equipo| equipo.nombre.clone())
                    .unwrap_or_else(|| uuid.to_string())
            })
            .unwrap_or_else(|| "—".to_string());
        let mut lineas = Vec::new();
        match conflicto.tipo.as_str() {
            conflictos_bd::TIPO_HUELLA => {
                lineas.push(format!(
                    "huella de «{}» · detectada {cuando}",
                    conflicto.nombre
                ));
                match crate::sincronizacion::huellas::datos_huella_ganadora(conflicto) {
                    Some(datos) => {
                        let autor = if datos.nombre.is_empty() {
                            "otro equipo".to_string()
                        } else {
                            datos.nombre.clone()
                        };
                        lineas.push(format!("{autor} aceptó {} {}", datos.tipo, datos.huella));
                        if !datos.aceptada_en.is_empty() {
                            lineas.push(format!(
                                "aceptada {}",
                                crate::app::sincronizacion::fecha_corta(&datos.aceptada_en)
                            ));
                        }
                        lineas.push("a aceptar la del otro equipo · d mantener la mía".to_string());
                    }
                    None => lineas
                        .push("no se pudo leer la huella que ganó; d mantiene la tuya".to_string()),
                }
            }
            conflictos_bd::TIPO_BORRADO => {
                lineas.push(format!(
                    "borrado aplazado de {} «{}» · {cuando}",
                    crate::ui::sincronizacion::etiqueta_de_elemento(&conflicto.elemento_tipo),
                    conflicto.nombre
                ));
                if self.hay_trabajo_vivo(&conflicto.elemento_tipo, &conflicto.uuid) {
                    lineas.push(
                        "tiene sesiones, túneles o transferencias en marcha: a espera a que terminen"
                            .to_string(),
                    );
                } else {
                    lineas.push("sin trabajo vivo: a lo acepta, d lo descarta".to_string());
                }
            }
            conflictos_bd::TIPO_HUERFANO => {
                lineas.push(format!(
                    "huérfano: {} «{}» perdió su host · {cuando}",
                    crate::ui::sincronizacion::etiqueta_de_elemento(&conflicto.elemento_tipo),
                    conflicto.nombre
                ));
                lineas.push("d lo descarta; no se puede recuperar sin su host".to_string());
            }
            _ => {
                lineas.push(format!(
                    "{} «{}» · ganó {equipo} · {cuando}",
                    crate::ui::sincronizacion::etiqueta_de_elemento(&conflicto.elemento_tipo),
                    conflicto.nombre
                ));
                if let Some(perdedora) = &conflicto.version_perdedora_json {
                    if let Ok(valor) = serde_json::from_str::<serde_json::Value>(perdedora) {
                        let actual = self.contenido_actual(&conflicto.uuid);
                        if let (Some(perdidos), Some(ganados)) = (
                            valor.as_object(),
                            actual.as_ref().and_then(serde_json::Value::as_object),
                        ) {
                            let mut claves: Vec<&String> = perdidos.keys().collect();
                            for clave in ganados.keys() {
                                if !perdidos.contains_key(clave) {
                                    claves.push(clave);
                                }
                            }
                            claves.sort();
                            for clave in claves {
                                let mio = perdidos.get(clave);
                                let suyo = ganados.get(clave);
                                if mio != suyo {
                                    lineas.push(format!(
                                        "campo «{clave}»: tu versión {} · ganó {}",
                                        valor_legible(mio),
                                        valor_legible(suyo)
                                    ));
                                }
                            }
                        }
                    }
                }
                lineas.push("r recupera tu versión como edición nueva · d descarta".to_string());
            }
        }
        lineas
    }

    /// Contenido actual de un elemento que viaja, por su uuid.
    fn contenido_actual(&self, uuid: &str) -> Option<serde_json::Value> {
        let candidatos = crate::sincronizacion::elementos::estado_local(
            self.almacen.conexion(),
            &self.rutas.hogar,
        )
        .ok()?;
        candidatos
            .into_iter()
            .find(|candidato| candidato.uuid == uuid)
            .and_then(|candidato| candidato.contenido)
    }

    /// Actualiza el detalle que pinta la vista CONFLICTOS.
    fn actualizar_detalle_conflicto(&mut self) {
        self.sincronizacion.detalle = match self.sincronizacion.conflicto_seleccionado() {
            Some(conflicto) => self.detalle_de_conflicto(conflicto),
            None => Vec::new(),
        };
    }

    /// ¿Hay trabajo vivo que impida aplicar un borrado? (Fase 10, §7.3).
    fn hay_trabajo_vivo(&self, tipo: &str, uuid: &str) -> bool {
        match tipo {
            "host" => match self.id_por_uuid("HOSTS", uuid) {
                Some(id) => self.host_con_trabajo(id),
                None => false,
            },
            "tunel" => match self.id_por_uuid("TUNELES", uuid) {
                Some(id) => self.tuneles_activos.contains_key(&id),
                None => false,
            },
            _ => false,
        }
    }

    /// id local de una fila por su uuid (solo tablas del inventario).
    fn id_por_uuid(&self, tabla: &str, uuid: &str) -> Option<i64> {
        self.almacen
            .conexion()
            .query_row(
                &format!("SELECT id FROM {tabla} WHERE uuid = ?1"),
                rusqlite::params![uuid],
                |fila| fila.get(0),
            )
            .ok()
    }

    /// Sesiones, túneles, transferencias o ejecuciones en curso de un host.
    fn host_con_trabajo(&self, host_id: i64) -> bool {
        if self.host_conectando == Some(host_id) {
            return true;
        }
        if self
            .pestanas
            .iter()
            .any(|pestaña| pestaña.host_id == host_id && pestaña.viva())
        {
            return true;
        }
        if self
            .tuneles_activos
            .values()
            .any(|info| info.host_id == host_id)
        {
            return true;
        }
        if self.resultados.ejecuciones.iter().any(|ejecucion| {
            ejecucion.estado == protocolo::EstadoEjecucion::EnCurso
                && ejecucion.hosts.iter().any(|host| host.host_id == host_id)
        }) {
            return true;
        }
        if let Some(archivos) = &self.archivos {
            if archivos.host_id == host_id
                && archivos
                    .cola
                    .iter()
                    .any(|transferencia| !transferencia.estado.terminada())
            {
                return true;
            }
        }
        false
    }

    /// Acciones confirmadas de la sincronización del inventario.
    fn ejecutar_accion_inventario(&mut self, accion: AccionInventario) {
        use crate::almacen::conflictos as conflictos_bd;
        match accion {
            AccionInventario::MostrarClave => self.mostrar_clave(),
            AccionInventario::QuitarEquipo(uuid) => {
                // Quitar borra el fichero del equipo antes de rotar la clave:
                // el llavero tiene que estar listo antes de empezar (Fase 17).
                if self
                    .necesidad_llavero(llavero::UsoLlavero::Escribir)
                    .is_some()
                {
                    self.pedir_llavero(Some(llavero::Continuacion::QuitarEquipo(uuid)));
                    return;
                }
                let llavero = self.llavero.clone();
                match crate::sincronizacion::equipos::quitar(
                    self.almacen.conexion(),
                    &self.rutas,
                    &mut self.config,
                    &uuid,
                    &*llavero,
                ) {
                    Ok(clave) => {
                        self.iniciar_vigilancia();
                        self.recargar_sincronizacion();
                        self.abrir_clave(&clave, true);
                    }
                    Err(error) => self.mensaje(error.to_string(), true),
                }
            }
            AccionInventario::RotarClave => {
                if self.aplazar_por_llavero(llavero::UsoLlavero::Escribir, || {
                    llavero::Continuacion::RotarClave
                }) {
                    return;
                }
                let llavero = self.llavero.clone();
                match crate::sincronizacion::equipos::rotar(
                    self.almacen.conexion(),
                    &self.rutas,
                    &mut self.config,
                    &*llavero,
                ) {
                    Ok(clave) => {
                        self.recargar_sincronizacion();
                        self.abrir_clave(&clave, true);
                    }
                    Err(error) => self.mensaje(error.to_string(), true),
                }
            }
            AccionInventario::Desactivar => {
                if self.aplazar_por_llavero(llavero::UsoLlavero::Leer, || {
                    llavero::Continuacion::Desactivar
                }) {
                    return;
                }
                let llavero = self.llavero.clone();
                // Sin fichero de llavero no hay clave que olvidar: desactivar
                // sigue valiendo (Fase 17).
                let llavero = llavero::OlvidoSinFichero(&*llavero);
                match crate::sincronizacion::equipos::desactivar(
                    self.almacen.conexion(),
                    &self.rutas,
                    &mut self.config,
                    &llavero,
                ) {
                    Ok(()) => {
                        self.sincronizacion.generacion_vigilancia += 1;
                        if let Some(tarea) = self.sincronizacion.vigilancia.take() {
                            tarea.abort();
                        }
                        self.sincronizacion.estado =
                            crate::sincronizacion::EstadoPasada::SinConfigurar;
                        self.sincronizacion.pausa = None;
                        self.sincronizacion.huella = None;
                        self.sincronizacion.avisos.clear();
                        self.recargar_sincronizacion();
                        self.mensaje("sincronización desactivada; magi.db queda intacta", false);
                    }
                    Err(error) => self.mensaje(error.to_string(), true),
                }
            }
            AccionInventario::AplicarBorrados => {
                self.solicitar_pasada_con(crate::sincronizacion::PoliticaBorrados::Aplicar);
            }
            AccionInventario::MantenerMios => {
                self.solicitar_pasada_con(crate::sincronizacion::PoliticaBorrados::Mantener);
            }
            AccionInventario::RecuperarConflicto(id) => {
                let conflicto = match conflictos_bd::obtener(self.almacen.conexion(), id) {
                    Ok(Some(conflicto)) => conflicto,
                    Ok(None) => {
                        self.mensaje("el conflicto ya no existe", true);
                        self.recargar_conflictos();
                        return;
                    }
                    Err(error) => {
                        self.mensaje(error.to_string(), true);
                        return;
                    }
                };
                match crate::sincronizacion::aplicacion::recuperar_version(
                    self.almacen.conexion(),
                    &conflicto,
                    &self.rutas.hogar,
                ) {
                    Ok(()) => {
                        self.mensaje("versión recuperada como edición nueva", false);
                        self.recargar_tras_conflicto();
                    }
                    Err(error) => self.mensaje(error.to_string(), true),
                }
            }
            AccionInventario::AceptarConflicto(id) => {
                let conflicto = match conflictos_bd::obtener(self.almacen.conexion(), id) {
                    Ok(Some(conflicto)) => conflicto,
                    Ok(None) => {
                        self.mensaje("el conflicto ya no existe", true);
                        self.recargar_conflictos();
                        return;
                    }
                    Err(error) => {
                        self.mensaje(error.to_string(), true);
                        return;
                    }
                };
                match conflicto.tipo.as_str() {
                    conflictos_bd::TIPO_HUELLA => {
                        match crate::sincronizacion::huellas::aceptar_conflicto(
                            self.almacen.conexion(),
                            &self.rutas.fichero_known_hosts(),
                            &conflicto,
                        ) {
                            Ok(()) => {
                                self.mensaje("huella del otro equipo aceptada", false);
                                self.recargar_tras_conflicto();
                            }
                            Err(error) => self.mensaje(error.to_string(), true),
                        }
                    }
                    conflictos_bd::TIPO_BORRADO => {
                        if self.hay_trabajo_vivo(&conflicto.elemento_tipo, &conflicto.uuid) {
                            self.mensaje("no se puede aceptar el borrado: hay trabajo vivo", true);
                            return;
                        }
                        let borrado = match conflicto.elemento_tipo.as_str() {
                            "host" => self
                                .id_por_uuid("HOSTS", &conflicto.uuid)
                                .map(|host_id| self.almacen.borrar_host(host_id)),
                            "tunel" => self
                                .id_por_uuid("TUNELES", &conflicto.uuid)
                                .map(|tunel_id| self.almacen.borrar_tunel(tunel_id)),
                            _ => None,
                        };
                        match borrado {
                            Some(Ok(())) => {
                                if let Err(error) = conflictos_bd::resolver(
                                    self.almacen.conexion(),
                                    conflicto.id,
                                    conflictos_bd::RESOLUCION_ACEPTADO,
                                ) {
                                    self.mensaje(error.to_string(), true);
                                } else {
                                    self.mensaje("borrado aplazado aplicado", false);
                                    self.recargar_tras_conflicto();
                                }
                            }
                            Some(Err(error)) => self.mensaje(error.to_string(), true),
                            None => self.mensaje(
                                "ya no se puede aplicar ese borrado: el elemento no existe",
                                true,
                            ),
                        }
                    }
                    _ => self.mensaje(
                        "ese conflicto no se acepta: r recupera tu versión o d lo descarta",
                        true,
                    ),
                }
            }
            AccionInventario::DescartarConflicto(id) => {
                match conflictos_bd::resolver(
                    self.almacen.conexion(),
                    id,
                    conflictos_bd::RESOLUCION_DESCARTADO,
                ) {
                    Ok(()) => {
                        self.mensaje("conflicto descartado", false);
                        self.recargar_tras_conflicto();
                    }
                    Err(error) => self.mensaje(error.to_string(), true),
                }
            }
            AccionInventario::ReunirEquipo => {
                match crate::sincronizacion::equipos::reunir(
                    self.almacen.conexion(),
                    &self.rutas,
                    &mut self.config,
                ) {
                    Ok(_uuid) => {
                        self.iniciar_vigilancia();
                        self.recargar_sincronizacion();
                        self.abrir_unir_equipo(Vec::new());
                        self.mensaje(
                            "equipo reincorporado: pega la clave nueva de la carpeta",
                            false,
                        );
                    }
                    Err(error) => self.mensaje(error.to_string(), true),
                }
            }
        }
    }

    /// Tras resolver un conflicto: recarga inventario, conflictos y vista.
    fn recargar_tras_conflicto(&mut self) {
        if let Err(error) = self.recargar_inventario() {
            warn!("no se pudo recargar el inventario: {error}");
        }
        self.recargar_tuneles();
        self.recargar_snippets();
        self.recargar_sincronizacion();
    }

    /// Deja la App en la vista SINCRONIZACIÓN con una carpeta configurada y un
    /// estado de pasada, para las instantáneas (superficie de pruebas).
    #[doc(hidden)]
    pub fn probar_sincronizacion(
        &mut self,
        carpeta: &str,
        estado: crate::sincronizacion::EstadoPasada,
    ) {
        self.config.sincronizacion.carpeta = Some(carpeta.to_string());
        self.sincronizacion.estado = estado;
        self.sincronizacion.terminada_en = Some(chrono::Local::now());
        self.sincronizacion.reloj_visto = self.reloj_de_este();
        self.recargar_sincronizacion();
        self.sucio = true;
    }

    /// Procesa un resultado de pasada como si llegara de una pasada real (lo
    /// usan las pruebas de interfaz, que no ejecutan el backend entero).
    #[doc(hidden)]
    pub fn probar_resultado_pasada(&mut self, resultado: crate::sincronizacion::ResultadoPasada) {
        self.resultado_pasada(resultado);
        self.sucio = true;
    }

    fn ejecutar_accion(&mut self, accion: AccionDialogo) {
        match accion {
            AccionDialogo::Nada => {}
            AccionDialogo::IniciarEscrituraVarios(sesiones) => {
                self.iniciar_escritura_varios_desde_sesiones(sesiones, None);
            }
            AccionDialogo::PegarVariasLineas => self.confirmar_pegado_en_espera(),
            AccionDialogo::CerrarPestanaTerminandoTmux {
                sesion_id,
                host_id,
                servidor,
                nombre,
            } => {
                self.servidor
                    .enviar(protocolo::MensajeCliente::Cerrar { sesion_id });
                self.terminar_tmux(host_id, servidor, nombre);
            }
            AccionDialogo::Persistentes(accion) => self.ejecutar_accion_persistentes(accion),
            AccionDialogo::Agentes(accion) => self.ejecutar_accion_agentes(accion),
            AccionDialogo::Snippets(accion) => self.ejecutar_accion_snippets(accion),
            AccionDialogo::Lanzar(accion) => self.ejecutar_accion_lanzar(accion),
            AccionDialogo::Resultados(accion) => self.ejecutar_accion_resultados(accion),
            AccionDialogo::Edicion(accion) => self.ejecutar_accion_edicion(accion),
            AccionDialogo::Permisos(accion) => self.ejecutar_accion_permisos(accion),
            AccionDialogo::Sincronizar(accion) => self.ejecutar_accion_sincronizar(accion),
            AccionDialogo::Guardadas(accion) => self.ejecutar_accion_guardadas(accion),
            AccionDialogo::Inventario(accion) => self.ejecutar_accion_inventario(accion),
            AccionDialogo::BorrarHost(id) => {
                if let Err(error) = self.almacen.borrar_host(id) {
                    self.mensaje(error.to_string(), true);
                } else {
                    self.mensaje("host borrado", false);
                    let _ = self.recargar_inventario();
                    // Sus túneles caen en cascada en la tabla; el servidor los
                    // para al enterarse (si no, seguirían escuchando).
                    self.avisar_recarga_tuneles(id);
                    self.recargar_tuneles();
                }
            }
            AccionDialogo::BorrarGrupo(id) => match self.almacen.borrar_grupo(id) {
                Ok(()) => {
                    self.mensaje("grupo borrado; sus hosts pasan a «sin grupo»", false);
                    let _ = self.recargar_inventario();
                }
                Err(error) => self.mensaje(error.to_string(), true),
            },
            AccionDialogo::RenombrarGrupo { id, nombre } => {
                match self.almacen.renombrar_grupo(id, &nombre) {
                    Ok(()) => {
                        let _ = self.recargar_inventario();
                    }
                    Err(error) => self.mensaje(error.to_string(), true),
                }
            }
            AccionDialogo::CrearGrupo { nombre } => match self.almacen.crear_grupo(&nombre) {
                Ok(_) => {
                    let _ = self.recargar_inventario();
                }
                Err(error) => self.mensaje(error.to_string(), true),
            },
            AccionDialogo::MoverHost { host_id, grupo_id } => {
                if let Err(error) = self.almacen.mover_host_a_grupo(host_id, grupo_id) {
                    self.mensaje(error.to_string(), true);
                } else {
                    let _ = self.recargar_inventario();
                }
            }
            AccionDialogo::CerrarSesion => self.cerrar_pestaña_activa(),
            AccionDialogo::CerrarPestana(sesion_id) => {
                self.servidor
                    .enviar(protocolo::MensajeCliente::Cerrar { sesion_id });
            }
            AccionDialogo::VolverASesion { sesion_id } => {
                // La pestaña pudo cerrarse o volver mientras se preguntaba.
                let sigue_soltada = self
                    .pestanas
                    .iter()
                    .any(|pestana| pestana.sesion_id == sesion_id && pestana.soltada().is_some());
                if sigue_soltada {
                    self.volver_a_la_sesion(sesion_id, false);
                } else {
                    self.mensaje("la pestaña ya no está soltada", true);
                }
            }
            AccionDialogo::ApagarServidor => {
                // El servidor cierra las sesiones (anotándolas) y se apaga.
                self.servidor.enviar(protocolo::MensajeCliente::Parar);
                self.pestanas.clear();
                self.avisos_vistos.clear();
                self.escritorios.clear();
                self.peticiones_escritorio.clear();
                self.aperturas_escritorio.clear();
                self.enlace_visible = None;
                self.contrasenas_escritorio_pendientes.clear();
                self.pila_dialogos
                    .retain(|dialogo| !matches!(dialogo, Dialogo::Escritorio(_)));
                self.pestana_activa = None;
                self.agentes_servidor_caido();
                self.servidor = cliente::Cliente::sin_servidor();
                self.servidor_pid = None;
                self.servidor_desde = None;
                if self.vista == Vista::Sesion {
                    self.volver_tras_cierre();
                }
                if self.vista == Vista::Sesiones {
                    self.mensaje("servidor apagado", false);
                }
            }
            AccionDialogo::CerrarSesionYAbrir(host_id) => {
                self.abrir_al_cerrar = Some(host_id);
                self.cerrar_pestaña_activa();
            }
            AccionDialogo::Salir => {
                // Ya no se usa: salir no cierra sesiones (D36).
                self.salir = true;
            }
            AccionDialogo::BorrarArchivos { lado, rutas } => {
                self.borrar_archivos(lado, rutas);
            }
            AccionDialogo::VerRemotoGrande { ruta, .. } => {
                self.ver_remoto(&ruta);
            }
            AccionDialogo::CancelarTransferencia(id) => {
                self.servidor
                    .enviar(protocolo::MensajeCliente::CancelarTransferencia { id });
            }
            AccionDialogo::VolverDeArchivos => self.volver_de_archivos(),
            AccionDialogo::ActivarTunel(id) => self.pedir_tunel(id, PeticionTunel::Activar),
            AccionDialogo::PararTunel(id) => self.pedir_tunel(id, PeticionTunel::Parar),
            AccionDialogo::EditarTunelActivo(id) => {
                // Parar primero: los datos del formulario quedan fijados ahora.
                self.pedir_tunel(id, PeticionTunel::Parar);
                self.abrir_formulario_tunel(id, true);
            }
            AccionDialogo::BorrarTunel { id, host_id } => {
                match self.almacen.borrar_tunel(id) {
                    Ok(()) => {
                        self.recargar_tuneles();
                        // El servidor para el túnel si estaba vivo.
                        self.avisar_recarga_tuneles(host_id);
                        self.mensaje("túnel borrado", false);
                    }
                    Err(error) => self.mensaje(error.to_string(), true),
                }
            }
            AccionDialogo::DescartarFicha => {
                self.ficha = None;
                self.vista = Vista::Hosts;
            }
            AccionDialogo::DescartarFichaHacia(vista) => {
                self.ficha = None;
                match vista {
                    Vista::Flota => self.entrar_en_flota(),
                    Vista::Hosts => self.ir_a_hosts(),
                    Vista::Identidades => self.ir_a_identidades(),
                    Vista::Registro => self.ir_a_registro(),
                    Vista::Tuneles => self.ir_a_tuneles(),
                    Vista::Snippets => self.ir_a_snippets(),
                    Vista::Resultados => self.ir_a_resultados(),
                    Vista::Servicios => self.abrir_servicios(None),
                    Vista::Agentes => self.abrir_agentes(),
                    _ => self.vista = vista,
                }
            }
            AccionDialogo::RevocarIdentidad(id) => {
                match self.almacen.revocar_identidad(id, &self.rutas.hogar) {
                    Ok(afectados) => {
                        self.anotar(
                            crate::registro::REFERENCIA_REVOCADA,
                            None,
                            Some(id),
                            &format!("{afectados} host(s) pasan a identidad auto"),
                            ResultadoRegistro::Ok,
                        );
                        self.mensaje(
                            "revocada; la clave sigue en ~/.ssh y en el agente: bórrala a mano si procede",
                            false,
                        );
                        if self.config.exportar_al_guardar {
                            self.exportar(false, true);
                        }
                        if let Err(error) = self.recargar_inventario() {
                            warn!("no se pudo recargar el inventario: {error}");
                        }
                        self.recargar_identidades();
                    }
                    Err(error) => self.mensaje(error.to_string(), true),
                }
            }
            AccionDialogo::OlvidarContrasena {
                host_id: _,
                nombre,
                usuario,
            } => match self.llavero.olvidar_contrasena(&nombre, &usuario) {
                Ok(true) => self.mensaje(
                    format!("contraseña de «{nombre}» borrada del llavero"),
                    false,
                ),
                Ok(false) => self.mensaje("no había contraseña guardada en el llavero", false),
                Err(error) => self.mensaje(error.to_string(), true),
            },
            AccionDialogo::PurgarRegistro(corte) => match self.almacen.purgar_registro(&corte) {
                Ok(borradas) => {
                    self.mensaje(format!("{borradas} entradas purgadas del registro"), false);
                    if self.vista == Vista::Registro {
                        self.recargar_registro();
                    }
                }
                Err(error) => self.mensaje(error.to_string(), true),
            },
            AccionDialogo::InsertarInclude => {
                let config = self.rutas.fichero_ssh_config();
                let magi_config = self.rutas.fichero_magi_config();
                match sshconfig::exportar::insertar_include(&config, &magi_config) {
                    Ok(copia) => self.mensaje(
                        format!("Include añadido; copia de seguridad en {}", copia.display()),
                        false,
                    ),
                    Err(error) => self.mensaje(error.to_string(), true),
                }
            }
            AccionDialogo::CerrarEscritorio(escritorio_id) => {
                self.cerrar_escritorio(escritorio_id);
            }
            AccionDialogo::OlvidarHuellaEscritorio(host_id) => self.olvidar_huella(host_id),
            AccionDialogo::OlvidarContrasenaEscritorio { host_id, usuario } => {
                self.olvidar_contrasena_escritorio(host_id, &usuario);
            }
            AccionDialogo::GuardarEscritorioDirecto => {
                if let Some(ficha) = &mut self.ficha {
                    ficha.directo_confirmado = true;
                }
                self.guardar_ficha();
            }
        }
    }
}

/// Valor legible de un campo JSON para el detalle de un conflicto.
fn valor_legible(valor: Option<&serde_json::Value>) -> String {
    match valor {
        None | Some(serde_json::Value::Null) => "—".to_string(),
        Some(serde_json::Value::String(texto)) => texto.clone(),
        Some(serde_json::Value::Bool(cierto)) => if *cierto { "sí" } else { "no" }.to_string(),
        Some(serde_json::Value::Array(lista)) => {
            let partes: Vec<String> = lista
                .iter()
                .map(|valor| valor_legible(Some(valor)))
                .collect();
            partes.join(", ")
        }
        Some(otro) => {
            let texto = otro.to_string();
            if texto.chars().count() > 60 {
                format!("{}…", texto.chars().take(59).collect::<String>())
            } else {
                texto
            }
        }
    }
}

fn lanzar_tick(runtime: &tokio::runtime::Runtime, tx: mpsc::UnboundedSender<Evento>) {
    runtime.spawn(async move {
        let mut intervalo = tokio::time::interval(Duration::from_millis(200));
        loop {
            intervalo.tick().await;
            if tx.send(Evento::Tick).is_err() {
                break;
            }
        }
    });
}

/// Decide el aviso de una pestaña tras una difusión del servidor. El servidor
/// conserva el aviso hasta que una ventana enfoca la pestaña, pero cada
/// ventana lo da por visto al entrar en ella (`limpiar_actividad`): un aviso
/// cuya hora ya se vio aquí, o que llega a la pestaña que se está mirando, no
/// vuelve a aparecer; uno más nuevo, sí. Si el servidor ya no lo tiene
/// (alguna ventana lo vio), se quita.
fn conciliar_aviso(
    actual: &mut Option<protocolo::InfoAviso>,
    visto: &mut Option<i64>,
    difundido: Option<protocolo::InfoAviso>,
    viendo: bool,
) {
    match difundido {
        None => *actual = None,
        Some(aviso) => {
            if viendo || visto.is_some_and(|hora| aviso.hora <= hora) {
                *visto = Some(visto.map_or(aviso.hora, |hora| hora.max(aviso.hora)));
                *actual = None;
            } else {
                *actual = Some(aviso);
            }
        }
    }
}

fn usuario_local() -> String {
    crate::conexion::usuario_local()
}

/// Filas útiles para el PTY remoto: el alto de la ventana menos las cuatro
/// filas fijas de la vista Sesión (marco con el título, barra de pestañas,
/// barra de estado de la sesión y barra global inferior). Si se pide una fila
/// de más, el prompt del remoto queda oculto bajo la barra de estado.
pub fn alto_pty(filas: u16) -> u16 {
    filas.saturating_sub(4).max(1)
}

/// Fecha de corte de la purga del registro (90 días atrás).
fn corte_purga() -> String {
    (chrono::Local::now() - chrono::Duration::days(90))
        .format("%Y-%m-%dT%H:%M:%S%:z")
        .to_string()
}

fn cambiar_extension(ruta: &str, json: bool) -> String {
    let objetivo = if json { ".json" } else { ".csv" };
    let alternativa = if json { ".csv" } else { ".json" };
    if let Some(base) = ruta.strip_suffix(alternativa) {
        format!("{base}{objetivo}")
    } else {
        ruta.to_string()
    }
}

fn manejar_texto(texto: &mut String, tecla: KeyEvent) -> bool {
    match tecla.code {
        KeyCode::Char(caracter) if !tecla.modifiers.contains(KeyModifiers::CONTROL) => {
            texto.push(caracter);
            true
        }
        KeyCode::Backspace => {
            texto.pop();
            true
        }
        KeyCode::Delete => true,
        _ => false,
    }
}

fn opciones_grupo(grupos: &[Grupo]) -> Vec<Opcion> {
    let mut opciones = vec![Opcion {
        etiqueta: "sin grupo".to_string(),
        valor: ValorOpcion::Ninguno,
    }];
    for grupo in grupos {
        opciones.push(Opcion {
            etiqueta: grupo.nombre.clone(),
            valor: ValorOpcion::Grupo(grupo.id),
        });
    }
    opciones
}

fn opciones_salto(hosts: &[Host], excluido: Option<i64>) -> Vec<Opcion> {
    let mut opciones = vec![Opcion {
        etiqueta: "ninguno".to_string(),
        valor: ValorOpcion::Ninguno,
    }];
    for host in hosts {
        // «A través de» y salto solo por hosts SSH (Fase 12).
        if Some(host.id) == excluido || !host.tipo.es_ssh() {
            continue;
        }
        opciones.push(Opcion {
            etiqueta: host.nombre.clone(),
            valor: ValorOpcion::Salto(host.id),
        });
    }
    opciones
}

fn etiqueta_identidad(identidad: &IdentidadRef) -> String {
    match identidad {
        IdentidadRef::Auto => "auto".to_string(),
        IdentidadRef::Contrasena => "contraseña · se pide al conectar".to_string(),
        IdentidadRef::ContrasenaLlavero => "contraseña · llavero del sistema".to_string(),
        IdentidadRef::Agente(huella) => format!("agente · {}", acorta_huella(huella)),
        IdentidadRef::Fichero(ruta) => format!("fichero · {ruta}"),
    }
}

fn acorta_huella(huella: &str) -> String {
    let sin_prefijo = huella.trim_start_matches("SHA256:");
    let recorte: String = sin_prefijo.chars().take(12).collect();
    format!("SHA256:{recorte}…")
}

/// Datos de túnel de una línea de `opciones_extra`, si es una directiva de
/// reenvío que MAGI entiende (`None` en cualquier otro caso: comentario, línea
/// vacía o forma que no se representa). El `host_id` lo fija quien la importa.
fn reenvio_de_linea(linea: &str, numero: usize) -> Option<DatosTunel> {
    let limpia = linea.trim();
    if limpia.is_empty() || limpia.starts_with('#') {
        return None;
    }
    let mut partes = limpia.splitn(2, char::is_whitespace);
    let nombre = partes.next()?.to_string();
    let valor = partes.next().unwrap_or_default().trim().to_string();
    crate::sshconfig::tuneles::desde_directiva(&crate::sshconfig::parser::Directiva {
        nombre,
        valor,
        linea: numero,
    })
}

/// Valida que ninguna línea de `opciones_extra` sea un reenvío que MAGI ya sabe
/// representar como túnel: esos van a `TUNELES`. Las formas que `ssh` admite y
/// MAGI no representa (varios destinos en una directiva, reenvíos a un socket
/// local) siguen siendo opciones extra legítimas, y rechazarlas dejaría hosts
/// importados imposibles de guardar.
fn validar_reenvios_gestionados(texto: &str) -> Result<(), String> {
    for (indice, linea) in texto.lines().enumerate() {
        if crate::sshconfig::tuneles::reenvio_gestionado(linea) {
            let directiva = linea.split_whitespace().next().unwrap_or_default();
            return Err(format!(
                "línea {}: «{directiva}» ya la gestiona MAGI; usa los túneles de la ficha",
                indice + 1
            ));
        }
    }
    Ok(())
}

/// Instala el hook que restaura el terminal ante un panic.
pub fn instalar_hook_panico() {
    let original = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |informacion| {
        // El terminal exterior queda como estaba también tras un pánico
        // (pegado, foco, teclado de kitty y ratón; D314).
        crate::ui::desactivar_extras();
        crate::ui::restaurar_terminal();
        original(informacion);
    }));
}

/// Arranca el runtime de tokio, construye la app y ejecuta el bucle de la UI.
/// Lo que MAGI abre al arrancar (`magi <host>` y `magi sesion <nombre>`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AperturaInicial {
    /// Una pestaña nueva a ese host.
    Host(i64),
    /// Engancharse a una sesión persistente existente del tmux propio.
    Sesion { host_id: i64, nombre: String },
}

/// Con `abrir_al_arrancar`, se abre lo indicado al empezar.
pub fn ejecutar(
    rutas: Rutas,
    config: Config,
    tema: Tema,
    almacen: Almacen,
    aviso: Option<String>,
    abrir_al_arrancar: Option<AperturaInicial>,
) -> Result<()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .context("creando el runtime de tokio")?;
    let mut app = App::nuevo(rutas, config, tema, almacen, runtime, aviso)?;
    app.abrir_al_arrancar = abrir_al_arrancar;
    app.ejecutar()
}

// ------------------------------------------------------------------ archivos
//
// Vista Archivos (F4): dos paneles —local y remoto—, marcas de diferencia y
// cola de transferencias. Todo lo remoto lo ejecuta el servidor; aquí solo se
// decide, se pinta y se escribe lo local.

impl App {
    /// Época en segundos, para las fechas relativas del panel.
    pub fn ahora_epoca(&self) -> i64 {
        chrono::Local::now().timestamp()
    }

    /// Altura útil de un panel, para mover el cursor dentro de la ventana.
    fn alto_panel(&self) -> usize {
        let lista = match self.archivos.as_ref().map(|estado| estado.activo) {
            Some(crate::archivos::panel::Lado::Remoto) => Lista::ArchivosRemoto,
            _ => Lista::ArchivosLocal,
        };
        self.disposicion.filas(lista)
    }

    /// Host con el que abrir Archivos: el de la pestaña activa de Sesión o el
    /// seleccionado en la vista de la que se viene.
    fn host_para_archivos(&self) -> Option<i64> {
        if self.vista == Vista::Sesion {
            if let Some(indice) = self.pestana_activa {
                if let Some(pestana) = self.pestanas.get(indice) {
                    return Some(pestana.host_id);
                }
            }
        }
        if self.vista == Vista::Flota {
            return self.host_flota_seleccionado().map(|host| host.id);
        }
        self.host_seleccionado().map(|host| host.id)
    }

    /// Abre la vista Archivos con un host (o con el de la vista actual). Si ya
    /// estaba abierta con otro host, se conserva el panel local.
    pub fn abrir_archivos(&mut self, host_id: Option<i64>) {
        // Una carpeta que esperaba su canal de antes ya no vale.
        self.archivos_carpeta_pendiente = None;
        let Some(host_id) = host_id.or_else(|| self.host_para_archivos()) else {
            self.mensaje("selecciona un host para abrir sus archivos", true);
            return;
        };
        let Some(host) = self.hosts.iter().find(|host| host.id == host_id).cloned() else {
            self.mensaje("ese host ya no existe", true);
            return;
        };
        // Un escritorio no tiene SFTP (Fase 12).
        if !host.tipo.es_ssh() {
            self.mensaje(
                format!("«{}» es un escritorio: no tiene SFTP", host.nombre),
                true,
            );
            return;
        }
        if self
            .archivos
            .as_ref()
            .is_some_and(|estado| estado.host_id == host_id)
        {
            // Ya está abierto con ese host: solo se vuelve a la vista.
            self.vista = Vista::Archivos;
            return;
        }
        let ocultos = self.config.archivos.mostrar_ocultos;
        // Cambiar de host con `h` conserva el panel local: el usuario estaba
        // mirando un directorio de su máquina y no tiene por qué perderlo.
        let anterior = self
            .archivos
            .take()
            .filter(|estado| estado.host_id != host_id);
        let dir_local = match &anterior {
            Some(estado) => estado.local.ruta.clone(),
            None => host
                .sftp_dir_local
                .clone()
                .filter(|ruta| std::path::Path::new(ruta).is_dir())
                .unwrap_or_else(|| self.rutas.hogar.display().to_string()),
        };
        let sensibles = crate::archivos::sensibles::Sensibles::nuevo(&self.config.archivos.avisar);
        let mut estado = crate::archivos::EstadoArchivos {
            host_id,
            host_nombre: host.nombre.clone(),
            activo: crate::archivos::Lado::Local,
            local: match &anterior {
                Some(estado) => estado.local.clone(),
                None => crate::archivos::Panel::nuevo(dir_local, ocultos),
            },
            remoto: crate::archivos::Panel::nuevo(String::new(), ocultos),
            solo_local: false,
            motivo_solo_local: None,
            dir_inicio: String::new(),
            sensibles,
            peticiones: HashMap::new(),
            siguiente_peticion: 0,
            cola: Vec::new(),
            operacion: None,
            aviso: None,
            muestras: HashMap::new(),
            viendo: None,
            usuario_conexion: None,
            uid_conexion: None,
        };
        if estado.sensibles.vacia() {
            self.mensaje(
                "el aviso de ficheros sensibles está desactivado ([archivos] avisar)",
                false,
            );
        }
        listar_local(&mut estado, false);
        estado.nueva_peticion(crate::archivos::Peticion::AbrirSftp);
        self.servidor.enviar(protocolo::MensajeCliente::AbrirSftp {
            host_id,
            peticion_id: None,
            no_interactivo: false,
        });
        self.archivos = Some(estado);
        if self.vista != Vista::Archivos {
            self.vista_previa = Some(self.vista);
        }
        self.vista = Vista::Archivos;
        self.salir_de_sesion_si_hace_falta();
    }

    /// Abre Archivos (`F4`) del host en `carpeta`, con el foco en el panel
    /// remoto (`↵` sobre una ruta del resumen de una vía libre). `~` es el
    /// directorio de inicio del host. Si su canal SFTP aún no está abierto, la
    /// carpeta queda pendiente y la consume `sftp_abierto` en lugar de la ruta
    /// guardada; si no se puede listar, se queda en el directorio de inicio con
    /// el aviso de siempre.
    pub(crate) fn abrir_archivos_en(&mut self, host_id: i64, carpeta: String) {
        self.abrir_archivos(Some(host_id));
        if self.vista != Vista::Archivos {
            return;
        }
        let Some(estado) = self
            .archivos
            .as_mut()
            .filter(|estado| estado.host_id == host_id)
        else {
            return;
        };
        estado.activo = crate::archivos::Lado::Remoto;
        if estado.solo_local {
            let motivo = estado
                .motivo_solo_local
                .clone()
                .unwrap_or_else(|| "sin SFTP".to_string());
            self.mensaje(format!("no se puede abrir {carpeta}: {motivo}"), true);
            return;
        }
        let abriendo = estado
            .peticiones
            .values()
            .any(|peticion| matches!(peticion, crate::archivos::Peticion::AbrirSftp));
        if abriendo || estado.dir_inicio.is_empty() {
            self.archivos_carpeta_pendiente = Some((host_id, carpeta));
        } else {
            let ruta = agentes::fin_libre::ruta_en_el_host(&carpeta, &estado.dir_inicio);
            self.pedir_listado_remoto(ruta, crate::archivos::panel::MotivoListado::Operacion);
        }
    }

    /// Pide el listado de un directorio remoto.
    fn pedir_listado_remoto(
        &mut self,
        ruta: String,
        motivo: crate::archivos::panel::MotivoListado,
    ) {
        let Some(estado) = &mut self.archivos else {
            return;
        };
        if estado.solo_local {
            return;
        }
        let peticion = estado.nueva_peticion(crate::archivos::Peticion::ListarRemoto(motivo));
        let host_id = estado.host_id;
        self.servidor.enviar(protocolo::MensajeCliente::ListarDir {
            host_id,
            ruta,
            peticion_id: peticion,
        });
    }

    /// Refresca los dos paneles y recalcula las marcas.
    fn refrescar_archivos(&mut self, motivo: crate::archivos::panel::MotivoListado) {
        let Some(mut estado) = self.archivos.take() else {
            return;
        };
        listar_local(&mut estado, true);
        let ruta = estado.remoto.ruta.clone();
        self.archivos = Some(estado);
        if !ruta.is_empty() {
            self.pedir_listado_remoto(ruta, motivo);
        }
    }

    /// Guarda los últimos directorios del host (los escribe el bucle de UI,
    /// que es el único escritor de SQLite).
    fn guardar_dirs_sftp(&mut self) {
        let Some(estado) = &self.archivos else {
            return;
        };
        let local = estado.local.ruta.clone();
        let remoto = match estado.remoto.ruta.is_empty() {
            true => None,
            false => Some(estado.remoto.ruta.clone()),
        };
        let host_id = estado.host_id;
        if let Err(error) = self
            .almacen
            .fijar_dirs_sftp(host_id, Some(&local), remoto.as_deref())
        {
            tracing::warn!("no se pudieron guardar los directorios de archivos: {error}");
        }
    }

    /// Cambia el directorio del panel activo.
    fn cambiar_dir_activo(&mut self, ruta: String, al_padre: bool) {
        let remoto = self
            .archivos
            .as_ref()
            .is_some_and(|estado| estado.activo == crate::archivos::Lado::Remoto);
        if remoto {
            let ruta = if al_padre {
                crate::servidor::sftp::padre(&ruta)
            } else {
                ruta
            };
            self.pedir_listado_remoto(ruta, crate::archivos::panel::MotivoListado::Operacion);
        } else {
            let Some(estado) = &mut self.archivos else {
                return;
            };
            let camino = std::path::Path::new(&ruta);
            if !camino.is_dir() {
                self.mensaje(format!("«{ruta}» no es un directorio"), true);
                return;
            }
            // Se lista antes de cambiar la ruta: si el directorio no se puede
            // leer, el panel se queda donde estaba en vez de en blanco.
            match crate::archivos::local::listar(camino) {
                Ok(entradas) => {
                    estado.local.cambiar_ruta(ruta);
                    estado.local.fijar_entradas(entradas, false);
                    estado.recalcular_marcas();
                    self.guardar_dirs_sftp();
                }
                Err(motivo) => self.mensaje(motivo, true),
            }
        }
    }

    /// Teclas de la vista Archivos.
    fn tecla_archivos(&mut self, tecla: KeyEvent) {
        if self.dialogo.is_some() {
            return;
        }
        // El aviso de ficheros sensibles manda: hasta que se conteste, nada
        // más se atiende.
        if self
            .archivos
            .as_ref()
            .is_some_and(|estado| estado.aviso.is_some())
        {
            match tecla.code {
                KeyCode::Char('s') => {
                    let aviso = self
                        .archivos
                        .as_mut()
                        .and_then(|estado| estado.aviso.take());
                    if let Some(aviso) = aviso {
                        self.continuar_operacion(aviso.operacion);
                    }
                }
                KeyCode::Esc => {
                    if let Some(estado) = &mut self.archivos {
                        estado.aviso = None;
                        estado.operacion = None;
                    }
                    self.mensaje("no se ha subido nada", false);
                }
                _ => {}
            }
            return;
        }
        // Con el filtro activo, las teclas son del campo de texto.
        let filtrando = self
            .archivos
            .as_ref()
            .is_some_and(|estado| panel_activo(estado).filtro_activo);
        if filtrando {
            let Some(estado) = &mut self.archivos else {
                return;
            };
            let panel = panel_activo_mut(estado);
            match tecla.code {
                KeyCode::Esc => {
                    panel.filtro.clear();
                    panel.filtro_activo = false;
                    panel.seleccion = 0;
                }
                KeyCode::Enter => panel.filtro_activo = false,
                _ => {
                    if !panel_campo(panel, &tecla) {
                        return;
                    }
                }
            }
            if let Some(estado) = &mut self.archivos {
                panel_activo_mut(estado).seleccion = 0;
                panel_activo_mut(estado).desplazamiento = 0;
            }
            return;
        }

        let altura = self.alto_panel();
        match tecla.code {
            KeyCode::Esc => {
                let limpiado = self
                    .archivos
                    .as_mut()
                    .map(|estado| {
                        let panel = panel_activo_mut(estado);
                        if !panel.marcados.is_empty() {
                            panel.desmarcar_todo();
                            true
                        } else if !panel.filtro.is_empty() {
                            panel.filtro.clear();
                            true
                        } else {
                            false
                        }
                    })
                    .unwrap_or(false);
                if !limpiado {
                    self.volver_de_archivos();
                }
            }
            KeyCode::Char('q') => self.volver_de_archivos(),
            KeyCode::Tab | KeyCode::BackTab => {
                if let Some(estado) = &mut self.archivos {
                    estado.activo = estado.activo.contrario();
                }
            }
            KeyCode::Up | KeyCode::Char('k') => self.mover_panel(-1, altura),
            KeyCode::Down | KeyCode::Char('j') => self.mover_panel(1, altura),
            KeyCode::PageUp => self.mover_panel(-(altura as i32), altura),
            KeyCode::PageDown => self.mover_panel(altura as i32, altura),
            KeyCode::Home => self.ir_a_fila(0, altura),
            KeyCode::End => self.ir_a_fila(usize::MAX, altura),
            KeyCode::Backspace | KeyCode::Char('-') => self.subir_de_dir(),
            KeyCode::Enter => self.abrir_entrada(),
            KeyCode::Char(' ') => self.alternar_marca(altura),
            KeyCode::Char('a') => {
                if let Some(estado) = &mut self.archivos {
                    panel_activo_mut(estado).marcar_todo();
                }
            }
            KeyCode::Char('A') => {
                if let Some(estado) = &mut self.archivos {
                    panel_activo_mut(estado).desmarcar_todo();
                }
            }
            KeyCode::Char('.') => {
                if let Some(estado) = &mut self.archivos {
                    let panel = panel_activo_mut(estado);
                    panel.ocultos = !panel.ocultos;
                    panel.seleccion = 0;
                    panel.desplazamiento = 0;
                }
            }
            KeyCode::Char('/') => {
                if let Some(estado) = &mut self.archivos {
                    let panel = panel_activo_mut(estado);
                    panel.filtro_activo = true;
                    panel.filtro.clear();
                }
            }
            KeyCode::Char('R') => {
                self.refrescar_archivos(crate::archivos::panel::MotivoListado::Refresco)
            }
            KeyCode::Char('g') => {
                let ruta = self
                    .archivos
                    .as_ref()
                    .map(|estado| panel_activo(estado).ruta.clone())
                    .unwrap_or_default();
                let visible = acortar_hogar(&ruta, &self.rutas.hogar);
                self.dialogo = Some(Dialogo::EntradaTexto {
                    titulo: "IR A RUTA".to_string(),
                    etiqueta: "Ruta".to_string(),
                    campo: CampoTexto::nuevo(visible),
                    accion: EntradaTextoAccion::IrARuta,
                });
            }
            KeyCode::Char('i') => self.detalle_de_archivo(),
            KeyCode::Char('h') => self.abrir_paleta_sftp(),
            KeyCode::Char('t') => {
                self.seleccion_cola = 0;
                self.desplazamiento_cola = 0;
                self.vista = Vista::Transferencias;
            }
            KeyCode::Char('r') => self.abrir_renombrar(),
            KeyCode::Char('d') => {
                self.dialogo = Some(Dialogo::EntradaTexto {
                    titulo: "NUEVO DIRECTORIO".to_string(),
                    etiqueta: "Nombre".to_string(),
                    campo: CampoTexto::default(),
                    accion: EntradaTextoAccion::CrearDirectorio,
                });
            }
            KeyCode::Char('x') => self.pedir_borrado(),
            KeyCode::Char('c') => self.copiar_al_otro_panel(false),
            KeyCode::Char('m') => self.copiar_al_otro_panel(true),
            KeyCode::Char('E') => self.editar_entrada(),
            KeyCode::Char('p') => self.abrir_permisos(),
            KeyCode::Char('S') => self.abrir_sincronizar(),
            KeyCode::Char('L') => self.abrir_sincronizaciones(),
            _ => {}
        }
    }

    /// Teclas de la vista Transferencias (cola ampliada).
    fn tecla_transferencias(&mut self, tecla: KeyEvent) {
        if self.dialogo.is_some() {
            return;
        }
        let total = self
            .archivos
            .as_ref()
            .map(|estado| estado.cola.len())
            .unwrap_or(0);
        let altura = self.disposicion.filas(Lista::Transferencias);
        match tecla.code {
            KeyCode::Esc | KeyCode::Char('q') => self.vista = Vista::Archivos,
            KeyCode::Up | KeyCode::Char('k') => {
                self.seleccion_cola = self.seleccion_cola.saturating_sub(1);
                self.ajustar_cola(altura, total);
            }
            KeyCode::Down | KeyCode::Char('j') => {
                if total > 0 {
                    self.seleccion_cola = (self.seleccion_cola + 1).min(total - 1);
                }
                self.ajustar_cola(altura, total);
            }
            KeyCode::PageUp => {
                self.seleccion_cola = self.seleccion_cola.saturating_sub(altura);
                self.ajustar_cola(altura, total);
            }
            KeyCode::PageDown => {
                self.seleccion_cola = (self.seleccion_cola + altura).min(total.saturating_sub(1));
                self.ajustar_cola(altura, total);
            }
            KeyCode::Home => {
                self.seleccion_cola = 0;
                self.ajustar_cola(altura, total);
            }
            KeyCode::End => {
                self.seleccion_cola = total.saturating_sub(1);
                self.ajustar_cola(altura, total);
            }
            KeyCode::Char('C') => {
                self.servidor
                    .enviar(protocolo::MensajeCliente::LimpiarTransferencias);
                self.seleccion_cola = 0;
            }
            KeyCode::Char('x') => {
                let Some(fila) = self
                    .archivos
                    .as_ref()
                    .and_then(|estado| estado.cola.get(self.seleccion_cola))
                    .cloned()
                else {
                    return;
                };
                if fila.estado.terminada() {
                    self.mensaje("esa transferencia ya ha terminado", true);
                    return;
                }
                if fila.estado == protocolo::EstadoTransferencia::EnCurso {
                    self.dialogo = Some(Dialogo::Confirmar {
                        titulo: "CANCELAR TRANSFERENCIA".to_string(),
                        lineas: vec![
                            format!("  {} → {}", fila.origen, fila.destino),
                            String::new(),
                            "  Está en curso: se parará en el siguiente bloque".to_string(),
                            "  y se borrará lo que llevara a medias.".to_string(),
                        ],
                        peligro: true,
                        accion: AccionDialogo::CancelarTransferencia(fila.id),
                    });
                } else {
                    self.servidor
                        .enviar(protocolo::MensajeCliente::CancelarTransferencia { id: fila.id });
                }
            }
            KeyCode::Enter => {
                let Some(fila) = self
                    .archivos
                    .as_ref()
                    .and_then(|estado| estado.cola.get(self.seleccion_cola))
                else {
                    return;
                };
                let mut lineas = vec![
                    format!("Origen      {}", fila.origen),
                    format!("Destino     {}:{}", fila.host_nombre, fila.destino),
                    format!(
                        "Dirección   {} · {}",
                        fila.direccion.texto(),
                        fila.estado.texto()
                    ),
                    format!("Bytes       {} de {}", fila.bytes_hechos, fila.bytes_total),
                    format!(
                        "Ficheros    {} de {}",
                        fila.ficheros_hechos, fila.ficheros_total
                    ),
                ];
                if fila.omitidos > 0 {
                    lineas.push(format!("Omitidos    {}", fila.omitidos));
                }
                if let Some(error) = &fila.error {
                    lineas.push(format!("Error       {error}"));
                }
                self.dialogo = Some(Dialogo::Detalle {
                    tunel_caido: None,
                    titulo: format!("TRANSFERENCIA {}", fila.id),
                    lineas,
                });
            }
            _ => {}
        }
    }

    /// Deja la fila seleccionada de la cola dentro de la ventana visible.
    fn ajustar_cola(&mut self, altura: usize, total: usize) {
        let altura = altura.max(1);
        if self.seleccion_cola < self.desplazamiento_cola {
            self.desplazamiento_cola = self.seleccion_cola;
        }
        if self.seleccion_cola >= self.desplazamiento_cola + altura {
            self.desplazamiento_cola = self.seleccion_cola + 1 - altura;
        }
        if self.desplazamiento_cola + altura > total {
            self.desplazamiento_cola = total.saturating_sub(altura);
        }
    }

    fn mover_panel(&mut self, delta: i32, altura: usize) {
        if let Some(estado) = &mut self.archivos {
            let panel = panel_activo_mut(estado);
            panel.mover(delta, altura);
        }
    }

    fn ir_a_fila(&mut self, indice: usize, altura: usize) {
        if let Some(estado) = &mut self.archivos {
            let panel = panel_activo_mut(estado);
            panel.ir_a(indice, altura);
        }
    }

    fn alternar_marca(&mut self, altura: usize) {
        if let Some(estado) = &mut self.archivos {
            let panel = panel_activo_mut(estado);
            panel.alternar_marca(altura);
        }
    }

    /// Sube al directorio padre del panel activo.
    fn subir_de_dir(&mut self) {
        let Some(estado) = &self.archivos else {
            return;
        };
        let remoto = estado.activo == crate::archivos::Lado::Remoto;
        let ruta = panel_activo(estado).ruta.clone();
        if remoto {
            let padre = crate::servidor::sftp::padre(&ruta);
            if padre != ruta {
                self.cambiar_dir_activo(padre, false);
            }
        } else {
            let padre = crate::archivos::local::ruta_padre(std::path::Path::new(&ruta));
            self.cambiar_dir_activo(padre.display().to_string(), false);
        }
    }

    /// `↵`: entra en un directorio o abre un fichero con el paginador.
    fn abrir_entrada(&mut self) {
        let Some(estado) = &self.archivos else {
            return;
        };
        let remoto = estado.activo == crate::archivos::Lado::Remoto;
        let Some(entrada) = panel_activo(estado).entrada_actual().cloned() else {
            return;
        };
        let ruta = panel_activo(estado).ruta.clone();
        if entrada.es_dir() {
            if entrada.nombre == ".." {
                // La fila `..` sube al padre: encadenar «/..» alargaría la
                // ruta sin cambiar de sitio.
                self.subir_de_dir();
                return;
            }
            let destino = if remoto {
                crate::servidor::sftp::join(&ruta, &entrada.nombre)
            } else {
                std::path::Path::new(&ruta)
                    .join(&entrada.nombre)
                    .display()
                    .to_string()
            };
            self.cambiar_dir_activo(destino, false);
            return;
        }
        let camino = if remoto {
            crate::servidor::sftp::join(&ruta, &entrada.nombre)
        } else {
            std::path::Path::new(&ruta)
                .join(&entrada.nombre)
                .display()
                .to_string()
        };
        if remoto {
            if entrada.tamano > crate::archivos::panel::TAMANO_AVISO_VISOR {
                let host_id = estado.host_id;
                let bytes = entrada.tamano;
                self.dialogo = Some(Dialogo::Confirmar {
                    titulo: "FICHERO GRANDE".to_string(),
                    lineas: vec![
                        format!(
                            "  {} ocupa {}",
                            entrada.nombre,
                            crate::archivos::tamano_legible(bytes)
                        ),
                        String::new(),
                        "  Se traerá entero a un temporal para verlo.".to_string(),
                        "  ¿Seguro?".to_string(),
                    ],
                    peligro: false,
                    accion: AccionDialogo::VerRemotoGrande {
                        host_id,
                        ruta: camino,
                        bytes,
                    },
                });
            } else {
                self.ver_remoto(&camino);
            }
        } else {
            self.peticion_pager = Some(crate::visor::Peticion::local(&camino));
        }
    }

    /// Pide al servidor un temporal del fichero remoto para verlo.
    fn ver_remoto(&mut self, ruta: &str) {
        let Some(estado) = &mut self.archivos else {
            return;
        };
        let peticion =
            estado.nueva_peticion(crate::archivos::Peticion::VerRemoto(ruta.to_string()));
        let host_id = estado.host_id;
        estado.viendo = Some(ruta.to_string());
        self.servidor
            .enviar(protocolo::MensajeCliente::DescargarTemporal {
                host_id,
                ruta: ruta.to_string(),
                peticion_id: peticion,
                edicion: false,
            });
    }

    /// Detalle de la entrada bajo el cursor (`i`).
    fn detalle_de_archivo(&mut self) {
        let Some(estado) = &self.archivos else {
            return;
        };
        let lado = estado.activo;
        let otro = match lado {
            crate::archivos::Lado::Local => &estado.remoto,
            crate::archivos::Lado::Remoto => &estado.local,
        };
        let panel = match lado {
            crate::archivos::Lado::Local => &estado.local,
            crate::archivos::Lado::Remoto => &estado.remoto,
        };
        let Some(entrada) = panel.entrada_actual().cloned() else {
            return;
        };
        let ruta = if lado == crate::archivos::Lado::Local {
            std::path::Path::new(&panel.ruta)
                .join(&entrada.nombre)
                .display()
                .to_string()
        } else {
            crate::servidor::sftp::join(&panel.ruta, &entrada.nombre)
        };
        let mut lineas = vec![
            format!("Tipo        {}", entrada.tipo.texto()),
            format!(
                "Tamaño      {} ({} bytes)",
                crate::archivos::tamano_legible(entrada.tamano),
                entrada.tamano
            ),
            format!(
                "Modificado  {}",
                crate::archivos::fecha_completa(entrada.mtime)
            ),
            format!(
                "Permisos    {}",
                entrada
                    .permisos
                    .map(|modo| crate::archivos::permisos_legibles(modo, entrada.es_dir()))
                    .unwrap_or_else(|| "—".to_string())
            ),
            format!(
                "Propietario {}",
                entrada
                    .propietario
                    .as_ref()
                    .map(|propietario| propietario.usuario_legible())
                    .unwrap_or_else(|| "—".to_string())
            ),
            format!(
                "Grupo       {}",
                entrada
                    .propietario
                    .as_ref()
                    .map(|propietario| propietario.grupo_legible())
                    .unwrap_or_else(|| "—".to_string())
            ),
            format!("Ruta        {ruta}"),
        ];
        if let Some(enlace) = &entrada.enlace {
            lineas.push(format!("Enlace a    {enlace}"));
        }
        // Comparación con el otro lado: es lo que convierte el detalle en una
        // herramienta de despliegue.
        let comparacion = match otro
            .entradas
            .iter()
            .find(|otra| otra.nombre == entrada.nombre)
        {
            None => "no está al otro lado".to_string(),
            Some(otra) => match entrada.motivo_diferencia(otra) {
                Some(motivo) => format!(
                    "{motivo} ({} allí)",
                    crate::archivos::tamano_legible(otra.tamano)
                ),
                None => "igual".to_string(),
            },
        };
        lineas.push(format!(
            "Otro lado   {} · {comparacion}",
            match lado {
                crate::archivos::Lado::Local => &estado.remoto.ruta,
                crate::archivos::Lado::Remoto => &estado.local.ruta,
            }
        ));
        self.dialogo = Some(Dialogo::Detalle {
            tunel_caido: None,
            titulo: entrada.nombre.clone(),
            lineas,
        });
    }

    /// Borrado de lo marcado, con confirmación explícita y sin papelera.
    fn pedir_borrado(&mut self) {
        let Some(estado) = &self.archivos else {
            return;
        };
        let lado = estado.activo;
        let panel = match lado {
            crate::archivos::Lado::Local => &estado.local,
            crate::archivos::Lado::Remoto => &estado.remoto,
        };
        if panel.ruta.is_empty() {
            return;
        }
        let seleccionados: Vec<(String, bool)> = panel
            .seleccionados()
            .iter()
            .filter(|entrada| entrada.nombre != "..")
            .map(|entrada| (entrada.nombre.clone(), entrada.es_dir()))
            .collect();
        if seleccionados.is_empty() {
            self.mensaje("no hay nada seleccionado", true);
            return;
        }
        let directorios = seleccionados.iter().filter(|(_, es_dir)| *es_dir).count();
        let rutas: Vec<String> = seleccionados
            .iter()
            .map(|(nombre, _)| match lado {
                crate::archivos::Lado::Local => std::path::Path::new(&panel.ruta)
                    .join(nombre)
                    .display()
                    .to_string(),
                crate::archivos::Lado::Remoto => crate::servidor::sftp::join(&panel.ruta, nombre),
            })
            .collect();
        let mut lineas = vec![format!(
            "  {} elemento(s) de «{}»{}",
            seleccionados.len(),
            acortar_humano(&panel.ruta, 40),
            match directorios {
                0 => String::new(),
                otros => format!(", {otros} directorio(s)"),
            }
        )];
        lineas.push(String::new());
        lineas.push("  Se borran sin pasar por la papelera.".to_string());
        lineas.push("  ¿Seguro?".to_string());
        self.dialogo = Some(Dialogo::Confirmar {
            titulo: "BORRAR".to_string(),
            lineas,
            peligro: true,
            accion: AccionDialogo::BorrarArchivos { lado, rutas },
        });
    }

    /// Borra de verdad lo confirmado, en el lado que toque.
    fn borrar_archivos(&mut self, lado: crate::archivos::Lado, rutas: Vec<String>) {
        if lado == crate::archivos::Lado::Local {
            let mut fallos = Vec::new();
            for ruta in &rutas {
                let camino = std::path::Path::new(ruta);
                let es_dir = camino.is_dir();
                if let Err(motivo) = crate::archivos::local::borrar(camino, es_dir) {
                    fallos.push(motivo);
                }
            }
            if fallos.is_empty() {
                self.mensaje(format!("{} elemento(s) borrados", rutas.len()), false);
            } else {
                self.mensaje(fallos.join(" · "), true);
            }
            self.refrescar_archivos(crate::archivos::panel::MotivoListado::Operacion);
            return;
        }
        let Some(estado) = &mut self.archivos else {
            return;
        };
        let peticion = estado.nueva_peticion(crate::archivos::Peticion::ListarRemoto(
            crate::archivos::panel::MotivoListado::Operacion,
        ));
        let host_id = estado.host_id;
        self.servidor
            .enviar(protocolo::MensajeCliente::BorrarRemoto {
                host_id,
                rutas,
                peticion_id: peticion,
            });
    }

    /// Renombrar lo seleccionado (en el mismo panel; `m` entre paneles mueve).
    fn abrir_renombrar(&mut self) {
        let Some(estado) = &self.archivos else {
            return;
        };
        let Some(entrada) = panel_activo(estado).entrada_actual() else {
            return;
        };
        if entrada.nombre == ".." {
            return;
        }
        let dir = panel_activo(estado).ruta.clone();
        let lado = estado.activo;
        let de = match lado {
            crate::archivos::Lado::Local => std::path::Path::new(&dir)
                .join(&entrada.nombre)
                .display()
                .to_string(),
            crate::archivos::Lado::Remoto => crate::servidor::sftp::join(&dir, &entrada.nombre),
        };
        self.dialogo = Some(Dialogo::EntradaTexto {
            titulo: "RENOMBRAR".to_string(),
            etiqueta: "Nombre nuevo".to_string(),
            campo: CampoTexto::nuevo(entrada.nombre.clone()),
            accion: EntradaTextoAccion::RenombrarArchivo { de, dir, lado },
        });
    }

    /// Ejecuta el renombrado con el nombre que escribió el usuario, sobre la
    /// ruta que se fijó al abrir el diálogo (el listado puede haber cambiado).
    fn renombrar_archivo(
        &mut self,
        de: &str,
        dir: &str,
        lado: crate::archivos::Lado,
        nombre: &str,
    ) {
        if nombre_de_ruta(de) == nombre {
            return;
        }
        if lado == crate::archivos::Lado::Local {
            let a = std::path::Path::new(dir).join(nombre);
            match crate::archivos::local::renombrar(std::path::Path::new(de), &a) {
                Ok(()) => {
                    self.mensaje(
                        format!("«{}» ahora es «{nombre}»", nombre_de_ruta(de)),
                        false,
                    );
                }
                Err(motivo) => self.mensaje(motivo, true),
            }
            self.refrescar_archivos(crate::archivos::panel::MotivoListado::Operacion);
            return;
        }
        let a = crate::servidor::sftp::join(dir, nombre);
        let Some(estado) = &mut self.archivos else {
            return;
        };
        let peticion = estado.nueva_peticion(crate::archivos::Peticion::ListarRemoto(
            crate::archivos::panel::MotivoListado::Operacion,
        ));
        let host_id = estado.host_id;
        self.servidor
            .enviar(protocolo::MensajeCliente::RenombrarRemoto {
                host_id,
                de: de.to_string(),
                a,
                peticion_id: peticion,
            });
    }

    /// Crea un directorio en el panel activo.
    fn crear_directorio(&mut self, nombre: &str) {
        let Some(estado) = &self.archivos else {
            return;
        };
        let lado = estado.activo;
        let panel = match lado {
            crate::archivos::Lado::Local => &estado.local,
            crate::archivos::Lado::Remoto => &estado.remoto,
        };
        if lado == crate::archivos::Lado::Local {
            let camino = std::path::Path::new(&panel.ruta).join(nombre);
            match crate::archivos::local::crear_dir(&camino) {
                Ok(()) => self.mensaje(format!("directorio «{nombre}» creado"), false),
                Err(motivo) => self.mensaje(motivo, true),
            }
            self.refrescar_archivos(crate::archivos::panel::MotivoListado::Operacion);
            return;
        }
        let ruta = crate::servidor::sftp::join(&panel.ruta, nombre);
        let Some(estado) = &mut self.archivos else {
            return;
        };
        let peticion = estado.nueva_peticion(crate::archivos::Peticion::ListarRemoto(
            crate::archivos::panel::MotivoListado::Operacion,
        ));
        let host_id = estado.host_id;
        self.servidor
            .enviar(protocolo::MensajeCliente::CrearDirRemoto {
                host_id,
                ruta,
                peticion_id: peticion,
            });
    }

    /// `g`: cambia el directorio del panel activo.
    fn ir_a_ruta(&mut self, ruta: &str) {
        let camino = conexion::cliente::expandir_home(ruta, &self.rutas.hogar);
        self.cambiar_dir_activo(camino.display().to_string(), false);
    }

    /// `h`: paleta filtrada a los hosts, para cambiar el remoto sin perder el
    /// panel local.
    fn abrir_paleta_sftp(&mut self) {
        self.abrir_paleta_con_consulta("sftp · ");
    }

    /// Vuelve de Archivos a la vista anterior sin preguntar nada: las
    /// transferencias siguen en el servidor.
    fn volver_de_archivos(&mut self) {
        self.guardar_dirs_sftp();
        let destino = match self.vista_previa {
            Some(vista) if !matches!(vista, Vista::Archivos | Vista::Transferencias) => vista,
            _ => Vista::Hosts,
        };
        self.vista = destino;
        if destino == Vista::Hosts {
            self.ir_a_hosts();
        }
    }
}

/// Lista el panel local (o deja el error en el panel).
fn listar_local(estado: &mut crate::archivos::EstadoArchivos, mismo_directorio: bool) {
    match crate::archivos::local::listar(std::path::Path::new(&estado.local.ruta)) {
        Ok(entradas) => estado.local.fijar_entradas(entradas, mismo_directorio),
        Err(motivo) => estado.local.error = Some(motivo),
    }
    estado.recalcular_marcas();
}

/// Panel que tiene el foco.
pub fn panel_activo(estado: &crate::archivos::EstadoArchivos) -> &crate::archivos::Panel {
    match estado.activo {
        crate::archivos::Lado::Local => &estado.local,
        crate::archivos::Lado::Remoto => &estado.remoto,
    }
}

/// Panel que tiene el foco, para modificarlo.
pub fn panel_activo_mut(
    estado: &mut crate::archivos::EstadoArchivos,
) -> &mut crate::archivos::Panel {
    match estado.activo {
        crate::archivos::Lado::Local => &mut estado.local,
        crate::archivos::Lado::Remoto => &mut estado.remoto,
    }
}

/// Aplica una tecla al filtro del panel, como un campo de texto.
fn panel_campo(panel: &mut crate::archivos::Panel, tecla: &KeyEvent) -> bool {
    match tecla.code {
        KeyCode::Char(caracter) => panel.filtro.push(caracter),
        KeyCode::Backspace => {
            panel.filtro.pop();
        }
        _ => return false,
    }
    panel.seleccion = 0;
    panel.desplazamiento = 0;
    true
}

/// Acorta una ruta mostrando `~` para el hogar.
fn acortar_hogar(ruta: &str, hogar: &std::path::Path) -> String {
    match ruta.strip_prefix(&hogar.display().to_string()) {
        Some(resto) => format!("~{resto}"),
        None => ruta.to_string(),
    }
}

/// Recorta un texto largo para los diálogos.
fn acortar_humano(texto: &str, ancho: usize) -> String {
    if texto.chars().count() <= ancho {
        return texto.to_string();
    }
    let recortado: String = texto.chars().take(ancho.saturating_sub(1)).collect();
    format!("{recortado}…")
}

// ------------------------------------------------- copiar, mover y conflictos

impl App {
    /// `c` (copiar) y `m` (mover): transfiere lo marcado al otro panel.
    fn copiar_al_otro_panel(&mut self, borrar_origen: bool) {
        let Some(estado) = &self.archivos else {
            return;
        };
        let lado_origen = estado.activo;
        let direccion = match lado_origen {
            crate::archivos::Lado::Local => protocolo::Direccion::Subida,
            crate::archivos::Lado::Remoto => protocolo::Direccion::Bajada,
        };
        let panel_origen = panel_activo(estado);
        let panel_destino = match lado_origen {
            crate::archivos::Lado::Local => &estado.remoto,
            crate::archivos::Lado::Remoto => &estado.local,
        };
        if panel_destino.ruta.is_empty() {
            self.mensaje("el panel de destino todavía no tiene directorio", true);
            return;
        }
        let seleccionados: Vec<crate::archivos::Entrada> = panel_origen
            .seleccionados()
            .into_iter()
            .filter(|entrada| entrada.nombre != "..")
            .cloned()
            .collect();
        if seleccionados.is_empty() {
            self.mensaje("no hay nada seleccionado", true);
            return;
        }
        let origen_dir = panel_origen.ruta.clone();
        let destino_dir = panel_destino.ruta.clone();
        let unir = |base: &str, nombre: &str| match lado_origen {
            crate::archivos::Lado::Local => std::path::Path::new(base)
                .join(nombre)
                .display()
                .to_string(),
            crate::archivos::Lado::Remoto => crate::servidor::sftp::join(base, nombre),
        };
        let elementos: Vec<crate::archivos::panel::ElementoOperacion> = seleccionados
            .iter()
            .map(|entrada| crate::archivos::panel::ElementoOperacion {
                origen: unir(&origen_dir, &entrada.nombre),
                destino: unir(&destino_dir, &entrada.nombre),
                bytes: entrada.tamano,
                es_dir: entrada.es_dir(),
                politica: None,
            })
            .collect();

        let operacion = crate::archivos::panel::OperacionPendiente {
            direccion,
            lado_origen,
            elementos,
            borrar_origen,
            indice: 0,
            politica_global: None,
        };

        // El aviso de sensibles va antes que el conflicto (§4.2) y solo en las
        // subidas: se recorren los directorios locales para mirar cada fichero.
        if direccion == protocolo::Direccion::Subida {
            let mut ficheros: Vec<(String, u64)> = Vec::new();
            for elemento in &operacion.elementos {
                if elemento.es_dir {
                    match crate::archivos::local::recorrer(std::path::Path::new(&elemento.origen)) {
                        Ok((planos, _)) => {
                            for plano in planos.iter().filter(|plano| !plano.es_dir) {
                                let nombre = plano
                                    .relativo
                                    .file_name()
                                    .map(|nombre| nombre.to_string_lossy().to_string())
                                    .unwrap_or_default();
                                ficheros.push((nombre, plano.bytes));
                            }
                        }
                        Err(_) => continue,
                    }
                } else {
                    let nombre = std::path::Path::new(&elemento.origen)
                        .file_name()
                        .map(|nombre| nombre.to_string_lossy().to_string())
                        .unwrap_or_default();
                    ficheros.push((nombre, elemento.bytes));
                }
            }
            let (coincidencias, restantes) = self
                .archivos
                .as_ref()
                .map(|estado| {
                    estado
                        .sensibles
                        .coincidencias(ficheros.iter().map(|(n, b)| (n.as_str(), *b)))
                })
                .unwrap_or_default();
            if !coincidencias.is_empty() {
                let destino = match lado_origen {
                    crate::archivos::Lado::Local => {
                        format!("{}:{}", self.archivos_host(), destino_dir)
                    }
                    crate::archivos::Lado::Remoto => destino_dir,
                };
                if let Some(estado) = &mut self.archivos {
                    estado.aviso = Some(crate::archivos::panel::AvisoPendiente {
                        coincidencias,
                        restantes,
                        destino,
                        operacion,
                    });
                }
                return;
            }
        }
        self.continuar_operacion(operacion);
    }

    fn archivos_host(&self) -> String {
        self.archivos
            .as_ref()
            .map(|estado| estado.host_nombre.clone())
            .unwrap_or_default()
    }

    /// Sigue con la operación: pregunta por el primer conflicto que quede y,
    /// cuando no queda ninguno, la encola.
    fn continuar_operacion(&mut self, mut operacion: crate::archivos::panel::OperacionPendiente) {
        while operacion.indice < operacion.elementos.len() {
            let elemento = &operacion.elementos[operacion.indice];
            let ya_decidido = operacion.politica_global.is_some() || elemento.politica.is_some();
            let choca =
                ya_decidido || self.existe_en_destino(operacion.lado_origen, &elemento.destino);
            if !choca {
                operacion.indice += 1;
                continue;
            }
            if !ya_decidido {
                // Conflicto de primer nivel: se pregunta, con el tamaño y la
                // fecha de los dos lados.
                let nombre = crate::ui::archivos::acortar(&nombre_de_ruta(&elemento.destino), 48);
                let destino = elemento.destino.clone();
                let origen = elemento.origen.clone();
                let es_dir = elemento.es_dir;
                let tamano_origen = elemento.bytes;
                let lado_origen = operacion.lado_origen;
                let (tamano_destino, fecha_destino) = self
                    .entrada_en_destino(lado_origen, &destino)
                    .map(|entrada| (entrada.tamano, entrada.mtime))
                    .unwrap_or((0, 0));
                let fecha_origen = self.entrada_origen(lado_origen, &origen);
                if let Some(estado) = &mut self.archivos {
                    estado.operacion = Some(operacion);
                }
                self.dialogo = Some(Dialogo::Conflicto {
                    nombre,
                    es_dir,
                    lado_origen,
                    tamano_origen,
                    fecha_origen,
                    tamano_destino,
                    fecha_destino,
                });
                return;
            }
            operacion.indice += 1;
        }
        self.enviar_transferir(operacion);
    }

    /// ¿Existe ya ese destino? Se mira con el listado del otro panel, que es
    /// lo que el usuario está viendo.
    fn existe_en_destino(&self, lado_origen: crate::archivos::Lado, destino: &str) -> bool {
        self.entrada_en_destino(lado_origen, destino).is_some()
    }

    fn entrada_en_destino(
        &self,
        lado_origen: crate::archivos::Lado,
        destino: &str,
    ) -> Option<&crate::archivos::Entrada> {
        let estado = self.archivos.as_ref()?;
        let panel = match lado_origen {
            crate::archivos::Lado::Local => &estado.remoto,
            crate::archivos::Lado::Remoto => &estado.local,
        };
        let nombre = nombre_de_ruta(destino);
        panel
            .entradas
            .iter()
            .find(|entrada| entrada.nombre == nombre)
    }

    /// mtime del origen, para el diálogo de conflicto.
    fn entrada_origen(&self, lado_origen: crate::archivos::Lado, origen: &str) -> i64 {
        let Some(estado) = &self.archivos else {
            return 0;
        };
        let panel = match lado_origen {
            crate::archivos::Lado::Local => &estado.local,
            crate::archivos::Lado::Remoto => &estado.remoto,
        };
        let nombre = nombre_de_ruta(origen);
        panel
            .entradas
            .iter()
            .find(|entrada| entrada.nombre == nombre)
            .map(|entrada| entrada.mtime)
            .unwrap_or(0)
    }

    /// Encola la operación ya decidida.
    fn enviar_transferir(&mut self, operacion: crate::archivos::panel::OperacionPendiente) {
        let Some(estado) = &mut self.archivos else {
            return;
        };
        let host_id = estado.host_id;
        let politica = operacion
            .politica_global
            .unwrap_or(protocolo::Politica::Sobrescribir);

        // La subida viaja expandida: el servidor no ve el disco local.
        let mut elementos: Vec<protocolo::ElementoTransferencia> = Vec::new();
        for elemento in &operacion.elementos {
            let suya = elemento.politica.or(operacion.politica_global);
            if operacion.direccion == protocolo::Direccion::Subida && elemento.es_dir {
                match crate::archivos::local::recorrer(std::path::Path::new(&elemento.origen)) {
                    Ok((planos, omitidos)) => {
                        if omitidos > 0 {
                            self.mensaje(
                                format!("{omitidos} enlace(s) a directorio omitido(s)"),
                                false,
                            );
                        }
                        for plano in planos {
                            let destino = std::path::Path::new(&elemento.destino)
                                .join(&plano.relativo)
                                .display()
                                .to_string();
                            elementos.push(protocolo::ElementoTransferencia {
                                origen: plano.origen.display().to_string(),
                                destino,
                                bytes: plano.bytes,
                                es_directorio: plano.es_dir,
                                politica: Some(suya.unwrap_or(politica)),
                                permisos: None,
                            });
                        }
                    }
                    Err(motivo) => {
                        self.mensaje(motivo, true);
                        return;
                    }
                }
            } else {
                elementos.push(protocolo::ElementoTransferencia {
                    origen: elemento.origen.clone(),
                    destino: elemento.destino.clone(),
                    bytes: elemento.bytes,
                    es_directorio: elemento.es_dir,
                    politica: Some(suya.unwrap_or(politica)),
                    permisos: None,
                });
            }
        }
        if elementos.is_empty() {
            self.mensaje("no hay nada que transferir", true);
            return;
        }
        let cuantos = elementos.len();
        if operacion.borrar_origen && operacion.direccion == protocolo::Direccion::Subida {
            // El origen local lo borra esta ventana cuando la transferencia
            // llegue a `hecha`; nunca antes. Se apunta por (host, primer
            // origen) para emparejarlo con la fila que difunda el servidor sin
            // depender del orden.
            if let Some(primero) = operacion.elementos.first() {
                self.borrados_locales_pendientes.insert(
                    (host_id, primero.origen.clone()),
                    operacion
                        .elementos
                        .iter()
                        .map(|e| e.origen.clone())
                        .collect(),
                );
            }
        }
        self.servidor.enviar(protocolo::MensajeCliente::Transferir {
            host_id,
            direccion: operacion.direccion,
            elementos,
            politica,
            borrar_origen: operacion.borrar_origen,
            peticion_id: None,
            borrar_al_terminar: Vec::new(),
            deliberacion: None,
            sincronizacion: None,
            etiqueta: None,
        });
        self.mensaje(
            match operacion.borrar_origen {
                true => format!("moviendo {cuantos} elemento(s)"),
                false => format!("copiando {cuantos} elemento(s)"),
            },
            false,
        );
        if let Some(estado) = &mut self.archivos {
            estado.operacion = None;
            estado.aviso = None;
        }
    }

    /// Cancela todas las transferencias que no hayan terminado (paleta).
    fn cancelar_todas_las_transferencias(&mut self) {
        let Some(estado) = &self.archivos else {
            self.mensaje("no hay ninguna cola abierta", true);
            return;
        };
        let vivas: Vec<u32> = estado
            .cola
            .iter()
            .filter(|fila| !fila.estado.terminada())
            .map(|fila| fila.id)
            .collect();
        if vivas.is_empty() {
            self.mensaje("no hay transferencias que cancelar", false);
            return;
        }
        let cuantas = vivas.len();
        for id in vivas {
            self.servidor
                .enviar(protocolo::MensajeCliente::CancelarTransferencia { id });
        }
        self.mensaje(format!("cancelando {cuantas} transferencia(s)"), false);
    }
}

/// ¿Este error significa que el host no tiene remoto?
fn error_es_de_sftp(mensaje: &str) -> bool {
    mensaje.contains("SFTP") || mensaje.contains("se cayó la conexión")
}

/// Nombre final de una ruta (local o remota).
fn nombre_de_ruta(ruta: &str) -> String {
    ruta.trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(ruta)
        .to_string()
}

// ------------------------------------------------- eventos de la vista Archivos

impl App {
    /// El canal SFTP del host está listo: se pide el primer listado remoto.
    fn sftp_abierto(
        &mut self,
        host_id: i64,
        dir_inicio: String,
        usuario_conexion: Option<String>,
        uid_conexion: Option<u32>,
    ) {
        let guardada = self
            .hosts
            .iter()
            .find(|host| host.id == host_id)
            .and_then(|host| host.sftp_dir_remoto.clone());
        let Some(estado) = &mut self.archivos else {
            return;
        };
        if estado.host_id != host_id {
            return;
        }
        estado
            .peticiones
            .retain(|_, peticion| !matches!(peticion, crate::archivos::Peticion::AbrirSftp));
        estado.dir_inicio = dir_inicio.clone();
        estado.usuario_conexion = usuario_conexion;
        estado.uid_conexion = uid_conexion;
        // La carpeta pedida desde el resumen de una vía libre manda; si no, la
        // ruta guardada. Si ya no existe, el error del listado cae al
        // directorio de inicio.
        let pedida = self
            .archivos_carpeta_pendiente
            .take_if(|(pendiente, _)| *pendiente == host_id)
            .map(|(_, carpeta)| agentes::fin_libre::ruta_en_el_host(&carpeta, &dir_inicio));
        let ruta = pedida.or(guardada).unwrap_or(dir_inicio);
        estado.remoto.cambiar_ruta(ruta.clone());
        self.pedir_listado_remoto(ruta, crate::archivos::panel::MotivoListado::Inicial);
    }

    /// Llegó el listado de un directorio remoto.
    fn dir_listado(
        &mut self,
        host_id: i64,
        ruta: String,
        entradas: Vec<crate::archivos::Entrada>,
        peticion_id: u64,
    ) {
        let Some(estado) = &mut self.archivos else {
            return;
        };
        if estado.host_id != host_id {
            return;
        }
        // Una respuesta de una petición que ya no está en vuelo se descarta:
        // si no, un `g` rápido pintaría el directorio abandonado.
        let motivo = match estado.resolver_peticion(peticion_id) {
            Some(crate::archivos::Peticion::ListarRemoto(motivo)) => motivo,
            _ => return,
        };
        let _ = motivo;
        let mismo = estado.remoto.es_mismo_directorio(&ruta);
        estado.remoto.ruta = ruta;
        estado.remoto.fijar_entradas(entradas, mismo);
        estado.recalcular_marcas();
        self.guardar_dirs_sftp();
    }

    /// Difusión de la cola de transferencias.
    fn actualizar_cola(&mut self, lista: Vec<protocolo::InfoTransferencia>) {
        let ahora = Instant::now();
        // Los orígenes locales de un «mover» (subida) se borran aquí, en la
        // ventana que los encoló, y solo cuando la transferencia está hecha.
        let mut a_borrar: Vec<(u32, Vec<String>)> = Vec::new();
        let mut a_conservar: Vec<(u32, u32)> = Vec::new();
        let cliente_id = self.cliente_id;
        {
            let Some(estado) = &mut self.archivos else {
                return;
            };
            for fila in &lista {
                let conocida = estado.cola.iter().any(|previa| previa.id == fila.id);
                if !conocida {
                    let nuestra = cliente_id == Some(fila.solicitante)
                        && fila.borrar_origen
                        && fila.direccion == protocolo::Direccion::Subida;
                    if nuestra {
                        let clave = (fila.host_id, fila.origen.clone());
                        if let Some(rutas) = self.borrados_locales_pendientes.remove(&clave) {
                            self.borrados_locales.insert(fila.id, rutas);
                        }
                    }
                }
                if fila.estado != protocolo::EstadoTransferencia::Hecha {
                    continue;
                }
                let Some(rutas) = self.borrados_locales.remove(&fila.id) else {
                    continue;
                };
                if fila.omitidos > 0 {
                    // Si algo no se copió, borrar el origen sería perderlo.
                    a_conservar.push((fila.id, fila.omitidos));
                } else {
                    a_borrar.push((fila.id, rutas));
                }
            }
            estado.cola = lista;
            estado.muestrear(ahora);
            if !estado.cola.is_empty() && self.seleccion_cola >= estado.cola.len() {
                self.seleccion_cola = estado.cola.len() - 1;
            }
            // El panel de destino cambia cuando una transferencia nuestra
            // termina: se refresca para que las marcas digan la verdad.
            let terminadas_nuestras: Vec<u32> = estado
                .cola
                .iter()
                .filter(|fila| {
                    fila.estado.terminada()
                        && cliente_id == Some(fila.solicitante)
                        && fila.terminada_en.is_some()
                })
                .map(|fila| fila.id)
                .collect();
            let refrescar = terminadas_nuestras
                .iter()
                .any(|id| !self.transferencias_refrescadas.contains(id));
            for id in terminadas_nuestras {
                self.transferencias_refrescadas.insert(id);
            }
            if refrescar {
                self.refrescar_archivos(crate::archivos::panel::MotivoListado::Operacion);
            }
        }
        for (id, omitidos) in a_conservar {
            self.mensaje(
                format!(
                    "la transferencia {id} se movió a medias: {omitidos} fichero(s) no se copiaron, \
                     así que el origen sigue donde estaba"
                ),
                true,
            );
        }
        for (id, rutas) in a_borrar {
            for ruta in rutas {
                let camino = std::path::Path::new(&ruta);
                let es_dir = camino.is_dir();
                if let Err(error) = crate::archivos::local::borrar(camino, es_dir) {
                    self.mensaje(format!("no se pudo borrar el origen: {error}"), true);
                }
            }
            self.mensaje(
                format!("transferencia {id} terminada y origen borrado"),
                false,
            );
            self.refrescar_archivos(crate::archivos::panel::MotivoListado::Operacion);
        }
    }

    /// Una operación remota terminó bien: se refresca el panel afectado.
    fn hecho_de_archivos(&mut self, peticion_id: u64) {
        let Some(estado) = &mut self.archivos else {
            return;
        };
        let Some(peticion) = estado.resolver_peticion(peticion_id) else {
            return;
        };
        match peticion {
            crate::archivos::Peticion::ListarRemoto(_) => {
                let ruta = estado.remoto.ruta.clone();
                self.pedir_listado_remoto(ruta, crate::archivos::panel::MotivoListado::Operacion);
            }
            _ => {
                self.refrescar_archivos(crate::archivos::panel::MotivoListado::Operacion);
            }
        }
    }

    /// Un error del servidor que puede venir de la vista Archivos.
    fn error_de_archivos(&mut self, mensaje: String, peticion_id: Option<u64>) {
        let Some(estado) = &mut self.archivos else {
            self.mensaje(mensaje, true);
            return;
        };
        let Some(peticion_id) = peticion_id else {
            // Sin petición: o es la apertura del canal, o es cosa de sesiones.
            let abriendo = estado
                .peticiones
                .values()
                .any(|peticion| matches!(peticion, crate::archivos::Peticion::AbrirSftp));
            // Sin `peticion_id` no se puede saber de qué era el error: solo se
            // toma por «este host no tiene remoto» si lo dice el mensaje, o si
            // no, cualquier error de otra cosa (una sesión, por ejemplo)
            // dejaría el panel remoto inservible.
            if abriendo && error_es_de_sftp(&mensaje) {
                estado.peticiones.retain(|_, peticion| {
                    !matches!(peticion, crate::archivos::Peticion::AbrirSftp)
                });
                estado.solo_local = true;
                estado.motivo_solo_local = Some(mensaje.clone());
            }
            self.mensaje(mensaje, true);
            return;
        };
        let Some(peticion) = estado.resolver_peticion(peticion_id) else {
            // Respuesta de algo que ya no esperábamos: se descarta.
            return;
        };
        match peticion {
            // La ruta remota guardada ya no existe: se cae al directorio de
            // inicio con un aviso, como pide el informe.
            crate::archivos::Peticion::ListarRemoto(
                crate::archivos::panel::MotivoListado::Inicial,
            ) => {
                let inicio = estado.dir_inicio.clone();
                if !inicio.is_empty() && inicio != estado.remoto.ruta {
                    estado.remoto.cambiar_ruta(inicio.clone());
                    self.mensaje(format!("{mensaje}; se abre {inicio}"), true);
                    self.pedir_listado_remoto(
                        inicio,
                        crate::archivos::panel::MotivoListado::Inicial,
                    );
                    return;
                }
                estado.remoto.error = Some(mensaje.clone());
                self.mensaje(mensaje, true);
            }
            crate::archivos::Peticion::VerRemoto(_) => {
                estado.viendo = None;
                self.mensaje(mensaje, true);
            }
            crate::archivos::Peticion::ListarRemoto(_) => {
                // Si el canal se cerró por inactividad, el listado falla y el
                // panel se queda en blanco: se vuelve a pedir el canal, que es
                // lo que hace el «siguiente AbrirSftp reabre» del informe.
                if !estado.solo_local && estado.remoto.entradas.is_empty() {
                    let host_id = estado.host_id;
                    estado.nueva_peticion(crate::archivos::Peticion::AbrirSftp);
                    self.mensaje(format!("{mensaje}; se vuelve a abrir el canal"), false);
                    self.servidor.enviar(protocolo::MensajeCliente::AbrirSftp {
                        host_id,
                        peticion_id: None,
                        no_interactivo: false,
                    });
                    return;
                }
                self.mensaje(mensaje, true);
            }
            _ => {
                self.mensaje(mensaje, true);
            }
        }
    }
}

#[cfg(test)]
mod pruebas_alto_pty {
    use super::alto_pty;

    #[test]
    fn el_pty_reserva_las_cuatro_filas_fijas_de_la_vista_sesion() {
        // marco + pestañas + barra de sesión + barra global
        assert_eq!(alto_pty(30), 26);
        assert_eq!(alto_pty(24), 20);
    }

    #[test]
    fn en_ventanas_minimas_el_pty_nunca_queda_a_cero() {
        assert_eq!(alto_pty(4), 1);
        assert_eq!(alto_pty(0), 1);
    }
}

#[cfg(test)]
mod pruebas_reenvios {
    use super::reenvio_de_linea;
    use crate::modelo::TipoTunel;

    #[test]
    fn una_directiva_de_reenvio_da_los_datos_del_tunel() {
        let datos = reenvio_de_linea("  LocalForward 5432 192.0.2.5:5432", 3).expect("local");
        assert_eq!(datos.tipo, TipoTunel::Local);
        assert_eq!(datos.escucha, "127.0.0.1:5432");
        assert_eq!(datos.destino.as_deref(), Some("192.0.2.5:5432"));
        assert!(datos.automatico);

        let socks = reenvio_de_linea("DynamicForward [::1]:1080", 1).expect("dinámico");
        assert_eq!(socks.tipo, TipoTunel::Dinamico);
        assert_eq!(socks.escucha, "[::1]:1080");
        assert_eq!(socks.destino, None);
    }

    /// Lo que no se entiende no se importa: la línea se queda en `opciones_extra`.
    #[test]
    fn lo_que_no_es_un_reenvio_utilizable_no_da_datos() {
        assert!(reenvio_de_linea("", 1).is_none());
        assert!(reenvio_de_linea("   ", 1).is_none());
        assert!(reenvio_de_linea("# LocalForward 5432 192.0.2.5:5432", 1).is_none());
        assert!(reenvio_de_linea("ForwardAgent yes", 1).is_none());
        assert!(reenvio_de_linea("LocalForward 5432", 1).is_none());
        assert!(reenvio_de_linea("LocalForward 70000 192.0.2.5:80", 1).is_none());
    }
}
