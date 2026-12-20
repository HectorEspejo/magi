//! Diálogos de aprobación de las peticiones de agente (Fase 18, informe §4.3,
//! §6.4-6.5 y §7.8): la orden entera, el diff con desplazamiento o la unidad y
//! la acción, con `Ctrl+K` como única tecla que aprueba (T41), `x` para
//! rechazar con un motivo, la contraseña de sudo si hace falta y la
//! deliberación MAGI cuando la petición ya deliberaba
//! (`PlanDeliberado::Agente`).
//!
//! Reglas que sigue este módulo:
//!
//! - El diálogo es el único contexto de lo que hay en vuelo (el detalle que
//!   pidió, la resolución): lleva fijados el id y los datos de la petición
//!   desde que llega el detalle y no relee el estado al confirmar (T33). Las
//!   respuestas de algo que ya no está en vuelo se descartan. Si la lista del
//!   servidor trae para la petición abierta otro aviso del arranque que el que
//!   enseña (otros cambios, otros procesos vivos u otro número), el diálogo
//!   queda obsoleto: se vuelve a abrir para verlo. Al aprobar, la resolución
//!   lleva el número del aviso que el diálogo tenía pintado (`aviso_n`), y el
//!   servidor no manda la contraseña si ya no es el vigente.
//! - Se apila sobre lo que esté abierto, nunca lo pisa (T48): su sitio puede ser
//!   el de arriba o uno de la pila, y los eventos lo buscan en los dos.
//! - La contraseña de sudo vive en `Zeroizing` con tope y sin realojar (no deja
//!   copias al crecer), nunca sale en `Debug` y viaja solo en
//!   `ResolverPeticionAgente.sudo`. Nunca llega al agente. La ventana no la
//!   comprueba aparte (`ComprobarSudo` es de Servicios y pasaría por
//!   `servicios.sh`): la prueba el servidor al aprobar, una vez y antes de
//!   ejecutar nada; si sudo la rechaza, la petición sigue pendiente
//!   (`Pendiente` con `necesita_sudo`) y el diálogo vuelve a pedirla, hasta
//!   [`INTENTOS_SUDO`] veces por petición.
//! - Una resolución se envía **una sola vez**: tras `Ctrl+K` el diálogo pasa a
//!   «aprobando…» y no admite otra tecla de aprobar hasta que llega la
//!   respuesta.
//! - Un diálogo en el que la persona escribe (la contraseña de sudo o el motivo
//!   del rechazo) **no se cierra solo**: si la petición deja de estar pendiente
//!   (el agente la cancela, caduca, la resuelve otra ventana) o cambia la
//!   conexión con el servidor, queda abierto y obsoleto
//!   ([`DialogoAprobacion::obsoleta`]): no aprueba, no rechaza, no comprueba ni
//!   acepta texto, y `Esc`, `↵` o `Ctrl+K` lo cierran sin más efecto. Cerrarlo
//!   bajo los dedos dejaba el resto de lo que se teclea como atajos de la vista
//!   de debajo (`X`, `x`, `D`, `R`, `q`...). Lo que se cierra solo sin tener
//!   nada escrito arma la guarda de teclas (`GuardaDeTeclas`, en la vista
//!   Agentes): unos instantes sin atajos de escribir.
//!
//! - Desde la Fase 18b, la misma `DialogoAprobacion` es la petición elegida del
//!   panel de agentes de la pestaña (`agentes_panel`), incrustada: los eventos
//!   la encuentran también ahí (`Sitio::PanelArriba`, `Sitio::PanelPila`), y
//!   cerrarla no cierra el panel (solo deja de haber elegida, que no se
//!   sustituye sola por la siguiente).
//! - Una petición de sudo con contraseña que llega **sin campo donde
//!   escribirla** (la contraseña está en la memoria de Servicios, o sudo ya la
//!   rechazó [`INTENTOS_SUDO`] veces) arma la guarda de teclas de su sitio (la
//!   del panel o la de la vista) al llegar el detalle, y lo mismo si se tecleaba
//!   mientras cargaba y lo que llega no tiene dónde escribir: quien teclea la
//!   contraseña de corrido, como se la pidió la barra, no la ve convertida en
//!   atajos. Cada tecla de escribir que no hace nada la renueva, y con la
//!   guarda activa `x` no pasa al motivo del rechazo: el resto de la
//!   contraseña acabaría en el motivo, que llega al agente (revisión de cierre
//!   de la 18b, C-1 y C-2).
//!
//! Los `peticion_id` de lo que manda esta ventana (detalle y resolución) salen
//! de su propio rango (`RANGO_APROBACIONES`), por
//! encima del de las peticiones de agente: así sus respuestas llegan a la
//! aplicación como eventos y no se confunden con las de otro subsistema.

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use zeroize::{Zeroize, Zeroizing};

use crate::agentes::peticiones::{
    DecisionAgente, DetallePeticionAgente, InfoPeticionAgente, NecesidadSudo, ResolucionAgente,
};
use crate::agentes::protocolo::{CodigoError, EstadoPeticion};
use crate::protocolo::{DeliberacionLanzada, MensajeCliente, MensajeServidor, Secreto};
use crate::ui::componentes::CampoTexto;
use crate::ui::disposicion::{Disposicion, Lista};

use super::agentes::GuardaDeTeclas;
use super::dialogo_magi::{PlanAgente, PlanDeliberado};
use super::servicios::MemoriaSudo;
use super::{App, Dialogo};

/// Primer `peticion_id` de lo que manda esta ventana en las aprobaciones de
/// agente (2^50 + 2^45): dentro del rango de los agentes, por encima de los de
/// las peticiones de agente (que asigna el servidor desde 2^50) y del tramo de
/// la vista Agentes (2^50 + 2^44).
pub const RANGO_APROBACIONES: u64 = crate::protocolo::RANGO_AGENTES + (1 << 45);

/// Donde acaba el tramo de esta ventana (2^50 + 2^46, donde empieza el de
/// `magi agentes cortar`): por encima viven el corte y la vía libre (2^50 +
/// 2^47), cuyas respuestas no son de un diálogo de aprobación.
pub const FIN_APROBACIONES: u64 = RANGO_APROBACIONES + (1 << 45);

// El rango de esta ventana queda por encima del de las peticiones de agente y
// por debajo del de la vía libre.
const _: () = assert!(RANGO_APROBACIONES > crate::protocolo::RANGO_AGENTES);
const _: () = assert!(FIN_APROBACIONES <= crate::protocolo::RANGO_LIBRE);

/// ¿Es de lo que manda esta ventana en las aprobaciones?
#[must_use]
pub fn es_de_aprobaciones(peticion_id: u64) -> bool {
    (RANGO_APROBACIONES..FIN_APROBACIONES).contains(&peticion_id)
}

/// Contador de los `peticion_id` de esta ventana. Solo necesitan ser únicos en
/// la conexión: un contador de proceso basta.
static SIGUIENTE_PETICION: AtomicU64 = AtomicU64::new(RANGO_APROBACIONES);

/// Largo máximo del motivo de rechazo, en caracteres (§7.14).
pub const MOTIVO_MAXIMO: usize = 500;

/// Tope de la contraseña de sudo, en bytes. El búfer se reserva entero al crear
/// el campo: así nunca se realoja y no deja copias sin borrar.
pub const SUDO_MAXIMO: usize = 256;

/// Contraseñas de sudo que el host puede rechazar en una petición antes de que
/// la ventana deje de mandarlas (como los tres intentos de Servicios). Cuentan
/// por petición, no por diálogo: cerrarlo y volver a abrirlo, o pasar por la
/// deliberación, no da más intentos (cada uno es un fallo de autenticación
/// para `faillock`).
pub const INTENTOS_SUDO: u8 = 3;

/// Por qué queda obsoleto un diálogo cuyo aviso del arranque cambió mientras
/// estaba abierto (lo cambió la aprobación de otra ventana, o el servidor al
/// comparar otra vez): lo que se aprobaría no es lo que se ve.
pub const RAZON_ARRANQUE_CAMBIADO: &str =
    "El arranque del host cambió desde que abriste la petición: vuelve a \
     abrirla para ver el aviso nuevo antes de aprobar.";

/// Tiempo tras el que `Esc` cierra un diálogo que espera la respuesta del
/// servidor. Antes no se puede: la resolución ya salió y no se retira.
pub const PLAZO_RESPUESTA: Duration = Duration::from_secs(30);

fn nueva_peticion() -> u64 {
    SIGUIENTE_PETICION.fetch_add(1, Ordering::Relaxed)
}

// ------------------------------------------------------------ contraseña

/// Campo de la contraseña de sudo: `Zeroizing` con tope y sin realojar.
pub struct CampoSecreto {
    texto: Zeroizing<String>,
    /// Posición del cursor, en caracteres.
    cursor: usize,
}

impl Default for CampoSecreto {
    fn default() -> Self {
        Self::nuevo()
    }
}

impl std::fmt::Debug for CampoSecreto {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("CampoSecreto(***)")
    }
}

impl CampoSecreto {
    pub fn nuevo() -> Self {
        Self {
            texto: Zeroizing::new(String::with_capacity(SUDO_MAXIMO)),
            cursor: 0,
        }
    }

    /// Caracteres escritos (para pintar los asteriscos).
    pub fn longitud(&self) -> usize {
        self.texto.chars().count()
    }

    pub fn esta_vacio(&self) -> bool {
        self.texto.is_empty()
    }

    pub fn cursor(&self) -> usize {
        self.cursor
    }

    fn byte_cursor(&self) -> usize {
        self.texto
            .char_indices()
            .nth(self.cursor)
            .map(|(indice, _)| indice)
            .unwrap_or(self.texto.len())
    }

    /// Inserta un carácter si es imprimible y cabe. Devuelve si lo insertó.
    pub fn insertar(&mut self, caracter: char) -> bool {
        if caracter.is_control() || self.texto.len() + caracter.len_utf8() > SUDO_MAXIMO {
            return false;
        }
        let byte = self.byte_cursor();
        self.texto.insert(byte, caracter);
        self.cursor += 1;
        true
    }

    /// Pega texto: ignora lo que no es imprimible y lo que no cabe. Devuelve si
    /// el campo lo consume (aunque no entre nada, para que no vaya a otro sitio).
    pub fn insertar_texto(&mut self, texto: &str) {
        for caracter in texto.chars() {
            self.insertar(caracter);
        }
    }

    fn retroceso(&mut self) {
        if self.cursor == 0 {
            return;
        }
        let byte = self.byte_cursor();
        if let Some((anterior, _)) = self.texto[..byte].char_indices().next_back() {
            self.texto.remove(anterior);
            self.cursor -= 1;
        }
    }

    fn suprimir(&mut self) {
        let byte = self.byte_cursor();
        if byte < self.texto.len() {
            self.texto.remove(byte);
        }
    }

    /// Una tecla de edición. Devuelve si la consumió.
    pub fn manejar_tecla(&mut self, tecla: &KeyEvent) -> bool {
        let control = tecla.modifiers.contains(KeyModifiers::CONTROL);
        match tecla.code {
            KeyCode::Char(caracter) if !control => {
                self.insertar(caracter);
                true
            }
            KeyCode::Backspace => {
                self.retroceso();
                true
            }
            KeyCode::Delete => {
                self.suprimir();
                true
            }
            KeyCode::Left => {
                self.cursor = self.cursor.saturating_sub(1);
                true
            }
            KeyCode::Right => {
                self.cursor = (self.cursor + 1).min(self.longitud());
                true
            }
            KeyCode::Home => {
                self.cursor = 0;
                true
            }
            KeyCode::End => {
                self.cursor = self.longitud();
                true
            }
            _ => false,
        }
    }

    /// Saca la contraseña del campo (que queda vacío, con su búfer propio).
    pub fn tomar(&mut self) -> Zeroizing<String> {
        let sacada = std::mem::take(&mut *self.texto);
        self.texto = Zeroizing::new(String::with_capacity(SUDO_MAXIMO));
        self.cursor = 0;
        Zeroizing::new(sacada)
    }

    /// Borra el contenido (y su memoria).
    pub fn limpiar(&mut self) {
        self.texto.zeroize();
        self.cursor = 0;
    }
}

/// Lo que el diálogo sabe de la contraseña de sudo de la petición.
#[derive(Default)]
pub struct SudoAprobacion {
    pub necesidad: NecesidadSudo,
    pub campo: CampoSecreto,
    /// El foco está en el campo de la contraseña (si se ve).
    pub foco: bool,
    /// Hay una contraseña vigente en la memoria de Servicios para este host: no
    /// se pide.
    pub en_memoria: bool,
    /// Contraseñas que sudo ya rechazó en esta petición (de
    /// [`INTENTOS_SUDO`]).
    pub intentos: u8,
    /// Sin más intentos: no se puede aprobar (sí rechazar).
    pub bloqueado: bool,
    pub error: Option<String>,
    /// La contraseña escrita que viaja en la aprobación en vuelo. Si el
    /// servidor la acepta con «solo esta orden», pasa a la memoria de
    /// Servicios (como en la F18); si sudo la rechaza o la petición acaba de
    /// otra forma, se pone a cero con el diálogo.
    enviada: Option<Zeroizing<String>>,
    /// La aprobación en vuelo lleva la contraseña de la memoria de Servicios:
    /// si sudo la rechaza, se olvida de la memoria.
    de_memoria: bool,
}

/// El depurado no enseña nunca una contraseña: ni la escrita ni la que viaja
/// en la aprobación.
impl std::fmt::Debug for SudoAprobacion {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SudoAprobacion")
            .field("necesidad", &self.necesidad)
            .field("campo", &self.campo)
            .field("foco", &self.foco)
            .field("en_memoria", &self.en_memoria)
            .field("intentos", &self.intentos)
            .field("bloqueado", &self.bloqueado)
            .field("error", &self.error)
            .field("enviada", &self.enviada.is_some())
            .field("de_memoria", &self.de_memoria)
            .finish()
    }
}

impl SudoAprobacion {
    fn de(necesidad: NecesidadSudo, en_memoria: bool) -> Self {
        Self {
            necesidad,
            foco: necesidad == NecesidadSudo::ConClave && !en_memoria,
            en_memoria,
            ..Self::default()
        }
    }

    /// ¿Hace falta enseñar el campo? Con la contraseña en memoria o sin más
    /// intentos, no.
    pub fn campo_visible(&self) -> bool {
        self.necesidad == NecesidadSudo::ConClave && !self.en_memoria && !self.bloqueado
    }

    /// Cuenta los intentos que ya rechazó sudo en esta petición: con
    /// [`INTENTOS_SUDO`], el diálogo ya no manda ninguna contraseña (si no
    /// hace falta contraseña, no hay nada que bloquear).
    fn con_intentos(&mut self, intentos: u8) {
        self.intentos = intentos;
        if intentos >= INTENTOS_SUDO && self.necesidad == NecesidadSudo::ConClave {
            self.bloqueado = true;
            self.foco = false;
            self.campo.limpiar();
            self.error = Some(format!(
                "sudo rechazó la contraseña {INTENTOS_SUDO} veces: no se puede aprobar (x la \
                 rechaza)"
            ));
        }
    }

    /// Pone a cero lo que viajaba en la aprobación.
    fn soltar_enviada(&mut self) {
        self.enviada = None;
        self.de_memoria = false;
    }
}

// --------------------------------------------------------------- diálogo

/// En qué punto está el diálogo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FaseAprobacion {
    /// Pidió el detalle y espera la respuesta.
    Cargando,
    /// Enseña la petición: `Ctrl+K` aprueba, `x` rechaza, `Esc` la deja.
    Revisando,
    /// Escribe el motivo del rechazo (opcional).
    Motivo,
    /// La petición delibera (MAGI) y antes hace falta la contraseña de sudo.
    PideSudo,
    /// Aprobación enviada, esperando la respuesta (no admite otra tecla de
    /// aprobar).
    Aprobando,
    /// Rechazo enviado, esperando la respuesta.
    Rechazando,
    /// Solo mirar (desde la deliberación MAGI, `v`): sin teclas que cambien nada.
    Lectura,
}

/// El diálogo de aprobación abierto de una petición (fijados su id y sus datos,
/// T33: no relee el estado al confirmar).
#[derive(Debug)]
pub struct DialogoAprobacion {
    /// El id de la petición de agente (rango 2^50).
    pub peticion: u64,
    pub fase: FaseAprobacion,
    /// Lo que enseña el diálogo, tal como llegó (nunca se relee).
    pub detalle: Option<Box<DetallePeticionAgente>>,
    /// Primer renglón visible de la orden, el diff o el comando (un renglón es
    /// una fila de pantalla: una línea larga ocupa varios).
    pub desplazamiento: usize,
    /// Líneas de la orden, el diff o el comando (se cuentan una vez).
    pub lineas: usize,
    /// El último renglón de la región llegó a pintarse (lo apunta el pintado).
    /// La lectura de un sensible no se aprueba sin él: lo que se aprueba es la
    /// ruta y el fichero al que apunta, que va debajo.
    pub final_visto: bool,
    pub sudo: SudoAprobacion,
    /// El motivo del rechazo que se escribe.
    pub motivo: CampoTexto,
    /// Un aviso o error del propio diálogo (por ejemplo, sin servidor).
    pub aviso: Option<String>,
    /// Con vía libre y sudo (`sudo_libre`): el permiso vale «hasta que acabe la
    /// ventana» (`sudo_hasta_fin`). Empieza en `false`: «solo esta orden», lo
    /// que se da por defecto; lo cambian `←` `→` y espacio fuera del campo de
    /// la contraseña.
    pub hasta_fin: bool,
    /// La petición ya no se puede aprobar ni rechazar (el agente la canceló,
    /// caducó, la resolvió otra ventana, la conexión con el servidor cambió...)
    /// y el diálogo sigue abierto porque la persona tenía algo a medias (la
    /// contraseña de sudo o el motivo del rechazo): cerrarlo bajo sus dedos
    /// dejaría el resto de lo que teclea como atajos de la vista de debajo. Es
    /// la razón que se enseña. Obsoleto no aprueba, no rechaza ni acepta
    /// texto: `Esc`, `↵` o `Ctrl+K` lo cierran sin más efecto. También queda
    /// obsoleto (siempre, escriba o no) si el aviso del arranque de la petición
    /// cambió mientras estaba abierto (`arranque_cambiado`).
    pub obsoleta: Option<String>,
    /// Quedó obsoleto porque el aviso del arranque cambió: la petición sigue
    /// pendiente y hay que volver a abrirla para verlo.
    pub arranque_cambiado: bool,
    /// El `peticion_id` de lo que está en vuelo (el detalle o la resolución).
    espera: Option<u64>,
    enviada_en: Option<Instant>,
    /// Se tecleó algo de escribir mientras cargaba (se tragó): si lo que llega
    /// no tiene dónde escribirlo, se arma la guarda de teclas del sitio.
    tecleado_al_cargar: bool,
}

fn contar_lineas(detalle: &DetallePeticionAgente) -> usize {
    detalle
        .orden
        .as_deref()
        .or(detalle.diff.as_deref())
        .or(detalle.comando.as_deref())
        .map_or(0, |texto| texto.lines().count())
}

impl DialogoAprobacion {
    fn nuevo(peticion: u64, fase: FaseAprobacion) -> Self {
        Self {
            peticion,
            fase,
            detalle: None,
            desplazamiento: 0,
            lineas: 0,
            final_visto: false,
            sudo: SudoAprobacion::default(),
            motivo: CampoTexto::default(),
            aviso: None,
            hasta_fin: false,
            obsoleta: None,
            arranque_cambiado: false,
            espera: None,
            enviada_en: None,
            tecleado_al_cargar: false,
        }
    }

    /// Un diálogo que ha pedido el detalle y lo espera.
    fn cargando(peticion: u64, espera: u64) -> Self {
        let mut dialogo = Self::nuevo(peticion, FaseAprobacion::Cargando);
        dialogo.espera = Some(espera);
        dialogo
    }

    /// Un diálogo de solo lectura de lo que se está deliberando (`v`).
    pub fn de_lectura(detalle: DetallePeticionAgente) -> Self {
        let mut dialogo = Self::nuevo(detalle.peticion, FaseAprobacion::Lectura);
        dialogo.lineas = contar_lineas(&detalle);
        dialogo.detalle = Some(Box::new(detalle));
        dialogo
    }

    /// El diálogo de una aprobación que sale de la deliberación MAGI: ya está
    /// enviada y solo espera la respuesta. No guarda la deliberación: su fila
    /// la cierra el servidor (D505).
    fn resolviendo(detalle: DetallePeticionAgente, espera: u64) -> Self {
        let mut dialogo = Self::nuevo(detalle.peticion, FaseAprobacion::Aprobando);
        dialogo.lineas = contar_lineas(&detalle);
        dialogo.detalle = Some(Box::new(detalle));
        dialogo.espera = Some(espera);
        dialogo.enviada_en = Some(Instant::now());
        dialogo
    }

    /// Pone el detalle recibido y deja el diálogo en revisión.
    fn poner_detalle(&mut self, detalle: DetallePeticionAgente, en_memoria: bool) {
        self.lineas = contar_lineas(&detalle);
        self.sudo = SudoAprobacion::de(detalle.sudo, en_memoria);
        self.detalle = Some(Box::new(detalle));
        self.fase = FaseAprobacion::Revisando;
        self.hasta_fin = false;
        self.desplazamiento = 0;
        self.final_visto = false;
        self.espera = None;
    }

    /// ¿Espera la respuesta del servidor desde hace más del plazo?
    pub fn espera_vencida(&self) -> bool {
        self.enviada_en
            .is_some_and(|enviada| enviada.elapsed() >= PLAZO_RESPUESTA)
    }

    /// ¿Está la persona escribiendo (o a punto de escribir) algo en el diálogo?
    /// El motivo del rechazo y la contraseña de sudo, si el campo se ve: es lo
    /// que no se puede dejar caer en la vista de debajo si el diálogo se cierra
    /// solo.
    pub fn pide_texto(&self) -> bool {
        self.fase == FaseAprobacion::Motivo
            || (matches!(
                self.fase,
                FaseAprobacion::Revisando | FaseAprobacion::PideSudo
            ) && self.sudo.campo_visible())
    }

    /// ¿Necesita la contraseña de sudo sin campo donde escribirla? (Está en la
    /// memoria de Servicios, o sudo ya la rechazó [`INTENTOS_SUDO`] veces.)
    /// Es el caso en que quien viene de la barra («pide sudo») teclea su
    /// contraseña y las letras no tienen campo que las reciba.
    #[must_use]
    pub fn sudo_sin_campo(&self) -> bool {
        self.obsoleta.is_none()
            && matches!(
                self.fase,
                FaseAprobacion::Revisando | FaseAprobacion::PideSudo
            )
            && self.sudo.necesidad == NecesidadSudo::ConClave
            && !self.sudo.campo_visible()
    }

    /// Recién llegado el detalle: ¿hay que armar la guarda de teclas del sitio?
    /// Sí si necesita la contraseña de sudo y no hay campo (lo que se teclee de
    /// corrido caería en los atajos), o si se tecleó mientras cargaba y lo que
    /// llega no recibe texto. Lo tecleado al cargar se olvida aquí.
    fn armar_guarda_al_llegar(&mut self) -> bool {
        let tecleado = std::mem::take(&mut self.tecleado_al_cargar);
        self.sudo_sin_campo() || (tecleado && !escribe_o_obsoleta(self))
    }

    /// ¿Pide el permiso de sudo de una vía libre (las dos opciones)?
    #[must_use]
    pub fn pide_permiso_libre(&self) -> bool {
        self.detalle
            .as_deref()
            .is_some_and(|detalle| detalle.sudo_libre)
    }

    /// Marca el diálogo como obsoleto: ya no se puede aprobar ni rechazar. Lo
    /// escrito se pone a cero y no se envía (ni la contraseña ni el motivo);
    /// queda en pantalla con su `razon` hasta que la persona lo cierre.
    pub fn marcar_obsoleta(&mut self, razon: impl Into<String>) {
        self.obsoleta = Some(razon.into());
        self.sudo.campo.limpiar();
        self.sudo.soltar_enviada();
        self.sudo.foco = false;
        self.motivo = CampoTexto::default();
        self.espera = None;
    }

    /// Lo marca obsoleto porque el aviso del arranque cambió.
    fn marcar_arranque_cambiado(&mut self) {
        self.marcar_obsoleta(RAZON_ARRANQUE_CAMBIADO);
        self.arranque_cambiado = true;
    }

    /// El campo con el foco que acepta texto, si lo hay.
    fn campo_de_texto(&mut self) -> Option<CampoQueEscribe<'_>> {
        if self.obsoleta.is_some() {
            return None;
        }
        match self.fase {
            FaseAprobacion::Motivo => Some(CampoQueEscribe::Motivo(&mut self.motivo)),
            FaseAprobacion::Revisando | FaseAprobacion::PideSudo
                if self.sudo.campo_visible() && self.sudo.foco =>
            {
                Some(CampoQueEscribe::Sudo(&mut self.sudo.campo))
            }
            _ => None,
        }
    }

    /// ¿Lo que se pegue ahora va a la contraseña de sudo? (El pegado la borra de
    /// la memoria al copiarla.)
    pub fn pega_secreto(&self) -> bool {
        self.obsoleta.is_none()
            && matches!(
                self.fase,
                FaseAprobacion::Revisando | FaseAprobacion::PideSudo
            )
            && self.sudo.campo_visible()
            && self.sudo.foco
    }

    /// Pegar texto en el campo con el foco (la contraseña de sudo, el motivo).
    pub fn pegar_texto(&mut self, texto: &str) -> bool {
        match self.campo_de_texto() {
            Some(CampoQueEscribe::Motivo(campo)) => {
                insertar_motivo(campo, texto);
                true
            }
            Some(CampoQueEscribe::Sudo(campo)) => {
                campo.insertar_texto(texto);
                true
            }
            None => false,
        }
    }
}

enum CampoQueEscribe<'a> {
    Motivo(&'a mut CampoTexto),
    Sudo(&'a mut CampoSecreto),
}

/// Inserta texto en el motivo: sin caracteres de control (los saltos de línea
/// pasan a espacios) y hasta `MOTIVO_MAXIMO` caracteres.
fn insertar_motivo(campo: &mut CampoTexto, texto: &str) {
    for caracter in texto.chars() {
        if campo.texto.chars().count() >= MOTIVO_MAXIMO {
            return;
        }
        match caracter {
            '\n' | '\r' | '\t' => campo.insertar(' '),
            otro if otro.is_control() => {}
            otro => campo.insertar(otro),
        }
    }
}

/// Qué hace el diálogo tras una tecla.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Siguiente {
    Seguir,
    Cerrar,
}

/// Dónde está un diálogo de aprobación: arriba o en la pila, suelto o como la
/// petición elegida del panel de agentes de la pestaña (Fase 18b, §6.2), que es
/// la misma `DialogoAprobacion` incrustada. Cerrar la de un panel no cierra el
/// panel: solo deja de haber petición elegida.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Sitio {
    Arriba,
    Pila(usize),
    /// La elegida del panel de agentes que está arriba.
    PanelArriba,
    /// La elegida del panel de agentes que está en la pila, en esa posición.
    PanelPila(usize),
}

impl Sitio {
    /// ¿Es la elegida de un panel de agentes?
    fn es_de_panel(self) -> bool {
        matches!(self, Sitio::PanelArriba | Sitio::PanelPila(_))
    }
}

/// La tecla con la que se baja hasta el final de lo que se aprueba: `↓` en el
/// diálogo y `PgDn` en el panel de la pestaña (allí `↑` `↓` eligen petición).
fn tecla_de_bajar(en_panel: bool) -> &'static str {
    if en_panel {
        "PgDn"
    } else {
        "↓"
    }
}

/// ¿Es una pulsación de escribir? Letras sin `Ctrl`, `↵`, `Esc`, borrar,
/// suprimir y `⇥`: las que trata la guarda de teclas (`GuardaDeTeclas`, en la
/// vista Agentes, con la misma lista). Las flechas, las teclas de función y lo
/// que lleva `Ctrl` no.
#[must_use]
pub(crate) fn es_de_escribir(tecla: &KeyEvent) -> bool {
    super::agentes::GuardaDeTeclas::es_de_escribir(tecla)
}

/// Lo que dice la barra cuando una petición de sudo sin campo se traga lo que
/// se teclea (para que quien escribe la contraseña sepa por qué no sale).
#[must_use]
pub(crate) fn por_que_no_se_escribe(dialogo: &DialogoAprobacion) -> String {
    if dialogo.sudo.en_memoria {
        "la contraseña de sudo está en memoria: no hace falta escribirla (Ctrl+K aprueba)"
            .to_string()
    } else {
        format!(
            "sudo ya rechazó la contraseña {INTENTOS_SUDO} veces: no se puede aprobar ni hace \
             falta escribirla"
        )
    }
}

/// ¿Escribe la persona en la petición elegida, o está obsoleta? Entonces sus
/// teclas son de la elegida (letras incluidas) y no atajos del panel: el motivo
/// del rechazo, la contraseña de sudo con el foco (en la revisión) o a la
/// vista (en el paso de la contraseña de lo que delibera).
#[must_use]
pub(crate) fn escribe_o_obsoleta(dialogo: &DialogoAprobacion) -> bool {
    dialogo.obsoleta.is_some()
        || dialogo.fase == FaseAprobacion::Motivo
        || (dialogo.fase == FaseAprobacion::PideSudo && dialogo.sudo.campo_visible())
        || (dialogo.fase == FaseAprobacion::Revisando
            && dialogo.sudo.campo_visible()
            && dialogo.sudo.foco)
}

/// ¿Hay algo escrito en la elegida que se perdería al elegir otra? La
/// contraseña de sudo (si se ve) o el motivo del rechazo que se está
/// escribiendo. Lo de una obsoleta ya se puso a cero.
#[must_use]
pub(crate) fn tiene_texto_a_medias(dialogo: &DialogoAprobacion) -> Option<&'static str> {
    if dialogo.obsoleta.is_some() {
        return None;
    }
    if dialogo.fase == FaseAprobacion::Motivo && !dialogo.motivo.texto.is_empty() {
        return Some("tienes el motivo a medias: ↵ rechaza y Esc vuelve a la petición");
    }
    if dialogo.sudo.campo_visible() && !dialogo.sudo.campo.esta_vacio() {
        return Some("tienes la contraseña a medias: Esc cierra el panel y la descarta");
    }
    None
}

// ------------------------------------------------------------ App

impl App {
    /// Pide el detalle de una petición pendiente y abre su diálogo de
    /// aprobación sobre lo que esté abierto. Si el detalle trae `plan`, abre en
    /// su lugar la deliberación MAGI. La petición ya abierta (arriba o en la
    /// pila) no se abre dos veces.
    #[doc(hidden)]
    pub fn revisar_peticion_agente(&mut self, peticion: u64) {
        if self.avisar_si_no_hay_servidor() {
            return;
        }
        // Un diálogo obsoleto (de una petición que ya no está) no cuenta: el
        // número puede ser el de una petición nueva.
        let ya_abierta = self
            .sitio_aprobacion(|dialogo| dialogo.peticion == peticion && dialogo.obsoleta.is_none())
            .is_some()
            || matches!(
                self.deliberacion.as_ref().map(|abierta| &abierta.plan),
                Some(PlanDeliberado::Agente(plan)) if plan.peticion == peticion
            );
        if ya_abierta {
            self.mensaje("esa petición ya está abierta", false);
            return;
        }
        let espera = nueva_peticion();
        self.servidor.enviar(MensajeCliente::PedirDetallePeticion {
            peticion_id: espera,
            peticion,
        });
        self.mostrar_dialogo_servidor(Dialogo::Aprobacion(Box::new(DialogoAprobacion::cargando(
            peticion, espera,
        ))));
        self.sucio = true;
    }

    /// La petición elegida del panel de agentes de la pestaña: pide su detalle
    /// y devuelve la misma `DialogoAprobacion` de la vista, cargando, para
    /// incrustarla en el panel (los eventos la encuentran en `Sitio::PanelArriba`
    /// o `Sitio::PanelPila`). Lo que delibera abre la deliberación MAGI cuando
    /// llega el detalle, encima del panel. Sin servidor no pide nada (lo dice
    /// la barra) y no hay elegida.
    pub(crate) fn pedir_detalle_en_panel(
        &mut self,
        peticion: u64,
    ) -> Option<Box<DialogoAprobacion>> {
        if self.avisar_si_no_hay_servidor() {
            return None;
        }
        let espera = nueva_peticion();
        self.servidor.enviar(MensajeCliente::PedirDetallePeticion {
            peticion_id: espera,
            peticion,
        });
        self.sucio = true;
        Some(Box::new(DialogoAprobacion::cargando(peticion, espera)))
    }

    /// Tras pintar: si lo que está arriba es el detalle de lo que delibera una
    /// petición de agente (abierto con `v`) y su orden, su diff o su comando
    /// llegaron a pintarse (la región registró su ventana), la deliberación de
    /// esa petición pasa a poder aprobarse con `Ctrl+K`. Si el detalle no se
    /// pudo pintar (sin sitio, o una cabecera que lo tapa), no cuenta como
    /// visto: no se aprueba lo que no se ha visto.
    ///
    /// También apunta en el diálogo de arriba si su región llegó a pintarse
    /// hasta el último renglón (`final_visto`): la lectura de un sensible lo
    /// exige, en la revisión y en el detalle, porque lo que se aprueba es la
    /// ruta y el fichero al que apunta, que va debajo.
    pub(crate) fn detalle_visto_tras_pintar(&mut self, disposicion: &Disposicion) {
        if let Some(Dialogo::Retencion(dialogo)) = self.dialogo.as_mut() {
            if let Some(ventana) = disposicion.lista(Lista::Modal) {
                dialogo.desplazamiento = ventana.inicio;
                if ventana.filas > 0 && ventana.inicio + ventana.filas >= ventana.total {
                    dialogo.final_visto = true;
                }
            }
            return;
        }
        // La elegida del panel de agentes de arriba: su región se pinta
        // incrustada y se registra igual (`Lista::Modal`). Y las filas de su
        // resumen FIN que se pintaron, que se juntan con las de antes: al
        // cerrarlo, solo se da por visto el resumen pintado entero.
        if let Some(Dialogo::PanelAgentes(panel)) = self.dialogo.as_mut() {
            if !disposicion.aviso {
                panel.apuntar_fin_pintado(&disposicion.fin_pintado);
            }
            if let (Some(elegida), Some(ventana)) =
                (panel.elegida.as_mut(), disposicion.lista(Lista::Modal))
            {
                if ventana.inicio + ventana.filas >= ventana.total {
                    elegida.final_visto = true;
                }
            }
            return;
        }
        let Some(Dialogo::Aprobacion(dialogo)) = self.dialogo.as_mut() else {
            return;
        };
        let Some(ventana) = disposicion.lista(Lista::Modal) else {
            return;
        };
        if ventana.inicio + ventana.filas >= ventana.total {
            dialogo.final_visto = true;
        }
        if dialogo.fase != FaseAprobacion::Lectura {
            return;
        }
        let peticion = dialogo.peticion;
        let exige_el_final = dialogo
            .detalle
            .as_deref()
            .is_some_and(crate::ui::agentes_aprobacion::hay_que_verla_entera);
        if exige_el_final && !dialogo.final_visto {
            return;
        }
        if let Some(abierta) = self.deliberacion.as_mut() {
            if matches!(&abierta.plan, PlanDeliberado::Agente(plan) if plan.peticion == peticion) {
                abierta.detalle_visto = true;
            }
        }
    }

    /// Abre un diálogo de solo lectura con el detalle de lo que se delibera.
    pub(super) fn ver_detalle_agente(&mut self, detalle: DetallePeticionAgente) {
        self.mostrar_dialogo_servidor(Dialogo::Aprobacion(Box::new(
            DialogoAprobacion::de_lectura(detalle),
        )));
        self.sucio = true;
    }

    /// Eventos del servidor que son de un diálogo de aprobación (`DetallePeticion`,
    /// `PeticionAgenteResuelta`, un `Error` de sus peticiones...). Devuelve
    /// `true` si consume el mensaje. `PeticionesAgente` la mira (por si la
    /// petición del diálogo desaparece o cambia su aviso del arranque) y la deja
    /// pasar: la vista la necesita.
    pub(crate) fn evento_aprobacion_agente(&mut self, mensaje: &MensajeServidor) -> bool {
        match mensaje {
            MensajeServidor::DetallePeticion {
                peticion_id,
                detalle,
            } => self.detalle_recibido(*peticion_id, detalle.as_ref()),
            MensajeServidor::PeticionAgenteResuelta {
                peticion_id,
                peticion,
                resolucion,
            } => self.resolucion_recibida(*peticion_id, *peticion, resolucion),
            // Esta ventana ya no comprueba contraseñas con `ComprobarSudo`: una
            // respuesta de su rango no tiene dueño y se descarta; las demás
            // son de Servicios.
            MensajeServidor::SudoComprobado { peticion_id, .. } => es_de_aprobaciones(*peticion_id),
            MensajeServidor::Error {
                mensaje,
                peticion_id: Some(peticion_id),
            } if es_de_aprobaciones(*peticion_id) => {
                self.error_de_aprobacion(*peticion_id, mensaje)
            }
            MensajeServidor::PeticionesAgente { lista } => {
                self.peticiones_vistas(lista);
                false
            }
            // Un servidor (o una conexión) nuevo: sus ids de petición vuelven a
            // empezar y nada de lo que estaba abierto es de él.
            MensajeServidor::Bienvenida { .. } => {
                self.cerrar_aprobaciones_de_agentes("conexión nueva con el servidor", true);
                false
            }
            _ => false,
        }
    }

    /// Cierra todo lo que esperaba a una petición de agente de la conexión
    /// anterior: los diálogos de aprobación (el de arriba y los de la pila) y la
    /// deliberación MAGI de una petición de agente. Los ids de petición del
    /// servidor vuelven a empezar con cada proceso: un diálogo que sobreviviera
    /// aprobaría con `Ctrl+K` una petición nueva con el mismo id que nadie ha
    /// visto. La fila de DELIBERACIONES de una aprobación que ya iba en vuelo
    /// («aprobando…») no se toca: la cierra solo el servidor (D505), que pudo
    /// seguir vivo y ejecutarla aunque esta ventana perdiera la conexión; si
    /// nadie la cierra, queda sin resultado y la vista dice «sin confirmar». Una
    /// deliberación aún abierta no tiene fila (se crea con `Ctrl+K`).
    ///
    /// Un diálogo en el que la persona está escribiendo (la contraseña de sudo o
    /// el motivo del rechazo) **no se cierra**: se marca obsoleto
    /// ([`DialogoAprobacion::marcar_obsoleta`]) y sigue en su sitio, sin poder
    /// aprobar ni rechazar nada, hasta que ella lo cierre. Cerrarlo dejaría el
    /// resto de lo que teclea como atajos de la vista de debajo. Lo demás que se
    /// cierra arma la guarda de teclas (`GuardaDeTeclas`, en la vista Agentes).
    ///
    /// Con `restaurar`, lo que había debajo del de arriba vuelve a la vista; sin
    /// él (al caer el servidor), el diálogo de SERVIDOR CAÍDO ocupará su sitio y
    /// lo de la pila (también el obsoleto, que pasa a la pila) vuelve al
    /// cerrarlo.
    pub(crate) fn cerrar_aprobaciones_de_agentes(&mut self, motivo: &str, restaurar: bool) {
        let razon = format!("{motivo}: la petición era de la conexión anterior");
        let mut cerradas = 0usize;
        let mut conservadas = 0usize;
        // Lo que se queda: lo que ya era obsoleto y lo que tiene algo a medias.
        let se_queda =
            |dialogo: &DialogoAprobacion| dialogo.obsoleta.is_some() || dialogo.pide_texto();
        if let Some(Dialogo::Aprobacion(dialogo)) = self.dialogo.as_mut() {
            if se_queda(dialogo) {
                if dialogo.obsoleta.is_none() {
                    dialogo.marcar_obsoleta(razon.clone());
                }
                conservadas += 1;
            } else if let Some(Dialogo::Aprobacion(_)) = self.dialogo.take() {
                cerradas += 1;
            }
        }
        for dialogo in std::mem::take(&mut self.pila_dialogos) {
            match dialogo {
                Dialogo::Aprobacion(mut dialogo) => {
                    if se_queda(&dialogo) {
                        if dialogo.obsoleta.is_none() {
                            dialogo.marcar_obsoleta(razon.clone());
                        }
                        conservadas += 1;
                        self.pila_dialogos.push(Dialogo::Aprobacion(dialogo));
                    } else {
                        cerradas += 1;
                    }
                }
                otro => self.pila_dialogos.push(otro),
            }
        }
        // La elegida de un panel de agentes (arriba o en la pila), con la misma
        // regla; el panel no se cierra, y la que se quita sin nada escrito arma
        // su guarda (como un cierre que no pidió la persona).
        let ahora = Instant::now();
        let mut panel_con_algo_escrito_arriba = false;
        let paneles = self
            .dialogo
            .iter_mut()
            .map(|dialogo| (true, dialogo))
            .chain(
                self.pila_dialogos
                    .iter_mut()
                    .map(|dialogo| (false, dialogo)),
            );
        for (arriba, dialogo) in paneles {
            let Dialogo::PanelAgentes(panel) = dialogo else {
                continue;
            };
            let Some(elegida) = panel.elegida.as_mut() else {
                continue;
            };
            if se_queda(elegida) {
                if elegida.obsoleta.is_none() {
                    elegida.marcar_obsoleta(razon.clone());
                }
                conservadas += 1;
                panel_con_algo_escrito_arriba |= arriba;
            } else {
                panel.elegida = None;
                panel.cargar_al_elegir = false;
                panel.guarda.armar(ahora);
                cerradas += 1;
            }
        }
        // Sin restaurar, otro diálogo ocupará el sitio del de arriba: el que se
        // queda pasa a la pila para volver cuando aquel se cierre (también el
        // panel de agentes con su elegida obsoleta).
        if !restaurar
            && (matches!(self.dialogo, Some(Dialogo::Aprobacion(_)))
                || panel_con_algo_escrito_arriba)
        {
            if let Some(dialogo) = self.dialogo.take() {
                self.pila_dialogos.push(dialogo);
            }
        }
        if matches!(
            self.deliberacion.as_ref().map(|abierta| &abierta.plan),
            Some(PlanDeliberado::Agente(_))
        ) {
            self.deliberacion = None;
            cerradas += 1;
            // El panel aparcado debajo vuelve (con su guarda: lo que se
            // tecleaba para la deliberación no cae en sus atajos). Sin
            // restaurar (el servidor cayó), no tenía nada escrito: se suelta.
            if restaurar {
                if self.desaparcar_panel_agentes() {
                    if let Some(panel) = self.panel_agentes_mut() {
                        panel.guarda.armar(ahora);
                    }
                }
            } else {
                self.agentes.panel_aparcado = None;
            }
        }
        if cerradas > 0 {
            self.agentes.guarda.armar(Instant::now());
        }
        if cerradas > 0 || conservadas > 0 {
            let texto = if conservadas > 0 {
                format!(
                    "{motivo}: las aprobaciones de agente abiertas ya no valen; la que tenía algo \
                     escrito sigue abierta sin poder aprobar ni rechazar (Esc la cierra y no se \
                     envía nada)"
                )
            } else {
                format!(
                    "{motivo}: se cerraron las aprobaciones de agente que estaban abiertas; \
                     vuelve a revisarlas en la vista Agentes (F11)"
                )
            };
            self.mensaje(texto, true);
            if restaurar {
                self.restaurar_dialogo_apilado();
            }
            self.sucio = true;
        }
    }

    // ------------------------------------------------------------ sitios

    /// Dónde está el diálogo de aprobación (suelto o la elegida de un panel de
    /// agentes) que cumple `es`: primero arriba y después en la pila.
    fn sitio_aprobacion(&self, es: impl Fn(&DialogoAprobacion) -> bool) -> Option<Sitio> {
        match &self.dialogo {
            Some(Dialogo::Aprobacion(dialogo)) if es(dialogo) => return Some(Sitio::Arriba),
            Some(Dialogo::PanelAgentes(panel)) if panel.elegida.as_deref().is_some_and(&es) => {
                return Some(Sitio::PanelArriba);
            }
            _ => {}
        }
        self.pila_dialogos
            .iter()
            .enumerate()
            .find_map(|(indice, dialogo)| match dialogo {
                Dialogo::Aprobacion(abierto) if es(abierto) => Some(Sitio::Pila(indice)),
                Dialogo::PanelAgentes(panel) if panel.elegida.as_deref().is_some_and(&es) => {
                    Some(Sitio::PanelPila(indice))
                }
                _ => None,
            })
    }

    /// El panel de agentes de un sitio de panel, sin sacarlo.
    fn panel_en(&self, sitio: Sitio) -> Option<&crate::app::agentes_panel::PanelAgentes> {
        let dialogo = match sitio {
            Sitio::PanelArriba => self.dialogo.as_ref(),
            Sitio::PanelPila(indice) => self.pila_dialogos.get(indice),
            Sitio::Arriba | Sitio::Pila(_) => None,
        };
        match dialogo {
            Some(Dialogo::PanelAgentes(panel)) => Some(panel),
            _ => None,
        }
    }

    fn panel_en_mut(
        &mut self,
        sitio: Sitio,
    ) -> Option<&mut crate::app::agentes_panel::PanelAgentes> {
        let dialogo = match sitio {
            Sitio::PanelArriba => self.dialogo.as_mut(),
            Sitio::PanelPila(indice) => self.pila_dialogos.get_mut(indice),
            Sitio::Arriba | Sitio::Pila(_) => None,
        };
        match dialogo {
            Some(Dialogo::PanelAgentes(panel)) => Some(panel),
            _ => None,
        }
    }

    /// Arma la guarda de teclas tras un cierre que no pidió la persona: la del
    /// panel de agentes si era su elegida (el panel sigue abierto y sus atajos
    /// son `t`, `m`, `q`…); si no, la de la vista Agentes.
    fn armar_guarda_tras_cierre(&mut self, sitio: Sitio) {
        self.armar_guarda_del_sitio(sitio);
    }

    /// Arma la guarda de teclas del sitio de un diálogo: la del panel de
    /// agentes si es su elegida; si no, la de la vista Agentes (que también
    /// mira el diálogo suelto antes de pasar al motivo).
    fn armar_guarda_del_sitio(&mut self, sitio: Sitio) {
        let ahora = Instant::now();
        if sitio.es_de_panel() {
            if let Some(panel) = self.panel_en_mut(sitio) {
                panel.guarda.armar(ahora);
            }
        } else {
            self.agentes.guarda.armar(ahora);
        }
    }

    /// Saca el diálogo de su sitio para trabajar con él y lo devuelve al acabar
    /// (o lo quita, si la función dice `Cerrar`). La elegida de un panel se
    /// saca del panel, que se queda donde está; con `Cerrar`, el panel sigue
    /// abierto sin elegida y no carga otra sola.
    fn con_aprobacion(
        &mut self,
        sitio: Sitio,
        trabajar: impl FnOnce(&mut Self, &mut DialogoAprobacion) -> Siguiente,
    ) {
        if sitio.es_de_panel() {
            let Some(mut caja) = self
                .panel_en_mut(sitio)
                .and_then(|panel| panel.elegida.take())
            else {
                return;
            };
            let siguiente = trabajar(self, &mut caja);
            // `trabajar` no mueve los diálogos: el panel sigue en su sitio.
            if let Some(panel) = self.panel_en_mut(sitio) {
                match siguiente {
                    Siguiente::Seguir => panel.elegida = Some(caja),
                    Siguiente::Cerrar => panel.cargar_al_elegir = false,
                }
            }
            self.sucio = true;
            return;
        }
        let mut caja = match sitio {
            Sitio::Arriba => match self.dialogo.take() {
                Some(Dialogo::Aprobacion(dialogo)) => dialogo,
                otro => {
                    self.dialogo = otro;
                    return;
                }
            },
            Sitio::Pila(indice) => {
                if indice >= self.pila_dialogos.len() {
                    return;
                }
                match self.pila_dialogos.remove(indice) {
                    Dialogo::Aprobacion(dialogo) => dialogo,
                    otro => {
                        self.pila_dialogos.insert(indice, otro);
                        return;
                    }
                }
            }
            // Ya atendidos arriba.
            Sitio::PanelArriba | Sitio::PanelPila(_) => return,
        };
        let siguiente = trabajar(self, &mut caja);
        match (siguiente, sitio) {
            (Siguiente::Seguir, Sitio::Arriba) => {
                // `trabajar` no abre diálogos: el hueco sigue libre.
                self.dialogo = Some(Dialogo::Aprobacion(caja));
            }
            (Siguiente::Seguir, Sitio::Pila(indice)) => {
                let indice = indice.min(self.pila_dialogos.len());
                self.pila_dialogos.insert(indice, Dialogo::Aprobacion(caja));
            }
            (Siguiente::Cerrar, Sitio::Arriba) => {
                // Vuelve el diálogo que estaba debajo, intacto.
                self.restaurar_dialogo_apilado();
            }
            (Siguiente::Cerrar, Sitio::Pila(_)) => {}
            // Los de panel ya volvieron arriba.
            (_, Sitio::PanelArriba | Sitio::PanelPila(_)) => {}
        }
        self.sucio = true;
    }

    fn quitar_aprobacion(&mut self, sitio: Sitio) -> Option<Box<DialogoAprobacion>> {
        let mut quitado = None;
        self.con_aprobacion(sitio, |_, dialogo| {
            quitado = Some(std::mem::replace(
                dialogo,
                DialogoAprobacion::nuevo(0, FaseAprobacion::Lectura),
            ));
            Siguiente::Cerrar
        });
        quitado.map(Box::new)
    }

    // ----------------------------------------------------------- detalle

    fn detalle_recibido(&mut self, espera: u64, detalle: Option<&DetallePeticionAgente>) -> bool {
        let Some(sitio) = self.sitio_aprobacion(|dialogo| {
            dialogo.fase == FaseAprobacion::Cargando && dialogo.espera == Some(espera)
        }) else {
            // Mío y ya no está en vuelo (cerrado): se descarta.
            return es_de_aprobaciones(espera);
        };
        let Some(detalle) = detalle else {
            self.quitar_aprobacion(sitio);
            self.armar_guarda_tras_cierre(sitio);
            self.mensaje(
                "la petición ya no existe: la resolvió otra ventana, caducó o se cortó",
                true,
            );
            return true;
        };
        let Some(esperada) = self.dialogo_en(sitio).map(|dialogo| dialogo.peticion) else {
            return true;
        };
        if detalle.peticion != esperada {
            // El servidor contestó con otra petición: no se fía de ella.
            self.quitar_aprobacion(sitio);
            self.armar_guarda_tras_cierre(sitio);
            self.mensaje("el servidor contestó con otra petición: no se abre", true);
            return true;
        }
        if detalle.plan.is_some() {
            self.entregar_a_deliberacion(sitio, detalle.clone());
            // La deliberación MAGI se abre encima del panel de la pestaña: el
            // panel se aparca debajo hasta que termine.
            self.aparcar_panel_si_delibera();
            return true;
        }
        let en_memoria = detalle.sudo == NecesidadSudo::ConClave
            && self.servicios_sudo_lectura(detalle.host_id).is_some();
        let intentos = self
            .agentes
            .intentos_sudo(detalle.peticion, detalle.creada_epoca);
        let detalle = detalle.clone();
        let mut armar = false;
        self.con_aprobacion(sitio, |_, dialogo| {
            dialogo.poner_detalle(detalle, en_memoria);
            dialogo.sudo.con_intentos(intentos);
            armar = dialogo.armar_guarda_al_llegar();
            Siguiente::Seguir
        });
        // Sin campo donde escribir la contraseña (en memoria o bloqueada), o con
        // lo que se tecleaba mientras cargaba y nada que lo reciba: lo que siga
        // de corrido no cae en los atajos ni en `x` (C-1 y C-2).
        if armar {
            self.armar_guarda_del_sitio(sitio);
        }
        true
    }

    /// La petición delibera: con la contraseña de sudo a mano (o sin necesitarla)
    /// el diálogo de carga se retira y se abre la deliberación MAGI; si falta la
    /// contraseña, el diálogo la pide antes.
    fn entregar_a_deliberacion(&mut self, sitio: Sitio, detalle: DetallePeticionAgente) {
        let memoria = if detalle.sudo == NecesidadSudo::ConClave {
            self.servicios_sudo_lectura(detalle.host_id)
        } else {
            None
        };
        if detalle.sudo == NecesidadSudo::ConClave && memoria.is_none() {
            let intentos = self
                .agentes
                .intentos_sudo(detalle.peticion, detalle.creada_epoca);
            let mut armar = false;
            self.con_aprobacion(sitio, |_, dialogo| {
                dialogo.poner_detalle(detalle, false);
                dialogo.fase = FaseAprobacion::PideSudo;
                dialogo.sudo.con_intentos(intentos);
                armar = dialogo.armar_guarda_al_llegar();
                Siguiente::Seguir
            });
            if armar {
                self.armar_guarda_del_sitio(sitio);
            }
            return;
        }
        self.quitar_aprobacion(sitio);
        let sudo = memoria.map(|contrasena| Secreto::nuevo(contrasena.as_str()));
        self.abrir_deliberacion_agente(detalle, sudo);
    }

    /// Abre la deliberación MAGI de una petición de agente (con la contraseña de
    /// sudo, si la hay: la de la memoria o la escrita, que prueba el servidor al
    /// aprobar). Devuelve si la abrió.
    fn abrir_deliberacion_agente(
        &mut self,
        detalle: DetallePeticionAgente,
        sudo: Option<Secreto>,
    ) -> bool {
        if self.deliberacion.is_some() {
            self.mensaje(
                "ya hay una deliberación MAGI abierta: ciérrala y vuelve a revisar la petición",
                true,
            );
            return false;
        }
        let Some(plan) = PlanAgente::desde_detalle(detalle, sudo) else {
            return false;
        };
        let verificaciones = match self.almacen.verificaciones_por_host() {
            Ok(verificaciones) => verificaciones,
            Err(error) => {
                self.mensaje(
                    format!("no se pudieron leer las verificaciones previas: {error}"),
                    true,
                );
                return false;
            }
        };
        let snippet_critico = plan.snippet_id.is_some_and(|id| {
            self.almacen
                .obtener_snippet(id)
                .map(|snippet| snippet.critico)
                .unwrap_or(false)
        });
        let unidad_critica = plan
            .objetivo
            .as_ref()
            .and_then(|objetivo| self.servicios_critica(plan.detalle.host_id, objetivo))
            .is_some();
        let motivos = crate::snippets::motivos_deliberacion(
            snippet_critico || unidad_critica,
            &plan.hosts,
            &verificaciones,
        );
        let agente = plan.agente.clone();
        self.abrir_deliberacion(plan, motivos);
        self.sucio = true;
        let Some(abierta) = self.deliberacion.as_mut() else {
            return false;
        };
        abierta.motivos.insert(0, format!("agente {agente}"));
        true
    }

    /// `Ctrl+K` en la deliberación MAGI de una petición de agente: envía la
    /// aprobación con la deliberación que la autoriza y deja un diálogo
    /// «aprobando…» hasta que el servidor conteste. La fila de DELIBERACIONES
    /// (la creó el `Ctrl+K`) no la cierra nunca la ventana, pase lo que pase:
    /// solo el servidor, con el resultado real (D505).
    pub(super) fn resolver_agente_deliberado(
        &mut self,
        plan: PlanAgente,
        deliberacion: Option<DeliberacionLanzada>,
    ) {
        if self.avisar_si_no_hay_servidor() {
            // La fila ya está en la base, pero no se cierra aquí: la de una
            // petición de agente solo la cierra el servidor (D505). Queda sin
            // resultado («sin confirmar»).
            return;
        }
        // La aprobación es una acción: cuenta como uso de la contraseña de sudo.
        let memoria = self.servicios_sudo_accion(plan.detalle.host_id);
        if plan.sudo.is_some() {
            self.agentes
                .apuntar_aprobacion_con_sudo(plan.peticion, plan.detalle.host_id);
        }
        // La que viaja es la de la memoria o la que se escribió antes de
        // deliberar: esta, si el servidor la acepta, pasa a la memoria (como en
        // la F18); la de la memoria, si sudo la rechaza, se olvida.
        let de_memoria = matches!(
            (&plan.sudo, &memoria),
            (Some(sudo), Some(memoria)) if sudo.como_str() == memoria.as_str()
        );
        let escrita = plan
            .sudo
            .as_ref()
            .filter(|_| !de_memoria)
            .map(|sudo| Zeroizing::new(sudo.como_str().to_string()));
        drop(memoria);
        let intentos = self
            .agentes
            .intentos_sudo(plan.peticion, plan.detalle.creada_epoca);
        let espera = nueva_peticion();
        self.servidor
            .enviar(MensajeCliente::ResolverPeticionAgente {
                peticion_id: espera,
                peticion: plan.peticion,
                decision: DecisionAgente::Aprobar,
                motivo: None,
                sudo: plan.sudo.clone(),
                deliberacion,
                // Con vía libre nada delibera: lo deliberado es siempre «solo
                // esta orden».
                sudo_hasta_fin: false,
                // El aviso del arranque que la persona vio entero con `v` (el
                // servidor no manda la contraseña si ya no es el vigente).
                aviso_n: plan.detalle.aviso_arranque.as_ref().map(|aviso| aviso.n),
            });
        let host_id = plan.detalle.host_id;
        let mut dialogo = DialogoAprobacion::resolviendo(*plan.detalle, espera);
        dialogo.sudo.necesidad = dialogo
            .detalle
            .as_deref()
            .map_or(NecesidadSudo::No, |detalle| detalle.sudo);
        dialogo.sudo.intentos = intentos;
        dialogo.sudo.enviada = escrita;
        dialogo.sudo.de_memoria = de_memoria;
        // Si se deliberaba desde el panel de agentes de la pestaña, el panel
        // vuelve con la petición «aprobando…» como elegida; si no, el diálogo se
        // apila sobre lo que haya.
        let dialogo = Box::new(dialogo);
        match self.desaparcar_panel_con(host_id, dialogo) {
            None => {}
            Some(dialogo) => self.mostrar_dialogo_servidor(Dialogo::Aprobacion(dialogo)),
        }
        self.sucio = true;
    }

    // -------------------------------------------------------- resolución

    fn resolucion_recibida(
        &mut self,
        espera: u64,
        peticion: u64,
        resolucion: &ResolucionAgente,
    ) -> bool {
        let Some(sitio) = self.sitio_aprobacion(|dialogo| {
            dialogo.espera == Some(espera)
                && matches!(
                    dialogo.fase,
                    FaseAprobacion::Aprobando | FaseAprobacion::Rechazando
                )
        }) else {
            return es_de_aprobaciones(espera);
        };
        // sudo rechazó la contraseña antes de ejecutar nada: la petición sigue
        // pendiente y el diálogo vuelve a pedirla.
        let aprobaba = self
            .dialogo_en(sitio)
            .is_some_and(|dialogo| dialogo.fase == FaseAprobacion::Aprobando);
        if aprobaba && sudo_no_valio(resolucion) {
            self.sudo_no_valio(sitio, peticion, resolucion);
            return true;
        }
        let Some(mut dialogo) = self.quitar_aprobacion(sitio) else {
            return true;
        };
        let (agente, host) = dialogo
            .detalle
            .as_ref()
            .map(|detalle| (detalle.agente.clone(), detalle.host.clone()))
            .unwrap_or_default();
        // Aceptada con la contraseña escrita y «solo esta orden»: se guarda en
        // la memoria de Servicios, como en la F18 (§7.6). Con «hasta que acabe
        // la ventana» la guarda el servidor, no la ventana.
        let aceptada = matches!(
            resolucion.estado,
            EstadoPeticion::EnCurso | EstadoPeticion::Hecha
        ) && resolucion.codigo.is_none();
        let hasta_fin = dialogo.hasta_fin
            && dialogo
                .detalle
                .as_deref()
                .is_some_and(|detalle| detalle.sudo_libre);
        if let (true, false, Some(contrasena), Some(detalle)) = (
            aceptada,
            hasta_fin,
            dialogo.sudo.enviada.take(),
            dialogo.detalle.as_deref(),
        ) {
            self.servicios.memoria_sudo.insert(
                detalle.host_id,
                MemoriaSudo {
                    contrasena,
                    ultimo_uso: Instant::now(),
                },
            );
        }
        dialogo.sudo.soltar_enviada();
        let (texto, error) = texto_de_resolucion(aprobaba, &agente, &host, peticion, resolucion);
        // Si ya terminó (denegada o fallida al momento), la contraseña de sudo con
        // la que se aprobó tampoco sigue en memoria si el host la rechazó.
        if resolucion.estado.es_final() {
            let codigo = resolucion.codigo.map(|codigo| codigo.como_texto());
            self.terminada_con_sudo(peticion, codigo);
        }
        // La fila de DELIBERACIONES de una aprobación deliberada la cierra el
        // servidor en todas las ramas, también si no la llevó a cabo (D505).
        self.mensaje(texto, error);
        true
    }

    /// Un `Error` del servidor a una petición de esta ventana.
    fn error_de_aprobacion(&mut self, espera: u64, mensaje: &str) -> bool {
        let Some(sitio) = self.sitio_aprobacion(|dialogo| dialogo.espera == Some(espera)) else {
            return true;
        };
        let quitado = self.quitar_aprobacion(sitio);
        let cargando = quitado
            .as_ref()
            .is_some_and(|dialogo| dialogo.fase == FaseAprobacion::Cargando);
        if cargando {
            self.armar_guarda_tras_cierre(sitio);
        }
        // Ni con un error se cierra aquí la fila de DELIBERACIONES de una
        // aprobación deliberada: la cierra el servidor (D505).
        let mensaje = para_barra(mensaje);
        self.mensaje(
            if cargando {
                format!("no se pudo leer la petición: {mensaje}")
            } else {
                format!("no se pudo resolver la petición: {mensaje}")
            },
            true,
        );
        true
    }

    // ------------------------------------------------------------- sudo

    /// sudo rechazó la contraseña de la aprobación antes de ejecutar nada (el
    /// servidor deja la petición pendiente con `necesita_sudo`): el diálogo
    /// vuelve a pedirla, con el error en el campo, hasta [`INTENTOS_SUDO`]
    /// veces por petición. Una contraseña de la memoria de Servicios que ya no
    /// vale se olvida. Si la aprobación venía de la deliberación, vuelve al
    /// paso de la contraseña (`PideSudo`): con la nueva se delibera otra vez.
    fn sudo_no_valio(&mut self, sitio: Sitio, peticion: u64, resolucion: &ResolucionAgente) {
        let Some((host_id, host, agente, creada, de_memoria)) =
            self.dialogo_en(sitio).and_then(|dialogo| {
                let detalle = dialogo.detalle.as_deref()?;
                Some((
                    detalle.host_id,
                    detalle.host.clone(),
                    detalle.agente.clone(),
                    detalle.creada_epoca,
                    dialogo.sudo.de_memoria,
                ))
            })
        else {
            return;
        };
        if de_memoria {
            self.servicios.olvidar_sudo(host_id);
        }
        // La petición no terminó: lo aprobado con sudo ya no está en vuelo.
        self.agentes.olvidar_aprobacion_con_sudo(peticion);
        let intentos = self.agentes.sumar_intento_sudo(peticion, creada);
        self.con_aprobacion(sitio, |_, dialogo| {
            dialogo.sudo.soltar_enviada();
            dialogo.espera = None;
            dialogo.enviada_en = None;
            // El servidor dice que hace falta contraseña: se pide aunque el
            // detalle dijera que `sudo -n` valía.
            if let Some(detalle) = dialogo.detalle.as_mut() {
                detalle.sudo = NecesidadSudo::ConClave;
            }
            let deliberada = dialogo
                .detalle
                .as_deref()
                .is_some_and(|detalle| detalle.plan.is_some());
            dialogo.fase = if deliberada {
                FaseAprobacion::PideSudo
            } else {
                FaseAprobacion::Revisando
            };
            dialogo.sudo.necesidad = NecesidadSudo::ConClave;
            dialogo.sudo.en_memoria = false;
            dialogo.sudo.campo.limpiar();
            dialogo.sudo.foco = true;
            dialogo.sudo.error = Some(format!(
                "contraseña rechazada (intento {intentos} de {INTENTOS_SUDO})"
            ));
            dialogo.sudo.con_intentos(intentos);
            Siguiente::Seguir
        });
        let (texto, _) = texto_de_resolucion(true, &agente, &host, peticion, resolucion);
        self.mensaje(texto, true);
    }

    /// El diálogo de un sitio, sin sacarlo.
    fn dialogo_en(&self, sitio: Sitio) -> Option<&DialogoAprobacion> {
        if sitio.es_de_panel() {
            return self
                .panel_en(sitio)
                .and_then(|panel| panel.elegida.as_deref());
        }
        let dialogo = match sitio {
            Sitio::Arriba => self.dialogo.as_ref(),
            Sitio::Pila(indice) => self.pila_dialogos.get(indice),
            Sitio::PanelArriba | Sitio::PanelPila(_) => None,
        };
        match dialogo {
            Some(Dialogo::Aprobacion(dialogo)) => Some(dialogo),
            _ => None,
        }
    }

    /// El detalle del diálogo de un sitio, sin sacarlo.
    fn detalle_de(&self, sitio: Sitio) -> Option<&DetallePeticionAgente> {
        self.dialogo_en(sitio)
            .and_then(|dialogo| dialogo.detalle.as_deref())
    }

    /// `↵` en el paso de la contraseña de lo que delibera: abre la deliberación
    /// MAGI con la contraseña escrita (la prueba el servidor al aprobar).
    /// Devuelve si el diálogo se cierra (la deliberación ocupa su sitio).
    fn deliberar_con_la_escrita(&mut self, dialogo: &mut DialogoAprobacion) -> Siguiente {
        if dialogo.obsoleta.is_some() || dialogo.sudo.bloqueado {
            return Siguiente::Seguir;
        }
        if dialogo.sudo.campo.esta_vacio() {
            dialogo.sudo.error = Some("escribe la contraseña de sudo".to_string());
            dialogo.sudo.foco = true;
            return Siguiente::Seguir;
        }
        if self.disposicion.aviso || self.avisar_si_no_hay_servidor() {
            return Siguiente::Seguir;
        }
        if self.deliberacion.is_some() {
            self.mensaje(
                "ya hay una deliberación MAGI abierta: ciérrala y vuelve a revisar la petición",
                true,
            );
            return Siguiente::Seguir;
        }
        let Some(detalle) = dialogo.detalle.as_deref().cloned() else {
            return Siguiente::Seguir;
        };
        let contrasena = dialogo.sudo.campo.tomar();
        if self.abrir_deliberacion_agente(detalle, Some(Secreto::nuevo(contrasena.as_str()))) {
            Siguiente::Cerrar
        } else {
            Siguiente::Seguir
        }
    }

    /// ¿La última lista del servidor trae para esta petición otro aviso del
    /// arranque que el que enseña el diálogo? (Solo si la petición sigue en
    /// la lista y es ella; si no, lo decide el servidor al aprobar.)
    fn arranque_cambiado_desde(&self, detalle: &DetallePeticionAgente) -> bool {
        self.agentes.peticiones.iter().any(|info| {
            es_la_misma(info, detalle)
                && info.estado == EstadoPeticion::Pendiente
                && info.aviso_arranque != detalle.aviso_arranque
        })
    }

    // ----------------------------------------------------- aprobar y rechazar

    /// `Ctrl+K` en el diálogo de revisión: aprueba (una sola vez). Con sudo,
    /// usa la contraseña escrita o, si no hay, la de la memoria de Servicios:
    /// viaja dentro de la aprobación y el servidor la prueba antes de ejecutar
    /// nada.
    fn aprobar_desde_dialogo(&mut self, dialogo: &mut DialogoAprobacion, en_panel: bool) {
        if dialogo.fase != FaseAprobacion::Revisando || dialogo.obsoleta.is_some() {
            return;
        }
        // Con la ventana por debajo del mínimo se ve el aviso de tamaño y no lo
        // que se aprueba: no se aprueba lo que no se ve (como la deliberación).
        if self.disposicion.aviso {
            self.mensaje(
                "la ventana es demasiado pequeña para ver lo que se aprueba: amplíala",
                true,
            );
            return;
        }
        let Some(detalle) = dialogo.detalle.as_ref() else {
            return;
        };
        // Lo mismo si la cabecera (una ruta o un host larguísimos del agente)
        // ocupa todo el diálogo y la orden, el diff o el comando no llega a
        // pintarse: el pintado solo registra su ventana si se ve.
        let con_region = detalle.orden.is_some()
            || detalle.ruta.is_some()
            || detalle.diff.is_some()
            || detalle.comando.is_some()
            || detalle.aviso_arranque.is_some();
        if con_region && self.disposicion.lista(Lista::Modal).is_none() {
            self.mensaje(
                "no se ve lo que se aprueba (la cabecera ocupa todo el diálogo): amplía la ventana",
                true,
            );
            return;
        }
        // La lectura de un sensible, además, entera: una ruta larga no puede
        // dejar sin ver el fichero al que apunta. Lo mismo el aviso del
        // arranque de una vía libre, que va al final de lo que se aprueba.
        if crate::ui::agentes_aprobacion::hay_que_verla_entera(detalle) && !dialogo.final_visto {
            self.mensaje(
                if let Some(aviso) = &detalle.aviso_arranque {
                    format!(
                        "baja hasta el final ({}): también apruebas {}",
                        tecla_de_bajar(en_panel),
                        crate::ui::agentes_aprobacion::que_se_aprueba_con_el_aviso(aviso)
                    )
                } else {
                    format!(
                        "baja hasta el final de la ruta ({}): también apruebas el fichero al que \
                         apunta",
                        tecla_de_bajar(en_panel)
                    )
                },
                true,
            );
            return;
        }
        // El aviso del arranque que se ve ya no es el de la petición (otra
        // ventana la aprobó y el servidor vio más cambios): no se aprueba lo
        // que no se ha visto.
        if self.arranque_cambiado_desde(detalle) {
            let host = para_barra(&detalle.host);
            dialogo.marcar_arranque_cambiado();
            self.mensaje(
                format!(
                    "el arranque de {host} cambió: vuelve a abrir la petición para ver el aviso \
                     nuevo"
                ),
                true,
            );
            return;
        }
        let (host_id, host) = (detalle.host_id, detalle.host.clone());
        match detalle.sudo {
            NecesidadSudo::No | NecesidadSudo::SinClave => self.enviar_aprobacion(dialogo, None),
            NecesidadSudo::ConClave => {
                if dialogo.sudo.bloqueado {
                    return;
                }
                // Lo escrito manda sobre la memoria.
                if dialogo.sudo.campo_visible() && !dialogo.sudo.campo.esta_vacio() {
                    let contrasena = dialogo.sudo.campo.tomar();
                    self.enviar_aprobacion(dialogo, Some((contrasena, false)));
                    return;
                }
                if let Some(contrasena) = self.servicios_sudo_accion(host_id) {
                    self.enviar_aprobacion(dialogo, Some((contrasena, true)));
                    return;
                }
                // La memoria caducó (o nunca la hubo): hay que escribirla.
                if dialogo.sudo.en_memoria {
                    dialogo.sudo.en_memoria = false;
                    dialogo.sudo.foco = true;
                    dialogo.sudo.error = Some(format!(
                        "la contraseña de sudo de {host} caducó en memoria: escríbela otra vez"
                    ));
                    return;
                }
                dialogo.sudo.foco = true;
                dialogo.sudo.error = Some(format!(
                    "escribe la contraseña de sudo de {host} para aprobar"
                ));
            }
        }
    }

    /// Manda la aprobación. Con sudo, la contraseña y si sale de la memoria de
    /// Servicios: la escrita se guarda en el diálogo (a cero si no vale) hasta
    /// la respuesta, para pasar a la memoria si el servidor la acepta.
    fn enviar_aprobacion(
        &mut self,
        dialogo: &mut DialogoAprobacion,
        sudo: Option<(Zeroizing<String>, bool)>,
    ) {
        if dialogo.obsoleta.is_some() || self.avisar_si_no_hay_servidor() {
            return;
        }
        let espera = nueva_peticion();
        if let (Some(_), Some(detalle)) = (&sudo, dialogo.detalle.as_deref()) {
            self.agentes
                .apuntar_aprobacion_con_sudo(dialogo.peticion, detalle.host_id);
        }
        // «Hasta que acabe la ventana» solo con el permiso de sudo de una vía
        // libre; si no, «solo esta orden».
        let sudo_hasta_fin = dialogo.hasta_fin
            && dialogo
                .detalle
                .as_deref()
                .is_some_and(|detalle| detalle.sudo_libre);
        // El número del aviso del arranque que el diálogo tenía pintado (el que
        // la persona vio entero): el servidor no manda la contraseña si ya no
        // es el vigente (hallazgo 31 de la revisión del Sprint 2 de la 18b).
        let aviso_n = dialogo
            .detalle
            .as_deref()
            .and_then(|detalle| detalle.aviso_arranque.as_ref())
            .map(|aviso| aviso.n);
        self.servidor
            .enviar(MensajeCliente::ResolverPeticionAgente {
                peticion_id: espera,
                peticion: dialogo.peticion,
                decision: DecisionAgente::Aprobar,
                motivo: None,
                sudo: sudo
                    .as_ref()
                    .map(|(contrasena, _)| Secreto::nuevo(contrasena.as_str())),
                deliberacion: None,
                sudo_hasta_fin,
                aviso_n,
            });
        dialogo.fase = FaseAprobacion::Aprobando;
        dialogo.espera = Some(espera);
        dialogo.enviada_en = Some(Instant::now());
        dialogo.sudo.campo.limpiar();
        dialogo.sudo.error = None;
        dialogo.sudo.soltar_enviada();
        if let Some((contrasena, de_memoria)) = sudo {
            dialogo.sudo.de_memoria = de_memoria;
            if !de_memoria {
                dialogo.sudo.enviada = Some(contrasena);
            }
        }
    }

    /// `↵` en el motivo: rechaza con el motivo escrito (opcional).
    fn enviar_rechazo(&mut self, dialogo: &mut DialogoAprobacion) {
        if dialogo.obsoleta.is_some() || self.avisar_si_no_hay_servidor() {
            return;
        }
        let motivo = dialogo.motivo.texto.trim().to_string();
        let espera = nueva_peticion();
        self.servidor
            .enviar(MensajeCliente::ResolverPeticionAgente {
                peticion_id: espera,
                peticion: dialogo.peticion,
                decision: DecisionAgente::Rechazar,
                motivo: (!motivo.is_empty()).then_some(motivo),
                sudo: None,
                deliberacion: None,
                sudo_hasta_fin: false,
                aviso_n: None,
            });
        dialogo.fase = FaseAprobacion::Rechazando;
        dialogo.espera = Some(espera);
        dialogo.enviada_en = Some(Instant::now());
        dialogo.sudo.campo.limpiar();
        dialogo.sudo.soltar_enviada();
    }

    // ------------------------------------------------------------ lista

    /// Llega la lista de peticiones: un diálogo (o una deliberación) cuya
    /// petición ya no está pendiente se cierra solo y lo dice, dejando intacto lo
    /// que hubiera debajo. Lo que el diálogo enseña no se actualiza (T33).
    fn peticiones_vistas(&mut self, lista: &[InfoPeticionAgente]) {
        let pendiente = |id: u64| {
            lista
                .iter()
                .any(|info| info.id == id && info.estado == EstadoPeticion::Pendiente)
        };
        // La petición que el diálogo enseña sigue siendo ella y no otra que
        // reutiliza el número (los ids vuelven a empezar con cada servidor):
        // mismo host, misma herramienta y misma fecha de creación.
        let sigue_siendo = |detalle: &DetallePeticionAgente| {
            lista
                .iter()
                .any(|info| es_la_misma(info, detalle) && info.estado == EstadoPeticion::Pendiente)
        };
        // Sigue pendiente, pero con otro aviso del arranque que el que enseña
        // el diálogo (lo cambió la aprobación de otra ventana): lo que se
        // aprobaría no es lo que se ve. Queda obsoleto, escriba o no.
        let arranque_cambiado = |dialogo: &DialogoAprobacion| {
            dialogo.obsoleta.is_none()
                && matches!(
                    dialogo.fase,
                    FaseAprobacion::Revisando | FaseAprobacion::Motivo | FaseAprobacion::PideSudo
                )
                && dialogo.detalle.as_deref().is_some_and(|detalle| {
                    lista.iter().any(|info| {
                        es_la_misma(info, detalle)
                            && info.estado == EstadoPeticion::Pendiente
                            && info.aviso_arranque != detalle.aviso_arranque
                    })
                })
        };
        while let Some(sitio) = self.sitio_aprobacion(arranque_cambiado) {
            let Some(host) = self
                .detalle_de(sitio)
                .map(|detalle| para_barra(&detalle.host))
            else {
                break;
            };
            self.con_aprobacion(sitio, |_, dialogo| {
                dialogo.marcar_arranque_cambiado();
                Siguiente::Seguir
            });
            self.mensaje(
                format!(
                    "el arranque de {host} cambió: vuelve a abrir la petición para ver el aviso \
                     nuevo (Esc cierra el diálogo y no se envía nada)"
                ),
                true,
            );
        }
        let ya_no = |dialogo: &DialogoAprobacion| {
            dialogo.obsoleta.is_none()
                && matches!(
                    dialogo.fase,
                    FaseAprobacion::Revisando
                        | FaseAprobacion::Motivo
                        | FaseAprobacion::PideSudo
                        | FaseAprobacion::Lectura
                )
                && match dialogo.detalle.as_deref() {
                    Some(detalle) => !sigue_siendo(detalle),
                    None => !pendiente(dialogo.peticion),
                }
        };
        // Cada vuelta quita (o marca como obsoleto) uno; el diálogo ya tratado
        // no vuelve a contar.
        while let Some(sitio) = self.sitio_aprobacion(ya_no) {
            let Some((agente, host, peticion, pide_texto)) =
                self.dialogo_en(sitio).map(|dialogo| {
                    let (agente, host) = dialogo
                        .detalle
                        .as_ref()
                        .map(|detalle| (detalle.agente.clone(), detalle.host.clone()))
                        .unwrap_or_default();
                    (agente, host, dialogo.peticion, dialogo.pide_texto())
                })
            else {
                break;
            };
            let en_curso = lista
                .iter()
                .any(|info| info.id == peticion && info.estado == EstadoPeticion::EnCurso);
            let (agente, host) = (para_barra(&agente), para_barra(&host));
            let que = if en_curso {
                "se aprobó en otra ventana"
            } else {
                "ya no está pendiente"
            };
            if pide_texto {
                // La persona está escribiendo (la contraseña o el motivo): el
                // diálogo no se cierra bajo sus dedos. Queda marcado, sin poder
                // aprobar ni rechazar, hasta que lo cierre ella.
                let razon = if en_curso {
                    "Otra ventana la aprobó: ya no hay nada que aprobar ni rechazar aquí."
                } else {
                    "Ya no está pendiente: el agente la canceló, caducó, la cortaron o la \
                     resolvió otra ventana."
                };
                self.con_aprobacion(sitio, |_, dialogo| {
                    dialogo.marcar_obsoleta(razon);
                    Siguiente::Seguir
                });
                self.mensaje(
                    format!(
                        "la petición de {agente} en {host} {que}: el diálogo sigue abierto \
                         porque tenías algo escrito (Esc lo cierra y no se envía nada)"
                    ),
                    false,
                );
            } else {
                // Sin nada escrito se quita; en el panel de la pestaña, el panel
                // sigue abierto sin elegida y no carga la siguiente sola.
                self.quitar_aprobacion(sitio);
                self.armar_guarda_tras_cierre(sitio);
                self.mensaje(format!("la petición de {agente} en {host} {que}"), false);
            }
        }
        let deliberada = match self.deliberacion.as_ref().map(|abierta| &abierta.plan) {
            Some(PlanDeliberado::Agente(plan)) if !sigue_siendo(&plan.detalle) => {
                Some((plan.agente.clone(), plan.detalle.host.clone()))
            }
            _ => None,
        };
        if let Some((agente, host)) = deliberada {
            let (agente, host) = (para_barra(&agente), para_barra(&host));
            self.deliberacion = None;
            // Quien escribía el motivo de un forzado no debe ver lo que sigue
            // tecleando convertido en atajos de la vista, ni del panel de la
            // pestaña que estaba debajo (y vuelve).
            let ahora = Instant::now();
            self.agentes.guarda.armar(ahora);
            if self.desaparcar_panel_agentes() {
                if let Some(panel) = self.panel_agentes_mut() {
                    panel.guarda.armar(ahora);
                }
            }
            self.mensaje(
                format!(
                    "la petición de {agente} en {host} ya no está pendiente: deliberación cerrada"
                ),
                false,
            );
            self.sucio = true;
        }
    }

    // ------------------------------------------------------------ teclas

    /// Una tecla en el diálogo de aprobación. El diálogo llega sacado de
    /// `self.dialogo`: si sigue abierto, se vuelve a dejar ahí.
    pub(crate) fn tecla_dialogo_aprobacion(
        &mut self,
        mut dialogo: Box<DialogoAprobacion>,
        tecla: KeyEvent,
    ) {
        self.sucio = true;
        // La guarda del diálogo suelto es la de la vista Agentes (la que se
        // arma al llegar el detalle sin campo y tras un cierre que no pidió la
        // persona). Se saca mientras se atiende la tecla y vuelve la que más
        // dure (por si algo la armara entretanto).
        let mut guarda = std::mem::take(&mut self.agentes.guarda);
        let siguiente = self.manejar_tecla_aprobacion(&mut dialogo, tecla, &mut guarda, false);
        let otra = self.agentes.guarda;
        self.agentes.guarda = if otra.hasta > guarda.hasta {
            otra
        } else {
            guarda
        };
        if siguiente == Siguiente::Seguir {
            self.dialogo = Some(Dialogo::Aprobacion(dialogo));
        }
    }

    /// Una tecla de un diálogo de aprobación, suelto o incrustado en el panel
    /// de agentes de la pestaña (`en_panel`: allí `↑` `↓` eligen petición y lo
    /// que manda bajar hasta el final dice `PgDn`). `Cerrar` en el panel no lo
    /// cierra: lo decide el panel. `guarda` es la guarda de teclas de su sitio
    /// (la del panel o la de la vista): mientras está activa, lo de escribir
    /// que no va a un campo no hace nada (tampoco `x`, que pasaría al motivo
    /// del rechazo, que llega al agente) y la renueva; y en una petición de
    /// sudo sin campo, lo de escribir que no hace nada la vuelve a armar.
    pub(crate) fn manejar_tecla_aprobacion(
        &mut self,
        dialogo: &mut DialogoAprobacion,
        tecla: KeyEvent,
        guarda: &mut GuardaDeTeclas,
        en_panel: bool,
    ) -> Siguiente {
        let control = tecla.modifiers.contains(KeyModifiers::CONTROL);
        let ahora = Instant::now();
        // Obsoleto: ya no aprueba, rechaza, comprueba ni escribe. Se puede leer
        // (desplazar) y cerrar con `Esc`, `↵` o `Ctrl+K`, sin más efecto: lo que
        // se teclee mientras tanto (el resto de la contraseña) no hace nada.
        if dialogo.obsoleta.is_some() {
            if self.desplazar_aprobacion(dialogo, &tecla, false) {
                return Siguiente::Seguir;
            }
            return match tecla.code {
                KeyCode::Esc | KeyCode::Enter => Siguiente::Cerrar,
                KeyCode::Char('k') | KeyCode::Char('K') if control => Siguiente::Cerrar,
                _ => Siguiente::Seguir,
            };
        }
        // En la revisión y en el paso de la contraseña, sin un campo que
        // reciba el texto: con la guarda activa, lo de escribir (salvo `Esc`)
        // no hace nada y la renueva. Así una contraseña tecleada de corrido no
        // cae en `x` (el motivo del rechazo llega al agente) ni en `␣`.
        if matches!(
            dialogo.fase,
            FaseAprobacion::Revisando | FaseAprobacion::PideSudo
        ) && !escribe_o_obsoleta(dialogo)
            && tecla.code != KeyCode::Esc
            && es_de_escribir(&tecla)
            && guarda.traga(&tecla, ahora)
        {
            if dialogo.sudo_sin_campo() {
                self.mensaje(por_que_no_se_escribe(dialogo), false);
            }
            return Siguiente::Seguir;
        }
        let siguiente = self.tecla_de_aprobacion_en_su_fase(dialogo, tecla, en_panel);
        // Lo de escribir que no hizo nada en una petición de sudo sin campo
        // (la contraseña tecleada por costumbre) vuelve a armar la guarda: la
        // `x` que venga detrás no abre el motivo.
        if siguiente == Siguiente::Seguir
            && tecla.code != KeyCode::Esc
            && es_de_escribir(&tecla)
            && dialogo.sudo_sin_campo()
            && !guarda.activa(ahora)
            && dialogo.fase != FaseAprobacion::Motivo
            && !(tecla.code == KeyCode::Char(' ') && dialogo.pide_permiso_libre())
        {
            guarda.armar(ahora);
            self.mensaje(por_que_no_se_escribe(dialogo), false);
        }
        siguiente
    }

    /// Lo que hace una tecla en la fase en que está el diálogo (ya pasada la
    /// guarda de su sitio).
    fn tecla_de_aprobacion_en_su_fase(
        &mut self,
        dialogo: &mut DialogoAprobacion,
        tecla: KeyEvent,
        en_panel: bool,
    ) -> Siguiente {
        let control = tecla.modifiers.contains(KeyModifiers::CONTROL);
        match dialogo.fase {
            FaseAprobacion::Cargando => {
                if tecla.code == KeyCode::Esc {
                    Siguiente::Cerrar
                } else {
                    // Lo que se teclea antes de que llegue el detalle no hace
                    // nada; si lo que llega no lo recibe, se arma la guarda.
                    if es_de_escribir(&tecla) {
                        dialogo.tecleado_al_cargar = true;
                        self.mensaje("todavía se está cargando la petición", false);
                    }
                    Siguiente::Seguir
                }
            }
            FaseAprobacion::Aprobando | FaseAprobacion::Rechazando => {
                if self.desplazar_aprobacion(dialogo, &tecla, false) {
                    return Siguiente::Seguir;
                }
                // La resolución ya salió: solo se suelta si el servidor no
                // contesta.
                if tecla.code == KeyCode::Esc && dialogo.espera_vencida() {
                    self.mensaje(
                        "sin respuesta del servidor: la petición sigue en la lista de peticiones",
                        true,
                    );
                    return Siguiente::Cerrar;
                }
                Siguiente::Seguir
            }
            FaseAprobacion::Lectura => {
                if self.desplazar_aprobacion(dialogo, &tecla, false) {
                    return Siguiente::Seguir;
                }
                match tecla.code {
                    KeyCode::Esc | KeyCode::Char('v') | KeyCode::Char('q') => Siguiente::Cerrar,
                    _ => Siguiente::Seguir,
                }
            }
            FaseAprobacion::Motivo => {
                match tecla.code {
                    // Vuelve al paso del que vino: lo que delibera, al de la
                    // contraseña (desde la revisión, `Ctrl+K` aprobaría sin
                    // deliberar).
                    KeyCode::Esc => {
                        let delibera = dialogo
                            .detalle
                            .as_deref()
                            .is_some_and(|detalle| detalle.plan.is_some());
                        dialogo.fase = if delibera {
                            FaseAprobacion::PideSudo
                        } else {
                            FaseAprobacion::Revisando
                        };
                    }
                    KeyCode::Enter => self.enviar_rechazo(dialogo),
                    KeyCode::Char(_) if control => {}
                    KeyCode::Char(caracter) => {
                        if dialogo.motivo.texto.chars().count() < MOTIVO_MAXIMO {
                            let mut texto = String::new();
                            texto.push(caracter);
                            insertar_motivo(&mut dialogo.motivo, &texto);
                        }
                    }
                    _ => {
                        dialogo.motivo.manejar_tecla(&tecla);
                    }
                }
                Siguiente::Seguir
            }
            FaseAprobacion::PideSudo => {
                let en_campo = dialogo.sudo.campo_visible();
                if self.desplazar_aprobacion(dialogo, &tecla, en_campo) {
                    return Siguiente::Seguir;
                }
                match tecla.code {
                    KeyCode::Esc => return Siguiente::Cerrar,
                    // `↵` no aprueba: abre la deliberación con la contraseña
                    // escrita, y allí solo `Ctrl+K` aprueba.
                    KeyCode::Enter => return self.deliberar_con_la_escrita(dialogo),
                    // Sin más intentos ya no hay campo: se puede rechazar.
                    KeyCode::Char('x') if !control && !en_campo => {
                        dialogo.fase = FaseAprobacion::Motivo;
                    }
                    _ if control => {}
                    _ if en_campo => {
                        dialogo.sudo.campo.manejar_tecla(&tecla);
                    }
                    _ => {}
                }
                Siguiente::Seguir
            }
            FaseAprobacion::Revisando => {
                let en_campo = dialogo.sudo.campo_visible() && dialogo.sudo.foco;
                // Solo `Ctrl+K` aprueba: `↵` no.
                if control && matches!(tecla.code, KeyCode::Char('k') | KeyCode::Char('K')) {
                    self.aprobar_desde_dialogo(dialogo, en_panel);
                    return Siguiente::Seguir;
                }
                if self.desplazar_aprobacion(dialogo, &tecla, en_campo) {
                    return Siguiente::Seguir;
                }
                match tecla.code {
                    KeyCode::Esc => return Siguiente::Cerrar,
                    KeyCode::Tab | KeyCode::BackTab if dialogo.sudo.campo_visible() => {
                        dialogo.sudo.foco = !dialogo.sudo.foco;
                    }
                    // `↵` no aprueba ni comprueba nada: la contraseña la prueba
                    // el servidor al aprobar con `Ctrl+K`.
                    KeyCode::Enter => {
                        if en_campo {
                            self.mensaje(
                                "↵ no aprueba: Ctrl+K aprueba con la contraseña escrita",
                                false,
                            );
                        }
                    }
                    KeyCode::Char('x') if !control && !en_campo => {
                        dialogo.fase = FaseAprobacion::Motivo;
                    }
                    // El permiso de sudo de una vía libre: «solo esta orden» o
                    // «hasta que acabe la ventana».
                    KeyCode::Left | KeyCode::Right | KeyCode::Char(' ')
                        if !control && !en_campo && dialogo.pide_permiso_libre() =>
                    {
                        dialogo.hasta_fin = !dialogo.hasta_fin;
                    }
                    _ if control => {}
                    _ if en_campo => {
                        dialogo.sudo.campo.manejar_tecla(&tecla);
                    }
                    _ => {}
                }
                Siguiente::Seguir
            }
        }
    }

    /// `↑` `↓` `PgUp` `PgDn` (y `Inicio` `Fin` si no escribe en un campo) mueven
    /// la orden, el diff o el comando dentro de lo que se vio en el último
    /// pintado. Devuelve si la tecla era de desplazamiento.
    pub(crate) fn desplazar_aprobacion(
        &self,
        dialogo: &mut DialogoAprobacion,
        tecla: &KeyEvent,
        en_campo: bool,
    ) -> bool {
        let ventana = self.disposicion.lista(Lista::Modal).unwrap_or_default();
        // La ventana se registra con `filas` = líneas que se ven al final: lo
        // máximo que se puede bajar es `total - filas`.
        let maximo = ventana.total.saturating_sub(ventana.filas);
        let pagina = ventana.filas.max(1);
        let actual = dialogo.desplazamiento.min(maximo);
        dialogo.desplazamiento = match tecla.code {
            KeyCode::Up => actual.saturating_sub(1),
            KeyCode::Down => (actual + 1).min(maximo),
            KeyCode::PageUp => actual.saturating_sub(pagina),
            KeyCode::PageDown => (actual + pagina).min(maximo),
            KeyCode::Home if !en_campo => 0,
            KeyCode::End if !en_campo => maximo,
            _ => return false,
        };
        true
    }
}

/// ¿Es la fila de la lista la petición que enseña el diálogo, y no otra que
/// reutiliza su número (los ids vuelven a empezar con cada servidor)? Mismo id,
/// host, herramienta y fecha de creación.
fn es_la_misma(info: &InfoPeticionAgente, detalle: &DetallePeticionAgente) -> bool {
    info.id == detalle.peticion
        && info.host_id == detalle.host_id
        && info.herramienta == detalle.herramienta
        && info.creada_epoca == detalle.creada_epoca
}

/// ¿Es la respuesta de una aprobación cuya contraseña de sudo rechazó el host
/// antes de ejecutar nada? El servidor la deja pendiente con `necesita_sudo`
/// (y su mensaje, `peticiones::MENSAJE_SUDO_NO_VALE`): se mira solo el estado
/// y el código.
fn sudo_no_valio(resolucion: &ResolucionAgente) -> bool {
    resolucion.estado == EstadoPeticion::Pendiente
        && resolucion.codigo == Some(CodigoError::NecesitaSudo)
}

// ----------------------------------------------------------------- textos

/// Un texto del servidor o del inventario, listo para la barra: sin caracteres
/// de control ni de dirección (la barra no los filtra).
fn para_barra(texto: &str) -> String {
    crate::ui::agentes_aprobacion::sanear_linea(texto, false)
}

/// El texto de la barra al llegar la respuesta a una resolución y si es un
/// error (rojo). Con mensaje del servidor, es el mensaje («ya resuelta en otra
/// ventana», «el modo se quitó»…); sin él, el estado en castellano.
pub fn texto_de_resolucion(
    aprobaba: bool,
    agente: &str,
    host: &str,
    peticion: u64,
    resolucion: &ResolucionAgente,
) -> (String, bool) {
    let quien = if agente.is_empty() {
        // `peticion` solo sirve cuando el diálogo ya no sabe de quién era.
        format!(
            "la petición {}",
            peticion.saturating_sub(crate::protocolo::RANGO_AGENTES)
        )
    } else {
        format!("{} en {}", para_barra(agente), para_barra(host))
    };
    let codigo = resolucion
        .codigo
        .map(|codigo| format!(" ({})", codigo.como_texto()))
        .unwrap_or_default();
    let texto = match &resolucion.mensaje {
        Some(mensaje) => format!("{quien}: {}{codigo}", para_barra(mensaje)),
        None => {
            let estado = match resolucion.estado {
                EstadoPeticion::EnCurso | EstadoPeticion::Hecha => {
                    if aprobaba {
                        "aprobada y en curso"
                    } else {
                        "ya resuelta"
                    }
                }
                EstadoPeticion::Rechazada => "rechazada",
                EstadoPeticion::Denegada => "denegada",
                EstadoPeticion::Caducada => "caducada",
                EstadoPeticion::Cancelada => "cancelada por el agente",
                EstadoPeticion::Cortada => "cortada",
                EstadoPeticion::Fallida => "fallida",
                EstadoPeticion::Pendiente => "sigue pendiente",
            };
            format!("{estado}: {quien}{codigo}")
        }
    };
    let error = resolucion.codigo.is_some()
        || matches!(
            resolucion.estado,
            EstadoPeticion::Denegada
                | EstadoPeticion::Fallida
                | EstadoPeticion::Caducada
                | EstadoPeticion::Cortada
                | EstadoPeticion::Cancelada
        );
    (texto, error)
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn tecla(codigo: KeyCode) -> KeyEvent {
        KeyEvent::new(codigo, KeyModifiers::NONE)
    }

    #[test]
    fn el_campo_secreto_no_se_muestra_en_el_depurado() {
        let mut campo = CampoSecreto::nuevo();
        campo.insertar_texto("hunter2-clave");
        let texto = format!("{campo:?}");
        assert!(!texto.contains("hunter2"), "{texto}");
        // Tampoco la que viaja en la aprobación en vuelo.
        let sudo = SudoAprobacion {
            campo,
            enviada: Some(Zeroizing::new("hunter3-enviada".to_string())),
            ..SudoAprobacion::default()
        };
        let depurado = format!("{sudo:?}");
        assert!(!depurado.contains("hunter2"), "{depurado}");
        assert!(!depurado.contains("hunter3"), "{depurado}");
    }

    /// Con [`INTENTOS_SUDO`] contraseñas rechazadas, el campo se va y no se
    /// manda ninguna más; sin contraseña que pedir, no hay nada que bloquear.
    #[test]
    fn los_intentos_rechazados_bloquean_solo_lo_que_pide_contrasena() {
        let mut con_clave = SudoAprobacion::de(NecesidadSudo::ConClave, false);
        con_clave.campo.insertar_texto("a-medias");
        con_clave.con_intentos(INTENTOS_SUDO - 1);
        assert!(!con_clave.bloqueado && con_clave.campo_visible());
        con_clave.con_intentos(INTENTOS_SUDO);
        assert!(con_clave.bloqueado);
        assert!(!con_clave.campo_visible());
        assert!(con_clave.campo.esta_vacio(), "lo escrito se pone a cero");
        let mut sin_clave = SudoAprobacion::de(NecesidadSudo::SinClave, false);
        sin_clave.con_intentos(INTENTOS_SUDO);
        assert!(!sin_clave.bloqueado);
    }

    /// Solo `Pendiente` con `necesita_sudo` vuelve a pedir la contraseña; con
    /// otro estado u otro código, el diálogo se cierra como siempre.
    #[test]
    fn solo_pendiente_con_necesita_sudo_es_una_contrasena_que_no_valio() {
        let con = |estado, codigo| ResolucionAgente {
            estado,
            codigo,
            mensaje: None,
        };
        assert!(sudo_no_valio(&con(
            EstadoPeticion::Pendiente,
            Some(CodigoError::NecesitaSudo)
        )));
        assert!(!sudo_no_valio(&con(EstadoPeticion::Pendiente, None)));
        assert!(!sudo_no_valio(&con(
            EstadoPeticion::Fallida,
            Some(CodigoError::NecesitaSudo)
        )));
        assert!(!sudo_no_valio(&con(
            EstadoPeticion::Pendiente,
            Some(CodigoError::SinPermiso)
        )));
    }

    #[test]
    fn el_campo_secreto_edita_con_tope_y_sin_realojar() {
        let mut campo = CampoSecreto::nuevo();
        let direccion = campo.texto.as_ptr();
        for caracter in "abc".chars() {
            assert!(campo.insertar(caracter));
        }
        campo.manejar_tecla(&tecla(KeyCode::Left));
        campo.manejar_tecla(&tecla(KeyCode::Backspace));
        assert_eq!(campo.texto.as_str(), "ac");
        assert_eq!(campo.cursor(), 1);
        // Los caracteres de control no entran (un salto de línea pegado).
        campo.insertar_texto("x\ny\u{1b}z");
        assert_eq!(campo.texto.as_str(), "axyzc");
        // El tope son bytes y el búfer no se mueve de sitio.
        campo.insertar_texto(&"ñ".repeat(SUDO_MAXIMO));
        assert!(campo.texto.len() <= SUDO_MAXIMO);
        assert_eq!(campo.texto.as_ptr(), direccion);
        // Un carácter que ya no cabe se ignora.
        let largo = campo.texto.len();
        assert!(!campo.insertar('é') || campo.texto.len() > largo);
        let sacada = campo.tomar();
        // Lo nuevo entró en el cursor, antes de la `c`.
        assert!(sacada.starts_with("axyzñ"));
        assert!(sacada.ends_with('c'));
        assert!(campo.esta_vacio());
        assert_eq!(campo.cursor(), 0);
    }

    /// Quién escribe algo y quién no: el motivo del rechazo y el campo de la
    /// contraseña de sudo si se ve; lo demás (revisar sin contraseña, esperar
    /// la respuesta, solo leer) no.
    #[test]
    fn solo_pide_texto_el_motivo_y_el_campo_de_la_clave_si_se_ve() {
        let con_clave = |fase| {
            let mut dialogo = DialogoAprobacion::nuevo(RANGO_APROBACIONES, fase);
            dialogo.sudo = SudoAprobacion::de(NecesidadSudo::ConClave, false);
            dialogo
        };
        assert!(con_clave(FaseAprobacion::Revisando).pide_texto());
        assert!(con_clave(FaseAprobacion::PideSudo).pide_texto());
        assert!(con_clave(FaseAprobacion::Motivo).pide_texto());
        for fase in [
            FaseAprobacion::Cargando,
            FaseAprobacion::Aprobando,
            FaseAprobacion::Rechazando,
            FaseAprobacion::Lectura,
        ] {
            assert!(!con_clave(fase).pide_texto(), "{fase:?}");
        }
        // Sin contraseña que pedir, solo el motivo.
        let sin_clave = DialogoAprobacion::nuevo(RANGO_APROBACIONES, FaseAprobacion::Revisando);
        assert!(!sin_clave.pide_texto());
        // Con la contraseña ya en memoria, el campo no se ve.
        let mut en_memoria =
            DialogoAprobacion::nuevo(RANGO_APROBACIONES, FaseAprobacion::Revisando);
        en_memoria.sudo = SudoAprobacion::de(NecesidadSudo::ConClave, true);
        assert!(!en_memoria.pide_texto());
    }

    /// Marcar un diálogo obsoleto pone a cero lo que se escribía (la contraseña,
    /// la que viaja en la aprobación y el motivo) y no deja entrar más: ni
    /// teclas ni pegado.
    #[test]
    fn marcar_obsoleta_pone_a_cero_lo_escrito_y_no_acepta_mas_texto() {
        let mut dialogo = DialogoAprobacion::nuevo(RANGO_APROBACIONES, FaseAprobacion::Revisando);
        dialogo.sudo = SudoAprobacion::de(NecesidadSudo::ConClave, false);
        dialogo.sudo.campo.insertar_texto("hunter2-clave");
        assert!(dialogo.pegar_texto("x"), "antes, el pegado entra");
        dialogo.sudo.enviada = Some(Zeroizing::new("otra-clave".to_string()));
        dialogo.sudo.de_memoria = true;
        dialogo.motivo.texto = "usa reload".to_string();
        dialogo.marcar_obsoleta("ya no está pendiente");
        assert_eq!(dialogo.obsoleta.as_deref(), Some("ya no está pendiente"));
        assert!(dialogo.sudo.campo.esta_vacio());
        assert!(dialogo.sudo.enviada.is_none());
        assert!(!dialogo.sudo.de_memoria);
        assert!(dialogo.motivo.texto.is_empty());
        dialogo.sudo.foco = true;
        assert!(!dialogo.pegar_texto("más"), "el pegado no entra");
        assert!(!dialogo.pega_secreto());
        assert!(dialogo.sudo.campo.esta_vacio());
        // El depurado sigue sin enseñar nada secreto.
        assert!(!format!("{dialogo:?}").contains("hunter2"));
    }

    #[test]
    fn el_motivo_se_sanea_y_tiene_tope() {
        let mut campo = CampoTexto::default();
        insertar_motivo(&mut campo, "usa reload,\nno restart\u{7}\t.");
        assert_eq!(campo.texto, "usa reload, no restart .");
        insertar_motivo(&mut campo, &"a".repeat(2 * MOTIVO_MAXIMO));
        assert_eq!(campo.texto.chars().count(), MOTIVO_MAXIMO);
    }

    #[test]
    fn el_texto_de_la_resolucion_usa_el_mensaje_del_servidor() {
        let resolucion = ResolucionAgente {
            estado: EstadoPeticion::EnCurso,
            codigo: None,
            mensaje: Some("ya resuelta en otra ventana".into()),
        };
        let (texto, error) = texto_de_resolucion(true, "claude", "web-01", 1 << 50, &resolucion);
        assert_eq!(texto, "claude en web-01: ya resuelta en otra ventana");
        assert!(!error);

        let denegada = ResolucionAgente {
            estado: EstadoPeticion::Denegada,
            codigo: Some(CodigoError::SinPermiso),
            mensaje: Some("el modo se quitó".into()),
        };
        let (texto, error) = texto_de_resolucion(true, "claude", "web-01", 1 << 50, &denegada);
        assert_eq!(texto, "claude en web-01: el modo se quitó (sin_permiso)");
        assert!(error);

        let aprobada = ResolucionAgente {
            estado: EstadoPeticion::EnCurso,
            codigo: None,
            mensaje: None,
        };
        let (texto, error) = texto_de_resolucion(true, "claude", "web-01", 1 << 50, &aprobada);
        assert_eq!(texto, "aprobada y en curso: claude en web-01");
        assert!(!error);
        let rechazada = ResolucionAgente {
            estado: EstadoPeticion::Rechazada,
            codigo: None,
            mensaje: None,
        };
        let (texto, error) = texto_de_resolucion(false, "claude", "web-01", 1 << 50, &rechazada);
        assert_eq!(texto, "rechazada: claude en web-01");
        assert!(!error);
    }

    #[test]
    fn los_ids_de_esta_ventana_salen_de_su_rango_y_no_se_repiten() {
        let a = nueva_peticion();
        let b = nueva_peticion();
        assert!(a >= RANGO_APROBACIONES);
        assert!(b > a);
    }
}
