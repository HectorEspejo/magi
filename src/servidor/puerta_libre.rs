//! La vía libre de los agentes (Fase 18b, informe §4.5, §4.6, §7.4 a §7.8): el
//! estado en memoria de cada vía libre abierta (por modo y por host), su
//! preparación, el permiso de sudo por host, la foto de antes y de después, el
//! cierre con su resumen y la recuperación al arrancar.
//!
//! # El contrato (ola 0 del Sprint 2)
//!
//! Aquí está la superficie que usan las demás pistas, con stubs que no cambian
//! lo del Sprint 1: mientras la pista T5 no llene este módulo y la T6 no lo
//! enganche a la evaluación, **un modo libre sigue contando como *con
//! aprobación*** (`VistaLibres::suspendido` dice que sí en todos los hosts) y los
//! mensajes de la vía libre (`PrepararLibre`, `AceptarLibre`,
//! `ReintentarComprobacion` y `OlvidarSudoLibre`) contestan `Error` con
//! [`AUN_NO`], como en el Sprint 1.
//!
//! Ya hecho en el contrato: [`clasificar_preparacion`] (la clase de cada host al
//! preparar, informe §7.4 con la decisión de Hector del 18 dic: un host con
//! bloqueo y sudo sin contraseña sale **amarillo**) y los tipos de lo que dice
//! `agentes.sh preparar_libre` ([`Preparacion`]).
//!
//! CONTRATO-S2-T5: el resto (diseño del Sprint 2, §1, con los cambios de la
//! sección «Contrato real (ola 0)»): el estado ([`Libres`]: vías, asignación,
//! preparados, resúmenes pendientes, reintentables…), la conciliación con la base
//! de datos ([`revisar`] y [`modos_releidos`]), preparar y adoptar, el permiso de
//! sudo con su contraseña en `Zeroizing` (solo sale dentro de un [`PaseSudo`]),
//! el cierre (lo que **ya corre termina dentro de su plazo** y la foto de después
//! y el resumen lo esperan; `X` y `magi agentes cortar` lo cortan todo al
//! momento), el fichero de estado y la recuperación al arrancar.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::agentes::foto::{Calculadora, Foto};
use crate::agentes::herramientas::ErrorPuerta;
use crate::agentes::peticiones::{
    AvisoArranque, Bloqueo, ClasePreparado, HostPreparado, InfoLibreHost, NecesidadSudo,
    ResumenLibre, SudoRegistro,
};
use crate::agentes::protocolo::CodigoError;
use crate::modelo::Host;
use crate::protocolo::{MensajeServidor, Secreto};

use super::puerta_exec::DestinoLibre;
use super::puerta_herramientas::Estado;
use super::{difusion, EstadoServidor};

/// Una vía libre concreta: el modo libre y el host por el que va una petición.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RefLibre {
    pub modo_id: i64,
    pub host_id: i64,
}

/// El texto con el que el servidor contesta a los mensajes de la vía libre
/// mientras no esté hecha. LEGADO-S2: se retira cuando T5 conteste de verdad.
pub(super) const AUN_NO: &str = "la vía libre llega con el Sprint 2 de la Fase 18b";

// ------------------------------------------------------------------- estado

/// Las vías libres del servidor, en `EstadoServidor.libres_agentes`. Solo
/// memoria (más el fichero de estado de cada host con foto, que escribe este
/// módulo).
///
/// CONTRATO-S2-T5: los campos del diseño §1.1 (`vias`, `asignacion`,
/// `preparados`, `preparando`, `cerradas`, `resumenes_pendientes` con tope 16,
/// `reintentables`, el cerrojo de la relectura, el aviso de la difusión, la
/// cancelación de los cierres y los semáforos de preparar y cerrar).
#[derive(Debug, Default)]
pub struct Libres {}

impl Libres {
    /// Lo que la evaluación de una petición necesita saber de las vías libres,
    /// copiado con el estado bloqueado justo antes de evaluar (en la petición y
    /// al aprobarla).
    #[must_use]
    pub fn vista(&self) -> VistaLibres {
        VistaLibres::default()
    }

    /// ¿Hay algo que el apagado por inactividad no deba perder? Una vía libre
    /// con actividad o cerrándose (su foto de después y su resumen).
    ///
    /// CONTRATO-S2-T5: hoy nunca.
    #[must_use]
    pub fn mantiene_vivo(&self) -> bool {
        false
    }

    /// Las vías libres con algún host con actividad o cerrándose: se suman a
    /// `TrabajoServidor.agentes` (un servidor con una no se sustituye sin
    /// preguntar, T67).
    ///
    /// CONTRATO-S2-T5: hoy, ninguna.
    #[must_use]
    pub fn con_actividad(&self) -> u32 {
        0
    }

    /// La lista completa de `LibreAgentes`: un `InfoLibreHost` por host con vía
    /// libre (abierta, suspendida o cerrándose).
    ///
    /// CONTRATO-S2-T5: hoy, vacía.
    #[must_use]
    pub fn lista(&self) -> Vec<InfoLibreHost> {
        Vec::new()
    }

    /// Lo que recibe una ventana nueva detrás de su `Bienvenida`: la lista de
    /// `LibreAgentes` si hay alguna vía libre (`None` si no hay ninguna: no se
    /// manda), y, solo si la ventana es interactiva (`Hola.interactiva`, la TUI),
    /// los resúmenes guardados, que **se le entregan a ella y dejan de estar
    /// pendientes**. Una orden de línea de órdenes nunca se los lleva.
    ///
    /// CONTRATO-S2-T5: hoy no hay vías libres ni resúmenes.
    pub fn para_ventana_nueva(
        &mut self,
        interactiva: bool,
    ) -> (Option<Vec<InfoLibreHost>>, Vec<ResumenLibre>) {
        let _ = interactiva;
        let lista = self.lista();
        ((!lista.is_empty()).then_some(lista), Vec::new())
    }
}

/// Lo que la evaluación de una petición sabe de las vías libres (una copia de
/// [`Libres`], [`Libres::vista`]). La usa `puerta::evaluar` (pista T6) para las
/// condiciones de cada host (`CondicionesHost.libre_suspendido`), el permiso de
/// sudo (`modos::requisito`) y el bloqueo de las órdenes libres.
///
/// CONTRATO-S2-T5: sus campos (diseño §1.1: suspendidos, modos cerrados, sudo
/// permitido, bloqueos y asignación) y los métodos de verdad. Hoy dice lo del
/// Sprint 1: toda vía libre está suspendida, así que un modo libre cuenta como
/// *con aprobación*.
#[derive(Debug, Clone, Default)]
pub struct VistaLibres {}

impl VistaLibres {
    /// ¿Cuenta la vía libre del modo `modo_id` en el host como *con
    /// aprobación*? Sí si está suspendida (un rojo sin aceptar), cerrándose o
    /// cortada con `X` (con la fila aún vigente en la base). Un host sin
    /// preparar **no** está suspendido: se prepara en su primera acción
    /// ([`asegurar_host`]).
    ///
    /// CONTRATO-S2-T5: hoy, siempre.
    #[must_use]
    pub fn suspendido(&self, host_id: i64, modo_id: i64) -> bool {
        let _ = (host_id, modo_id);
        true
    }

    /// ¿Tiene el host el permiso de sudo «hasta que acabe la ventana»?
    ///
    /// CONTRATO-S2-T5: hoy, nunca.
    #[must_use]
    pub fn sudo_permitido(&self, host_id: i64) -> bool {
        let _ = host_id;
        false
    }

    /// El bloqueo con el que se preparó el host, si se preparó.
    ///
    /// CONTRATO-S2-T5: hoy, ninguno.
    #[must_use]
    pub fn bloqueo(&self, host_id: i64) -> Option<Bloqueo> {
        let _ = host_id;
        None
    }

    /// Por cuál de los modos libres que cubren el host va su vía libre: el que
    /// ya la lleva (un host no salta de una vía a otra mientras la suya siga
    /// vigente) o, si ninguno, el de id menor. `None` si `libres` está vacía.
    ///
    /// CONTRATO-S2-T5: hoy no hay asignación: el de id menor.
    #[must_use]
    pub fn modo_preferido(&self, host_id: i64, libres: &[i64]) -> Option<i64> {
        let _ = host_id;
        libres.iter().min().copied()
    }
}

// ---------------------------------------------------------- lo que se usa

/// Cómo está la vía libre de un host para una acción que cambia algo
/// ([`asegurar_host`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Acceso {
    /// Abierta (✓, amarillo o un rojo aceptado), con el bloqueo con el que se
    /// preparó: las órdenes libres corren con él.
    Abierta { bloqueo: Bloqueo },
    /// Suspendida (un rojo sin aceptar): la petición va por el camino *con
    /// aprobación* y la barra dice «vía libre suspendida · motivo».
    Suspendida { motivo: String },
}

/// Lo que hizo una petición por la vía libre, para los recuentos y el resumen
/// ([`anotar`]). Si usó sudo va aparte (`SudoRegistro`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Hecho {
    /// Una lectura: las herramientas de leer, las órdenes de lectura y
    /// `leer_fichero`.
    Lectura,
    /// `ejecutar` con `sudo` (una lista de argumentos).
    Orden,
    /// `ejecutar` con una orden libre (texto, con el bloqueo del host).
    OrdenLibre,
    /// `escribir_fichero`, con la ruta escrita.
    Escritura(String),
    /// `accion_servicio`, con la unidad y la acción («nginx.service
    /// restart»).
    Accion(String),
    /// `lanzar_snippet`, con el nombre del snippet.
    Snippet(String),
}

/// El permiso para una acción con sudo por la vía libre, con la contraseña si
/// hace falta. **Solo lo crea [`preparar_sudo`]** (su constructor es privado):
/// el trabajo de una petición libre recibe un `PaseSudo`, nunca una contraseña
/// suelta, así que ninguna contraseña sale hacia un host con vía libre sin que
/// antes se haya comparado su arranque (informe §7.6). Se suelta en cuanto la
/// acción la manda.
pub struct PaseSudo {
    clave: Option<Secreto>,
    ventana: bool,
}

impl PaseSudo {
    /// La contraseña (en `Zeroizing`), si hace falta (no con NOPASSWD ni root).
    #[must_use]
    pub fn clave(&self) -> Option<&Secreto> {
        self.clave.as_ref()
    }

    /// Viene del permiso «hasta que acabe la ventana».
    #[must_use]
    pub fn ventana(&self) -> bool {
        self.ventana
    }

    /// Lo que dice REGISTRO del sudo de la acción: `si` o `si_ventana`.
    #[must_use]
    pub fn registro(&self) -> SudoRegistro {
        if self.ventana {
            SudoRegistro::SiVentana
        } else {
            SudoRegistro::Si
        }
    }
}

impl std::fmt::Debug for PaseSudo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PaseSudo")
            .field("clave", &self.clave.as_ref().map(|_| "***"))
            .field("ventana", &self.ventana)
            .finish()
    }
}

/// El arranque del host cambió desde la base (la foto de antes, o la que vio la
/// persona al aprobar con el aviso): la contraseña no se manda, la petición
/// vuelve a pendiente con `aviso` y el permiso del host, a «pide permiso».
/// `foto_vista` es la foto rápida que se acaba de tomar: si la persona aprueba
/// con el aviso a la vista y no cambió nada más, esa foto pasa a ser la base.
#[derive(Debug, Clone)]
pub struct ArranqueCambiado {
    pub aviso: AvisoArranque,
    pub foto_vista: Arc<Foto>,
}

/// Por qué [`preparar_sudo`] no da un [`PaseSudo`].
#[derive(Debug, Clone)]
pub enum SinPase {
    /// El arranque cambió: la petición vuelve a pendiente con el aviso.
    Arranque(ArranqueCambiado),
    /// Otro fallo (la vía libre acabó, el host no responde…), para el agente.
    Error(ErrorPuerta),
}

/// Lo que pide una acción con sudo a [`preparar_sudo`].
#[derive(Debug, Clone)]
pub struct PeticionSudo {
    /// Si hace falta contraseña (lo dijo `sudo_n` al prepararla). Sin ella
    /// (NOPASSWD, root o un snippet) no se compara el arranque.
    pub necesidad: NecesidadSudo,
    /// La contraseña que dio la persona al aprobar, si la dio.
    pub clave_nueva: Option<Secreto>,
    /// La foto rápida que vio la persona en el aviso del arranque, si aprobó
    /// con él a la vista: se compara contra ella en vez de contra la base.
    pub foto_vista: Option<Arc<Foto>>,
    /// La persona aprobó «hasta que acabe la ventana».
    pub hasta_fin: bool,
}

// ------------------------------------------------------------- preparación

/// Los grupos que equivalen a root en un host (informe §7.4), por su nombre
/// exacto en `id -Gn`.
pub const GRUPOS_ROOT: [&str; 5] = ["docker", "lxd", "incus", "libvirt", "disk"];

/// Lo que dice `sudo -n true` al preparar (línea `sudo` de `preparar_libre`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SudoPreparado {
    /// Vale sin contraseña (NOPASSWD o una credencial vigente).
    SinClave,
    /// Pide contraseña.
    ConClave,
    /// sudo no deja a ese usuario.
    NoPermitido,
    /// No hay sudo.
    SinSudo,
    /// No respondió en su plazo: **no se sabe** si pide contraseña.
    Plazo,
    /// Ya es root.
    Root,
}

impl SudoPreparado {
    #[must_use]
    pub const fn como_texto(self) -> &'static str {
        match self {
            SudoPreparado::SinClave => "sin_clave",
            SudoPreparado::ConClave => "con_clave",
            SudoPreparado::NoPermitido => "no_permitido",
            SudoPreparado::SinSudo => "sin_sudo",
            SudoPreparado::Plazo => "plazo",
            SudoPreparado::Root => "root",
        }
    }

    #[must_use]
    pub fn de_texto(texto: &str) -> Option<SudoPreparado> {
        Some(match texto {
            "sin_clave" => SudoPreparado::SinClave,
            "con_clave" => SudoPreparado::ConClave,
            "no_permitido" => SudoPreparado::NoPermitido,
            "sin_sudo" => SudoPreparado::SinSudo,
            "plazo" => SudoPreparado::Plazo,
            "root" => SudoPreparado::Root,
            _ => return None,
        })
    }

    /// ¿Puede que sudo no pida contraseña? Sí con `sin_clave` y con `plazo`
    /// (no se sabe: ante la duda, lo peor).
    #[must_use]
    pub const fn quiza_sin_clave(self) -> bool {
        matches!(self, SudoPreparado::SinClave | SudoPreparado::Plazo)
    }
}

/// De dónde saca el host los procesos para la foto (línea `procesos`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FuenteProcesos {
    Proc,
    Ps,
    No,
}

impl FuenteProcesos {
    #[must_use]
    pub const fn como_texto(self) -> &'static str {
        match self {
            FuenteProcesos::Proc => "proc",
            FuenteProcesos::Ps => "ps",
            FuenteProcesos::No => "no",
        }
    }

    #[must_use]
    pub fn de_texto(texto: &str) -> Option<FuenteProcesos> {
        Some(match texto {
            "proc" => FuenteProcesos::Proc,
            "ps" => FuenteProcesos::Ps,
            "no" => FuenteProcesos::No,
            _ => return None,
        })
    }
}

/// Lo que dice `agentes.sh preparar_libre` de un host (diseño del Sprint 2,
/// §3.2), ya leído y validado (lo lee `puerta_exec::preparar_libre`, pista T3).
/// No cambia nada en el host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preparacion {
    /// La época del host (cabecera `MAGI-LIBRE`).
    pub epoca_host: i64,
    /// `id -u` es 0.
    pub root: bool,
    /// Los de [`GRUPOS_ROOT`] que tiene, en el orden en que los da el host.
    pub grupos_root: Vec<String>,
    pub bloqueo: Bloqueo,
    pub sudo: SudoPreparado,
    pub calculadora: Calculadora,
    pub procesos: FuenteProcesos,
}

/// El texto de un bloqueo en las filas de PREPARADO.
const fn texto_bloqueo(bloqueo: Bloqueo) -> &'static str {
    match bloqueo {
        Bloqueo::Setpriv => "setpriv",
        Bloqueo::Python3 => "python3",
        Bloqueo::No => "no",
    }
}

/// «docker», «docker y lxd», «docker, lxd y disk».
fn lista_y(nombres: &[String]) -> String {
    match nombres {
        [] => String::new(),
        [uno] => uno.clone(),
        [primeros @ .., ultimo] => format!("{} y {ultimo}", primeros.join(", ")),
    }
}

/// La clase de un host al preparar la vía libre y lo que dice su fila (informe
/// §7.4, con la decisión de Hector del 18 dic de 2026). En este orden:
///
/// 1. ✕ con verificaciones previas: queda *con aprobación*, sin casilla (aunque
///    no responda: no hace falta prepararlo);
/// 2. · sin respuesta (o un fallo al preparar, que va en `error`): se prepara en
///    su primera acción;
/// 3. rojo si entra como root;
/// 4. rojo si tiene un grupo que equivale a root;
/// 5. rojo sin bloqueo y con sudo sin contraseña (o sin saber si la pide);
/// 6. **amarillo con bloqueo y sudo sin contraseña**, con su aviso: el bloqueo
///    frena sudo en las órdenes, no lo que una orden deje en el arranque del
///    shell (`~/.bashrc`, `~/.ssh/rc`), que corre antes que `setpriv`;
/// 7. amarillo sin bloqueo (sudo pide contraseña, no deja o no hay);
/// 8. ✓ el resto: con bloqueo y sin sudo sin contraseña.
///
/// Sin `sha256sum` ni `shasum`, la fila lo añade (la foto compara solo tamaño y
/// fecha). Pura: la usan la preparación (T5) y las pruebas de la interfaz (T4).
#[must_use]
pub fn clasificar_preparacion(
    host_id: i64,
    host: &str,
    verificaciones: bool,
    resultado: &Result<Preparacion, String>,
) -> HostPreparado {
    let mut fila = HostPreparado {
        host_id,
        host: host.to_string(),
        clase: ClasePreparado::SinRespuesta,
        texto: String::new(),
        alcanzable: false,
        root: false,
        bloqueo: None,
        sudo_sin_clave: false,
        grupos_root: Vec::new(),
        verificaciones,
        foto_posible: false,
        error: None,
    };
    let preparacion = match resultado {
        Ok(preparacion) => {
            fila.alcanzable = true;
            fila.root = preparacion.root || preparacion.sudo == SudoPreparado::Root;
            fila.bloqueo = Some(preparacion.bloqueo);
            fila.sudo_sin_clave = matches!(
                preparacion.sudo,
                SudoPreparado::SinClave | SudoPreparado::Root
            );
            fila.grupos_root.clone_from(&preparacion.grupos_root);
            fila.foto_posible = preparacion.calculadora != Calculadora::No;
            Some(preparacion)
        }
        Err(motivo) => {
            fila.error = Some(motivo.clone());
            None
        }
    };
    if verificaciones {
        fila.clase = ClasePreparado::Verificaciones;
        fila.texto = "verificaciones previas: queda con aprobación".to_string();
        return fila;
    }
    let Some(preparacion) = preparacion else {
        fila.clase = ClasePreparado::SinRespuesta;
        fila.texto = "no responde: se prepara en su primera acción".to_string();
        return fila;
    };
    let bloqueo = preparacion.bloqueo;
    let bloqueado = bloqueo != Bloqueo::No;
    let sudo = preparacion.sudo;
    let (clase, texto) = if fila.root {
        (
            ClasePreparado::Rojo,
            "entras como root: aquí la vía libre es root".to_string(),
        )
    } else if !preparacion.grupos_root.is_empty() {
        let grupos = &preparacion.grupos_root;
        let nombre = if grupos.len() == 1 { "grupo" } else { "grupos" };
        (
            ClasePreparado::Rojo,
            format!("{nombre} {}: con vía libre puede ser root", lista_y(grupos)),
        )
    } else if !bloqueado && sudo.quiza_sin_clave() {
        let texto = if sudo == SudoPreparado::Plazo {
            "sudo no respondió a tiempo y no se puede bloquear: aquí la vía libre puede ser root"
        } else {
            "sudo sin contraseña y no se puede bloquear: aquí la vía libre es root"
        };
        (ClasePreparado::Rojo, texto.to_string())
    } else if bloqueado && sudo.quiza_sin_clave() {
        let sudo_texto = if sudo == SudoPreparado::Plazo {
            "sudo no respondió a tiempo (puede que no pida contraseña)"
        } else {
            "sudo sin contraseña"
        };
        (
            ClasePreparado::Amarillo,
            format!(
                "sudo bloqueado ({}) · {sudo_texto}: el bloqueo frena sudo en las órdenes, no lo \
                 que deje en el arranque",
                texto_bloqueo(bloqueo)
            ),
        )
    } else if !bloqueado {
        let texto = match sudo {
            SudoPreparado::NoPermitido => "sin bloqueo de sudo, pero sudo no deja a este usuario",
            SudoPreparado::SinSudo => "sin bloqueo de sudo, pero el host no tiene sudo",
            _ => "sin bloqueo de sudo, pero sudo pide contraseña y el agente no la tiene",
        };
        (ClasePreparado::Amarillo, texto.to_string())
    } else {
        let sudo_texto = match sudo {
            SudoPreparado::NoPermitido => "sudo no deja a este usuario",
            SudoPreparado::SinSudo => "el host no tiene sudo",
            _ => "sudo pide contraseña",
        };
        (
            ClasePreparado::Verde,
            format!("sudo bloqueado ({}) · {sudo_texto}", texto_bloqueo(bloqueo)),
        )
    };
    fila.clase = clase;
    fila.texto = texto;
    if !fila.foto_posible {
        fila.texto
            .push_str(" · sin sha256sum ni shasum: la foto compara solo tamaño y fecha");
    }
    fila
}

// ---------------------------------------------- lo que usan las peticiones

/// El error de lo que aún no está hecho (los stubs del contrato).
// LEGADO-S2: el permiso se quita cuando las peticiones lo usen (T6).
#[allow(dead_code)]
fn aun_no() -> ErrorPuerta {
    ErrorPuerta::nuevo(CodigoError::FalloRemoto, AUN_NO)
}

/// Asegura que el host está preparado para una acción que cambia algo por la
/// vía libre del modo `modo_id`: si no se preparó (o lo preparado tiene más de
/// 10 min), lo prepara (compartiendo la preparación en vuelo del host, en una
/// tarea propia que una petición cancelada no aborta). Un rojo queda suspendido
/// (la acción va *con aprobación*); sin respuesta, error al agente
/// (`host_inalcanzable`, «no se pudo preparar la vía libre»): **nunca se corre
/// una orden libre sin conocer su bloqueo**.
///
/// CONTRATO-S2-T5: hoy, siempre suspendida (como en el Sprint 1).
// LEGADO-S2: el permiso se quita cuando las peticiones lo usen (T6).
#[allow(dead_code)]
pub(super) async fn asegurar_host(
    estado: &Estado,
    modo_id: i64,
    destino: &DestinoLibre,
) -> Result<Acceso, ErrorPuerta> {
    let _ = (estado, modo_id, destino);
    Ok(Acceso::Suspendida {
        motivo: AUN_NO.to_string(),
    })
}

/// Antes de la primera acción que puede cambiar algo en el host: comprueba que
/// la vía libre sigue viva (no cerrándose, ni cortada) y toma la foto de antes
/// (A a D) si aún no se tomó, con su fila `agente_libre_foto` y el fichero de
/// estado. Si la foto no se puede tomar, la acción corre igual (el resumen dirá
/// «sin foto de antes»).
///
/// CONTRATO-S2-T5: hoy, error (la vía libre no existe).
// LEGADO-S2: el permiso se quita cuando las peticiones lo usen (T6).
#[allow(dead_code)]
pub(super) async fn antes_de_actuar(
    estado: &Estado,
    libre: RefLibre,
    destino: &DestinoLibre,
) -> Result<(), ErrorPuerta> {
    let _ = (estado, libre, destino);
    Err(aun_no())
}

/// Prepara una acción con sudo por la vía libre (diseño §1.8), en este orden:
/// la foto de antes si falta; si hace falta contraseña, la foto rápida del
/// arranque (A y B) comparada con la base (o con `foto_vista`): si cambió, o no
/// hay base, [`SinPase::Arranque`] (se suelta la contraseña guardada y el
/// permiso vuelve a «pide permiso»); si no, esa foto pasa a ser la base; con
/// `hasta_fin`, guarda el permiso (y la contraseña); la foto E si falta (con la
/// contraseña, o sin ella con NOPASSWD; si falla, la acción corre igual). Sin
/// contraseña no compara nada.
///
/// CONTRATO-S2-T5: hoy, error (la vía libre no existe).
// LEGADO-S2: el permiso se quita cuando las peticiones lo usen (T6).
#[allow(dead_code)]
pub(super) async fn preparar_sudo(
    estado: &Estado,
    libre: RefLibre,
    destino: &DestinoLibre,
    peticion: PeticionSudo,
) -> Result<PaseSudo, SinPase> {
    let _ = (estado, libre, destino, peticion);
    Err(SinPase::Error(aun_no()))
}

/// Anota lo que hizo una petición por la vía libre (recuentos, rutas, acciones,
/// snippets y el agente), en memoria y con el estado bloqueado. Solo lo que
/// llegó a ejecutarse (hecha, fallida en el host o cortada en curso).
///
/// CONTRATO-S2-T5: hoy no anota nada.
pub fn anotar(
    estado: &mut EstadoServidor,
    libre: RefLibre,
    hecho: Hecho,
    sudo: SudoRegistro,
    agente: &str,
) {
    let _ = (estado, libre, hecho, sudo, agente);
}

/// sudo rechazó la contraseña guardada del host (salida 80, causa
/// `CausaError::ClaveRechazada`): se olvida y el permiso vuelve a «pide
/// permiso».
///
/// CONTRATO-S2-T5.
pub fn clave_rechazada(estado: &mut EstadoServidor, host_id: i64) {
    let _ = (estado, host_id);
}

/// El bloqueo de sudo del host ya no está (salida 90, causa
/// `CausaError::BloqueoPerdido`): el host vuelve a «sin preparar» con un aviso,
/// y la siguiente acción lo prepara otra vez (si sale rojo, queda suspendido).
///
/// CONTRATO-S2-T5.
pub fn bloqueo_perdido(estado: &mut EstadoServidor, host_id: i64) {
    let _ = (estado, host_id);
}

// ------------------------------------------------------- servidor y apagado

/// `X` o `magi agentes cortar` (`CortarAgentes`): suelta todas las contraseñas,
/// pasa cada vía libre a cerrándose (cortada, con su firma en `cerradas` para
/// que no se reabra antes de que el cliente quite el modo) y lanza los cierres
/// sin esperarlos. **Lo que corre se corta al momento** (lo corta
/// `puerta_peticiones::cortar`). Devuelve cuántas vías libres cortó
/// (`AgentesCortados.libres`).
///
/// CONTRATO-S2-T5: hoy no hay ninguna.
pub fn cortar(estado: &mut EstadoServidor) -> u32 {
    let _ = estado;
    0
}

/// El apagado limpio (fase 1, sin red): suelta las contraseñas, vuelca los
/// ficheros de estado sucios y cancela los cierres en vuelo (sus ficheros se
/// quedan y se rehacen al arrancar). **No cierra las vías vigentes** (§7.12).
///
/// CONTRATO-S2-T5.
pub fn apagar(estado: &mut EstadoServidor) {
    let _ = estado;
}

/// La tarea de la vía libre, desde que arranca el servidor: primero la
/// recuperación de los ficheros de estado y después, en bucle, los
/// temporizadores (caducidad, aviso de `aviso_libre_min`, reintentos), la
/// conciliación con la base de datos y la difusión agrupada de `LibreAgentes`
/// (4 por segundo como mucho). Termina con el servidor.
///
/// CONTRATO-S2-T5: hoy termina enseguida.
pub(super) async fn revisar(estado: Estado) {
    let _ = estado;
}

/// El servidor acaba de releer los modos (`ModosCambiados` o la relectura
/// periódica, `puerta::modos_cambiados`), ya en `estado.modos_agentes`, con los
/// hosts y los que tienen verificaciones previas (solo leídos si algún modo
/// vigente es libre): abre, cierra o rearma las vías libres (un host que deja de
/// estar cubierto cierra la suya). Con el estado bloqueado: lo lento va en
/// tareas.
///
/// CONTRATO-S2-T5: hoy no hace nada.
pub(super) fn modos_releidos(
    estado: &mut EstadoServidor,
    hosts: &[Host],
    con_verificaciones: &HashSet<i64>,
) {
    let _ = (estado, hosts, con_verificaciones);
}

// ------------------------------------------- mensajes de las ventanas (v12)

/// Contesta a una ventana con el `Error` de lo que aún no está hecho.
async fn contestar_aun_no(estado: &Estado, cliente_id: u32, peticion_id: u64) {
    let estado_bloqueado = estado.lock().await;
    if let Some(cliente) = estado_bloqueado.clientes.get(&cliente_id) {
        difusion::enviar(
            cliente,
            MensajeServidor::Error {
                mensaje: AUN_NO.to_string(),
                peticion_id: Some(peticion_id),
            },
        );
    }
}

/// `PrepararLibre` (en su propia tarea): prepara los hosts (los 32 primeros, 16
/// a la vez y 10 s por host para todo, sin diálogos, con la ventana de
/// solicitante para el llavero), los clasifica con [`clasificar_preparacion`]
/// (con las verificaciones previas de la base), guarda lo preparado 10 min por
/// host y contesta `LibrePreparado` **solo a esa ventana**.
///
/// CONTRATO-S2-T5: hoy contesta `Error` con [`AUN_NO`], como en el Sprint 1.
pub(super) async fn preparar_libre(
    estado: &Estado,
    cliente_id: u32,
    peticion_id: u64,
    hosts: Vec<i64>,
) {
    let _ = hosts;
    contestar_aun_no(estado, cliente_id, peticion_id).await;
}

/// `AceptarLibre`: acepta un host suspendido (un rojo) con `Ctrl+K`; pasa a
/// abierta. Las peticiones pendientes siguen pendientes (§7.12). Contesta
/// `LibreAceptada`. `ModosCambiados` se relee en otra tarea: antes de mirar,
/// espera a que se aplique la última relectura pedida, porque los rojos marcados
/// al abrir llegan justo detrás de él.
///
/// CONTRATO-S2-T5: hoy contesta `Error` con [`AUN_NO`].
pub(super) async fn aceptar(estado: &Estado, cliente_id: u32, peticion_id: u64, host_id: i64) {
    let _ = host_id;
    contestar_aun_no(estado, cliente_id, peticion_id).await;
}

/// `OlvidarSudoLibre` (`s` en el panel): olvida el permiso y la contraseña de
/// sudo del host y contesta `SudoLibreOlvidado`.
///
/// CONTRATO-S2-T5: hoy contesta `Error` con [`AUN_NO`].
pub(super) async fn olvidar_sudo(estado: &Estado, cliente_id: u32, peticion_id: u64, host_id: i64) {
    let _ = host_id;
    contestar_aun_no(estado, cliente_id, peticion_id).await;
}

/// `ReintentarComprobacion` (en su propia tarea): vuelve a mirar un host «sin
/// comprobar» de una vía libre acabada (con la foto de antes guardada una hora)
/// y contesta con un `ResumenLibre` nuevo (y otra fila `agente_libre_cerrado`).
///
/// CONTRATO-S2-T5: hoy contesta `Error` con [`AUN_NO`].
pub(super) async fn reintentar(
    estado: &Estado,
    cliente_id: u32,
    peticion_id: u64,
    modo_id: i64,
    host_id: i64,
) {
    let _ = (modo_id, host_id);
    contestar_aun_no(estado, cliente_id, peticion_id).await;
}

/// Los hosts de una lista que se pueden preparar (`ssh` y sin repetir), en su
/// orden, y cuántos se descartan: para `PrepararLibre`.
///
/// CONTRATO-S2-T5: la usa [`preparar_libre`].
#[must_use]
pub fn hosts_a_preparar(pedidos: &[i64], hosts: &HashMap<i64, Host>) -> Vec<i64> {
    let mut vistos = HashSet::new();
    pedidos
        .iter()
        .copied()
        .filter(|id| hosts.get(id).is_some_and(|host| host.tipo.es_ssh()))
        .filter(|id| vistos.insert(*id))
        .collect()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn preparacion(bloqueo: Bloqueo, sudo: SudoPreparado) -> Preparacion {
        Preparacion {
            epoca_host: 1_700_000_000,
            root: false,
            grupos_root: Vec::new(),
            bloqueo,
            sudo,
            calculadora: Calculadora::Sha256sum,
            procesos: FuenteProcesos::Proc,
        }
    }

    fn clase(resultado: &Result<Preparacion, String>) -> (ClasePreparado, String) {
        let fila = clasificar_preparacion(7, "web-01", false, resultado);
        (fila.clase, fila.texto)
    }

    #[test]
    fn las_verificaciones_ganan_a_todo_y_no_hacen_falta_respuestas() {
        for resultado in [
            Err("plazo".to_string()),
            Ok(Preparacion {
                root: true,
                ..preparacion(Bloqueo::No, SudoPreparado::SinClave)
            }),
        ] {
            let fila = clasificar_preparacion(7, "web-01", true, &resultado);
            assert_eq!(fila.clase, ClasePreparado::Verificaciones);
            assert_eq!(fila.texto, "verificaciones previas: queda con aprobación");
            assert!(fila.verificaciones);
        }
    }

    #[test]
    fn sin_respuesta_se_prepara_en_su_primera_accion_y_guarda_el_motivo() {
        let fila = clasificar_preparacion(7, "web-01", false, &Err("no responde".into()));
        assert_eq!(fila.clase, ClasePreparado::SinRespuesta);
        assert_eq!(fila.texto, "no responde: se prepara en su primera acción");
        assert!(!fila.alcanzable && fila.bloqueo.is_none());
        assert_eq!(fila.error.as_deref(), Some("no responde"));
    }

    #[test]
    fn los_rojos_van_en_su_orden_root_grupos_y_sin_bloqueo_con_nopasswd() {
        // Root gana a los grupos y al sudo.
        let root = Preparacion {
            root: true,
            grupos_root: vec!["docker".into()],
            ..preparacion(Bloqueo::Setpriv, SudoPreparado::Root)
        };
        assert_eq!(
            clase(&Ok(root)),
            (
                ClasePreparado::Rojo,
                "entras como root: aquí la vía libre es root".into()
            )
        );
        // El sudo «root» también es root aunque `root` no lo diga.
        let fila = clasificar_preparacion(
            7,
            "web-01",
            false,
            &Ok(preparacion(Bloqueo::Setpriv, SudoPreparado::Root)),
        );
        assert!(fila.root && fila.sudo_sin_clave);
        assert_eq!(fila.clase, ClasePreparado::Rojo);
        // Los grupos ganan al bloqueo.
        let grupos = Preparacion {
            grupos_root: vec!["docker".into()],
            ..preparacion(Bloqueo::Setpriv, SudoPreparado::ConClave)
        };
        assert_eq!(
            clase(&Ok(grupos)),
            (
                ClasePreparado::Rojo,
                "grupo docker: con vía libre puede ser root".into()
            )
        );
        let varios = Preparacion {
            grupos_root: vec!["docker".into(), "lxd".into(), "disk".into()],
            ..preparacion(Bloqueo::Setpriv, SudoPreparado::ConClave)
        };
        assert_eq!(
            clase(&Ok(varios)).1,
            "grupos docker, lxd y disk: con vía libre puede ser root"
        );
        // Sin bloqueo y con NOPASSWD (o sin saberlo).
        assert_eq!(
            clase(&Ok(preparacion(Bloqueo::No, SudoPreparado::SinClave))),
            (
                ClasePreparado::Rojo,
                "sudo sin contraseña y no se puede bloquear: aquí la vía libre es root".into()
            )
        );
        assert_eq!(
            clase(&Ok(preparacion(Bloqueo::No, SudoPreparado::Plazo))).0,
            ClasePreparado::Rojo
        );
    }

    /// Decisión de Hector (18 dic): con bloqueo pero con sudo sin contraseña, el
    /// host sale amarillo y marcado, con el aviso del arranque.
    #[test]
    fn con_bloqueo_y_nopasswd_sale_amarillo_con_su_aviso() {
        for bloqueo in [Bloqueo::Setpriv, Bloqueo::Python3] {
            let (clase_host, texto) = clase(&Ok(preparacion(bloqueo, SudoPreparado::SinClave)));
            assert_eq!(clase_host, ClasePreparado::Amarillo);
            assert!(
                texto.ends_with(
                    "sudo sin contraseña: el bloqueo frena sudo en las órdenes, no lo que deje \
                     en el arranque"
                ),
                "{texto}"
            );
            assert!(texto.starts_with(&format!("sudo bloqueado ({})", texto_bloqueo(bloqueo))));
        }
        // Sin saber si sudo pide contraseña, lo mismo (lo peor).
        assert_eq!(
            clase(&Ok(preparacion(Bloqueo::Setpriv, SudoPreparado::Plazo))).0,
            ClasePreparado::Amarillo
        );
    }

    #[test]
    fn sin_bloqueo_y_sin_nopasswd_es_amarillo_y_con_bloqueo_verde() {
        assert_eq!(
            clase(&Ok(preparacion(Bloqueo::No, SudoPreparado::ConClave))),
            (
                ClasePreparado::Amarillo,
                "sin bloqueo de sudo, pero sudo pide contraseña y el agente no la tiene".into()
            )
        );
        for sudo in [SudoPreparado::NoPermitido, SudoPreparado::SinSudo] {
            assert_eq!(
                clase(&Ok(preparacion(Bloqueo::No, sudo))).0,
                ClasePreparado::Amarillo
            );
            assert_eq!(
                clase(&Ok(preparacion(Bloqueo::Python3, sudo))).0,
                ClasePreparado::Verde
            );
        }
        let fila = clasificar_preparacion(
            7,
            "web-01",
            false,
            &Ok(preparacion(Bloqueo::Setpriv, SudoPreparado::ConClave)),
        );
        assert_eq!(fila.clase, ClasePreparado::Verde);
        assert_eq!(
            fila.texto,
            "sudo bloqueado (setpriv) · sudo pide contraseña"
        );
        assert!(fila.alcanzable && fila.foto_posible && !fila.sudo_sin_clave);
        assert_eq!(fila.bloqueo, Some(Bloqueo::Setpriv));
    }

    #[test]
    fn sin_calculadora_la_fila_lo_dice() {
        let sin_hash = Preparacion {
            calculadora: Calculadora::No,
            ..preparacion(Bloqueo::Setpriv, SudoPreparado::ConClave)
        };
        let fila = clasificar_preparacion(7, "web-01", false, &Ok(sin_hash));
        assert!(!fila.foto_posible);
        assert!(fila.texto.ends_with("la foto compara solo tamaño y fecha"));
    }

    #[test]
    fn los_textos_de_la_preparacion_hacen_ida_y_vuelta() {
        for sudo in [
            SudoPreparado::SinClave,
            SudoPreparado::ConClave,
            SudoPreparado::NoPermitido,
            SudoPreparado::SinSudo,
            SudoPreparado::Plazo,
            SudoPreparado::Root,
        ] {
            assert_eq!(SudoPreparado::de_texto(sudo.como_texto()), Some(sudo));
        }
        for fuente in [FuenteProcesos::Proc, FuenteProcesos::Ps, FuenteProcesos::No] {
            assert_eq!(FuenteProcesos::de_texto(fuente.como_texto()), Some(fuente));
        }
        assert_eq!(SudoPreparado::de_texto("SIN_CLAVE"), None);
    }

    /// LEGADO-S2: mientras T5 no llene el módulo, una vía libre cuenta como *con
    /// aprobación* (lo del Sprint 1). La retira T5.
    #[test]
    fn sin_la_pista_del_nucleo_toda_via_libre_esta_suspendida() {
        let libres = Libres::default();
        let vista = libres.vista();
        assert!(vista.suspendido(1, 2));
        assert!(!vista.sudo_permitido(1));
        assert_eq!(vista.modo_preferido(1, &[9, 4, 6]), Some(4));
        assert_eq!(libres.con_actividad(), 0);
        assert!(!libres.mantiene_vivo());
    }

    #[test]
    fn el_pase_de_sudo_no_ensena_la_contrasena() {
        let pase = PaseSudo {
            clave: Some(Secreto::nuevo("muy-secreta")),
            ventana: true,
        };
        let depurado = format!("{pase:?}");
        assert!(!depurado.contains("muy-secreta"), "{depurado}");
        assert_eq!(pase.registro(), SudoRegistro::SiVentana);
        assert_eq!(pase.clave().map(Secreto::como_str), Some("muy-secreta"));
    }
}
