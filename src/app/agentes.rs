//! La vista Agentes (Fase 18, informe §6.1): las peticiones pendientes, las
//! fichas y sus permisos, y la actividad en vivo; el alta de agentes, dar,
//! renovar y retirar permisos, rehacer la clave, retirar una ficha y `X`, que lo
//! corta todo.
//!
//! De dónde sale cada cosa:
//!
//! - **Fichas y permisos** son del equipo y viven en `magi.db`: se leen del
//!   almacén al abrir la vista y tras cada cambio (`recargar_agentes`). Solo las
//!   escribe esta ventana, y solo con el efecto ya decidido por una tecla de la
//!   persona.
//! - **Peticiones y actividad** viven en la memoria del servidor, que las
//!   difunde como lista completa en cada cambio (T27): aquí se guarda la última
//!   que llegó. Si el servidor cae se vacían (la interfaz no afirma lo que no
//!   sabe).
//! - **La clave** de un agente solo existe, en `Zeroizing`, dentro del diálogo
//!   que la enseña una vez. En el almacén van su SHA-256 y su prefijo, y a
//!   REGISTRO solo el prefijo.
//!
//! Ninguna tecla de esta vista cambia nada en un host. Lo que aprueba una
//! petición no está aquí: lo hace el diálogo de aprobación
//! (`agentes_aprobacion`), con `Ctrl+K`.

pub mod dialogos;

use std::collections::HashMap;
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::agentes::claves::{self, ClaveGenerada};
use crate::agentes::config_claude;
use crate::agentes::peticiones::{InfoActividadAgente, InfoPeticionAgente};
use crate::agentes::protocolo::{CodigoError, EstadoPeticion};
use crate::almacen::agentes::{Agente, DestinoPermiso, PermisoAgente};
use crate::app::portapapeles::ParaQue;
use crate::modelo::ResultadoRegistro;
use crate::protocolo::{MensajeCliente, MensajeServidor, RANGO_AGENTES};
use crate::ui::disposicion::{Disposicion, Lista};
use crate::ui::Vista;

pub use dialogos::{
    AccionNuevo, AccionPermiso, ClaveNueva, DialogoAgentes, FormularioNuevo, FormularioPermiso,
    VistaSalida,
};

use super::{AccionDialogo, App, Dialogo};

/// Tramo de los `peticion_id` que genera esta vista (`PedirSalidaAgente` y
/// `CortarAgentes`), dentro del rango 2^50 de los agentes. Los ids de las
/// peticiones de agente (los que usa el agente con `esperar`) los asigna el
/// servidor desde 2^50 y nunca llegan hasta aquí.
pub const TRAMO_VISTA: u64 = RANGO_AGENTES + (1 << 44);

/// Lo máximo que se guarda de cada lista del servidor: por encima de lo que
/// dice el contrato (8 pendientes por agente, 200 en la actividad), para que un
/// servidor raro no llene la memoria de la ventana.
const TOPE_PETICIONES: usize = 256;
const TOPE_ACTIVIDAD: usize = 1000;
/// Lo máximo que se guarda de cada texto que llega del servidor.
const TOPE_TEXTO: usize = 1024;
/// Respuestas esperadas a la vez: por encima, se olvidan las más viejas (un
/// servidor que no contesta no llena el mapa).
const TOPE_EN_VUELO: usize = 16;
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
/// `x` retira un permiso, `D` y `R` abren confirmaciones que aceptan `↵` y `q`
/// o `Esc` vuelven a la sesión, que las recibiría el shell remoto. El reloj es
/// un dato (`Instant`), no una espera: las pruebas lo ponen donde quieran.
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
    /// que lleva `Ctrl` no.)
    fn es_de_escribir(tecla: &KeyEvent) -> bool {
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
    /// AGENTES: las fichas.
    Agentes,
    /// PERMISOS DE `<agente>`: los del agente elegido.
    Permisos,
    /// ACTIVIDAD en vivo.
    Actividad,
}

impl BloqueAgentes {
    pub const TODOS: [BloqueAgentes; 4] = [
        BloqueAgentes::Peticiones,
        BloqueAgentes::Agentes,
        BloqueAgentes::Permisos,
        BloqueAgentes::Actividad,
    ];

    #[must_use]
    pub fn indice(self) -> usize {
        match self {
            BloqueAgentes::Peticiones => 0,
            BloqueAgentes::Agentes => 1,
            BloqueAgentes::Permisos => 2,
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

/// Genera una clave de agente: la de verdad es `claves::generar`; las pruebas
/// ponen una con valor conocido.
pub type GeneradorClave = fn() -> Result<ClaveGenerada, String>;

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
    /// Todas las fichas del almacén, retiradas incluidas.
    pub fichas: Vec<Agente>,
    /// Los permisos no retirados de cada ficha activa: vigentes y caducados.
    pub permisos_por_agente: HashMap<i64, Vec<PermisoAgente>>,
    pub bloque: BloqueAgentes,
    pub cursor_peticiones: Cursor<u64>,
    pub cursor_fichas: Cursor<i64>,
    pub cursor_permisos: Cursor<i64>,
    pub cursor_actividad: Cursor<u64>,
    /// La elección está en la última fila de la actividad: lo que llega se ve.
    pub seguir_actividad: bool,
    /// Un filtro por bloque (el de permisos no se usa).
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
    /// Cómo se hace una clave (solo las pruebas lo cambian).
    #[doc(hidden)]
    pub generador: GeneradorClave,
    siguiente_peticion: u64,
    salidas: HashMap<u64, SalidaPedida>,
    /// Cortes en vuelo: `peticion_id` y cuántos permisos se retiraron o, si no
    /// se pudieron retirar, por qué (el error no se pierde ni se da por Ok).
    cortes: HashMap<u64, Result<usize, String>>,
    /// Peticiones que esta ventana aprobó con una contraseña de sudo y aún no
    /// han terminado: petición y host. Si el host la rechaza después, la
    /// contraseña se olvida de la memoria de Servicios.
    con_sudo_en_vuelo: HashMap<u64, i64>,
}

impl Default for EstadoAgentes {
    fn default() -> Self {
        Self {
            peticiones: Vec::new(),
            actividad: Vec::new(),
            fichas: Vec::new(),
            permisos_por_agente: HashMap::new(),
            bloque: BloqueAgentes::Peticiones,
            cursor_peticiones: Cursor::default(),
            cursor_fichas: Cursor::default(),
            cursor_permisos: Cursor::default(),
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
        }
    }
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

impl EstadoAgentes {
    /// Un `peticion_id` nuevo para algo que se pide al servidor desde la vista.
    pub fn nueva_peticion(&mut self) -> u64 {
        let id = self.siguiente_peticion;
        self.siguiente_peticion += 1;
        id
    }

    /// ¿Es de una respuesta que esta vista espera?
    #[must_use]
    pub fn es_de_la_vista(&self, peticion_id: u64) -> bool {
        self.salidas.contains_key(&peticion_id) || self.cortes.contains_key(&peticion_id)
    }

    /// Apunta una petición aprobada con contraseña de sudo (acotado: si se
    /// acumulan sin terminar, se olvidan las más viejas de golpe).
    pub(crate) fn apuntar_aprobacion_con_sudo(&mut self, peticion: u64, host_id: i64) {
        if self.con_sudo_en_vuelo.len() >= TOPE_ACTIVIDAD {
            self.con_sudo_en_vuelo.clear();
        }
        self.con_sudo_en_vuelo.insert(peticion, host_id);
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

    /// Las fichas activas (no retiradas) que pasan el filtro de AGENTES.
    #[must_use]
    pub fn fichas_visibles(&self) -> Vec<&Agente> {
        let filtro = self.filtro(BloqueAgentes::Agentes);
        self.fichas
            .iter()
            .filter(|ficha| !ficha.esta_retirada())
            .filter(|f| casa(filtro, &[&f.nombre, &f.nota, &f.clave_prefijo]))
            .collect()
    }

    /// Cuántas fichas están retiradas.
    #[must_use]
    pub fn fichas_retiradas(&self) -> usize {
        self.fichas.iter().filter(|f| f.esta_retirada()).count()
    }

    /// La ficha elegida.
    #[must_use]
    pub fn ficha_actual(&self) -> Option<&Agente> {
        let visibles = self.fichas_visibles();
        let ids: Vec<i64> = visibles.iter().map(|f| f.id).collect();
        let posicion = self.cursor_fichas.posicion(&ids);
        visibles.get(posicion).copied()
    }

    /// Los permisos de la ficha elegida: los vigentes primero y, dentro de cada
    /// grupo, por id.
    #[must_use]
    pub fn permisos_visibles(&self, ahora: &str) -> Vec<&PermisoAgente> {
        let Some(ficha) = self.ficha_actual() else {
            return Vec::new();
        };
        let mut permisos: Vec<&PermisoAgente> = self
            .permisos_por_agente
            .get(&ficha.id)
            .map(|permisos| permisos.iter().filter(|p| !p.esta_retirado()).collect())
            .unwrap_or_default();
        permisos.sort_by_key(|permiso| (!permiso.vigente(ahora), permiso.id));
        permisos
    }

    /// Cuántos permisos vigentes tiene una ficha.
    #[must_use]
    pub fn vigentes_de(&self, agente_id: i64, ahora: &str) -> usize {
        self.permisos_por_agente
            .get(&agente_id)
            .map_or(0, |permisos| {
                permisos.iter().filter(|p| p.vigente(ahora)).count()
            })
    }

    /// Cuándo fue lo último que hizo un agente (segundos desde la época).
    #[must_use]
    pub fn ultima_actividad_de(&self, agente: &str) -> Option<i64> {
        self.actividad
            .iter()
            .filter(|fila| fila.agente == agente)
            .map(|fila| fila.epoca)
            .max()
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

    fn reanclar_fichas(&mut self) {
        let ids: Vec<i64> = self.fichas_visibles().iter().map(|f| f.id).collect();
        self.cursor_fichas.reanclar(&ids);
    }

    fn reanclar_permisos(&mut self, ahora: &str) {
        let ids: Vec<i64> = self.permisos_visibles(ahora).iter().map(|p| p.id).collect();
        self.cursor_permisos.reanclar(&ids);
    }

    /// El permiso elegido.
    #[must_use]
    pub fn permiso_actual(&self, ahora: &str) -> Option<&PermisoAgente> {
        let visibles = self.permisos_visibles(ahora);
        let ids: Vec<i64> = visibles.iter().map(|p| p.id).collect();
        let posicion = self.cursor_permisos.posicion(&ids);
        visibles.get(posicion).copied()
    }

    /// Lo que se vacía cuando se pierde la conexión con el servidor: nada de
    /// lo que decía puede darse por cierto.
    fn olvidar_lo_del_servidor(&mut self) {
        self.peticiones.clear();
        self.actividad.clear();
        self.salidas.clear();
        self.con_sudo_en_vuelo.clear();
        self.reanclar_peticiones();
        self.reanclar_actividad();
    }
}

/// Las acciones confirmadas de la vista Agentes (viven en
/// `AccionDialogo::Agentes`). Cada una lleva fijados el id y el nombre del
/// agente sobre el que se preguntó: confirmar no relee la lista.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccionAgentes {
    /// `R`: hacer una clave nueva; la anterior deja de valer al momento.
    RehacerClave { agente_id: i64, nombre: String },
    /// `D`: retirar la ficha (baja lógica final).
    RetirarFicha { agente_id: i64, nombre: String },
}

/// «Cortado: 2 pendientes, 1 en curso · 3 permisos retirados».
#[must_use]
pub fn texto_del_corte(permisos: usize, pendientes: u32, en_curso: u32) -> String {
    let pendientes_texto = if pendientes == 1 {
        "1 pendiente".to_string()
    } else {
        format!("{pendientes} pendientes")
    };
    let permisos_texto = if permisos == 1 {
        "1 permiso retirado".to_string()
    } else {
        format!("{permisos} permisos retirados")
    };
    format!("Cortado: {pendientes_texto}, {en_curso} en curso · {permisos_texto}")
}

/// «NO se retiraron los permisos: disco lleno · cortado: 2 pendientes, 1 en
/// curso»: el corte cuyos permisos no se pudieron retirar. Lo primero que se
/// lee es lo que falló: los permisos siguen vigentes.
#[must_use]
pub fn texto_del_corte_sin_permisos(motivo: &str, pendientes: u32, en_curso: u32) -> String {
    let pendientes_texto = if pendientes == 1 {
        "1 pendiente".to_string()
    } else {
        format!("{pendientes} pendientes")
    };
    format!(
        "NO se retiraron los permisos: {motivo} · cortado: {pendientes_texto}, {en_curso} en curso"
    )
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

// ------------------------------------------------------------------ la App

impl App {
    /// ¿Hay conexión con el servidor de sesiones? Sin ella nada de lo que dicen
    /// las listas vale, y `X` no tiene a quién cortar.
    pub(crate) fn servidor_de_agentes_vivo(&self) -> bool {
        !self.agentes.sin_servidor && !self.servidor_caido && self.servidor_incompatible.is_none()
    }

    // ------------------------------------------------------- entrar y salir

    /// `F11`, `prefijo a` y la paleta: abre la vista y relee fichas y permisos.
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

    /// Relee fichas y permisos del almacén y ajusta las filas elegidas.
    pub fn recargar_agentes(&mut self) {
        let fichas = match self.almacen.listar_agentes() {
            Ok(fichas) => fichas,
            Err(error) => {
                self.mensaje(error.to_string(), true);
                return;
            }
        };
        let mut permisos = HashMap::new();
        for ficha in fichas.iter().filter(|ficha| !ficha.esta_retirada()) {
            match self.almacen.listar_permisos_agente(ficha.id) {
                Ok(lista) => {
                    permisos.insert(ficha.id, lista);
                }
                Err(error) => {
                    self.mensaje(error.to_string(), true);
                    return;
                }
            }
        }
        self.agentes.fichas = fichas;
        self.agentes.permisos_por_agente = permisos;
        self.reanclar_todo_agentes();
        self.sucio = true;
    }

    fn reanclar_todo_agentes(&mut self) {
        let ahora = crate::modelo::fecha_ahora();
        self.agentes.reanclar_peticiones();
        self.agentes.reanclar_actividad();
        self.agentes.reanclar_fichas();
        self.agentes.reanclar_permisos(&ahora);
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
    /// igualmente: Ok si los permisos se retiraron y Error, con su motivo, si no.
    pub(crate) fn agentes_servidor_caido(&mut self) {
        let cortes: Vec<Result<usize, String>> = self
            .agentes
            .cortes
            .drain()
            .map(|(_, cortes)| cortes)
            .collect();
        for retirados in cortes {
            match retirados {
                Ok(permisos) => self.anotar(
                    crate::registro::AGENTES_CORTADOS,
                    None,
                    None,
                    &format!(
                        "{permisos} permisos retirados · sin respuesta del servidor: lo \
                         pendiente y lo que corría se cortó con él"
                    ),
                    ResultadoRegistro::Ok,
                ),
                Err(motivo) => {
                    self.anotar(
                        crate::registro::AGENTES_CORTADOS,
                        None,
                        None,
                        &format!(
                            "no se pudieron retirar los permisos: {motivo} · sin respuesta del \
                             servidor: lo pendiente y lo que corría se cortó con él"
                        ),
                        ResultadoRegistro::Error,
                    );
                    self.mensaje(format!("NO se retiraron los permisos: {motivo}"), true);
                }
            }
        }
        // Las aprobaciones y deliberaciones de peticiones de agente eran de la
        // conexión que se fue: los ids de petición vuelven a empezar en el
        // servidor nuevo y `Ctrl+K` aprobaría una petición que no se vio.
        self.cerrar_aprobaciones_de_agentes("el servidor cayó", false);
        self.agentes.olvidar_lo_del_servidor();
        self.agentes.sin_servidor = true;
        self.sucio = true;
    }

    /// Cada tick (200 ms), con la vista a la vista: repinta cada segundo (las
    /// antigüedades y los permisos que caducan cambian solos) y relee el
    /// almacén cada 5 s, porque `magi agentes cortar` y otras ventanas cambian
    /// fichas y permisos por fuera. No relee con un diálogo abierto.
    pub(crate) fn tick_agentes(&mut self) {
        if self.vista != Vista::Agentes {
            return;
        }
        if self.contador_ticks % 5 == 0 {
            self.sucio = true;
        }
        if self.contador_ticks % 25 == 0 && self.dialogo.is_none() {
            self.recargar_agentes();
        }
    }

    /// Tras pintar: la primera fila visible de cada lista pasa a ser la que se
    /// pintó, para que la elegida siga a la vista y no queden huecos al final.
    pub(crate) fn sincronizar_agentes(&mut self, disposicion: &Disposicion) {
        // El detalle de lo que delibera una petición de agente, si es lo que se
        // acaba de pintar con su orden, su diff o su comando a la vista.
        self.detalle_visto_tras_pintar(disposicion);
        let inicio = |lista| disposicion.lista(lista).map(|ventana| ventana.inicio);
        if let Some(inicio) = inicio(Lista::AgentesPeticiones) {
            self.agentes.cursor_peticiones.inicio = inicio;
        }
        if let Some(inicio) = inicio(Lista::AgentesFichas) {
            self.agentes.cursor_fichas.inicio = inicio;
        }
        if let Some(inicio) = inicio(Lista::AgentesPermisos) {
            self.agentes.cursor_permisos.inicio = inicio;
        }
        if let Some(inicio) = inicio(Lista::AgentesActividad) {
            self.agentes.cursor_actividad.inicio = inicio;
        }
    }

    // ------------------------------------------------- eventos del servidor

    /// Eventos del servidor de los agentes (`PeticionesAgente`,
    /// `ActividadAgentes`, `AgentesCortados`...). Devuelve `true` si consume el
    /// mensaje. Los del diálogo de aprobación (`DetallePeticion`,
    /// `PeticionAgenteResuelta`...) los resuelve antes `evento_aprobacion_agente`.
    pub(crate) fn evento_agentes(&mut self, mensaje: &MensajeServidor) -> bool {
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
            // CONTRATO-S1-U: «Cortado: N modos (M vías libres)…», con `libres`.
            MensajeServidor::AgentesCortados {
                peticion_id,
                pendientes,
                en_curso,
                ..
            } => {
                self.cortados_recibidos(*peticion_id, *pendientes, *en_curso);
                true
            }
            MensajeServidor::Error {
                peticion_id: Some(peticion_id),
                mensaje,
            } if self.agentes.es_de_la_vista(*peticion_id) => {
                self.error_de_agentes(*peticion_id, mensaje);
                true
            }
            MensajeServidor::Bienvenida {
                peticiones_agente, ..
            } => {
                // Lo que estaba en vuelo se perdió con la conexión anterior; la
                // lista de peticiones es la del servidor al que nos hemos unido.
                self.agentes.sin_servidor = false;
                self.agentes.salidas.clear();
                self.peticiones_recibidas(peticiones_agente);
                false
            }
            _ => false,
        }
    }

    fn peticiones_recibidas(&mut self, lista: &[InfoPeticionAgente]) {
        self.agentes.peticiones = lista
            .iter()
            .take(TOPE_PETICIONES)
            .map(peticion_de_fuera)
            .collect();
        self.agentes.reanclar_peticiones();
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

    fn cortados_recibidos(&mut self, peticion_id: u64, pendientes: u32, en_curso: u32) {
        let Some(retirados) = self.agentes.cortes.remove(&peticion_id) else {
            return;
        };
        match retirados {
            Ok(permisos) => {
                self.anotar(
                    crate::registro::AGENTES_CORTADOS,
                    None,
                    None,
                    &format!(
                        "{permisos} permisos retirados · {pendientes} pendientes y {en_curso} en \
                         curso cortadas"
                    ),
                    ResultadoRegistro::Ok,
                );
                self.mensaje(texto_del_corte(permisos, pendientes, en_curso), false);
            }
            Err(motivo) => {
                // Lo pendiente se cortó, pero los permisos siguen vigentes: el
                // agente conserva el acceso. Se dice y se anota como un fallo.
                self.anotar(
                    crate::registro::AGENTES_CORTADOS,
                    None,
                    None,
                    &format!(
                        "no se pudieron retirar los permisos: {motivo} · {pendientes} pendientes \
                         y {en_curso} en curso cortadas"
                    ),
                    ResultadoRegistro::Error,
                );
                self.mensaje(
                    texto_del_corte_sin_permisos(&motivo, pendientes, en_curso),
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
        } else if let Some(retirados) = self.agentes.cortes.remove(&peticion_id) {
            match retirados {
                Ok(permisos) => {
                    // Los permisos sí se retiraron: eso queda dicho aunque el
                    // servidor no haya podido cortar lo demás.
                    self.anotar(
                        crate::registro::AGENTES_CORTADOS,
                        None,
                        None,
                        &format!(
                            "{permisos} permisos retirados · el servidor no pudo cortar lo \
                             pendiente: {mensaje}"
                        ),
                        ResultadoRegistro::Error,
                    );
                    self.mensaje(
                        format!(
                            "permisos retirados ({permisos}), pero el servidor no pudo cortar lo \
                             pendiente: {mensaje}"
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
                            "no se pudieron retirar los permisos: {motivo} · el servidor no pudo \
                             cortar lo pendiente: {mensaje}"
                        ),
                        ResultadoRegistro::Error,
                    );
                    self.mensaje(
                        format!(
                            "NO se retiraron los permisos: {motivo} · y el servidor no pudo \
                             cortar lo pendiente: {mensaje}"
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
            KeyCode::Char('n') => self.abrir_nuevo_agente(),
            KeyCode::Char('p') => self.abrir_dar_permiso(),
            KeyCode::Char('r') => self.renovar_permiso_elegido(),
            KeyCode::Char('x') => self.retirar_permiso_elegido(),
            KeyCode::Char('R') => self.preguntar_rehacer_clave(),
            KeyCode::Char('D') => self.preguntar_retirar_ficha(),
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
            BloqueAgentes::Agentes => Lista::AgentesFichas,
            BloqueAgentes::Permisos => Lista::AgentesPermisos,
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
        let ahora = crate::modelo::fecha_ahora();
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
            BloqueAgentes::Agentes => {
                let ids: Vec<i64> = self
                    .agentes
                    .fichas_visibles()
                    .iter()
                    .map(|f| f.id)
                    .collect();
                self.agentes.cursor_fichas.mover(&ids, delta);
                // Otro agente, otros permisos: la elección empieza arriba.
                self.agentes.cursor_permisos = Cursor::default();
                self.agentes.reanclar_permisos(&ahora);
            }
            BloqueAgentes::Permisos => {
                let ids: Vec<i64> = self
                    .agentes
                    .permisos_visibles(&ahora)
                    .iter()
                    .map(|p| p.id)
                    .collect();
                self.agentes.cursor_permisos.mover(&ids, delta);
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

    /// `↵`: revisa la petición, enseña lo que vio el agente o pasa a los
    /// permisos del agente elegido.
    fn intro_agentes(&mut self) {
        match self.agentes.bloque {
            BloqueAgentes::Peticiones => {
                if let Some(id) = self.agentes.peticion_actual().map(|p| p.id) {
                    self.revisar_peticion_agente(id);
                }
            }
            BloqueAgentes::Agentes => {
                if self.agentes.ficha_actual().is_some() {
                    self.agentes.bloque = BloqueAgentes::Permisos;
                }
            }
            BloqueAgentes::Permisos => {}
            BloqueAgentes::Actividad => self.pedir_salida_agente(),
        }
    }

    // ------------------------------------------------------------- filtro

    fn empezar_filtro_agentes(&mut self) {
        if self.agentes.bloque == BloqueAgentes::Permisos {
            self.mensaje(
                "los permisos no se filtran: son los del agente elegido",
                true,
            );
            return;
        }
        self.agentes.filtrando = true;
    }

    fn cambiar_filtro_agentes(&mut self, filtro: String) {
        let indice = self.agentes.bloque.indice();
        self.agentes.filtros[indice] = filtro;
        let ahora = crate::modelo::fecha_ahora();
        self.agentes.reanclar_peticiones();
        self.agentes.reanclar_actividad();
        self.agentes.reanclar_fichas();
        self.agentes.cursor_permisos = Cursor::default();
        self.agentes.reanclar_permisos(&ahora);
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

    // ------------------------------------------------- nuevo agente y clave

    /// `n`: nombre y nota del agente nuevo.
    fn abrir_nuevo_agente(&mut self) {
        self.dialogo = Some(Dialogo::Agentes(Box::new(DialogoAgentes::Nuevo(
            FormularioNuevo::default(),
        ))));
    }

    /// `↵` en NUEVO AGENTE: valida, hace la clave, guarda la ficha con su
    /// huella y su prefijo y enseña la clave una sola vez. Si algo falla, el
    /// diálogo sigue con el error.
    fn crear_agente_desde(&mut self, mut formulario: FormularioNuevo) {
        let nombre = formulario.nombre.texto.trim().to_string();
        let nota = formulario.nota.texto.trim().to_string();
        let resultado = crate::almacen::agentes::validar_nombre(&nombre)
            .and_then(|()| crate::almacen::agentes::validar_nota(&nota));
        if let Err(error) = resultado {
            formulario.error = Some(error.to_string());
            self.dialogo = Some(Dialogo::Agentes(Box::new(DialogoAgentes::Nuevo(
                formulario,
            ))));
            return;
        }
        let clave = match (self.agentes.generador)() {
            Ok(clave) => clave,
            Err(error) => {
                formulario.error = Some(error);
                self.dialogo = Some(Dialogo::Agentes(Box::new(DialogoAgentes::Nuevo(
                    formulario,
                ))));
                return;
            }
        };
        let id = match self
            .almacen
            .crear_agente(&nombre, &nota, &clave.hash, &clave.prefijo)
        {
            Ok(id) => id,
            Err(error) => {
                formulario.error = Some(error.to_string());
                self.dialogo = Some(Dialogo::Agentes(Box::new(DialogoAgentes::Nuevo(
                    formulario,
                ))));
                return;
            }
        };
        // La ficha ya está guardada: ahora sí consta, y solo con el prefijo.
        self.anotar(
            crate::registro::AGENTE_CREADO,
            None,
            None,
            &format!("{nombre} · clave {}", clave.prefijo),
            ResultadoRegistro::Ok,
        );
        self.agentes.filtros = Default::default();
        self.recargar_agentes();
        self.elegir_ficha(id);
        self.mensaje(
            format!("agente «{nombre}» creado: la clave se enseña una sola vez"),
            false,
        );
        // Otro diálogo, otra vez desde arriba: la clave no puede quedar
        // desplazada fuera de la vista por lo que desplazó el formulario.
        self.desplazamiento_modal = 0;
        self.dialogo = Some(Dialogo::Agentes(Box::new(DialogoAgentes::Clave(
            ClaveNueva {
                nombre,
                clave: clave.clave,
                prefijo: clave.prefijo,
                rehecha: false,
            },
        ))));
    }

    /// Deja elegida la ficha `id` y los permisos desde arriba.
    fn elegir_ficha(&mut self, id: i64) {
        let ids: Vec<i64> = self
            .agentes
            .fichas_visibles()
            .iter()
            .map(|f| f.id)
            .collect();
        self.agentes.cursor_fichas.elegir(id, &ids);
        self.agentes.cursor_permisos = Cursor::default();
        let ahora = crate::modelo::fecha_ahora();
        self.agentes.reanclar_permisos(&ahora);
    }

    /// `c` y `g` en el diálogo de la clave: copia el bloque de configuración
    /// (con la clave dentro) por la única vía de copiar. La clave se queda en
    /// el diálogo; el texto que se copia se borra de la memoria al terminar.
    fn copiar_bloque_de_clave(&mut self, clave: &ClaveNueva, generico: bool) {
        let texto = if generico {
            config_claude::bloque_generico(&clave.nombre, &clave.clave, &self.rutas)
        } else {
            config_claude::bloque_claude(&clave.nombre, &clave.clave, &self.rutas)
        };
        let que = if generico {
            "bloque genérico (mcpServers)"
        } else {
            "bloque de Claude Code"
        };
        self.copiar(texto, ParaQue::Texto(que.to_string()));
    }

    // ----------------------------------------------------------- dar permiso

    /// `p`: nivel, destinos, duración y «sensibles» para el agente elegido.
    fn abrir_dar_permiso(&mut self) {
        let Some(ficha) = self.agentes.ficha_actual().cloned() else {
            self.mensaje("no hay ningún agente: n crea uno", true);
            return;
        };
        let horas = self.config.agentes.modo_horas_efectivo();
        let formulario = FormularioPermiso::nuevo(
            ficha.id,
            &ficha.nombre,
            &self.hosts,
            &self.grupos,
            &self.etiquetas,
            horas,
        );
        self.dialogo = Some(Dialogo::Agentes(Box::new(DialogoAgentes::Permiso(
            Box::new(formulario),
        ))));
    }

    /// `↵` en DAR PERMISO: lo guarda con lo que había marcado al abrir. Si el
    /// almacén lo rechaza (un host que no es `ssh`, `sin-agentes`...), enseña
    /// su error en el diálogo.
    fn dar_permiso_desde(&mut self, mut formulario: Box<FormularioPermiso>) {
        let destinos = formulario.marcados();
        if destinos.is_empty() {
            formulario.error = Some("marca al menos un destino (espacio)".to_string());
            self.dialogo = Some(Dialogo::Agentes(Box::new(DialogoAgentes::Permiso(
                formulario,
            ))));
            return;
        }
        let resultado = self.almacen.dar_permiso_agente(
            formulario.agente_id,
            formulario.nivel,
            formulario.sensibles,
            &destinos,
            formulario.horas(),
        );
        match resultado {
            Ok(permiso_id) => {
                let caduca = self
                    .almacen
                    .obtener_permiso_agente(permiso_id)
                    .ok()
                    .flatten()
                    .map(|permiso| permiso.caduca_en)
                    .unwrap_or_default();
                let nombres = self.texto_de_destinos(&destinos);
                self.anotar(
                    crate::registro::PERMISO_AGENTE_DADO,
                    None,
                    None,
                    &format!(
                        "{} · {} · {nombres} · hasta {caduca} · sensibles: {}",
                        formulario.agente,
                        formulario.nivel.como_texto(),
                        if formulario.sensibles { "sí" } else { "no" }
                    ),
                    ResultadoRegistro::Ok,
                );
                self.recargar_agentes();
                self.mensaje(
                    format!(
                        "permiso dado a «{}»: {} en {nombres}{}",
                        formulario.agente,
                        formulario.nivel.como_texto(),
                        texto_de_fecha(&caduca)
                            .map(|fecha| format!(" hasta {fecha}"))
                            .unwrap_or_default()
                    ),
                    false,
                );
            }
            Err(error) => {
                formulario.error = Some(error.to_string());
                self.dialogo = Some(Dialogo::Agentes(Box::new(DialogoAgentes::Permiso(
                    formulario,
                ))));
            }
        }
    }

    /// Los nombres de unos destinos con el inventario de ahora: «web-01, grupo
    /// produccion, etiqueta staging».
    #[must_use]
    pub fn texto_de_destinos(&self, destinos: &[DestinoPermiso]) -> String {
        if destinos.is_empty() {
            return "sin destinos".to_string();
        }
        destinos
            .iter()
            .map(|destino| match destino {
                DestinoPermiso::Host(id) => self
                    .hosts
                    .iter()
                    .find(|host| host.id == *id)
                    .map_or_else(|| format!("host #{id}"), |host| limpiar(&host.nombre)),
                DestinoPermiso::Grupo(id) => self
                    .grupos
                    .iter()
                    .find(|grupo| grupo.id == *id)
                    .map_or_else(
                        || format!("grupo #{id}"),
                        |grupo| format!("grupo {}", limpiar(&grupo.nombre)),
                    ),
                DestinoPermiso::Etiqueta(etiqueta) => format!("etiqueta {}", limpiar(etiqueta)),
            })
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// `r`: renueva el permiso elegido con la duración por defecto. Renovar
    /// fija `caduca_en = ahora + duración`: no suma, así que renovar uno que
    /// aún tiene mucho puede acortarlo, y se dice.
    fn renovar_permiso_elegido(&mut self) {
        if !self.puede_actuar_sobre_permiso("renovar") {
            return;
        }
        let ahora = crate::modelo::fecha_ahora();
        let Some(permiso) = self.agentes.permiso_actual(&ahora).cloned() else {
            self.mensaje("este agente no tiene permisos que renovar: p da uno", true);
            return;
        };
        let agente = self
            .agentes
            .ficha_actual()
            .map(|ficha| ficha.nombre.clone())
            .unwrap_or_default();
        let horas = self.config.agentes.modo_horas_efectivo();
        match self.almacen.renovar_permiso_agente(permiso.id, horas) {
            Ok(true) => {
                let nuevo = self
                    .almacen
                    .obtener_permiso_agente(permiso.id)
                    .ok()
                    .flatten();
                let caduca = nuevo.map(|p| p.caduca_en).unwrap_or_default();
                self.anotar(
                    crate::registro::PERMISO_AGENTE_RENOVADO,
                    None,
                    None,
                    &format!("{agente} · permiso {} · hasta {caduca}", permiso.id),
                    ResultadoRegistro::Ok,
                );
                let acorta = permiso.vigente(&ahora)
                    && chrono::DateTime::parse_from_rfc3339(&caduca)
                        .ok()
                        .zip(chrono::DateTime::parse_from_rfc3339(&permiso.caduca_en).ok())
                        .is_some_and(|(nueva, antes)| nueva < antes);
                let hasta = texto_de_fecha(&caduca).unwrap_or_default();
                let mensaje = if acorta {
                    format!(
                        "permiso renovado hasta {hasta}: renovar cuenta desde ahora y antes \
                         duraba más"
                    )
                } else {
                    format!("permiso renovado hasta {hasta}")
                };
                self.recargar_agentes();
                self.mensaje(mensaje, false);
            }
            Ok(false) => {
                self.recargar_agentes();
                self.mensaje(
                    "ese permiso ya no se puede renovar: está retirado (da otro con p)",
                    true,
                );
            }
            Err(error) => self.mensaje(error.to_string(), true),
        }
    }

    /// `x`: retira el permiso elegido, sin confirmar (solo quita acceso).
    fn retirar_permiso_elegido(&mut self) {
        if !self.puede_actuar_sobre_permiso("retirar") {
            return;
        }
        let ahora = crate::modelo::fecha_ahora();
        let Some(permiso) = self.agentes.permiso_actual(&ahora).cloned() else {
            self.mensaje("este agente no tiene permisos que retirar", true);
            return;
        };
        let agente = self
            .agentes
            .ficha_actual()
            .map(|ficha| ficha.nombre.clone())
            .unwrap_or_default();
        match self.almacen.retirar_permiso_agente(permiso.id) {
            Ok(true) => {
                self.anotar(
                    crate::registro::PERMISO_AGENTE_RETIRADO,
                    None,
                    None,
                    &format!("{agente} · permiso {}", permiso.id),
                    ResultadoRegistro::Ok,
                );
                self.recargar_agentes();
                self.mensaje(format!("permiso de «{agente}» retirado"), false);
            }
            Ok(false) => {
                self.recargar_agentes();
                self.mensaje("ese permiso ya estaba retirado", true);
            }
            Err(error) => self.mensaje(error.to_string(), true),
        }
    }

    /// `r` y `x` actúan sobre el permiso elegido: solo desde AGENTES y
    /// PERMISOS, donde se ve cuál es.
    fn puede_actuar_sobre_permiso(&mut self, verbo: &str) -> bool {
        if matches!(
            self.agentes.bloque,
            BloqueAgentes::Agentes | BloqueAgentes::Permisos
        ) {
            return true;
        }
        self.mensaje(
            format!("para {verbo} un permiso elígelo en AGENTES o PERMISOS (⇥)"),
            true,
        );
        false
    }

    // --------------------------------------------- rehacer la clave y retirar

    /// `R`: pide confirmación, con el agente fijado.
    fn preguntar_rehacer_clave(&mut self) {
        let Some(ficha) = self.agentes.ficha_actual() else {
            self.mensaje("no hay ningún agente: n crea uno", true);
            return;
        };
        let (agente_id, nombre) = (ficha.id, ficha.nombre.clone());
        self.dialogo = Some(Dialogo::Confirmar {
            titulo: "REHACER LA CLAVE".to_string(),
            lineas: vec![
                format!("¿Rehacer la clave de «{nombre}»?"),
                "La anterior deja de valer al momento: lo que la use fallará en su siguiente \
                 llamada."
                    .to_string(),
                "La nueva se enseña una sola vez.".to_string(),
            ],
            peligro: true,
            accion: AccionDialogo::Agentes(AccionAgentes::RehacerClave { agente_id, nombre }),
        });
    }

    /// `D`: pide confirmación, con el agente fijado.
    fn preguntar_retirar_ficha(&mut self) {
        let Some(ficha) = self.agentes.ficha_actual() else {
            self.mensaje("no hay ningún agente: n crea uno", true);
            return;
        };
        let (agente_id, nombre) = (ficha.id, ficha.nombre.clone());
        self.dialogo = Some(Dialogo::Confirmar {
            titulo: "RETIRAR LA FICHA".to_string(),
            lineas: vec![
                format!("¿Retirar la ficha de «{nombre}»?"),
                "Es definitiva: no se reactiva y su nombre no se reutiliza. Se retiran sus \
                 permisos y sus peticiones pendientes se rechazan."
                    .to_string(),
            ],
            peligro: true,
            accion: AccionDialogo::Agentes(AccionAgentes::RetirarFicha { agente_id, nombre }),
        });
    }

    /// Lo que ejecuta `Dialogo::Confirmar` de la vista.
    pub(crate) fn ejecutar_accion_agentes(&mut self, accion: AccionAgentes) {
        match accion {
            AccionAgentes::RehacerClave { agente_id, nombre } => {
                self.rehacer_clave(agente_id, &nombre);
            }
            AccionAgentes::RetirarFicha { agente_id, nombre } => {
                self.retirar_ficha(agente_id, &nombre);
            }
        }
    }

    fn rehacer_clave(&mut self, agente_id: i64, nombre: &str) {
        let clave = match (self.agentes.generador)() {
            Ok(clave) => clave,
            Err(error) => {
                self.mensaje(error, true);
                return;
            }
        };
        match self
            .almacen
            .cambiar_clave_agente(agente_id, &clave.hash, &clave.prefijo)
        {
            Ok(true) => {
                self.anotar(
                    crate::registro::AGENTE_CLAVE_CAMBIADA,
                    None,
                    None,
                    &format!("{nombre} · clave nueva {}", clave.prefijo),
                    ResultadoRegistro::Ok,
                );
                self.recargar_agentes();
                self.mensaje(
                    format!("clave de «{nombre}» rehecha: la anterior ya no vale"),
                    false,
                );
                self.desplazamiento_modal = 0;
                self.dialogo = Some(Dialogo::Agentes(Box::new(DialogoAgentes::Clave(
                    ClaveNueva {
                        nombre: nombre.to_string(),
                        clave: clave.clave,
                        prefijo: clave.prefijo,
                        rehecha: true,
                    },
                ))));
            }
            Ok(false) => {
                self.recargar_agentes();
                self.mensaje(
                    format!("la ficha de «{nombre}» ya está retirada: no se rehace su clave"),
                    true,
                );
            }
            Err(error) => self.mensaje(error.to_string(), true),
        }
    }

    fn retirar_ficha(&mut self, agente_id: i64, nombre: &str) {
        match self.almacen.retirar_agente(agente_id) {
            Ok(true) => {
                self.anotar(
                    crate::registro::AGENTE_RETIRADO,
                    None,
                    None,
                    nombre,
                    ResultadoRegistro::Ok,
                );
                self.recargar_agentes();
                self.mensaje(format!("agente «{nombre}» retirado"), false);
            }
            Ok(false) => {
                self.recargar_agentes();
                self.mensaje(format!("«{nombre}» ya estaba retirado"), true);
            }
            Err(error) => self.mensaje(error.to_string(), true),
        }
    }

    // ---------------------------------------------------------- X: cortar

    /// `X`: lo corta todo, sin confirmar (D482). Retira los permisos vigentes
    /// aquí y manda al servidor que corte lo pendiente y lo que corre; con el
    /// servidor caído, los permisos se retiran igual y no hay nada que cortar.
    /// Es el freno de emergencia: se intenta todo aunque algo falle.
    fn cortar_todo_agentes(&mut self) {
        // El resultado se conserva: si los permisos no se pudieron retirar, el
        // agente sigue con acceso y nada de lo que se diga después puede
        // parecer que el corte salió bien.
        let retirados: Result<usize, String> = self
            .almacen
            .cortar_permisos_agentes()
            .map_err(|error| texto_de_fuera(&error.to_string()));
        self.recargar_agentes();
        let plural = |permisos: usize| {
            if permisos == 1 {
                "1 permiso retirado".to_string()
            } else {
                format!("{permisos} permisos retirados")
            }
        };
        if !self.servidor_de_agentes_vivo() {
            match retirados {
                Ok(retirados) => {
                    self.anotar(
                        crate::registro::AGENTES_CORTADOS,
                        None,
                        None,
                        &format!("{retirados} permisos retirados · sin conexión con el servidor"),
                        ResultadoRegistro::Ok,
                    );
                    self.mensaje(
                        format!(
                            "Cortado: {} · sin conexión con el servidor: no hay nada pendiente \
                             que cortar",
                            plural(retirados)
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
                            "no se pudieron retirar los permisos: {motivo} · sin conexión con el \
                             servidor"
                        ),
                        ResultadoRegistro::Error,
                    );
                    self.mensaje(
                        format!(
                            "NO se retiraron los permisos: {motivo} · sin conexión con el \
                             servidor: no hay nada pendiente que cortar"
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
        let aviso = match &retirados {
            // El error no se pisa con «cortando…»: se queda en rojo hasta que
            // conteste el servidor, y entonces se repite con lo que cortó.
            Err(motivo) => Some(format!(
                "NO se retiraron los permisos: {motivo} · cortando lo pendiente…"
            )),
            Ok(_) => None,
        };
        self.agentes.cortes.insert(peticion_id, retirados);
        self.servidor
            .enviar(MensajeCliente::CortarAgentes { peticion_id });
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
            DialogoAgentes::Nuevo(mut formulario) => match formulario.manejar(&tecla) {
                AccionNuevo::Nada => {
                    self.reabrir_dialogo_agentes(DialogoAgentes::Nuevo(formulario))
                }
                AccionNuevo::Cancelar => {}
                AccionNuevo::Crear => self.crear_agente_desde(formulario),
            },
            DialogoAgentes::Clave(clave) => match tecla.code {
                // Solo `Esc` la cierra: la clave no vuelve, y un `↵` o una `q`
                // a destiempo no deben costar rehacerla.
                KeyCode::Esc => {}
                KeyCode::Char('c') | KeyCode::Char('C') => {
                    self.copiar_bloque_de_clave(&clave, false);
                    self.reabrir_dialogo_agentes(DialogoAgentes::Clave(clave));
                }
                KeyCode::Char('g') | KeyCode::Char('G') => {
                    self.copiar_bloque_de_clave(&clave, true);
                    self.reabrir_dialogo_agentes(DialogoAgentes::Clave(clave));
                }
                _ => self.reabrir_dialogo_agentes(DialogoAgentes::Clave(clave)),
            },
            DialogoAgentes::Permiso(mut formulario) => match formulario.manejar(&tecla) {
                AccionPermiso::Nada => {
                    self.reabrir_dialogo_agentes(DialogoAgentes::Permiso(formulario));
                }
                AccionPermiso::Cancelar => {}
                AccionPermiso::Dar => self.dar_permiso_desde(formulario),
            },
            DialogoAgentes::Salida(vista) => match tecla.code {
                KeyCode::Esc | KeyCode::Char('q') | KeyCode::Enter => {}
                _ => self.reabrir_dialogo_agentes(DialogoAgentes::Salida(vista)),
            },
        }
    }

    fn reabrir_dialogo_agentes(&mut self, dialogo: DialogoAgentes) {
        self.dialogo = Some(Dialogo::Agentes(Box::new(dialogo)));
    }
}

impl EstadoAgentes {
    /// El filtro del bloque con el foco.
    #[must_use]
    pub fn filtro_del_bloque(&self) -> &str {
        &self.filtros[self.bloque.indice()]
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
            texto_del_corte(3, 2, 1),
            "Cortado: 2 pendientes, 1 en curso · 3 permisos retirados"
        );
        assert_eq!(
            texto_del_corte(1, 1, 0),
            "Cortado: 1 pendiente, 0 en curso · 1 permiso retirado"
        );
        assert!(texto_del_corte(0, 0, 0).starts_with("Cortado: 0 pendientes, 0 en curso"));
    }

    #[test]
    fn la_fecha_de_un_permiso_se_lee_corta_y_sin_fecha_no_afirma_nada() {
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

    #[test]
    fn los_bloques_giran_en_los_dos_sentidos() {
        let mut bloque = BloqueAgentes::Peticiones;
        for _ in 0..4 {
            bloque = bloque.siguiente();
        }
        assert_eq!(bloque, BloqueAgentes::Peticiones);
        assert_eq!(bloque.anterior(), BloqueAgentes::Actividad);
        assert_eq!(BloqueAgentes::Permisos.indice(), 2);
    }

    #[test]
    fn los_ids_de_la_vista_estan_en_el_rango_de_los_agentes_y_no_se_repiten() {
        let mut estado = EstadoAgentes::default();
        let a = estado.nueva_peticion();
        let b = estado.nueva_peticion();
        assert!(a >= RANGO_AGENTES && b == a + 1);
        assert!(!estado.es_de_la_vista(a));
    }

    #[test]
    fn la_peticion_que_llega_se_sanea_sin_tocar_lo_demas() {
        let info = InfoPeticionAgente {
            id: RANGO_AGENTES + 1,
            agente: "cla\u{1b}ude".to_string(),
            host_id: 7,
            host: "web-01".to_string(),
            herramienta: "ejecutar".to_string(),
            modo: "shell".to_string(),
            resumen: "rm -rf /\u{7}".to_string(),
            creada_epoca: 5,
            caduca_epoca: 605,
            delibera: true,
            sudo: crate::agentes::peticiones::NecesidadSudo::ConClave,
            estado: EstadoPeticion::Pendiente,
            libre: false,
            sudo_libre: false,
            aviso_arranque: None,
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
    fn las_pendientes_no_incluyen_las_que_ya_corren() {
        let mut estado = EstadoAgentes::default();
        let base = InfoPeticionAgente {
            id: RANGO_AGENTES + 1,
            agente: "claude".to_string(),
            host_id: 1,
            host: "web-01".to_string(),
            herramienta: "ejecutar".to_string(),
            modo: "shell".to_string(),
            resumen: "df -h".to_string(),
            creada_epoca: 0,
            caduca_epoca: 600,
            delibera: false,
            sudo: crate::agentes::peticiones::NecesidadSudo::No,
            estado: EstadoPeticion::Pendiente,
            libre: false,
            sudo_libre: false,
            aviso_arranque: None,
        };
        let mut en_curso = base.clone();
        en_curso.id += 1;
        en_curso.estado = EstadoPeticion::EnCurso;
        estado.peticiones = vec![base, en_curso];
        assert_eq!(estado.pendientes().len(), 1);
        assert_eq!(estado.peticiones_visibles().len(), 1);
    }
}
