//! La vista Agentes (Fase 18, informe §6.1; Fase 18b, §6.3): las peticiones
//! pendientes, los modos para agentes, los agentes conectados y la actividad
//! en vivo; dar, renovar y quitar un modo, configurar un agente (y crear la
//! clave del equipo si no la hay), rehacer la clave y `X`, que lo corta todo.
//!
//! De dónde sale cada cosa:
//!
//! - **La clave y los modos** son del equipo y viven en `magi.db` (la clave,
//!   además, en `agentes.clave`): se leen del almacén al abrir la vista, cada
//!   5 s y tras cada cambio (`recargar_agentes`). Solo los escribe esta
//!   ventana (o `magi agentes`), y solo con el efecto ya decidido por una
//!   tecla de la persona. Tras escribir MODOS_AGENTES se avisa al servidor con
//!   `ModosCambiados`.
//! - **Peticiones, actividad y conectados** viven en la memoria del servidor,
//!   que los difunde como lista completa en cada cambio (T27): aquí se guarda
//!   la última que llegó. Si el servidor cae se vacían (la interfaz no afirma
//!   lo que no sabe).
//! - **La clave en claro** no pasa nunca por aquí: la escribe y la lee
//!   `agentes::clave`. La vista enseña su prefijo, y REGISTRO lleva solo eso.
//!
//! - **Las vías libres** (Fase 18b, §6.3-6.4) viven en el servidor y llegan como
//!   lista completa (`LibreAgentes`): MODOS las pinta en rojo con su sudo, `a`
//!   acepta un host suspendido (`AceptarLibre`, con su aviso a la vista y
//!   `Ctrl+K`) y `s` olvida el sudo «hasta que acabe la ventana»
//!   (`OlvidarSudoLibre`). Darla pasa por prepararla: `↵` en MODO PARA AGENTES
//!   manda `PrepararLibre` y `Ctrl+K` la abre con lo preparado.
//!
//! Ninguna tecla de esta vista cambia nada en un host. Lo que aprueba una
//! petición no está aquí: lo hace el diálogo de aprobación
//! (`agentes_aprobacion`), con `Ctrl+K`.

pub mod dialogos;
pub mod fin_libre;

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::agentes::clave::{self, EstadoFichero};
use crate::agentes::claves;
use crate::agentes::config_claude::{self, ClienteBloque};
use crate::agentes::peticiones::{
    EstadoLibre, HostPreparado, InfoActividadAgente, InfoAgenteConectado, InfoLibreHost,
    InfoPeticionAgente, InfoRetencionSudo, SudoLibre,
};
use crate::agentes::protocolo::{ClientePuerta, CodigoError, EstadoPeticion};
use crate::almacen::agentes::{
    CambioClave, ClaveAgentes, CorteModos, DestinoModo, ModoAgente, ModoDado,
};
use crate::app::agentes_retencion::OrigenRetencion;
use crate::app::portapapeles::ParaQue;
use crate::modelo::{Grupo, Host, ResultadoRegistro};
use crate::protocolo::{MensajeCliente, MensajeServidor, RANGO_AGENTES, RANGO_LIBRE};
use crate::ui::disposicion::{Disposicion, Lista};
use crate::ui::Vista;

pub use dialogos::{
    AccionAceptar, AccionConfigurar, AccionModo, DestinoFijo, DialogoAgentes, FormularioConfigurar,
    FormularioModo, Preparacion, Suspendido, VistaAceptar, VistaSalida,
};

use super::{AccionDialogo, App, Dialogo};

/// Tramo de los `peticion_id` que genera esta vista (`PedirSalidaAgente` y
/// `CortarAgentes`), dentro del rango 2^50 de los agentes. Los ids de las
/// peticiones de agente (los que usa el agente con `esperar`) los asigna el
/// servidor desde 2^50 y nunca llegan hasta aquí.
pub const TRAMO_VISTA: u64 = RANGO_AGENTES + (1 << 44);

/// Primer `peticion_id` de los avisos de sudo retenido abiertos desde el
/// panel de la pestaña (Fase 18c), por encima de los de la vista y por debajo
/// del tramo de aprobaciones: dentro del tramo de la vista Agentes, pero
/// distinto para que el servidor sepa que el `por` es `panel`.
pub const RANGO_PANEL_RETENCION: u64 = TRAMO_VISTA + (1 << 43);

/// Lo máximo que se guarda de cada lista del servidor: por encima de lo que
/// dice el contrato (8 pendientes por clave, 200 en la actividad, 32
/// conexiones), para que un servidor raro no llene la memoria de la ventana.
const TOPE_PETICIONES: usize = 256;
const TOPE_ACTIVIDAD: usize = 1000;
const TOPE_CONECTADOS: usize = 256;
/// Lo máximo que se guarda de cada texto que llega del servidor.
const TOPE_TEXTO: usize = 1024;
/// Respuestas esperadas a la vez: por encima, se olvidan las más viejas (un
/// servidor que no contesta no llena el mapa).
const TOPE_EN_VUELO: usize = 16;
/// Lo máximo que se guarda de `LibreAgentes` (un host por fila) y de los
/// avisos y agentes de cada host.
const TOPE_LIBRES: usize = 256;
const TOPE_AVISOS: usize = 16;
/// Lo que ocupa el tramo de la vía libre (2^50 + 2^47, `RANGO_LIBRE`): sus
/// `peticion_id` los genera esta ventana y no llegan al siguiente.
const TRAMO_LIBRE: u64 = 1 << 47;
/// Lo que se espera a la vez de la vía libre fuera de un diálogo (aceptar un
/// host, olvidar su sudo, volver a comprobar).
const TOPE_PEDIDOS_LIBRES: usize = 64;
/// Peticiones de las que se recuerdan las contraseñas de sudo que rechazó el
/// host (por encima, se olvidan todas de golpe: son de peticiones viejas).
const TOPE_INTENTOS_SUDO: usize = 64;
/// Caracteres que admite el filtro.
const TOPE_FILTRO: usize = 100;

/// Cuánto se tragan las pulsaciones de escribir tras un cierre que la persona no
/// pidió: lo que tarda en darse cuenta de que el diálogo ya no está y dejar de
/// teclear. Cada pulsación tragada la renueva (hasta [`GUARDA_TOPE`]): quien
/// sigue escribiendo una contraseña o un motivo no ve lo que teclea convertido
/// en atajos de la vista.
pub const GUARDA_TRAS_CIERRE: Duration = Duration::from_millis(1500);

/// Lo más que dura la guarda de teclas desde que se arma, por mucho que se siga
/// pulsando.
pub const GUARDA_TOPE: Duration = Duration::from_secs(10);

/// La red de seguridad de los cierres que no pide la persona (la petición se
/// canceló, caducó o la resolvió otra ventana; el servidor cayó o cambió):
/// durante [`GUARDA_TRAS_CIERRE`] después, las pulsaciones de escribir (letras,
/// `↵`, `Esc`, borrar, `⇥`) no llegan a la vista Agentes, donde `X` corta todo,
/// `x` quita un modo, `R` abre una confirmación que acepta `↵` y `q` o `Esc`
/// vuelven a la sesión, que las recibiría el shell remoto. El reloj es un dato
/// (`Instant`), no una espera: las pruebas lo ponen donde quieran.
#[derive(Debug, Clone, Copy, Default)]
pub struct GuardaDeTeclas {
    /// Hasta cuándo se tragan las pulsaciones; `None`, ninguna guarda.
    pub hasta: Option<Instant>,
    /// Cuándo se armó (el tope se cuenta desde aquí).
    pub armada_en: Option<Instant>,
}

impl GuardaDeTeclas {
    /// Arma la guarda desde `ahora`.
    pub fn armar(&mut self, ahora: Instant) {
        self.armada_en = Some(ahora);
        self.hasta = Some(ahora + GUARDA_TRAS_CIERRE);
    }

    /// ¿Es una pulsación de escribir? (Las flechas, las teclas de función y lo
    /// que lleva `Ctrl` no.) La usa también la aprobación
    /// (`agentes_aprobacion::es_de_escribir`).
    pub(crate) fn es_de_escribir(tecla: &KeyEvent) -> bool {
        !tecla.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(
                tecla.code,
                KeyCode::Char(_)
                    | KeyCode::Enter
                    | KeyCode::Esc
                    | KeyCode::Backspace
                    | KeyCode::Delete
                    | KeyCode::Tab
                    | KeyCode::BackTab
            )
    }

    /// ¿Se traga esta pulsación en `ahora`? Si sí, la guarda se renueva desde
    /// ella (sin pasar de [`GUARDA_TOPE`] desde que se armó); si ya venció, se
    /// desarma.
    pub fn traga(&mut self, tecla: &KeyEvent, ahora: Instant) -> bool {
        let Some(hasta) = self.hasta else {
            return false;
        };
        if ahora >= hasta {
            *self = Self::default();
            return false;
        }
        if !Self::es_de_escribir(tecla) {
            return false;
        }
        self.renovar(ahora, hasta);
        true
    }

    /// ¿Se traga un pegado en `ahora`? Lo mismo que una pulsación de escribir.
    pub fn traga_pegado(&mut self, ahora: Instant) -> bool {
        let Some(hasta) = self.hasta else {
            return false;
        };
        if ahora >= hasta {
            *self = Self::default();
            return false;
        }
        self.renovar(ahora, hasta);
        true
    }

    /// Renueva la guarda desde `ahora`, sin pasar del tope ni acortarla.
    fn renovar(&mut self, ahora: Instant, hasta: Instant) {
        let renovada = ahora + GUARDA_TRAS_CIERRE;
        let tope = self
            .armada_en
            .map_or(renovada, |armada| armada + GUARDA_TOPE);
        self.hasta = Some(renovada.min(tope).max(hasta));
    }

    /// ¿Está armada y sin vencer en `ahora`?
    #[must_use]
    pub fn activa(&self, ahora: Instant) -> bool {
        self.hasta.is_some_and(|hasta| ahora < hasta)
    }
}

/// Las zonas de la vista, en el orden en que las recorre `Tab`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BloqueAgentes {
    /// PETICIONES: lo que espera tu aprobación (siempre arriba).
    #[default]
    Peticiones,
    /// MODOS: los modos para agentes, con sus destinos y lo que les queda.
    Modos,
    /// CONECTADOS: las conexiones de la puerta (solo lectura).
    Conectados,
    /// ACTIVIDAD en vivo.
    Actividad,
}

impl BloqueAgentes {
    pub const TODOS: [BloqueAgentes; 4] = [
        BloqueAgentes::Peticiones,
        BloqueAgentes::Modos,
        BloqueAgentes::Conectados,
        BloqueAgentes::Actividad,
    ];

    #[must_use]
    pub fn indice(self) -> usize {
        match self {
            BloqueAgentes::Peticiones => 0,
            BloqueAgentes::Modos => 1,
            BloqueAgentes::Conectados => 2,
            BloqueAgentes::Actividad => 3,
        }
    }

    #[must_use]
    pub fn siguiente(self) -> Self {
        Self::TODOS[(self.indice() + 1) % Self::TODOS.len()]
    }

    #[must_use]
    pub fn anterior(self) -> Self {
        Self::TODOS[(self.indice() + Self::TODOS.len() - 1) % Self::TODOS.len()]
    }
}

/// La fila elegida de una lista: por identidad, para que el resaltado no salte
/// cuando el servidor manda la lista otra vez, y con la última posición para
/// caer en una vecina si la elegida desaparece. `inicio` es la primera fila
/// visible del último pintado.
#[derive(Debug, Clone)]
pub struct Cursor<Id> {
    pub id: Option<Id>,
    pub indice: usize,
    pub inicio: usize,
}

impl<Id> Default for Cursor<Id> {
    fn default() -> Self {
        Self {
            id: None,
            indice: 0,
            inicio: 0,
        }
    }
}

impl<Id: Copy + PartialEq> Cursor<Id> {
    /// Dónde está la fila elegida entre `ids`: la de su identidad o, si ya no
    /// está, la que ocupaba (acotada).
    #[must_use]
    pub fn posicion(&self, ids: &[Id]) -> usize {
        if ids.is_empty() {
            return 0;
        }
        self.id
            .and_then(|id| ids.iter().position(|otro| *otro == id))
            .unwrap_or(self.indice)
            .min(ids.len() - 1)
    }

    /// Ajusta la elección a una lista nueva.
    pub fn reanclar(&mut self, ids: &[Id]) {
        let posicion = self.posicion(ids);
        self.indice = posicion;
        self.id = ids.get(posicion).copied();
    }

    /// Mueve la elección `delta` filas (acotado a la lista).
    pub fn mover(&mut self, ids: &[Id], delta: isize) {
        if ids.is_empty() {
            self.id = None;
            self.indice = 0;
            return;
        }
        let posicion = self.posicion(ids) as isize;
        let nueva = (posicion + delta).clamp(0, ids.len() as isize - 1) as usize;
        self.indice = nueva;
        self.id = ids.get(nueva).copied();
    }

    /// Elige esta identidad (si está entre `ids`).
    pub fn elegir(&mut self, id: Id, ids: &[Id]) {
        if let Some(posicion) = ids.iter().position(|otro| *otro == id) {
            self.id = Some(id);
            self.indice = posicion;
        }
    }
}

/// Genera la clave de agentes del equipo: la de verdad es `claves::generar`;
/// las pruebas ponen una con valor conocido.
pub type GeneradorClave = clave::Generador;

/// Lo que esta ventana pidió de una vía libre fuera de un diálogo y espera su
/// respuesta (en el tramo [`RANGO_LIBRE`]). El nombre del host es el de cuando
/// se pidió.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PedidoLibre {
    /// `AceptarLibre` de un host suspendido → `LibreAceptada`.
    Aceptar { host_id: i64, host: String },
    /// `OlvidarSudoLibre` → `SudoLibreOlvidado`.
    OlvidarSudo { host_id: i64, host: String },
    /// `ReintentarComprobacion` de un host «sin comprobar» → `ResumenLibre`
    /// (FIN DE LA VÍA LIBRE).
    Reintentar { host_id: i64, host: String },
}

impl PedidoLibre {
    /// Lo que se pidió, para decir que no se pudo («aceptar la vía libre en
    /// web-05»).
    #[must_use]
    pub fn que(&self) -> String {
        match self {
            PedidoLibre::Aceptar { host, .. } => format!("aceptar la vía libre en {host}"),
            PedidoLibre::OlvidarSudo { host, .. } => {
                format!("olvidar el sudo de la vía libre en {host}")
            }
            PedidoLibre::Reintentar { host, .. } => format!("volver a comprobar {host}"),
        }
    }
}

/// Lo que se pidió de una fila de la actividad y espera su respuesta.
#[derive(Debug, Clone)]
struct SalidaPedida {
    /// El id de la petición cuya salida se pidió.
    peticion: u64,
    cabecera: String,
    objetivo: String,
    en_curso: bool,
}

/// Lo que la ventana sabe de los agentes y el estado de la vista.
#[derive(Debug)]
pub struct EstadoAgentes {
    /// Las peticiones del servidor, pendientes y en curso (la lista completa de
    /// la última difusión). La vista y la barra usan las pendientes.
    pub peticiones: Vec<InfoPeticionAgente>,
    /// La actividad: las en curso y las últimas terminadas, por hora.
    pub actividad: Vec<InfoActividadAgente>,
    /// Las conexiones de la puerta (la última `AgentesConectados`).
    pub conectados: Vec<InfoAgenteConectado>,
    /// La clave del equipo (su huella y su prefijo), o `None` si no hay.
    pub clave: Option<ClaveAgentes>,
    /// Cómo estaba `agentes.clave` frente a la clave guardada la última vez
    /// que se miró (al releer el almacén). `None` si no hay clave.
    pub fichero: Option<EstadoFichero>,
    /// Los modos sin quitar: vigentes y caducados.
    pub modos: Vec<ModoDado>,
    pub bloque: BloqueAgentes,
    pub cursor_peticiones: Cursor<u64>,
    pub cursor_modos: Cursor<i64>,
    pub cursor_conectados: Cursor<u32>,
    pub cursor_actividad: Cursor<u64>,
    /// La elección está en la última fila de la actividad: lo que llega se ve.
    pub seguir_actividad: bool,
    /// Un filtro por bloque.
    pub filtros: [String; 4],
    /// Se perdió la conexión con el servidor y todavía no ha vuelto una
    /// `Bienvenida`: lo que dicen las listas no vale y no hay a quién cortar.
    /// (`servidor_caido` se apaga al elegir «seguir sin sesiones», aunque el
    /// cliente siga sin servidor.)
    pub sin_servidor: bool,
    /// Se está escribiendo el filtro del bloque con el foco.
    pub filtrando: bool,
    /// La red de seguridad tras un cierre que no pidió la persona.
    pub guarda: GuardaDeTeclas,
    /// Cómo se hace la clave (solo las pruebas lo cambian).
    #[doc(hidden)]
    pub generador: GeneradorClave,
    siguiente_peticion: u64,
    salidas: HashMap<u64, SalidaPedida>,
    /// Cortes en vuelo: `peticion_id` y lo que se quitó de los modos o, si no
    /// se pudieron quitar, por qué (el error no se pierde ni se da por Ok).
    cortes: HashMap<u64, Result<CorteModos, String>>,
    /// Peticiones que esta ventana aprobó con una contraseña de sudo y aún no
    /// han terminado: petición y host. Si el host la rechaza después, la
    /// contraseña se olvida de la memoria de Servicios.
    con_sudo_en_vuelo: HashMap<u64, i64>,
    /// Contraseñas de sudo que el host rechazó al aprobar, por petición (su id
    /// y su fecha de creación: los ids vuelven a empezar con cada servidor).
    /// Cuentan para `INTENTOS_SUDO` aunque el diálogo se cierre y se abra.
    intentos_sudo: HashMap<(u64, i64), u8>,
    /// La huella de lo que decide qué hosts cubre un modo, de la última vez que
    /// se releyó el inventario (`None` antes de la primera lectura).
    huella_cobertura: Option<u64>,
    /// Los hosts con vía libre (la última `LibreAgentes`, saneada): MODOS, la
    /// barra y el panel de la pestaña los leen de aquí. Vacía sin vías libres
    /// o sin servidor (no se afirma lo que no se sabe).
    pub libres: Vec<InfoLibreHost>,
    /// Los hosts con la contraseña de sudo retenida (la última
    /// `RetencionesSudo`, saneada; Fase 18c). Vacía sin retenciones o sin
    /// servidor.
    pub retenciones: Vec<InfoRetencionSudo>,
    siguiente_libre: u64,
    siguiente_panel_retencion: u64,
    /// Lo pedido de la vía libre fuera de un diálogo, por `peticion_id`.
    pedidos_libres: HashMap<u64, PedidoLibre>,
    /// Los resúmenes de las vías libres que acaban (FIN DE LA VÍA LIBRE) que
    /// esperan a salir (en la Sesión, la barra los dice) y los ya vistos.
    pub resumenes: fin_libre::ResumenesLibres,
    /// El panel de agentes de la pestaña mientras una deliberación MAGI que
    /// salió de él está abierta (Fase 18b, §4.4): ni arriba (se pintaría encima
    /// de la deliberación y se llevaría sus teclas) ni en la pila (volvería al
    /// cerrarse un diálogo de encima, como el `v` de la deliberación). Vuelve
    /// cuando la deliberación termina. Nunca tiene petición elegida.
    pub panel_aparcado: Option<Box<crate::app::agentes_panel::PanelAgentes>>,
    /// Los hosts con verificaciones previas activas de la última relectura
    /// (`recargar_agentes`): con ellos, *libre* cuenta como *con aprobación*
    /// en la cabecera del panel de la pestaña.
    pub hosts_con_verificaciones: HashSet<i64>,
}

impl Default for EstadoAgentes {
    fn default() -> Self {
        Self {
            peticiones: Vec::new(),
            actividad: Vec::new(),
            conectados: Vec::new(),
            clave: None,
            fichero: None,
            modos: Vec::new(),
            bloque: BloqueAgentes::Peticiones,
            cursor_peticiones: Cursor::default(),
            cursor_modos: Cursor::default(),
            cursor_conectados: Cursor::default(),
            cursor_actividad: Cursor::default(),
            seguir_actividad: true,
            filtros: Default::default(),
            sin_servidor: false,
            filtrando: false,
            guarda: GuardaDeTeclas::default(),
            generador: claves::generar,
            siguiente_peticion: TRAMO_VISTA,
            salidas: HashMap::new(),
            cortes: HashMap::new(),
            con_sudo_en_vuelo: HashMap::new(),
            intentos_sudo: HashMap::new(),
            huella_cobertura: None,
            libres: Vec::new(),
            retenciones: Vec::new(),
            siguiente_libre: RANGO_LIBRE,
            siguiente_panel_retencion: RANGO_PANEL_RETENCION,
            pedidos_libres: HashMap::new(),
            resumenes: fin_libre::ResumenesLibres::default(),
            panel_aparcado: None,
            hosts_con_verificaciones: HashSet::new(),
        }
    }
}

/// La huella de lo que decide qué hosts cubre un modo: los hosts (si son `ssh`,
/// su grupo y sus etiquetas, `sin-agentes` incluida), los grupos que existen y
/// qué hosts tienen verificaciones previas activas (`None` si no se pudieron
/// leer). Si cambia, cambia a qué hosts llega algún modo aunque MODOS_AGENTES
/// siga igual (un host borrado, otro grupo, `sin-agentes`...) o en cuáles puede
/// entrar la vía libre (no en un host con verificaciones, §7.8).
fn huella_de_cobertura(
    hosts: &[Host],
    grupos: &[Grupo],
    con_verificaciones: Option<&HashSet<i64>>,
) -> u64 {
    use std::hash::{Hash as _, Hasher as _};
    let mut cobertura: Vec<(i64, bool, Option<i64>, Vec<&str>)> = hosts
        .iter()
        .map(|host| {
            let mut etiquetas: Vec<&str> = host.etiquetas.iter().map(String::as_str).collect();
            etiquetas.sort_unstable();
            (
                host.id,
                host.tipo == crate::escritorio::TipoHost::Ssh,
                host.grupo_id,
                etiquetas,
            )
        })
        .collect();
    cobertura.sort_unstable();
    let mut ids_de_grupos: Vec<i64> = grupos.iter().map(|grupo| grupo.id).collect();
    ids_de_grupos.sort_unstable();
    let mut verificados: Option<Vec<i64>> =
        con_verificaciones.map(|hosts| hosts.iter().copied().collect());
    if let Some(verificados) = verificados.as_mut() {
        verificados.sort_unstable();
    }
    let mut huella = std::hash::DefaultHasher::new();
    cobertura.hash(&mut huella);
    ids_de_grupos.hash(&mut huella);
    verificados.hash(&mut huella);
    huella.finish()
}

/// Quita lo que no se puede pintar sin riesgo de un texto que llega de fuera:
/// los caracteres de control y las marcas que reordenan o esconden texto se
/// cambian por U+FFFD, uno por uno para no descolocar columnas, y el tabulador
/// pasa a espacio.
#[must_use]
pub fn limpiar(texto: &str) -> String {
    texto
        .chars()
        .map(|caracter| match caracter {
            '\t' => ' ',
            caracter if caracter.is_control() || es_marca_peligrosa(caracter) => '\u{FFFD}',
            caracter => caracter,
        })
        .collect()
}

/// Marcas que no son de control pero reordenan, esconden texto o no se ven:
/// ancho cero, dirección (bidi), separadores de línea y párrafo, orden de
/// bytes, anotaciones interlineales, etiquetas, selectores de variación,
/// guion blando, el unificador de grafemas y los rellenos en blanco (hangul,
/// jemer y braille). Es la única lista de la vista: el diálogo de aprobación
/// (`ui::agentes_aprobacion::sanear_linea`) y el resto la usan.
pub(crate) fn es_marca_peligrosa(caracter: char) -> bool {
    matches!(
        caracter,
        '\u{00AD}'
            | '\u{034F}'
            | '\u{061C}'
            | '\u{115F}'
            | '\u{1160}'
            | '\u{17B4}'
            | '\u{17B5}'
            | '\u{180E}'
            | '\u{200B}'..='\u{200F}'
            | '\u{2028}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{2800}'
            | '\u{3164}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{FFF9}'..='\u{FFFB}'
            | '\u{E0000}'..='\u{E007F}'
            | '\u{E0100}'..='\u{E01EF}'
    )
}

/// Un texto del servidor, saneado y acotado.
fn texto_de_fuera(texto: &str) -> String {
    limpiar(&texto.chars().take(TOPE_TEXTO).collect::<String>())
}

fn peticion_de_fuera(info: &InfoPeticionAgente) -> InfoPeticionAgente {
    InfoPeticionAgente {
        agente: texto_de_fuera(&info.agente),
        host: texto_de_fuera(&info.host),
        herramienta: texto_de_fuera(&info.herramienta),
        modo: texto_de_fuera(&info.modo),
        resumen: texto_de_fuera(&info.resumen),
        ..info.clone()
    }
}

fn actividad_de_fuera(info: &InfoActividadAgente) -> InfoActividadAgente {
    InfoActividadAgente {
        agente: texto_de_fuera(&info.agente),
        host: texto_de_fuera(&info.host),
        herramienta: texto_de_fuera(&info.herramienta),
        objetivo: texto_de_fuera(&info.objetivo),
        resumen: texto_de_fuera(&info.resumen),
        ..info.clone()
    }
}

fn conectado_de_fuera(info: &InfoAgenteConectado) -> InfoAgenteConectado {
    InfoAgenteConectado {
        nombre: texto_de_fuera(&info.nombre),
        ..info.clone()
    }
}

fn retencion_de_fuera(info: &InfoRetencionSudo) -> InfoRetencionSudo {
    InfoRetencionSudo {
        host: texto_de_fuera(&info.host),
        motivo: texto_de_fuera(&info.motivo),
        ..info.clone()
    }
}

fn libre_de_fuera(info: &InfoLibreHost) -> InfoLibreHost {
    let acotados = |textos: &[String]| -> Vec<String> {
        textos
            .iter()
            .take(TOPE_AVISOS)
            .map(|texto| texto_de_fuera(texto))
            .collect()
    };
    InfoLibreHost {
        host: texto_de_fuera(&info.host),
        avisos: acotados(&info.avisos),
        agentes: acotados(&info.agentes),
        ..info.clone()
    }
}

/// ¿Es de la vía libre este `peticion_id`? (Los genera la ventana en el tramo
/// `RANGO_LIBRE`.)
#[must_use]
pub fn es_de_la_via_libre(peticion_id: u64) -> bool {
    (RANGO_LIBRE..RANGO_LIBRE + TRAMO_LIBRE).contains(&peticion_id)
}

/// Cómo se llama el cliente de una conexión de la puerta: `mcp` (`magi mcp`)
/// o `cli` (`magi agente`).
#[must_use]
pub fn texto_de_cliente(cliente: ClientePuerta) -> &'static str {
    match cliente {
        ClientePuerta::Mcp => "mcp",
        ClientePuerta::Cli => "cli",
    }
}

/// ¿Casa el texto con el filtro? Todas las palabras escritas aparecen, sin
/// distinguir mayúsculas.
fn casa(filtro: &str, campos: &[&str]) -> bool {
    let filtro = filtro.trim().to_lowercase();
    if filtro.is_empty() {
        return true;
    }
    let pajar = campos.join(" ").to_lowercase();
    filtro
        .split_whitespace()
        .all(|palabra| pajar.contains(palabra))
}

/// Una fecha guardada como instante, para comparar.
fn instante(fecha: &str) -> Option<chrono::DateTime<chrono::FixedOffset>> {
    chrono::DateTime::parse_from_rfc3339(fecha).ok()
}

/// Los nombres de unos destinos con el inventario de ahora: «web-01, grupo
/// produccion, etiqueta staging» o «todos los hosts». Sin destinos (se
/// borraron el host o el grupo), «sin destinos».
#[must_use]
pub fn texto_de_destinos(destinos: &[DestinoModo], hosts: &[Host], grupos: &[Grupo]) -> String {
    if destinos.is_empty() {
        return "sin destinos".to_string();
    }
    destinos
        .iter()
        .map(|destino| match destino {
            DestinoModo::Host(id) => hosts
                .iter()
                .find(|host| host.id == *id)
                .map_or_else(|| format!("host #{id}"), |host| limpiar(&host.nombre)),
            DestinoModo::Grupo(id) => grupos.iter().find(|grupo| grupo.id == *id).map_or_else(
                || format!("grupo #{id}"),
                |grupo| format!("grupo {}", limpiar(&grupo.nombre)),
            ),
            DestinoModo::Etiqueta(etiqueta) => format!("etiqueta {}", limpiar(etiqueta)),
            DestinoModo::Todos => dialogos::NOMBRE_TODOS.to_string(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// El detalle de `modo_agentes_quitado` en REGISTRO: «mirar · grupo
/// produccion, web-01 · usuario» (o «· corte»). Lo usan `x`, `X` y `magi
/// agentes cortar`, para que las tres filas digan lo mismo.
#[must_use]
pub fn texto_de_modo_quitado(
    modo: &ModoDado,
    hosts: &[Host],
    grupos: &[Grupo],
    por: &str,
) -> String {
    format!(
        "{} · {} · {por}",
        modo.modo.como_texto(),
        texto_de_destinos(&modo.destinos, hosts, grupos)
    )
}

/// La duración con la que se dio (o se renovó por última vez) un modo, en
/// minutos: de `renovado_en` (o `creado_en`) a `caduca_en`. `None` si las
/// fechas no se entienden o no dan una duración que ese modo admita.
#[must_use]
pub fn duracion_elegida(modo: &ModoDado) -> Option<u32> {
    let desde = instante(modo.renovado_en.as_deref().unwrap_or(&modo.creado_en))?;
    let hasta = instante(&modo.caduca_en)?;
    let segundos = (hasta - desde).num_seconds();
    let minutos = u32::try_from((segundos + 30) / 60).ok()?;
    crate::almacen::agentes::validar_duracion(modo.modo, minutos).ok()?;
    Some(minutos)
}

impl EstadoAgentes {
    /// Un `peticion_id` nuevo para algo que se pide al servidor desde la vista.
    pub fn nueva_peticion(&mut self) -> u64 {
        let id = self.siguiente_peticion;
        self.siguiente_peticion += 1;
        id
    }

    /// Un `peticion_id` nuevo para un aviso de sudo retenido pedido desde el
    /// panel de la pestaña (Fase 18c). Vive en el tramo de la vista Agentes,
    /// pero en un subrango propio para que el servidor anote `panel`.
    pub fn nueva_peticion_panel_retencion(&mut self) -> u64 {
        let id = self.siguiente_panel_retencion;
        self.siguiente_panel_retencion += 1;
        id
    }

    /// ¿Es de una respuesta que esta vista espera?
    #[must_use]
    pub fn es_de_la_vista(&self, peticion_id: u64) -> bool {
        self.salidas.contains_key(&peticion_id) || self.cortes.contains_key(&peticion_id)
    }

    /// Un `peticion_id` nuevo de la vía libre (`PrepararLibre`, `AceptarLibre`,
    /// `ReintentarComprobacion`, `OlvidarSudoLibre`): el tramo es uno solo para
    /// toda la ventana (la vista, el panel de la pestaña, el resumen).
    pub fn nueva_peticion_libre(&mut self) -> u64 {
        let id = self.siguiente_libre;
        // Nunca sale del tramo (harían falta 2^47 peticiones).
        self.siguiente_libre = RANGO_LIBRE + (self.siguiente_libre + 1 - RANGO_LIBRE) % TRAMO_LIBRE;
        id
    }

    /// Apunta algo que se pide de la vía libre fuera de un diálogo y devuelve
    /// su `peticion_id`: su respuesta (o su `Error`) se dice en la barra con el
    /// nombre de cuando se pidió. Acotado: si se acumulan sin respuesta, se
    /// olvidan de golpe.
    pub fn pedir_libre(&mut self, pedido: PedidoLibre) -> u64 {
        if self.pedidos_libres.len() >= TOPE_PEDIDOS_LIBRES {
            self.pedidos_libres.clear();
        }
        let id = self.nueva_peticion_libre();
        self.pedidos_libres.insert(id, pedido);
        id
    }

    /// Lo pedido con ese `peticion_id`, si sigue en vuelo (y deja de estarlo).
    pub fn respuesta_libre(&mut self, peticion_id: u64) -> Option<PedidoLibre> {
        self.pedidos_libres.remove(&peticion_id)
    }

    /// Llegó el resumen de esos hosts: lo que se pidió con `r` de ellos ya
    /// tiene respuesta (`ResumenLibre` no lleva `peticion_id`).
    pub(crate) fn retirar_reintentos(&mut self, hosts: &std::collections::HashSet<i64>) {
        self.pedidos_libres.retain(|_, pedido| {
            !matches!(pedido, PedidoLibre::Reintentar { host_id, .. } if hosts.contains(host_id))
        });
    }

    /// La retención de sudo de un host, si la tiene (Fase 18c).
    #[must_use]
    pub fn retencion(&self, host_id: i64) -> Option<&InfoRetencionSudo> {
        self.retenciones
            .iter()
            .find(|retencion| retencion.host_id == host_id)
    }

    /// Los hosts de la vía libre del modo `modo_id`, en el orden del servidor.
    #[must_use]
    pub fn libres_del_modo(&self, modo_id: i64) -> Vec<&InfoLibreHost> {
        self.libres
            .iter()
            .filter(|libre| libre.modo_id == modo_id)
            .collect()
    }

    /// Apunta una petición aprobada con contraseña de sudo (acotado: si se
    /// acumulan sin terminar, se olvidan las más viejas de golpe).
    pub(crate) fn apuntar_aprobacion_con_sudo(&mut self, peticion: u64, host_id: i64) {
        if self.con_sudo_en_vuelo.len() >= TOPE_ACTIVIDAD {
            self.con_sudo_en_vuelo.clear();
        }
        self.con_sudo_en_vuelo.insert(peticion, host_id);
    }

    /// Lo aprobado con sudo ya no está en vuelo (sudo rechazó la contraseña y
    /// la petición sigue pendiente).
    pub(crate) fn olvidar_aprobacion_con_sudo(&mut self, peticion: u64) {
        self.con_sudo_en_vuelo.remove(&peticion);
    }

    /// Cuántas contraseñas de sudo rechazó ya el host en esta petición.
    #[must_use]
    pub(crate) fn intentos_sudo(&self, peticion: u64, creada_epoca: i64) -> u8 {
        self.intentos_sudo
            .get(&(peticion, creada_epoca))
            .copied()
            .unwrap_or(0)
    }

    /// Suma una contraseña rechazada a la petición y devuelve cuántas van.
    pub(crate) fn sumar_intento_sudo(&mut self, peticion: u64, creada_epoca: i64) -> u8 {
        let clave = (peticion, creada_epoca);
        if self.intentos_sudo.len() >= TOPE_INTENTOS_SUDO
            && !self.intentos_sudo.contains_key(&clave)
        {
            self.intentos_sudo.clear();
        }
        let intentos = self.intentos_sudo.entry(clave).or_insert(0);
        *intentos = intentos.saturating_add(1);
        *intentos
    }

    /// Cuántas peticiones están sin terminar (pendientes de aprobar o en
    /// curso): lo que se cancelaría al apagar el servidor.
    #[must_use]
    pub fn sin_terminar(&self) -> usize {
        self.peticiones
            .iter()
            .filter(|peticion| !peticion.estado.es_final())
            .count()
    }

    /// Las peticiones que esperan aprobación, en el orden del servidor.
    #[must_use]
    pub fn pendientes(&self) -> Vec<&InfoPeticionAgente> {
        self.peticiones
            .iter()
            .filter(|peticion| peticion.estado == EstadoPeticion::Pendiente)
            .collect()
    }

    fn filtro(&self, bloque: BloqueAgentes) -> &str {
        &self.filtros[bloque.indice()]
    }

    /// Las pendientes que pasan el filtro de PETICIONES.
    #[must_use]
    pub fn peticiones_visibles(&self) -> Vec<&InfoPeticionAgente> {
        let filtro = self.filtro(BloqueAgentes::Peticiones);
        self.pendientes()
            .into_iter()
            .filter(|p| casa(filtro, &[&p.agente, &p.host, &p.herramienta, &p.resumen]))
            .collect()
    }

    /// La actividad que pasa el filtro, por hora (la más nueva, la última).
    #[must_use]
    pub fn actividad_visible(&self) -> Vec<&InfoActividadAgente> {
        let filtro = self.filtro(BloqueAgentes::Actividad);
        self.actividad
            .iter()
            .filter(|a| {
                casa(
                    filtro,
                    &[&a.agente, &a.host, &a.herramienta, &a.objetivo, &a.resumen],
                )
            })
            .collect()
    }

    /// Los modos sin quitar que pasan el filtro de MODOS: primero los
    /// vigentes, del mayor al menor y, a igualdad, el que antes caduca;
    /// después los caducados (se pueden renovar).
    #[must_use]
    pub fn modos_visibles(&self, hosts: &[Host], grupos: &[Grupo], ahora: &str) -> Vec<&ModoDado> {
        let filtro = self.filtro(BloqueAgentes::Modos);
        let mut modos: Vec<&ModoDado> = self
            .modos
            .iter()
            .filter(|modo| !modo.esta_quitado())
            .filter(|modo| {
                casa(
                    filtro,
                    &[
                        modo.modo.para_persona(),
                        modo.modo.como_texto(),
                        &texto_de_destinos(&modo.destinos, hosts, grupos),
                    ],
                )
            })
            .collect();
        modos.sort_by(|a, b| {
            (!a.vigente(ahora))
                .cmp(&!b.vigente(ahora))
                .then(b.modo.cmp(&a.modo))
                .then(instante(&a.caduca_en).cmp(&instante(&b.caduca_en)))
                .then(a.id.cmp(&b.id))
        });
        modos
    }

    /// Cuántos modos están vigentes en `ahora`.
    #[must_use]
    pub fn modos_vigentes(&self, ahora: &str) -> usize {
        self.modos.iter().filter(|modo| modo.vigente(ahora)).count()
    }

    /// Los hosts con sudo retenido que pasan el filtro de MODOS (Fase 18c).
    #[must_use]
    pub fn retenciones_visibles(&self) -> Vec<&InfoRetencionSudo> {
        let filtro = self.filtro(BloqueAgentes::Modos);
        self.retenciones
            .iter()
            .filter(|retencion| {
                casa(
                    filtro,
                    &[&retencion.host, retencion.motivo_corto(), &retencion.motivo],
                )
            })
            .collect()
    }

    /// Las identidades de las filas de MODOS: los modos (positivos) y los
    /// hosts con sudo retenido (negativos, para no chocar con sus ids).
    #[must_use]
    pub fn ids_modos(&self, hosts: &[Host], grupos: &[Grupo], ahora: &str) -> Vec<i64> {
        let mut ids: Vec<i64> = self
            .modos_visibles(hosts, grupos, ahora)
            .iter()
            .map(|modo| modo.id)
            .collect();
        ids.extend(
            self.retenciones_visibles()
                .iter()
                .map(|retencion| -retencion.host_id),
        );
        ids
    }

    /// La retención de sudo elegida en MODOS, si la elegida es una (Fase 18c).
    #[must_use]
    pub fn retencion_actual(
        &self,
        hosts: &[Host],
        grupos: &[Grupo],
        ahora: &str,
    ) -> Option<&InfoRetencionSudo> {
        let ids = self.ids_modos(hosts, grupos, ahora);
        let elegido = ids.get(self.cursor_modos.posicion(&ids)).copied()?;
        let host_id = elegido.checked_neg()?;
        (elegido < 0).then(|| self.retencion(host_id)).flatten()
    }

    /// El modo elegido (si la fila elegida en MODOS es una retención de sudo,
    /// no hay modo).
    #[must_use]
    pub fn modo_actual(&self, hosts: &[Host], grupos: &[Grupo], ahora: &str) -> Option<&ModoDado> {
        let ids = self.ids_modos(hosts, grupos, ahora);
        let id = *ids.get(self.cursor_modos.posicion(&ids))?;
        (id > 0)
            .then(|| self.modos.iter().find(|modo| modo.id == id))
            .flatten()
    }

    /// Las conexiones de la puerta que pasan el filtro de CONECTADOS, de la
    /// más antigua a la más nueva.
    #[must_use]
    pub fn conectados_visibles(&self) -> Vec<&InfoAgenteConectado> {
        let filtro = self.filtro(BloqueAgentes::Conectados);
        let mut conectados: Vec<&InfoAgenteConectado> = self
            .conectados
            .iter()
            .filter(|c| casa(filtro, &[&c.nombre, texto_de_cliente(c.cliente)]))
            .collect();
        conectados.sort_by_key(|c| (c.desde_epoca, c.puerta_id));
        conectados
    }

    /// La petición pendiente elegida.
    #[must_use]
    pub fn peticion_actual(&self) -> Option<&InfoPeticionAgente> {
        let visibles = self.peticiones_visibles();
        let ids: Vec<u64> = visibles.iter().map(|p| p.id).collect();
        let posicion = self.cursor_peticiones.posicion(&ids);
        visibles.get(posicion).copied()
    }

    /// La fila de actividad elegida.
    #[must_use]
    pub fn actividad_actual(&self) -> Option<&InfoActividadAgente> {
        let visibles = self.actividad_visible();
        let ids: Vec<u64> = visibles.iter().map(|a| a.id).collect();
        let posicion = self.cursor_actividad.posicion(&ids);
        visibles.get(posicion).copied()
    }

    fn reanclar_peticiones(&mut self) {
        let ids: Vec<u64> = self.peticiones_visibles().iter().map(|p| p.id).collect();
        self.cursor_peticiones.reanclar(&ids);
    }

    fn reanclar_actividad(&mut self) {
        let ids: Vec<u64> = self.actividad_visible().iter().map(|a| a.id).collect();
        if self.seguir_actividad {
            self.cursor_actividad.id = ids.last().copied();
            self.cursor_actividad.indice = ids.len().saturating_sub(1);
        }
        self.cursor_actividad.reanclar(&ids);
    }

    fn reanclar_modos(&mut self, hosts: &[Host], grupos: &[Grupo], ahora: &str) {
        let ids = self.ids_modos(hosts, grupos, ahora);
        self.cursor_modos.reanclar(&ids);
    }

    fn reanclar_conectados(&mut self) {
        let ids: Vec<u32> = self
            .conectados_visibles()
            .iter()
            .map(|c| c.puerta_id)
            .collect();
        self.cursor_conectados.reanclar(&ids);
    }

    /// Lo que se vacía cuando se pierde la conexión con el servidor: nada de
    /// lo que decía puede darse por cierto.
    fn olvidar_lo_del_servidor(&mut self) {
        self.peticiones.clear();
        self.actividad.clear();
        self.conectados.clear();
        self.salidas.clear();
        self.con_sudo_en_vuelo.clear();
        self.libres.clear();
        self.retenciones.clear();
        self.pedidos_libres.clear();
        self.reanclar_peticiones();
        self.reanclar_actividad();
        self.reanclar_conectados();
    }

    /// El filtro del bloque con el foco.
    #[must_use]
    pub fn filtro_del_bloque(&self) -> &str {
        &self.filtros[self.bloque.indice()]
    }
}

/// Las acciones confirmadas de la vista Agentes (viven en
/// `AccionDialogo::Agentes`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccionAgentes {
    /// `R`: rehacer la clave del equipo; la anterior deja de valer al momento.
    RehacerClave,
}

/// «2 modos (1 vía libre)», «1 modo» o «0 modos».
fn texto_de_modos(corte: &CorteModos) -> String {
    let modos = if corte.modos == 1 {
        "1 modo".to_string()
    } else {
        format!("{} modos", corte.modos)
    };
    match corte.libres {
        0 => modos,
        1 => format!("{modos} (1 vía libre)"),
        libres => format!("{modos} ({libres} vías libres)"),
    }
}

/// «2 modos quitados (1 vía libre)» o «1 modo quitado», para REGISTRO.
fn texto_de_quitados(corte: &CorteModos) -> String {
    let modos = if corte.modos == 1 {
        "1 modo quitado".to_string()
    } else {
        format!("{} modos quitados", corte.modos)
    };
    match corte.libres {
        0 => modos,
        1 => format!("{modos} (1 vía libre)"),
        libres => format!("{modos} ({libres} vías libres)"),
    }
}

/// « · 1 vía libre cerrada» o « · 2 vías libres cerradas» (lo que cerró el
/// servidor al cortar), o nada: la cola del detalle de `agentes_cortados`, como
/// en `magi agentes cortar`.
#[must_use]
pub fn texto_de_libres_cerradas(libres: u32) -> String {
    match libres {
        0 => String::new(),
        1 => " · 1 vía libre cerrada".to_string(),
        libres => format!(" · {libres} vías libres cerradas"),
    }
}

/// «1 pendiente» o «2 pendientes».
fn texto_de_pendientes(pendientes: u32) -> String {
    if pendientes == 1 {
        "1 pendiente".to_string()
    } else {
        format!("{pendientes} pendientes")
    }
}

/// «Cortado: 2 modos (1 vía libre), 1 pendiente, 1 en curso».
#[must_use]
pub fn texto_del_corte(corte: &CorteModos, pendientes: u32, en_curso: u32) -> String {
    format!(
        "Cortado: {}, {}, {en_curso} en curso",
        texto_de_modos(corte),
        texto_de_pendientes(pendientes)
    )
}

/// «NO se quitaron los modos: disco lleno · cortado: 2 pendientes, 1 en
/// curso»: el corte cuyos modos no se pudieron quitar. Lo primero que se lee
/// es lo que falló: los modos siguen vigentes.
#[must_use]
pub fn texto_del_corte_sin_modos(motivo: &str, pendientes: u32, en_curso: u32) -> String {
    format!(
        "NO se quitaron los modos: {motivo} · cortado: {}, {en_curso} en curso",
        texto_de_pendientes(pendientes)
    )
}

/// Lo que dice la barra al quitar una vía libre con `x` (informe §4.6): a qué
/// hosts afecta y que lo que corre termina en su plazo; el resumen sale al
/// acabar.
#[must_use]
pub fn texto_de_via_libre_quitada(destinos: &str, hosts: &[String]) -> String {
    if hosts.is_empty() {
        return format!("vía libre quitada en {destinos}: no llegaba a ningún host");
    }
    let lista = if hosts.len() > 6 {
        format!("{} y {} más", hosts[..5].join(", "), hosts.len() - 5)
    } else {
        hosts.join(", ")
    };
    format!(
        "vía libre quitada en {destinos}: se cierra en {lista}; lo que corre termina en su \
         plazo y al acabar verás el resumen"
    )
}

/// Los minutos que le quedan a un modo que caduca en `caduca_en`, contados
/// desde `ahora` y redondeados hacia arriba (nunca 0 si aún vale). `None` si
/// alguna fecha no se entiende o ya caducó.
#[must_use]
pub fn minutos_que_quedan(caduca_en: &str, ahora: &str) -> Option<i64> {
    let segundos = (instante(caduca_en)? - instante(ahora)?).num_seconds();
    (segundos > 0).then(|| (segundos + 59) / 60)
}

/// «14:02» si es hoy y «07/12 14:02» si es otro día, en la hora de este equipo.
#[must_use]
pub fn texto_de_fecha(fecha: &str) -> Option<String> {
    let instante = chrono::DateTime::parse_from_rfc3339(fecha).ok()?;
    let local = instante.with_timezone(&chrono::Local);
    let hoy = chrono::Local::now().date_naive();
    Some(if local.date_naive() == hoy {
        local.format("%H:%M").to_string()
    } else {
        local.format("%d/%m %H:%M").to_string()
    })
}

/// Lo que se quitó de los modos propios de un host al cambiarle el modo desde
/// el panel de agentes de la pestaña (`m`) o con «quitar el suyo» (`x`).
#[derive(Debug, Default)]
pub(crate) struct QuitadosPropios {
    /// Los modos quitados, como estaban antes de quitarlos.
    pub modos: Vec<ModoDado>,
    /// Los hosts a los que llegaba la vía libre quitada, si había alguna.
    pub hosts_libres: Vec<String>,
    /// Lo que no se pudo quitar, saneado.
    pub errores: Vec<String>,
}

impl QuitadosPropios {
    /// ¿Era alguno una vía libre? Se cierra, con su resumen.
    #[must_use]
    pub fn hubo_libre(&self) -> bool {
        self.modos.iter().any(|modo| modo.modo == ModoAgente::Libre)
    }

    /// ««mirar», «libre»».
    #[must_use]
    pub fn nombres(&self) -> String {
        self.modos
            .iter()
            .map(|modo| format!("«{}»", modo.modo.para_persona()))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// La cola del mensaje de la barra al dar el modo nuevo: « · quitado el que
    /// tenía («libre»): la vía libre se cierra…», o nada si no había ninguno.
    #[must_use]
    pub fn cola(&self) -> String {
        let mut cola = String::new();
        if !self.modos.is_empty() {
            cola.push_str(&format!(" · quitado el que tenía ({})", self.nombres()));
            if self.hubo_libre() {
                cola.push_str(
                    ": la vía libre se cierra; lo que corre termina en su plazo y al acabar verás \
                     el resumen",
                );
            }
        }
        if !self.errores.is_empty() {
            cola.push_str(&format!(
                " · NO se pudo quitar el que tenía: {}",
                self.errores.join("; ")
            ));
        }
        cola
    }
}

// ------------------------------------------------------------------ la App

impl App {
    /// ¿Hay conexión con el servidor de sesiones? Sin ella nada de lo que dicen
    /// las listas vale, y `X` no tiene a quién cortar.
    pub(crate) fn servidor_de_agentes_vivo(&self) -> bool {
        !self.agentes.sin_servidor && !self.servidor_caido && self.servidor_incompatible.is_none()
    }

    // ------------------------------------------------------- entrar y salir

    /// `F11`, `prefijo a` y la paleta: abre la vista y relee la clave y los
    /// modos.
    pub(crate) fn abrir_agentes(&mut self) {
        if self.vista != Vista::Agentes {
            self.vista_previa = Some(self.vista);
        }
        self.vista = Vista::Agentes;
        self.ficha = None;
        self.paleta = None;
        self.agentes.filtrando = false;
        self.recargar_agentes();
        self.sucio = true;
    }

    /// `q` o `Esc`: vuelve a la vista de la que se vino.
    fn volver_de_agentes(&mut self) {
        let destino = self.vista_previa.unwrap_or(Vista::Flota);
        match destino {
            Vista::Sesion if !self.pestanas.is_empty() && self.pestana_activa.is_some() => {
                self.vista = Vista::Sesion;
                if let Some(sesion_id) = self.pestana_activa_id() {
                    self.limpiar_actividad(sesion_id);
                }
                self.adjuntar_pestaña_activa();
            }
            Vista::Sesion | Vista::Agentes => self.ir_a_vista(Vista::Flota),
            // La ficha se cierra al entrar aquí: volver a ella dejaría la
            // pantalla en blanco.
            Vista::Ficha => self.ir_a_vista(Vista::Hosts),
            otra => self.ir_a_vista(otra),
        }
        self.sucio = true;
    }

    /// Relee del almacén la clave (y mira su fichero) y los modos, y ajusta las
    /// filas elegidas. Si algo no se puede leer, lo dice y conserva lo que
    /// había.
    pub fn recargar_agentes(&mut self) {
        let clave = match self.almacen.clave_agentes() {
            Ok(clave) => clave,
            Err(error) => {
                self.mensaje(error.to_string(), true);
                return;
            }
        };
        let modos = match self.almacen.listar_modos_agentes() {
            Ok(modos) => modos,
            Err(error) => {
                self.mensaje(error.to_string(), true);
                return;
            }
        };
        // El fichero solo se mira si hay clave guardada: sin ella, la vista
        // dice «sin clave» y no hay nada con qué comparar.
        self.agentes.fichero = clave
            .as_ref()
            .map(|guardada| clave::estado(Some(guardada), &clave::ruta(&self.rutas)));
        self.agentes.clave = clave;
        self.agentes.modos = modos;
        // Con verificaciones previas, *libre* cuenta como *con aprobación*: lo
        // dice la cabecera del panel de la pestaña. Si no se pueden leer, se
        // conserva lo de la última vez.
        if let Ok(todas) = self.almacen.verificaciones_por_host() {
            self.agentes.hosts_con_verificaciones = todas
                .into_iter()
                .filter(|(_, verificaciones)| verificaciones.alguna_activa())
                .map(|(host_id, _)| host_id)
                .collect();
        }
        self.reanclar_todo_agentes();
        self.sucio = true;
    }

    fn reanclar_todo_agentes(&mut self) {
        let ahora = crate::modelo::fecha_ahora();
        self.agentes.reanclar_peticiones();
        self.agentes.reanclar_actividad();
        self.agentes
            .reanclar_modos(&self.hosts, &self.grupos, &ahora);
        self.agentes.reanclar_conectados();
    }

    /// Las líneas del diálogo APAGAR SERVIDOR: lo que se pierde. Las peticiones
    /// de agente pendientes o en curso (la `Bienvenida` las trae) se cancelan
    /// con el servidor.
    #[must_use]
    pub(crate) fn lineas_de_apagar_servidor(&self) -> Vec<String> {
        let mut lineas = vec![format!(
            "Se cerrarán {} sesión(es) y el servidor se apagará.",
            self.pestanas.len()
        )];
        let peticiones = self.agentes.sin_terminar();
        if peticiones > 0 {
            lineas.push(format!(
                "{peticiones} petición(es) de agente: se cancelarán."
            ));
        }
        lineas
    }

    /// El servidor ha caído (o se ha apagado): lo que decían sus listas ya no
    /// vale y lo que esperaba su respuesta (las aprobaciones abiertas y los
    /// cortes en vuelo) tampoco. Un corte que esperaba su respuesta se anota
    /// igualmente: Ok si los modos se quitaron y Error, con su motivo, si no.
    pub(crate) fn agentes_servidor_caido(&mut self) {
        let cortes: Vec<Result<CorteModos, String>> = self
            .agentes
            .cortes
            .drain()
            .map(|(_, cortes)| cortes)
            .collect();
        for quitados in cortes {
            match quitados {
                Ok(corte) => self.anotar(
                    crate::registro::AGENTES_CORTADOS,
                    None,
                    None,
                    &format!(
                        "{} · sin respuesta del servidor: lo pendiente y lo que corría se \
                         cortó con él",
                        texto_de_quitados(&corte)
                    ),
                    ResultadoRegistro::Ok,
                ),
                Err(motivo) => {
                    self.anotar(
                        crate::registro::AGENTES_CORTADOS,
                        None,
                        None,
                        &format!(
                            "no se pudieron quitar los modos: {motivo} · sin respuesta del \
                             servidor: lo pendiente y lo que corría se cortó con él"
                        ),
                        ResultadoRegistro::Error,
                    );
                    self.mensaje(format!("NO se quitaron los modos: {motivo}"), true);
                }
            }
        }
        // Las aprobaciones y deliberaciones de peticiones de agente eran de la
        // conexión que se fue: los ids de petición vuelven a empezar en el
        // servidor nuevo y `Ctrl+K` aprobaría una petición que no se vio.
        self.cerrar_aprobaciones_de_agentes("el servidor cayó", false);
        self.olvidar_preparaciones("el servidor cayó: lo preparado ya no vale; ↵ prepara otra vez");
        self.olvidar_reintentos_de_fin();
        self.agentes.olvidar_lo_del_servidor();
        self.agentes.sin_servidor = true;
        self.sucio = true;
    }

    /// Lo preparado de la vía libre en un MODO PARA AGENTES abierto (arriba o
    /// en la pila) era del servidor de antes, que lo tenía en memoria: deja de
    /// valer y el diálogo dice por qué. Lo que estuviera en vuelo se descarta.
    fn olvidar_preparaciones(&mut self, motivo: &str) {
        let olvidar = |dialogo: &mut Dialogo| {
            if let Dialogo::Agentes(agentes) = dialogo {
                if let DialogoAgentes::Modo(formulario) = agentes.as_mut() {
                    formulario.olvidar_preparacion(motivo);
                }
            }
        };
        if let Some(dialogo) = self.dialogo.as_mut() {
            olvidar(dialogo);
        }
        for dialogo in &mut self.pila_dialogos {
            olvidar(dialogo);
        }
    }

    /// El MODO PARA AGENTES abierto (arriba o en la pila) que espera la
    /// preparación `peticion_id`.
    fn formulario_que_prepara(&mut self, peticion_id: u64) -> Option<&mut FormularioModo> {
        let espera = |dialogo: &Dialogo| {
            matches!(
                dialogo,
                Dialogo::Agentes(agentes)
                    if matches!(agentes.as_ref(), DialogoAgentes::Modo(formulario)
                        if formulario.espera_preparacion(peticion_id))
            )
        };
        let dialogo = if self.dialogo.as_ref().is_some_and(espera) {
            self.dialogo.as_mut()
        } else {
            self.pila_dialogos
                .iter_mut()
                .find(|dialogo| espera(dialogo))
        }?;
        match dialogo {
            Dialogo::Agentes(agentes) => match agentes.as_mut() {
                DialogoAgentes::Modo(formulario) => Some(formulario),
                _ => None,
            },
            _ => None,
        }
    }

    /// Cada tick (200 ms), con la vista a la vista o el panel de agentes de la
    /// pestaña arriba: repinta cada segundo (las antigüedades y los modos que
    /// caducan cambian solos) y relee el almacén cada 5 s, porque `magi
    /// agentes` y otras ventanas cambian la clave y los modos por fuera (la
    /// cabecera del panel los enseña). No relee con otro diálogo abierto.
    ///
    /// Además, el panel aparcado bajo una deliberación MAGI vuelve en cuanto la
    /// deliberación termina (si nadie lo devolvió antes: una tecla o un pegado
    /// en la Sesión, o la aprobación deliberada).
    pub(crate) fn tick_agentes(&mut self) {
        self.aparcar_panel_si_delibera();
        self.desaparcar_panel_agentes();
        let panel_arriba = matches!(self.dialogo, Some(Dialogo::PanelAgentes(_)));
        if self.vista != Vista::Agentes && !panel_arriba {
            return;
        }
        if self.contador_ticks % 5 == 0 {
            self.sucio = true;
        }
        if self.contador_ticks % 25 == 0 && (self.dialogo.is_none() || panel_arriba) {
            self.recargar_agentes();
        }
    }

    /// Tras pintar: la primera fila visible de cada lista pasa a ser la que se
    /// pintó, para que la elegida siga a la vista y no queden huecos al final.
    pub(crate) fn sincronizar_agentes(&mut self, disposicion: &Disposicion) {
        // El detalle de lo que delibera una petición de agente, si es lo que se
        // acaba de pintar con su orden, su diff o su comando a la vista.
        self.detalle_visto_tras_pintar(disposicion);
        self.libre_visto_tras_pintar(disposicion);
        let inicio = |lista| disposicion.lista(lista).map(|ventana| ventana.inicio);
        if let Some(inicio) = inicio(Lista::AgentesPeticiones) {
            self.agentes.cursor_peticiones.inicio = inicio;
        }
        if let Some(inicio) = inicio(Lista::AgentesModos) {
            self.agentes.cursor_modos.inicio = inicio;
        }
        if let Some(inicio) = inicio(Lista::AgentesConectados) {
            self.agentes.cursor_conectados.inicio = inicio;
        }
        if let Some(inicio) = inicio(Lista::AgentesActividad) {
            self.agentes.cursor_actividad.inicio = inicio;
        }
        // Las filas del panel de agentes de la pestaña (si es lo de arriba).
        if let (Some(inicio), Some(Dialogo::PanelAgentes(panel))) =
            (inicio(Lista::PanelAgentes), self.dialogo.as_mut())
        {
            panel.cursor.inicio = inicio;
        }
    }

    /// Tras pintar: si arriba está MODO PARA AGENTES con lo preparado (que va
    /// al final de su cuerpo) o ACEPTAR LA VÍA LIBRE y su hoja llegó a pintarse
    /// hasta el último renglón, queda visto: `Ctrl+K` no abre ni acepta lo que
    /// no se ha visto (como una aprobación). Sin sitio (el aviso de tamaño) no
    /// se pinta nada y nada cuenta como visto.
    fn libre_visto_tras_pintar(&mut self, disposicion: &Disposicion) {
        if disposicion.aviso {
            return;
        }
        let Some(ventana) = disposicion.lista(Lista::Modal) else {
            return;
        };
        if ventana.filas == 0 || ventana.inicio + ventana.filas < ventana.total {
            return;
        }
        let Some(Dialogo::Agentes(dialogo)) = self.dialogo.as_mut() else {
            return;
        };
        match dialogo.as_mut() {
            DialogoAgentes::Modo(formulario) if formulario.modo == ModoAgente::Libre => {
                if let Preparacion::Lista(preparado) = &mut formulario.preparacion {
                    preparado.visto = true;
                }
            }
            DialogoAgentes::Aceptar(vista) => vista.visto = true,
            _ => {}
        }
    }

    // ------------------------------------------------- eventos del servidor

    /// Eventos del servidor de los agentes (`PeticionesAgente`,
    /// `ActividadAgentes`, `AgentesConectados`, `AgentesCortados`...). Devuelve
    /// `true` si consume el mensaje. Los del diálogo de aprobación
    /// (`DetallePeticion`, `PeticionAgenteResuelta`...) los resuelve antes
    /// `evento_aprobacion_agente`.
    pub(crate) fn evento_agentes(&mut self, mensaje: &MensajeServidor) -> bool {
        if self.evento_retencion(mensaje) {
            return true;
        }
        if self.evento_aprobacion_agente(mensaje) {
            return true;
        }
        match mensaje {
            MensajeServidor::PeticionesAgente { lista } => {
                self.peticiones_recibidas(lista);
                true
            }
            MensajeServidor::ActividadAgentes { lista } => {
                self.actividad_recibida(lista);
                true
            }
            MensajeServidor::AgentesConectados { lista } => {
                self.conectados_recibidos(lista);
                true
            }
            MensajeServidor::SalidaAgente {
                peticion_id,
                peticion,
                texto,
                truncado,
                tapados,
            } => {
                self.salida_de_agente_recibida(
                    *peticion_id,
                    *peticion,
                    texto.as_deref(),
                    *truncado,
                    *tapados,
                );
                true
            }
            // `libres` son las vías libres que cerró el servidor: lo que dice
            // la barra cuenta los modos libres quitados aquí, y REGISTRO
            // anota además las que cerró.
            MensajeServidor::AgentesCortados {
                peticion_id,
                pendientes,
                en_curso,
                libres,
            } => {
                self.cortados_recibidos(*peticion_id, *pendientes, *en_curso, *libres);
                true
            }
            MensajeServidor::Error {
                peticion_id: Some(peticion_id),
                mensaje,
            } if self.agentes.es_de_la_vista(*peticion_id) => {
                self.error_de_agentes(*peticion_id, mensaje);
                true
            }
            // La vía libre (v12).
            MensajeServidor::LibrePreparado { peticion_id, hosts } => {
                self.libre_preparado_recibido(*peticion_id, hosts);
                true
            }
            MensajeServidor::LibreAceptada {
                peticion_id,
                host_id,
            } => {
                self.libre_aceptada_recibida(*peticion_id, *host_id);
                true
            }
            MensajeServidor::LibreAgentes { lista } => {
                self.libres_recibidas(lista);
                true
            }
            MensajeServidor::RetencionesSudo { lista } => {
                self.agentes.retenciones = lista
                    .iter()
                    .take(TOPE_LIBRES.max(1))
                    .map(retencion_de_fuera)
                    .collect();
                self.sucio = true;
                true
            }
            MensajeServidor::SudoLibreOlvidado {
                peticion_id,
                host_id,
            } => {
                self.sudo_libre_olvidado_recibido(*peticion_id, *host_id);
                true
            }
            MensajeServidor::Error {
                peticion_id: Some(peticion_id),
                mensaje,
            } if es_de_la_via_libre(*peticion_id) => {
                self.error_de_la_via_libre(*peticion_id, mensaje)
            }
            MensajeServidor::Bienvenida {
                peticiones_agente, ..
            } => {
                // Lo que estaba en vuelo se perdió con la conexión anterior; la
                // lista de peticiones es la del servidor al que nos hemos unido,
                // y la de conectados llega justo detrás (`AgentesConectados`),
                // precedida de la de vías libres si hay alguna (`LibreAgentes`).
                self.agentes.sin_servidor = false;
                self.agentes.salidas.clear();
                self.agentes.conectados.clear();
                self.agentes.libres.clear();
                self.agentes.retenciones.clear();
                self.agentes.pedidos_libres.clear();
                self.olvidar_preparaciones(
                    "conexión nueva con el servidor: lo preparado ya no vale; ↵ prepara otra vez",
                );
                self.olvidar_reintentos_de_fin();
                self.agentes.reanclar_conectados();
                self.peticiones_recibidas(peticiones_agente);
                false
            }
            _ => false,
        }
    }

    // --------------------------------------------------- la vía libre (v12)

    /// Llega `LibrePreparado`: va al MODO PARA AGENTES que lo pidió (arriba o
    /// en la pila); si ya no lo espera nadie (se cerró, cambiaron los
    /// destinos, se pidió otra vez), se descarta.
    fn libre_preparado_recibido(&mut self, peticion_id: u64, hosts: &[HostPreparado]) {
        let Some(formulario) = self.formulario_que_prepara(peticion_id) else {
            return;
        };
        formulario.poner_preparado(peticion_id, hosts, Instant::now());
        self.sucio = true;
    }

    /// Llega `LibreAceptada`: si casa con lo que se pidió (el mismo host), se
    /// dice; una respuesta que no casa no se da por buena.
    fn libre_aceptada_recibida(&mut self, peticion_id: u64, host_id: i64) {
        let Some(PedidoLibre::Aceptar {
            host_id: pedido,
            host,
        }) = self.agentes.respuesta_libre(peticion_id)
        else {
            return;
        };
        if pedido != host_id {
            return;
        }
        self.mensaje(
            format!("vía libre aceptada en {host}: ya no pide aprobación (salvo sudo)"),
            false,
        );
    }

    fn sudo_libre_olvidado_recibido(&mut self, peticion_id: u64, host_id: i64) {
        let Some(PedidoLibre::OlvidarSudo {
            host_id: pedido,
            host,
        }) = self.agentes.respuesta_libre(peticion_id)
        else {
            return;
        };
        if pedido != host_id {
            return;
        }
        self.mensaje(
            format!(
                "sudo de la vía libre olvidado en {host}: la próxima orden con sudo pide permiso"
            ),
            false,
        );
    }

    /// Llega `LibreAgentes`: la lista completa de los hosts con vía libre.
    fn libres_recibidas(&mut self, lista: &[InfoLibreHost]) {
        self.agentes.libres = lista.iter().take(TOPE_LIBRES).map(libre_de_fuera).collect();
        self.sucio = true;
    }

    /// Un `Error` a algo de la vía libre: lo que preparaba un MODO PARA
    /// AGENTES se dice en el diálogo; lo demás, en la barra con lo que se
    /// pidió. Un error del tramo que nadie espera (de algo que ya no está en
    /// vuelo) se descarta: no es de otro subsistema.
    fn error_de_la_via_libre(&mut self, peticion_id: u64, mensaje: &str) -> bool {
        let mensaje = texto_de_fuera(mensaje);
        if let Some(formulario) = self.formulario_que_prepara(peticion_id) {
            formulario.olvidar_preparacion(format!("no se pudo preparar la vía libre: {mensaje}"));
            self.sucio = true;
            return true;
        }
        if let Some(pedido) = self.agentes.respuesta_libre(peticion_id) {
            if let PedidoLibre::Reintentar { host_id, .. } = &pedido {
                self.reintento_sin_respuesta(*host_id);
            }
            self.mensaje(format!("no se pudo {}: {mensaje}", pedido.que()), true);
        }
        true
    }

    fn peticiones_recibidas(&mut self, lista: &[InfoPeticionAgente]) {
        self.agentes.peticiones = lista
            .iter()
            .take(TOPE_PETICIONES)
            .map(peticion_de_fuera)
            .collect();
        self.agentes.reanclar_peticiones();
        self.reanclar_panel_agentes();
        self.sucio = true;
    }

    fn actividad_recibida(&mut self, lista: &[InfoActividadAgente]) {
        let mut actividad: Vec<InfoActividadAgente> = lista
            .iter()
            .take(TOPE_ACTIVIDAD)
            .map(actividad_de_fuera)
            .collect();
        actividad.sort_by_key(|fila| (fila.epoca, fila.id));
        // Lo que esta ventana aprobó con sudo y ya terminó: si el host la
        // rechazó, la contraseña no vale y no se sigue ofreciendo.
        for fila in &actividad {
            if fila.estado.es_final() {
                let codigo = matches!(
                    fila.estado,
                    EstadoPeticion::Fallida | EstadoPeticion::Denegada
                )
                .then_some(fila.resumen.as_str());
                self.terminada_con_sudo(fila.id, codigo);
            }
        }
        self.agentes.actividad = actividad;
        self.agentes.reanclar_actividad();
        self.reanclar_panel_agentes();
        self.sucio = true;
    }

    fn conectados_recibidos(&mut self, lista: &[InfoAgenteConectado]) {
        self.agentes.conectados = lista
            .iter()
            .take(TOPE_CONECTADOS)
            .map(conectado_de_fuera)
            .collect();
        self.agentes.reanclar_conectados();
        self.sucio = true;
    }

    /// Una petición que esta ventana aprobó con contraseña de sudo ha terminado
    /// (la respuesta a la resolución o su fila de actividad). Si falló con
    /// `sin_permiso_en_host` o `necesita_sudo`, el host no aceptó la
    /// contraseña: se olvida la de la memoria de Servicios para que no se
    /// reenvíe en cada aprobación (y acumule fallos de PAM). `codigo` es el
    /// texto del código de error, si lo hay.
    pub(crate) fn terminada_con_sudo(&mut self, peticion: u64, codigo: Option<&str>) {
        let Some(host_id) = self.agentes.con_sudo_en_vuelo.remove(&peticion) else {
            return;
        };
        let rechazada = codigo.is_some_and(|codigo| {
            codigo == CodigoError::SinPermisoEnHost.como_texto()
                || codigo == CodigoError::NecesitaSudo.como_texto()
        });
        if !rechazada {
            return;
        }
        self.servicios.olvidar_sudo(host_id);
        let host = self
            .hosts
            .iter()
            .find(|host| host.id == host_id)
            .map_or_else(|| format!("host #{host_id}"), |host| limpiar(&host.nombre));
        self.mensaje(
            format!(
                "{host} rechazó lo aprobado con sudo (sin permiso o contraseña no válida): la \
                 contraseña se olvidó de la memoria y se pedirá otra vez"
            ),
            true,
        );
    }

    fn salida_de_agente_recibida(
        &mut self,
        peticion_id: u64,
        peticion: u64,
        texto: Option<&str>,
        truncado: bool,
        tapados: u64,
    ) {
        // Una respuesta de algo que ya no está en vuelo (o de otra fila) se
        // descarta.
        let Some(pedida) = self.agentes.salidas.remove(&peticion_id) else {
            return;
        };
        if pedida.peticion != peticion {
            return;
        }
        let texto = texto.map(|texto| {
            // Lo que se enseña es lo que vio el agente, pero nada de lo que
            // llega puede mandar una secuencia a la terminal.
            texto
                .chars()
                .map(|caracter| match caracter {
                    '\n' => '\n',
                    '\t' => ' ',
                    caracter if caracter.is_control() || es_marca_peligrosa(caracter) => '\u{FFFD}',
                    caracter => caracter,
                })
                .collect::<String>()
        });
        // Nada se abre solo encima de un terminal (T164): si la respuesta llega
        // con la Sesión a la vista y sin el panel de agentes abierto (se pidió
        // desde la vista y luego se volvió a la pestaña, o se cerró el panel),
        // se dice en la barra y no se abre.
        if self.vista == Vista::Sesion && self.panel_agentes().is_none() {
            self.mensaje(
                "llegó lo que vio el agente, pero no se abre encima del terminal: pídelo otra vez \
                 (↵ en ÚLTIMO del panel, ^] k)",
                false,
            );
            return;
        }
        let vista = VistaSalida {
            cabecera: pedida.cabecera,
            objetivo: pedida.objetivo,
            texto,
            truncado,
            tapados,
            en_curso: pedida.en_curso,
        };
        self.mostrar_dialogo_servidor(Dialogo::Agentes(Box::new(DialogoAgentes::Salida(vista))));
        self.sucio = true;
    }

    fn cortados_recibidos(
        &mut self,
        peticion_id: u64,
        pendientes: u32,
        en_curso: u32,
        libres: u32,
    ) {
        let Some(quitados) = self.agentes.cortes.remove(&peticion_id) else {
            return;
        };
        // Las vías libres que cerró el servidor (cada una, con su resumen).
        let cerradas = texto_de_libres_cerradas(libres);
        match quitados {
            Ok(corte) => {
                self.anotar(
                    crate::registro::AGENTES_CORTADOS,
                    None,
                    None,
                    &format!(
                        "{} · {pendientes} pendientes y {en_curso} en curso cortadas{cerradas}",
                        texto_de_quitados(&corte)
                    ),
                    ResultadoRegistro::Ok,
                );
                self.mensaje(texto_del_corte(&corte, pendientes, en_curso), false);
            }
            Err(motivo) => {
                // Lo pendiente se cortó, pero los modos siguen vigentes: el
                // agente conserva el acceso. Se dice y se anota como un fallo.
                self.anotar(
                    crate::registro::AGENTES_CORTADOS,
                    None,
                    None,
                    &format!(
                        "no se pudieron quitar los modos: {motivo} · {pendientes} pendientes y \
                         {en_curso} en curso cortadas{cerradas}"
                    ),
                    ResultadoRegistro::Error,
                );
                self.mensaje(
                    texto_del_corte_sin_modos(&motivo, pendientes, en_curso),
                    true,
                );
            }
        }
    }

    fn error_de_agentes(&mut self, peticion_id: u64, mensaje: &str) {
        let mensaje = texto_de_fuera(mensaje);
        if self.agentes.salidas.remove(&peticion_id).is_some() {
            self.mensaje(
                format!("no se pudo pedir lo que vio el agente: {mensaje}"),
                true,
            );
        } else if let Some(quitados) = self.agentes.cortes.remove(&peticion_id) {
            match quitados {
                Ok(corte) => {
                    // Los modos sí se quitaron: eso queda dicho aunque el
                    // servidor no haya podido cortar lo demás.
                    self.anotar(
                        crate::registro::AGENTES_CORTADOS,
                        None,
                        None,
                        &format!(
                            "{} · el servidor no pudo cortar lo pendiente: {mensaje}",
                            texto_de_quitados(&corte)
                        ),
                        ResultadoRegistro::Error,
                    );
                    self.mensaje(
                        format!(
                            "{}, pero el servidor no pudo cortar lo pendiente: {mensaje}",
                            texto_de_quitados(&corte)
                        ),
                        true,
                    );
                }
                Err(motivo) => {
                    self.anotar(
                        crate::registro::AGENTES_CORTADOS,
                        None,
                        None,
                        &format!(
                            "no se pudieron quitar los modos: {motivo} · el servidor no pudo \
                             cortar lo pendiente: {mensaje}"
                        ),
                        ResultadoRegistro::Error,
                    );
                    self.mensaje(
                        format!(
                            "NO se quitaron los modos: {motivo} · y el servidor no pudo cortar lo \
                             pendiente: {mensaje}"
                        ),
                        true,
                    );
                }
            }
        }
    }

    // ------------------------------------------------------------- teclas

    /// Una tecla de la vista Agentes.
    pub(crate) fn tecla_agentes(&mut self, tecla: KeyEvent) {
        // Tras un cierre que la persona no pidió, lo que siga escribiendo (el
        // resto de una contraseña, de un motivo) no llega a los atajos.
        if self.agentes.guarda.traga(&tecla, Instant::now()) {
            return;
        }
        if self.agentes.filtrando {
            self.tecla_filtro_agentes(tecla);
            return;
        }
        // Con Ctrl no se hace nada aquí: `Ctrl+P` y compañía ya se atendieron.
        if tecla.modifiers.contains(KeyModifiers::CONTROL) {
            return;
        }
        match tecla.code {
            KeyCode::Tab => self.cambiar_bloque_agentes(true),
            KeyCode::BackTab => self.cambiar_bloque_agentes(false),
            KeyCode::Up | KeyCode::Char('k') => self.mover_agentes(-1),
            KeyCode::Down | KeyCode::Char('j') => self.mover_agentes(1),
            KeyCode::PageUp => {
                let pagina = self.filas_de_pagina_agentes();
                self.mover_agentes(-pagina);
            }
            KeyCode::PageDown => {
                let pagina = self.filas_de_pagina_agentes();
                self.mover_agentes(pagina);
            }
            KeyCode::Home => self.mover_agentes(isize::MIN / 2),
            KeyCode::End => self.mover_agentes(isize::MAX / 2),
            KeyCode::Enter => self.intro_agentes(),
            KeyCode::Char('m') => self.abrir_dar_modo(),
            KeyCode::Char('r') => self.renovar_modo_elegido(),
            KeyCode::Char('x') => self.quitar_modo_elegido(),
            KeyCode::Char('a') => self.abrir_aceptar_libre(),
            KeyCode::Char('s') => self.olvidar_sudo_libre_elegida(),
            KeyCode::Char('l') => self.liberar_retencion_elegida(),
            KeyCode::Char('c') => self.abrir_configurar_agente(),
            KeyCode::Char('R') => self.preguntar_rehacer_clave(),
            KeyCode::Char('X') => self.cortar_todo_agentes(),
            KeyCode::Char('/') => self.empezar_filtro_agentes(),
            KeyCode::Esc | KeyCode::Char('q') => {
                if self.agentes.filtro_del_bloque().is_empty() {
                    self.volver_de_agentes();
                } else {
                    self.cambiar_filtro_agentes(String::new());
                }
            }
            _ => {}
        }
    }

    fn filas_de_pagina_agentes(&self) -> isize {
        let lista = match self.agentes.bloque {
            BloqueAgentes::Peticiones => Lista::AgentesPeticiones,
            BloqueAgentes::Modos => Lista::AgentesModos,
            BloqueAgentes::Conectados => Lista::AgentesConectados,
            BloqueAgentes::Actividad => Lista::AgentesActividad,
        };
        self.disposicion.filas(lista) as isize
    }

    fn cambiar_bloque_agentes(&mut self, adelante: bool) {
        self.agentes.bloque = if adelante {
            self.agentes.bloque.siguiente()
        } else {
            self.agentes.bloque.anterior()
        };
        self.agentes.filtrando = false;
    }

    /// Mueve la elección del bloque con el foco.
    fn mover_agentes(&mut self, delta: isize) {
        match self.agentes.bloque {
            BloqueAgentes::Peticiones => {
                let ids: Vec<u64> = self
                    .agentes
                    .peticiones_visibles()
                    .iter()
                    .map(|p| p.id)
                    .collect();
                self.agentes.cursor_peticiones.mover(&ids, delta);
            }
            BloqueAgentes::Modos => {
                let ahora = crate::modelo::fecha_ahora();
                let ids = self.agentes.ids_modos(&self.hosts, &self.grupos, &ahora);
                self.agentes.cursor_modos.mover(&ids, delta);
            }
            BloqueAgentes::Conectados => {
                let ids: Vec<u32> = self
                    .agentes
                    .conectados_visibles()
                    .iter()
                    .map(|c| c.puerta_id)
                    .collect();
                self.agentes.cursor_conectados.mover(&ids, delta);
            }
            BloqueAgentes::Actividad => {
                let ids: Vec<u64> = self
                    .agentes
                    .actividad_visible()
                    .iter()
                    .map(|a| a.id)
                    .collect();
                self.agentes.cursor_actividad.mover(&ids, delta);
                // En la última fila, lo nuevo se sigue viendo; en otra, no se
                // mueve nada por debajo de lo que se está leyendo.
                self.agentes.seguir_actividad =
                    self.agentes.cursor_actividad.posicion(&ids) + 1 >= ids.len();
            }
        }
    }

    /// `↵`: revisa la petición o enseña lo que vio el agente.
    fn intro_agentes(&mut self) {
        match self.agentes.bloque {
            BloqueAgentes::Peticiones => {
                if let Some(id) = self.agentes.peticion_actual().map(|p| p.id) {
                    self.revisar_peticion_agente(id);
                }
            }
            BloqueAgentes::Modos | BloqueAgentes::Conectados => {}
            BloqueAgentes::Actividad => self.pedir_salida_agente(),
        }
    }

    // ------------------------------------------------------------- filtro

    fn empezar_filtro_agentes(&mut self) {
        self.agentes.filtrando = true;
    }

    fn cambiar_filtro_agentes(&mut self, filtro: String) {
        let indice = self.agentes.bloque.indice();
        self.agentes.filtros[indice] = filtro;
        self.reanclar_todo_agentes();
    }

    fn tecla_filtro_agentes(&mut self, tecla: KeyEvent) {
        let mut filtro = self.agentes.filtro_del_bloque().to_string();
        match tecla.code {
            KeyCode::Esc => {
                self.agentes.filtrando = false;
                self.cambiar_filtro_agentes(String::new());
                return;
            }
            KeyCode::Enter => {
                self.agentes.filtrando = false;
                return;
            }
            KeyCode::Backspace => {
                filtro.pop();
            }
            KeyCode::Up => {
                self.mover_agentes(-1);
                return;
            }
            KeyCode::Down => {
                self.mover_agentes(1);
                return;
            }
            KeyCode::Char(caracter)
                if !tecla.modifiers.contains(KeyModifiers::CONTROL)
                    && !caracter.is_control()
                    && filtro.chars().count() < TOPE_FILTRO =>
            {
                filtro.push(caracter);
            }
            _ => return,
        }
        self.cambiar_filtro_agentes(filtro);
    }

    /// Pega texto en el filtro que se está escribiendo.
    pub(crate) fn pegar_en_filtro_agentes(&mut self, texto: &str) -> bool {
        if self.vista != Vista::Agentes || !self.agentes.filtrando {
            return false;
        }
        // El pegado de quien seguía escribiendo tras un cierre que no pidió:
        // se traga con la misma guarda que las teclas.
        if self.agentes.guarda.traga_pegado(Instant::now()) {
            return true;
        }
        let mut filtro = self.agentes.filtro_del_bloque().to_string();
        for caracter in texto.chars().filter(|caracter| !caracter.is_control()) {
            if filtro.chars().count() >= TOPE_FILTRO {
                break;
            }
            filtro.push(caracter);
        }
        self.cambiar_filtro_agentes(filtro);
        true
    }

    // ------------------------------------------------------ dar un modo

    /// Avisa al servidor de que esta ventana escribió MODOS_AGENTES, para que
    /// relea los modos (y, desde el Sprint 2, abra, cierre o rearme las vías
    /// libres). Sin servidor no hay a quién avisar: al arrancar los lee.
    pub(crate) fn modos_cambiados(&mut self) {
        if self.servidor_de_agentes_vivo() {
            self.servidor.enviar(MensajeCliente::ModosCambiados);
        }
    }

    /// Tras releer el inventario (`recargar_inventario`, el punto común de
    /// guardar una ficha, borrar hosts o grupos, importar y la pasada de
    /// sincronización): si cambió a qué hosts puede llegar un modo, avisa al
    /// servidor con `ModosCambiados`, como al dar o quitar uno, para que relea
    /// sin esperar a su relectura periódica. La primera lectura solo se apunta.
    pub(crate) fn cobertura_tras_recargar(&mut self) {
        // Las verificaciones previas se guardan aparte de los hosts (la ficha):
        // un host que las gana deja de poder ir por la vía libre, y el
        // servidor tiene que saberlo ya, no en su próxima relectura.
        let con_verificaciones: Option<HashSet<i64>> =
            self.almacen.verificaciones_por_host().ok().map(|todas| {
                todas
                    .into_iter()
                    .filter(|(_, verificaciones)| verificaciones.alguna_activa())
                    .map(|(host_id, _)| host_id)
                    .collect()
            });
        let huella = huella_de_cobertura(&self.hosts, &self.grupos, con_verificaciones.as_ref());
        if self
            .agentes
            .huella_cobertura
            .replace(huella)
            .is_some_and(|antes| antes != huella)
        {
            self.modos_cambiados();
        }
    }

    /// `m`: MODO PARA AGENTES con el inventario de ahora (también la paleta).
    pub(crate) fn abrir_dar_modo(&mut self) {
        let formulario = FormularioModo::nuevo(
            &self.hosts,
            &self.grupos,
            &self.etiquetas,
            self.config.agentes.modo_horas_efectivo(),
            self.config.agentes.libre_min_efectivo(),
        );
        self.desplazamiento_modal = 0;
        self.dialogo = Some(Dialogo::Agentes(Box::new(DialogoAgentes::Modo(Box::new(
            formulario,
        )))));
    }

    /// `↵` en MODO PARA AGENTES con *mirar* o *con aprobación*: lo da con lo
    /// que había marcado al abrir. Si el almacén lo rechaza (un host que no es
    /// `ssh`, `sin-agentes`...), enseña su error en el diálogo. La vía libre
    /// nunca se da así: se prepara (`↵`) y se abre con `Ctrl+K`.
    fn dar_modo_desde(&mut self, mut formulario: Box<FormularioModo>) {
        if formulario.modo == ModoAgente::Libre {
            self.preparar_libre_desde(formulario);
            return;
        }
        let destinos = formulario.marcados();
        if destinos.is_empty() {
            formulario.error = Some("marca al menos un destino (espacio)".to_string());
            self.reabrir_dialogo_agentes(DialogoAgentes::Modo(formulario));
            return;
        }
        let modo = formulario.modo;
        let resultado = self
            .almacen
            .dar_modo_agentes(modo, &destinos, formulario.duracion_min());
        match resultado {
            Ok(modo_id) => {
                let caduca = self
                    .almacen
                    .obtener_modo_agentes(modo_id)
                    .ok()
                    .flatten()
                    .map(|dado| dado.caduca_en)
                    .unwrap_or_default();
                let nombres = texto_de_destinos(&destinos, &self.hosts, &self.grupos);
                self.anotar(
                    crate::registro::MODO_AGENTES_DADO,
                    None,
                    None,
                    &format!("{} · {nombres} · hasta {caduca}", modo.como_texto()),
                    ResultadoRegistro::Ok,
                );
                // Con el destino fijo del panel de la pestaña, dar el modo es
                // cambiar el del host: primero se da y después se quitan los
                // suyos (nunca hay un rato sin modo), con un solo aviso.
                let quitados = self.quitar_propios_tras_dar(&formulario, modo_id);
                self.modos_cambiados();
                if formulario.fijo.is_none() {
                    self.agentes.filtros[BloqueAgentes::Modos.indice()].clear();
                    self.recargar_agentes();
                    self.elegir_modo(modo_id);
                } else {
                    self.recargar_agentes();
                }
                self.mensaje(
                    format!(
                        "modo «{}» dado en {nombres}{}{}",
                        modo.para_persona(),
                        texto_de_fecha(&caduca)
                            .map(|fecha| format!(" hasta {fecha}"))
                            .unwrap_or_default(),
                        quitados.cola()
                    ),
                    !quitados.errores.is_empty(),
                );
            }
            Err(error) => {
                formulario.error = Some(error.to_string());
                self.reabrir_dialogo_agentes(DialogoAgentes::Modo(formulario));
            }
        }
    }

    /// Deja elegido el modo `id` con el foco en MODOS.
    fn elegir_modo(&mut self, id: i64) {
        let ahora = crate::modelo::fecha_ahora();
        let ids = self.agentes.ids_modos(&self.hosts, &self.grupos, &ahora);
        self.agentes.cursor_modos.elegir(id, &ids);
        self.agentes.bloque = BloqueAgentes::Modos;
    }

    // ------------------------------------------------- la vía libre (v12)

    /// `↵` en MODO PARA AGENTES con la vía libre: la prepara en los hosts que
    /// cubren los destinos marcados (`PrepararLibre`, sin cambiar nada en
    /// ellos) y PREPARADO enseña lo que llegue. Sin servidor no se puede: es él
    /// quien mira los hosts y lo recuerda al abrirla.
    fn preparar_libre_desde(&mut self, formulario: Box<FormularioModo>) {
        // `m` en el panel con *libre* sobre la vía libre propia del host: se
        // renueva, sin prepararla otra vez (decisión 3 del Sprint 3).
        let Some(mut formulario) = self.renovar_libre_propio(formulario) else {
            return;
        };
        if formulario.marcados().is_empty() {
            formulario.error = Some("marca al menos un destino (espacio)".to_string());
            self.reabrir_dialogo_agentes(DialogoAgentes::Modo(formulario));
            return;
        }
        if !self.servidor_de_agentes_vivo() {
            formulario.error = Some(
                "sin conexión con el servidor de sesiones: no se puede preparar la vía libre"
                    .to_string(),
            );
            self.reabrir_dialogo_agentes(DialogoAgentes::Modo(formulario));
            return;
        }
        let peticion_id = self.agentes.nueva_peticion_libre();
        let hosts = formulario.empezar_preparacion(peticion_id, Instant::now());
        if !hosts.is_empty() {
            self.servidor
                .enviar(MensajeCliente::PrepararLibre { peticion_id, hosts });
        }
        self.reabrir_dialogo_agentes(DialogoAgentes::Modo(formulario));
    }

    /// `Ctrl+K` en MODO PARA AGENTES con la vía libre: la abre con lo
    /// preparado, si vale (de menos de 10 min, de estos destinos y visto hasta
    /// el final). Escribe el modo (sin los hosts desmarcados que solo llegaban
    /// por sí mismos), lo anota, avisa al servidor con `ModosCambiados` y,
    /// detrás, acepta los rojos marcados (`AceptarLibre`); los rojos sin marcar
    /// quedan suspendidos. Sin preparar, o con lo preparado viejo, prepara (no
    /// abre).
    fn abrir_libre_desde(&mut self, formulario: Box<FormularioModo>) {
        let Some(mut formulario) = self.renovar_libre_propio(formulario) else {
            return;
        };
        let ahora = Instant::now();
        let preparado = match &formulario.preparacion {
            Preparacion::Nada => {
                self.mensaje(
                    "antes de abrirla se prepara: Ctrl+K cuando llegue lo preparado",
                    false,
                );
                self.preparar_libre_desde(formulario);
                return;
            }
            Preparacion::Preparando { .. } => {
                formulario.error =
                    Some("todavía se está preparando: Ctrl+K cuando llegue".to_string());
                self.reabrir_dialogo_agentes(DialogoAgentes::Modo(formulario));
                return;
            }
            Preparacion::Lista(preparado) if !preparado.vigente(ahora) => {
                self.mensaje(
                    "lo preparado tiene más de 10 min: se prepara otra vez (Ctrl+K cuando llegue)",
                    false,
                );
                self.preparar_libre_desde(formulario);
                return;
            }
            Preparacion::Lista(preparado) => preparado.clone(),
        };
        // Lo que se abre se ha visto: con la ventana por debajo del mínimo no se
        // ve nada, y PREPARADO tiene que haberse pintado hasta su última fila.
        if self.disposicion.aviso {
            formulario.error = Some(
                "la ventana es demasiado pequeña para ver lo que se abre: amplíala".to_string(),
            );
            self.reabrir_dialogo_agentes(DialogoAgentes::Modo(formulario));
            return;
        }
        if !preparado.visto {
            formulario.error = Some(
                "baja hasta el final de PREPARADO (⇥ y ↓): la vía libre se abre en lo que ves"
                    .to_string(),
            );
            formulario.foco = dialogos::CampoModo::Preparado;
            self.reabrir_dialogo_agentes(DialogoAgentes::Modo(formulario));
            return;
        }
        if !self.servidor_de_agentes_vivo() {
            formulario.error = Some(
                "sin conexión con el servidor de sesiones: no se puede abrir la vía libre"
                    .to_string(),
            );
            self.reabrir_dialogo_agentes(DialogoAgentes::Modo(formulario));
            return;
        }
        let destinos = preparado.destinos_finales();
        if destinos.is_empty() {
            formulario.error =
                Some("sin destinos: desmarcaste todos los hosts (marca alguno o Esc)".to_string());
            self.reabrir_dialogo_agentes(DialogoAgentes::Modo(formulario));
            return;
        }
        let resultado =
            self.almacen
                .dar_modo_agentes(ModoAgente::Libre, &destinos, formulario.duracion_min());
        let modo_id = match resultado {
            Ok(modo_id) => modo_id,
            Err(error) => {
                formulario.error = Some(error.to_string());
                self.reabrir_dialogo_agentes(DialogoAgentes::Modo(formulario));
                return;
            }
        };
        let caduca = self
            .almacen
            .obtener_modo_agentes(modo_id)
            .ok()
            .flatten()
            .map(|dado| dado.caduca_en)
            .unwrap_or_default();
        let nombres = texto_de_destinos(&destinos, &self.hosts, &self.grupos);
        self.anotar(
            crate::registro::MODO_AGENTES_DADO,
            None,
            None,
            &format!(
                "{} · {nombres} · hasta {caduca}",
                ModoAgente::Libre.como_texto()
            ),
            ResultadoRegistro::Ok,
        );
        // Con el destino fijo del panel, los modos propios del host se quitan
        // después de dar el nuevo, con el mismo aviso al servidor.
        let quitados = self.quitar_propios_tras_dar(&formulario, modo_id);
        // Primero que relea los modos (abre la vía con lo preparado) y,
        // detrás, en orden, los rojos que la persona aceptó.
        self.modos_cambiados();
        let mut aceptados = Vec::new();
        for (host_id, host) in preparado.rojos_marcados() {
            let peticion_id = self.agentes.pedir_libre(PedidoLibre::Aceptar {
                host_id,
                host: host.clone(),
            });
            self.servidor.enviar(MensajeCliente::AceptarLibre {
                peticion_id,
                host_id,
            });
            aceptados.push(host);
        }
        if formulario.fijo.is_none() {
            self.agentes.filtros[BloqueAgentes::Modos.indice()].clear();
            self.recargar_agentes();
            self.elegir_modo(modo_id);
        } else {
            self.recargar_agentes();
        }
        let hasta = texto_de_fecha(&caduca)
            .map(|fecha| format!(" hasta {fecha}"))
            .unwrap_or_default();
        let aceptando = if aceptados.is_empty() {
            String::new()
        } else {
            format!(" · aceptando en rojo: {}", aceptados.join(", "))
        };
        self.mensaje(
            format!(
                "vía libre abierta en {nombres}{hasta}{aceptando}{}",
                quitados.cola()
            ),
            !quitados.errores.is_empty(),
        );
    }

    // ------------------------------- el modo del host (panel de la pestaña)

    /// Quita, por su id, los modos propios de un host que sigan vigentes (los
    /// que fijó MODO PARA AGENTES al abrirse desde el panel de la pestaña:
    /// cada fila se relee, T33), y anota cada uno. No avisa al servidor ni
    /// relee: quien llama lo hace una vez al final.
    pub(crate) fn quitar_propios(&mut self, propios: &[i64]) -> QuitadosPropios {
        let ahora = crate::modelo::fecha_ahora();
        let mut quitados = QuitadosPropios::default();
        for id in propios {
            let modo = match self.almacen.obtener_modo_agentes(*id) {
                Ok(Some(modo)) if modo.vigente(&ahora) => modo,
                Ok(_) => continue,
                Err(error) => {
                    quitados.errores.push(texto_de_fuera(&error.to_string()));
                    continue;
                }
            };
            // Los hosts de la vía libre, antes de que el servidor la cierre.
            let hosts = (modo.modo == ModoAgente::Libre).then(|| self.hosts_de_la_via_libre(&modo));
            match self.quitar_y_anotar(&modo) {
                Ok(true) => {
                    for host in hosts.into_iter().flatten() {
                        if !quitados.hosts_libres.contains(&host) {
                            quitados.hosts_libres.push(host);
                        }
                    }
                    quitados.modos.push(modo);
                }
                Ok(false) => {}
                Err(error) => quitados.errores.push(texto_de_fuera(&error.to_string())),
            }
        }
        quitados
    }

    /// Tras dar el modo nuevo con el destino fijo del panel: quita los propios
    /// del host (no el nuevo). Sin destino fijo no quita nada.
    fn quitar_propios_tras_dar(
        &mut self,
        formulario: &FormularioModo,
        nuevo: i64,
    ) -> QuitadosPropios {
        let Some(fijo) = &formulario.fijo else {
            return QuitadosPropios::default();
        };
        let propios: Vec<i64> = fijo
            .propios
            .iter()
            .copied()
            .filter(|id| *id != nuevo)
            .collect();
        self.quitar_propios(&propios)
    }

    /// `m` en el panel de la pestaña con *libre* sobre un host que ya tiene su
    /// propia vía libre vigente: se renueva con la duración elegida, sin
    /// cerrarla ni rehacer la foto (conserva foto, recuentos y sudo, L45;
    /// decisión 3 del orquestador en el Sprint 3), y se quitan los demás
    /// propios. Devuelve el formulario si no hay nada que renovar (se da una
    /// nueva, con su preparación): también si la propia caducó entre tanto,
    /// que el almacén ya no deja renovar.
    fn renovar_libre_propio(
        &mut self,
        mut formulario: Box<FormularioModo>,
    ) -> Option<Box<FormularioModo>> {
        if formulario.modo != ModoAgente::Libre {
            return Some(formulario);
        }
        let Some(fijo) = formulario.fijo.clone() else {
            return Some(formulario);
        };
        let ahora = crate::modelo::fecha_ahora();
        let propia = fijo.propios.iter().find_map(|id| {
            self.almacen
                .obtener_modo_agentes(*id)
                .ok()
                .flatten()
                .filter(|modo| modo.modo == ModoAgente::Libre && modo.vigente(&ahora))
        });
        let Some(propia) = propia else {
            return Some(formulario);
        };
        match self
            .almacen
            .renovar_modo_agentes(propia.id, formulario.duracion_min())
        {
            Ok(true) => {
                let caduca = self
                    .almacen
                    .obtener_modo_agentes(propia.id)
                    .ok()
                    .flatten()
                    .map(|dado| dado.caduca_en)
                    .unwrap_or_default();
                let nombres = texto_de_destinos(&propia.destinos, &self.hosts, &self.grupos);
                self.anotar(
                    crate::registro::MODO_AGENTES_RENOVADO,
                    None,
                    None,
                    &format!(
                        "{} · {nombres} · hasta {caduca}",
                        ModoAgente::Libre.como_texto()
                    ),
                    ResultadoRegistro::Ok,
                );
                let otros: Vec<i64> = fijo
                    .propios
                    .iter()
                    .copied()
                    .filter(|id| *id != propia.id)
                    .collect();
                let quitados = self.quitar_propios(&otros);
                self.modos_cambiados();
                self.recargar_agentes();
                let hasta = texto_de_fecha(&caduca)
                    .map(|fecha| format!(" hasta {fecha}"))
                    .unwrap_or_default();
                self.mensaje(
                    format!(
                        "vía libre de {nombres} renovada{hasta}: sigue abierta, con su foto, sus \
                         recuentos y su sudo{}",
                        quitados.cola()
                    ),
                    !quitados.errores.is_empty(),
                );
                None
            }
            Ok(false) => Some(formulario),
            Err(error) => {
                formulario.error = Some(error.to_string());
                self.reabrir_dialogo_agentes(DialogoAgentes::Modo(formulario));
                None
            }
        }
    }

    /// La vía libre elegida en MODOS, vigente, o por qué no hay ninguna (`a` y
    /// `s` solo actúan desde MODOS, donde se ve cuál es).
    fn via_libre_elegida(&mut self, verbo: &str) -> Option<ModoDado> {
        if self.agentes.bloque != BloqueAgentes::Modos {
            self.mensaje(
                format!("para {verbo}, elige su vía libre en MODOS (⇥)"),
                true,
            );
            return None;
        }
        let ahora = crate::modelo::fecha_ahora();
        let modo = self
            .agentes
            .modo_actual(&self.hosts, &self.grupos, &ahora)
            .cloned();
        match modo {
            Some(modo) if modo.modo == ModoAgente::Libre && modo.vigente(&ahora) => Some(modo),
            _ => {
                self.mensaje(
                    format!("para {verbo}, elige en MODOS una vía libre vigente"),
                    true,
                );
                None
            }
        }
    }

    /// `a` en MODOS: ACEPTAR LA VÍA LIBRE con los hosts suspendidos de la vía
    /// libre elegida (de `LibreAgentes`) y su aviso. Aceptar es `Ctrl+K` en el
    /// diálogo, con el aviso visto.
    fn abrir_aceptar_libre(&mut self) {
        let Some(modo) = self.via_libre_elegida("aceptar un host suspendido") else {
            return;
        };
        self.abrir_aceptar_libre_de(modo.id, None);
    }

    /// ACEPTAR LA VÍA LIBRE de la vía libre `modo_id` con sus hosts suspendidos
    /// (de `LibreAgentes`) o, con `host`, solo ese (`a` en el panel de agentes de
    /// la pestaña, D-42). Se apila sobre lo que haya (el panel, en la Sesión).
    pub(crate) fn abrir_aceptar_libre_de(&mut self, modo_id: i64, host: Option<i64>) {
        let ahora = crate::modelo::fecha_ahora();
        let Some(modo) = self
            .agentes
            .modos
            .iter()
            .find(|modo| modo.id == modo_id && modo.modo == ModoAgente::Libre)
            .filter(|modo| modo.vigente(&ahora))
            .cloned()
        else {
            self.mensaje("esa vía libre ya no está vigente", true);
            return;
        };
        if !self.servidor_de_agentes_vivo() {
            self.mensaje(
                "sin conexión con el servidor: no se sabe qué hosts están suspendidos",
                true,
            );
            return;
        }
        let hosts: Vec<Suspendido> = self
            .agentes
            .libres_del_modo(modo.id)
            .into_iter()
            .filter(|libre| libre.estado == EstadoLibre::Suspendida)
            .filter(|libre| host.is_none_or(|host_id| libre.host_id == host_id))
            .map(|libre| Suspendido {
                host_id: libre.host_id,
                host: libre.host.clone(),
                avisos: libre.avisos.clone(),
            })
            .collect();
        if hosts.is_empty() {
            self.mensaje("esa vía libre no tiene hosts suspendidos", false);
            return;
        }
        self.desplazamiento_modal = 0;
        self.mostrar_dialogo_servidor(Dialogo::Agentes(Box::new(DialogoAgentes::Aceptar(
            VistaAceptar {
                modo_id: modo.id,
                destinos: texto_de_destinos(&modo.destinos, &self.hosts, &self.grupos),
                hosts,
                elegido: 0,
                visto: false,
            },
        ))));
    }

    /// `Ctrl+K` en ACEPTAR LA VÍA LIBRE: acepta el host que se ve, si su aviso
    /// se ha visto entero (`AceptarLibre`; el servidor recomprueba que siga
    /// suspendido).
    fn aceptar_desde(&mut self, vista: VistaAceptar) {
        if self.disposicion.aviso {
            self.mensaje(
                "la ventana es demasiado pequeña para ver lo que se acepta: amplíala",
                true,
            );
            self.reabrir_dialogo_agentes(DialogoAgentes::Aceptar(vista));
            return;
        }
        if !vista.visto {
            self.mensaje(
                "baja hasta el final (↓): aceptas la vía libre con su aviso a la vista",
                true,
            );
            self.reabrir_dialogo_agentes(DialogoAgentes::Aceptar(vista));
            return;
        }
        if !self.servidor_de_agentes_vivo() {
            self.mensaje(
                "sin conexión con el servidor: no se puede aceptar la vía libre",
                true,
            );
            self.reabrir_dialogo_agentes(DialogoAgentes::Aceptar(vista));
            return;
        }
        let Some(suspendido) = vista.actual().cloned() else {
            return;
        };
        let peticion_id = self.agentes.pedir_libre(PedidoLibre::Aceptar {
            host_id: suspendido.host_id,
            host: suspendido.host.clone(),
        });
        self.servidor.enviar(MensajeCliente::AceptarLibre {
            peticion_id,
            host_id: suspendido.host_id,
        });
        self.mensaje(
            format!("aceptando la vía libre en {}…", suspendido.host),
            false,
        );
    }

    /// `l` en MODOS: abre SUDO RETENIDO del host retenido elegido (Fase 18c).
    fn liberar_retencion_elegida(&mut self) {
        if self.agentes.bloque != BloqueAgentes::Modos {
            self.mensaje("para liberar un sudo retenido, elígelo en MODOS (⇥)", true);
            return;
        }
        let ahora = crate::modelo::fecha_ahora();
        let Some(retencion) = self
            .agentes
            .retencion_actual(&self.hosts, &self.grupos, &ahora)
            .cloned()
        else {
            self.mensaje(
                "elige en MODOS un host con sudo retenido (los de ámbar)",
                true,
            );
            return;
        };
        self.abrir_retencion(retencion.host_id, OrigenRetencion::Vista);
    }

    /// `s` en MODOS: olvida el sudo «hasta que acabe la ventana» de la vía
    /// libre elegida en cada host que lo tiene (`OlvidarSudoLibre`), sin
    /// confirmar: solo quita acceso. La próxima orden con sudo pide permiso.
    fn olvidar_sudo_libre_elegida(&mut self) {
        let Some(modo) = self.via_libre_elegida("olvidar su sudo") else {
            return;
        };
        self.olvidar_sudo_libre_de(modo.id, None);
    }

    /// Olvida el sudo «hasta que acabe la ventana» de la vía libre `modo_id` en
    /// cada host que lo tiene o, con `host`, solo en ese (`s` en el panel de
    /// agentes de la pestaña).
    pub(crate) fn olvidar_sudo_libre_de(&mut self, modo_id: i64, host: Option<i64>) {
        let con_sudo: Vec<(i64, String)> = self
            .agentes
            .libres_del_modo(modo_id)
            .into_iter()
            .filter(|libre| libre.sudo == SudoLibre::Permitido)
            .filter(|libre| host.is_none_or(|host_id| libre.host_id == host_id))
            .map(|libre| (libre.host_id, libre.host.clone()))
            .collect();
        if con_sudo.is_empty() {
            self.mensaje(
                "esa vía libre no tiene sudo «hasta que acabe la ventana»: nada que olvidar",
                false,
            );
            return;
        }
        if !self.servidor_de_agentes_vivo() {
            self.mensaje(
                "sin conexión con el servidor: el sudo de la vía libre se fue con él",
                true,
            );
            return;
        }
        let mut nombres = Vec::new();
        for (host_id, host) in con_sudo {
            let peticion_id = self.agentes.pedir_libre(PedidoLibre::OlvidarSudo {
                host_id,
                host: host.clone(),
            });
            self.servidor.enviar(MensajeCliente::OlvidarSudoLibre {
                peticion_id,
                host_id,
            });
            nombres.push(host);
        }
        self.mensaje(
            format!(
                "olvidando el sudo de la vía libre en {}…",
                nombres.join(", ")
            ),
            false,
        );
    }

    /// `r`: renueva el modo elegido desde ahora, con la duración con la que se
    /// dio (o, si no se sabe, la de `[agentes]`). Renovar fija `caduca_en =
    /// ahora + duración`: no suma. Una vía libre caducada no se renueva: se da
    /// otra (informe §7.12).
    fn renovar_modo_elegido(&mut self) {
        if !self.puede_actuar_sobre_modo("renovar") {
            return;
        }
        let ahora = crate::modelo::fecha_ahora();
        let Some(modo) = self
            .agentes
            .modo_actual(&self.hosts, &self.grupos, &ahora)
            .cloned()
        else {
            self.mensaje("no hay ningún modo que renovar: m da uno", true);
            return;
        };
        if modo.modo == ModoAgente::Libre && !modo.vigente(&ahora) {
            self.mensaje("una vía libre caducada no se renueva: da otra con m", true);
            return;
        }
        let minutos = duracion_elegida(&modo).unwrap_or(match modo.modo {
            ModoAgente::Libre => self.config.agentes.libre_min_efectivo(),
            ModoAgente::Mirar | ModoAgente::ConAprobacion => {
                self.config.agentes.modo_horas_efectivo() * 60
            }
        });
        match self.almacen.renovar_modo_agentes(modo.id, minutos) {
            Ok(true) => {
                let caduca = self
                    .almacen
                    .obtener_modo_agentes(modo.id)
                    .ok()
                    .flatten()
                    .map(|dado| dado.caduca_en)
                    .unwrap_or_default();
                let nombres = texto_de_destinos(&modo.destinos, &self.hosts, &self.grupos);
                self.anotar(
                    crate::registro::MODO_AGENTES_RENOVADO,
                    None,
                    None,
                    &format!("{} · {nombres} · hasta {caduca}", modo.modo.como_texto()),
                    ResultadoRegistro::Ok,
                );
                self.modos_cambiados();
                let acorta = modo.vigente(&ahora)
                    && instante(&caduca)
                        .zip(instante(&modo.caduca_en))
                        .is_some_and(|(nueva, antes)| nueva < antes);
                let hasta = texto_de_fecha(&caduca).unwrap_or_default();
                let mensaje = if acorta {
                    format!(
                        "modo «{}» renovado en {nombres} hasta {hasta}: renovar cuenta desde \
                         ahora y antes duraba más",
                        modo.modo.para_persona()
                    )
                } else {
                    format!(
                        "modo «{}» renovado en {nombres} hasta {hasta}",
                        modo.modo.para_persona()
                    )
                };
                self.recargar_agentes();
                self.mensaje(mensaje, false);
            }
            Ok(false) => {
                self.recargar_agentes();
                self.mensaje(
                    "ese modo ya no se puede renovar: está quitado o es una vía libre caducada \
                     (da otro con m)",
                    true,
                );
            }
            Err(error) => self.mensaje(error.to_string(), true),
        }
    }

    /// `x`: quita el modo elegido, sin confirmar (solo quita acceso) y sin
    /// vuelta atrás: se da otro.
    fn quitar_modo_elegido(&mut self) {
        if !self.puede_actuar_sobre_modo("quitar") {
            return;
        }
        let ahora = crate::modelo::fecha_ahora();
        let Some(modo) = self
            .agentes
            .modo_actual(&self.hosts, &self.grupos, &ahora)
            .cloned()
        else {
            self.mensaje("no hay ningún modo que quitar", true);
            return;
        };
        self.quitar_modo(&modo);
    }

    /// Quita un modo, sin confirmar (solo quita acceso), lo anota, avisa al
    /// servidor y dice en la barra a qué afecta: si era una vía libre vigente,
    /// a qué hosts y que lo que corre termina en su plazo (§4.6). Lo usan `x`
    /// en MODOS y «terminar la vía libre» de la paleta.
    pub(crate) fn quitar_modo(&mut self, modo: &ModoDado) {
        let ahora = crate::modelo::fecha_ahora();
        // Los hosts de la vía libre, antes de que el servidor la cierre y deje
        // de difundirlos.
        let afectados = (modo.modo == ModoAgente::Libre && modo.vigente(&ahora))
            .then(|| self.hosts_de_la_via_libre(modo));
        match self.quitar_y_anotar(modo) {
            Ok(true) => {
                let nombres = texto_de_destinos(&modo.destinos, &self.hosts, &self.grupos);
                self.modos_cambiados();
                self.recargar_agentes();
                let mensaje = match afectados {
                    Some(hosts) => texto_de_via_libre_quitada(&nombres, &hosts),
                    None => format!(
                        "modo «{}» quitado en {nombres}: no vale desde la siguiente petición",
                        modo.modo.para_persona()
                    ),
                };
                self.mensaje(mensaje, false);
            }
            Ok(false) => {
                self.recargar_agentes();
                self.mensaje("ese modo ya estaba quitado", true);
            }
            Err(error) => self.mensaje(error.to_string(), true),
        }
    }

    /// Quita un modo del almacén y, si se quitó, lo anota en REGISTRO
    /// (`modo_agentes_quitado`, por la persona). No avisa al servidor ni relee:
    /// quien quita varios lo hace una vez al final.
    pub(crate) fn quitar_y_anotar(&mut self, modo: &ModoDado) -> anyhow::Result<bool> {
        let quitado = self.almacen.quitar_modo_agentes(modo.id)?;
        if quitado {
            self.anotar(
                crate::registro::MODO_AGENTES_QUITADO,
                None,
                None,
                &texto_de_modo_quitado(
                    modo,
                    &self.hosts,
                    &self.grupos,
                    crate::almacen::agentes::QUITADO_POR_USUARIO,
                ),
                ResultadoRegistro::Ok,
            );
        }
        Ok(quitado)
    }

    /// Los hosts a los que llega una vía libre: los que dice el servidor
    /// (`LibreAgentes`) y, si no ha dicho nada de ella (no se ha abierto en
    /// ninguno todavía, o no hay servidor), los que cubren sus destinos en el
    /// inventario. Por nombre, sin repetir.
    pub(crate) fn hosts_de_la_via_libre(&self, modo: &ModoDado) -> Vec<String> {
        let mut nombres: Vec<String> = Vec::new();
        for libre in self.agentes.libres_del_modo(modo.id) {
            if !nombres.contains(&libre.host) {
                nombres.push(libre.host.clone());
            }
        }
        if nombres.is_empty() {
            nombres = self
                .hosts
                .iter()
                .filter(|host| {
                    crate::agentes::modos::es_visible(host)
                        && crate::agentes::modos::cubre(modo, host)
                })
                .map(|host| limpiar(&host.nombre))
                .collect();
        }
        nombres
    }

    /// `r` y `x` actúan sobre el modo elegido: solo desde MODOS, donde se ve
    /// cuál es.
    fn puede_actuar_sobre_modo(&mut self, verbo: &str) -> bool {
        if self.agentes.bloque == BloqueAgentes::Modos {
            return true;
        }
        self.mensaje(format!("para {verbo} un modo elígelo en MODOS (⇥)"), true);
        false
    }

    // --------------------------------------------- configurar y la clave

    /// `c` (también la paleta): CONFIGURAR UN AGENTE. Si el equipo no tiene
    /// clave, la crea en ese momento (`agentes.clave`, 600, y su hash) y lo
    /// anota con el prefijo. Si no se puede crear, lo dice y no abre nada.
    pub(crate) fn abrir_configurar_agente(&mut self) {
        let creada = match clave::asegurar(&self.almacen, &self.rutas, self.agentes.generador) {
            Ok(creada) => creada,
            Err(error) => {
                self.clave_no_escrita(&error, "crear");
                return;
            }
        };
        if let Some(escrita) = &creada {
            let (tipo, detalle) = escrita.para_registro();
            self.anotar(tipo, None, None, &detalle, ResultadoRegistro::Ok);
        }
        self.recargar_agentes();
        let Some(guardada) = self.agentes.clave.clone() else {
            self.mensaje(
                "la clave de agentes no se puede leer de la base: R la rehace",
                true,
            );
            return;
        };
        let fichero = self.agentes.fichero.clone().unwrap_or(EstadoFichero::Falta);
        self.desplazamiento_modal = 0;
        self.dialogo = Some(Dialogo::Agentes(Box::new(DialogoAgentes::Configurar(
            FormularioConfigurar::nuevo(&guardada.clave_prefijo, fichero),
        ))));
        if let Some(escrita) = creada {
            self.mensaje(
                format!(
                    "clave de agentes creada ({}): la usan todos tus agentes",
                    escrita.prefijo
                ),
                false,
            );
        }
    }

    /// El bloque de configuración del cliente elegido, tal como se copia. Lo
    /// arma `config_claude` (el mismo de `magi agentes config`); solo el de
    /// Claude Code en macOS lleva la clave y la lee de `agentes.clave`.
    #[doc(hidden)]
    pub fn bloque_de_configuracion(
        &self,
        formulario: &FormularioConfigurar,
    ) -> Result<zeroize::Zeroizing<String>, String> {
        config_claude::bloque(formulario.para, &formulario.nombre_efectivo(), &self.rutas)
            .map_err(|motivo| format!("{}: R rehace la clave", motivo.texto()))
    }

    /// `c` (o `↵`) en CONFIGURAR UN AGENTE: copia el bloque por la única vía
    /// de copiar. El texto copiado se borra de la memoria al terminar.
    fn copiar_bloque_de_agente(&mut self, formulario: &mut FormularioConfigurar) {
        match self.bloque_de_configuracion(formulario) {
            Ok(mut texto) => {
                formulario.error = None;
                let que = match formulario.para {
                    ClienteBloque::Claude => {
                        format!(
                            "bloque de Claude Code para «{}»",
                            formulario.nombre_efectivo()
                        )
                    }
                    ClienteBloque::Generico => format!(
                        "bloque genérico (mcpServers) para «{}»",
                        formulario.nombre_efectivo()
                    ),
                };
                // Se saca del `Zeroizing` sin copiarlo: `copiar` lo vuelve a
                // envolver y lo borra al terminar (en macOS lleva la clave).
                self.copiar(std::mem::take(&mut *texto), ParaQue::Texto(que));
            }
            Err(motivo) => formulario.error = Some(motivo),
        }
    }

    /// `R`: pide confirmación antes de rehacer la clave del equipo.
    fn preguntar_rehacer_clave(&mut self) {
        let Some(guardada) = self.agentes.clave.as_ref() else {
            self.mensaje(
                "no hay clave de agentes: c la crea al configurar un agente",
                true,
            );
            return;
        };
        let prefijo = guardada.clave_prefijo.clone();
        self.dialogo = Some(Dialogo::Confirmar {
            titulo: "REHACER LA CLAVE".to_string(),
            lineas: vec![
                format!("¿Rehacer la clave de agentes ({prefijo}…)?"),
                "La anterior deja de valer al momento para todos los agentes. magi mcp lee \
                 la nueva solo; lo que tenga la clave copiada fallará en su siguiente llamada."
                    .to_string(),
            ],
            peligro: true,
            accion: AccionDialogo::Agentes(AccionAgentes::RehacerClave),
        });
    }

    /// Lo que ejecuta `Dialogo::Confirmar` de la vista.
    pub(crate) fn ejecutar_accion_agentes(&mut self, accion: AccionAgentes) {
        match accion {
            AccionAgentes::RehacerClave => self.rehacer_clave(),
        }
    }

    fn rehacer_clave(&mut self) {
        match clave::rehacer(&self.almacen, &self.rutas, self.agentes.generador) {
            Ok(escrita) => {
                let (tipo, detalle) = escrita.para_registro();
                self.anotar(tipo, None, None, &detalle, ResultadoRegistro::Ok);
                self.recargar_agentes();
                self.mensaje(
                    format!(
                        "clave de agentes rehecha ({}): la anterior ya no vale",
                        escrita.prefijo
                    ),
                    false,
                );
            }
            Err(error) => self.clave_no_escrita(&error, "rehacer"),
        }
    }

    /// `c` o `R` no pudieron crear o rehacer la clave. Si la transacción de
    /// CLAVE_AGENTES se confirmó pero `agentes.clave` no se pudo colocar ni
    /// volver atrás (`ClaveSinColocar`), la clave sí cambió en MAGI: se anota
    /// (con el error y el motivo, que no lleva la clave), se relee para que se
    /// vea el prefijo nuevo y el aviso rojo del fichero, y se dice qué pasa y
    /// que `R` lo arregla. Cualquier otro error no cambió nada.
    fn clave_no_escrita(&mut self, error: &anyhow::Error, verbo: &str) {
        let Some(sin_colocar) = error.downcast_ref::<clave::ClaveSinColocar>() else {
            self.mensaje(
                format!(
                    "no se pudo {verbo} la clave de agentes: {}",
                    texto_de_fuera(&format!("{error:#}"))
                ),
                true,
            );
            return;
        };
        let (tipo, detalle) = sin_colocar.escrita.para_registro();
        let motivo = texto_de_fuera(&sin_colocar.motivo);
        self.anotar(
            tipo,
            None,
            None,
            &format!("{detalle} · no se pudo colocar agentes.clave: {motivo}"),
            ResultadoRegistro::Error,
        );
        self.recargar_agentes();
        let efecto = match sin_colocar.escrita.cambio {
            CambioClave::Cambiada => "la anterior ya no vale para ningún agente",
            CambioClave::Creada => "ningún agente puede usarla todavía",
        };
        self.mensaje(
            format!(
                "la clave de agentes cambió en MAGI ({}), pero no se pudo colocar \
                 agentes.clave: {motivo} · {efecto}: R lo arregla",
                texto_de_fuera(&sin_colocar.escrita.prefijo)
            ),
            true,
        );
    }

    // ---------------------------------------------------------- X: cortar

    /// `X`: lo corta todo, sin confirmar (D482). Quita los modos vigentes aquí
    /// y manda al servidor que corte lo pendiente y lo que corre; con el
    /// servidor caído, los modos se quitan igual y no hay nada que cortar. Es
    /// el freno de emergencia: se intenta todo aunque algo falle.
    fn cortar_todo_agentes(&mut self) {
        // El resultado se conserva: si los modos no se pudieron quitar, el
        // agente sigue con acceso y nada de lo que se diga después puede
        // parecer que el corte salió bien.
        let quitados: Result<CorteModos, String> = self
            .almacen
            .cortar_modos_agentes()
            .map_err(|error| texto_de_fuera(&error.to_string()));
        // Cada modo quitado, con sus destinos y «corte», en cuanto está quitado
        // (informe §3): `agentes_cortados` solo dice cuántos.
        if let Ok(corte) = &quitados {
            for modo in &corte.quitados {
                self.anotar(
                    crate::registro::MODO_AGENTES_QUITADO,
                    None,
                    None,
                    &texto_de_modo_quitado(
                        modo,
                        &self.hosts,
                        &self.grupos,
                        crate::almacen::agentes::QUITADO_POR_CORTE,
                    ),
                    ResultadoRegistro::Ok,
                );
            }
        }
        self.recargar_agentes();
        if !self.servidor_de_agentes_vivo() {
            match quitados {
                Ok(corte) => {
                    self.anotar(
                        crate::registro::AGENTES_CORTADOS,
                        None,
                        None,
                        &format!(
                            "{} · sin conexión con el servidor",
                            texto_de_quitados(&corte)
                        ),
                        ResultadoRegistro::Ok,
                    );
                    self.mensaje(
                        format!(
                            "Cortado: {} · sin conexión con el servidor: no hay nada pendiente \
                             que cortar",
                            texto_de_modos(&corte)
                        ),
                        false,
                    );
                }
                Err(motivo) => {
                    self.anotar(
                        crate::registro::AGENTES_CORTADOS,
                        None,
                        None,
                        &format!(
                            "no se pudieron quitar los modos: {motivo} · sin conexión con el \
                             servidor"
                        ),
                        ResultadoRegistro::Error,
                    );
                    self.mensaje(
                        format!(
                            "NO se quitaron los modos: {motivo} · sin conexión con el servidor: \
                             no hay nada pendiente que cortar"
                        ),
                        true,
                    );
                }
            }
            return;
        }
        let peticion_id = self.agentes.nueva_peticion();
        if self.agentes.cortes.len() >= TOPE_EN_VUELO {
            self.agentes.cortes.clear();
        }
        let aviso = match &quitados {
            // El error no se pisa con «cortando…»: se queda en rojo hasta que
            // conteste el servidor, y entonces se repite con lo que cortó.
            Err(motivo) => Some(format!(
                "NO se quitaron los modos: {motivo} · cortando lo pendiente…"
            )),
            Ok(_) => None,
        };
        let algo_quitado = matches!(&quitados, Ok(corte) if corte.modos > 0);
        self.agentes.cortes.insert(peticion_id, quitados);
        self.servidor
            .enviar(MensajeCliente::CortarAgentes { peticion_id });
        if algo_quitado {
            self.servidor.enviar(MensajeCliente::ModosCambiados);
        }
        match aviso {
            Some(aviso) => self.mensaje(aviso, true),
            None => self.mensaje("cortando…", false),
        }
    }

    // ------------------------------------------ lo que vio el agente

    /// `↵` en ACTIVIDAD: pide al servidor lo que vio el agente.
    fn pedir_salida_agente(&mut self) {
        let Some(fila) = self.agentes.actividad_actual().cloned() else {
            return;
        };
        self.pedir_salida_de(&fila);
    }

    /// Pide al servidor lo que vio el agente en una fila de la actividad (`↵`
    /// en ACTIVIDAD y en ÚLTIMO del panel de agentes de la pestaña). LO QUE VIO
    /// EL AGENTE se apila al llegar sobre lo que haya (el panel, en la Sesión).
    pub(crate) fn pedir_salida_de(&mut self, fila: &InfoActividadAgente) {
        if !self.servidor_de_agentes_vivo() {
            self.mensaje(
                "sin conexión con el servidor: lo que vio el agente solo está en su memoria",
                true,
            );
            return;
        }
        if fila.estado == EstadoPeticion::Pendiente {
            self.mensaje(
                "todavía no hay salida: espera tu aprobación (↵ en PETICIONES)",
                true,
            );
            return;
        }
        let peticion_id = self.agentes.nueva_peticion();
        if self.agentes.salidas.len() >= TOPE_EN_VUELO {
            self.agentes.salidas.clear();
        }
        self.agentes.salidas.insert(
            peticion_id,
            SalidaPedida {
                peticion: fila.id,
                cabecera: format!("{} · {} · {}", fila.agente, fila.host, fila.herramienta),
                objetivo: fila.objetivo.clone(),
                en_curso: fila.estado == EstadoPeticion::EnCurso,
            },
        );
        self.servidor.enviar(MensajeCliente::PedirSalidaAgente {
            peticion_id,
            peticion: fila.id,
        });
    }

    // ------------------------------------------------------- los diálogos

    /// Una tecla en un diálogo de la vista. El diálogo llega sacado de
    /// `self.dialogo`: si sigue abierto, se vuelve a dejar ahí.
    pub(crate) fn tecla_dialogo_agentes(&mut self, dialogo: DialogoAgentes, tecla: KeyEvent) {
        match dialogo {
            DialogoAgentes::Modo(mut formulario) => match formulario.manejar(&tecla) {
                AccionModo::Nada => self.reabrir_dialogo_agentes(DialogoAgentes::Modo(formulario)),
                AccionModo::Cancelar => {}
                AccionModo::Dar => self.dar_modo_desde(formulario),
                AccionModo::Preparar => self.preparar_libre_desde(formulario),
                AccionModo::Abrir => self.abrir_libre_desde(formulario),
                AccionModo::QuitarPropio => self.quitar_modo_propio_desde(formulario),
            },
            DialogoAgentes::Aceptar(mut vista) => {
                let antes = vista.elegido;
                match vista.manejar(&tecla) {
                    AccionAceptar::Nada => {
                        // Otro host: su aviso se lee desde arriba.
                        if vista.elegido != antes {
                            self.desplazamiento_modal = 0;
                        }
                        self.reabrir_dialogo_agentes(DialogoAgentes::Aceptar(vista));
                    }
                    AccionAceptar::Cerrar => {}
                    AccionAceptar::Aceptar => self.aceptar_desde(vista),
                }
            }
            DialogoAgentes::Configurar(mut formulario) => match formulario.manejar(&tecla) {
                AccionConfigurar::Nada => {
                    self.reabrir_dialogo_agentes(DialogoAgentes::Configurar(formulario));
                }
                AccionConfigurar::Cerrar => {}
                AccionConfigurar::Copiar => {
                    // Se deja abierto antes de copiar: el aviso de la copia
                    // (en Termux, al rato) no debe cerrarlo.
                    self.copiar_bloque_de_agente(&mut formulario);
                    self.reabrir_dialogo_agentes(DialogoAgentes::Configurar(formulario));
                }
            },
            DialogoAgentes::Salida(vista) => match tecla.code {
                KeyCode::Esc | KeyCode::Char('q') | KeyCode::Enter => {}
                _ => self.reabrir_dialogo_agentes(DialogoAgentes::Salida(vista)),
            },
            DialogoAgentes::Fin(vista) => self.tecla_fin_libre(vista, tecla),
        }
    }

    pub(crate) fn reabrir_dialogo_agentes(&mut self, dialogo: DialogoAgentes) {
        self.dialogo = Some(Dialogo::Agentes(Box::new(dialogo)));
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn pulsacion(codigo: KeyCode) -> KeyEvent {
        KeyEvent::new(codigo, KeyModifiers::NONE)
    }

    /// La guarda de teclas con un reloj inyectado: sin guarda no traga nada;
    /// armada, traga lo de escribir durante `GUARDA_TRAS_CIERRE`, se renueva con
    /// cada pulsación tragada (hasta el tope) y se desarma al vencer.
    #[test]
    fn la_guarda_traga_lo_de_escribir_un_rato_y_se_renueva_hasta_el_tope() {
        let t0 = Instant::now();
        let mut guarda = GuardaDeTeclas::default();
        assert!(!guarda.traga(&pulsacion(KeyCode::Char('X')), t0));
        assert!(!guarda.activa(t0));

        guarda.armar(t0);
        assert!(guarda.activa(t0));
        let poco = Duration::from_millis(1);
        // Lo de escribir se traga; las flechas, las teclas de función y todo lo
        // que lleva `Ctrl` no.
        for tecla in [
            KeyCode::Char('X'),
            KeyCode::Char('q'),
            KeyCode::Enter,
            KeyCode::Esc,
            KeyCode::Backspace,
            KeyCode::Tab,
        ] {
            assert!(guarda.traga(&pulsacion(tecla), t0 + poco), "{tecla:?}");
        }
        for tecla in [KeyCode::Up, KeyCode::Down, KeyCode::PageUp, KeyCode::F(2)] {
            assert!(!guarda.traga(&pulsacion(tecla), t0 + poco), "{tecla:?}");
        }
        let con_control = KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL);
        assert!(!guarda.traga(&con_control, t0 + poco));

        // Cada pulsación tragada renueva el plazo: quien sigue escribiendo una
        // contraseña largo rato no la ve convertida en atajos...
        let mut ahora = t0;
        for _ in 0..5 {
            ahora += GUARDA_TRAS_CIERRE - Duration::from_millis(100);
            assert!(guarda.traga(&pulsacion(KeyCode::Char('a')), ahora));
        }
        // ...pero la guarda tiene tope desde que se armó.
        let mut ahora = t0;
        let mut tragadas = 0;
        while guarda.traga(&pulsacion(KeyCode::Char('a')), ahora) {
            ahora += GUARDA_TRAS_CIERRE - Duration::from_millis(100);
            tragadas += 1;
            assert!(tragadas < 1000, "la guarda no tiene tope");
        }
        assert!(
            ahora - t0 <= GUARDA_TOPE + GUARDA_TRAS_CIERRE,
            "{:?}",
            ahora - t0
        );
        // Vencida, se desarma y deja pasar.
        assert!(guarda.hasta.is_none());
        assert!(!guarda.traga(&pulsacion(KeyCode::Char('X')), ahora));

        // Armarla otra vez cuenta desde cero; el pegado se traga igual.
        let t1 = ahora;
        guarda.armar(t1);
        assert!(guarda.traga_pegado(t1 + poco));
        assert!(!guarda.traga_pegado(t1 + GUARDA_TOPE + GUARDA_TRAS_CIERRE));
        assert!(!guarda.activa(t1 + GUARDA_TOPE + GUARDA_TRAS_CIERRE));
    }

    #[test]
    fn sin_pulsar_nada_la_guarda_vence_en_su_plazo() {
        let t0 = Instant::now();
        let mut guarda = GuardaDeTeclas::default();
        guarda.armar(t0);
        assert!(guarda.activa(t0 + GUARDA_TRAS_CIERRE - Duration::from_millis(1)));
        assert!(!guarda.activa(t0 + GUARDA_TRAS_CIERRE));
        assert!(!guarda.traga(&pulsacion(KeyCode::Char('x')), t0 + GUARDA_TRAS_CIERRE));
    }

    #[test]
    fn el_cursor_sigue_a_su_identidad_y_cae_en_una_vecina() {
        let mut cursor: Cursor<u64> = Cursor::default();
        let ids = [10, 20, 30, 40];
        cursor.reanclar(&ids);
        assert_eq!(cursor.id, Some(10));
        cursor.mover(&ids, 2);
        assert_eq!(cursor.id, Some(30));
        // Llega una lista con una fila nueva arriba: sigue siendo la 30.
        let nueva = [5, 10, 20, 30, 40];
        assert_eq!(cursor.posicion(&nueva), 3);
        cursor.reanclar(&nueva);
        assert_eq!((cursor.id, cursor.indice), (Some(30), 3));
        // Desaparece: cae en la que ocupaba su sitio, acotada.
        let corta = [5, 10];
        assert_eq!(cursor.posicion(&corta), 1);
        cursor.reanclar(&corta);
        assert_eq!(cursor.id, Some(10));
        // Sin filas no hay elección.
        cursor.reanclar(&[]);
        assert_eq!(cursor.id, None);
        assert_eq!(cursor.posicion(&[]), 0);
    }

    #[test]
    fn mover_el_cursor_se_acota_a_la_lista() {
        let mut cursor: Cursor<i64> = Cursor::default();
        let ids = [1, 2, 3];
        cursor.mover(&ids, isize::MAX / 2);
        assert_eq!(cursor.id, Some(3));
        cursor.mover(&ids, isize::MIN / 2);
        assert_eq!(cursor.id, Some(1));
        cursor.mover(&[], 1);
        assert_eq!(cursor.id, None);
        cursor.elegir(2, &ids);
        assert_eq!((cursor.id, cursor.indice), (Some(2), 1));
        // Elegir lo que no está no cambia nada.
        cursor.elegir(99, &ids);
        assert_eq!(cursor.id, Some(2));
    }

    #[test]
    fn limpiar_cambia_los_controles_y_las_marcas_de_direccion() {
        assert_eq!(limpiar("web-01"), "web-01");
        assert_eq!(limpiar("a\tb"), "a b");
        assert_eq!(limpiar("a\u{1b}[2Jb"), "a\u{fffd}[2Jb");
        assert_eq!(limpiar("a\u{9b}b"), "a\u{fffd}b");
        assert_eq!(limpiar("ab\u{202e}cd"), "ab\u{fffd}cd");
        assert_eq!(limpiar("a\u{200b}b"), "a\u{fffd}b");
        assert_eq!(limpiar("a\nb"), "a\u{fffd}b");
        assert_eq!(limpiar("ñandú · ✓"), "ñandú · ✓");
    }

    #[test]
    fn limpiar_y_el_dialogo_de_aprobacion_comparten_la_lista_de_marcas() {
        // Una por familia: lo que antes solo neutralizaba una de las dos.
        for marca in [
            '\u{ad}',
            '\u{34f}',
            '\u{2060}',
            '\u{2064}',
            '\u{206a}',
            '\u{206f}',
            '\u{2800}',
            '\u{3164}',
            '\u{ffa0}',
            '\u{fe00}',
            '\u{fe0f}',
            '\u{fff9}',
            '\u{fffb}',
            '\u{e0000}',
            '\u{e0041}',
            '\u{e007f}',
            '\u{e0100}',
            '\u{e01ef}',
        ] {
            let texto = format!("a{marca}b");
            assert_eq!(limpiar(&texto), "a\u{fffd}b", "U+{:04X}", u32::from(marca));
            assert_eq!(
                crate::ui::agentes_aprobacion::sanear_linea(&texto, false),
                "a\u{fffd}b",
                "U+{:04X}",
                u32::from(marca)
            );
        }
    }

    #[test]
    fn los_textos_del_servidor_se_acotan() {
        let enorme = "x".repeat(10 * TOPE_TEXTO);
        assert_eq!(texto_de_fuera(&enorme).chars().count(), TOPE_TEXTO);
    }

    #[test]
    fn el_filtro_pide_todas_las_palabras_sin_distinguir_mayusculas() {
        assert!(casa("", &["lo que sea"]));
        assert!(casa("  ", &["lo que sea"]));
        assert!(casa(
            "WEB nginx",
            &["claude", "web-01", "systemctl restart nginx"]
        ));
        assert!(!casa("web db", &["claude", "web-01"]));
    }

    #[test]
    fn el_texto_del_corte_dice_lo_que_se_corto() {
        assert_eq!(
            texto_del_corte(
                &CorteModos {
                    modos: 2,
                    libres: 1,
                    ..Default::default()
                },
                1,
                1
            ),
            "Cortado: 2 modos (1 vía libre), 1 pendiente, 1 en curso"
        );
        assert_eq!(
            texto_del_corte(
                &CorteModos {
                    modos: 1,
                    libres: 0,
                    ..Default::default()
                },
                2,
                0
            ),
            "Cortado: 1 modo, 2 pendientes, 0 en curso"
        );
        assert_eq!(
            texto_del_corte(
                &CorteModos {
                    modos: 3,
                    libres: 2,
                    ..Default::default()
                },
                0,
                0
            ),
            "Cortado: 3 modos (2 vías libres), 0 pendientes, 0 en curso"
        );
        assert_eq!(
            texto_del_corte_sin_modos("disco lleno", 1, 2),
            "NO se quitaron los modos: disco lleno · cortado: 1 pendiente, 2 en curso"
        );
    }

    #[test]
    fn la_fecha_de_un_modo_se_lee_corta_y_sin_fecha_no_afirma_nada() {
        assert_eq!(texto_de_fecha("no es una fecha"), None);
        assert_eq!(texto_de_fecha(""), None);
        let ahora = chrono::Local::now()
            .format("%Y-%m-%dT%H:%M:%S%:z")
            .to_string();
        let hoy = texto_de_fecha(&ahora).unwrap();
        assert_eq!(hoy.len(), 5, "hoy solo lleva la hora: {hoy}");
        let lejos = texto_de_fecha("2099-01-02T10:00:00+00:00").unwrap();
        assert!(lejos.len() > 5, "otro día lleva la fecha: {lejos}");
    }

    fn modo_dado(modo: ModoAgente, desde: &str, renovado: Option<&str>, hasta: &str) -> ModoDado {
        ModoDado {
            id: 1,
            modo,
            creado_en: desde.to_string(),
            caduca_en: hasta.to_string(),
            renovado_en: renovado.map(str::to_string),
            quitado_en: None,
            quitado_por: None,
            destinos: vec![DestinoModo::Todos],
        }
    }

    #[test]
    fn la_duracion_elegida_sale_de_las_fechas_del_modo() {
        let dado = modo_dado(
            ModoAgente::ConAprobacion,
            "2026-12-19T10:00:00+01:00",
            None,
            "2026-12-20T10:00:00+01:00",
        );
        assert_eq!(duracion_elegida(&dado), Some(24 * 60));
        // Renovado: cuenta desde la última renovación.
        let renovado = modo_dado(
            ModoAgente::Mirar,
            "2026-12-18T10:00:00+01:00",
            Some("2026-12-19T09:00:00+01:00"),
            "2026-12-19T10:00:00+01:00",
        );
        assert_eq!(duracion_elegida(&renovado), Some(60));
        let libre = modo_dado(
            ModoAgente::Libre,
            "2026-12-19T10:00:00+01:00",
            None,
            "2026-12-19T10:15:00+01:00",
        );
        assert_eq!(duracion_elegida(&libre), Some(15));
        // Lo que el modo no admite, o unas fechas rotas, no dan duración.
        let rara = modo_dado(
            ModoAgente::Libre,
            "2026-12-19T10:00:00+01:00",
            None,
            "2026-12-19T10:20:00+01:00",
        );
        assert_eq!(duracion_elegida(&rara), None);
        let rota = modo_dado(ModoAgente::Mirar, "ayer", None, "mañana");
        assert_eq!(duracion_elegida(&rota), None);
    }

    #[test]
    fn los_destinos_se_nombran_con_el_inventario_de_ahora() {
        let mut web = crate::modelo::host_de_prueba();
        web.id = 7;
        web.nombre = "web\u{1b}-01".to_string();
        let grupo = Grupo {
            id: 3,
            nombre: "produccion".to_string(),
            orden: 0,
            plegado: false,
            creado_en: String::new(),
        };
        let destinos = [
            DestinoModo::Host(7),
            DestinoModo::Grupo(3),
            DestinoModo::Etiqueta("staging".to_string()),
            DestinoModo::Host(99),
            DestinoModo::Todos,
        ];
        assert_eq!(
            texto_de_destinos(&destinos, &[web], &[grupo]),
            "web\u{fffd}-01, grupo produccion, etiqueta staging, host #99, todos los hosts"
        );
        assert_eq!(texto_de_destinos(&[], &[], &[]), "sin destinos");
    }

    #[test]
    fn los_bloques_giran_en_los_dos_sentidos() {
        let mut bloque = BloqueAgentes::Peticiones;
        for _ in 0..4 {
            bloque = bloque.siguiente();
        }
        assert_eq!(bloque, BloqueAgentes::Peticiones);
        assert_eq!(bloque.anterior(), BloqueAgentes::Actividad);
        assert_eq!(BloqueAgentes::Conectados.indice(), 2);
    }

    #[test]
    fn los_ids_de_la_vista_estan_en_el_rango_de_los_agentes_y_no_se_repiten() {
        let mut estado = EstadoAgentes::default();
        let a = estado.nueva_peticion();
        let b = estado.nueva_peticion();
        assert!(a >= RANGO_AGENTES && b == a + 1);
        assert!(!estado.es_de_la_vista(a));
    }

    fn peticion_de_prueba() -> InfoPeticionAgente {
        InfoPeticionAgente {
            id: RANGO_AGENTES + 1,
            agente: "claude".to_string(),
            host_id: 1,
            host: "web-01".to_string(),
            herramienta: "ejecutar".to_string(),
            modo: ModoAgente::ConAprobacion.como_texto().to_string(),
            resumen: "df -h".to_string(),
            creada_epoca: 0,
            caduca_epoca: 600,
            delibera: false,
            sudo: crate::agentes::peticiones::NecesidadSudo::No,
            estado: EstadoPeticion::Pendiente,
            libre: false,
            sudo_libre: false,
            aviso_arranque: None,
        }
    }

    #[test]
    fn la_peticion_que_llega_se_sanea_sin_tocar_lo_demas() {
        let info = InfoPeticionAgente {
            agente: "cla\u{1b}ude".to_string(),
            host_id: 7,
            resumen: "rm -rf /\u{7}".to_string(),
            delibera: true,
            sudo: crate::agentes::peticiones::NecesidadSudo::ConClave,
            ..peticion_de_prueba()
        };
        let limpia = peticion_de_fuera(&info);
        assert_eq!(limpia.agente, "cla\u{fffd}ude");
        assert_eq!(limpia.resumen, "rm -rf /\u{fffd}");
        assert_eq!(
            (limpia.id, limpia.host_id, limpia.delibera),
            (info.id, 7, true)
        );
        assert_eq!(limpia.sudo, info.sudo);
    }

    #[test]
    fn el_conectado_que_llega_se_sanea() {
        let info = InfoAgenteConectado {
            puerta_id: 3,
            nombre: "claude\u{202e}".to_string(),
            cliente: crate::agentes::protocolo::ClientePuerta::Mcp,
            pid: Some(4242),
            desde_epoca: 10,
            ultima_llamada_epoca: Some(20),
            peticiones_vivas: 1,
        };
        let limpio = conectado_de_fuera(&info);
        assert_eq!(limpio.nombre, "claude\u{fffd}");
        assert_eq!((limpio.puerta_id, limpio.pid), (3, Some(4242)));
    }

    #[test]
    fn las_pendientes_no_incluyen_las_que_ya_corren() {
        let mut estado = EstadoAgentes::default();
        let base = peticion_de_prueba();
        let mut en_curso = base.clone();
        en_curso.id += 1;
        en_curso.estado = EstadoPeticion::EnCurso;
        estado.peticiones = vec![base, en_curso];
        assert_eq!(estado.pendientes().len(), 1);
        assert_eq!(estado.peticiones_visibles().len(), 1);
    }

    #[test]
    fn los_modos_salen_vigentes_primero_del_mayor_al_menor() {
        let mut estado = EstadoAgentes::default();
        let ahora = "2026-12-19T12:00:00+00:00";
        let mut mirar = modo_dado(
            ModoAgente::Mirar,
            "2026-12-19T10:00:00+00:00",
            None,
            "2026-12-19T18:00:00+00:00",
        );
        mirar.id = 1;
        let mut caducado = modo_dado(
            ModoAgente::Libre,
            "2026-12-19T10:00:00+00:00",
            None,
            "2026-12-19T11:00:00+00:00",
        );
        caducado.id = 2;
        let mut aprobacion = modo_dado(
            ModoAgente::ConAprobacion,
            "2026-12-19T10:00:00+00:00",
            None,
            "2026-12-19T20:00:00+00:00",
        );
        aprobacion.id = 3;
        let mut quitado = aprobacion.clone();
        quitado.id = 4;
        quitado.quitado_en = Some(ahora.to_string());
        estado.modos = vec![mirar, caducado, aprobacion, quitado];
        let ids: Vec<i64> = estado
            .modos_visibles(&[], &[], ahora)
            .iter()
            .map(|m| m.id)
            .collect();
        assert_eq!(ids, vec![3, 1, 2], "el quitado no sale");
        assert_eq!(estado.modos_vigentes(ahora), 2);
        // El filtro mira el modo y los destinos.
        estado.filtros[BloqueAgentes::Modos.indice()] = "aprobación".to_string();
        let ids: Vec<i64> = estado
            .modos_visibles(&[], &[], ahora)
            .iter()
            .map(|m| m.id)
            .collect();
        assert_eq!(ids, vec![3]);
        estado.filtros[BloqueAgentes::Modos.indice()] = "todos".to_string();
        assert_eq!(estado.modos_visibles(&[], &[], ahora).len(), 3);
    }

    // ------------------------------------------- la clave que no se colocó

    /// Una clave de ejemplo (sin ningún valor real) distinta en cada llamada.
    fn generar_de_prueba() -> Result<claves::ClaveGenerada, String> {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static CONTADOR: AtomicUsize = AtomicUsize::new(1);
        let n = CONTADOR.fetch_add(1, Ordering::Relaxed);
        // El contador va delante: el prefijo (12 caracteres) cambia con él.
        let clave = ["magi_ag_", &format!("{n:04}"), "UNIDAD", &"0".repeat(33)].concat();
        Ok(claves::ClaveGenerada {
            hash: claves::hash_de(&clave),
            prefijo: clave.chars().take(12).collect(),
            clave: zeroize::Zeroizing::new(clave),
        })
    }

    /// Una ventana de prueba (sin servidor real) con la clave creada: su fila
    /// y su fichero.
    fn ventana_con_clave() -> (App, tempfile::TempDir) {
        let temporal = tempfile::Builder::new()
            .prefix("magiagu")
            .tempdir()
            .expect("directorio temporal");
        let raiz = temporal.path().to_path_buf();
        let rutas = crate::config::Rutas {
            datos: raiz.join("datos"),
            config: raiz.join("config"),
            estado: raiz.join("estado"),
            hogar: raiz.join("hogar"),
            runtime: raiz.join("runtime"),
        };
        std::fs::create_dir_all(&rutas.datos).expect("datos");
        let almacen = crate::almacen::abrir(&rutas.base_datos()).expect("almacén");
        let (mut app, _) = App::de_prueba(
            rutas,
            crate::config::Config::default(),
            crate::tema::Tema::respaldo(),
            almacen,
        )
        .expect("app");
        app.agentes.generador = generar_de_prueba;
        clave::asegurar(&app.almacen, &app.rutas, generar_de_prueba)
            .expect("clave")
            .expect("no había clave");
        app.recargar_agentes();
        (app, temporal)
    }

    fn filas_de_registro(app: &App, tipo: &str) -> Vec<crate::modelo::EntradaRegistro> {
        crate::almacen::registro::listar_todas(app.almacen.conexion(), None)
            .expect("registro")
            .into_iter()
            .filter(|entrada| entrada.tipo == tipo)
            .collect()
    }

    /// Regresión (revisión del Sprint 1, clave[1]): si `R` (o `c`) confirma la
    /// transacción de CLAVE_AGENTES pero no puede colocar `agentes.clave` ni
    /// volver a la fila anterior, la clave sí cambió en MAGI, y la ventana no lo
    /// anotaba, seguía con el prefijo viejo y decía que no se pudo. Ahora lo
    /// anota como error con el motivo, relee (prefijo nuevo y aviso rojo del
    /// fichero) y dice que la anterior ya no vale y que `R` lo arregla. El
    /// error se arma a mano: `escribir` solo lo da si tampoco puede volver
    /// atrás.
    #[test]
    fn una_clave_que_cambio_sin_su_fichero_se_anota_como_error_y_se_relee() {
        let (mut app, _temporal) = ventana_con_clave();
        let vieja = app.agentes.clave.clone().expect("clave").clave_prefijo;
        // Lo que dejó la transacción: otra clave en la fila; el fichero, la vieja.
        let nueva = generar_de_prueba().unwrap();
        app.almacen
            .fijar_clave_agentes(&nueva.hash, &nueva.prefijo)
            .unwrap();
        let error = anyhow::Error::new(clave::ClaveSinColocar {
            escrita: clave::ClaveEscrita {
                prefijo: nueva.prefijo.clone(),
                cambio: CambioClave::Cambiada,
            },
            motivo: "rename de agentes.clave: Is a directory (os error 21)".to_string(),
        })
        .context("no se pudo rehacer la clave de agentes");
        app.clave_no_escrita(&error, "rehacer");

        let filas = filas_de_registro(&app, crate::registro::CLAVE_AGENTES_CAMBIADA);
        assert_eq!(filas.len(), 1);
        assert_eq!(filas[0].resultado, ResultadoRegistro::Error);
        assert!(
            filas[0].detalle.contains(&nueva.prefijo),
            "{}",
            filas[0].detalle
        );
        assert!(
            filas[0].detalle.contains("Is a directory"),
            "{}",
            filas[0].detalle
        );
        assert!(!filas[0].detalle.contains(nueva.clave.as_str()));
        // Releída: el prefijo nuevo y el fichero que no coincide.
        assert_eq!(
            app.agentes.clave.as_ref().map(|c| c.clave_prefijo.clone()),
            Some(nueva.prefijo.clone())
        );
        assert_ne!(nueva.prefijo, vieja);
        assert_eq!(app.agentes.fichero, Some(EstadoFichero::NoCoincide));
        let mensaje = app.mensaje.as_ref().expect("mensaje");
        assert!(mensaje.error);
        assert!(
            mensaje.texto.contains("la anterior ya no vale"),
            "{}",
            mensaje.texto
        );
        assert!(mensaje.texto.contains("R lo arregla"), "{}", mensaje.texto);

        // Al crearla (`c`, sin clave previa) se anota como creada.
        let error = anyhow::Error::new(clave::ClaveSinColocar {
            escrita: clave::ClaveEscrita {
                prefijo: nueva.prefijo.clone(),
                cambio: CambioClave::Creada,
            },
            motivo: "sistema de ficheros de solo lectura".to_string(),
        });
        app.clave_no_escrita(&error, "crear");
        let filas = filas_de_registro(&app, crate::registro::CLAVE_AGENTES_CREADA);
        assert_eq!(filas.len(), 1);
        assert_eq!(filas[0].resultado, ResultadoRegistro::Error);
        let mensaje = &app.mensaje.as_ref().expect("mensaje").texto;
        assert!(mensaje.contains("R lo arregla"), "{mensaje}");

        // Otro error no cambió nada: ni se anota ni se dice que cambió.
        app.clave_no_escrita(&anyhow::anyhow!("disco lleno"), "rehacer");
        assert_eq!(
            filas_de_registro(&app, crate::registro::CLAVE_AGENTES_CAMBIADA).len(),
            1
        );
        let mensaje = &app.mensaje.as_ref().expect("mensaje").texto;
        assert_eq!(
            mensaje,
            "no se pudo rehacer la clave de agentes: disco lleno"
        );
    }
}
