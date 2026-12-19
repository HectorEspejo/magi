//! El panel de agentes de la pestaña (informe de la Fase 18b, §4.4, §4.7,
//! §6.2 y §6.5): `prefijo k` en la Sesión abre, encima del terminal, el panel
//! del host del panel enfocado (o el del aviso de la barra). Arriba, el modo del
//! host y lo que le queda, y el sudo de su vía libre; en medio, sus peticiones
//! pendientes, con la elegida **entera** (la misma `DialogoAprobacion` de la
//! vista Agentes, incrustada); después, el resumen FIN DE LA VÍA LIBRE de ese
//! host si espera; abajo, lo último que hizo el agente en él.
//!
//! Reglas que sigue este módulo (las de toda aprobación, T164 y T33):
//!
//! - El panel es un `Dialogo::PanelAgentes`: coge todas las teclas y el pegado
//!   antes que el remoto y se pinta encima. **Nunca se abre solo** (solo con
//!   `prefijo k` o la paleta) y **nunca se cierra solo**: lo cierran `Esc`,
//!   `q` o `prefijo k`, y ni lo escrito ni la tecla de cierre llegan al
//!   terminal.
//! - Lleva fijado el host (id y nombre al abrir). La petición elegida es una
//!   `DialogoAprobacion` con su id y sus datos fijados: `Ctrl+K` solo aprueba
//!   lo pintado entero (medido por columnas, como en la vista), y si deja de
//!   estar pendiente con la contraseña o el motivo a medias queda «YA NO
//!   PENDIENTE» en rojo sin poder aprobar ni rechazar.
//! - Si la elegida desaparece sin que la persona lo pida (otra ventana la
//!   resolvió, el agente la canceló, caducó), el panel no carga la siguiente
//!   solo y arma su guarda de teclas: lo que se tecleaba para la que se fue no
//!   cae en `t`, `m`, `q`…
//! - Las peticiones del panel y las de la vista Agentes son la misma cola (la
//!   lista del servidor): lo resuelto en un sitio desaparece del otro.
//!
//! Este fichero es del contrato del Sprint 3: los tipos, los enganches y los
//! *stubs* que completan las pistas (con su marca de contrato del Sprint 3).

use std::time::Instant;

use crossterm::event::{KeyCode, KeyEvent};

use crate::agentes::peticiones::{
    InfoActividadAgente, InfoLibreHost, InfoPeticionAgente, NecesidadSudo, ResumenHostLibre,
};
use crate::almacen::agentes::ModoAgente;
use crate::app::agentes::fin_libre::FilaFin;
use crate::app::agentes::{Cursor, GuardaDeTeclas};
use crate::app::agentes_aprobacion::DialogoAprobacion;

use super::{App, Dialogo};

/// Filas de ÚLTIMO: lo último que hizo el agente en el host.
pub const FILAS_ULTIMO: usize = 5;

// ------------------------------------------------------------ las filas

/// La identidad de una fila del panel, para que el cursor no salte cuando el
/// servidor manda las listas otra vez (`Cursor<ClaveFila>`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ClaveFila {
    /// Una petición pendiente del host (su id, rango 2^50).
    Peticion(u64),
    /// Una fila del resumen FIN DE LA VÍA LIBRE del host que espera: el modo
    /// de la vía y la posición de la fila entre las de ese host.
    Fin { modo_id: i64, indice: usize },
    /// Una fila de ÚLTIMO (el id de la petición de la actividad).
    Ultimo(u64),
}

/// Una fila del panel, con lo que hace falta para pintarla y actuar sobre ella.
/// El cursor (`↑` `↓`) recorre, en este orden, las peticiones pendientes del
/// host, las filas de su resumen FIN y las de ÚLTIMO.
#[derive(Debug, Clone)]
pub enum FilaPanel {
    Peticion(InfoPeticionAgente),
    Fin {
        modo_id: i64,
        indice: usize,
        /// La fila del resumen (su `host` es el índice en `resumen.hosts` del
        /// pendiente del que sale).
        fila: FilaFin,
        /// El host del resumen al que pertenece la fila (saneado).
        host: ResumenHostLibre,
    },
    Ultimo(InfoActividadAgente),
}

impl FilaPanel {
    /// La identidad de la fila.
    #[must_use]
    pub fn clave(&self) -> ClaveFila {
        match self {
            FilaPanel::Peticion(info) => ClaveFila::Peticion(info.id),
            FilaPanel::Fin {
                modo_id, indice, ..
            } => ClaveFila::Fin {
                modo_id: *modo_id,
                indice: *indice,
            },
            FilaPanel::Ultimo(fila) => ClaveFila::Ultimo(fila.id),
        }
    }

    /// El bloque al que pertenece la fila.
    #[must_use]
    pub fn bloque(&self) -> BloquePanel {
        match self {
            FilaPanel::Peticion(_) => BloquePanel::Peticiones,
            FilaPanel::Fin { .. } => BloquePanel::Fin,
            FilaPanel::Ultimo(_) => BloquePanel::Ultimo,
        }
    }
}

/// Los bloques del panel. Por debajo de `ESTRECHO_PANEL_AGENTES` columnas se
/// ve uno cada vez: el de la fila del cursor (T45).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BloquePanel {
    /// PENDIENTE, con la petición elegida entera debajo.
    #[default]
    Peticiones,
    /// FIN DE LA VÍA LIBRE de ese host (si su resumen espera).
    Fin,
    /// ÚLTIMO: lo último que hizo el agente en el host.
    Ultimo,
}

// ------------------------------------------------------------ cabecera

/// La cabecera del panel: el modo del host y lo que queda, por qué destino lo
/// tiene, y su vía libre con su sudo. Se calcula en cada pintado de lo que la
/// ventana sabe (los modos del almacén y la última `LibreAgentes`).
#[derive(Debug, Clone, Default)]
pub struct CabeceraPanel {
    /// El host existe todavía en el inventario.
    pub existe: bool,
    /// El modo efectivo (el mayor de los que lo cubren); `None`: sin modo (los
    /// agentes no lo ven).
    pub modo: Option<ModoAgente>,
    /// Por qué destinos le llega («host web-01», «grupo produccion»…).
    pub por: Vec<String>,
    /// Minutos que le quedan al modo efectivo.
    pub quedan_min: Option<i64>,
    /// La vía libre del host, si la tiene (abierta, suspendida o cerrándose).
    pub libre: Option<InfoLibreHost>,
    /// Los modos que son solo de este host (`m` los cambia; los demás, en la
    /// vista).
    pub propios: Vec<i64>,
    /// Los demás destinos que lo cubren (grupos, etiquetas, «todos» o modos de
    /// varios destinos): se cambian en la vista Agentes.
    pub tambien: Vec<String>,
    /// El host lleva `sin-agentes` o no es `ssh`: `m` no da modos.
    pub sin_agentes: bool,
}

// ------------------------------------------------------------ el panel

/// El panel de agentes de la pestaña (va dentro de `Dialogo::PanelAgentes`).
#[derive(Debug)]
pub struct PanelAgentes {
    /// El host del panel, fijado al abrir (T33).
    pub host_id: i64,
    /// Su nombre al abrir (si el host se borra, el panel lo sigue diciendo).
    pub host: String,
    /// La fila elegida, por identidad.
    pub cursor: Cursor<ClaveFila>,
    /// La petición elegida, entera: la misma `DialogoAprobacion` de la vista,
    /// con su contraseña, sus dos opciones y su «YA NO PENDIENTE». `None` si
    /// el cursor no está en una petición, o tras un cierre que no pidió la
    /// persona (hasta que mueva el cursor o pulse `↵`).
    pub elegida: Option<Box<DialogoAprobacion>>,
    /// Al llegar el cursor a una petición se pide su detalle. `false` tras un
    /// cierre que no pidió la persona: la siguiente no se carga sola.
    pub cargar_al_elegir: bool,
    /// La guarda de teclas tras un cierre de la elegida que no pidió la
    /// persona (las de escribir no llegan a `t`, `m`, `q`…).
    pub guarda: GuardaDeTeclas,
    /// Se pulsó el prefijo dentro del panel: `k` lo cierra; cualquier otra
    /// tecla se traga (nada llega al remoto).
    pub prefijo: bool,
    /// Cuándo se abrió.
    pub abierto_en: Instant,
}

impl PanelAgentes {
    /// Un panel recién abierto para un host, sin petición elegida.
    #[must_use]
    pub fn nuevo(host_id: i64, host: impl Into<String>) -> Self {
        Self {
            host_id,
            host: host.into(),
            cursor: Cursor::default(),
            elegida: None,
            cargar_al_elegir: true,
            guarda: GuardaDeTeclas::default(),
            prefijo: false,
            abierto_en: Instant::now(),
        }
    }

    /// Pega texto en el campo de la elegida con el foco (la contraseña de sudo
    /// o el motivo del rechazo). `false` si no hay campo: el pegado se
    /// descarta (nunca va al terminal).
    pub fn pegar_texto(&mut self, texto: &str) -> bool {
        // CONTRATO-S3-P1: la guarda (`guarda.traga_pegado`) se traga el pegado
        // tras un cierre que no pidió la persona; si no, va a la elegida.
        match self.elegida.as_mut() {
            Some(elegida) => elegida.pegar_texto(texto),
            None => false,
        }
    }

    /// ¿Lo que se pegue ahora va a la contraseña de sudo de la elegida? (El
    /// pegado se borra de la memoria al copiarla.)
    #[must_use]
    pub fn pega_secreto(&self) -> bool {
        self.elegida
            .as_deref()
            .is_some_and(DialogoAprobacion::pega_secreto)
    }

    /// El bloque que se ve en estrecho: el de la fila del cursor.
    #[must_use]
    pub fn bloque_actual(&self, filas: &[FilaPanel]) -> BloquePanel {
        let claves: Vec<ClaveFila> = filas.iter().map(FilaPanel::clave).collect();
        filas
            .get(self.cursor.posicion(&claves))
            .map_or(BloquePanel::Peticiones, FilaPanel::bloque)
    }
}

// ------------------------------------------------------------ la pestaña

/// El host de un panel de la Sesión al que se refiere el panel de agentes (el
/// de `prefijo k` y el del aviso de la barra).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HostDelPanel {
    pub host_id: i64,
    pub host: String,
    /// El panel de la Sesión donde está su pestaña.
    pub panel: usize,
    /// Es el panel enfocado.
    pub enfocado: bool,
}

/// La clase de una petición, lo único que dicen de ella la barra y el panel
/// cerrado (T140): nunca la orden ni la ruta.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClasePeticion {
    Sudo,
    Escribir,
    Orden,
    Accion,
    Snippet,
    LeerSensible,
}

impl ClasePeticion {
    /// Lo que pide, para «claude pide sudo en web-01».
    #[must_use]
    pub fn texto(self) -> &'static str {
        match self {
            ClasePeticion::Sudo => "sudo",
            ClasePeticion::Escribir => "escribir",
            ClasePeticion::Orden => "una orden",
            ClasePeticion::Accion => "una acción",
            ClasePeticion::Snippet => "un snippet",
            ClasePeticion::LeerSensible => "leer un sensible",
        }
    }
}

/// La clase de una petición: sudo si pide sudo (también el permiso de sudo de
/// una vía libre); si no, la de su herramienta.
#[must_use]
pub fn clase_de_peticion(info: &InfoPeticionAgente) -> ClasePeticion {
    if info.sudo_libre || info.sudo != NecesidadSudo::No {
        return ClasePeticion::Sudo;
    }
    match info.herramienta.as_str() {
        "escribir_fichero" => ClasePeticion::Escribir,
        "accion_servicio" => ClasePeticion::Accion,
        "lanzar_snippet" => ClasePeticion::Snippet,
        "leer_fichero" => ClasePeticion::LeerSensible,
        _ => ClasePeticion::Orden,
    }
}

impl App {
    /// El panel de agentes abierto (arriba o en la pila), si lo hay. Para las
    /// pruebas y la barra.
    #[doc(hidden)]
    #[must_use]
    pub fn panel_agentes(&self) -> Option<&PanelAgentes> {
        self.dialogo
            .iter()
            .chain(self.pila_dialogos.iter())
            .find_map(|dialogo| match dialogo {
                Dialogo::PanelAgentes(panel) => Some(&**panel),
                _ => None,
            })
    }

    /// La primera petición pendiente de un host que se ve en la Sesión: la del
    /// panel enfocado antes que la de otro panel visible. Es la que dice la
    /// barra con `^] k` y la que abre `prefijo k` si el panel enfocado no tiene
    /// ninguna. `None` fuera de la Sesión o sin peticiones de esos hosts.
    #[must_use]
    pub fn peticion_de_la_pestana(&self) -> Option<(&InfoPeticionAgente, HostDelPanel)> {
        if self.vista != crate::ui::Vista::Sesion {
            return None;
        }
        let enfocado = self.paneles.enfocado();
        let mut visibles: Vec<HostDelPanel> = self
            .paneles_visibles()
            .into_iter()
            .filter_map(|(panel, indice)| {
                let pestana = self.pestanas.get(indice)?;
                // Los escritorios no tienen agentes.
                if pestana.escritorio_id.is_some() {
                    return None;
                }
                Some(HostDelPanel {
                    host_id: pestana.host_id,
                    host: pestana.host_nombre.clone(),
                    panel,
                    enfocado: panel == enfocado,
                })
            })
            .collect();
        // El enfocado primero; los demás, en su orden.
        visibles.sort_by_key(|host| !host.enfocado);
        let pendientes = self.agentes.pendientes();
        visibles.into_iter().find_map(|host| {
            pendientes
                .iter()
                .find(|info| info.host_id == host.host_id)
                .map(|info| (*info, host))
        })
    }

    /// Las filas del panel de un host: sus peticiones pendientes, las filas de
    /// su resumen FIN que espera y lo último de su actividad (hasta
    /// [`FILAS_ULTIMO`]), saneadas y acotadas.
    #[must_use]
    pub fn filas_del_panel(&self, _host_id: i64) -> Vec<FilaPanel> {
        // CONTRATO-S3-P1: armar las filas de `agentes.peticiones` (pendientes
        // del host), de `agentes.resumenes.pendientes` (los hosts con ese id)
        // y de `agentes.actividad` (por nombre de host, las últimas
        // FILAS_ULTIMO). P2 las pinta; P1 las recorre con el cursor.
        Vec::new()
    }

    /// La cabecera del panel de un host.
    #[must_use]
    pub fn cabecera_panel_agentes(&self, _host_id: i64) -> CabeceraPanel {
        // CONTRATO-S3-P1: el modo efectivo (`agentes::modos`), lo que queda,
        // por qué destinos, los propios y los demás, y su vía libre
        // (`agentes.libres`).
        CabeceraPanel::default()
    }

    /// `prefijo k` en la Sesión (y la paleta): abre el panel del host del
    /// panel enfocado o, si ese no tiene peticiones y otro panel visible sí,
    /// el de ese. En una pestaña de escritorio dice que los escritorios no
    /// tienen agentes; sin pestaña, que no hay host.
    pub(crate) fn abrir_panel_agentes(&mut self) {
        // CONTRATO-S3-P1: abrir `Dialogo::PanelAgentes` (relee los modos con
        // `recargar_agentes`, elige la primera petición y pide su detalle).
    }

    /// Una tecla en el panel. Llega sacado de `self.dialogo`: si sigue
    /// abierto, se vuelve a dejar ahí.
    pub(crate) fn tecla_panel_agentes(&mut self, panel: Box<PanelAgentes>, tecla: KeyEvent) {
        // CONTRATO-S3-P1: las teclas del panel (↑↓, PgUp/PgDn, Ctrl+K, x, m,
        // t, s, a, ↵, r, Esc, q y prefijo k) y la guarda. De momento solo
        // `Esc` lo cierra; todo lo demás se lo queda.
        if tecla.code == KeyCode::Esc {
            return;
        }
        self.dialogo = Some(Dialogo::PanelAgentes(panel));
    }

    /// Paleta, «terminar la vía libre · …» (y `t` en el panel): quita el modo
    /// libre, sin confirmar (solo quita acceso), y dice a qué hosts afecta.
    pub(crate) fn terminar_via_libre_de_modo(&mut self, _modo_id: i64) {
        // CONTRATO-S3-P1: la misma rama que `x` sobre una vía libre en MODOS
        // (extraer de `quitar_modo_elegido` un `quitar_modo(&ModoDado)`).
    }

    /// `x` en MODO PARA AGENTES con el destino fijo del panel: quita los
    /// modos propios del host (solo los de destino `Host` único).
    pub(crate) fn quitar_modo_propio_desde(
        &mut self,
        _formulario: Box<crate::app::agentes::FormularioModo>,
    ) {
        // CONTRATO-S3-P1: quitar `formulario.fijo.propios` con REGISTRO
        // `modo_agentes_quitado` y `ModosCambiados`, y volver al panel.
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::agentes::protocolo::EstadoPeticion;

    fn peticion(herramienta: &str, sudo: NecesidadSudo, sudo_libre: bool) -> InfoPeticionAgente {
        InfoPeticionAgente {
            id: crate::protocolo::RANGO_AGENTES + 1,
            agente: "claude".to_string(),
            host_id: 1,
            host: "web-01".to_string(),
            herramienta: herramienta.to_string(),
            modo: "con_aprobacion".to_string(),
            resumen: "apt install -y fail2ban".to_string(),
            creada_epoca: 0,
            caduca_epoca: 0,
            delibera: false,
            sudo,
            estado: EstadoPeticion::Pendiente,
            libre: false,
            sudo_libre,
            aviso_arranque: None,
        }
    }

    #[test]
    fn la_clase_de_una_peticion_es_sudo_antes_que_su_herramienta() {
        use ClasePeticion as C;
        use NecesidadSudo as S;
        let casos = [
            ("ejecutar", S::ConClave, false, C::Sudo),
            ("ejecutar", S::No, true, C::Sudo),
            ("escribir_fichero", S::SinClave, false, C::Sudo),
            ("ejecutar", S::No, false, C::Orden),
            ("escribir_fichero", S::No, false, C::Escribir),
            ("accion_servicio", S::No, false, C::Accion),
            ("lanzar_snippet", S::No, false, C::Snippet),
            ("leer_fichero", S::No, false, C::LeerSensible),
        ];
        for (herramienta, sudo, sudo_libre, esperada) in casos {
            assert_eq!(
                clase_de_peticion(&peticion(herramienta, sudo, sudo_libre)),
                esperada,
                "{herramienta} {sudo:?} {sudo_libre}"
            );
        }
        assert_eq!(ClasePeticion::LeerSensible.texto(), "leer un sensible");
    }
}
