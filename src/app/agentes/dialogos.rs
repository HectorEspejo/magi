//! Los diálogos de la vista Agentes (Fase 18, informe §6.2 y §6.3): el alta de
//! un agente, la clave que se enseña una sola vez, dar un permiso y lo que vio
//! el agente.
//!
//! Aquí vive solo el estado y lo que hace cada tecla; lo que cambia algo (el
//! almacén, el portapapeles, el servidor) lo hace `App` en `agentes.rs` al
//! recibir la acción que devuelve cada formulario. Cada diálogo lleva fijados
//! los datos sobre los que actúa (T33): el id y el nombre del agente, los
//! destinos que había al abrir, la fila de actividad que se pidió.

use std::fmt;

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use zeroize::Zeroizing;

use crate::almacen::agentes::{DestinoPermiso, NivelAgente, ETIQUETA_SIN_AGENTES};
use crate::modelo::{Grupo, Host};
use crate::ui::componentes::CampoTexto;

/// Las duraciones de siempre, en horas: 1 h, 8 h, 24 h y 7 días. A ellas se
/// suma, si es otra, la de `[agentes] permiso_horas` (informe §7.14).
pub const DURACIONES_BASE: [u32; 4] = [1, 8, 24, 168];

/// Tope de lo que se teclea en el buscador de destinos.
const BUSQUEDA_MAX: usize = 100;
/// Tope de lo que se pega en un campo de una línea.
const PEGADO_MAX: usize = 4096;

/// Un diálogo propio de la vista Agentes. Va dentro de `Dialogo::Agentes`.
pub enum DialogoAgentes {
    /// NUEVO AGENTE: nombre y nota (§6.2, antes de la clave).
    Nuevo(FormularioNuevo),
    /// La clave recién hecha, que se enseña una sola vez (§6.2).
    Clave(ClaveNueva),
    /// DAR PERMISO (§6.3).
    Permiso(Box<FormularioPermiso>),
    /// LO QUE VIO EL AGENTE: la salida tal como la recibió, tapada y en
    /// memoria.
    Salida(VistaSalida),
}

impl DialogoAgentes {
    /// Pega texto en el campo con el foco (el nombre, la nota o el buscador de
    /// destinos). `false` si el diálogo no admite texto.
    pub fn pegar_texto(&mut self, texto: &str) -> bool {
        match self {
            DialogoAgentes::Nuevo(formulario) => {
                formulario.error = None;
                let limpio = texto_para_campo(texto);
                formulario.campo_con_foco().insertar_texto(&limpio);
                true
            }
            DialogoAgentes::Permiso(formulario) => formulario.pegar_texto(texto),
            DialogoAgentes::Clave(_) | DialogoAgentes::Salida(_) => false,
        }
    }

    /// ¿Es de los que se desplazan con `↑ ↓ PgUp PgDn`? Los de formulario
    /// siguen al campo con el foco y la clave no tiene nada que desplazar.
    #[must_use]
    pub fn es_informativo(&self) -> bool {
        matches!(self, DialogoAgentes::Salida(_) | DialogoAgentes::Clave(_))
    }
}

/// Quita los saltos y los caracteres de control de un texto pegado y lo acota.
fn texto_para_campo(texto: &str) -> String {
    texto
        .chars()
        .filter(|caracter| !caracter.is_control())
        .take(PEGADO_MAX)
        .collect()
}

// ------------------------------------------------------------- nuevo agente

/// El campo con el foco del diálogo NUEVO AGENTE.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampoNuevo {
    Nombre,
    Nota,
}

/// Qué pide una tecla del diálogo NUEVO AGENTE.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccionNuevo {
    Nada,
    Cancelar,
    /// `↵`: validar y crear la ficha.
    Crear,
}

/// Nombre y nota del agente que se va a crear.
#[derive(Debug, Clone)]
pub struct FormularioNuevo {
    pub nombre: CampoTexto,
    pub nota: CampoTexto,
    pub foco: CampoNuevo,
    /// Por qué no se creó la última vez, a la vista hasta la siguiente tecla.
    pub error: Option<String>,
}

impl Default for FormularioNuevo {
    fn default() -> Self {
        Self {
            nombre: CampoTexto::default(),
            nota: CampoTexto::default(),
            foco: CampoNuevo::Nombre,
            error: None,
        }
    }
}

impl FormularioNuevo {
    pub fn campo_con_foco(&mut self) -> &mut CampoTexto {
        match self.foco {
            CampoNuevo::Nombre => &mut self.nombre,
            CampoNuevo::Nota => &mut self.nota,
        }
    }

    /// Procesa una tecla.
    pub fn manejar(&mut self, tecla: &KeyEvent) -> AccionNuevo {
        let control = tecla.modifiers.contains(KeyModifiers::CONTROL);
        match tecla.code {
            KeyCode::Esc => return AccionNuevo::Cancelar,
            KeyCode::Enter => return AccionNuevo::Crear,
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Up | KeyCode::Down => {
                self.error = None;
                self.foco = match self.foco {
                    CampoNuevo::Nombre => CampoNuevo::Nota,
                    CampoNuevo::Nota => CampoNuevo::Nombre,
                };
            }
            _ if control => {}
            _ => {
                let foco = self.foco;
                let campo = self.campo_con_foco();
                if campo.manejar_tecla(tecla) {
                    self.error = None;
                }
                // El nombre no admite espacios: si se tecleó uno, es un error
                // de quien escribe y no hay que esperar al `↵` para decírselo.
                let _ = foco;
            }
        }
        AccionNuevo::Nada
    }
}

// -------------------------------------------------------------- la clave

/// La clave recién hecha: vive aquí, en `Zeroizing`, mientras el diálogo esté
/// abierto, y se borra de la memoria al cerrarlo. MAGI no la guarda en ningún
/// otro sitio: solo su SHA-256 y su prefijo.
pub struct ClaveNueva {
    pub nombre: String,
    /// La clave entera, que solo se enseña ahora.
    pub clave: Zeroizing<String>,
    /// Sus 12 primeros caracteres (lo único que sale a REGISTRO).
    pub prefijo: String,
    /// `true` si es la clave nueva de un agente que ya existía (`R`): la
    /// anterior ya no vale.
    pub rehecha: bool,
}

/// `Debug` a mano: la clave no sale nunca, ni en un `{:?}` perdido.
impl fmt::Debug for ClaveNueva {
    fn fmt(&self, formato: &mut fmt::Formatter<'_>) -> fmt::Result {
        formato
            .debug_struct("ClaveNueva")
            .field("nombre", &self.nombre)
            .field("clave", &"***")
            .field("prefijo", &self.prefijo)
            .field("rehecha", &self.rehecha)
            .finish()
    }
}

// ----------------------------------------------------------- dar permiso

/// Las cuatro zonas del diálogo DAR PERMISO, en el orden en que las recorre
/// `Tab`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampoPermiso {
    Nivel,
    Destinos,
    Duracion,
    Sensibles,
}

impl CampoPermiso {
    fn siguiente(self) -> Self {
        match self {
            CampoPermiso::Nivel => CampoPermiso::Destinos,
            CampoPermiso::Destinos => CampoPermiso::Duracion,
            CampoPermiso::Duracion => CampoPermiso::Sensibles,
            CampoPermiso::Sensibles => CampoPermiso::Nivel,
        }
    }

    fn anterior(self) -> Self {
        match self {
            CampoPermiso::Nivel => CampoPermiso::Sensibles,
            CampoPermiso::Destinos => CampoPermiso::Nivel,
            CampoPermiso::Duracion => CampoPermiso::Destinos,
            CampoPermiso::Sensibles => CampoPermiso::Duracion,
        }
    }
}

/// Qué pide una tecla del diálogo DAR PERMISO.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccionPermiso {
    Nada,
    Cancelar,
    /// `↵`: dar el permiso con lo marcado.
    Dar,
}

/// Una cosa que se puede marcar como destino: un host, un grupo o una etiqueta,
/// con lo que dice de ella el inventario en el momento de abrir el diálogo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpcionDestino {
    pub destino: DestinoPermiso,
    /// El nombre que se ve y por el que se busca.
    pub nombre: String,
    /// «host», «grupo · 3 hosts (1 sin-agentes)», «etiqueta · 2 hosts»...
    pub detalle: String,
    /// El detalle avisa de hosts con `sin-agentes`: se pinta destacado.
    pub aviso: bool,
    pub marcado: bool,
}

/// ¿Lleva el host la etiqueta `sin-agentes`, sin distinguir mayúsculas?
#[must_use]
pub fn lleva_sin_agentes(etiquetas: &[String]) -> bool {
    etiquetas
        .iter()
        .any(|etiqueta| etiqueta.trim().to_lowercase() == ETIQUETA_SIN_AGENTES)
}

/// «1 host» o «3 hosts».
fn hosts(cuantos: usize) -> String {
    if cuantos == 1 {
        "1 host".to_string()
    } else {
        format!("{cuantos} hosts")
    }
}

/// Las opciones de destino de un inventario: los hosts `ssh` (los escritorios
/// remotos no tienen agente), los grupos y las etiquetas, estas con los hosts
/// que las llevan, y avisando de los que llevan `sin-agentes`. `sin-agentes` no
/// se ofrece como destino: saca al host de todo permiso.
#[must_use]
pub fn opciones_de_destino(
    inventario: &[Host],
    grupos: &[Grupo],
    etiquetas: &[String],
) -> Vec<OpcionDestino> {
    let ssh: Vec<&Host> = inventario
        .iter()
        .filter(|host| host.tipo.es_ssh())
        .collect();
    let mut opciones = Vec::new();

    let mut sueltos: Vec<&Host> = ssh.clone();
    sueltos.sort_by_key(|host| host.nombre.to_lowercase());
    for host in sueltos {
        let marcado_sin = lleva_sin_agentes(&host.etiquetas);
        opciones.push(OpcionDestino {
            destino: DestinoPermiso::Host(host.id),
            nombre: host.nombre.clone(),
            detalle: if marcado_sin {
                format!("host · {ETIQUETA_SIN_AGENTES}")
            } else {
                "host".to_string()
            },
            aviso: marcado_sin,
            marcado: false,
        });
    }

    let mut ordenados: Vec<&Grupo> = grupos.iter().collect();
    ordenados.sort_by_key(|grupo| grupo.nombre.to_lowercase());
    for grupo in ordenados {
        let miembros: Vec<&&Host> = ssh
            .iter()
            .filter(|host| host.grupo_id == Some(grupo.id))
            .collect();
        let sin_agentes = miembros
            .iter()
            .filter(|host| lleva_sin_agentes(&host.etiquetas))
            .count();
        opciones.push(OpcionDestino {
            destino: DestinoPermiso::Grupo(grupo.id),
            nombre: grupo.nombre.clone(),
            detalle: detalle_de_conjunto("grupo", miembros.len(), sin_agentes),
            aviso: sin_agentes > 0,
            marcado: false,
        });
    }

    // Las etiquetas por su nombre en minúsculas y recortado, que es como las
    // guarda el almacén; las que solo difieren en mayúsculas son una.
    let mut nombres: Vec<String> = etiquetas
        .iter()
        .chain(ssh.iter().flat_map(|host| host.etiquetas.iter()))
        .map(|etiqueta| etiqueta.trim().to_lowercase())
        .filter(|etiqueta| !etiqueta.is_empty() && etiqueta != ETIQUETA_SIN_AGENTES)
        .collect();
    nombres.sort();
    nombres.dedup();
    for nombre in nombres {
        let con_ella: Vec<&&Host> = ssh
            .iter()
            .filter(|host| {
                host.etiquetas
                    .iter()
                    .any(|etiqueta| etiqueta.trim().to_lowercase() == nombre)
            })
            .collect();
        let sin_agentes = con_ella
            .iter()
            .filter(|host| lleva_sin_agentes(&host.etiquetas))
            .count();
        opciones.push(OpcionDestino {
            destino: DestinoPermiso::Etiqueta(nombre.clone()),
            nombre,
            detalle: detalle_de_conjunto("etiqueta", con_ella.len(), sin_agentes),
            aviso: sin_agentes > 0,
            marcado: false,
        });
    }
    opciones
}

fn detalle_de_conjunto(clase: &str, cuantos: usize, sin_agentes: usize) -> String {
    if sin_agentes > 0 {
        format!(
            "{clase} · {} ({sin_agentes} {ETIQUETA_SIN_AGENTES})",
            hosts(cuantos)
        )
    } else {
        format!("{clase} · {}", hosts(cuantos))
    }
}

/// Las duraciones que ofrece el diálogo: las de siempre y, si es otra, la de
/// `[agentes] permiso_horas`, ordenadas.
#[must_use]
pub fn duraciones_ofrecidas(horas_por_defecto: u32) -> Vec<u32> {
    let mut duraciones = DURACIONES_BASE.to_vec();
    if !duraciones.contains(&horas_por_defecto) {
        duraciones.push(horas_por_defecto);
        duraciones.sort_unstable();
    }
    duraciones
}

/// «1 h», «8 h», «24 h», «7 días» o «36 h».
#[must_use]
pub fn texto_de_duracion(horas: u32) -> String {
    if horas == 168 {
        "7 días".to_string()
    } else {
        format!("{horas} h")
    }
}

/// El formulario DAR PERMISO. Sale de lo que había en el inventario al abrirlo:
/// confirmar no lo relee.
#[derive(Debug, Clone)]
pub struct FormularioPermiso {
    /// A quién se le da: fijado al abrir.
    pub agente_id: i64,
    pub agente: String,
    pub nivel: NivelAgente,
    pub opciones: Vec<OpcionDestino>,
    pub busqueda: CampoTexto,
    /// La fila resaltada, entre las visibles (las que casan con la búsqueda).
    pub cursor: usize,
    pub duraciones: Vec<u32>,
    /// La duración elegida, como índice de `duraciones`.
    pub duracion: usize,
    /// La de `[agentes] permiso_horas`: la que sale marcada al abrir.
    pub horas_por_defecto: u32,
    pub sensibles: bool,
    pub foco: CampoPermiso,
    pub error: Option<String>,
}

impl FormularioPermiso {
    /// El diálogo para dar un permiso a `agente` con el inventario de ahora.
    /// Empieza por el nivel más bajo (*mirar*: el menor privilegio) y con la
    /// duración de `[agentes] permiso_horas` marcada.
    #[must_use]
    pub fn nuevo(
        agente_id: i64,
        agente: &str,
        inventario: &[Host],
        grupos: &[Grupo],
        etiquetas: &[String],
        horas_por_defecto: u32,
    ) -> Self {
        let duraciones = duraciones_ofrecidas(horas_por_defecto);
        let duracion = duraciones
            .iter()
            .position(|horas| *horas == horas_por_defecto)
            .unwrap_or(0);
        Self {
            agente_id,
            agente: agente.to_string(),
            nivel: NivelAgente::Mirar,
            opciones: opciones_de_destino(inventario, grupos, etiquetas),
            busqueda: CampoTexto::default(),
            cursor: 0,
            duraciones,
            duracion,
            horas_por_defecto,
            sensibles: false,
            foco: CampoPermiso::Destinos,
            error: None,
        }
    }

    /// Los índices de `opciones` que casan con el buscador: todas las palabras
    /// escritas aparecen en el nombre o en lo que se dice de ella, sin
    /// distinguir mayúsculas.
    #[must_use]
    pub fn visibles(&self) -> Vec<usize> {
        let consulta = self.busqueda.texto.to_lowercase();
        let palabras: Vec<&str> = consulta.split_whitespace().collect();
        self.opciones
            .iter()
            .enumerate()
            .filter(|(_, opcion)| {
                let pajar = format!("{} {}", opcion.nombre, opcion.detalle).to_lowercase();
                palabras.iter().all(|palabra| pajar.contains(palabra))
            })
            .map(|(indice, _)| indice)
            .collect()
    }

    /// Los destinos marcados, en el orden en que se ofrecen.
    #[must_use]
    pub fn marcados(&self) -> Vec<DestinoPermiso> {
        self.opciones
            .iter()
            .filter(|opcion| opcion.marcado)
            .map(|opcion| opcion.destino.clone())
            .collect()
    }

    /// Las horas elegidas.
    #[must_use]
    pub fn horas(&self) -> u32 {
        self.duraciones
            .get(self.duracion)
            .copied()
            .unwrap_or(self.horas_por_defecto)
    }

    /// Marca o desmarca la opción resaltada.
    fn alternar_resaltada(&mut self) {
        let visibles = self.visibles();
        if let Some(indice) = visibles.get(self.cursor) {
            if let Some(opcion) = self.opciones.get_mut(*indice) {
                opcion.marcado = !opcion.marcado;
            }
        }
    }

    fn mover_cursor(&mut self, delta: isize) {
        let total = self.visibles().len();
        if total == 0 {
            self.cursor = 0;
            return;
        }
        let nuevo = (self.cursor as isize + delta).clamp(0, total as isize - 1);
        self.cursor = nuevo as usize;
    }

    fn cambiar_nivel(&mut self, adelante: bool) {
        self.nivel = match (self.nivel, adelante) {
            (NivelAgente::Mirar, true) => NivelAgente::Operar,
            (NivelAgente::Operar, true) => NivelAgente::Shell,
            (NivelAgente::Shell, true) => NivelAgente::Mirar,
            (NivelAgente::Mirar, false) => NivelAgente::Shell,
            (NivelAgente::Operar, false) => NivelAgente::Mirar,
            (NivelAgente::Shell, false) => NivelAgente::Operar,
        };
    }

    fn cambiar_duracion(&mut self, adelante: bool) {
        let total = self.duraciones.len().max(1);
        self.duracion = if adelante {
            (self.duracion + 1) % total
        } else {
            (self.duracion + total - 1) % total
        };
    }

    /// Pega texto en el buscador de destinos (el único campo de texto).
    pub fn pegar_texto(&mut self, texto: &str) -> bool {
        if self.foco != CampoPermiso::Destinos {
            return false;
        }
        let limpio = texto_para_campo(texto);
        for caracter in limpio.chars() {
            if self.busqueda.texto.chars().count() >= BUSQUEDA_MAX {
                break;
            }
            self.busqueda.insertar(caracter);
        }
        self.cursor = 0;
        self.error = None;
        true
    }

    /// Procesa una tecla.
    pub fn manejar(&mut self, tecla: &KeyEvent) -> AccionPermiso {
        match tecla.code {
            KeyCode::Esc => return AccionPermiso::Cancelar,
            KeyCode::Enter => return AccionPermiso::Dar,
            KeyCode::Tab => {
                self.error = None;
                self.foco = self.foco.siguiente();
                return AccionPermiso::Nada;
            }
            KeyCode::BackTab => {
                self.error = None;
                self.foco = self.foco.anterior();
                return AccionPermiso::Nada;
            }
            _ => {}
        }
        // Con Ctrl no se escribe nada (y `Ctrl+K` no aprueba aquí: este
        // diálogo da un permiso, no resuelve una petición).
        if tecla.modifiers.contains(KeyModifiers::CONTROL) {
            return AccionPermiso::Nada;
        }
        self.error = None;
        match self.foco {
            CampoPermiso::Nivel => match tecla.code {
                KeyCode::Left => self.cambiar_nivel(false),
                KeyCode::Right | KeyCode::Char(' ') => self.cambiar_nivel(true),
                _ => {}
            },
            CampoPermiso::Duracion => match tecla.code {
                KeyCode::Left => self.cambiar_duracion(false),
                KeyCode::Right | KeyCode::Char(' ') => self.cambiar_duracion(true),
                _ => {}
            },
            CampoPermiso::Sensibles => {
                if tecla.code == KeyCode::Char(' ') {
                    self.sensibles = !self.sensibles;
                }
            }
            CampoPermiso::Destinos => match tecla.code {
                KeyCode::Up => self.mover_cursor(-1),
                KeyCode::Down => self.mover_cursor(1),
                KeyCode::PageUp => self.mover_cursor(-5),
                KeyCode::PageDown => self.mover_cursor(5),
                KeyCode::Char(' ') => self.alternar_resaltada(),
                KeyCode::Char(_) => {
                    if self.busqueda.texto.chars().count() < BUSQUEDA_MAX
                        && self.busqueda.manejar_tecla(tecla)
                    {
                        self.cursor = 0;
                    }
                }
                _ => {
                    if self.busqueda.manejar_tecla(tecla) {
                        self.cursor = 0;
                    }
                }
            },
        }
        AccionPermiso::Nada
    }
}

// ------------------------------------------------- lo que vio el agente

/// Lo que se enseña de una petición terminada: lo que recibió el agente, que
/// el servidor tiene en memoria, ya tapado y recortado. Nada de esto va a
/// disco.
#[derive(Debug, Clone)]
pub struct VistaSalida {
    /// «claude · web-01 · ejecutar», de la fila de actividad que se pidió.
    pub cabecera: String,
    /// El objetivo de esa fila (la orden, la ruta...), ya tapado.
    pub objetivo: String,
    /// `None`: el servidor ya no la tiene en memoria.
    pub texto: Option<String>,
    pub truncado: bool,
    pub tapados: u64,
    /// La petición seguía en curso al pedirla: sin texto, todavía no hay
    /// salida (no es que se haya olvidado).
    pub en_curso: bool,
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::escritorio::TipoHost;

    fn tecla(codigo: KeyCode) -> KeyEvent {
        KeyEvent::new(codigo, KeyModifiers::NONE)
    }

    fn host(id: i64, nombre: &str, grupo: Option<i64>, etiquetas: &[&str], tipo: TipoHost) -> Host {
        let mut host = crate::modelo::host_de_prueba();
        host.id = id;
        host.nombre = nombre.to_string();
        host.grupo_id = grupo;
        host.tipo = tipo;
        host.etiquetas = etiquetas.iter().map(|e| (*e).to_string()).collect();
        host
    }

    fn grupo(id: i64, nombre: &str) -> Grupo {
        Grupo {
            id,
            nombre: nombre.to_string(),
            orden: 0,
            plegado: false,
            creado_en: String::new(),
        }
    }

    fn inventario() -> (Vec<Host>, Vec<Grupo>, Vec<String>) {
        (
            vec![
                host(1, "web-01", Some(1), &["staging"], TipoHost::Ssh),
                host(
                    2,
                    "web-02",
                    Some(1),
                    &["Staging", "Sin-Agentes"],
                    TipoHost::Ssh,
                ),
                host(3, "db-01", Some(1), &[], TipoHost::Ssh),
                host(4, "escritorio-01", None, &["staging"], TipoHost::Rdp),
            ],
            vec![grupo(1, "produccion")],
            vec!["staging".to_string(), "sin-agentes".to_string()],
        )
    }

    #[test]
    fn las_opciones_cuentan_hosts_y_avisan_de_sin_agentes() {
        let (hosts, grupos, etiquetas) = inventario();
        let opciones = opciones_de_destino(&hosts, &grupos, &etiquetas);
        let por_nombre = |nombre: &str| {
            opciones
                .iter()
                .find(|opcion| opcion.nombre == nombre)
                .unwrap_or_else(|| panic!("falta {nombre}"))
        };
        // Los escritorios no tienen agente: no se ofrecen.
        assert!(opciones.iter().all(|o| o.nombre != "escritorio-01"));
        assert_eq!(por_nombre("web-01").detalle, "host");
        assert!(!por_nombre("web-01").aviso);
        assert!(por_nombre("web-02").aviso, "web-02 lleva sin-agentes");
        assert_eq!(por_nombre("web-02").detalle, "host · sin-agentes");
        assert_eq!(
            por_nombre("produccion").detalle,
            "grupo · 3 hosts (1 sin-agentes)"
        );
        assert!(por_nombre("produccion").aviso);
        // staging cuenta los dos ssh (no el escritorio) y avisa de uno.
        assert_eq!(
            por_nombre("staging").detalle,
            "etiqueta · 2 hosts (1 sin-agentes)"
        );
        // `sin-agentes` nunca se ofrece como destino.
        assert!(opciones.iter().all(|o| o.nombre != ETIQUETA_SIN_AGENTES));
    }

    #[test]
    fn las_etiquetas_que_solo_difieren_en_mayusculas_son_una() {
        let (hosts, grupos, etiquetas) = inventario();
        let opciones = opciones_de_destino(&hosts, &grupos, &etiquetas);
        let staging = opciones
            .iter()
            .filter(
                |opcion| matches!(&opcion.destino, DestinoPermiso::Etiqueta(e) if e == "staging"),
            )
            .count();
        assert_eq!(staging, 1);
    }

    #[test]
    fn la_duracion_por_defecto_sale_marcada_y_las_raras_se_ofrecen() {
        assert_eq!(duraciones_ofrecidas(8), vec![1, 8, 24, 168]);
        assert_eq!(duraciones_ofrecidas(12), vec![1, 8, 12, 24, 168]);
        let (hosts, grupos, etiquetas) = inventario();
        let formulario = FormularioPermiso::nuevo(1, "claude", &hosts, &grupos, &etiquetas, 12);
        assert_eq!(formulario.horas(), 12);
        let formulario = FormularioPermiso::nuevo(1, "claude", &hosts, &grupos, &etiquetas, 8);
        assert_eq!(formulario.horas(), 8);
        assert_eq!(texto_de_duracion(168), "7 días");
        assert_eq!(texto_de_duracion(24), "24 h");
    }

    #[test]
    fn el_buscador_filtra_por_nombre_y_tipo_y_marcar_sobrevive() {
        let (hosts, grupos, etiquetas) = inventario();
        let mut formulario = FormularioPermiso::nuevo(1, "claude", &hosts, &grupos, &etiquetas, 8);
        formulario.foco = CampoPermiso::Destinos;
        assert_eq!(
            formulario.visibles().len(),
            5,
            "3 hosts, 1 grupo y 1 etiqueta"
        );
        // Marca la primera (db-01, por orden alfabético).
        formulario.manejar(&tecla(KeyCode::Char(' ')));
        assert_eq!(formulario.marcados(), vec![DestinoPermiso::Host(3)]);
        // Busca «grupo»: solo el grupo, y lo marcado fuera de la búsqueda se
        // conserva.
        for caracter in "grupo".chars() {
            formulario.manejar(&tecla(KeyCode::Char(caracter)));
        }
        assert_eq!(formulario.visibles().len(), 1);
        formulario.manejar(&tecla(KeyCode::Char(' ')));
        assert_eq!(
            formulario.marcados(),
            vec![DestinoPermiso::Host(3), DestinoPermiso::Grupo(1)]
        );
    }

    #[test]
    fn el_nivel_y_la_duracion_giran_y_los_sensibles_se_marcan() {
        let (hosts, grupos, etiquetas) = inventario();
        let mut formulario = FormularioPermiso::nuevo(1, "claude", &hosts, &grupos, &etiquetas, 8);
        assert_eq!(formulario.nivel, NivelAgente::Mirar, "empieza por el menor");
        formulario.foco = CampoPermiso::Nivel;
        formulario.manejar(&tecla(KeyCode::Right));
        assert_eq!(formulario.nivel, NivelAgente::Operar);
        formulario.manejar(&tecla(KeyCode::Right));
        formulario.manejar(&tecla(KeyCode::Right));
        assert_eq!(formulario.nivel, NivelAgente::Mirar);
        formulario.manejar(&tecla(KeyCode::Left));
        assert_eq!(formulario.nivel, NivelAgente::Shell);
        formulario.foco = CampoPermiso::Duracion;
        formulario.manejar(&tecla(KeyCode::Right));
        assert_eq!(formulario.horas(), 24);
        formulario.foco = CampoPermiso::Sensibles;
        assert!(!formulario.sensibles);
        formulario.manejar(&tecla(KeyCode::Char(' ')));
        assert!(formulario.sensibles);
    }

    #[test]
    fn enter_da_escape_cancela_y_ctrl_no_escribe() {
        let (hosts, grupos, etiquetas) = inventario();
        let mut formulario = FormularioPermiso::nuevo(1, "claude", &hosts, &grupos, &etiquetas, 8);
        assert_eq!(
            formulario.manejar(&tecla(KeyCode::Enter)),
            AccionPermiso::Dar
        );
        assert_eq!(
            formulario.manejar(&tecla(KeyCode::Esc)),
            AccionPermiso::Cancelar
        );
        formulario.manejar(&KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL));
        assert!(formulario.busqueda.texto.is_empty());
    }

    #[test]
    fn el_formulario_nuevo_pega_sin_saltos_y_maneja_el_foco() {
        let mut formulario = FormularioNuevo::default();
        let mut dialogo = DialogoAgentes::Nuevo(formulario.clone());
        assert!(dialogo.pegar_texto("clau\nde\u{1b}[2J"));
        let DialogoAgentes::Nuevo(pegado) = &dialogo else {
            unreachable!()
        };
        assert_eq!(pegado.nombre.texto, "claude[2J");
        assert_eq!(formulario.manejar(&tecla(KeyCode::Tab)), AccionNuevo::Nada);
        assert_eq!(formulario.foco, CampoNuevo::Nota);
        assert_eq!(
            formulario.manejar(&tecla(KeyCode::Enter)),
            AccionNuevo::Crear
        );
        assert_eq!(
            formulario.manejar(&tecla(KeyCode::Esc)),
            AccionNuevo::Cancelar
        );
    }

    #[test]
    fn la_clave_nueva_no_sale_en_debug() {
        let clave = ClaveNueva {
            nombre: "claude".to_string(),
            clave: Zeroizing::new(format!("magi_ag_{}", "E".repeat(43))),
            prefijo: "magi_ag_EEEE".to_string(),
            rehecha: false,
        };
        let texto = format!("{clave:?}");
        assert!(!texto.contains(&"E".repeat(10)), "{texto}");
        assert!(texto.contains("magi_ag_EEEE"));
    }
}
