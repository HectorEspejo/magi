//! Los diálogos de la vista Agentes (Fase 18b, informe §6.3, §6.4 y §6.6): dar
//! un modo (MODO PARA AGENTES, con la vía libre preparada), aceptar un host
//! suspendido de una vía libre (ACEPTAR LA VÍA LIBRE), configurar un agente
//! (CONFIGURAR UN AGENTE) y lo que vio el agente. El resumen de una vía libre
//! que acaba (FIN DE LA VÍA LIBRE) vive en `fin_libre.rs`.
//!
//! Aquí vive solo el estado y lo que hace cada tecla; lo que cambia algo (el
//! almacén, la clave, el portapapeles, el servidor) lo hace `App` en
//! `agentes.rs` al recibir la acción que devuelve cada formulario. Cada diálogo
//! lleva fijados los datos sobre los que actúa (T33): los destinos que había al
//! abrir, lo que se preparó y para qué destinos, el host suspendido que se
//! acepta, el prefijo de la clave, la fila de actividad que se pidió.

use std::time::{Duration, Instant};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

use crate::agentes::clave::EstadoFichero;
use crate::agentes::config_claude::ClienteBloque;
use crate::agentes::modos;
use crate::agentes::nombre;
use crate::agentes::peticiones::{ClasePreparado, HostPreparado};
use crate::almacen::agentes::{
    DestinoModo, ModoAgente, ModoDado, DURACIONES_LIBRE_MIN, ETIQUETA_SIN_AGENTES,
};
use crate::modelo::{Grupo, Host};
use crate::ui::componentes::CampoTexto;

/// Lo que vale lo preparado de una vía libre (informe §7.4): pasado ese rato,
/// `Ctrl+K` lo pide otra vez en lugar de abrir con datos viejos.
pub const VIGENCIA_PREPARADO: Duration = Duration::from_secs(10 * 60);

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
    /// MODO PARA AGENTES (§6.4): modo, destinos y duración y, con la vía
    /// libre, lo preparado (PREPARADO).
    Modo(Box<FormularioModo>),
    /// ACEPTAR LA VÍA LIBRE (§7.4): un host suspendido con su aviso, que
    /// `Ctrl+K` acepta (`AceptarLibre`).
    Aceptar(VistaAceptar),
    /// CONFIGURAR UN AGENTE (§6.6): para qué cliente, su nombre y copiar el
    /// bloque.
    Configurar(FormularioConfigurar),
    /// LO QUE VIO EL AGENTE: la salida tal como la recibió, tapada y en
    /// memoria.
    Salida(VistaSalida),
    /// FIN DE LA VÍA LIBRE (§6.5): el resumen de una vía libre que acaba, con
    /// su cursor (`fin_libre`).
    Fin(super::fin_libre::VistaFin),
}

impl DialogoAgentes {
    /// Pega texto en el campo con el foco (el buscador de destinos o el nombre
    /// del agente). `false` si el diálogo no admite texto ahí.
    pub fn pegar_texto(&mut self, texto: &str) -> bool {
        match self {
            DialogoAgentes::Modo(formulario) => formulario.pegar_texto(texto),
            DialogoAgentes::Configurar(formulario) => formulario.pegar_texto(texto),
            DialogoAgentes::Aceptar(_) | DialogoAgentes::Salida(_) | DialogoAgentes::Fin(_) => {
                false
            }
        }
    }

    /// ¿Es de los que se desplazan con `↑ ↓ PgUp PgDn`? Los de formulario
    /// siguen al campo con el foco.
    #[must_use]
    pub fn es_informativo(&self) -> bool {
        matches!(self, DialogoAgentes::Salida(_) | DialogoAgentes::Aceptar(_))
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

/// Las zonas del diálogo MODO PARA AGENTES, en el orden en que las recorre
/// `Tab`. PREPARADO solo con la vía libre y algo preparado (o preparándose).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CampoModo {
    Modo,
    Destinos,
    Duracion,
    /// Los hosts de PREPARADO, con sus casillas.
    Preparado,
}

/// Qué pide una tecla del diálogo MODO PARA AGENTES.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccionModo {
    Nada,
    Cancelar,
    /// `↵` con *mirar* o *con aprobación*: dar el modo con lo marcado.
    Dar,
    /// `↵` con la vía libre: prepararla en los hosts que cubren los destinos
    /// marcados, sin cambiar nada en ellos (`PrepararLibre`).
    Preparar,
    /// `Ctrl+K` con la vía libre: abrirla con lo preparado (§7.4). `↵` nunca
    /// la abre.
    Abrir,
    /// `x` con el destino fijo del panel de la pestaña (Fase 18b, §6.2): quitar
    /// los modos propios del host, sin confirmar (solo quita acceso).
    QuitarPropio,
}

/// El destino fijo de MODO PARA AGENTES abierto con `m` desde el panel de
/// agentes de la pestaña (§6.2): ese host y nada más. `m` cambia el modo del
/// host (da el nuevo y quita los suyos); lo que le llega por otros destinos se
/// dice y se cambia en la vista Agentes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DestinoFijo {
    pub host_id: i64,
    /// El nombre del host al abrir.
    pub host: String,
    /// Los modos vigentes cuyo único destino es este host: se quitan al dar el
    /// nuevo (o con `x`).
    pub propios: Vec<i64>,
    /// Los demás destinos que lo cubren («grupo produccion», «etiqueta web»,
    /// «todos» o un modo de varios destinos), ya en texto.
    pub tambien: Vec<String>,
}

// ------------------------------------------------------- lo preparado

/// Un host de PREPARADO con su casilla.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilaPreparada {
    /// Lo que dijo el servidor, saneado; el nombre es el del inventario al
    /// abrir el diálogo.
    pub host: HostPreparado,
    /// Se abre la vía libre en él. Un rojo marcado se acepta (`AceptarLibre`)
    /// justo después de abrirla; uno sin marcar queda suspendido.
    pub marcado: bool,
    /// El destino marcado, que no es el propio host, por el que llega («grupo
    /// produccion»): sin quitar ese destino no se puede dejar fuera. `None` si
    /// solo llega por sí mismo.
    pub llega_por: Option<String>,
}

impl FilaPreparada {
    /// Los que tienen verificaciones previas no tienen casilla: la vía libre
    /// no entra en ellos (quedan *con aprobación*).
    #[must_use]
    pub fn tiene_casilla(&self) -> bool {
        self.host.clase != ClasePreparado::Verificaciones
    }

    /// ¿Lo deja fuera de los destinos estar sin marcar? Solo a los que no son
    /// rojos (un rojo sin marcar se queda, suspendido) y llegan solo por sí
    /// mismos.
    fn sale_si_se_desmarca(&self) -> bool {
        !matches!(
            self.host.clase,
            ClasePreparado::Rojo | ClasePreparado::Verificaciones
        ) && self.llega_por.is_none()
    }
}

/// Lo que llegó de preparar la vía libre, fijado con los destinos para los que
/// se pidió (T33).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preparado {
    pub destinos: Vec<DestinoModo>,
    pub filas: Vec<FilaPreparada>,
    /// Cuándo llegó: vale [`VIGENCIA_PREPARADO`].
    pub en: Instant,
    /// Se llegó a pintar hasta su última fila: `Ctrl+K` no abre lo que no se
    /// ha visto (lo apunta el pintado).
    pub visto: bool,
}

impl Preparado {
    /// ¿Vale todavía en `ahora`?
    #[must_use]
    pub fn vigente(&self, ahora: Instant) -> bool {
        ahora.saturating_duration_since(self.en) < VIGENCIA_PREPARADO
    }

    /// Los destinos con los que se abre: los que se prepararon, sin el propio
    /// host de cada fila que se desmarcó y solo llegaba por sí misma (un rojo
    /// sin marcar no sale: queda suspendido).
    #[must_use]
    pub fn destinos_finales(&self) -> Vec<DestinoModo> {
        let fuera: Vec<i64> = self
            .filas
            .iter()
            .filter(|fila| !fila.marcado && fila.sale_si_se_desmarca())
            .map(|fila| fila.host.host_id)
            .collect();
        self.destinos
            .iter()
            .filter(|destino| !matches!(destino, DestinoModo::Host(id) if fuera.contains(id)))
            .cloned()
            .collect()
    }

    /// Los rojos que la persona marcó: se aceptan al abrir.
    #[must_use]
    pub fn rojos_marcados(&self) -> Vec<(i64, String)> {
        self.filas
            .iter()
            .filter(|fila| fila.marcado && fila.host.clase == ClasePreparado::Rojo)
            .map(|fila| (fila.host.host_id, fila.host.host.clone()))
            .collect()
    }

    /// Los hosts en los que se abre sin más: marcados y que no son rojos.
    #[must_use]
    pub fn abiertos(&self) -> Vec<String> {
        self.filas
            .iter()
            .filter(|fila| fila.marcado && fila.host.clase != ClasePreparado::Rojo)
            .map(|fila| fila.host.host.clone())
            .collect()
    }
}

/// En qué punto está la preparación de la vía libre del diálogo.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum Preparacion {
    /// No se ha preparado (o lo preparado dejó de valer: cambiaron el modo o
    /// los destinos, o la conexión con el servidor).
    #[default]
    Nada,
    /// Pedida (`PrepararLibre`), esperando `LibrePreparado`.
    Preparando {
        peticion_id: u64,
        destinos: Vec<DestinoModo>,
        hosts: Vec<i64>,
    },
    /// Llegó.
    Lista(Preparado),
}

impl Preparacion {
    /// Los destinos para los que se pidió, si se pidió.
    fn destinos(&self) -> Option<&[DestinoModo]> {
        match self {
            Preparacion::Nada => None,
            Preparacion::Preparando { destinos, .. } => Some(destinos),
            Preparacion::Lista(preparado) => Some(&preparado.destinos),
        }
    }
}

/// Un modo de mentira con esos destinos, para preguntar a `agentes::modos` qué
/// hosts cubren (la misma evaluación que el servidor).
fn modo_con(destinos: &[DestinoModo]) -> ModoDado {
    ModoDado {
        id: 0,
        modo: ModoAgente::Libre,
        creado_en: String::new(),
        caduca_en: String::new(),
        renovado_en: None,
        quitado_en: None,
        quitado_por: None,
        destinos: destinos.to_vec(),
    }
}

/// Tope de grupos que se guardan de un host preparado (los que equivalen a
/// root son cinco).
const TOPE_GRUPOS_ROOT: usize = 8;

/// Lo que llega del servidor de un host preparado, saneado y acotado: el texto
/// se pinta y el resto se lee.
fn saneado(llegado: &HostPreparado) -> HostPreparado {
    HostPreparado {
        host: super::texto_de_fuera(&llegado.host),
        texto: super::texto_de_fuera(&llegado.texto),
        grupos_root: llegado
            .grupos_root
            .iter()
            .take(TOPE_GRUPOS_ROOT)
            .map(|grupo| super::texto_de_fuera(grupo))
            .collect(),
        error: llegado.error.as_deref().map(super::texto_de_fuera),
        ..llegado.clone()
    }
}

/// Un host pedido del que el servidor no dijo nada: como uno que no respondió
/// (se prepara en su primera acción, y nunca corre una orden libre sin
/// conocer su bloqueo).
fn sin_respuesta_del_servidor(host: &Host) -> HostPreparado {
    HostPreparado {
        host_id: host.id,
        host: host.nombre.clone(),
        clase: ClasePreparado::SinRespuesta,
        texto: "sin respuesta del servidor: se prepara en su primera acción".to_string(),
        alcanzable: false,
        root: false,
        bloqueo: None,
        sudo_sin_clave: false,
        grupos_root: Vec::new(),
        verificaciones: false,
        foto_posible: false,
        error: None,
        ptrace: crate::agentes::peticiones::Ptrace::Cerrado,
    }
}

/// Cómo se nombra un destino que no es un host («grupo produccion»,
/// «etiqueta staging»).
fn nombre_de_destino(destino: &DestinoModo, grupos: &[(i64, String)]) -> String {
    match destino {
        DestinoModo::Host(id) => format!("host #{id}"),
        DestinoModo::Grupo(id) => grupos.iter().find(|(grupo, _)| grupo == id).map_or_else(
            || format!("grupo #{id}"),
            |(_, nombre)| format!("grupo {nombre}"),
        ),
        DestinoModo::Etiqueta(etiqueta) => format!("etiqueta {etiqueta}"),
        DestinoModo::Todos => NOMBRE_TODOS.to_string(),
    }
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
    /// Los hosts a los que puede llegar un agente (`ssh` y sin `sin-agentes`)
    /// tal como estaban al abrir, por nombre: de ellos sale qué se prepara.
    pub inventario: Vec<Host>,
    /// Los grupos al abrir (id y nombre), para decir por dónde llega un host.
    pub grupos: Vec<(i64, String)>,
    /// La preparación de la vía libre (§6.4).
    pub preparacion: Preparacion,
    /// La fila resaltada de PREPARADO.
    pub cursor_preparado: usize,
    /// El destino fijo, si se abrió con `m` desde el panel de la pestaña: los
    /// destinos no se eligen (es ese host) y `x` quita los modos propios.
    pub fijo: Option<DestinoFijo>,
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
        let mut visibles: Vec<Host> = inventario
            .iter()
            .filter(|host| modos::es_visible(host))
            .cloned()
            .collect();
        visibles.sort_by(|a, b| {
            a.nombre
                .to_lowercase()
                .cmp(&b.nombre.to_lowercase())
                .then(a.id.cmp(&b.id))
        });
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
            inventario: visibles,
            grupos: grupos
                .iter()
                .map(|grupo| (grupo.id, grupo.nombre.clone()))
                .collect(),
            preparacion: Preparacion::Nada,
            cursor_preparado: 0,
            fijo: None,
        }
    }

    /// El diálogo con el destino fijo de un host (`m` en el panel de la
    /// pestaña): ese host marcado, sin buscador ni más destinos, y el foco en el
    /// modo. `⇥` va de Modo a Duración (y a PREPARADO cuando lo hay); `x` quita
    /// los modos propios del host (`QuitarPropio`). Lo que le llega por un
    /// grupo, una etiqueta o un modo de varios destinos se dice
    /// (`fijo.tambien`) y se cambia en la vista Agentes.
    #[must_use]
    pub fn para_host(
        inventario: &[Host],
        grupos: &[Grupo],
        etiquetas: &[String],
        horas_por_defecto: u32,
        libre_por_defecto_min: u32,
        fijo: DestinoFijo,
    ) -> Self {
        let mut formulario = Self::nuevo(
            inventario,
            grupos,
            etiquetas,
            horas_por_defecto,
            libre_por_defecto_min,
        );
        let destino = DestinoModo::Host(fijo.host_id);
        // Solo ese host, marcado: sin «todos», grupos ni etiquetas.
        formulario
            .opciones
            .retain(|opcion| opcion.destino == destino);
        if formulario.opciones.is_empty() {
            formulario.opciones.push(OpcionDestino {
                destino,
                nombre: fijo.host.clone(),
                detalle: "host".to_string(),
                aviso: false,
                marcado: false,
            });
        }
        for opcion in &mut formulario.opciones {
            opcion.marcado = true;
        }
        formulario.cursor = 0;
        formulario.foco = CampoModo::Modo;
        formulario.fijo = Some(fijo);
        formulario
    }

    /// Los hosts a los que llegan estos destinos (la misma evaluación que el
    /// servidor), por nombre.
    #[must_use]
    pub fn hosts_cubiertos(&self, destinos: &[DestinoModo]) -> Vec<&Host> {
        let modo = modo_con(destinos);
        self.inventario
            .iter()
            .filter(|host| modos::cubre(&modo, host))
            .collect()
    }

    /// ¿Se ve (y se recorre con `Tab`) el bloque PREPARADO?
    #[must_use]
    pub fn con_preparado(&self) -> bool {
        self.modo == ModoAgente::Libre && self.preparacion != Preparacion::Nada
    }

    /// Lo preparado, si llegó.
    #[must_use]
    pub fn preparado(&self) -> Option<&Preparado> {
        match &self.preparacion {
            Preparacion::Lista(preparado) => Some(preparado),
            _ => None,
        }
    }

    /// Pide preparar: apunta lo que se pidió (los destinos de ahora y sus
    /// hosts) con su `peticion_id`, o, si los destinos no llegan a ningún
    /// host, lo deja preparado sin hosts (los que entren se preparan en su
    /// primera acción). Devuelve los hosts que hay que mandar.
    pub fn empezar_preparacion(&mut self, peticion_id: u64, ahora: Instant) -> Vec<i64> {
        let destinos = self.marcados();
        let hosts: Vec<i64> = self
            .hosts_cubiertos(&destinos)
            .iter()
            .map(|host| host.id)
            .collect();
        self.cursor_preparado = 0;
        self.preparacion = if hosts.is_empty() {
            Preparacion::Lista(Preparado {
                destinos,
                filas: Vec::new(),
                en: ahora,
                visto: false,
            })
        } else {
            Preparacion::Preparando {
                peticion_id,
                destinos,
                hosts: hosts.clone(),
            }
        };
        self.foco = CampoModo::Preparado;
        hosts
    }

    /// Llega `LibrePreparado`: si es lo que se pidió, queda PREPARADO con cada
    /// host pedido (en el orden en que se pidió) y su casilla: marcados los
    /// verdes, los amarillos y los que no respondieron; sin marcar los rojos;
    /// sin casilla los que tienen verificaciones previas. Lo que llega de un
    /// host que no se pidió se ignora, y un host pedido del que no llega nada
    /// cuenta como sin respuesta. Devuelve si era lo que se esperaba.
    pub fn poner_preparado(
        &mut self,
        peticion_id: u64,
        llegados: &[HostPreparado],
        ahora: Instant,
    ) -> bool {
        let Preparacion::Preparando {
            peticion_id: esperada,
            destinos,
            hosts,
        } = &self.preparacion
        else {
            return false;
        };
        if *esperada != peticion_id {
            return false;
        }
        let destinos = destinos.clone();
        let filas: Vec<FilaPreparada> = hosts
            .iter()
            .filter_map(|id| self.inventario.iter().find(|host| host.id == *id))
            .map(|host| {
                let mut preparado = llegados
                    .iter()
                    .find(|llegado| llegado.host_id == host.id)
                    .map_or_else(|| sin_respuesta_del_servidor(host), saneado);
                preparado.host.clone_from(&host.nombre);
                let llega_por = destinos
                    .iter()
                    .filter(|destino| !matches!(destino, DestinoModo::Host(_)))
                    .find(|destino| modos::cubre(&modo_con(&[(*destino).clone()]), host))
                    .map(|destino| nombre_de_destino(destino, &self.grupos));
                let shell_no_soportado = preparado.error.as_deref()
                    == Some(crate::agentes::peticiones::SHELL_NO_SOPORTADO);
                let marcado = !shell_no_soportado
                    && matches!(
                        preparado.clase,
                        ClasePreparado::Verde
                            | ClasePreparado::Amarillo
                            | ClasePreparado::SinRespuesta
                    );
                FilaPreparada {
                    host: preparado,
                    marcado,
                    llega_por,
                }
            })
            .collect();
        self.preparacion = Preparacion::Lista(Preparado {
            destinos,
            filas,
            en: ahora,
            visto: false,
        });
        self.cursor_preparado = 0;
        true
    }

    /// ¿Espera este `peticion_id`?
    #[must_use]
    pub fn espera_preparacion(&self, peticion_id: u64) -> bool {
        matches!(
            &self.preparacion,
            Preparacion::Preparando { peticion_id: esperada, .. } if *esperada == peticion_id
        )
    }

    /// Lo preparado deja de valer (el servidor cayó, otra conexión, un error):
    /// se dice por qué y hay que preparar otra vez.
    pub fn olvidar_preparacion(&mut self, motivo: impl Into<String>) {
        if self.preparacion == Preparacion::Nada {
            return;
        }
        self.preparacion = Preparacion::Nada;
        self.cursor_preparado = 0;
        if self.foco == CampoModo::Preparado {
            self.foco = CampoModo::Duracion;
        }
        self.error = Some(motivo.into());
    }

    /// Si cambiaron el modo o los destinos marcados, lo preparado (o lo que se
    /// está preparando) ya no es de ellos: se olvida sin más.
    fn invalidar_si_cambio(&mut self) {
        let cambio = match self.preparacion.destinos() {
            None => return,
            Some(destinos) => self.modo != ModoAgente::Libre || destinos != self.marcados(),
        };
        if cambio {
            self.preparacion = Preparacion::Nada;
            self.cursor_preparado = 0;
            if self.foco == CampoModo::Preparado {
                self.foco = CampoModo::Duracion;
            }
        }
    }

    /// Los campos que recorre `Tab`, en su orden. Con el destino fijo, los
    /// destinos no son un campo: no se tocan.
    fn campos(&self) -> Vec<CampoModo> {
        let mut campos = if self.fijo.is_some() {
            vec![CampoModo::Modo, CampoModo::Duracion]
        } else {
            vec![CampoModo::Modo, CampoModo::Destinos, CampoModo::Duracion]
        };
        if self.con_preparado() {
            campos.push(CampoModo::Preparado);
        }
        campos
    }

    fn cambiar_campo(&mut self, adelante: bool) {
        let campos = self.campos();
        let actual = campos
            .iter()
            .position(|campo| *campo == self.foco)
            .unwrap_or(0);
        let total = campos.len();
        let siguiente = if adelante {
            (actual + 1) % total
        } else {
            (actual + total - 1) % total
        };
        self.foco = campos[siguiente];
    }

    /// Marca o desmarca el host resaltado de PREPARADO. Uno con verificaciones
    /// no tiene casilla, y uno que llega por un grupo o una etiqueta solo se
    /// deja fuera quitando ese destino: se dice por qué.
    fn alternar_preparado(&mut self) {
        let Preparacion::Lista(preparado) = &mut self.preparacion else {
            return;
        };
        let Some(fila) = preparado.filas.get_mut(self.cursor_preparado) else {
            return;
        };
        if !fila.tiene_casilla() {
            self.error = Some(format!(
                "{} tiene verificaciones previas: la vía libre no entra, queda «con aprobación»",
                fila.host.host
            ));
            return;
        }
        if fila.host.error.as_deref() == Some(crate::agentes::peticiones::SHELL_NO_SOPORTADO) {
            self.error = Some(format!(
                "{}: no se puede marcar, el shell de acceso no es compatible con MAGI",
                fila.host.host
            ));
            return;
        }
        let es_rojo = fila.host.clase == ClasePreparado::Rojo;
        if fila.marcado && !es_rojo {
            if let Some(destino) = &fila.llega_por {
                self.error = Some(format!(
                    "{} llega por {destino}: para dejarlo fuera, desmarca ese destino",
                    fila.host.host
                ));
                return;
            }
        }
        fila.marcado = !fila.marcado;
    }

    fn mover_preparado(&mut self, delta: isize) {
        let total = self
            .preparado()
            .map_or(0, |preparado| preparado.filas.len());
        if total == 0 {
            self.cursor_preparado = 0;
            return;
        }
        let nuevo = (self.cursor_preparado as isize + delta).clamp(0, total as isize - 1);
        self.cursor_preparado = nuevo as usize;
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

    /// Pega texto en el buscador de destinos (el único campo de texto; con el
    /// destino fijo no hay ninguno).
    pub fn pegar_texto(&mut self, texto: &str) -> bool {
        if self.foco != CampoModo::Destinos || self.fijo.is_some() {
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
        let accion = self.manejar_sin_comprobar(tecla);
        // Lo preparado es de unos destinos y de la vía libre: si la tecla los
        // cambió, ya no vale (y lo que esté en vuelo se descartará al llegar).
        self.invalidar_si_cambio();
        accion
    }

    fn manejar_sin_comprobar(&mut self, tecla: &KeyEvent) -> AccionModo {
        let control = tecla.modifiers.contains(KeyModifiers::CONTROL);
        match tecla.code {
            KeyCode::Esc => return AccionModo::Cancelar,
            // Con la vía libre, `↵` prepara y nunca abre.
            KeyCode::Enter if self.modo == ModoAgente::Libre => return AccionModo::Preparar,
            KeyCode::Enter => return AccionModo::Dar,
            KeyCode::Tab => {
                self.error = None;
                self.cambiar_campo(true);
                return AccionModo::Nada;
            }
            KeyCode::BackTab => {
                self.error = None;
                self.cambiar_campo(false);
                return AccionModo::Nada;
            }
            // `Ctrl+K` es la única tecla que abre la vía libre (T41); con los
            // demás modos no hace nada.
            KeyCode::Char('k' | 'K') if control => {
                return if self.modo == ModoAgente::Libre {
                    AccionModo::Abrir
                } else {
                    AccionModo::Nada
                };
            }
            _ => {}
        }
        // Con Ctrl no se escribe nada.
        if control {
            return AccionModo::Nada;
        }
        self.error = None;
        // Con el destino fijo del panel no hay campo de texto: `x` quita los
        // modos propios del host («o quitar el suyo») y los destinos no se
        // tocan.
        if let Some(fijo) = &self.fijo {
            if tecla.code == KeyCode::Char('x') {
                if fijo.propios.is_empty() {
                    self.error = Some(format!(
                        "{} no tiene modo propio: lo que le llega por un grupo o una etiqueta se \
                         cambia en la vista Agentes (^] a)",
                        fijo.host
                    ));
                    return AccionModo::Nada;
                }
                return AccionModo::QuitarPropio;
            }
            if self.foco == CampoModo::Destinos {
                self.foco = CampoModo::Modo;
                return AccionModo::Nada;
            }
        }
        match self.foco {
            CampoModo::Preparado => match tecla.code {
                KeyCode::Up => self.mover_preparado(-1),
                KeyCode::Down => self.mover_preparado(1),
                KeyCode::PageUp => self.mover_preparado(-5),
                KeyCode::PageDown => self.mover_preparado(5),
                KeyCode::Char(' ') => self.alternar_preparado(),
                _ => {}
            },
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

// --------------------------------------------- aceptar un host suspendido

/// Un host suspendido de una vía libre, tal como estaba al abrir el diálogo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suspendido {
    pub host_id: i64,
    pub host: String,
    /// Por qué quedó suspendido («grupo docker: con vía libre puede ser
    /// root»...), saneado.
    pub avisos: Vec<String>,
}

/// ACEPTAR LA VÍA LIBRE (`a` en MODOS): los hosts suspendidos de la vía libre
/// elegida, uno a la vista con su aviso. `Ctrl+K` acepta el que se ve, y solo
/// después de haberlo pintado hasta el final (como una aprobación). Lleva
/// fijados la vía libre y sus hosts (T33): el servidor recomprueba al aceptar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VistaAceptar {
    pub modo_id: i64,
    /// Los destinos de la vía libre, en una línea.
    pub destinos: String,
    pub hosts: Vec<Suspendido>,
    /// El host que se ve (`←` `→` cambian).
    pub elegido: usize,
    /// El host que se ve se llegó a pintar hasta el final (lo apunta el
    /// pintado; cambiar de host lo pone a `false`).
    pub visto: bool,
}

/// Qué pide una tecla de ACEPTAR LA VÍA LIBRE.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AccionAceptar {
    Nada,
    Cerrar,
    /// `Ctrl+K`: aceptar el host que se ve.
    Aceptar,
}

impl VistaAceptar {
    /// El host que se ve.
    #[must_use]
    pub fn actual(&self) -> Option<&Suspendido> {
        self.hosts.get(self.elegido)
    }

    /// Procesa una tecla (el desplazamiento con `↑ ↓ PgUp PgDn` lo hace la
    /// ventana: es un diálogo informativo).
    pub fn manejar(&mut self, tecla: &KeyEvent) -> AccionAceptar {
        let control = tecla.modifiers.contains(KeyModifiers::CONTROL);
        match tecla.code {
            KeyCode::Char('k' | 'K') if control => AccionAceptar::Aceptar,
            KeyCode::Esc | KeyCode::Char('q') if !control => AccionAceptar::Cerrar,
            KeyCode::Left | KeyCode::Right if self.hosts.len() > 1 => {
                let total = self.hosts.len();
                self.elegido = if tecla.code == KeyCode::Right {
                    (self.elegido + 1) % total
                } else {
                    (self.elegido + total - 1) % total
                };
                self.visto = false;
                AccionAceptar::Nada
            }
            _ => AccionAceptar::Nada,
        }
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

    // ------------------------------------------------- la vía libre (§6.4)

    use crate::agentes::peticiones::Bloqueo;

    fn ctrl_k() -> KeyEvent {
        KeyEvent::new(KeyCode::Char('k'), KeyModifiers::CONTROL)
    }

    /// Lo que diría el servidor de un host al prepararlo (sin más datos que la
    /// clase y su texto).
    fn preparado(host_id: i64, clase: ClasePreparado, texto: &str) -> HostPreparado {
        HostPreparado {
            host_id,
            host: format!("del-servidor-{host_id}"),
            clase,
            texto: texto.to_string(),
            alcanzable: clase != ClasePreparado::SinRespuesta,
            root: false,
            bloqueo: Some(Bloqueo::Setpriv),
            sudo_sin_clave: false,
            grupos_root: Vec::new(),
            verificaciones: clase == ClasePreparado::Verificaciones,
            foto_posible: true,
            error: None,
            ptrace: crate::agentes::peticiones::Ptrace::Cerrado,
        }
    }

    /// Un formulario con la vía libre elegida y estos destinos marcados.
    fn libre_con(destinos: &[DestinoModo]) -> FormularioModo {
        let mut formulario = formulario();
        formulario.foco = CampoModo::Modo;
        formulario.manejar(&tecla(KeyCode::Left));
        assert_eq!(formulario.modo, ModoAgente::Libre);
        for opcion in &mut formulario.opciones {
            opcion.marcado = destinos.contains(&opcion.destino);
        }
        formulario
    }

    #[test]
    fn con_la_via_libre_intro_prepara_y_solo_ctrl_k_abre() {
        let mut formulario = formulario();
        // Con *mirar*, `↵` da y `Ctrl+K` no hace nada.
        assert_eq!(formulario.manejar(&tecla(KeyCode::Enter)), AccionModo::Dar);
        assert_eq!(formulario.manejar(&ctrl_k()), AccionModo::Nada);
        let mut formulario = libre_con(&[DestinoModo::Host(1)]);
        assert_eq!(
            formulario.manejar(&tecla(KeyCode::Enter)),
            AccionModo::Preparar
        );
        assert_eq!(formulario.manejar(&ctrl_k()), AccionModo::Abrir);
        assert_eq!(
            formulario.manejar(&KeyEvent::new(KeyCode::Char('K'), KeyModifiers::CONTROL)),
            AccionModo::Abrir
        );
    }

    #[test]
    fn se_preparan_los_hosts_que_cubren_los_destinos_sin_los_sin_agentes() {
        let mut formulario = libre_con(&[DestinoModo::Grupo(1)]);
        let hosts = formulario.empezar_preparacion(RANGO_PRUEBA, Instant::now());
        // web-02 lleva sin-agentes: ni se prepara. Por nombre: db-01, web-01.
        assert_eq!(hosts, vec![3, 1]);
        assert!(formulario.espera_preparacion(RANGO_PRUEBA));
        assert!(!formulario.espera_preparacion(RANGO_PRUEBA + 1));
        assert_eq!(formulario.foco, CampoModo::Preparado);
        assert!(formulario.con_preparado());
        // Unos destinos que no llegan a ningún host quedan preparados sin
        // hosts (los que entren se preparan en su primera acción).
        let mut vacio = libre_con(&[DestinoModo::Etiqueta("nadie".to_string())]);
        assert!(vacio
            .empezar_preparacion(RANGO_PRUEBA, Instant::now())
            .is_empty());
        assert!(vacio.preparado().is_some_and(|p| p.filas.is_empty()));
    }

    const RANGO_PRUEBA: u64 = crate::protocolo::RANGO_LIBRE + 7;

    #[test]
    fn lo_preparado_pone_cada_host_pedido_con_su_casilla_y_el_nombre_del_inventario() {
        let mut formulario = libre_con(&[DestinoModo::Host(1), DestinoModo::Host(3)]);
        formulario.empezar_preparacion(RANGO_PRUEBA, Instant::now());
        // Lo de otra petición no vale.
        assert!(!formulario.poner_preparado(RANGO_PRUEBA + 1, &[], Instant::now()));
        let llegados = [
            preparado(
                1,
                ClasePreparado::Rojo,
                "grupo docker: con vía libre puede ser root",
            ),
            // Un host que no se pidió se ignora.
            preparado(2, ClasePreparado::Verde, "sudo bloqueado (setpriv)"),
            // De db-01 (3) no llega nada: cuenta como sin respuesta.
        ];
        assert!(formulario.poner_preparado(RANGO_PRUEBA, &llegados, Instant::now()));
        let preparado = formulario.preparado().expect("preparado");
        let filas: Vec<(&str, ClasePreparado, bool)> = preparado
            .filas
            .iter()
            .map(|fila| (fila.host.host.as_str(), fila.host.clase, fila.marcado))
            .collect();
        assert_eq!(
            filas,
            vec![
                ("db-01", ClasePreparado::SinRespuesta, true),
                ("web-01", ClasePreparado::Rojo, false),
            ]
        );
        assert!(!preparado.visto, "nadie lo ha visto todavía");
        // Ya no se espera nada.
        assert!(!formulario.espera_preparacion(RANGO_PRUEBA));
    }

    #[test]
    fn lo_que_llega_del_servidor_se_sanea() {
        let mut formulario = libre_con(&[DestinoModo::Host(1)]);
        formulario.empezar_preparacion(RANGO_PRUEBA, Instant::now());
        let mut sucio = preparado(1, ClasePreparado::Amarillo, "sudo\u{1b}[2J \u{202e}x");
        sucio.grupos_root = vec!["dock\u{7}er".to_string(); 50];
        formulario.poner_preparado(RANGO_PRUEBA, &[sucio], Instant::now());
        let fila = &formulario.preparado().unwrap().filas[0];
        assert!(!fila.host.texto.chars().any(char::is_control));
        assert!(!fila.host.texto.contains('\u{202e}'));
        assert!(fila.host.grupos_root.len() <= TOPE_GRUPOS_ROOT);
        assert!(fila
            .host
            .grupos_root
            .iter()
            .all(|grupo| !grupo.chars().any(char::is_control)));
    }

    #[test]
    fn cambiar_el_modo_o_los_destinos_olvida_lo_preparado_y_la_duracion_no() {
        let mut formulario = libre_con(&[DestinoModo::Host(1)]);
        formulario.empezar_preparacion(RANGO_PRUEBA, Instant::now());
        formulario.poner_preparado(
            RANGO_PRUEBA,
            &[preparado(1, ClasePreparado::Verde, "bien")],
            Instant::now(),
        );
        formulario.foco = CampoModo::Duracion;
        formulario.manejar(&tecla(KeyCode::Right));
        assert!(
            formulario.preparado().is_some(),
            "la duración no cambia hosts"
        );
        // Marcar otro destino: lo preparado era de otros.
        formulario.foco = CampoModo::Destinos;
        formulario.manejar(&tecla(KeyCode::Char(' ')));
        assert_eq!(formulario.preparacion, Preparacion::Nada);
        // Y lo que se estaba preparando, también.
        let mut formulario = libre_con(&[DestinoModo::Host(1)]);
        formulario.empezar_preparacion(RANGO_PRUEBA, Instant::now());
        formulario.foco = CampoModo::Modo;
        formulario.manejar(&tecla(KeyCode::Right));
        assert_eq!(formulario.modo, ModoAgente::Mirar);
        assert_eq!(formulario.preparacion, Preparacion::Nada);
        assert_ne!(formulario.foco, CampoModo::Preparado);
        assert!(!formulario.poner_preparado(RANGO_PRUEBA, &[], Instant::now()));
    }

    #[test]
    fn tab_solo_pasa_por_preparado_cuando_lo_hay() {
        let mut formulario = libre_con(&[DestinoModo::Host(1)]);
        formulario.foco = CampoModo::Modo;
        for _ in 0..3 {
            formulario.manejar(&tecla(KeyCode::Tab));
        }
        assert_eq!(
            formulario.foco,
            CampoModo::Modo,
            "sin PREPARADO, tres campos"
        );
        formulario.empezar_preparacion(RANGO_PRUEBA, Instant::now());
        formulario.foco = CampoModo::Duracion;
        formulario.manejar(&tecla(KeyCode::Tab));
        assert_eq!(formulario.foco, CampoModo::Preparado);
        formulario.manejar(&tecla(KeyCode::Tab));
        assert_eq!(formulario.foco, CampoModo::Modo);
        formulario.manejar(&tecla(KeyCode::BackTab));
        assert_eq!(formulario.foco, CampoModo::Preparado);
    }

    /// Lo preparado de cuatro hosts del grupo produccion y uno suelto (web-09,
    /// que solo llega por sí mismo).
    fn preparado_de_cinco() -> FormularioModo {
        let (mut hosts, grupos, etiquetas) = inventario();
        hosts.push(host(5, "app-01", Some(1), &[], TipoHost::Ssh));
        hosts.push(host(6, "db-02", Some(1), &[], TipoHost::Ssh));
        hosts.push(host(9, "web-09", None, &[], TipoHost::Ssh));
        let mut formulario = FormularioModo::nuevo(&hosts, &grupos, &etiquetas, 8, 60);
        formulario.foco = CampoModo::Modo;
        formulario.manejar(&tecla(KeyCode::Left));
        for opcion in &mut formulario.opciones {
            opcion.marcado = matches!(opcion.destino, DestinoModo::Grupo(1) | DestinoModo::Host(9));
        }
        let pedidos = formulario.empezar_preparacion(RANGO_PRUEBA, Instant::now());
        assert_eq!(pedidos, vec![5, 3, 6, 1, 9]);
        let llegados = [
            preparado(
                5,
                ClasePreparado::Rojo,
                "grupo docker: con vía libre puede ser root",
            ),
            preparado(3, ClasePreparado::Verde, "sudo bloqueado (setpriv)"),
            preparado(
                6,
                ClasePreparado::Verificaciones,
                "verificaciones previas: queda con aprobación",
            ),
            preparado(
                1,
                ClasePreparado::Amarillo,
                "sin bloqueo de sudo, pero sudo pide contraseña",
            ),
            preparado(9, ClasePreparado::Verde, "sudo bloqueado (python3)"),
        ];
        formulario.poner_preparado(RANGO_PRUEBA, &llegados, Instant::now());
        formulario
    }

    fn marcar_fila(formulario: &mut FormularioModo, nombre: &str) {
        let indice = formulario
            .preparado()
            .unwrap()
            .filas
            .iter()
            .position(|fila| fila.host.host == nombre)
            .unwrap();
        formulario.foco = CampoModo::Preparado;
        formulario.cursor_preparado = indice;
        formulario.manejar(&tecla(KeyCode::Char(' ')));
    }

    fn marcado(formulario: &FormularioModo, nombre: &str) -> bool {
        formulario
            .preparado()
            .unwrap()
            .filas
            .iter()
            .find(|fila| fila.host.host == nombre)
            .unwrap()
            .marcado
    }

    #[test]
    fn un_rojo_se_marca_para_aceptarlo_y_sin_marcar_queda_en_los_destinos() {
        let mut formulario = preparado_de_cinco();
        assert!(!marcado(&formulario, "app-01"), "los rojos, sin marcar");
        let preparado = formulario.preparado().unwrap();
        assert!(preparado.rojos_marcados().is_empty());
        assert_eq!(
            preparado.destinos_finales(),
            vec![DestinoModo::Host(9), DestinoModo::Grupo(1)]
        );
        marcar_fila(&mut formulario, "app-01");
        assert!(marcado(&formulario, "app-01"));
        assert_eq!(
            formulario.preparado().unwrap().rojos_marcados(),
            vec![(5, "app-01".to_string())]
        );
        // Los abiertos sin más: los marcados que no son rojos.
        assert_eq!(
            formulario.preparado().unwrap().abiertos(),
            vec!["db-01", "web-01", "web-09"]
        );
    }

    #[test]
    fn un_host_que_llega_por_un_grupo_no_se_desmarca_y_lo_dice() {
        let mut formulario = preparado_de_cinco();
        marcar_fila(&mut formulario, "db-01");
        assert!(marcado(&formulario, "db-01"), "llega por el grupo");
        let error = formulario.error.clone().expect("dice por qué");
        assert!(error.contains("grupo produccion"), "{error}");
        // Uno con verificaciones no tiene casilla.
        marcar_fila(&mut formulario, "db-02");
        assert!(!marcado(&formulario, "db-02"));
        let fila = formulario
            .preparado()
            .unwrap()
            .filas
            .iter()
            .find(|fila| fila.host.host == "db-02")
            .cloned()
            .unwrap();
        assert!(!fila.tiene_casilla());
        assert!(formulario
            .error
            .as_deref()
            .unwrap()
            .contains("verificaciones"));
    }

    #[test]
    fn desmarcar_un_host_que_solo_llega_por_si_mismo_lo_quita_de_los_destinos() {
        let mut formulario = preparado_de_cinco();
        marcar_fila(&mut formulario, "web-09");
        assert!(!marcado(&formulario, "web-09"));
        assert_eq!(
            formulario.preparado().unwrap().destinos_finales(),
            vec![DestinoModo::Grupo(1)]
        );
        // Lo preparado no se olvida por desmarcar una fila de PREPARADO.
        assert!(formulario.preparado().is_some());
    }

    #[test]
    fn lo_preparado_vale_diez_minutos() {
        let formulario = preparado_de_cinco();
        let preparado = formulario.preparado().unwrap();
        assert!(preparado.vigente(preparado.en));
        assert!(preparado.vigente(preparado.en + VIGENCIA_PREPARADO - Duration::from_secs(1)));
        assert!(!preparado.vigente(preparado.en + VIGENCIA_PREPARADO));
    }

    #[test]
    fn olvidar_lo_preparado_dice_por_que_y_saca_el_foco_de_preparado() {
        let mut formulario = preparado_de_cinco();
        formulario.foco = CampoModo::Preparado;
        formulario.olvidar_preparacion("el servidor cayó");
        assert_eq!(formulario.preparacion, Preparacion::Nada);
        assert_ne!(formulario.foco, CampoModo::Preparado);
        assert_eq!(formulario.error.as_deref(), Some("el servidor cayó"));
        // Sin nada preparado no hay nada que decir.
        let mut nuevo = libre_con(&[DestinoModo::Host(1)]);
        nuevo.olvidar_preparacion("da igual");
        assert!(nuevo.error.is_none());
    }

    fn aceptar_de(hosts: &[&str]) -> VistaAceptar {
        VistaAceptar {
            modo_id: 4,
            destinos: "grupo produccion".to_string(),
            hosts: hosts
                .iter()
                .enumerate()
                .map(|(indice, nombre)| Suspendido {
                    host_id: indice as i64 + 1,
                    host: (*nombre).to_string(),
                    avisos: vec!["grupo docker: con vía libre puede ser root".to_string()],
                })
                .collect(),
            elegido: 0,
            visto: true,
        }
    }

    #[test]
    fn aceptar_cambia_de_host_con_las_flechas_y_solo_ctrl_k_acepta() {
        let mut vista = aceptar_de(&["app-01", "web-05"]);
        assert_eq!(vista.manejar(&tecla(KeyCode::Enter)), AccionAceptar::Nada);
        assert_eq!(vista.manejar(&ctrl_k()), AccionAceptar::Aceptar);
        // Otro host: su aviso no se ha visto todavía.
        assert_eq!(vista.manejar(&tecla(KeyCode::Right)), AccionAceptar::Nada);
        assert_eq!(vista.actual().map(|s| s.host.as_str()), Some("web-05"));
        assert!(!vista.visto);
        vista.manejar(&tecla(KeyCode::Right));
        assert_eq!(vista.elegido, 0, "da la vuelta");
        vista.manejar(&tecla(KeyCode::Left));
        assert_eq!(vista.elegido, 1);
        assert_eq!(vista.manejar(&tecla(KeyCode::Esc)), AccionAceptar::Cerrar);
        // Con uno solo, las flechas no hacen nada.
        let mut sola = aceptar_de(&["app-01"]);
        sola.manejar(&tecla(KeyCode::Right));
        assert!(sola.visto);
        assert!(DialogoAgentes::Aceptar(sola).es_informativo());
    }

    // ------------------------------------- el destino fijo del panel (§6.2)

    fn fijo(propios: Vec<i64>) -> DestinoFijo {
        DestinoFijo {
            host_id: 1,
            host: "web-01".to_string(),
            propios,
            tambien: vec!["grupo produccion".to_string()],
        }
    }

    fn para_web(propios: Vec<i64>) -> FormularioModo {
        let (hosts, grupos, etiquetas) = inventario();
        FormularioModo::para_host(&hosts, &grupos, &etiquetas, 8, 60, fijo(propios))
    }

    /// Con el destino fijo, el único destino es el host, marcado, y no se
    /// toca: ni el buscador (las letras no escriben y el pegado no entra) ni
    /// `Tab` pasan por él; el foco empieza en el modo.
    #[test]
    fn con_el_destino_fijo_solo_esta_el_host_y_no_se_toca() {
        let mut formulario = para_web(Vec::new());
        assert_eq!(formulario.foco, CampoModo::Modo);
        assert_eq!(formulario.marcados(), vec![DestinoModo::Host(1)]);
        assert_eq!(
            formulario.opciones.len(),
            1,
            "ni todos, ni grupos ni etiquetas"
        );
        for _ in 0..4 {
            formulario.manejar(&tecla(KeyCode::Tab));
            assert_ne!(formulario.foco, CampoModo::Destinos);
        }
        // Aunque el foco llegara a los destinos, no escribe ni desmarca: se va
        // al modo.
        formulario.foco = CampoModo::Destinos;
        formulario.manejar(&tecla(KeyCode::Char(' ')));
        assert_eq!(formulario.foco, CampoModo::Modo);
        assert_eq!(formulario.modo, ModoAgente::Mirar);
        for caracter in "web".chars() {
            formulario.manejar(&tecla(KeyCode::Char(caracter)));
        }
        assert!(formulario.busqueda.texto.is_empty());
        assert_eq!(formulario.marcados(), vec![DestinoModo::Host(1)]);
        assert!(!formulario.pegar_texto("db-01"));
        // Los modos de siempre, también la vía libre (sin «todos»).
        formulario.foco = CampoModo::Modo;
        formulario.manejar(&tecla(KeyCode::Left));
        assert_eq!(formulario.modo, ModoAgente::Libre);
        assert_eq!(formulario.marcados(), vec![DestinoModo::Host(1)]);
        assert_eq!(formulario.duraciones_min(), vec![15, 60, 240]);
    }

    /// `x` quita el suyo («o quitar el suyo») solo si el host tiene modos
    /// propios; si no, lo dice y no hace nada.
    #[test]
    fn x_quita_el_suyo_solo_si_lo_tiene() {
        let mut sin = para_web(Vec::new());
        assert_eq!(sin.manejar(&tecla(KeyCode::Char('x'))), AccionModo::Nada);
        assert!(sin
            .error
            .as_deref()
            .unwrap()
            .contains("no tiene modo propio"));
        let mut con = para_web(vec![5]);
        assert_eq!(
            con.manejar(&tecla(KeyCode::Char('x'))),
            AccionModo::QuitarPropio
        );
        // Sin destino fijo, `x` es una letra del buscador.
        let mut libre = formulario();
        libre.foco = CampoModo::Destinos;
        assert_eq!(libre.manejar(&tecla(KeyCode::Char('x'))), AccionModo::Nada);
        assert_eq!(libre.busqueda.texto, "x");
    }

    /// PREPARADO con el destino fijo es el de ese host: se pide solo él y se
    /// abre en él.
    #[test]
    fn preparado_de_un_host() {
        let mut formulario = para_web(Vec::new());
        formulario.manejar(&tecla(KeyCode::Left));
        assert_eq!(
            formulario.manejar(&tecla(KeyCode::Enter)),
            AccionModo::Preparar
        );
        let pedidos = formulario.empezar_preparacion(RANGO_PRUEBA, Instant::now());
        assert_eq!(pedidos, vec![1]);
        assert!(formulario.poner_preparado(
            RANGO_PRUEBA,
            &[preparado(
                1,
                ClasePreparado::Verde,
                "sudo bloqueado (setpriv)"
            )],
            Instant::now(),
        ));
        let preparado = formulario.preparado().expect("preparado");
        assert_eq!(preparado.filas.len(), 1);
        assert_eq!(preparado.filas[0].host.host, "web-01");
        assert_eq!(preparado.destinos_finales(), vec![DestinoModo::Host(1)]);
        // `Tab` pasa por PREPARADO y no por los destinos.
        formulario.foco = CampoModo::Duracion;
        formulario.manejar(&tecla(KeyCode::Tab));
        assert_eq!(formulario.foco, CampoModo::Preparado);
        formulario.manejar(&tecla(KeyCode::Tab));
        assert_eq!(formulario.foco, CampoModo::Modo);
        assert_eq!(formulario.manejar(&ctrl_k()), AccionModo::Abrir);
    }
}
