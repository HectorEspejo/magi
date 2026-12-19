//! Los diálogos de la vista Agentes (Fase 18b, informe §6.3, §6.4 y §6.6): dar
//! un modo (MODO PARA AGENTES), configurar un agente (CONFIGURAR UN AGENTE) y lo
//! que vio el agente.
//!
//! Aquí vive solo el estado y lo que hace cada tecla; lo que cambia algo (el
//! almacén, la clave, el portapapeles, el servidor) lo hace `App` en
//! `agentes.rs` al recibir la acción que devuelve cada formulario. Cada diálogo
//! lleva fijados los datos sobre los que actúa (T33): los destinos que había al
//! abrir, el prefijo de la clave, la fila de actividad que se pidió.

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::agentes::clave::EstadoFichero;
use crate::agentes::config_claude::ClienteBloque;
use crate::agentes::nombre;
use crate::almacen::agentes::{
    DestinoModo, ModoAgente, DURACIONES_LIBRE_MIN, ETIQUETA_SIN_AGENTES,
};
use crate::modelo::{Grupo, Host};
use crate::ui::componentes::CampoTexto;

/// Las duraciones de siempre de *mirar* y *con aprobación*, en horas: 1 h,
/// 8 h, 24 h y 7 días. A ellas se suma, si es otra, la de `[agentes]
/// modo_horas` (informe §7.2).
pub const DURACIONES_BASE: [u32; 4] = [1, 8, 24, 168];

/// Tope de lo que se teclea en el buscador de destinos.
const BUSQUEDA_MAX: usize = 100;
/// Tope de lo que se teclea en el nombre de un agente: se normaliza a 32 al
/// usarlo (`agentes::nombre`), pero se deja escribir algo más para corregir.
const NOMBRE_MAX: usize = 64;
/// Tope de lo que se pega en un campo de una línea.
const PEGADO_MAX: usize = 4096;

/// Un diálogo propio de la vista Agentes. Va dentro de `Dialogo::Agentes`.
pub enum DialogoAgentes {
    /// MODO PARA AGENTES (§6.4): modo, destinos y duración.
    Modo(Box<FormularioModo>),
    /// CONFIGURAR UN AGENTE (§6.6): para qué cliente, su nombre y copiar el
    /// bloque.
    Configurar(FormularioConfigurar),
    /// LO QUE VIO EL AGENTE: la salida tal como la recibió, tapada y en
    /// memoria.
    Salida(VistaSalida),
}

impl DialogoAgentes {
    /// Pega texto en el campo con el foco (el buscador de destinos o el nombre
    /// del agente). `false` si el diálogo no admite texto ahí.
    pub fn pegar_texto(&mut self, texto: &str) -> bool {
        match self {
            DialogoAgentes::Modo(formulario) => formulario.pegar_texto(texto),
            DialogoAgentes::Configurar(formulario) => formulario.pegar_texto(texto),
            DialogoAgentes::Salida(_) => false,
        }
    }

    /// ¿Es de los que se desplazan con `↑ ↓ PgUp PgDn`? Los de formulario
    /// siguen al campo con el foco.
    #[must_use]
    pub fn es_informativo(&self) -> bool {
        matches!(self, DialogoAgentes::Salida(_))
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

// ------------------------------------------------------------ dar un modo

/// Las tres zonas del diálogo MODO PARA AGENTES, en el orden en que las recorre
/// `Tab`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampoModo {
    Modo,
    Destinos,
    Duracion,
}

impl CampoModo {
    fn siguiente(self) -> Self {
        match self {
            CampoModo::Modo => CampoModo::Destinos,
            CampoModo::Destinos => CampoModo::Duracion,
            CampoModo::Duracion => CampoModo::Modo,
        }
    }

    fn anterior(self) -> Self {
        match self {
            CampoModo::Modo => CampoModo::Duracion,
            CampoModo::Destinos => CampoModo::Modo,
            CampoModo::Duracion => CampoModo::Destinos,
        }
    }
}

/// Qué pide una tecla del diálogo MODO PARA AGENTES.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccionModo {
    Nada,
    Cancelar,
    /// `↵`: dar el modo con lo marcado.
    Dar,
}

/// Una cosa que se puede marcar como destino: «todos los hosts», un host, un
/// grupo o una etiqueta, con lo que dice de ella el inventario en el momento
/// de abrir el diálogo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpcionDestino {
    pub destino: DestinoModo,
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

/// El nombre de la opción «todos los hosts».
pub const NOMBRE_TODOS: &str = "todos los hosts";

/// Las opciones de destino de un inventario: «todos los hosts» (también los que
/// se añadan después; el detalle cuenta los de ahora), los hosts `ssh`
/// (los escritorios remotos no tienen agente), los grupos y las etiquetas,
/// estas con los hosts que las llevan, y avisando de los que llevan
/// `sin-agentes`. `sin-agentes` no se ofrece como destino: saca al host de todo
/// modo, también de «todos».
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

    let sin_agentes_en_total = ssh
        .iter()
        .filter(|host| lleva_sin_agentes(&host.etiquetas))
        .count();
    opciones.push(OpcionDestino {
        destino: DestinoModo::Todos,
        nombre: NOMBRE_TODOS.to_string(),
        detalle: detalle_de_conjunto("todos", ssh.len(), sin_agentes_en_total),
        aviso: sin_agentes_en_total > 0,
        marcado: false,
    });

    let mut sueltos: Vec<&Host> = ssh.clone();
    sueltos.sort_by_key(|host| host.nombre.to_lowercase());
    for host in sueltos {
        let marcado_sin = lleva_sin_agentes(&host.etiquetas);
        opciones.push(OpcionDestino {
            destino: DestinoModo::Host(host.id),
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
            destino: DestinoModo::Grupo(grupo.id),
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
            destino: DestinoModo::Etiqueta(nombre.clone()),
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

/// Las duraciones en horas que ofrece el diálogo para *mirar* y *con
/// aprobación*: las de siempre y, si es otra, la de `[agentes] modo_horas`,
/// ordenadas.
#[must_use]
pub fn duraciones_ofrecidas(horas_por_defecto: u32) -> Vec<u32> {
    let mut duraciones = DURACIONES_BASE.to_vec();
    if !duraciones.contains(&horas_por_defecto) {
        duraciones.push(horas_por_defecto);
        duraciones.sort_unstable();
    }
    duraciones
}

/// «15 min», «1 h», «4 h», «24 h», «7 días» o «36 h», de una duración en
/// minutos.
#[must_use]
pub fn texto_de_duracion(minutos: u32) -> String {
    if minutos == 168 * 60 {
        "7 días".to_string()
    } else if minutos % 60 == 0 {
        format!("{} h", minutos / 60)
    } else {
        format!("{minutos} min")
    }
}

/// El modo siguiente (o el anterior) al recorrerlos con las flechas, de menos
/// a más.
fn modo_vecino(modo: ModoAgente, adelante: bool) -> ModoAgente {
    match (modo, adelante) {
        (ModoAgente::Mirar, true) | (ModoAgente::Libre, false) => ModoAgente::ConAprobacion,
        (ModoAgente::ConAprobacion, true) | (ModoAgente::Mirar, false) => ModoAgente::Libre,
        (ModoAgente::Libre, true) | (ModoAgente::ConAprobacion, false) => ModoAgente::Mirar,
    }
}

/// El formulario MODO PARA AGENTES. Sale de lo que había en el inventario al
/// abrirlo: confirmar no lo relee.
#[derive(Debug, Clone)]
pub struct FormularioModo {
    pub modo: ModoAgente,
    pub opciones: Vec<OpcionDestino>,
    pub busqueda: CampoTexto,
    /// La fila resaltada, entre las visibles (las que casan con la búsqueda).
    pub cursor: usize,
    /// Las duraciones en horas de *mirar* y *con aprobación* y la elegida.
    pub horas: Vec<u32>,
    pub indice_horas: usize,
    /// La duración elegida de la vía libre, como índice de
    /// `DURACIONES_LIBRE_MIN`.
    pub indice_libre: usize,
    pub foco: CampoModo,
    pub error: Option<String>,
}

impl FormularioModo {
    /// El diálogo con el inventario de ahora. Empieza por *mirar* (el menor
    /// privilegio) y con las duraciones de `[agentes] modo_horas` y
    /// `libre_min` marcadas.
    #[must_use]
    pub fn nuevo(
        inventario: &[Host],
        grupos: &[Grupo],
        etiquetas: &[String],
        horas_por_defecto: u32,
        libre_por_defecto_min: u32,
    ) -> Self {
        let horas = duraciones_ofrecidas(horas_por_defecto);
        let indice_horas = horas
            .iter()
            .position(|h| *h == horas_por_defecto)
            .unwrap_or(0);
        let indice_libre = DURACIONES_LIBRE_MIN
            .iter()
            .position(|m| *m == libre_por_defecto_min)
            .unwrap_or(1);
        Self {
            modo: ModoAgente::Mirar,
            opciones: opciones_de_destino(inventario, grupos, etiquetas),
            busqueda: CampoTexto::default(),
            cursor: 0,
            horas,
            indice_horas,
            indice_libre,
            foco: CampoModo::Destinos,
            error: None,
        }
    }

    /// ¿Se ofrece esta opción con el modo elegido? «Todos los hosts» no vale
    /// para la vía libre (D512).
    fn se_ofrece(&self, opcion: &OpcionDestino) -> bool {
        !(self.modo == ModoAgente::Libre && opcion.destino == DestinoModo::Todos)
    }

    /// Los índices de `opciones` que se ofrecen y casan con el buscador: todas
    /// las palabras escritas aparecen en el nombre o en lo que se dice de ella,
    /// sin distinguir mayúsculas.
    #[must_use]
    pub fn visibles(&self) -> Vec<usize> {
        let consulta = self.busqueda.texto.to_lowercase();
        let palabras: Vec<&str> = consulta.split_whitespace().collect();
        self.opciones
            .iter()
            .enumerate()
            .filter(|(_, opcion)| self.se_ofrece(opcion))
            .filter(|(_, opcion)| {
                let pajar = format!("{} {}", opcion.nombre, opcion.detalle).to_lowercase();
                palabras.iter().all(|palabra| pajar.contains(palabra))
            })
            .map(|(indice, _)| indice)
            .collect()
    }

    /// Los destinos marcados que valen con el modo elegido, en el orden en que
    /// se ofrecen.
    #[must_use]
    pub fn marcados(&self) -> Vec<DestinoModo> {
        self.opciones
            .iter()
            .filter(|opcion| opcion.marcado && self.se_ofrece(opcion))
            .map(|opcion| opcion.destino.clone())
            .collect()
    }

    /// Las duraciones que se ofrecen con el modo elegido, en minutos.
    #[must_use]
    pub fn duraciones_min(&self) -> Vec<u32> {
        match self.modo {
            ModoAgente::Libre => DURACIONES_LIBRE_MIN.to_vec(),
            ModoAgente::Mirar | ModoAgente::ConAprobacion => {
                self.horas.iter().map(|horas| horas * 60).collect()
            }
        }
    }

    /// La posición de la duración elegida en [`Self::duraciones_min`].
    #[must_use]
    pub fn indice_duracion(&self) -> usize {
        match self.modo {
            ModoAgente::Libre => self.indice_libre,
            ModoAgente::Mirar | ModoAgente::ConAprobacion => self.indice_horas,
        }
    }

    /// Los minutos elegidos.
    #[must_use]
    pub fn duracion_min(&self) -> u32 {
        let duraciones = self.duraciones_min();
        duraciones
            .get(self.indice_duracion())
            .or_else(|| duraciones.first())
            .copied()
            .unwrap_or(60)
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

    /// Cambia de modo. Al pasar a la vía libre, «todos los hosts» deja de
    /// ofrecerse y se desmarca: volver a otro modo no lo marca solo.
    fn cambiar_modo(&mut self, adelante: bool) {
        self.modo = modo_vecino(self.modo, adelante);
        if self.modo == ModoAgente::Libre {
            for opcion in &mut self.opciones {
                if opcion.destino == DestinoModo::Todos {
                    opcion.marcado = false;
                }
            }
        }
        let total = self.visibles().len();
        self.cursor = self.cursor.min(total.saturating_sub(1));
    }

    fn cambiar_duracion(&mut self, adelante: bool) {
        let total = self.duraciones_min().len().max(1);
        let actual = self.indice_duracion();
        let nuevo = if adelante {
            (actual + 1) % total
        } else {
            (actual + total - 1) % total
        };
        match self.modo {
            ModoAgente::Libre => self.indice_libre = nuevo,
            ModoAgente::Mirar | ModoAgente::ConAprobacion => self.indice_horas = nuevo,
        }
    }

    /// Pega texto en el buscador de destinos (el único campo de texto).
    pub fn pegar_texto(&mut self, texto: &str) -> bool {
        if self.foco != CampoModo::Destinos {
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
    pub fn manejar(&mut self, tecla: &KeyEvent) -> AccionModo {
        match tecla.code {
            KeyCode::Esc => return AccionModo::Cancelar,
            KeyCode::Enter => return AccionModo::Dar,
            KeyCode::Tab => {
                self.error = None;
                self.foco = self.foco.siguiente();
                return AccionModo::Nada;
            }
            KeyCode::BackTab => {
                self.error = None;
                self.foco = self.foco.anterior();
                return AccionModo::Nada;
            }
            _ => {}
        }
        // Con Ctrl no se escribe nada (y `Ctrl+K` no da nada aquí: en el
        // Sprint 2 abrirá la vía libre preparada, CONTRATO-S2-LIBRE).
        if tecla.modifiers.contains(KeyModifiers::CONTROL) {
            return AccionModo::Nada;
        }
        self.error = None;
        match self.foco {
            CampoModo::Modo => match tecla.code {
                KeyCode::Left => self.cambiar_modo(false),
                KeyCode::Right | KeyCode::Char(' ') => self.cambiar_modo(true),
                _ => {}
            },
            CampoModo::Duracion => match tecla.code {
                KeyCode::Left => self.cambiar_duracion(false),
                KeyCode::Right | KeyCode::Char(' ') => self.cambiar_duracion(true),
                _ => {}
            },
            CampoModo::Destinos => match tecla.code {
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
        AccionModo::Nada
    }
}

// ---------------------------------------------------- configurar un agente

/// El otro cliente (espacio o las flechas en «Para»).
fn el_otro(cliente: ClienteBloque) -> ClienteBloque {
    match cliente {
        ClienteBloque::Claude => ClienteBloque::Generico,
        ClienteBloque::Generico => ClienteBloque::Claude,
    }
}

/// Los campos del diálogo CONFIGURAR UN AGENTE.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampoConfigurar {
    Para,
    Nombre,
}

/// Qué pide una tecla del diálogo CONFIGURAR UN AGENTE.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccionConfigurar {
    Nada,
    Cerrar,
    /// `c` (o `↵`): copiar el bloque del cliente elegido.
    Copiar,
}

/// El diálogo CONFIGURAR UN AGENTE. La clave no vive aquí: solo su prefijo (la
/// de todos los agentes, guardada en `agentes.clave`) y cómo estaba su fichero
/// al abrirlo.
#[derive(Debug, Clone)]
pub struct FormularioConfigurar {
    pub para: ClienteBloque,
    pub nombre: CampoTexto,
    /// La persona escribió el nombre: cambiar de cliente ya no lo cambia.
    pub nombre_tocado: bool,
    /// El prefijo de la clave del equipo (`magi_ag_` y cuatro más).
    pub prefijo: String,
    /// Cómo estaba `agentes.clave` frente a `CLAVE_AGENTES` al abrir.
    pub fichero: EstadoFichero,
    pub foco: CampoConfigurar,
    /// Por qué no se copió la última vez, a la vista hasta la siguiente tecla.
    pub error: Option<String>,
}

impl FormularioConfigurar {
    /// El diálogo para Claude Code, con su nombre por defecto.
    #[must_use]
    pub fn nuevo(prefijo: &str, fichero: EstadoFichero) -> Self {
        Self {
            para: ClienteBloque::Claude,
            nombre: CampoTexto::nuevo(ClienteBloque::Claude.nombre_por_defecto()),
            nombre_tocado: false,
            prefijo: prefijo.to_string(),
            fichero,
            foco: CampoConfigurar::Para,
            error: None,
        }
    }

    /// El nombre tal como lo verá MAGI (normalizado: minúsculas, cifras y
    /// guiones, 32 como mucho; vacío, `agente`).
    #[must_use]
    pub fn nombre_efectivo(&self) -> String {
        nombre::normalizar(&self.nombre.texto)
    }

    fn cambiar_cliente(&mut self) {
        self.para = el_otro(self.para);
        if !self.nombre_tocado {
            self.nombre = CampoTexto::nuevo(self.para.nombre_por_defecto());
        }
    }

    /// Pega texto en el nombre (si tiene el foco).
    pub fn pegar_texto(&mut self, texto: &str) -> bool {
        if self.foco != CampoConfigurar::Nombre {
            return false;
        }
        for caracter in texto_para_campo(texto).chars() {
            if self.nombre.texto.chars().count() >= NOMBRE_MAX {
                break;
            }
            self.nombre.insertar(caracter);
        }
        self.nombre_tocado = true;
        self.error = None;
        true
    }

    /// Procesa una tecla.
    pub fn manejar(&mut self, tecla: &KeyEvent) -> AccionConfigurar {
        match tecla.code {
            KeyCode::Esc => return AccionConfigurar::Cerrar,
            KeyCode::Enter => return AccionConfigurar::Copiar,
            KeyCode::Tab | KeyCode::BackTab | KeyCode::Up | KeyCode::Down => {
                self.error = None;
                self.foco = match self.foco {
                    CampoConfigurar::Para => CampoConfigurar::Nombre,
                    CampoConfigurar::Nombre => CampoConfigurar::Para,
                };
                return AccionConfigurar::Nada;
            }
            _ => {}
        }
        if tecla.modifiers.contains(KeyModifiers::CONTROL) {
            return AccionConfigurar::Nada;
        }
        match self.foco {
            CampoConfigurar::Para => match tecla.code {
                KeyCode::Left | KeyCode::Right | KeyCode::Char(' ') => {
                    self.error = None;
                    self.cambiar_cliente();
                }
                KeyCode::Char('c' | 'C') => return AccionConfigurar::Copiar,
                _ => {}
            },
            CampoConfigurar::Nombre => {
                let escribe = matches!(tecla.code, KeyCode::Char(_));
                if escribe && self.nombre.texto.chars().count() >= NOMBRE_MAX {
                    return AccionConfigurar::Nada;
                }
                if self.nombre.manejar_tecla(tecla) {
                    self.nombre_tocado = true;
                    self.error = None;
                }
            }
        }
        AccionConfigurar::Nada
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

    fn formulario() -> FormularioModo {
        let (hosts, grupos, etiquetas) = inventario();
        FormularioModo::nuevo(&hosts, &grupos, &etiquetas, 8, 60)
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
        // «Todos» va primero y cuenta los ssh que verá el agente.
        assert_eq!(opciones[0].destino, DestinoModo::Todos);
        assert_eq!(
            por_nombre(NOMBRE_TODOS).detalle,
            "todos · 3 hosts (1 sin-agentes)"
        );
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
            .filter(|opcion| matches!(&opcion.destino, DestinoModo::Etiqueta(e) if e == "staging"))
            .count();
        assert_eq!(staging, 1);
    }

    #[test]
    fn las_duraciones_cambian_con_el_modo_y_salen_las_marcadas() {
        assert_eq!(duraciones_ofrecidas(8), vec![1, 8, 24, 168]);
        assert_eq!(duraciones_ofrecidas(12), vec![1, 8, 12, 24, 168]);
        let (hosts, grupos, etiquetas) = inventario();
        let formulario = FormularioModo::nuevo(&hosts, &grupos, &etiquetas, 12, 240);
        assert_eq!(formulario.duracion_min(), 12 * 60);
        let mut formulario = FormularioModo::nuevo(&hosts, &grupos, &etiquetas, 8, 240);
        assert_eq!(formulario.duracion_min(), 8 * 60);
        // La vía libre tiene las suyas, con `libre_min` marcada.
        formulario.foco = CampoModo::Modo;
        formulario.manejar(&tecla(KeyCode::Left));
        assert_eq!(formulario.modo, ModoAgente::Libre);
        assert_eq!(formulario.duraciones_min(), vec![15, 60, 240]);
        assert_eq!(formulario.duracion_min(), 240);
        formulario.foco = CampoModo::Duracion;
        formulario.manejar(&tecla(KeyCode::Right));
        assert_eq!(formulario.duracion_min(), 15);
        // Volver a otro modo conserva lo elegido en cada familia.
        formulario.foco = CampoModo::Modo;
        formulario.manejar(&tecla(KeyCode::Right));
        assert_eq!(formulario.modo, ModoAgente::Mirar);
        assert_eq!(formulario.duracion_min(), 8 * 60);
        assert_eq!(texto_de_duracion(168 * 60), "7 días");
        assert_eq!(texto_de_duracion(24 * 60), "24 h");
        assert_eq!(texto_de_duracion(60), "1 h");
        assert_eq!(texto_de_duracion(15), "15 min");
    }

    #[test]
    fn el_modo_gira_y_todos_no_se_ofrece_con_la_via_libre() {
        let mut formulario = formulario();
        assert_eq!(formulario.modo, ModoAgente::Mirar, "empieza por el menor");
        formulario.foco = CampoModo::Destinos;
        // Marca «todos» (la primera opción).
        formulario.manejar(&tecla(KeyCode::Char(' ')));
        assert_eq!(formulario.marcados(), vec![DestinoModo::Todos]);
        formulario.foco = CampoModo::Modo;
        formulario.manejar(&tecla(KeyCode::Right));
        assert_eq!(formulario.modo, ModoAgente::ConAprobacion);
        assert_eq!(formulario.marcados(), vec![DestinoModo::Todos]);
        formulario.manejar(&tecla(KeyCode::Right));
        assert_eq!(formulario.modo, ModoAgente::Libre);
        // Con la vía libre, «todos» ni se ve ni cuenta, y se desmarca.
        assert!(formulario.marcados().is_empty());
        assert!(formulario
            .visibles()
            .iter()
            .all(|i| formulario.opciones[*i].destino != DestinoModo::Todos));
        formulario.manejar(&tecla(KeyCode::Right));
        assert_eq!(formulario.modo, ModoAgente::Mirar);
        assert!(formulario.marcados().is_empty(), "no se marca solo");
        formulario.manejar(&tecla(KeyCode::Left));
        assert_eq!(formulario.modo, ModoAgente::Libre);
    }

    #[test]
    fn el_buscador_filtra_por_nombre_y_tipo_y_marcar_sobrevive() {
        let mut formulario = formulario();
        formulario.foco = CampoModo::Destinos;
        assert_eq!(
            formulario.visibles().len(),
            6,
            "todos, 3 hosts, 1 grupo y 1 etiqueta"
        );
        // Marca la segunda (db-01, por orden alfabético, tras «todos»).
        formulario.manejar(&tecla(KeyCode::Down));
        formulario.manejar(&tecla(KeyCode::Char(' ')));
        assert_eq!(formulario.marcados(), vec![DestinoModo::Host(3)]);
        // Busca «grupo»: solo el grupo, y lo marcado fuera de la búsqueda se
        // conserva.
        for caracter in "grupo".chars() {
            formulario.manejar(&tecla(KeyCode::Char(caracter)));
        }
        assert_eq!(formulario.visibles().len(), 1);
        formulario.manejar(&tecla(KeyCode::Char(' ')));
        assert_eq!(
            formulario.marcados(),
            vec![DestinoModo::Host(3), DestinoModo::Grupo(1)]
        );
    }

    #[test]
    fn enter_da_escape_cancela_y_ctrl_no_escribe() {
        let mut formulario = formulario();
        assert_eq!(formulario.manejar(&tecla(KeyCode::Enter)), AccionModo::Dar);
        assert_eq!(
            formulario.manejar(&tecla(KeyCode::Esc)),
            AccionModo::Cancelar
        );
        formulario.manejar(&KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL));
        assert!(formulario.busqueda.texto.is_empty());
    }

    #[test]
    fn configurar_cambia_de_cliente_y_su_nombre_hasta_que_se_escribe_otro() {
        let mut formulario = FormularioConfigurar::nuevo("magi_ag_EJEM", EstadoFichero::Bien);
        assert_eq!(formulario.para, ClienteBloque::Claude);
        assert_eq!(formulario.nombre.texto, "claude");
        // `c` en el cliente copia; espacio cambia de cliente y de nombre.
        assert_eq!(
            formulario.manejar(&tecla(KeyCode::Char('c'))),
            AccionConfigurar::Copiar
        );
        formulario.manejar(&tecla(KeyCode::Char(' ')));
        assert_eq!(formulario.para, ClienteBloque::Generico);
        assert_eq!(formulario.nombre.texto, "agente");
        // En el nombre, `c` se escribe.
        formulario.manejar(&tecla(KeyCode::Tab));
        assert_eq!(formulario.foco, CampoConfigurar::Nombre);
        assert_eq!(
            formulario.manejar(&tecla(KeyCode::Char('c'))),
            AccionConfigurar::Nada
        );
        assert_eq!(formulario.nombre.texto, "agentec");
        // Escrito a mano, cambiar de cliente ya no lo pisa.
        formulario.manejar(&tecla(KeyCode::Tab));
        formulario.manejar(&tecla(KeyCode::Right));
        assert_eq!(formulario.para, ClienteBloque::Claude);
        assert_eq!(formulario.nombre.texto, "agentec");
        // `↵` copia desde cualquier campo; `Esc` cierra.
        assert_eq!(
            formulario.manejar(&tecla(KeyCode::Enter)),
            AccionConfigurar::Copiar
        );
        assert_eq!(
            formulario.manejar(&tecla(KeyCode::Esc)),
            AccionConfigurar::Cerrar
        );
    }

    #[test]
    fn el_nombre_se_normaliza_y_el_pegado_va_sin_saltos() {
        let mut formulario = FormularioConfigurar::nuevo("magi_ag_EJEM", EstadoFichero::Bien);
        formulario.foco = CampoConfigurar::Nombre;
        formulario.nombre = CampoTexto::default();
        let mut dialogo = DialogoAgentes::Configurar(formulario);
        assert!(dialogo.pegar_texto("Claude\nCode\u{1b}"));
        let DialogoAgentes::Configurar(pegado) = &dialogo else {
            unreachable!()
        };
        assert_eq!(pegado.nombre.texto, "ClaudeCode");
        assert_eq!(pegado.nombre_efectivo(), "claudecode");
        let mut formulario = FormularioConfigurar::nuevo("magi_ag_EJEM", EstadoFichero::Bien);
        formulario.nombre = CampoTexto::nuevo("Claude Code");
        assert_eq!(formulario.nombre_efectivo(), "claude-code");
        formulario.nombre = CampoTexto::default();
        assert_eq!(formulario.nombre_efectivo(), "agente");
        // Con el foco en el cliente no se pega nada.
        assert!(!formulario.pegar_texto("x"));
    }

    #[test]
    fn el_nombre_tiene_tope() {
        let mut formulario = FormularioConfigurar::nuevo("magi_ag_EJEM", EstadoFichero::Bien);
        formulario.foco = CampoConfigurar::Nombre;
        for _ in 0..200 {
            formulario.manejar(&tecla(KeyCode::Char('a')));
        }
        assert_eq!(formulario.nombre.texto.chars().count(), NOMBRE_MAX);
        assert!(formulario.pegar_texto(&"b".repeat(100)));
        assert_eq!(formulario.nombre.texto.chars().count(), NOMBRE_MAX);
    }
}
