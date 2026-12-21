//! El ciclo de vida de las peticiones de agente (Fase 18, sprint 2; informe
//! §3 «Petición de agente», §4.2, §4.3, §4.5, §5.3, §5.4 y §7.9).
//!
//! La puerta (`puerta.rs`) evalúa cada petición y, si pide aprobación (o es una
//! orden que puede tardar), la entrega aquí. Todo vive **en la memoria del
//! servidor**: nada va a disco ni al log (T44); lo único que se escribe es la
//! fila `agente_accion` de REGISTRO, por el hilo escritor y con el efecto ya
//! producido.
//!
//! # El registro
//!
//! [`Peticiones`] (un campo de `EstadoServidor`) guarda:
//!
//! - **Las vivas**: pendientes (esperan la aprobación) y en curso. Cada una lleva
//!   su plan **fijado** al prepararla (T33), su detalle, la petición original
//!   (para volver a evaluarla al aprobar), un token de cancelación y un canal
//!   `watch` con su estado, que es lo que esperan `Esperar` y la primera
//!   llamada. La contraseña de sudo **no se guarda**: llega dentro de
//!   `ResolverPeticionAgente`, se usa y se suelta (`Zeroizing`).
//! - **Las terminadas**, 10 minutos, para que `Esperar` devuelva su resultado
//!   (con tope de entradas y de bytes).
//! - **La actividad**: un anillo de las últimas 200 peticiones terminadas de
//!   **todas** las herramientas, con lo que vio el agente tal cual lo recibió
//!   (ya tapado y recortado), 16 MiB como mucho y una hora de vida, más las que
//!   están en curso. Se difunde como lista completa, coalescida a 4 por segundo.
//!
//! # El ciclo
//!
//! ```text
//! llamada ─► preparar (mira el host: diff, sudo -n…) ─┬─ no pide aprobación ─► en_curso
//!                                                      └─ pide aprobación ───► pendiente
//! pendiente ─ Ctrl+K y recomprobada ─► en_curso ─► hecha | fallida | cortada
//!           ├─ x (motivo) ───────────► rechazada
//!           ├─ espera_aprobacion_min ─► caducada
//!           ├─ el agente cancela o se va ► cancelada
//!           └─ X ────────────────────► cortada
//! ```
//!
//! # La vía libre (Fase 18b, informe §4.5 y §7.4 a §7.6)
//!
//! Con el modo efectivo *libre* en el host, lo que cambia algo pasa por el mismo
//! esqueleto ([`tramitar_con_aprobacion`]):
//!
//! - Antes de preparar, el host tiene que estar preparado y abierto
//!   (`puerta_libre::asegurar_host`): uno sin preparar se prepara ahí (sin
//!   respuesta, la petición falla: nunca corre una orden libre sin conocer su
//!   bloqueo) y uno en rojo sin aceptar manda la petición por el camino *con
//!   aprobación*.
//! - Sin sudo, corre ya (aprobación `libre`): su trabajo empieza con
//!   `puerta_libre::antes_de_actuar` (la foto de antes) y las órdenes en texto y
//!   los snippets sin sudo llevan el bloqueo de sudo del host, fijado en el plan.
//! - Lo que va con sudo por MAGI (`PeticionPreparada::usa_sudo`) pide el permiso
//!   de sudo del host, aunque haya NOPASSWD: con «hasta que acabe la ventana»,
//!   `puerta_libre::preparar_sudo` en línea y en curso (sudo `si_ventana`); si
//!   no, pendiente con `sudo_libre`, y al aprobarla, `preparar_sudo` con la
//!   contraseña de la resolución (y `sudo_hasta_fin`). Antes de mandar una
//!   contraseña se compara el arranque del host: si cambió, sigue pendiente con
//!   `aviso_arranque`. La contraseña solo sale de un `PaseSudo`, que lleva el
//!   cerrojo de sudo del host de escritura hasta que acaba la orden; toda
//!   ejecución libre lo tiene de lectura mientras corre (nada libre cambia el
//!   arranque entre la comparación y la contraseña).
//! - Al aprobar con la vía libre del host abierta, también lo que se pidió antes
//!   de abrirla pasa por `preparar_sudo`; y, sin ella, la contraseña no sale
//!   hacia un host en el que una vía libre hizo algo (suspendida, cerrándose o
//!   «sin comprobar») sin comparar antes su arranque
//!   (`puerta_libre::comprobar_fuera_de_via`). La contraseña que da la persona
//!   se prueba antes de ejecutar nada: si sudo la rechaza, la petición sigue
//!   pendiente con `necesita_sudo`.
//! - Nada delibera con vía libre (un snippet crítico tampoco); un host con
//!   verificaciones previas no tiene vía libre.
//! - Al terminar, lo que llegó a lanzarse cuenta para el resumen de su vía
//!   (`puerta_libre::anotar`), y mientras corre sale en la actividad marcada
//!   `libre`. Al caducar o quitarse la vía, lo que ya corre termina dentro de su
//!   plazo; la `X` lo corta todo al momento.
//!
//! - **Una sola resolución** (T62): resolver una petición toma su cerrojo; la
//!   segunda ventana espera y, al entrar, ve que ya no está pendiente («ya
//!   resuelta en otra ventana»). La primera gana.
//! - **Recomprobación al aprobar**: la clave de su sesión, un modo vigente, host
//!   `ssh` cubierto y sin `sin-agentes`, el modo del host y la ruta, con la misma
//!   evaluación de una petición nueva; si algo ya no vale, queda `denegada` con
//!   su código y no se ejecuta nada. Y la deliberación, si la hay, con la regla
//!   común (`ejecuciones::validar_deliberacion`) más: la acción, los hosts y el
//!   snippet son **exactamente** los del plan fijado y no la ha usado otra cosa,
//!   bajo el mismo bloqueo que marca la petición en curso.
//! - **Topes**: 8 pendientes por clave (la 9.ª, `ocupado`); `[agentes]
//!   simultaneas` cuenta lo que se **ejecuta** (una pendiente no ocupa hueco).
//! - **Tramos**: ninguna llamada espera más de 50 s **en total**; devuelve el
//!   resultado o `Pendiente{peticion, estado}`. Lo que tardó en prepararse se
//!   descuenta del tramo, no se suma a otro.
//! - **Al cerrarse la conexión de `magi mcp`**, sus pendientes pasan a
//!   canceladas; lo aprobado que ya corre termina con su plazo y queda en
//!   REGISTRO y en la actividad. **Con `magi agente`** (la línea de órdenes, una
//!   conexión por invocación) no se cancela nada: sus pendientes y lo que corre
//!   siguen hasta resolverse o caducar, y `magi agente esperar` o `cancelar`, con
//!   la misma clave, las siguen desde otro proceso; el resultado se guarda como
//!   cualquier otro y mantiene vivo al servidor hasta que alguien lo recoja
//!   (D502).
//! - **Acuse**: al registrar una petición se encola `Aceptada{id, peticion}` en
//!   su conexión, antes que su `Resultado` o `Pendiente` (D503).
//! - **El llavero**: una petición aprobada de `magi mcp` que necesita la
//!   contraseña del llavero sin una llamada del agente en vuelo espera a la
//!   siguiente para pedirla, 10 min como mucho (D503).
//! - **La deliberación** que llega con una resolución la cierra solo el
//!   servidor: con cómo acabó lo que autorizó o, si no llegó a ejecutarse,
//!   como `cancelada` (D505).
//! - **Cobertura** (R-1 de la revisión del Sprint 1 de la 18b): quitar el modo,
//!   que caduque o poner `sin-agentes` vale también para lo ya pedido. Lo
//!   aprobado se vuelve a comprobar justo antes de lanzar su plan (con la
//!   conexión ya hecha, también tras la espera del llavero) y, si ya no vale,
//!   acaba con ese código sin ejecutar nada; lo que ya corre termina con su
//!   plazo. `esperar` no entrega la salida de una petición cuyo host ya no está
//!   cubierto ([`esperar`]), y las órdenes de lectura en curso de ese host se
//!   cortan ([`cortar_lecturas_sin_cobertura`], [`cortar_lectura_directa`]).
//!   Todo resultado lleva, en sus datos, el modo del host (`modo`).
//! - **`X`** (`CortarAgentes`): las pendientes pasan a cortadas y lo que corre se
//!   cancela con su token (se cierra su canal) y pasa a cortada. Las lecturas de
//!   la puerta que van en vuelo sin estar en este registro (`leer_fichero`,
//!   `listar_directorio`, `logs`…) se cortan también: cada llamada toma al empezar
//!   su [`VigiliaCortes`] y contesta `cortada` si hubo un corte mientras corría.
//!
//! # REGISTRO
//!
//! Por cada petición que termina (menos las denegadas por la evaluación, que ya
//! anota `puerta.rs`): `agente_accion` con la aprobación (`no_hace_falta`,
//! `libre`, `aprobada`, `forzada`, `rechazada`, `caducada`, `cancelada` o
//! `cortada`), el resultado, el código, la duración, los bytes, los tapados, si
//! usa sudo (`no`, `si` o, con el permiso «hasta que acabe la ventana» de una
//! vía libre, `si_ventana`) y, de una escritura hecha, los bytes y el SHA-256
//! del contenido nuevo. Nunca la salida, nunca la contraseña de sudo y el motivo
//! del rechazo, que lo escribe una persona, tampoco: solo el objetivo, tapado y
//! recortado.
//!
//! Las que **no llegaron a ejecutarse** (`cancelada`, `caducada` o `cortada` sin
//! haber pasado por la aprobación) llevan el mismo límite de ritmo por clave que
//! las denegaciones (30 filas por minuto, con una fila de resumen): lo decide el
//! agente y no le cuesta nada repetirlo. Lo que se ejecutó se anota siempre.
//!
//! # Entrada no fiable
//!
//! Todo lo que llega del agente (órdenes, rutas, contenidos, nombres) y del host
//! (salidas) se trata como tal: las listas que ven las ventanas llevan el texto
//! tapado, en una línea y acotado; el detalle, los caracteres de control como
//! `�` (el que aprueba ve que hay algo raro, nunca se le esconde); y nada
//! acumulado en memoria crece sin tope.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tokio::sync::{watch, Notify};
use tokio_util::sync::CancellationToken;
use tracing::{debug, info, warn};

use crate::agentes::avisos;
use crate::agentes::herramientas::{CausaError, ErrorPuerta, PeticionRemota, RespuestaHerramienta};
use crate::agentes::modos;
use crate::agentes::nombre::IdentidadAgente;
use crate::agentes::peticiones::{
    AvisoArranque, Bloqueo, DetallePeticionAgente, InfoActividadAgente, InfoPeticionAgente,
    NecesidadSudo, PlanDeliberacionAgente, ResolucionAgente, SudoRegistro, MENSAJE_SUDO_NO_VALE,
};
use crate::agentes::protocolo::{
    ClientePuerta, CodigoError, EstadoPeticion, MensajePuertaCliente, MensajePuertaServidor,
};
use crate::almacen::agentes::ModoAgente;
use crate::deliberacion::EjecucionResultado;
use crate::modelo::{fecha_ahora_epoca, Host};
use crate::protocolo::{
    Accion, DecisionAgente, DeliberacionLanzada, MensajeServidor, Objetivo, Secreto, LINEA_MAXIMA,
};

use super::ejecuciones::{self, DeliberacionFijada};
use super::puerta::{
    self, aplicar_gancho, en_marcha_de_la_clave, encolar_accion, error_con_id, gancho_de, invalida,
    leer_propia, objetivo_de, prefijo_de, reservar_hueco, texto_libre_para_registro, Admision,
    DatosConexion, GanchoPruebas, Hueco, IdClave, PideHueco, Registro, Terminada,
    MIRADO_REGISTRO_BYTES,
};
use super::puerta_acciones::{self, PeticionPreparada, PlanPeticion, Solicitud};
use super::puerta_exec::{self, DestinoLibre};
use super::puerta_libre::{
    self, Acceso, ArranqueCambiado, ArranqueVisto, Hecho, PaseSudo, PeticionSudo, RefLibre, SinPase,
};
use super::puerta_servicio;
use super::{difusion, EstadoServidor};

type Estado = Arc<tokio::sync::Mutex<EstadoServidor>>;

/// Una petición que se ejecuta: lo que devuelve una herramienta.
pub(super) type Trabajo =
    Pin<Box<dyn Future<Output = Result<RespuestaHerramienta, ErrorPuerta>> + Send>>;

// ------------------------------------------------------------------ límites

/// Peticiones pendientes de aprobación por clave (suma de todas sus conexiones,
/// sea cual sea el nombre de cada una).
pub const MAX_PENDIENTES_POR_CLAVE: usize = 8;
/// Cuánto se guarda el resultado de una petición terminada para `Esperar`.
const GUARDA_RESULTADO: Duration = Duration::from_secs(10 * 60);
/// Peticiones terminadas que guarda el anillo de actividad.
const MAX_ACTIVIDAD: usize = 200;
/// Lo que pesa, como mucho, lo que vio el agente en el anillo (y, aparte, lo que
/// se guarda para `Esperar`).
const MAX_ACTIVIDAD_BYTES: usize = 16 * 1024 * 1024;
/// Cuánto vive una entrada de la actividad.
const VIDA_ACTIVIDAD: Duration = Duration::from_secs(60 * 60);
/// Ritmo máximo de la difusión de la actividad (4 por segundo).
const RITMO_ACTIVIDAD: Duration = Duration::from_millis(250);
/// Largo máximo del motivo de un rechazo (caracteres).
const MAX_MOTIVO_CARACTERES: usize = 500;
/// El resumen de una petición en la lista (bytes): la ventana lo acorta al ancho.
const MAX_RESUMEN_LISTA: usize = 240;
/// El objetivo de una fila de la actividad (bytes).
const MAX_OBJETIVO_ACTIVIDAD: usize = 1024;
/// El texto del plan de deliberación que se enseña de la petición (bytes).
const MAX_RESUMEN_DELIBERACION: usize = 80;
/// Un detalle no pasa de esto una vez codificado (el códec admite 4 MiB).
const MAX_DETALLE_BYTES: usize = LINEA_MAXIMA - 512 * 1024;
/// La salida que se enseña de lo que vio el agente no pasa de esto (bytes).
const MAX_SALIDA_VISTA_BYTES: usize = 2 * 1024 * 1024;
/// Tope duro de una ejecución aprobada: por encima de los plazos de cada
/// herramienta, que son los que mandan; es el cinturón (toda espera lleva plazo).
const PLAZO_MAXIMO_EJECUCION: Duration = Duration::from_secs(20 * 60);
/// Lo que espera una ventana a que otra termine de resolver la misma petición.
const PLAZO_CERROJO: Duration = Duration::from_secs(10);

// ----------------------------------------------------------- lo que ve el agente

/// El contenido de lo que recibe el agente al terminar una petición.
#[derive(Debug, Clone)]
enum Cuerpo {
    Resultado {
        texto: String,
        datos: Value,
        codigo_salida: Option<i32>,
    },
    Error {
        codigo: CodigoError,
        mensaje: String,
    },
}

/// Lo que recibió el agente al terminar una petición, tal cual: lo que se
/// devuelve a `Esperar` y lo que se enseña en la actividad. Inmutable y
/// compartido (`Arc`) entre el registro de terminadas y la actividad.
#[derive(Debug, Clone)]
pub struct Salida {
    estado: EstadoPeticion,
    cuerpo: Cuerpo,
    truncado: bool,
    tapados: u64,
    /// Lo que pesa en memoria (texto y datos), para los topes.
    pesa: usize,
}

impl Salida {
    fn peso(texto: &str, datos: &Value) -> usize {
        let datos = if datos.is_null() {
            0
        } else {
            serde_json::to_string(datos).map_or(0, |texto| texto.len())
        };
        texto.len() + datos + 256
    }

    /// Una herramienta que terminó bien.
    fn de_respuesta(respuesta: &RespuestaHerramienta, con_datos: bool) -> Self {
        let datos = if con_datos {
            respuesta.datos.clone()
        } else {
            Value::Null
        };
        let truncado = respuesta
            .datos
            .get("truncado")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        Self {
            estado: EstadoPeticion::Hecha,
            pesa: Self::peso(&respuesta.texto, &datos),
            cuerpo: Cuerpo::Resultado {
                texto: respuesta.texto.clone(),
                datos,
                codigo_salida: respuesta.codigo_salida,
            },
            truncado,
            tapados: respuesta.tapados as u64,
        }
    }

    /// Un error de la puerta con el estado que le toca.
    fn de_error(estado: EstadoPeticion, error: &ErrorPuerta) -> Self {
        Self {
            estado,
            pesa: error.mensaje.len() + 256,
            cuerpo: Cuerpo::Error {
                codigo: error.codigo,
                mensaje: error.mensaje.clone(),
            },
            truncado: false,
            tapados: 0,
        }
    }

    /// Una decisión sobre la petición (rechazada, caducada, cancelada o cortada):
    /// `Resultado` con el estado, el texto y, en los datos, el código estable.
    fn de_decision(estado: EstadoPeticion, codigo: CodigoError, texto: String) -> Self {
        let datos = json!({ "codigo": codigo.como_texto() });
        Self {
            estado,
            pesa: Self::peso(&texto, &datos),
            cuerpo: Cuerpo::Resultado {
                texto,
                datos,
                codigo_salida: None,
            },
            truncado: false,
            tapados: 0,
        }
    }

    /// La misma salida con el modo efectivo del host en sus datos, si es un
    /// resultado (puerta v2: todo resultado de un host lleva `modo`; ver
    /// `puerta::poner_modo`). Un error no lleva datos.
    fn con_modo(mut self, modo: ModoAgente) -> Self {
        if let Cuerpo::Resultado { texto, datos, .. } = &mut self.cuerpo {
            puerta::poner_modo(datos, modo);
            self.pesa = Self::peso(texto, datos);
        }
        self
    }

    /// El mensaje de la puerta que contesta a la llamada `id` sobre la petición
    /// `peticion`.
    #[must_use]
    pub fn mensaje(&self, id: u64, peticion: u64) -> MensajePuertaServidor {
        match &self.cuerpo {
            Cuerpo::Resultado {
                texto,
                datos,
                codigo_salida,
            } => MensajePuertaServidor::Resultado {
                id,
                peticion,
                estado: self.estado,
                texto: texto.clone(),
                datos: datos.clone(),
                codigo_salida: *codigo_salida,
            },
            Cuerpo::Error { codigo, mensaje } => MensajePuertaServidor::Error {
                id: Some(id),
                codigo: *codigo,
                mensaje: mensaje.clone(),
            },
        }
    }

    /// El texto que vio el agente.
    fn texto(&self) -> &str {
        match &self.cuerpo {
            Cuerpo::Resultado { texto, .. } => texto,
            Cuerpo::Error { mensaje, .. } => mensaje,
        }
    }

    #[must_use]
    pub fn estado(&self) -> EstadoPeticion {
        self.estado
    }
}

// ------------------------------------------------------------------ desenlace

/// Cómo termina una petición viva.
#[derive(Debug)]
pub(super) enum Desenlace {
    /// La herramienta terminó (con el código que sea).
    Hecha(RespuestaHerramienta),
    /// MAGI no pudo (conexión, plazo, permisos del host, fichero cambiado).
    Fallida(ErrorPuerta),
    /// Al aprobar, la evaluación de nuevo no vale.
    Denegada(ErrorPuerta),
    /// La persona dijo que no, con su motivo ya saneado si lo dio.
    Rechazada(Option<String>),
    /// Nadie la aprobó a tiempo.
    Caducada,
    /// La canceló el agente, se fue o se apagó el servidor.
    Cancelada,
    /// `X`.
    Cortada,
}

impl Desenlace {
    /// Lo que se hizo de la ejecución de lo aprobado, para `DELIBERACIONES`.
    fn de_ejecucion(&self) -> EjecucionResultado {
        match self {
            Self::Hecha(respuesta) if respuesta.codigo_salida.is_none_or(|c| c == 0) => {
                EjecucionResultado::Ok
            }
            Self::Hecha(_) | Self::Fallida(_) | Self::Denegada(_) | Self::Rechazada(_) => {
                EjecucionResultado::Error
            }
            Self::Caducada | Self::Cancelada | Self::Cortada => EjecucionResultado::Cancelada,
        }
    }

    fn estado(&self) -> EstadoPeticion {
        match self {
            Self::Hecha(_) => EstadoPeticion::Hecha,
            Self::Fallida(error) => match error.codigo {
                CodigoError::Cancelada => EstadoPeticion::Cancelada,
                CodigoError::Cortada => EstadoPeticion::Cortada,
                _ => EstadoPeticion::Fallida,
            },
            Self::Denegada(_) => EstadoPeticion::Denegada,
            Self::Rechazada(_) => EstadoPeticion::Rechazada,
            Self::Caducada => EstadoPeticion::Caducada,
            Self::Cancelada => EstadoPeticion::Cancelada,
            Self::Cortada => EstadoPeticion::Cortada,
        }
    }

    fn salida(&self, espera_min: u64) -> Salida {
        match self {
            Self::Hecha(respuesta) => Salida::de_respuesta(respuesta, true),
            Self::Fallida(error) | Self::Denegada(error) => Salida::de_error(self.estado(), error),
            Self::Rechazada(motivo) => Salida::de_decision(
                EstadoPeticion::Rechazada,
                CodigoError::Rechazada,
                motivo
                    .clone()
                    .filter(|motivo| !motivo.trim().is_empty())
                    .unwrap_or_else(|| {
                        "La persona rechazó la petición sin dar motivo.".to_string()
                    }),
            ),
            Self::Caducada => Salida::de_decision(
                EstadoPeticion::Caducada,
                CodigoError::Caducada,
                format!(
                    "Nadie aprobó la petición a tiempo ({espera_min} min). Si sigue haciendo \
                     falta, vuelve a pedirla."
                ),
            ),
            Self::Cancelada => Salida::de_decision(
                EstadoPeticion::Cancelada,
                CodigoError::Cancelada,
                "La petición se canceló.".to_string(),
            ),
            Self::Cortada => Salida::de_decision(
                EstadoPeticion::Cortada,
                CodigoError::Cortada,
                "La persona lo cortó todo en MAGI. Para y pregunta antes de seguir.".to_string(),
            ),
        }
    }
}

// ----------------------------------------------------------------- las vivas

/// Una petición pendiente o en curso.
struct Viva {
    id: u64,
    /// La clave con la que se pidió: las cuentas (pendientes, `simultaneas`) y
    /// `esperar` y `cancelar` van por clave.
    clave: IdClave,
    /// Quién la pidió: nombre declarado, prefijo de la clave y cliente. Con
    /// `magi agente` (la línea de órdenes), la petición sobrevive a la conexión
    /// (D502) y nunca llega al llavero.
    identidad: IdentidadAgente,
    /// La conexión de la puerta que la pidió: es el «solicitante» de las
    /// políticas de conexión y de `PideLlavero`.
    puerta_id: u32,
    /// Su conexión (de línea de órdenes) se cerró y la petición siguió viva: lo
    /// que corre ya no ocupa hueco en ninguna conexión, así que cuenta aquí para
    /// `simultaneas`, como lo aprobado.
    huerfana: bool,
    /// Su número ya va camino del agente en una respuesta de su conexión
    /// (`Pendiente` o `Resultado`, no el acuse): con `magi agente`, solo las que
    /// el agente conoce sobreviven a su proceso (D502). Lo marca la puerta
    /// antes de encolar la respuesta ([`marcar_conocida`]).
    conocida: bool,
    host_id: i64,
    host: String,
    herramienta: &'static str,
    /// El modo efectivo en el host al pedirla (Fase 18b, en lugar del nivel).
    modo: ModoAgente,
    /// Va por la vía libre (su modo y su host): al terminar, si llegó a
    /// lanzarse, cuenta para su resumen (`puerta_libre::anotar`). `None` fuera de
    /// ella, también en una pendiente cuya vía acabó antes de aprobarla.
    libre: Option<RefLibre>,
    /// Pide el permiso de sudo del host con vía libre (§7.6): se aprueba con
    /// «solo esta orden» o «hasta que acabe la ventana» (`sudo_hasta_fin`).
    sudo_libre: bool,
    /// El arranque del host cambió desde la foto de antes, o hay procesos
    /// vivos de la vía libre sin ver (`puerta_libre::SinPase::Arranque`): la
    /// contraseña no se mandó y la persona lo ve. Su `n` sube cada vez que el
    /// servidor lo pone o lo cambia (1, 2…): al aprobar, la ventana devuelve el
    /// que tenía a la vista (`ResolverPeticionAgente.aviso_n`) y, si no es el
    /// vigente, no se manda nada (hallazgo 31).
    aviso_arranque: Option<AvisoArranque>,
    /// El host tenía ptrace abierto (Fase 18c): la aprobación de sudo lleva su
    /// línea aunque no haya cambiado nada del arranque.
    ptrace_abierto: bool,
    /// Lo que enseña `aviso_arranque` (la foto rápida y los procesos): al
    /// aprobar con el aviso a la vista, se compara contra ello (y, por la vía
    /// abierta, si no cambió nada más, pasa a ser la base).
    arranque_visto: Option<ArranqueVisto>,
    /// Las contraseñas de sudo que el host ya rechazó al aprobar esta petición
    /// (revisión de cierre, P-4): desde [`INTENTOS_SUDO_POR_PETICION`], el
    /// servidor no prueba ninguna más (cada intento cuenta para el bloqueo de
    /// la cuenta en el host, `faillock`), lo cuente o no la ventana.
    claves_rechazadas: u8,
    /// Lo que dice REGISTRO del sudo, si lo fijó la vía libre (`si` o
    /// `si_ventana`, del pase de sudo, o `no`). `None`: `si` o `no` según la
    /// necesidad de sudo del plan, como en la F18.
    sudo_registro: Option<SudoRegistro>,
    /// Se lanzó en el host (pasó `antes_de_actuar` con la vía libre, o empezó
    /// su trabajo): lo que no llegó a lanzarse no cuenta para el resumen.
    lanzada: Arc<AtomicBool>,
    /// La petición del agente, para volver a evaluarla al aprobar. El contenido
    /// de una escritura no se guarda aquí (ya está en el plan): se vacía.
    mensaje: MensajePuertaCliente,
    /// El hash de la clave de la conexión que la pidió: rehacer la clave la
    /// deniega al aprobar.
    hash_clave: String,
    /// Lo que preparó la herramienta (plan fijado, detalle, sudo). `None` en las
    /// órdenes de lectura, que no pasan por aprobación.
    preparada: Option<PeticionPreparada>,
    /// Si pasa por la deliberación MAGI, lo que esta necesita.
    delibera: Option<PlanDeliberacionAgente>,
    /// El objetivo en una línea para la lista, tapado y acotado.
    resumen: String,
    /// El objetivo sin tapar (acotado a lo que se mira) para REGISTRO, que lo
    /// tapa y recorta.
    objetivo_registro: String,
    estado: EstadoPeticion,
    /// Sale en `PeticionesAgente` (lo que pide aprobación).
    visible: bool,
    /// Pasó por la aprobación de la persona: sigue corriendo aunque se vaya el
    /// agente y cuenta para `simultaneas` aquí (no en la conexión).
    aprobada: bool,
    /// `no_hace_falta`, `pendiente` (aún sin resolver), `aprobada` o `forzada`.
    aprobacion: &'static str,
    /// Ya la tuvo en cuenta un aviso del escritorio.
    avisada: bool,
    creada: Instant,
    creada_epoca: i64,
    caduca: Instant,
    caduca_epoca: i64,
    en_curso_desde: Option<Instant>,
    /// Cancela lo que corre: `X`, el cierre de la conexión (si no está
    /// aprobada) o el apagado.
    cancelar: CancellationToken,
    /// Serializa la resolución: la segunda ventana espera a la primera.
    cerrojo: Arc<tokio::sync::Mutex<()>>,
    /// El estado, para quien espera.
    cambios: watch::Sender<EstadoPeticion>,
    /// La deliberación que la autorizó, fijada al aprobar.
    deliberacion: Option<DeliberacionFijada>,
}

impl Viva {
    fn sudo(&self) -> NecesidadSudo {
        self.preparada
            .as_ref()
            .map_or(NecesidadSudo::No, |preparada| preparada.sudo)
    }

    fn info(&self) -> InfoPeticionAgente {
        InfoPeticionAgente {
            id: self.id,
            agente: self.identidad.nombre.clone(),
            host_id: self.host_id,
            host: self.host.clone(),
            herramienta: self.herramienta.to_string(),
            modo: self.modo.como_texto().to_string(),
            resumen: self.resumen.clone(),
            creada_epoca: self.creada_epoca,
            caduca_epoca: self.caduca_epoca,
            delibera: self.delibera.is_some(),
            sudo: self.sudo(),
            estado: self.estado,
            libre: self.libre.is_some(),
            sudo_libre: self.sudo_libre,
            aviso_arranque: {
                let mut aviso = self.aviso_arranque.clone();
                if self.ptrace_abierto {
                    match aviso.as_mut() {
                        Some(aviso) => aviso.ptrace_abierto = true,
                        None => {
                            aviso = Some(AvisoArranque {
                                ptrace_abierto: true,
                                ..AvisoArranque::default()
                            })
                        }
                    }
                }
                aviso
            },
        }
    }
}

/// Una petición terminada que `Esperar` aún puede pedir.
struct TerminadaGuardada {
    id: u64,
    clave: IdClave,
    /// El host de la petición: su salida solo se entrega si sigue cubierto (R-1).
    host_id: i64,
    salida: Arc<Salida>,
    fin: Instant,
    /// Es de una conexión de línea de órdenes y nadie ha recogido aún su
    /// resultado: mantiene vivo al servidor mientras se guarda (D502), porque
    /// `magi agente esperar` lo pedirá desde otro proceso, quizá sin ninguna
    /// conexión abierta mientras tanto.
    retiene: bool,
    /// Para que una deliberación usada lo siga estando aunque la fila de su
    /// resultado aún no esté escrita.
    deliberacion_id: Option<i64>,
}

/// Una fila de la actividad.
struct EntradaActividad {
    info: InfoActividadAgente,
    salida: Arc<Salida>,
    fin: Instant,
}

/// Una reserva de sitio entre las pendientes de una clave mientras se prepara
/// su petición: se suelta al soltarla, también si la tarea muere. Sin ella, nueve
/// peticiones a la vez pasarían todas el control de las ocho.
pub(super) struct ReservaPendiente(Arc<AtomicUsize>);

impl Drop for ReservaPendiente {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// El canal por el que cada `X` avisa de que hubo un corte (lleva la cuenta de
/// cortes). Quien lo vigila se suscribe con [`Peticiones::vigilar_cortes`].
pub(super) struct CanalCortes(watch::Sender<u64>);

impl Default for CanalCortes {
    fn default() -> Self {
        Self(watch::channel(0).0)
    }
}

/// Lo que una llamada de la puerta necesita para saber si la persona pulsó `X`
/// mientras corría: se toma **al empezar la llamada** (antes de ninguna espera) y
/// se compara antes de devolver el resultado. Sin esto, una lectura que no pasa
/// por el registro de peticiones (`leer_fichero`, `listar_directorio`, `logs`,
/// `servicios`, `estado_host`…) seguía y entregaba su contenido al agente después
/// del corte, y la comprobación de «llegó durante un corte» comparaba el contador
/// con el que acababa de leer.
#[derive(Clone)]
pub(super) struct VigiliaCortes {
    /// La cuenta de cortes cuando empezó la llamada.
    al_empezar: u64,
    receptor: watch::Receiver<u64>,
}

impl VigiliaCortes {
    /// La cuenta de cortes de cuando empezó la llamada (para `insertar_viva`).
    pub(super) fn al_empezar(&self) -> u64 {
        self.al_empezar
    }

    /// ¿Hubo algún corte desde que empezó la llamada?
    pub(super) fn hubo_corte(&self) -> bool {
        *self.receptor.borrow() != self.al_empezar
    }

    /// Espera al primer corte desde que empezó la llamada; no termina si no lo
    /// hay (también si el servidor se está yendo: eso lo vigilan otros).
    pub(super) async fn corte(&self) {
        let mut receptor = self.receptor.clone();
        let al_empezar = self.al_empezar;
        if receptor
            .wait_for(|cuenta| *cuenta != al_empezar)
            .await
            .is_err()
        {
            std::future::pending::<()>().await;
        }
    }
}

/// Lo que ve el agente de una llamada que cortó la persona.
pub(super) fn cortada_error() -> ErrorPuerta {
    ErrorPuerta::nuevo(
        CodigoError::Cortada,
        "La persona lo cortó todo en MAGI. Para y pregunta antes de seguir.",
    )
}

/// El registro de peticiones, en `EstadoServidor`.
#[derive(Default)]
pub struct Peticiones {
    vivas: BTreeMap<u64, Viva>,
    terminadas: VecDeque<TerminadaGuardada>,
    terminadas_bytes: usize,
    actividad: VecDeque<EntradaActividad>,
    actividad_bytes: usize,
    /// Peticiones que se están preparando, por clave.
    en_preparacion: HashMap<IdClave, Arc<AtomicUsize>>,
    /// Cuántas veces se ha cortado todo (`X`): una petición que se estaba
    /// preparando mientras tanto no llega a quedar pendiente.
    cortes: u64,
    /// Avisa de cada corte a las llamadas que van en vuelo sin estar en el
    /// registro (las lecturas de la puerta): ver [`VigiliaCortes`].
    corte: CanalCortes,
    actividad_sucia: bool,
    ultima_actividad: Option<Instant>,
    despertar_actividad: Arc<Notify>,
    rafaga_avisos: avisos::Rafaga,
    /// Termux: los avisos de Android que publicó cada petición pendiente (id de
    /// la petición → id del aviso), los que hay que retirar porque la petición
    /// ya se resolvió, quien los retira y el cerrojo que ordena publicar y
    /// retirar (una retirada no puede adelantar a la publicación que retira).
    avisos_termux: BTreeMap<u64, String>,
    retirar_termux: Vec<String>,
    despertar_termux: Arc<Notify>,
    cerrojo_termux: Arc<tokio::sync::Mutex<()>>,
}

impl Peticiones {
    /// Peticiones pendientes o en curso: lo que custodia el servidor.
    #[must_use]
    pub fn cuenta(&self) -> u32 {
        u32::try_from(self.vivas.len()).unwrap_or(u32::MAX)
    }

    /// ¿Hay algo vivo? El servidor no se apaga por inactividad mientras lo haya.
    #[must_use]
    pub fn hay_vivas(&self) -> bool {
        !self.vivas.is_empty()
    }

    fn pendientes_de(&self, clave: IdClave) -> usize {
        self.vivas
            .values()
            .filter(|viva| viva.clave == clave && viva.estado == EstadoPeticion::Pendiente)
            .count()
            + self
                .en_preparacion
                .get(&clave)
                .map_or(0, |reservas| reservas.load(Ordering::SeqCst))
    }

    /// Las peticiones vivas (pendientes o en curso) que pidió una conexión de la
    /// puerta, para `AgentesConectados`.
    pub(super) fn vivas_de_conexion(&self, puerta_id: u32) -> u32 {
        let vivas = self
            .vivas
            .values()
            .filter(|viva| viva.puerta_id == puerta_id)
            .count();
        u32::try_from(vivas).unwrap_or(u32::MAX)
    }

    /// Lo que corre de una clave sin ocupar hueco en ninguna conexión (cuenta
    /// para `simultaneas`): lo aprobado, que sobrevive a la conexión que lo pidió,
    /// y lo que dejó corriendo una conexión de línea de órdenes que ya se cerró
    /// (D502).
    #[must_use]
    pub fn en_curso_fuera_de_conexion(&self, clave: IdClave) -> usize {
        self.vivas
            .values()
            .filter(|viva| {
                viva.clave == clave
                    && (viva.aprobada || viva.huerfana)
                    && viva.estado == EstadoPeticion::EnCurso
            })
            .count()
    }

    /// La vigilia de cortes de una llamada que empieza ahora (con el estado
    /// bloqueado, en el mismo instante en que se la toma de la conexión).
    pub(super) fn vigilar_cortes(&self) -> VigiliaCortes {
        VigiliaCortes {
            al_empezar: self.cortes,
            receptor: self.corte.0.subscribe(),
        }
    }

    fn reservar(&mut self, clave: IdClave) -> ReservaPendiente {
        let contador = self.en_preparacion.entry(clave).or_default().clone();
        contador.fetch_add(1, Ordering::SeqCst);
        ReservaPendiente(contador)
    }

    /// La lista completa de lo que se difunde y se entrega a una ventana nueva:
    /// las que piden aprobación, pendientes y en curso, por orden de llegada.
    #[must_use]
    pub fn lista(&self) -> Vec<InfoPeticionAgente> {
        self.vivas
            .values()
            .filter(|viva| viva.visible)
            .map(Viva::info)
            .collect()
    }

    /// La actividad: lo que está en curso y las últimas terminadas (sin su
    /// salida), de la más antigua a la más nueva.
    #[must_use]
    pub fn lista_actividad(&mut self) -> Vec<InfoActividadAgente> {
        self.podar();
        let mut lista: Vec<InfoActividadAgente> = self
            .actividad
            .iter()
            .map(|entrada| entrada.info.clone())
            .collect();
        lista.extend(
            self.vivas
                .values()
                .filter(|viva| viva.estado == EstadoPeticion::EnCurso)
                .map(|viva| InfoActividadAgente {
                    id: viva.id,
                    epoca: viva.creada_epoca,
                    agente: viva.identidad.nombre.clone(),
                    host: viva.host.clone(),
                    herramienta: viva.herramienta.to_string(),
                    objetivo: linea_visible(&viva.objetivo_registro, MAX_OBJETIVO_ACTIVIDAD),
                    estado: EstadoPeticion::EnCurso,
                    duracion_ms: None,
                    resumen: "en curso".to_string(),
                    libre: viva.libre.is_some(),
                }),
        );
        lista.sort_by_key(|info| (info.epoca, info.id));
        lista
    }

    /// ¿Corre algo por la vía libre en ese host (una petición libre en curso)?
    /// Por su vía, no por el nombre del host: uno renombrado mientras corre se
    /// sigue viendo (lo espera el cierre de la vía; hallazgo 6).
    #[must_use]
    pub fn corre_libre_en(&self, host_id: i64) -> bool {
        self.vivas.values().any(|viva| {
            viva.estado == EstadoPeticion::EnCurso
                && viva.libre.is_some_and(|libre| libre.host_id == host_id)
        })
    }

    /// ¿Hay actividad que enseñar a una ventana nueva?
    #[must_use]
    pub fn hay_actividad(&self) -> bool {
        !self.actividad.is_empty()
            || self
                .vivas
                .values()
                .any(|viva| viva.estado == EstadoPeticion::EnCurso)
    }

    /// ¿Autorizó ya esta deliberación una petición de agente en marcha o recién
    /// terminada? Una deliberación vale para una sola cosa (T62).
    #[must_use]
    pub fn deliberacion_usada(&self, deliberacion_id: i64) -> bool {
        self.vivas.values().any(|viva| {
            viva.deliberacion
                .as_ref()
                .is_some_and(|fijada| fijada.registro.id == deliberacion_id)
        }) || self
            .terminadas
            .iter()
            .any(|terminada| terminada.deliberacion_id == Some(deliberacion_id))
    }

    /// El estado de una terminada que se guarda todavía.
    fn estado_de_terminada(&self, peticion: u64) -> Option<EstadoPeticion> {
        self.terminadas
            .iter()
            .find(|terminada| terminada.id == peticion)
            .map(|terminada| terminada.salida.estado)
    }

    /// Quita lo que pasó su hora: la actividad, a la hora; lo guardado para
    /// `Esperar`, a los 10 minutos.
    fn podar(&mut self) {
        while self
            .actividad
            .front()
            .is_some_and(|entrada| entrada.fin.elapsed() > VIDA_ACTIVIDAD)
        {
            if let Some(entrada) = self.actividad.pop_front() {
                self.actividad_bytes = self.actividad_bytes.saturating_sub(entrada.salida.pesa);
            }
        }
        while self
            .terminadas
            .front()
            .is_some_and(|terminada| terminada.fin.elapsed() > GUARDA_RESULTADO)
        {
            if let Some(terminada) = self.terminadas.pop_front() {
                self.terminadas_bytes = self.terminadas_bytes.saturating_sub(terminada.salida.pesa);
            }
        }
    }

    /// Añade una fila a la actividad respetando los topes de entradas y de
    /// bytes (se va lo más antiguo).
    fn anadir_actividad(&mut self, info: InfoActividadAgente, salida: Arc<Salida>) {
        self.actividad_bytes += salida.pesa;
        self.actividad.push_back(EntradaActividad {
            info,
            salida,
            fin: Instant::now(),
        });
        self.podar();
        while self.actividad.len() > MAX_ACTIVIDAD
            || (self.actividad_bytes > MAX_ACTIVIDAD_BYTES && self.actividad.len() > 1)
        {
            if let Some(entrada) = self.actividad.pop_front() {
                self.actividad_bytes = self.actividad_bytes.saturating_sub(entrada.salida.pesa);
            }
        }
    }

    /// Guarda el resultado de una petición terminada para `Esperar`, con los
    /// mismos topes.
    fn guardar_terminada(
        &mut self,
        id: u64,
        clave: IdClave,
        host_id: i64,
        salida: Arc<Salida>,
        deliberacion_id: Option<i64>,
        retiene: bool,
    ) {
        self.terminadas_bytes += salida.pesa;
        self.terminadas.push_back(TerminadaGuardada {
            id,
            clave,
            host_id,
            salida,
            fin: Instant::now(),
            retiene,
            deliberacion_id,
        });
        self.podar();
        while self.terminadas.len() > MAX_ACTIVIDAD
            || (self.terminadas_bytes > MAX_ACTIVIDAD_BYTES && self.terminadas.len() > 1)
        {
            if let Some(terminada) = self.terminadas.pop_front() {
                self.terminadas_bytes = self.terminadas_bytes.saturating_sub(terminada.salida.pesa);
            }
        }
    }

    /// La terminada de esa clave que se guarda todavía, con su host, sin darla
    /// por recogida (antes de entregarla se mira si su host sigue cubierto).
    fn terminada_sin_recoger(&self, peticion: u64, clave: IdClave) -> Option<(Arc<Salida>, i64)> {
        self.terminadas
            .iter()
            .find(|terminada| {
                terminada.id == peticion
                    && terminada.clave == clave
                    && terminada.fin.elapsed() <= GUARDA_RESULTADO
            })
            .map(|terminada| (terminada.salida.clone(), terminada.host_id))
    }

    /// El resultado guardado de una petición de esa clave que ya terminó. Quien
    /// lo pide se lo lleva al agente: desde ahora ya no mantiene vivo al servidor
    /// (se sigue guardando para otro `Esperar`).
    fn terminada_de(&mut self, peticion: u64, clave: IdClave) -> Option<Arc<Salida>> {
        self.terminadas
            .iter_mut()
            .find(|terminada| {
                terminada.id == peticion
                    && terminada.clave == clave
                    && terminada.fin.elapsed() <= GUARDA_RESULTADO
            })
            .map(|terminada| {
                terminada.retiene = false;
                terminada.salida.clone()
            })
    }
}

// ------------------------------------------------------------ textos y formato

/// Un texto de una petición para una lista o una fila: tapado (antes de
/// recortar), en una sola línea, sin caracteres que falseen lo que se lee y
/// acotado a `max` bytes. El coste no depende de lo largo que lo mande el
/// agente.
fn linea_visible(texto: &str, max: usize) -> String {
    texto_libre_para_registro(texto, max)
}

/// Un texto de una petición para el diálogo de aprobación: los saltos de línea y
/// los tabuladores se respetan y todo otro carácter de control, o de formato
/// invisible, pasa a `�`: la persona ve que hay algo raro en lo que va a
/// aprobar, nunca se le esconde (y no llega nada que pueda mover su terminal).
fn visible_para_persona(texto: &str) -> String {
    texto
        .chars()
        .map(|c| {
            if c == '\n' || c == '\t' {
                c
            } else if c.is_control()
                || matches!(c, '\u{2028}' | '\u{2029}')
                || puerta::es_formato_unicode(c)
            {
                '\u{FFFD}'
            } else {
                c
            }
        })
        .collect()
}

/// Recorta por el final sin partir un carácter, dejando una marca.
fn acotar_bytes(texto: &mut String, max: usize) {
    if texto.len() <= max {
        return;
    }
    let mut fin = max.saturating_sub(64);
    while !texto.is_char_boundary(fin) {
        fin -= 1;
    }
    texto.truncate(fin);
    texto.push_str("\n… (recortado: sigue en la petición)");
}

/// El motivo de un rechazo: lo escribe una persona, pero llega al agente, así
/// que sin caracteres de control (salvo el salto de línea), a 500 caracteres.
fn sanear_motivo(motivo: Option<&str>) -> Option<String> {
    let motivo = motivo?;
    let mut limpio: String = motivo
        .chars()
        .filter_map(|c| {
            if c == '\n' {
                Some('\n')
            } else if c == '\t' {
                Some(' ')
            } else if c.is_control()
                || matches!(c, '\u{2028}' | '\u{2029}')
                || puerta::es_formato_unicode(c)
            {
                None
            } else {
                Some(c)
            }
        })
        .take(MAX_MOTIVO_CARACTERES)
        .collect();
    limpio = limpio.trim().to_string();
    (!limpio.is_empty()).then_some(limpio)
}

/// «0,2 s», «3 s», «1 min 4 s».
fn texto_duracion(duracion: Duration) -> String {
    let segundos = duracion.as_secs_f64();
    if segundos < 10.0 {
        format!("{segundos:.1} s").replace('.', ",")
    } else if segundos < 60.0 {
        format!("{} s", duracion.as_secs())
    } else {
        format!(
            "{} min {} s",
            duracion.as_secs() / 60,
            duracion.as_secs() % 60
        )
    }
}

/// «312 B», «3,1 KiB», «2,0 MiB».
fn texto_bytes(bytes: usize) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KiB", bytes as f64 / 1024.0).replace('.', ",")
    } else {
        format!("{:.1} MiB", bytes as f64 / (1024.0 * 1024.0)).replace('.', ",")
    }
}

/// Lo corto que sale a la derecha de una fila de la actividad.
fn resumen_de_actividad(
    estado: EstadoPeticion,
    respuesta: Option<&RespuestaHerramienta>,
    codigo: Option<CodigoError>,
    duracion: Duration,
) -> String {
    match (estado, respuesta, codigo) {
        (EstadoPeticion::Hecha, Some(respuesta), _) => match respuesta.codigo_salida {
            Some(codigo) => format!("{codigo} · {}", texto_duracion(duracion)),
            None => texto_bytes(respuesta.bytes_devueltos),
        },
        (_, _, Some(codigo)) => codigo.como_texto().to_string(),
        (EstadoPeticion::Rechazada, _, _) => "rechazada".to_string(),
        (EstadoPeticion::Caducada, _, _) => "caducada".to_string(),
        (EstadoPeticion::Cancelada, _, _) => "cancelada".to_string(),
        (EstadoPeticion::Cortada, _, _) => "cortada".to_string(),
        (EstadoPeticion::Denegada, _, _) => "denegada".to_string(),
        _ => "fallida".to_string(),
    }
}

/// La acción que queda en `DELIBERACIONES.accion` y que el servidor vuelve a
/// comprobar al aprobar. **Determinista y exacta**: lleva el agente, la
/// herramienta, un resumen corto, el host y el id de la petición, de modo que la
/// deliberación de una petición no vale para otra aunque el resumen coincida.
#[must_use]
pub fn accion_de_deliberacion(
    agente: &str,
    herramienta: &str,
    resumen: &str,
    host: &str,
    peticion: u64,
) -> String {
    let resumen = linea_visible(resumen, MAX_RESUMEN_DELIBERACION);
    format!("agente {agente}: {herramienta} {resumen} → {host} (#{peticion})")
}

/// El plan de deliberación de una petición.
fn plan_de_deliberacion(
    agente: &str,
    id: u64,
    herramienta: &str,
    resumen: &str,
    host: &Host,
    plan: &PlanPeticion,
) -> PlanDeliberacionAgente {
    PlanDeliberacionAgente {
        accion: accion_de_deliberacion(agente, herramienta, resumen, &host.nombre, id),
        hosts: vec![(host.id, host.nombre.clone())],
        snippet_id: match plan {
            PlanPeticion::Snippet(snippet) => Some(snippet.snippet_id),
            _ => None,
        },
    }
}

/// El objetivo de una acción de servicio a partir del texto del agente: el
/// nombre, con un prefijo opcional que dice el tipo (`unidad:`, `timer:`,
/// `contenedor:` o `proyecto:`). Sin prefijo es una unidad de systemd (o un timer
/// si el nombre acaba en `.timer`). Se valida con las reglas de la vista
/// Servicios.
fn objetivo_de_servicio(texto: &str) -> Result<Objetivo, ErrorPuerta> {
    use magi_nucleo::servicios::TipoObjetivo;
    let texto = texto.trim();
    let (tipo, nombre) = match texto.split_once(':') {
        Some((prefijo, resto)) => match TipoObjetivo::desde_texto(prefijo) {
            Some(tipo) => (tipo, resto.trim()),
            None => (TipoObjetivo::Unidad, texto),
        },
        None if texto.ends_with(".timer") => (TipoObjetivo::Timer, texto),
        None => (TipoObjetivo::Unidad, texto),
    };
    let objetivo = Objetivo {
        tipo,
        nombre: nombre.to_string(),
    };
    magi_nucleo::servicios::orden::validar_objetivo(&objetivo).map_err(|motivo| {
        invalida(format!(
            "{motivo}. «objetivo» es el nombre completo de una unidad (nginx.service, \
             backup.timer) o lleva el prefijo contenedor: o proyecto:."
        ))
    })?;
    Ok(objetivo)
}

/// La petición del agente que va a `preparar`.
fn solicitud_de(
    mensaje: &MensajePuertaCliente,
    admision: &Admision,
) -> Result<Solicitud, ErrorPuerta> {
    match mensaje {
        MensajePuertaCliente::Ejecutar {
            orden, argv, sudo, ..
        } => Ok(Solicitud::Ejecutar {
            orden: orden.clone(),
            argv: argv.clone(),
            sudo: *sudo,
            plazo: admision.plazo,
        }),
        MensajePuertaCliente::EscribirFichero {
            contenido, crear, ..
        } => Ok(Solicitud::Escribir {
            ruta: admision
                .ruta
                .clone()
                .ok_or_else(|| invalida("Petición sin ruta."))?,
            contenido: contenido.clone(),
            crear: *crear,
        }),
        MensajePuertaCliente::AccionServicio {
            objetivo, accion, ..
        } => {
            let accion = Accion::desde_texto(accion.trim()).ok_or_else(|| {
                invalida(
                    "«accion» es una de: arrancar, parar, reiniciar, recargar, activar, \
                     desactivar o lanzar.",
                )
            })?;
            Ok(Solicitud::AccionServicio {
                objetivo: objetivo_de_servicio(objetivo)?,
                accion,
            })
        }
        MensajePuertaCliente::LanzarSnippet {
            nombre, variables, ..
        } => Ok(Solicitud::LanzarSnippet {
            nombre: nombre.clone(),
            variables: variables.clone(),
        }),
        // Un sensible en *con aprobación* (§7.3): la ruta normalizada y el tope
        // ya validados por la evaluación.
        MensajePuertaCliente::LeerFichero { desde, .. } => Ok(Solicitud::Leer {
            ruta: admision
                .ruta
                .clone()
                .ok_or_else(|| invalida("Petición sin ruta."))?,
            desde: *desde,
            tope_kib: admision.tope_kib,
        }),
        _ => Err(invalida("Petición no válida.")),
    }
}

/// La petición sin lo que pesa y ya está en el plan (el contenido de una
/// escritura): lo que se guarda para volver a evaluarla al aprobar.
fn aligerar(mensaje: &MensajePuertaCliente) -> MensajePuertaCliente {
    match mensaje {
        MensajePuertaCliente::EscribirFichero {
            id,
            host,
            ruta,
            crear,
            ..
        } => MensajePuertaCliente::EscribirFichero {
            id: *id,
            host: host.clone(),
            ruta: ruta.clone(),
            contenido: String::new(),
            crear: *crear,
        },
        otro => otro.clone(),
    }
}

// -------------------------------------------------------------- difusiones

/// Difunde la lista completa de peticiones a todas las ventanas (T27).
fn difundir_peticiones(estado: &EstadoServidor) {
    difusion::difundir(
        &estado.clientes,
        MensajeServidor::PeticionesAgente {
            lista: estado.peticiones_agentes.lista(),
        },
    );
}

/// Marca la actividad como cambiada: la tarea [`revisar`] la difunde, como mucho
/// cuatro veces por segundo.
fn marcar_actividad(estado: &mut EstadoServidor) {
    estado.peticiones_agentes.actividad_sucia = true;
    estado.peticiones_agentes.despertar_actividad.notify_one();
}

/// La tarea que difunde la actividad, coalescida (se lanza una vez al arrancar el
/// servidor).
pub async fn revisar(estado: Estado) {
    let despertar = estado
        .lock()
        .await
        .peticiones_agentes
        .despertar_actividad
        .clone();
    loop {
        despertar.notified().await;
        let espera = {
            let estado_bloqueado = estado.lock().await;
            estado_bloqueado
                .peticiones_agentes
                .ultima_actividad
                .map_or(Duration::ZERO, |ultima| {
                    RITMO_ACTIVIDAD.saturating_sub(ultima.elapsed())
                })
        };
        if !espera.is_zero() {
            tokio::time::sleep(espera).await;
        }
        let mut estado_bloqueado = estado.lock().await;
        if estado_bloqueado.peticiones_agentes.actividad_sucia {
            estado_bloqueado.peticiones_agentes.actividad_sucia = false;
            estado_bloqueado.peticiones_agentes.ultima_actividad = Some(Instant::now());
            let lista = estado_bloqueado.peticiones_agentes.lista_actividad();
            difusion::difundir(
                &estado_bloqueado.clientes,
                MensajeServidor::ActividadAgentes { lista },
            );
        }
    }
}

// ------------------------------------------------------------ terminar (sync)

/// Termina una petición viva, con el estado bloqueado: la saca de las vivas, la
/// anota en REGISTRO (por el hilo escritor), cierra su deliberación si la tuvo,
/// la guarda para `Esperar`, la añade a la actividad, difunde las listas y
/// despierta a quien espera. `false` si ya no estaba (otra cosa la terminó
/// antes: la primera gana).
///
/// El que necesite la fila ya escrita antes de contestar pasa después por
/// `confirmar_escritura`: la fila se encola aquí, antes del resultado.
pub(super) fn terminar(estado: &mut EstadoServidor, id: u64, desenlace: Desenlace) -> bool {
    let Some(viva) = estado.peticiones_agentes.vivas.remove(&id) else {
        return false;
    };
    let espera_min = estado.config.agentes.espera_aprobacion_efectiva().as_secs() / 60;
    // Lo que ve el agente lleva el modo del host (el de la evaluación de la
    // petición), como todo resultado de un host.
    let salida = Arc::new(desenlace.salida(espera_min).con_modo(viva.modo));
    let estado_final = desenlace.estado();
    let duracion = viva.en_curso_desde.unwrap_or(viva.creada).elapsed();
    let en_curso = viva.estado == EstadoPeticion::EnCurso;

    // REGISTRO: con el efecto producido, nunca la salida.
    let (aprobacion, codigo, bytes, tapados, escritura) = match &desenlace {
        Desenlace::Hecha(respuesta) => (
            viva.aprobacion,
            respuesta
                .codigo_salida
                .map_or_else(|| "-".to_string(), |codigo| codigo.to_string()),
            respuesta.bytes_devueltos,
            respuesta.tapados,
            viva.preparada
                .as_ref()
                .and_then(|preparada| match &preparada.plan {
                    PlanPeticion::Escritura(plan) => {
                        Some((plan.contenido.len() as u64, plan.sha256_nuevo.clone()))
                    }
                    _ => None,
                }),
        ),
        Desenlace::Fallida(error) => (
            viva.aprobacion,
            error.codigo.como_texto().to_string(),
            0,
            0,
            None,
        ),
        Desenlace::Denegada(error) => (
            "denegada",
            error.codigo.como_texto().to_string(),
            0,
            0,
            None,
        ),
        Desenlace::Rechazada(_) => ("rechazada", "rechazada".to_string(), 0, 0, None),
        Desenlace::Caducada => ("caducada", "caducada".to_string(), 0, 0, None),
        // Lo aprobado que se corta o se cancela en marcha sigue siendo aprobado.
        Desenlace::Cancelada => (
            if en_curso {
                viva.aprobacion
            } else {
                "cancelada"
            },
            "cancelada".to_string(),
            0,
            0,
            None,
        ),
        Desenlace::Cortada => (
            if en_curso { viva.aprobacion } else { "cortada" },
            "cortada".to_string(),
            0,
            0,
            None,
        ),
    };
    // ¿Llegó a ejecutarse con la aprobación de la persona (o, con vía libre,
    // en curso)? Si no (cancelada, caducada o cortada sin que nadie la aprobara),
    // su fila lleva límite.
    let por_la_via_libre = viva.libre.is_some() && en_curso;
    let sin_ejecutar = !viva.aprobada
        && !por_la_via_libre
        && matches!(
            estado_final,
            EstadoPeticion::Cancelada | EstadoPeticion::Caducada | EstadoPeticion::Cortada
        );
    let estado_texto = match estado_final {
        EstadoPeticion::Hecha => "hecha",
        EstadoPeticion::Fallida => "fallida",
        EstadoPeticion::Denegada => "denegada",
        EstadoPeticion::Rechazada => "rechazada",
        EstadoPeticion::Caducada => "caducada",
        EstadoPeticion::Cancelada => "cancelada",
        EstadoPeticion::Cortada => "cortada",
        EstadoPeticion::Pendiente => "pendiente",
        EstadoPeticion::EnCurso => "en_curso",
    };
    let registro = Registro {
        herramienta: viva.herramienta,
        host: Some(viva.host.clone()),
        objetivo: viva.objetivo_registro.clone(),
        modo: Some(viva.modo),
        aprobacion,
        estado: estado_texto,
        codigo,
        ms: duracion.as_millis(),
        bytes,
        tapados,
        // `si` o `no` según use sudo (también un snippet que lo lleva en su
        // comando, sin contraseña; hallazgo 28); con vía libre, lo que dijo su
        // pase de sudo (`si_ventana` con el permiso «hasta que acabe la
        // ventana»).
        sudo: viva.sudo_registro.or_else(|| {
            viva.preparada.as_ref().map(|preparada| {
                SudoRegistro::segun(preparada.usa_sudo() || preparada.sudo != NecesidadSudo::No)
            })
        }),
        escritura,
    };
    let bd = estado.bd.clone();
    if sin_ejecutar {
        // Lo que no llegó a ejecutarse lo decide el agente (se va, cancela, deja
        // caducar) y no cuesta nada repetirlo: lleva el límite de ritmo de las
        // denegaciones. Lo que se ejecutó se anota siempre.
        puerta::anotar_sin_ejecutar(
            estado,
            viva.clave,
            &viva.identidad,
            Some(viva.host_id),
            &registro,
        );
    } else {
        encolar_accion(
            &bd,
            &viva.identidad,
            Some(viva.host_id),
            matches!(desenlace, Desenlace::Hecha(_)),
            &registro,
        );
    }
    // Una escritura que ya se había hecho cuando la petición acabó sin ser `hecha`
    // (la `X` llegó entre el renombrado y este cierre, o se cerró la conexión del
    // agente): REGISTRO anota cuando el efecto se ha producido. Una sola fila
    // entre esta, la tarea del renombrado y el seguimiento de sudo (la marca del
    // plan se reclama una vez).
    if !matches!(desenlace, Desenlace::Hecha(_)) {
        if let Some(PlanPeticion::Escritura(plan)) =
            viva.preparada.as_ref().map(|preparada| &preparada.plan)
        {
            if plan.marca.reclamar_anotacion() {
                let tras_corte = Registro {
                    herramienta: viva.herramienta,
                    host: Some(viva.host.clone()),
                    objetivo: viva.objetivo_registro.clone(),
                    modo: Some(viva.modo),
                    aprobacion: viva.aprobacion,
                    estado: "hecha_tras_corte",
                    codigo: "-".to_string(),
                    ms: duracion.as_millis(),
                    bytes: 0,
                    tapados: 0,
                    sudo: Some(
                        viva.sudo_registro
                            .unwrap_or(SudoRegistro::segun(plan.con_sudo)),
                    ),
                    escritura: Some((plan.contenido.len() as u64, plan.sha256_nuevo.clone())),
                };
                encolar_accion(&bd, &viva.identidad, Some(viva.host_id), true, &tras_corte);
            }
        }
    }
    if let Some(fijada) = &viva.deliberacion {
        // La deliberación autorizó una ejecución: se cierra con cómo acabó.
        ejecuciones::anotar_deliberacion(&bd, fijada, desenlace.de_ejecucion());
    }

    // Actividad y lo que se guarda para `Esperar`.
    let (respuesta, codigo_error) = match &desenlace {
        Desenlace::Hecha(respuesta) => (Some(respuesta), None),
        Desenlace::Fallida(error) | Desenlace::Denegada(error) => (None, Some(error.codigo)),
        _ => (None, None),
    };
    let info = InfoActividadAgente {
        id,
        epoca: viva.creada_epoca,
        agente: viva.identidad.nombre.clone(),
        host: viva.host.clone(),
        herramienta: viva.herramienta.to_string(),
        objetivo: linea_visible(&viva.objetivo_registro, MAX_OBJETIVO_ACTIVIDAD),
        estado: estado_final,
        duracion_ms: Some(u64::try_from(duracion.as_millis()).unwrap_or(u64::MAX)),
        resumen: resumen_de_actividad(estado_final, respuesta, codigo_error, duracion),
        libre: viva.libre.is_some(),
    };
    // Lo que hizo por la vía libre cuenta para su resumen (recuentos, rutas,
    // acciones, snippets y agentes), solo si llegó a lanzarse en el host: hecha,
    // fallida o cortada en curso.
    if let Some(libre) = viva.libre {
        let llego = en_curso
            && viva.lanzada.load(Ordering::SeqCst)
            && matches!(
                desenlace,
                Desenlace::Hecha(_)
                    | Desenlace::Fallida(_)
                    | Desenlace::Cortada
                    | Desenlace::Cancelada
            );
        if llego {
            let sudo = viva.sudo_registro.unwrap_or(SudoRegistro::No);
            puerta_libre::anotar(
                estado,
                libre,
                hecho_de(viva.preparada.as_ref()),
                sudo,
                &viva.identidad.nombre,
            );
        }
    }
    let deliberacion_id = viva.deliberacion.as_ref().map(|fijada| fijada.registro.id);
    // Lo de la línea de órdenes que el agente conoce mantiene vivo al servidor
    // hasta que alguien lo recoja (D502). Lo que aún no conoce lo recoge, si
    // acaso, la llamada que lo pidió, que lo está esperando; si su proceso ya no
    // está, nadie sabe su número.
    estado.peticiones_agentes.guardar_terminada(
        id,
        viva.clave,
        viva.host_id,
        salida.clone(),
        deliberacion_id,
        viva.identidad.cliente == ClientePuerta::Cli && viva.conocida,
    );
    estado.peticiones_agentes.anadir_actividad(info, salida);
    marcar_actividad(estado);

    // El aviso de Android de una petición resuelta se retira (Termux).
    if let Some(aviso) = estado.peticiones_agentes.avisos_termux.remove(&id) {
        estado.peticiones_agentes.retirar_termux.push(aviso);
        estado.peticiones_agentes.despertar_termux.notify_one();
    }

    // Quien espera, avisado; lo que corre, cancelado (si ya no hace falta).
    viva.cancelar.cancel();
    if viva.visible {
        difundir_peticiones(estado);
    }
    viva.cambios.send_replace(estado_final);
    info!(
        peticion = id,
        herramienta = viva.herramienta,
        estado = estado_texto,
        "petición de agente terminada"
    );
    true
}

/// Lo que hizo una petición, para el resumen de su vía libre: la orden (con o
/// sin sudo), la ruta escrita, la unidad y la acción, el nombre del snippet o,
/// sin plan (una orden de lectura), una lectura.
fn hecho_de(preparada: Option<&PeticionPreparada>) -> Hecho {
    match preparada.map(|preparada| &preparada.plan) {
        Some(PlanPeticion::Orden(plan)) if plan.sudo => Hecho::Orden,
        Some(PlanPeticion::Orden(_)) => Hecho::OrdenLibre,
        // La ruta real (absoluta): la que abre Archivos desde el resumen.
        Some(PlanPeticion::Escritura(plan)) => Hecho::Escritura(plan.real.clone()),
        Some(PlanPeticion::Servicio(plan)) => {
            Hecho::Accion(format!("{} {}", plan.objetivo.nombre, plan.accion.texto()))
        }
        Some(PlanPeticion::Snippet(plan)) => Hecho::Snippet(plan.nombre.clone()),
        Some(PlanPeticion::Lectura(_)) | None => Hecho::Lectura,
    }
}

/// Como [`terminar`], esperando el estado.
async fn terminar_async(estado: &Estado, id: u64, desenlace: Desenlace) -> bool {
    let mut estado_bloqueado = estado.lock().await;
    terminar(&mut estado_bloqueado, id, desenlace)
}

/// El desenlace de lo que devolvió una herramienta.
fn desenlace_de(resultado: Result<RespuestaHerramienta, ErrorPuerta>) -> Desenlace {
    match resultado {
        Ok(respuesta) => Desenlace::Hecha(respuesta),
        Err(error) => Desenlace::Fallida(error),
    }
}

// ----------------------------------------------- lo que no pasa por aprobación

/// Anota en la actividad una herramienta que terminó dentro de su llamada (todas
/// las de lectura: `hosts`, `snippets`, `listar_directorio`…). Devuelve el id de
/// la petición, que es el que lleva su `Resultado` y con el que la vista
/// Agentes pide lo que vio el agente. Con el estado bloqueado. Con `libre`, se
/// hizo con la vía libre del host (la vista la marca).
#[allow(clippy::too_many_arguments)]
pub(super) fn registrar_simple(
    estado: &mut EstadoServidor,
    agente: &str,
    herramienta: &str,
    host: Option<&str>,
    objetivo: &str,
    resultado: &Result<RespuestaHerramienta, ErrorPuerta>,
    duracion: Duration,
    libre: bool,
) -> u64 {
    let id = puerta::nueva_peticion_id();
    let (salida, estado_final, respuesta, codigo) = match resultado {
        Ok(respuesta) => (
            Salida::de_respuesta(respuesta, false),
            EstadoPeticion::Hecha,
            Some(respuesta),
            None,
        ),
        Err(error) => {
            let final_ = match error.codigo {
                CodigoError::Cancelada => EstadoPeticion::Cancelada,
                CodigoError::Cortada => EstadoPeticion::Cortada,
                _ => EstadoPeticion::Fallida,
            };
            (
                Salida::de_error(final_, error),
                final_,
                None,
                Some(error.codigo),
            )
        }
    };
    let info = InfoActividadAgente {
        id,
        epoca: fecha_ahora_epoca() - i64::try_from(duracion.as_secs()).unwrap_or(0),
        agente: agente.to_string(),
        host: host.unwrap_or_default().to_string(),
        herramienta: herramienta.to_string(),
        objetivo: linea_visible(objetivo, MAX_OBJETIVO_ACTIVIDAD),
        estado: estado_final,
        duracion_ms: Some(u64::try_from(duracion.as_millis()).unwrap_or(u64::MAX)),
        resumen: resumen_de_actividad(estado_final, respuesta, codigo, duracion),
        libre,
    };
    estado
        .peticiones_agentes
        .anadir_actividad(info, Arc::new(salida));
    marcar_actividad(estado);
    id
}

// ------------------------------------------------------------- crear vivas

/// Lo que hace falta para dar de alta una petición viva.
struct NuevaViva {
    id: u64,
    /// El id de la llamada del agente que la pidió: el del acuse `Aceptada`.
    id_llamada: u64,
    clave: IdClave,
    identidad: IdentidadAgente,
    puerta_id: u32,
    host: Host,
    herramienta: &'static str,
    modo: ModoAgente,
    /// Va por la vía libre del host (su modo y su host).
    libre: Option<RefLibre>,
    /// Pide el permiso de sudo del host con vía libre.
    sudo_libre: bool,
    /// El arranque cambió desde la foto de antes, con la foto que lo enseña.
    arranque: Option<ArranqueCambiado>,
    /// Lo que dice REGISTRO del sudo, si lo fija la vía libre.
    sudo_registro: Option<SudoRegistro>,
    /// La marca de «se lanzó en el host» ([`Viva::lanzada`]): quien la crea se
    /// queda una copia para el trabajo.
    lanzada: Arc<AtomicBool>,
    mensaje: MensajePuertaCliente,
    hash_clave: String,
    preparada: Option<PeticionPreparada>,
    delibera: Option<PlanDeliberacionAgente>,
    resumen: String,
    objetivo_registro: String,
    estado: EstadoPeticion,
    visible: bool,
    aprobacion: &'static str,
    caduca_en: Duration,
}

/// Da de alta la petición en el registro, con el estado bloqueado: comprueba que
/// el servidor sigue, que la conexión sigue y que nadie cortó nada mientras se
/// preparaba. Devuelve el token de cancelación de lo que corra.
///
/// En el mismo bloqueo encola el acuse `Aceptada{id, peticion}` en la conexión
/// que la pidió (D503): llega antes que su `Resultado` o su `Pendiente`, que se
/// encolan después en la misma cola, y así el cliente puede cancelarla aunque
/// el anfitrión abandone la llamada antes de la respuesta. Si la cola está
/// llena no se espera (el estado está bloqueado): la respuesta lleva el mismo
/// número.
fn insertar_viva(
    estado: &mut EstadoServidor,
    nueva: NuevaViva,
    cortes_al_empezar: u64,
) -> Result<CancellationToken, ErrorPuerta> {
    if estado.apagando {
        return Err(ErrorPuerta::nuevo(
            CodigoError::FalloRemoto,
            "El servidor de MAGI se está apagando. Vuelve a intentarlo en un momento.",
        ));
    }
    let Some(conexion) = estado.puertas.get(&nueva.puerta_id) else {
        return Err(ErrorPuerta::nuevo(
            CodigoError::Cancelada,
            "La conexión con el agente se cerró.",
        ));
    };
    let cola = conexion.tx.clone();
    if estado.peticiones_agentes.cortes != cortes_al_empezar {
        return Err(cortada_error());
    }
    let ahora = Instant::now();
    let cancelar = CancellationToken::new();
    let (cambios, _) = watch::channel(nueva.estado);
    let en_curso = nueva.estado == EstadoPeticion::EnCurso;
    let viva = Viva {
        id: nueva.id,
        clave: nueva.clave,
        identidad: nueva.identidad,
        puerta_id: nueva.puerta_id,
        huerfana: false,
        conocida: false,
        host_id: nueva.host.id,
        host: nueva.host.nombre,
        herramienta: nueva.herramienta,
        modo: nueva.modo,
        libre: nueva.libre,
        sudo_libre: nueva.sudo_libre,
        // El primer aviso de la petición es el 1.
        ptrace_abierto: estado.libres_agentes.ptrace_abierto(nueva.host.id),
        aviso_arranque: nueva.arranque.as_ref().map(|cambio| AvisoArranque {
            n: 1,
            ..cambio.aviso.clone()
        }),
        arranque_visto: nueva.arranque.map(|cambio| cambio.visto),
        claves_rechazadas: 0,
        sudo_registro: nueva.sudo_registro,
        lanzada: nueva.lanzada,
        mensaje: nueva.mensaje,
        hash_clave: nueva.hash_clave,
        preparada: nueva.preparada,
        delibera: nueva.delibera,
        resumen: nueva.resumen,
        objetivo_registro: nueva.objetivo_registro,
        estado: nueva.estado,
        visible: nueva.visible,
        aprobada: false,
        aprobacion: nueva.aprobacion,
        avisada: false,
        creada: ahora,
        creada_epoca: fecha_ahora_epoca(),
        caduca: ahora + nueva.caduca_en,
        caduca_epoca: fecha_ahora_epoca()
            + i64::try_from(nueva.caduca_en.as_secs()).unwrap_or(i64::MAX / 2),
        en_curso_desde: en_curso.then_some(ahora),
        cancelar: cancelar.clone(),
        cerrojo: Arc::new(tokio::sync::Mutex::new(())),
        cambios,
        deliberacion: None,
    };
    let visible = viva.visible;
    let (id_llamada, peticion) = (nueva.id_llamada, viva.id);
    estado.vacio_desde = None;
    estado.peticiones_agentes.vivas.insert(viva.id, viva);
    let _ = cola.intentar_enviar(MensajePuertaServidor::Aceptada {
        id: id_llamada,
        peticion,
    });
    if visible {
        difundir_peticiones(estado);
    }
    marcar_actividad(estado);
    Ok(cancelar)
}

// -------------------------------------------------------------------- esperar

/// Lo que necesita [`esperar`]: de quién es la llamada y qué espera.
pub(super) struct Espera<'a> {
    /// La clave de la conexión que espera: solo alcanza peticiones suyas.
    pub clave: IdClave,
    /// El hash de esa clave, para comprobar, antes de entregar una salida, que
    /// sigue siendo la vigente (R-1).
    pub hash_clave: &'a str,
    /// El token de la conexión: si se cierra, la espera termina.
    pub token: &'a CancellationToken,
    pub id_llamada: u64,
    pub peticion: u64,
    pub tramo: Duration,
    /// La llamada acaba de comprobar, con las tablas leídas al empezarla, que el
    /// host de la petición sigue cubierto (`Esperar`, en `puerta::tramitar`): lo
    /// que ya estaba terminado al entrar se entrega sin volver a leerlas.
    pub cubierta_al_entrar: bool,
}

/// El host de una petición de esa clave cuya cobertura hay que comprobar antes
/// de esperarla (R-1): una viva (pendiente o en curso) o una terminada que trae
/// lo que salió del host (`hecha`). `None` si no hay ninguna suya con ese número
/// o si terminó sin nada del host (rechazada, caducada, cancelada, cortada,
/// denegada o fallida, con su texto fijo): ese desenlace se entrega tal cual, y
/// así el agente sabe, por ejemplo, que la persona lo cortó todo con la `X`
/// (que también quita los modos).
pub(super) fn host_de_peticion(
    peticiones: &Peticiones,
    peticion: u64,
    clave: IdClave,
) -> Option<i64> {
    match peticiones.vivas.get(&peticion) {
        Some(viva) if viva.clave == clave => Some(viva.host_id),
        Some(_) => None,
        None => peticiones
            .terminada_sin_recoger(peticion, clave)
            .filter(|(salida, _)| trae_salida_del_host(salida))
            .map(|(_, host_id)| host_id),
    }
}

/// ¿Trae lo que salió del host? Solo una petición `hecha`: los demás desenlaces
/// (y los errores, con su texto fijo) no llevan nada del host.
fn trae_salida_del_host(salida: &Salida) -> bool {
    salida.estado == EstadoPeticion::Hecha
}

/// ¿Es una lectura directa en curso? Una orden de lectura (lo único del
/// registro que no se prepara ni pasa por la aprobación) que ya corre. Es lo que
/// se corta cuando su host deja de estar cubierto (R-1); lo aprobado por la
/// persona, no: termina con su plazo.
fn es_lectura_directa(viva: &Viva) -> bool {
    viva.preparada.is_none() && !viva.aprobada && viva.estado == EstadoPeticion::EnCurso
}

/// Corta la lectura directa en curso `peticion`, si lo es, con el error que daría
/// una petición nueva a su host (R-1: `Esperar` vio que ya no está cubierto). Se
/// anota con ese código y su proceso en el host se para. Con el estado
/// bloqueado.
pub(super) fn cortar_lectura_directa(
    estado: &mut EstadoServidor,
    peticion: u64,
    error: &ErrorPuerta,
) {
    let directa = estado
        .peticiones_agentes
        .vivas
        .get(&peticion)
        .is_some_and(es_lectura_directa);
    if directa {
        terminar(estado, peticion, Desenlace::Fallida(error.clone()));
    }
}

/// Corta las lecturas directas en curso cuyo host ya no está cubierto según una
/// relectura de los modos que empezó en `desde` (R-1): `perdida` da el error que
/// daría una petición nueva a ese host, o nada si sigue cubierto. Solo las que
/// se crearon antes de `desde`: de una más nueva, la relectura no dice nada que
/// su evaluación no viera ya. Con el estado bloqueado; devuelve cuántas cortó.
pub(super) fn cortar_lecturas_sin_cobertura(
    estado: &mut EstadoServidor,
    perdida: impl Fn(i64) -> Option<ErrorPuerta>,
    desde: Instant,
) -> usize {
    let cortadas: Vec<(u64, ErrorPuerta)> = estado
        .peticiones_agentes
        .vivas
        .values()
        .filter(|viva| es_lectura_directa(viva) && viva.creada < desde)
        .filter_map(|viva| perdida(viva.host_id).map(|error| (viva.id, error)))
        .collect();
    let cuantas = cortadas.len();
    for (id, error) in cortadas {
        terminar(estado, id, Desenlace::Fallida(error));
    }
    cuantas
}

/// Espera, como mucho `tramo`, a que la petición termine. Devuelve el resultado
/// si terminó, o `Pendiente{peticion, estado}` con el estado en el que sigue
/// (`pendiente` si espera la aprobación, `en_curso` si ya corre). Una petición
/// que no es de esta clave, o que ya no existe, es `peticion_desconocida`.
///
/// Antes de entregar lo que salió del host (una petición `hecha`) se comprueba,
/// leyendo las tablas en el momento, que la clave sigue siendo la vigente y el
/// host de la petición sigue cubierto (R-1): si no, se contesta el error que
/// daría una petición nueva a ese host y la salida no se entrega (sigue
/// guardada). No hace falta con lo que ya estaba terminado al entrar si la
/// llamada lo acaba de comprobar (`cubierta_al_entrar`).
pub(super) async fn esperar(estado: &Estado, espera: Espera<'_>) -> MensajePuertaServidor {
    let Espera {
        clave,
        hash_clave,
        token,
        id_llamada,
        peticion,
        tramo,
        cubierta_al_entrar,
    } = espera;
    let fin = tokio::time::Instant::now() + tramo;
    // ¿Ya se esperó algo? Lo que termine después pasa la comprobación.
    let mut comprobar = !cubierta_al_entrar;
    loop {
        enum Consulta {
            Desconocida,
            Terminada(Arc<Salida>, i64),
            Viva(watch::Receiver<EstadoPeticion>),
        }
        let consulta = {
            let mut estado_bloqueado = estado.lock().await;
            estado_bloqueado.peticiones_agentes.podar();
            match estado_bloqueado.peticiones_agentes.vivas.get(&peticion) {
                Some(viva) if viva.clave == clave => Consulta::Viva(viva.cambios.subscribe()),
                Some(_) => Consulta::Desconocida,
                None => match estado_bloqueado
                    .peticiones_agentes
                    .terminada_sin_recoger(peticion, clave)
                {
                    Some((salida, host_id)) => Consulta::Terminada(salida, host_id),
                    None => Consulta::Desconocida,
                },
            }
        };
        match consulta {
            Consulta::Desconocida => return peticion_desconocida(id_llamada),
            Consulta::Terminada(salida, host_id) => {
                return entregar(
                    estado, clave, hash_clave, id_llamada, peticion, salida, host_id, comprobar,
                )
                .await;
            }
            Consulta::Viva(mut cambios) => {
                tokio::select! {
                    () = token.cancelled() => {
                        // Nadie leería la respuesta: se cierra la espera.
                        return error_con_id(id_llamada, &ErrorPuerta::nuevo(
                            CodigoError::Cancelada,
                            "La conexión con el agente se cerró.",
                        ));
                    }
                    () = tokio::time::sleep_until(fin) => {
                        return estado_o_resultado(estado, clave, hash_clave, id_llamada, peticion)
                            .await;
                    }
                    _ = cambios.changed() => comprobar = true,
                }
            }
        }
    }
}

/// Entrega al agente el resultado guardado de una petición: antes, si hace falta
/// (`comprobar`) y trae lo que salió del host (`hecha`), mira que la clave siga
/// siendo la vigente y el host siga cubierto (R-1); si no, el error que daría
/// una petición nueva a ese host, sin la salida (que sigue guardada, sin darse
/// por recogida). Un desenlace sin nada del host (rechazada, cortada…) se
/// entrega tal cual. Al entregarla, ya no mantiene vivo al servidor.
#[allow(clippy::too_many_arguments)]
async fn entregar(
    estado: &Estado,
    clave: IdClave,
    hash_clave: &str,
    id_llamada: u64,
    peticion: u64,
    salida: Arc<Salida>,
    host_id: i64,
    comprobar: bool,
) -> MensajePuertaServidor {
    if comprobar && trae_salida_del_host(&salida) {
        if let Err(error) = puerta::comprobar_cobertura(estado, clave, hash_clave, host_id).await {
            return error_con_id(id_llamada, &error);
        }
    }
    let _ = estado
        .lock()
        .await
        .peticiones_agentes
        .terminada_de(peticion, clave);
    // La fila de REGISTRO se encoló antes que el resultado: con la barrera,
    // quien lea REGISTRO al recibirlo la encuentra.
    super::confirmar_escritura(estado).await;
    salida.mensaje(id_llamada, peticion)
}

/// Al acabar el tramo: el resultado si justo terminó (con la comprobación de
/// [`entregar`]), o `Pendiente` con el estado de ahora.
async fn estado_o_resultado(
    estado: &Estado,
    clave: IdClave,
    hash_clave: &str,
    id_llamada: u64,
    peticion: u64,
) -> MensajePuertaServidor {
    let (actual, salida) = {
        let estado_bloqueado = estado.lock().await;
        match estado_bloqueado.peticiones_agentes.vivas.get(&peticion) {
            Some(viva) if viva.clave == clave => (Some(viva.estado), None),
            Some(_) => (None, None),
            None => (
                None,
                estado_bloqueado
                    .peticiones_agentes
                    .terminada_sin_recoger(peticion, clave),
            ),
        }
    };
    match (actual, salida) {
        (Some(estado_actual), _) => MensajePuertaServidor::Pendiente {
            id: id_llamada,
            peticion,
            estado: if estado_actual == EstadoPeticion::EnCurso {
                EstadoPeticion::EnCurso
            } else {
                EstadoPeticion::Pendiente
            },
        },
        (None, Some((salida, host_id))) => {
            entregar(
                estado, clave, hash_clave, id_llamada, peticion, salida, host_id, true,
            )
            .await
        }
        (None, None) => peticion_desconocida(id_llamada),
    }
}

fn peticion_desconocida(id_llamada: u64) -> MensajePuertaServidor {
    error_con_id(
        id_llamada,
        &ErrorPuerta::nuevo(
            CodigoError::PeticionDesconocida,
            "No hay ninguna petición tuya con ese id (ya terminó, caducó o no es tuya).",
        ),
    )
}

/// `Cancelar{peticion}`: solo cancela una petición **pendiente** de la misma
/// clave. Una que ya corre no se cancela (`Pendiente{en_curso}`); una terminada
/// devuelve su resultado; otra, `peticion_desconocida`.
pub(super) async fn cancelar(
    estado: &Estado,
    clave: IdClave,
    id_llamada: u64,
    peticion: u64,
) -> MensajePuertaServidor {
    enum Resultado {
        Cancelada(Option<Arc<Salida>>),
        EnCurso,
        Terminada(Arc<Salida>),
        Desconocida,
    }
    let resultado = {
        let mut estado_bloqueado = estado.lock().await;
        let situacion = estado_bloqueado
            .peticiones_agentes
            .vivas
            .get(&peticion)
            .map(|viva| (viva.clave, viva.estado));
        match situacion {
            Some((dueno, EstadoPeticion::Pendiente)) if dueno == clave => {
                if terminar(&mut estado_bloqueado, peticion, Desenlace::Cancelada) {
                    // El agente ya tiene su desenlace (lo guardado, con el modo
                    // de su host): no hace falta guardarlo para nadie más (ni
                    // mantener vivo al servidor por él).
                    Resultado::Cancelada(
                        estado_bloqueado
                            .peticiones_agentes
                            .terminada_de(peticion, clave),
                    )
                } else {
                    Resultado::Desconocida
                }
            }
            Some((dueno, _)) if dueno == clave => Resultado::EnCurso,
            Some(_) => Resultado::Desconocida,
            None => match estado_bloqueado
                .peticiones_agentes
                .terminada_de(peticion, clave)
            {
                Some(salida) => Resultado::Terminada(salida),
                None => Resultado::Desconocida,
            },
        }
    };
    match resultado {
        Resultado::Cancelada(salida) => {
            super::confirmar_escritura(estado).await;
            match salida {
                Some(salida) => salida.mensaje(id_llamada, peticion),
                None => MensajePuertaServidor::Resultado {
                    id: id_llamada,
                    peticion,
                    estado: EstadoPeticion::Cancelada,
                    texto: "La petición se canceló.".to_string(),
                    datos: json!({ "codigo": CodigoError::Cancelada.como_texto() }),
                    codigo_salida: None,
                },
            }
        }
        Resultado::EnCurso => MensajePuertaServidor::Pendiente {
            id: id_llamada,
            peticion,
            estado: EstadoPeticion::EnCurso,
        },
        Resultado::Terminada(salida) => {
            super::confirmar_escritura(estado).await;
            salida.mensaje(id_llamada, peticion)
        }
        Resultado::Desconocida => peticion_desconocida(id_llamada),
    }
}

// ------------------------------------------------- una petición con aprobación

/// Lo que `puerta.rs` entrega para una petición que pide aprobación.
pub(super) struct Entrada<'a> {
    pub estado: &'a Estado,
    pub datos: &'a DatosConexion,
    pub puerta_id: u32,
    /// El token de la conexión: si se cierra, la espera termina.
    pub token: &'a CancellationToken,
    /// El id de la llamada del agente.
    pub id: u64,
    pub mensaje: &'a MensajePuertaCliente,
    pub admision: &'a Admision,
    pub host_pedido: Option<String>,
    pub peticion: PeticionRemota,
    pub tramo: Duration,
    pub inicio: Instant,
}

/// Anota y contesta un fallo de antes de la aprobación (la preparación en el
/// host falló, el plazo, una petición mal formada): es una acción terminada que
/// no llegó a pedir nada a la persona.
async fn fallo_previo(entrada: &Entrada<'_>, error: ErrorPuerta) -> MensajePuertaServidor {
    let objetivo = objetivo_de(entrada.mensaje, entrada.admision.ruta.as_deref());
    // Nada se ejecutó: con el tope de ritmo de lo que no llegó a ejecutarse.
    puerta::terminar_previo(
        entrada.estado,
        entrada.id,
        entrada.datos,
        Terminada {
            admision: entrada.admision,
            host_pedido: entrada.host_pedido.clone(),
            objetivo,
            inicio: entrada.inicio,
            resultado: Err(error),
        },
    )
    .await
}

fn ocupado(mensaje: String) -> ErrorPuerta {
    ErrorPuerta::nuevo(CodigoError::Ocupado, mensaje)
}

fn conexion_cerrada_error() -> ErrorPuerta {
    ErrorPuerta::nuevo(
        CodigoError::Cancelada,
        "La conexión con el agente se cerró.",
    )
}

fn apagando_error() -> ErrorPuerta {
    ErrorPuerta::nuevo(
        CodigoError::FalloRemoto,
        "El servidor de MAGI se está apagando. Vuelve a intentarlo en un momento.",
    )
}

/// ¿Tiene el host alguna verificación previa activa (T41)? Ante un fallo de
/// lectura, sí: ante la duda, se delibera.
async fn hay_verificaciones(estado: &Estado, host_id: i64) -> bool {
    leer_propia(estado, move |almacen| {
        Ok(match almacen.verificaciones_de_host(host_id) {
            Ok(Some(verificaciones)) => verificaciones.alguna_activa(),
            Ok(None) => false,
            Err(_) => true,
        })
    })
    .await
    .unwrap_or(true)
}

/// De quién es una petición que se lanza: su clave, para lo que se comprueba
/// antes de lanzarla (R-1), y si es de `magi mcp`, que puede tener que esperar
/// al llavero.
struct Lanzamiento {
    clave: IdClave,
    /// El hash de la clave con la que se pidió: si se rehízo, no se lanza.
    hash_clave: String,
    /// Una petición aprobada de `magi mcp`: puede que no haya ninguna llamada
    /// suya en vuelo para aportar la contraseña del llavero.
    llavero: bool,
}

/// Hace el plan de una petición, con el gancho de pruebas si lo hay.
///
/// Con `llavero` (una aprobada de `magi mcp`), antes del plan se deja hecha la
/// conexión con el host, esperando si hace falta a la siguiente llamada del
/// agente (`puerta_herramientas::preconectar`, D503). Y, en todos los casos,
/// con la conexión ya hecha y justo antes de lanzar nada, se vuelve a leer y
/// comprobar que la clave sigue siendo la vigente y el host sigue cubierto
/// (R-1): quitar el modo, que caduque o poner `sin-agentes` entre la aprobación
/// y el lanzamiento (también durante la espera del llavero) deja la petición en
/// ese código sin ejecutar nada. Lo que ya se lanzó termina con su plazo.
async fn ejecutar_plan(
    estado: &Estado,
    remota: &PeticionRemota,
    plan: &PlanPeticion,
    sudo: Option<Secreto>,
    cancelar: &CancellationToken,
    gancho: Option<GanchoPruebas>,
    lanzamiento: Lanzamiento,
) -> Result<RespuestaHerramienta, ErrorPuerta> {
    if lanzamiento.llavero {
        super::puerta_herramientas::preconectar(estado, remota, lanzamiento.clave).await?;
    }
    if let Some(gancho) = gancho {
        aplicar_gancho(estado, remota, gancho).await?;
    }
    if lanzamiento.llavero {
        // La conexión ya está en el pool (la dejó `preconectar`).
        puerta::comprobar_cobertura(
            estado,
            lanzamiento.clave,
            &lanzamiento.hash_clave,
            remota.host.id,
        )
        .await?;
    } else {
        puerta::conectar_y_comprobar(estado, remota, lanzamiento.clave, &lanzamiento.hash_clave)
            .await?;
    }
    puerta_acciones::ejecutar(estado, remota, plan, sudo, cancelar).await
}

/// Servidores (por el directorio de su puerta) cuyas peticiones deben entrar en
/// pánico al empezar su trabajo. Solo lo usan las pruebas.
static PANICO_EN_TRABAJO: std::sync::LazyLock<
    std::sync::Mutex<std::collections::HashSet<std::path::PathBuf>>,
> = std::sync::LazyLock::new(|| std::sync::Mutex::new(std::collections::HashSet::new()));
/// Barato de mirar: sin ningún gancho puesto, el trabajo no pregunta por su
/// servidor.
static HAY_PANICO_EN_TRABAJO: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Gancho de pruebas (`#[doc(hidden)]`): con `activo`, el trabajo de toda
/// petición que se lance en el servidor de esas rutas entra en pánico al
/// empezar; sin él, vuelve a lo de siempre. Así se prueba que una petición cuya
/// tarea muere termina `fallida` y suelta su hueco.
#[doc(hidden)]
pub fn fijar_panico_en_trabajo_de_pruebas(rutas: &crate::config::Rutas, activo: bool) {
    let mut servidores = PANICO_EN_TRABAJO
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let clave = puerta::dir_puerta(rutas);
    if activo {
        servidores.insert(clave);
        HAY_PANICO_EN_TRABAJO.store(true, Ordering::SeqCst);
    } else {
        servidores.remove(&clave);
    }
}

/// Gancho de pruebas (`#[doc(hidden)]`): toma el cerrojo de resolución de la
/// petición `peticion` del servidor de esas rutas, como si otra ventana la
/// estuviera resolviendo, hasta que se suelte lo devuelto. `None` si la
/// petición no está viva o el servidor no se registró (hace falta un gancho
/// fijado antes de alguna conexión a su puerta).
#[doc(hidden)]
pub async fn retener_cerrojo_de_peticion_para_pruebas(
    rutas: &crate::config::Rutas,
    peticion: u64,
) -> Option<tokio::sync::OwnedMutexGuard<()>> {
    let estado = puerta::estado_de_pruebas(rutas)?;
    let cerrojo = estado
        .lock()
        .await
        .peticiones_agentes
        .vivas
        .get(&peticion)
        .map(|viva| viva.cerrojo.clone())?;
    Some(cerrojo.lock_owned().await)
}

/// ¿Debe este servidor hacer entrar en pánico el trabajo que empieza? Solo mira
/// su estado si hay algún gancho puesto en el proceso.
async fn hay_panico_de_pruebas(estado: &Estado) -> bool {
    if !HAY_PANICO_EN_TRABAJO.load(Ordering::SeqCst) {
        return false;
    }
    let clave = puerta::dir_puerta(&estado.lock().await.rutas);
    PANICO_EN_TRABAJO
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .contains(&clave)
}

/// Lo que espera una tarea de trabajo a la que se manda parar (cancelación o
/// tope duro) hasta que se suelta de verdad: sus guardas (la conexión tomada, el
/// canal, el temporal) corren al soltarse, antes de terminar la petición.
const PLAZO_PARADA_TRABAJO: Duration = Duration::from_secs(5);

/// Lo que ve el agente de una petición cuya tarea de trabajo murió sin
/// contestar (un pánico): puede haber quedado a medias.
const MENSAJE_TRABAJO_INTERRUMPIDO: &str =
    "La tarea de MAGI que ejecutaba la petición se interrumpió por un error interno y puede \
     haber quedado a medias: comprueba el estado del host antes de repetirla y avisa a la persona.";

/// Para la tarea de un trabajo y espera, con plazo, a que se suelte.
async fn parar_trabajo(tarea: tokio::task::JoinHandle<Result<RespuestaHerramienta, ErrorPuerta>>) {
    tarea.abort();
    let _ = tokio::time::timeout(PLAZO_PARADA_TRABAJO, tarea).await;
}

/// Lanza en su propia tarea lo que hace una petición ya en curso: su fin la
/// termina (REGISTRO, actividad, deliberación, difusión y quien espera). La
/// cancelación (`X`, el cierre de la conexión o el apagado) la corta sin esperar
/// al plazo de la herramienta, y un tope duro la corta si una herramienta no
/// respetara el suyo. El hueco, si lo trae, se suelta al terminar.
///
/// El trabajo corre en una tarea suya, y esta solo la espera: si entra en
/// pánico, el `JoinError` llega aquí y la petición termina `fallida` (con el
/// mismo camino que cualquier otro fallo) en vez de quedarse para siempre en
/// curso, ocupando un hueco de `simultaneas`, manteniendo vivo al servidor y
/// haciendo que `Esperar` conteste `en_curso` eternamente.
fn lanzar(
    estado: &Estado,
    id: u64,
    trabajo: Trabajo,
    cancelar: CancellationToken,
    hueco: Option<Hueco>,
) {
    let estado = estado.clone();
    tokio::spawn(async move {
        let _hueco = hueco;
        let mut tarea = tokio::spawn({
            let estado = estado.clone();
            async move {
                assert!(
                    !hay_panico_de_pruebas(&estado).await,
                    "gancho de pruebas: pánico en el trabajo de una petición"
                );
                trabajo.await
            }
        });
        let resultado = tokio::select! {
            unido = &mut tarea => unido.unwrap_or_else(|error| {
                // Sin el contenido del pánico: puede llevar texto del host.
                warn!(
                    peticion = id,
                    panico = error.is_panic(),
                    "la tarea de una petición de agente terminó sin contestar"
                );
                Err(ErrorPuerta::nuevo(
                    CodigoError::FalloRemoto,
                    MENSAJE_TRABAJO_INTERRUMPIDO,
                ))
            }),
            () = cancelar.cancelled() => {
                parar_trabajo(tarea).await;
                Err(ErrorPuerta::nuevo(
                    CodigoError::Cancelada,
                    "La petición se canceló.",
                ))
            }
            () = tokio::time::sleep(PLAZO_MAXIMO_EJECUCION) => {
                parar_trabajo(tarea).await;
                Err(ErrorPuerta::nuevo(
                    CodigoError::PlazoAgotado,
                    "La petición pasó el plazo máximo de MAGI.",
                ))
            }
        };
        terminar_async(&estado, id, desenlace_de(resultado)).await;
    });
}

/// A los `espera_aprobacion_min` (o lo que fije el gancho de pruebas), una
/// pendiente caduca. La tarea termina en cuanto la petición sale de pendiente.
fn programar_caducidad(estado: &Estado, id: u64) {
    let estado = estado.clone();
    tokio::spawn(async move {
        let (espera, mut cambios) = {
            let estado_bloqueado = estado.lock().await;
            match estado_bloqueado.peticiones_agentes.vivas.get(&id) {
                Some(viva) => (
                    viva.caduca.saturating_duration_since(Instant::now()),
                    viva.cambios.subscribe(),
                ),
                None => return,
            }
        };
        tokio::select! {
            () = tokio::time::sleep(espera) => {
                let mut estado_bloqueado = estado.lock().await;
                let sigue = estado_bloqueado
                    .peticiones_agentes
                    .vivas
                    .get(&id)
                    .is_some_and(|viva| viva.estado == EstadoPeticion::Pendiente);
                if sigue {
                    terminar(&mut estado_bloqueado, id, Desenlace::Caducada);
                }
            }
            () = async {
                let _ = cambios
                    .wait_for(|estado| *estado != EstadoPeticion::Pendiente)
                    .await;
            } => {}
        }
    });
}

/// Abre (si no estaba abierta) la ráfaga de avisos del escritorio: pasada su
/// ventana, un solo aviso con las peticiones que sigan pendientes.
async fn programar_aviso(estado: &Estado, ventana: Duration) {
    let abre = estado.lock().await.peticiones_agentes.rafaga_avisos.abrir();
    if !abre {
        return;
    }
    let estado = estado.clone();
    tokio::spawn(async move {
        tokio::time::sleep(ventana).await;
        disparar_aviso(&estado).await;
    });
}

/// Lo que sale en un aviso, según dónde corra el servidor.
enum Aviso {
    /// El aviso del escritorio: el texto y el `PATH` donde buscar la herramienta.
    Escritorio(String, Option<std::ffi::OsString>),
    /// Android (Termux): un aviso por petición pendiente de la ráfaga, con su id
    /// de petición, su agente y su host.
    Termux(
        Arc<super::android::TermuxServidor>,
        Vec<(u64, String, String)>,
    ),
}

/// Cierra la ráfaga y, si la política y las ventanas lo piden, lanza el aviso del
/// escritorio con solo el agente y el host (T140). En Termux, los avisos de la
/// Fase 17 (`termux-notification`), uno por petición.
async fn disparar_aviso(estado: &Estado) {
    let aviso = {
        let mut estado_bloqueado = estado.lock().await;
        estado_bloqueado.peticiones_agentes.rafaga_avisos.cerrar();
        let mut pendientes: Vec<(u64, String, String)> = Vec::new();
        for viva in estado_bloqueado.peticiones_agentes.vivas.values_mut() {
            if viva.visible && viva.estado == EstadoPeticion::Pendiente && !viva.avisada {
                viva.avisada = true;
                pendientes.push((viva.id, viva.identidad.nombre.clone(), viva.host.clone()));
            }
        }
        if !avisos::debe_avisar(
            estado_bloqueado.config.agentes.aviso_escritorio,
            estado_bloqueado.clientes.len(),
        ) {
            return;
        }
        if let Some(termux) = estado_bloqueado.termux.clone() {
            if pendientes.is_empty() || !termux.avisos_activos(&estado_bloqueado.config) {
                return;
            }
            Aviso::Termux(termux, pendientes)
        } else {
            let datos: Vec<(String, String)> = pendientes
                .into_iter()
                .map(|(_, agente, host)| (agente, host))
                .collect();
            let Some(texto) = avisos::texto_de_rafaga(&datos) else {
                return;
            };
            Aviso::Escritorio(texto, avisos::path_de(&estado_bloqueado.rutas))
        }
    };
    match aviso {
        Aviso::Escritorio(texto, path) => {
            avisos::avisar(&texto, path.as_deref(), avisos::PLAZO_ORDEN).await;
        }
        Aviso::Termux(termux, pendientes) => publicar_en_termux(estado, &termux, pendientes).await,
    }
}

/// El id del aviso de Android de una petición: `magi-agente-<n>`, con `n` el
/// número de la petición dentro de su rango (2^50).
fn id_de_aviso_termux(peticion: u64) -> String {
    format!(
        "magi-agente-{}",
        peticion.saturating_sub(puerta::PRIMERA_PETICION)
    )
}

/// Los argumentos de `termux-notification` de una petición: solo el agente y el
/// host, con el formato de los avisos de la Fase 17.
fn argumentos_aviso_termux(peticion: u64, agente: &str, host: &str) -> Vec<String> {
    let agente = avisos::sanear(agente);
    crate::termux::avisos::argumentos_con_texto(
        &id_de_aviso_termux(peticion),
        &format!("{agente} pide aprobación"),
        &crate::termux::avisos::texto(host),
    )
}

/// Publica un aviso de Android por cada petición que sigue pendiente. El id se
/// anota antes de la orden (así la retirada de una petición que se resuelve
/// mientras tanto no se pierde) y la orden va con el plazo de Termux:API; si
/// Termux:API se apaga, no se lanza ninguna más.
async fn publicar_en_termux(
    estado: &Estado,
    termux: &Arc<super::android::TermuxServidor>,
    pendientes: Vec<(u64, String, String)>,
) {
    let cerrojo = estado
        .lock()
        .await
        .peticiones_agentes
        .cerrojo_termux
        .clone();
    let _turno = cerrojo.lock().await;
    for (peticion, agente, host) in pendientes {
        if termux.ordenes.api().apagada() || termux.terminando() {
            break;
        }
        let aviso = id_de_aviso_termux(peticion);
        {
            let mut estado_bloqueado = estado.lock().await;
            let sigue = estado_bloqueado
                .peticiones_agentes
                .vivas
                .get(&peticion)
                .is_some_and(|viva| viva.estado == EstadoPeticion::Pendiente);
            if !sigue {
                continue;
            }
            estado_bloqueado
                .peticiones_agentes
                .avisos_termux
                .insert(peticion, aviso.clone());
        }
        let argumentos = argumentos_aviso_termux(peticion, &agente, &host);
        let (resultado, apagada_ahora) = termux
            .ordenes
            .ejecutar_async_avisando(argumentos, None)
            .await;
        if apagada_ahora {
            warn!(
                "Termux:API no responde en el servidor: sin avisos de Android hasta que reinicie"
            );
            termux
                .barra
                .decir(crate::termux::estado::AvisoServidor::ApiApagada);
        }
        match resultado {
            Ok(_) => debug!("aviso de Android de una petición de agente publicado"),
            // Pudo publicarse antes de vencer el plazo: el id se queda anotado.
            Err(crate::termux::ordenes::FalloOrden::SinRespuesta) => {}
            // Lo demás dice que no se publicó nada.
            Err(_) => {
                estado
                    .lock()
                    .await
                    .peticiones_agentes
                    .avisos_termux
                    .remove(&peticion);
            }
        }
    }
}

/// Retira los avisos de Android de las peticiones que ya se resolvieron.
async fn retirar_avisos_resueltos(estado: &Estado) {
    let (termux, cerrojo) = {
        let estado_bloqueado = estado.lock().await;
        let Some(termux) = estado_bloqueado.termux.clone() else {
            return;
        };
        (
            termux,
            estado_bloqueado.peticiones_agentes.cerrojo_termux.clone(),
        )
    };
    // Detrás de la publicación que pudiera estar en marcha.
    let _turno = cerrojo.lock().await;
    loop {
        let lote: Vec<String> = {
            let mut estado_bloqueado = estado.lock().await;
            std::mem::take(&mut estado_bloqueado.peticiones_agentes.retirar_termux)
        };
        if lote.is_empty() {
            return;
        }
        for aviso in lote {
            // Sin Termux:API no se puede retirar nada: el aviso lo retirará el
            // usuario (no se persiste, a diferencia de los de las sesiones).
            if termux.ordenes.api().apagada() {
                continue;
            }
            let (_, apagada_ahora) = termux
                .ordenes
                .ejecutar_async_avisando(crate::termux::avisos::argumentos_retirar(&aviso), None)
                .await;
            if apagada_ahora {
                warn!("Termux:API no responde en el servidor: sin avisos de Android hasta que reinicie");
                termux
                    .barra
                    .decir(crate::termux::estado::AvisoServidor::ApiApagada);
            }
        }
    }
}

/// La tarea que retira los avisos de Android de las peticiones resueltas (se
/// lanza al arrancar el servidor de Termux).
pub async fn revisar_termux(estado: Estado) {
    let despertar = estado
        .lock()
        .await
        .peticiones_agentes
        .despertar_termux
        .clone();
    loop {
        despertar.notified().await;
        retirar_avisos_resueltos(&estado).await;
    }
}

/// Al terminar el servidor: retira los avisos que quedan (las peticiones se
/// cancelaron en `apagar`), con el plazo de la orden de Termux:API por cada una.
pub(super) async fn retirar_avisos_al_apagar(estado: &Estado) {
    let plazo = estado.lock().await.config.termux.api_plazo() + Duration::from_secs(3);
    if tokio::time::timeout(plazo, retirar_avisos_resueltos(estado))
        .await
        .is_err()
    {
        warn!("no se retiraron a tiempo los avisos de Android de las peticiones de agente");
    }
}

/// Una petición que pide aprobación, cambia algo o es un snippet: la prepara en
/// el host y, con un solo esqueleto (diseño del Sprint 2, §2), la deja
/// pendiente de la persona o, con vía libre, la ejecuta ya (o la deja pendiente
/// del permiso de sudo del host); después espera el tramo.
///
/// Con vía libre, antes de preparar, el host tiene que estar preparado y abierto
/// (`puerta_libre::asegurar_host`): un host sin preparar se prepara aquí (sin
/// respuesta, la petición falla: **nunca corre una orden libre sin conocer su
/// bloqueo**), y uno en rojo sin aceptar (suspendido) manda la petición por el
/// camino *con aprobación*, como si su modo fuera ese.
pub(super) async fn tramitar_con_aprobacion(entrada: Entrada<'_>) -> MensajePuertaServidor {
    let (estado, datos, puerta_id, token, id) = (
        entrada.estado,
        entrada.datos,
        entrada.puerta_id,
        entrada.token,
        entrada.id,
    );
    let Some(host) = entrada.admision.host.clone() else {
        return error_con_id(id, &invalida("Petición sin host."));
    };

    // 1. Sitio entre las pendientes y un hueco para preparar (que toca el host).
    let limite = datos.config.simultaneas_efectivo();
    let (reserva, hueco, cortes) = {
        let mut estado_bloqueado = estado.lock().await;
        if estado_bloqueado.apagando {
            return error_con_id(id, &apagando_error());
        }
        if estado_bloqueado
            .peticiones_agentes
            .pendientes_de(datos.clave)
            >= MAX_PENDIENTES_POR_CLAVE
        {
            return error_con_id(
                id,
                &ocupado(format!(
                    "Ya tienes {MAX_PENDIENTES_POR_CLAVE} peticiones esperando la aprobación de \
                     la persona (el máximo). Espera a que resuelva alguna o cancela las que ya no \
                     necesites."
                )),
            );
        }
        let hueco = match reservar_hueco(&estado_bloqueado, puerta_id, limite) {
            PideHueco::Concedido(hueco) => hueco,
            PideHueco::Lleno(limite) => {
                return error_con_id(
                    id,
                    &ocupado(format!(
                        "Ya tienes {limite} operaciones en marcha (el máximo a la vez). Espera a \
                         que termine alguna y repite."
                    )),
                );
            }
            PideHueco::SinConexion => return error_con_id(id, &conexion_cerrada_error()),
        };
        let reserva = estado_bloqueado.peticiones_agentes.reservar(datos.clave);
        // La cuenta de cortes es la de cuando empezó la llamada, no la de ahora:
        // una `X` que llegó mientras se leía y evaluaba también la corta.
        (reserva, hueco, datos.vigilia.al_empezar())
    };

    // 2. Con vía libre, el host preparado y abierto, o la petición por el camino
    // con aprobación si está suspendido.
    let mut peticion = entrada.peticion.clone();
    let mut modo = entrada.admision.modo.unwrap_or(ModoAgente::Mirar);
    let mut via = None;
    if let Some(libre) = entrada.admision.libre.filter(|_| modo == ModoAgente::Libre) {
        let destino = DestinoLibre {
            host: host.clone(),
            hosts: peticion.hosts.clone(),
            solicitante: Some(puerta_id),
        };
        let acceso = tokio::select! {
            () = token.cancelled() => return error_con_id(id, &conexion_cerrada_error()),
            () = datos.vigilia.corte() => return error_con_id(id, &cortada_error()),
            hecho = tokio::time::timeout(
                restante_del_tramo(entrada.tramo, entrada.inicio),
                puerta_libre::asegurar_host(estado, libre.modo_id, &destino),
            ) => hecho,
        };
        match acceso {
            Ok(Ok(Acceso::Abierta { bloqueo })) => {
                via = Some(ViaAbierta {
                    libre,
                    bloqueo,
                    destino,
                });
            }
            // Un rojo sin aceptar (D516): como en un host con la vía libre
            // suspendida, *con aprobación* (también para los sensibles, que solo
            // toca lo aprobado, y para lo que delibera).
            Ok(Ok(Acceso::Suspendida { .. })) => {
                modo = ModoAgente::ConAprobacion;
                peticion.modo = modo;
                peticion.sensibles =
                    modos::sensibles_permitidos(modo, entrada.admision.herramienta, true);
            }
            Ok(Err(error)) => return fallo_previo(&entrada, error).await,
            Err(_) => {
                return fallo_previo(
                    &entrada,
                    ErrorPuerta::nuevo(
                        CodigoError::PlazoAgotado,
                        "MAGI no terminó de preparar la vía libre en el host a tiempo. Vuelve a \
                         intentarlo en un momento.",
                    ),
                )
                .await;
            }
        }
    }

    // 3. Lo que se hará, ya validado.
    let solicitud = match solicitud_de(entrada.mensaje, entrada.admision) {
        Ok(solicitud) => solicitud,
        Err(error) => return fallo_previo(&entrada, error).await,
    };

    // 4. Preparar: mirar el host y fijar el plan, en el tramo (con vía libre, en
    // lo que quede de él tras preparar el host: ninguna llamada pasa de 50 s).
    let plazo_preparar = if via.is_some() {
        restante_del_tramo(entrada.tramo, entrada.inicio)
    } else {
        entrada.tramo
    };
    let mut preparada = tokio::select! {
        () = token.cancelled() => return error_con_id(id, &conexion_cerrada_error()),
        () = datos.vigilia.corte() => return error_con_id(id, &cortada_error()),
        hecho = tokio::time::timeout(
            plazo_preparar,
            puerta_acciones::preparar(estado, &peticion, &solicitud),
        ) => match hecho {
            Ok(Ok(preparada)) => preparada,
            Ok(Err(error)) => return fallo_previo(&entrada, error).await,
            Err(_) => {
                return fallo_previo(&entrada, ErrorPuerta::nuevo(
                    CodigoError::PlazoAgotado,
                    format!(
                        "MAGI no terminó de preparar la petición en {} s. Vuelve a intentarlo.",
                        entrada.tramo.as_secs().max(1)
                    ),
                )).await;
            }
        },
    };
    let gancho = gancho_de(&datos.rutas);
    if let Some(forzado) = gancho.and_then(|gancho| gancho.sudo) {
        preparada.sudo = forzado;
        preparada.detalle.sudo = forzado;
    }
    let comun = Comun {
        entrada: &entrada,
        id_peticion: puerta::nueva_peticion_id(),
        host,
        modo,
        peticion,
        gancho,
        reserva,
        cortes,
    };

    // 5. Con vía libre: ya, o pendiente del permiso de sudo del host. Nada
    // delibera (D515).
    if let Some(via) = via {
        return tramitar_libre(comun, via, preparada, hueco).await;
    }
    drop(hueco);

    // 6. Pendiente de la persona (*con aprobación*: lo decide el modo, no la
    // herramienta, D510), con su plan de deliberación si hace falta.
    let verificaciones = hay_verificaciones(estado, comun.host.id).await;
    let delibera = (preparada.deliberacion.is_some() || verificaciones).then(|| {
        plan_de_deliberacion(
            &datos.identidad.nombre,
            comun.id_peticion,
            preparada.herramienta,
            &preparada.resumen,
            &comun.host,
            &preparada.plan,
        )
    });
    dejar_pendiente(comun, preparada, delibera, None).await
}

/// Lo que comparten las dos salidas de [`tramitar_con_aprobacion`] (pendiente o,
/// con vía libre, en curso).
struct Comun<'a, 'b> {
    entrada: &'a Entrada<'b>,
    /// El número de la petición (el que lleva la acción de su deliberación).
    id_peticion: u64,
    host: Host,
    /// El modo con el que va: el de la evaluación o, si la vía libre del host
    /// resultó suspendida al prepararlo, *con aprobación*.
    modo: ModoAgente,
    peticion: PeticionRemota,
    gancho: Option<GanchoPruebas>,
    reserva: ReservaPendiente,
    cortes: u64,
}

/// La vía libre abierta en el host de una petición: su modo y su host, el
/// bloqueo con el que se preparó y a quién va lo que hace por su cuenta.
struct ViaAbierta {
    libre: RefLibre,
    bloqueo: Bloqueo,
    destino: DestinoLibre,
}

/// Con vía libre (diseño del Sprint 2, §2): fija el bloqueo de sudo del host en
/// el plan (T33) y, si la petición no va con sudo, la ejecuta ya (aprobación
/// `libre`). Con sudo, según el permiso de sudo del host: con «hasta que acabe la
/// ventana», `preparar_sudo` en línea (compara el arranque antes de mandar la
/// contraseña guardada) y en curso con sudo `si_ventana`, o pendiente con el
/// aviso si el arranque cambió; con «pide permiso», pendiente con `sudo_libre`.
async fn tramitar_libre(
    mut comun: Comun<'_, '_>,
    via: ViaAbierta,
    mut preparada: PeticionPreparada,
    hueco: Hueco,
) -> MensajePuertaServidor {
    let entrada = comun.entrada;
    let (estado, datos, token, id) = (entrada.estado, entrada.datos, entrada.token, entrada.id);
    let usa_sudo = preparada.usa_sudo();
    // El permiso de sudo del host, mirado ahora (la preparación tardó).
    let permitido = usa_sudo
        && estado
            .lock()
            .await
            .libres_agentes
            .vista()
            .sudo_permitido(comun.host.id);
    let mut ruta = ruta_libre(usa_sudo, permitido);
    // Lo que correría ya, sin nadie que lo apruebe, en un host que ha ganado
    // verificaciones previas mientras se preparaba: va *con aprobación* y por la
    // deliberación MAGI, como una petición nueva (hallazgo 30; la vía libre no
    // entra en esos hosts).
    if ruta == RutaLibre::Ya {
        ruta = tras_las_verificaciones(ruta, hay_verificaciones(estado, comun.host.id).await);
    }
    if ruta == RutaLibre::ConVerificaciones {
        drop(hueco);
        comun.modo = ModoAgente::ConAprobacion;
        let delibera = Some(plan_de_deliberacion(
            &datos.identidad.nombre,
            comun.id_peticion,
            preparada.herramienta,
            &preparada.resumen,
            &comun.host,
            &preparada.plan,
        ));
        return dejar_pendiente(comun, preparada, delibera, None).await;
    }
    preparada.fijar_bloqueo(via.bloqueo);
    if let PlanPeticion::Snippet(plan) = &preparada.plan {
        if let Err(error) = puerta_servicio::comprobar_snippet_libre(plan) {
            return fallo_previo(entrada, error).await;
        }
    }
    let pase = match ruta {
        RutaLibre::Ya | RutaLibre::ConVerificaciones => None,
        RutaLibre::ConPermiso => {
            let peticion_sudo = PeticionSudo {
                necesidad: preparada.sudo,
                clave_nueva: None,
                visto: None,
                hasta_fin: false,
                // Lo que corre por la vía libre en el host termina antes de que
                // salga la contraseña; si tarda más, `ocupado` (el agente lo
                // vuelve a pedir) y no sale nada.
                espera: puerta_libre::PLAZO_CERROJO_SUDO
                    .min(restante_del_tramo(entrada.tramo, entrada.inicio)),
            };
            let dado = tokio::select! {
                () = token.cancelled() => return error_con_id(id, &conexion_cerrada_error()),
                () = datos.vigilia.corte() => return error_con_id(id, &cortada_error()),
                hecho = tokio::time::timeout(
                    restante_del_tramo(entrada.tramo, entrada.inicio),
                    puerta_libre::preparar_sudo(estado, via.libre, &via.destino, peticion_sudo),
                ) => hecho,
            };
            match dado {
                Ok(Ok(pase)) => Some(pase),
                // El arranque cambió desde la foto de antes: la contraseña no sale y la
                // persona decide con los cambios a la vista (§7.6).
                Ok(Err(SinPase::Arranque(cambio))) => {
                    drop(hueco);
                    return dejar_pendiente_libre(comun, via.libre, preparada, Some(cambio)).await;
                }
                // La contraseña guardada ya no vale (o no la hay: el permiso se dio
                // sin ella y ahora sudo la pide): la da la persona.
                Ok(Err(SinPase::Error(error))) if falta_la_clave(&error) => {
                    drop(hueco);
                    return dejar_pendiente_libre(comun, via.libre, preparada, None).await;
                }
                Ok(Err(SinPase::Error(error))) => return fallo_previo(entrada, error).await,
                Err(_) => {
                    return fallo_previo(
                        entrada,
                        ErrorPuerta::nuevo(
                            CodigoError::PlazoAgotado,
                            "MAGI no terminó de comprobar el host antes de usar sudo a tiempo. \
                             Vuelve a intentarlo en un momento.",
                        ),
                    )
                    .await;
                }
            }
        }
        RutaLibre::PidePermiso => {
            drop(hueco);
            return dejar_pendiente_libre(comun, via.libre, preparada, None).await;
        }
    };

    // En curso ya, con la aprobación `libre`.
    let Comun {
        entrada,
        id_peticion,
        host,
        modo,
        peticion,
        gancho,
        reserva,
        cortes,
    } = comun;
    let plan = preparada.plan.clone();
    let lanzada = Arc::new(AtomicBool::new(false));
    let nueva = NuevaViva {
        id: id_peticion,
        id_llamada: id,
        clave: datos.clave,
        identidad: datos.identidad.clone(),
        puerta_id: entrada.puerta_id,
        host,
        herramienta: preparada.herramienta,
        modo,
        libre: Some(via.libre),
        sudo_libre: false,
        arranque: None,
        sudo_registro: Some(pase.as_ref().map_or(SudoRegistro::No, PaseSudo::registro)),
        lanzada: lanzada.clone(),
        mensaje: aligerar(entrada.mensaje),
        hash_clave: datos.hash_clave.clone(),
        resumen: linea_visible(&preparada.resumen, MAX_RESUMEN_LISTA),
        objetivo_registro: prefijo_de(&preparada.resumen, MIRADO_REGISTRO_BYTES).to_string(),
        preparada: Some(preparada),
        delibera: None,
        estado: EstadoPeticion::EnCurso,
        visible: false,
        aprobacion: "libre",
        caduca_en: Duration::from_secs(60 * 60),
    };
    let insertada = insertar_viva(&mut *estado.lock().await, nueva, cortes);
    drop(reserva);
    let cancelar = match insertada {
        Ok(cancelar) => cancelar,
        Err(error) => return error_con_id(id, &error),
    };
    let estado_tarea = estado.clone();
    let cancelar_tarea = cancelar.clone();
    let lanzamiento = Lanzamiento {
        clave: datos.clave,
        hash_clave: datos.hash_clave.clone(),
        llavero: false,
    };
    let trabajo: Trabajo = Box::pin(async move {
        trabajo_libre(
            &estado_tarea,
            TrabajoLibre {
                remota: peticion,
                plan,
                pase,
                libre: via.libre,
                destino: via.destino,
                lanzada,
            },
            &cancelar_tarea,
            gancho,
            lanzamiento,
        )
        .await
    });
    lanzar(estado, id_peticion, trabajo, cancelar, Some(hueco));
    esperar(
        estado,
        Espera {
            clave: datos.clave,
            hash_clave: &datos.hash_clave,
            token,
            id_llamada: id,
            peticion: id_peticion,
            tramo: restante_del_tramo(entrada.tramo, entrada.inicio),
            cubierta_al_entrar: false,
        },
    )
    .await
}

/// ¿Falló el permiso de sudo guardado de la vía libre por la contraseña? sudo la
/// rechazó (y ya se olvidó), o hace falta una y el permiso se dio sin ella
/// (`necesita_sudo`): la petición queda pendiente para que la dé la persona, en
/// vez de fallar cada vez que el agente la repite.
fn falta_la_clave(error: &ErrorPuerta) -> bool {
    error.causa == Some(CausaError::ClaveRechazada) || error.codigo == CodigoError::NecesitaSudo
}

/// Qué hace la vía libre con una petición ya preparada (diseño del Sprint 2, §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RutaLibre {
    /// Sin sudo: en curso ya, con la aprobación `libre` (y el bloqueo de sudo
    /// del host en lo que corre una orden o un snippet).
    Ya,
    /// Con sudo y el permiso «hasta que acabe la ventana»: `preparar_sudo` en
    /// línea y en curso, salvo que el arranque haya cambiado.
    ConPermiso,
    /// Con sudo y el permiso en «pide permiso»: pendiente con `sudo_libre`.
    PidePermiso,
    /// Correría ya, pero el host ganó verificaciones previas mientras se
    /// preparaba: *con aprobación* y por la deliberación MAGI (hallazgo 30).
    ConVerificaciones,
}

/// La ruta de una petición por la vía libre: lo que va con sudo por MAGI pide el
/// permiso de sudo del host, aunque haya NOPASSWD (§7.6); lo demás corre ya.
/// Nada delibera.
const fn ruta_libre(usa_sudo: bool, sudo_permitido: bool) -> RutaLibre {
    match (usa_sudo, sudo_permitido) {
        (false, _) => RutaLibre::Ya,
        (true, true) => RutaLibre::ConPermiso,
        (true, false) => RutaLibre::PidePermiso,
    }
}

/// Lo que corre ya, sin aprobación, no corre en un host con verificaciones
/// previas (las ganó después de evaluar la petición): va con aprobación y
/// deliberación. Lo demás ya pasa por la persona (y `dejar_pendiente_libre`
/// mira las verificaciones).
const fn tras_las_verificaciones(ruta: RutaLibre, verificaciones: bool) -> RutaLibre {
    match ruta {
        RutaLibre::Ya if verificaciones => RutaLibre::ConVerificaciones,
        otra => otra,
    }
}

/// Con vía libre, una petición con sudo sin el permiso del host (o con el
/// arranque cambiado): pendiente con `sudo_libre`, visible y con el modo libre.
/// Solo delibera si el host tiene ahora verificaciones previas (no entra en la
/// vía libre, pero pudo ganarlas mientras se preparaba).
async fn dejar_pendiente_libre(
    comun: Comun<'_, '_>,
    libre: RefLibre,
    preparada: PeticionPreparada,
    arranque: Option<ArranqueCambiado>,
) -> MensajePuertaServidor {
    let entrada = comun.entrada;
    let verificaciones = hay_verificaciones(entrada.estado, comun.host.id).await;
    let delibera = verificaciones.then(|| {
        plan_de_deliberacion(
            &entrada.datos.identidad.nombre,
            comun.id_peticion,
            preparada.herramienta,
            &preparada.resumen,
            &comun.host,
            &preparada.plan,
        )
    });
    dejar_pendiente(comun, preparada, delibera, Some((libre, arranque))).await
}

/// Deja la petición pendiente de la persona (visible, con su caducidad y su
/// aviso del escritorio) y espera lo que quede del tramo. Con `libre`, pide el
/// permiso de sudo de la vía libre del host (`sudo_libre`), quizá con el aviso
/// del arranque.
async fn dejar_pendiente(
    comun: Comun<'_, '_>,
    preparada: PeticionPreparada,
    delibera: Option<PlanDeliberacionAgente>,
    libre: Option<(RefLibre, Option<ArranqueCambiado>)>,
) -> MensajePuertaServidor {
    let Comun {
        entrada,
        id_peticion,
        host,
        modo,
        gancho,
        reserva,
        cortes,
        ..
    } = comun;
    let (estado, datos, token, id) = (entrada.estado, entrada.datos, entrada.token, entrada.id);
    let caduca_en = gancho
        .filter(|gancho| !gancho.caducidad.is_zero())
        .map_or_else(
            || datos.config.espera_aprobacion_efectiva(),
            |gancho| gancho.caducidad,
        );
    let ventana_avisos = gancho
        .filter(|gancho| !gancho.ventana_avisos.is_zero())
        .map_or(avisos::VENTANA_RAFAGA, |gancho| gancho.ventana_avisos);
    let (libre, arranque) = libre.map_or((None, None), |(libre, arranque)| (Some(libre), arranque));
    let nueva = NuevaViva {
        id: id_peticion,
        id_llamada: id,
        clave: datos.clave,
        identidad: datos.identidad.clone(),
        puerta_id: entrada.puerta_id,
        host,
        herramienta: preparada.herramienta,
        modo,
        sudo_libre: libre.is_some(),
        libre,
        arranque,
        sudo_registro: None,
        lanzada: Arc::new(AtomicBool::new(false)),
        mensaje: aligerar(entrada.mensaje),
        hash_clave: datos.hash_clave.clone(),
        resumen: linea_visible(&preparada.resumen, MAX_RESUMEN_LISTA),
        objetivo_registro: prefijo_de(&preparada.resumen, MIRADO_REGISTRO_BYTES).to_string(),
        preparada: Some(preparada),
        delibera,
        estado: EstadoPeticion::Pendiente,
        visible: true,
        aprobacion: "pendiente",
        caduca_en,
    };
    let insertada = insertar_viva(&mut *estado.lock().await, nueva, cortes);
    drop(reserva);
    if let Err(error) = insertada {
        return error_con_id(id, &error);
    }
    programar_caducidad(estado, id_peticion);
    programar_aviso(estado, ventana_avisos).await;
    esperar(
        estado,
        Espera {
            clave: datos.clave,
            hash_clave: &datos.hash_clave,
            token,
            id_llamada: id,
            peticion: id_peticion,
            tramo: restante_del_tramo(entrada.tramo, entrada.inicio),
            cubierta_al_entrar: false,
        },
    )
    .await
}

/// Lo que lleva el trabajo de una petición por la vía libre.
struct TrabajoLibre {
    remota: PeticionRemota,
    plan: PlanPeticion,
    /// El permiso de sudo (con la contraseña si hace falta), si va con sudo.
    pase: Option<PaseSudo>,
    libre: RefLibre,
    destino: DestinoLibre,
    /// La marca de «se lanzó en el host» de su petición viva.
    lanzada: Arc<AtomicBool>,
}

/// El trabajo de una petición por la vía libre: antes de nada,
/// `puerta_libre::antes_de_actuar` (la vía sigue viva y la foto de antes, una vez
/// por host); después, el plan, con la contraseña del pase si la lleva (sale de
/// él solo aquí y se suelta al terminar). Lo que dice el host del fallo se le
/// cuenta a la vía libre: la contraseña que sudo rechaza se olvida si venía del
/// permiso «hasta que acabe la ventana» (`clave_rechazada`), y el bloqueo que ya
/// no está deja el host sin preparar (`bloqueo_perdido`).
async fn trabajo_libre(
    estado: &Estado,
    trabajo: TrabajoLibre,
    cancelar: &CancellationToken,
    gancho: Option<GanchoPruebas>,
    lanzamiento: Lanzamiento,
) -> Result<RespuestaHerramienta, ErrorPuerta> {
    let TrabajoLibre {
        remota,
        plan,
        pase,
        libre,
        destino,
        lanzada,
    } = trabajo;
    // El cerrojo de sudo del host: el pase con contraseña lo trae de escritura;
    // si no, de lectura, hasta que acabe (hallazgo 16). Así nada libre cambia el
    // arranque entre la comparación y la contraseña de otra petición.
    let _turno = if pase.as_ref().is_some_and(PaseSudo::con_cerrojo) {
        None
    } else {
        Some(puerta_libre::turno_libre(estado, libre.host_id, &destino.host.nombre).await?)
    };
    puerta_libre::antes_de_actuar(estado, libre, &destino).await?;
    lanzada.store(true, Ordering::SeqCst);
    let ventana = pase.as_ref().is_some_and(PaseSudo::ventana);
    let clave = pase.as_ref().and_then(PaseSudo::clave).cloned();
    let resultado =
        ejecutar_plan(estado, &remota, &plan, clave, cancelar, gancho, lanzamiento).await;
    if let Err(error) = &resultado {
        contar_fallo_a_la_via(estado, libre.host_id, error, ventana).await;
    }
    // El pase (y su cerrojo) se suelta ya contado el fallo: la siguiente que
    // lo tome ve la contraseña rechazada ya olvidada (hallazgo 22).
    drop(pase);
    resultado
}

/// Lo que la vía libre tiene que saber de un fallo (por su causa, que nunca
/// llega al agente): la contraseña guardada que sudo rechazó (solo si venía del
/// permiso «hasta que acabe la ventana») o el bloqueo de sudo que ya no está.
async fn contar_fallo_a_la_via(estado: &Estado, host_id: i64, error: &ErrorPuerta, ventana: bool) {
    match error.causa {
        Some(CausaError::ClaveRechazada) if ventana => {
            puerta_libre::clave_rechazada(&mut *estado.lock().await, host_id);
        }
        Some(CausaError::BloqueoPerdido) => {
            puerta_libre::bloqueo_perdido(&mut *estado.lock().await, host_id);
        }
        _ => {}
    }
}

/// Lo que queda del tramo de una llamada que empezó en `inicio`: la preparación
/// (conectar con el host, `sudo -n`, el diff…) ya gastó parte de él, y la espera
/// no puede ser otro tramo entero (el informe fija en 50 s lo que tarda una
/// llamada de la puerta, no 50 s más lo que tardó en prepararse).
fn restante_del_tramo(tramo: Duration, inicio: Instant) -> Duration {
    tramo.saturating_sub(inicio.elapsed())
}

/// `ejecutar` con una orden de lectura: corre en su propia tarea y la llamada
/// espera el tramo. Si termina antes, se contesta con el resultado; si no,
/// `Pendiente{en_curso}` y el agente sigue con `esperar`. No pide aprobación, así
/// que muere con la conexión del agente (a diferencia de lo aprobado).
pub(super) async fn ejecutar_lectura(
    entrada: Entrada<'_>,
    hueco: Hueco,
    trabajo: Trabajo,
) -> MensajePuertaServidor {
    let (estado, datos, id) = (entrada.estado, entrada.datos, entrada.id);
    let Some(host) = entrada.admision.host.clone() else {
        return error_con_id(id, &invalida("Petición sin host."));
    };
    let objetivo = objetivo_de(entrada.mensaje, entrada.admision.ruta.as_deref());
    let id_peticion = puerta::nueva_peticion_id();
    let nueva = NuevaViva {
        id: id_peticion,
        id_llamada: id,
        clave: datos.clave,
        identidad: datos.identidad.clone(),
        puerta_id: entrada.puerta_id,
        host,
        herramienta: "ejecutar",
        modo: entrada.admision.modo.unwrap_or(ModoAgente::Mirar),
        // Con vía libre, la lectura cuenta para su resumen («solo lectura»).
        libre: entrada
            .admision
            .libre
            .filter(|_| entrada.admision.modo == Some(ModoAgente::Libre)),
        sudo_libre: false,
        arranque: None,
        sudo_registro: None,
        // Una orden de lectura corre en cuanto se lanza.
        lanzada: Arc::new(AtomicBool::new(true)),
        mensaje: aligerar(entrada.mensaje),
        hash_clave: datos.hash_clave.clone(),
        preparada: None,
        delibera: None,
        resumen: linea_visible(&objetivo, MAX_RESUMEN_LISTA),
        objetivo_registro: objetivo,
        estado: EstadoPeticion::EnCurso,
        visible: false,
        aprobacion: "no_hace_falta",
        caduca_en: Duration::from_secs(60 * 60),
    };
    let insertada = {
        let mut estado_bloqueado = estado.lock().await;
        insertar_viva(&mut estado_bloqueado, nueva, datos.vigilia.al_empezar())
    };
    let cancelar = match insertada {
        Ok(cancelar) => cancelar,
        Err(error) => return error_con_id(id, &error),
    };
    lanzar(estado, id_peticion, trabajo, cancelar, Some(hueco));
    esperar(
        estado,
        Espera {
            clave: datos.clave,
            hash_clave: &datos.hash_clave,
            token: entrada.token,
            id_llamada: id,
            peticion: id_peticion,
            tramo: restante_del_tramo(entrada.tramo, entrada.inicio),
            cubierta_al_entrar: false,
        },
    )
    .await
}

// ---------------------------------------------- conexión, apagado y corte

/// Se cerró la conexión de un agente a la puerta (con el estado bloqueado).
///
/// - Con `magi mcp` (que mantiene su conexión mientras vive el agente): sus
///   pendientes pasan a canceladas y lo que corre sin haber pedido aprobación se
///   cancela. Lo aprobado que ya corre termina con su plazo.
/// - Con `magi agente` (la línea de órdenes), cada invocación es una conexión:
///   `ejecutar` sale con 75 y la petición se sigue con `magi agente esperar` o
///   `cancelar` desde otro proceso, con la misma clave (D502). Lo que el agente
///   ya conoce (le llegó su `Pendiente`: [`Viva::conocida`]) no se cancela: las
///   pendientes esperan a que las resuelva la persona o caduquen, lo que corre
///   (también las órdenes de lectura largas) sigue hasta su final, y su
///   resultado se guarda como cualquier otro y mantiene vivo al servidor hasta
///   que alguien lo recoja (10 min como mucho). Lo que no conoce (el proceso
///   murió antes de su respuesta: Ctrl+C, el plazo de la herramienta de su
///   anfitrión) se trata como con `magi mcp`: nadie podría seguirlo, y una
///   pendiente así sería aprobable sin que el agente supiera su número.
pub(super) fn conexion_cerrada(
    estado: &mut EstadoServidor,
    puerta_id: u32,
    cliente: ClientePuerta,
) {
    if cliente == ClientePuerta::Cli {
        for viva in estado
            .peticiones_agentes
            .vivas
            .values_mut()
            .filter(|viva| viva.puerta_id == puerta_id && viva.conocida)
        {
            viva.huerfana = true;
        }
    }
    let afectadas: Vec<(u64, EstadoPeticion, bool)> = estado
        .peticiones_agentes
        .vivas
        .values()
        .filter(|viva| {
            viva.puerta_id == puerta_id && (cliente == ClientePuerta::Mcp || !viva.conocida)
        })
        .map(|viva| (viva.id, viva.estado, viva.aprobada))
        .collect();
    for (id, situacion, aprobada) in afectadas {
        match (situacion, aprobada) {
            (EstadoPeticion::Pendiente, _) => {
                terminar(estado, id, Desenlace::Cancelada);
            }
            (EstadoPeticion::EnCurso, false) => {
                if let Some(viva) = estado.peticiones_agentes.vivas.get(&id) {
                    viva.cancelar.cancel();
                }
            }
            _ => {}
        }
    }
}

/// La conexión `puerta_id` va a recibir el número de la petición `peticion` en
/// una respuesta (`Pendiente` o `Resultado`): desde ahora el agente la conoce y,
/// si la pidió esa conexión, sobrevive a su cierre (D502). La puerta lo marca
/// **antes** de encolar la respuesta: marcado después, un cierre entre medias
/// cancelaría una petición cuyo número ya va camino del agente (lo contrario, que
/// el proceso muera justo entre la marca y la escritura, deja una huérfana, como
/// antes). Con el estado bloqueado; nada si la conexión ya se cerró.
pub(super) fn marcar_conocida(estado: &mut EstadoServidor, puerta_id: u32, peticion: u64) {
    if !estado.puertas.contains_key(&puerta_id) {
        return;
    }
    if let Some(viva) = estado
        .peticiones_agentes
        .vivas
        .get_mut(&peticion)
        .filter(|viva| viva.puerta_id == puerta_id)
    {
        viva.conocida = true;
    }
}

/// El apagado del servidor (con el estado bloqueado): todo lo vivo se cancela y
/// se anota, antes de soltar la red.
pub(super) fn apagar(estado: &mut EstadoServidor) {
    let ids: Vec<u64> = estado.peticiones_agentes.vivas.keys().copied().collect();
    for id in ids {
        terminar(estado, id, Desenlace::Cancelada);
    }
}

impl Peticiones {
    /// ¿Guarda el servidor, todavía, algún resultado que alguna de esas claves
    /// puede pedir con `Esperar`? Cuenta lo terminado hace menos de 10 minutos
    /// (el tiempo que se guarda) de las claves dadas, que son las de las
    /// conexiones de la puerta que siguen vivas: el apagado por inactividad no
    /// los pierde mientras haya alguien que pueda preguntar por ellos. No poda
    /// nada: mira la hora de cada resultado.
    ///
    /// Y, sin mirar quién está conectado, los de la línea de órdenes que nadie ha
    /// recogido aún (D502): `magi agente` sale con 75 y la sigue otro proceso, así
    /// que entre las dos invocaciones puede no haber ninguna conexión abierta.
    #[must_use]
    pub(super) fn hay_guardadas_de(&self, claves: impl IntoIterator<Item = IdClave>) -> bool {
        let claves: Vec<IdClave> = claves.into_iter().collect();
        self.terminadas.iter().any(|terminada| {
            terminada.fin.elapsed() <= GUARDA_RESULTADO
                && (terminada.retiene || claves.contains(&terminada.clave))
        })
    }

    /// Los resultados de la línea de órdenes que nadie ha recogido aún (D502):
    /// mantienen vivo al servidor sin ninguna conexión abierta, así que son
    /// custodia suya y cuentan en `TrabajoServidor.agentes`. Sin ellos, un `magi`
    /// de otra versión vería un servidor «sin trabajo», lo sustituiría sin
    /// preguntar y el siguiente `magi agente esperar` no encontraría el resultado.
    #[must_use]
    pub fn retenidas(&self) -> u32 {
        let cuantas = self
            .terminadas
            .iter()
            .filter(|terminada| terminada.retiene && terminada.fin.elapsed() <= GUARDA_RESULTADO)
            .count();
        u32::try_from(cuantas).unwrap_or(u32::MAX)
    }
}

/// `CortarAgentes` (la `X`): las pendientes pasan a cortadas y lo que corre se
/// cancela con su token (se cierra su canal) y pasa a cortada. Devuelve cuántas
/// pendientes y cuántas en curso. No anota `agentes_cortados` (lo anota el
/// cliente), pero sí la fila `agente_accion` de cada petición cortada.
pub(super) fn cortar(estado: &mut EstadoServidor) -> (u32, u32) {
    estado.peticiones_agentes.cortes += 1;
    // Las llamadas en vuelo que no están en el registro se enteran del corte.
    let cortes = estado.peticiones_agentes.cortes;
    estado.peticiones_agentes.corte.0.send_replace(cortes);
    let todas: Vec<(u64, EstadoPeticion)> = estado
        .peticiones_agentes
        .vivas
        .values()
        .map(|viva| (viva.id, viva.estado))
        .collect();
    let (mut pendientes, mut en_curso) = (0, 0);
    for (id, situacion) in todas {
        if let Some(viva) = estado.peticiones_agentes.vivas.get(&id) {
            // Lo que corre se corta como si se cayera la red: el canal se cierra.
            viva.cancelar.cancel();
        }
        if terminar(estado, id, Desenlace::Cortada) {
            match situacion {
                EstadoPeticion::Pendiente => pendientes += 1,
                _ => en_curso += 1,
            }
        }
    }
    (pendientes, en_curso)
}

// ------------------------------------------------- detalle y salida (ventanas)

/// `PedirDetallePeticion`: la petición con todo lo que enseña el diálogo de
/// aprobación (la orden entera, el diff, la ruta, la unidad y la acción, el
/// host, el modo, las fechas, el sudo y el plan de deliberación). `None` si no
/// existe o no pasa por aprobación.
#[must_use]
pub(super) fn detalle(estado: &EstadoServidor, peticion: u64) -> Option<DetallePeticionAgente> {
    let viva = estado.peticiones_agentes.vivas.get(&peticion)?;
    let preparada = viva.preparada.as_ref()?;
    let mut detalle = preparada.detalle.clone();
    detalle.peticion = viva.id;
    detalle.agente = viva.identidad.nombre.clone();
    detalle.host_id = viva.host_id;
    detalle.host = viva.host.clone();
    detalle.herramienta = viva.herramienta.to_string();
    detalle.modo = viva.modo.como_texto().to_string();
    detalle.libre = viva.libre.is_some();
    detalle.sudo_libre = viva.sudo_libre;
    let ptrace = viva.ptrace_abierto || estado.libres_agentes.ptrace_abierto(viva.host_id);
    detalle.aviso_arranque = viva.aviso_arranque.clone();
    if ptrace {
        match detalle.aviso_arranque.as_mut() {
            Some(aviso) => aviso.ptrace_abierto = true,
            None => {
                detalle.aviso_arranque = Some(AvisoArranque {
                    ptrace_abierto: true,
                    ..AvisoArranque::default()
                })
            }
        }
    }
    detalle.creada_epoca = viva.creada_epoca;
    detalle.caduca_epoca = viva.caduca_epoca;
    detalle.sudo = preparada.sudo;
    detalle.plan = viva.delibera.clone();
    Some(acotar_detalle(detalle))
}

/// El detalle para la persona: lo que escribió el agente, sin caracteres que
/// muevan su terminal, y de un tamaño que quepa en un mensaje.
fn acotar_detalle(mut detalle: DetallePeticionAgente) -> DetallePeticionAgente {
    for texto in [
        &mut detalle.orden,
        &mut detalle.ruta,
        &mut detalle.ruta_real,
        &mut detalle.cabecera,
        &mut detalle.diff,
        &mut detalle.objetivo,
        &mut detalle.accion,
        &mut detalle.snippet,
        &mut detalle.comando,
    ]
    .into_iter()
    .flatten()
    {
        *texto = visible_para_persona(texto);
    }
    // Un mensaje no pasa de `LINEA_MAXIMA`: el JSON duplica los saltos de
    // línea y las comillas, así que se acota por lo codificado.
    for _ in 0..16 {
        let tamano = serde_json::to_string(&detalle).map_or(0, |texto| texto.len());
        if tamano <= MAX_DETALLE_BYTES {
            break;
        }
        for texto in [&mut detalle.diff, &mut detalle.orden, &mut detalle.comando]
            .into_iter()
            .flatten()
        {
            let nuevo = (texto.len() / 2).max(1024);
            acotar_bytes(texto, nuevo);
        }
    }
    detalle
}

/// `PedirSalidaAgente`: lo que vio el agente, de la actividad en memoria.
/// `(None, …)` si ya no está (pasó su hora, la desplazaron o aún corre).
pub(super) fn salida_vista(
    estado: &mut EstadoServidor,
    peticion: u64,
) -> (Option<String>, bool, u64) {
    estado.peticiones_agentes.podar();
    let Some(entrada) = estado
        .peticiones_agentes
        .actividad
        .iter()
        .find(|entrada| entrada.info.id == peticion)
    else {
        return (None, false, 0);
    };
    let mut texto = entrada.salida.texto().to_string();
    let mut truncado = entrada.salida.truncado;
    if texto.len() > MAX_SALIDA_VISTA_BYTES {
        let mut fin = MAX_SALIDA_VISTA_BYTES;
        while !texto.is_char_boundary(fin) {
            fin -= 1;
        }
        texto.truncate(fin);
        truncado = true;
    }
    (Some(texto), truncado, entrada.salida.tapados)
}

// ---------------------------------------------------------------- resolver

/// Lo que decide la persona sobre una petición.
pub(super) struct Resolucion {
    pub peticion: u64,
    pub decision: DecisionAgente,
    pub motivo: Option<String>,
    pub sudo: Option<Secreto>,
    pub deliberacion: Option<DeliberacionLanzada>,
    /// El permiso de sudo de una vía libre vale «hasta que acabe la ventana»
    /// (v12). Solo en una petición con `sudo_libre`: en otra, la resolución da
    /// `peticion_invalida` y la petición sigue pendiente (§7.11).
    pub sudo_hasta_fin: bool,
    /// El número del aviso del arranque que la persona tenía a la vista (v12):
    /// si la petición tiene un aviso y no es este, no se aprueba (hallazgo 31).
    pub aviso_n: Option<u32>,
}

fn resolucion(
    estado: EstadoPeticion,
    codigo: Option<CodigoError>,
    mensaje: Option<String>,
) -> ResolucionAgente {
    ResolucionAgente {
        estado,
        codigo,
        mensaje,
    }
}

/// Lo que se dice de una petición que ya resolvió otra ventana.
const YA_RESUELTA_EN_OTRA_VENTANA: &str = "ya resuelta en otra ventana";

/// La petición ya no está pendiente: la primera resolución ganó.
fn ya_resuelta(estado: EstadoPeticion) -> ResolucionAgente {
    resolucion(estado, None, Some(YA_RESUELTA_EN_OTRA_VENTANA.to_string()))
}

/// La petición sigue pendiente: no se aprobó por esto.
fn sigue_pendiente(mensaje: impl Into<String>) -> ResolucionAgente {
    resolucion(EstadoPeticion::Pendiente, None, Some(mensaje.into()))
}

/// Lo que se le dice a la persona cuando la evaluación de nuevo no vale.
fn mensaje_de_denegacion(codigo: CodigoError) -> &'static str {
    match codigo {
        CodigoError::SinPermiso => {
            "Ya no queda ningún modo vigente para los agentes: la petición no se ejecuta."
        }
        CodigoError::ClaveNoValida => "La clave de agentes se rehízo: la petición no se ejecuta.",
        CodigoError::HostNoDisponible => {
            "El host ya no está disponible para los agentes (borrado, con sin-agentes o sin \
             ningún modo que lo cubra): la petición no se ejecuta."
        }
        CodigoError::NivelInsuficiente => {
            "El modo de ese host ya no permite esta petición: la petición no se ejecuta."
        }
        CodigoError::RutaProtegida | CodigoError::FicheroSensible => {
            "El modo de ese host ya no permite esa ruta: la petición no se ejecuta."
        }
        _ => "La petición ya no pasa la evaluación de MAGI: no se ejecuta.",
    }
}

/// Lee y valida la deliberación de una petición de agente: la regla común
/// (`ejecuciones::validar_deliberacion`: aprobada o forzada con motivo, sin
/// usar) y que la acción, los hosts y el snippet sean **exactamente** los del
/// plan fijado de esta petición. Sin el mutex del estado: es E/S de SQLite.
async fn validar_deliberacion(
    estado: &Estado,
    lanzada: &DeliberacionLanzada,
    plan: &PlanDeliberacionAgente,
) -> Result<DeliberacionFijada, String> {
    let lanzada = lanzada.clone();
    let plan = plan.clone();
    leer_propia(estado, move |almacen| {
        let fijada = ejecuciones::validar_deliberacion(almacen, &lanzada);
        Ok(fijada.and_then(|fijada| {
            if fijada.registro.accion != plan.accion {
                return Err(format!(
                    "la deliberación #{} no autoriza esta petición",
                    lanzada.id
                ));
            }
            if fijada.registro.hosts != plan.hosts {
                return Err(format!(
                    "la deliberación #{} no es de este host",
                    lanzada.id
                ));
            }
            if fijada.registro.snippet_id != plan.snippet_id {
                return Err(format!(
                    "la deliberación #{} no es de este snippet",
                    lanzada.id
                ));
            }
            Ok(fijada)
        }))
    })
    .await
    .map_err(|_| "la validación de la deliberación no terminó".to_string())?
}

/// `ResolverPeticionAgente`: aprueba o rechaza una petición pendiente. `None` si
/// la petición ya no existe (ni pendiente ni guardada).
///
/// Una petición se resuelve **una sola vez** (T62): la resolución toma el
/// cerrojo de la petición y quien llega detrás espera, ve que ya no está
/// pendiente y contesta «ya resuelta en otra ventana». Mientras no se resuelve,
/// una aprobación que no puede seguir (falta la contraseña de sudo o la
/// deliberación, no cabe por `simultaneas`...) la deja pendiente y lo dice.
///
/// La fila de DELIBERACIONES que llega con la resolución **la cierra solo el
/// servidor** (D505): si la petición pasa a en curso, al terminar, con cómo
/// acabó (`terminar`); si no llega a ejecutarse (denegada al volver a
/// evaluarla, sigue pendiente, ya resuelta, caducada, cancelada, cortada o ya
/// inexistente), aquí mismo, como `cancelada`, antes de contestar. Siempre con
/// el cerrojo de la petición: si no se consigue en su plazo (otra ventana la
/// está resolviendo y puede estar usando esa misma deliberación), se contesta
/// «sigue pendiente» y la fila se cierra detrás, cuando el cerrojo quede libre
/// ([`cerrar_deliberacion_tras_el_cerrojo`]). La ventana ya no la cierra: si
/// pierde la conexión en «aprobando…», el servidor sabe cómo acabó y ella no.
pub(super) async fn resolver(
    estado: &Estado,
    resolucion_pedida: Resolucion,
) -> Option<ResolucionAgente> {
    let peticion = resolucion_pedida.peticion;
    let lanzada = resolucion_pedida.deliberacion.clone();

    // El cerrojo de la petición: la segunda ventana espera a la primera. La
    // deliberación sin usar se cierra con él tomado: ninguna otra resolución de
    // esta petición puede estar usándola a la vez.
    let (cerrojo, plazo_cerrojo) = {
        let estado_bloqueado = estado.lock().await;
        let plazo = gancho_de(&estado_bloqueado.rutas)
            .map(|gancho| gancho.plazo_cerrojo)
            .filter(|plazo| !plazo.is_zero())
            .unwrap_or(PLAZO_CERROJO);
        let cerrojo = estado_bloqueado
            .peticiones_agentes
            .vivas
            .get(&peticion)
            .map(|viva| viva.cerrojo.clone());
        (cerrojo, plazo)
    };
    let (resolucion, _guarda) = match cerrojo {
        None => {
            let resolucion = estado
                .lock()
                .await
                .peticiones_agentes
                .estado_de_terminada(peticion)
                .map(ya_resuelta);
            (resolucion, None)
        }
        Some(cerrojo) => {
            let tomado = tokio::time::timeout(plazo_cerrojo, cerrojo.clone().lock_owned()).await;
            let Ok(guarda) = tomado else {
                // Sin el cerrojo, la resolución que lo tiene puede estar usando
                // esta misma deliberación (ya validada, aún sin fijar en la
                // petición): cerrarla ahora la daría por cancelada y después
                // tendría su resultado real. Se cierra detrás, con el cerrojo.
                if let Some(lanzada) = lanzada {
                    cerrar_deliberacion_tras_el_cerrojo(estado, peticion, lanzada, cerrojo);
                }
                return Some(sigue_pendiente(OTRA_VENTANA_RESOLVIENDO));
            };
            (
                resolver_con_cerrojo(estado, resolucion_pedida).await,
                Some(guarda),
            )
        }
    };
    // Si esta resolución la puso en curso (no «ya resuelta en otra ventana»),
    // su deliberación la cierra `terminar`; una que llegara de más (la petición
    // no deliberaba) no vale ni se consume.
    let en_marcha = resolucion.as_ref().is_some_and(|resolucion| {
        resolucion.estado == EstadoPeticion::EnCurso
            && resolucion.mensaje.as_deref() != Some(YA_RESUELTA_EN_OTRA_VENTANA)
    });
    if let Some(lanzada) = lanzada.as_ref().filter(|_| !en_marcha) {
        cerrar_deliberacion_sin_usar(estado, peticion, lanzada).await;
    }
    resolucion
}

/// Lo que se le dice a la ventana que pide «hasta que acabe la ventana» para una
/// petición que no pide el permiso de sudo de una vía libre.
const SUDO_HASTA_FIN_SIN_VIA_LIBRE: &str =
    "«Hasta que acabe la ventana» solo vale para el permiso \
     de sudo de una vía libre: la petición sigue pendiente.";

/// Lo que se le dice a la ventana que no consigue el cerrojo de la petición.
const OTRA_VENTANA_RESOLVIENDO: &str =
    "Otra ventana la está resolviendo ahora mismo. Vuelve a abrirla en un momento.";

/// Lo que espera, como mucho, el cierre aplazado de una deliberación a que la
/// otra resolución suelte el cerrojo de la petición.
const PLAZO_CIERRE_APLAZADO: Duration = Duration::from_secs(60);

/// La resolución no consiguió el cerrojo de la petición en su plazo (otra
/// ventana la está resolviendo): la deliberación que traía se cierra después,
/// en su propia tarea, en cuanto el cerrojo quede libre (como mucho
/// [`PLAZO_CIERRE_APLAZADO`]) y solo si para entonces nada la usa
/// ([`cerrar_deliberacion_sin_usar`] lo comprueba). La ventana ya tiene su
/// «sigue pendiente»; la fila se cierra detrás. Si el cerrojo no se suelta en
/// el plazo, la fila se queda como está: mejor abierta que cerrada a la vez que
/// otra resolución la usa.
fn cerrar_deliberacion_tras_el_cerrojo(
    estado: &Estado,
    peticion: u64,
    lanzada: DeliberacionLanzada,
    cerrojo: Arc<tokio::sync::Mutex<()>>,
) {
    let estado = estado.clone();
    tokio::spawn(async move {
        if let Ok(_guarda) = tokio::time::timeout(PLAZO_CIERRE_APLAZADO, cerrojo.lock_owned()).await
        {
            cerrar_deliberacion_sin_usar(&estado, peticion, &lanzada).await;
        } else {
            warn!(
                peticion,
                "no se cerró la deliberación de una resolución que no consiguió el cerrojo"
            );
        }
    });
}

/// Cierra como `cancelada` la deliberación que llegó con la resolución de la
/// petición `peticion` y que no autorizó nada (D505): ni esta petición en curso
/// ni ninguna otra cosa la usa. Solo si la fila es de verdad de esta petición:
/// existe, sigue sin resultado, dice lo mismo que lo que presenta la ventana
/// (`ejecuciones::validar_deliberacion`) y su acción lleva `(#peticion)` al
/// final (`accion_de_deliberacion`); así una deliberación ajena, o la de otra
/// petición, no se toca. Por el hilo escritor y con la barrera antes de
/// contestar a la ventana (la fila `deliberacion_*` de REGISTRO ya está
/// escrita cuando le llega la resolución).
async fn cerrar_deliberacion_sin_usar(
    estado: &Estado,
    peticion: u64,
    lanzada: &DeliberacionLanzada,
) {
    if ejecuciones::deliberacion_usada(&*estado.lock().await, lanzada.id) {
        // La usa quien la cierra al terminar (esta petición, ya en curso).
        return;
    }
    let copia = lanzada.clone();
    let sufijo = format!("(#{peticion})");
    let fijada = leer_propia(estado, move |almacen| {
        Ok(ejecuciones::validar_deliberacion(almacen, &copia)
            .ok()
            .filter(|fijada| fijada.registro.accion.ends_with(&sufijo)))
    })
    .await
    .ok()
    .flatten();
    let Some(fijada) = fijada else {
        return;
    };
    {
        let estado_bloqueado = estado.lock().await;
        if ejecuciones::deliberacion_usada(&estado_bloqueado, lanzada.id) {
            return;
        }
        ejecuciones::anotar_deliberacion(
            &estado_bloqueado.bd,
            &fijada,
            EjecucionResultado::Cancelada,
        );
    }
    super::confirmar_escritura(estado).await;
}

/// [`resolver`] con el cerrojo de la petición ya tomado.
async fn resolver_con_cerrojo(
    estado: &Estado,
    resolucion_pedida: Resolucion,
) -> Option<ResolucionAgente> {
    let Resolucion {
        peticion,
        decision,
        motivo,
        sudo,
        deliberacion,
        sudo_hasta_fin,
        aviso_n,
    } = resolucion_pedida;

    // Lo que hay ahora, ya con el cerrojo.
    let instantanea = {
        let mut estado_bloqueado = estado.lock().await;
        let Some(viva) = estado_bloqueado.peticiones_agentes.vivas.get(&peticion) else {
            return estado_bloqueado
                .peticiones_agentes
                .estado_de_terminada(peticion)
                .map(ya_resuelta);
        };
        if viva.estado != EstadoPeticion::Pendiente {
            return Some(ya_resuelta(viva.estado));
        }
        if Instant::now() >= viva.caduca {
            terminar(&mut estado_bloqueado, peticion, Desenlace::Caducada);
            drop(estado_bloqueado);
            super::confirmar_escritura(estado).await;
            return Some(ya_resuelta(EstadoPeticion::Caducada));
        }
        // «Hasta que acabe la ventana» solo vale para el permiso de sudo de una
        // vía libre (§7.11): una resolución que lo trae para otra cosa está mal
        // formada y no cambia nada, ni para aprobar ni para rechazar. Con
        // `sudo_libre`, al aprobar, `puerta_libre::preparar_sudo` compara el
        // arranque antes de mandar la contraseña y, con `hasta_fin`, guarda el
        // permiso.
        if sudo_hasta_fin && !viva.sudo_libre {
            return Some(resolucion(
                EstadoPeticion::Pendiente,
                Some(CodigoError::PeticionInvalida),
                Some(SUDO_HASTA_FIN_SIN_VIA_LIBRE.to_string()),
            ));
        }
        Instantanea {
            clave: viva.clave,
            hash_clave: viva.hash_clave.clone(),
            mensaje: viva.mensaje.clone(),
            host_id: viva.host_id,
            delibera: viva.delibera.clone(),
            sudo: viva.sudo(),
            preparada: viva.preparada.clone(),
            herramienta: viva.herramienta,
            resumen: viva.resumen.clone(),
            agente: viva.identidad.nombre.clone(),
            identidad: viva.identidad.clone(),
            puerta_id: viva.puerta_id,
            sudo_libre: viva.sudo_libre,
            visto: viva.arranque_visto.clone(),
            aviso_vigente: viva.aviso_arranque.as_ref().map(|aviso| aviso.n),
            claves_rechazadas: viva.claves_rechazadas,
            delibera_sin_via: viva
                .preparada
                .as_ref()
                .is_some_and(|preparada| preparada.deliberacion.is_some()),
        }
    };

    match decision {
        DecisionAgente::Rechazar => {
            let motivo = sanear_motivo(motivo.as_deref());
            let terminada = {
                let mut estado_bloqueado = estado.lock().await;
                let pendiente = estado_bloqueado
                    .peticiones_agentes
                    .vivas
                    .get(&peticion)
                    .is_some_and(|viva| viva.estado == EstadoPeticion::Pendiente);
                pendiente
                    && terminar(
                        &mut estado_bloqueado,
                        peticion,
                        Desenlace::Rechazada(motivo),
                    )
            };
            if !terminada {
                return Some(ya_resuelta_ahora(estado, peticion).await);
            }
            super::confirmar_escritura(estado).await;
            Some(resolucion(EstadoPeticion::Rechazada, None, None))
        }
        DecisionAgente::Aprobar => {
            // Con un aviso del arranque, solo vale aprobar con el vigente a la
            // vista: si cambió desde que la ventana lo abrió (otra ventana lo
            // hizo cambiar, o cambió mientras se aprobaba), no se manda nada
            // (hallazgo 31).
            if let Some(vigente) = instantanea.aviso_vigente {
                if aviso_n != Some(vigente) {
                    return Some(sigue_pendiente(MENSAJE_AVISO_CAMBIADO));
                }
            }
            aprobar(
                estado,
                peticion,
                instantanea,
                SudoDado {
                    clave: sudo,
                    hasta_fin: sudo_hasta_fin,
                },
                deliberacion,
            )
            .await
        }
    }
}

/// Lo que se copia de la petición para aprobarla sin tener el estado bloqueado.
struct Instantanea {
    clave: IdClave,
    hash_clave: String,
    mensaje: MensajePuertaCliente,
    host_id: i64,
    delibera: Option<PlanDeliberacionAgente>,
    sudo: NecesidadSudo,
    /// Lo que preparó la herramienta (su plan fijado): con la vía libre del
    /// host abierta al aprobar, se le fija el bloqueo (revisión de cierre,
    /// P-2).
    preparada: Option<PeticionPreparada>,
    herramienta: &'static str,
    resumen: String,
    agente: String,
    /// Quién la pidió (para la herramienta y para probar la contraseña).
    identidad: IdentidadAgente,
    /// La conexión que la pidió: el solicitante de lo que la vía libre hace por
    /// su cuenta (las fotos) antes de mandar la contraseña.
    puerta_id: u32,
    /// Pide el permiso de sudo de la vía libre del host.
    sudo_libre: bool,
    /// Lo que enseña su aviso del arranque (la foto rápida y los procesos), si
    /// lo tiene.
    visto: Option<ArranqueVisto>,
    /// El número del aviso del arranque vigente, si lo tiene.
    aviso_vigente: Option<u32>,
    /// Las contraseñas de sudo que el host ya rechazó al aprobarla (P-4).
    claves_rechazadas: u8,
    /// Delibera fuera de la vía libre (snippet crítico, acción que deja algo
    /// parado): lo hace si su vía libre acabó antes de aprobarla.
    delibera_sin_via: bool,
}

/// Lo que trae una resolución para sudo: la contraseña (si hace falta) y, con
/// vía libre, si el permiso vale «hasta que acabe la ventana».
struct SudoDado {
    clave: Option<Secreto>,
    hasta_fin: bool,
}

/// Lo que se le dice a la persona cuando aprueba una petición de sudo de la vía
/// libre y el arranque del host cambió, hay procesos vivos de la vía libre que
/// no ha visto (decisión de Hector del 19 dic 2026) o no hay foto de antes con
/// la que compararlo: la contraseña no se mandó (§7.6).
const MENSAJE_ARRANQUE_CAMBIADO: &str = "El arranque del host (o lo programado) cambió desde \
     que abriste la vía libre, siguen vivos procesos que empezaron en ella o no hay foto de antes \
     con la que compararlo: no se mandó la contraseña ni se ejecutó nada. Revisa el aviso y \
     vuelve a aprobar si quieres seguir.";

/// Las contraseñas de sudo que el servidor prueba como mucho al aprobar una
/// petición (revisión de cierre, P-4: las mismas que cuenta la ventana,
/// `INTENTOS_SUDO`, pero aquí valen para todas las ventanas y no vuelven a cero
/// al reiniciar la TUI).
pub const INTENTOS_SUDO_POR_PETICION: u8 = 3;

/// Lo que se le dice a la persona cuando aprueba una petición cuya contraseña
/// de sudo ya rechazó el host [`INTENTOS_SUDO_POR_PETICION`] veces: no se
/// manda ninguna más (P-4).
const MENSAJE_SUDO_AGOTADO: &str = "sudo ya rechazó 3 contraseñas para esta petición: MAGI no \
     manda ninguna más (cada intento cuenta para el bloqueo de la cuenta en el host). Recházala; \
     si hace falta, el agente la puede pedir otra vez.";

/// Lo que se le dice cuando aprueba con «hasta que acabe la ventana» y la
/// contraseña no se pudo probar antes de la orden (el host no respondió a la
/// prueba): el permiso no se guarda (revisión de cierre, P-1).
const MENSAJE_HASTA_FIN_SIN_PROBAR: &str = "MAGI no pudo probar la contraseña antes de la orden: \
     se aprobó solo esta orden («hasta que acabe la ventana» no se guarda con una contraseña sin \
     probar).";

/// Lo que se le dice a la persona cuando aprueba una petición con un aviso del
/// arranque que no es el vigente (o sin decir cuál vio): no se mandó nada y
/// sigue pendiente (hallazgo 31).
const MENSAJE_AVISO_CAMBIADO: &str =
    "El aviso del arranque cambió desde que lo abriste: míralo otra vez.";

/// Lo que se le dice cuando aprueba con «hasta que acabe la ventana» una
/// petición cuya vía libre ya acabó: se aprueba solo esa.
const MENSAJE_HASTA_FIN_SIN_VIA: &str = "La vía libre de ese host ya acabó: se aprobó solo esta \
     orden («hasta que acabe la ventana» no se guarda).";

/// Lo que espera, como mucho, el permiso de sudo de una vía libre al aprobar:
/// la foto de antes, la rápida del arranque y la de sudo, cada una con su plazo.
const PLAZO_PERMISO_SUDO: Duration = Duration::from_secs(90);

/// Lo que espera, como mucho, la prueba de la contraseña al aprobar (la
/// conexión y `sudo_validar`, con sus 10 s).
const PLAZO_VALIDAR_AL_APROBAR: Duration = Duration::from_secs(30);

/// El estado que tiene ahora una petición que otra cosa acaba de resolver.
async fn ya_resuelta_ahora(estado: &Estado, peticion: u64) -> ResolucionAgente {
    let estado_bloqueado = estado.lock().await;
    let actual = estado_bloqueado
        .peticiones_agentes
        .vivas
        .get(&peticion)
        .map(|viva| viva.estado)
        .or_else(|| {
            estado_bloqueado
                .peticiones_agentes
                .estado_de_terminada(peticion)
        })
        .unwrap_or(EstadoPeticion::Cancelada);
    ya_resuelta(actual)
}

/// Aprobar: recomprueba todo como una petición nueva, valida la deliberación,
/// pide el sudo si hace falta y pasa a en curso (con el hueco de `simultaneas`).
///
/// Con sudo y la vía libre del host aún abierta (pidiera o no su permiso de
/// sudo), antes de pasar a en curso `puerta_libre::preparar_sudo` compara el
/// arranque del host (contra la foto que vio la persona, si aprobó con el aviso)
/// antes de mandar la contraseña y, con `hasta_fin` (solo si pedía ese permiso),
/// guarda el permiso: si el arranque cambió, la petición sigue pendiente con el
/// aviso nuevo y pasa a pedir el permiso de sudo de la vía. Sin la vía (acabó,
/// o el host está suspendido), como en la F18 (solo esta orden, y se dice),
/// pero la contraseña no sale hacia un host en el que una vía libre hizo algo
/// sin comparar antes su arranque (`puerta_libre::comprobar_fuera_de_via`). La
/// contraseña que dio la persona se prueba antes de ejecutar nada: si sudo la
/// rechaza, sigue pendiente con `necesita_sudo` y [`MENSAJE_SUDO_NO_VALE`];
/// desde la tercera que rechaza, el servidor no prueba ninguna más
/// ([`INTENTOS_SUDO_POR_PETICION`], revisión de cierre, P-4). «Hasta que acabe
/// la ventana» solo se guarda con una contraseña que sudo ya aceptó (P-1).
///
/// Lo que no va con sudo y se aprueba con la vía libre del host ya abierta
/// (se pidió *con aprobación* antes de abrirla) corre por ella, como una
/// petición libre: con el bloqueo del host, la foto de antes y su turno, y
/// cuenta para el resumen (revisión de cierre, P-2).
async fn aprobar(
    estado: &Estado,
    peticion: u64,
    instantanea: Instantanea,
    sudo: SudoDado,
    deliberacion: Option<DeliberacionLanzada>,
) -> Option<ResolucionAgente> {
    let SudoDado {
        clave: sudo,
        hasta_fin,
    } = sudo;
    let Some(mut preparada) = instantanea.preparada.clone() else {
        // Una orden de lectura no pasa por aprobación.
        return Some(sigue_pendiente("Esta petición no pide aprobación."));
    };
    let usa_sudo = preparada.usa_sudo();

    // 1. La evaluación entera otra vez: la clave de la sesión, un modo vigente,
    // host cubierto y sin `sin-agentes`, el modo del host y la ruta.
    let reevaluada = match puerta::reevaluar(
        estado,
        instantanea.clave,
        &instantanea.hash_clave,
        &instantanea.mensaje,
    )
    .await
    {
        Ok(reevaluada) => reevaluada,
        Err(puerta::FalloReevaluacion::Lectura) => {
            return Some(sigue_pendiente(
                "MAGI no pudo leer su base de datos para comprobar el permiso. Inténtalo de nuevo \
                 en un momento.",
            ));
        }
        Err(puerta::FalloReevaluacion::Denegada(error)) => {
            return Some(denegar(estado, peticion, error).await);
        }
    };
    let Some(host) = reevaluada.admision.host.clone() else {
        return Some(
            denegar(
                estado,
                peticion,
                ErrorPuerta::nuevo(
                    CodigoError::HostNoDisponible,
                    "Ese host no está disponible para este agente.",
                ),
            )
            .await,
        );
    };
    if host.id != instantanea.host_id {
        // El nombre ya apunta a otro host: no es el que se vio al pedirla.
        return Some(
            denegar(
                estado,
                peticion,
                ErrorPuerta::nuevo(
                    CodigoError::HostNoDisponible,
                    "Ese host no está disponible para este agente.",
                ),
            )
            .await,
        );
    }

    // La vía libre del host, si aún la tiene (para el permiso de sudo).
    let libre_ahora = reevaluada
        .admision
        .libre
        .filter(|_| reevaluada.admision.modo == Some(ModoAgente::Libre));

    // 2. La deliberación: si la petición la pide, tiene que llegar y valer. Un
    // host que ha ganado verificaciones desde que se pidió la pasa a deliberar,
    // y también lo que delibera fuera de la vía libre (un snippet crítico, una
    // acción que deja algo parado) si su vía libre acabó: se recomprueba con el
    // modo que queda (§7.12).
    let mut delibera = instantanea.delibera.clone();
    let sin_via = instantanea.sudo_libre && libre_ahora.is_none();
    let motivo_nuevo = if delibera.is_some() {
        None
    } else if hay_verificaciones(estado, host.id).await {
        Some(
            "El host tiene ahora verificaciones previas: la petición pasa por la deliberación \
             MAGI. Vuelve a abrirla.",
        )
    } else if sin_via && instantanea.delibera_sin_via {
        Some(
            "La vía libre de ese host ya acabó y, sin ella, esta petición pasa por la \
             deliberación MAGI. Vuelve a abrirla.",
        )
    } else {
        None
    };
    if let Some(motivo) = motivo_nuevo {
        let nuevo = plan_de_deliberacion(
            &instantanea.agente,
            peticion,
            instantanea.herramienta,
            &instantanea.resumen,
            &host,
            &preparada.plan,
        );
        {
            let mut estado_bloqueado = estado.lock().await;
            if let Some(viva) = estado_bloqueado.peticiones_agentes.vivas.get_mut(&peticion) {
                viva.delibera = Some(nuevo);
            }
            difundir_peticiones(&estado_bloqueado);
        }
        return Some(sigue_pendiente(motivo));
    }
    let fijada = match delibera.take() {
        Some(plan_deliberacion) => {
            let Some(lanzada) = deliberacion else {
                return Some(sigue_pendiente(
                    "Esta petición pasa por la deliberación MAGI: aprueba desde su diálogo.",
                ));
            };
            match validar_deliberacion(estado, &lanzada, &plan_deliberacion).await {
                Ok(fijada) => Some(fijada),
                Err(motivo) => return Some(sigue_pendiente(motivo)),
            }
        }
        // Sin deliberación en esta petición, una que llegue de más no vale ni se
        // consume.
        None => None,
    };

    // 3. La contraseña de sudo, si hace falta: llega aquí, se usa y se suelta.
    // Con una marca de otro equipo en el host, la contraseña no sale (Fase 25).
    if usa_sudo || instantanea.sudo == NecesidadSudo::ConClave {
        if let Some(marca) = super::marcas_sudo::bloqueo(estado, host.id).await {
            let estado_bloqueado = estado.lock().await;
            super::marcas_sudo::anotar_respetada(
                &estado_bloqueado,
                host.id,
                &marca.host_nombre,
                &marca,
            );
            return Some(resolucion(
                EstadoPeticion::Pendiente,
                Some(CodigoError::NecesitaSudo),
                Some(super::marcas_sudo::texto_bloqueo(&marca)),
            ));
        }
    }
    let clave_dada = match instantanea.sudo {
        NecesidadSudo::ConClave => match sudo {
            Some(secreto) if !secreto.como_str().is_empty() => Some(secreto),
            _ => {
                return Some(sigue_pendiente(
                    "Hace falta la contraseña de sudo del host para aprobarla.",
                ));
            }
        },
        NecesidadSudo::No | NecesidadSudo::SinClave => None,
    };
    // Tras tres contraseñas rechazadas en esta petición, ninguna más (P-4): ni
    // la foto E ni `sudo_validar` la prueban, cuente lo que cuente la ventana.
    if clave_dada.is_some() && instantanea.claves_rechazadas >= INTENTOS_SUDO_POR_PETICION {
        return Some(resolucion(
            EstadoPeticion::Pendiente,
            Some(CodigoError::NecesitaSudo),
            Some(MENSAJE_SUDO_AGOTADO.to_string()),
        ));
    }

    // Lo que necesita la herramienta para correr (y para probar la contraseña),
    // con el modo de ahora (hallazgo 28).
    let mut remota = {
        let estado_bloqueado = estado.lock().await;
        PeticionRemota {
            puerta_id: instantanea.puerta_id,
            identidad: instantanea.identidad.clone(),
            host: host.clone(),
            hosts: reevaluada.hosts.clone(),
            config: estado_bloqueado.config.agentes.clone(),
            modo: reevaluada.admision.modo.unwrap_or(ModoAgente::Mirar),
            sensibles: reevaluada.admision.sensibles,
            patrones_sensibles: reevaluada.patrones,
        }
    };
    let destino = DestinoLibre {
        host: host.clone(),
        hosts: reevaluada.hosts,
        solicitante: Some(instantanea.puerta_id),
    };

    // 3b. Con la vía libre del host abierta, todo lo que va con sudo pide su
    // permiso (aunque la petición llegara antes de abrirla; hallazgos 13 y 23):
    // `puerta_libre::preparar_sudo` compara el arranque (contra la foto que vio
    // la persona, si aprobó con el aviso) antes de mandar la contraseña y, con
    // `hasta_fin` (solo en las que pedían ese permiso), lo guarda. Lo que no va
    // con sudo corre por ella como una petición libre, con su bloqueo (P-2);
    // una lectura de un sensible no cambia nada y va como siempre. Si el host
    // resulta suspendido al prepararlo, va *con aprobación*.
    let mut por_la_via = None;
    let por_la_via_si_esta = usa_sudo || !matches!(preparada.plan, PlanPeticion::Lectura(_));
    if let Some(libre) = libre_ahora.filter(|_| por_la_via_si_esta) {
        let acceso = tokio::time::timeout(
            PLAZO_PERMISO_SUDO,
            puerta_libre::asegurar_host(estado, libre.modo_id, &destino),
        )
        .await;
        match acceso {
            Ok(Ok(Acceso::Abierta { bloqueo })) => por_la_via = Some((libre, bloqueo)),
            Ok(Ok(Acceso::Suspendida { .. })) => {
                remota.modo = ModoAgente::ConAprobacion;
                remota.sensibles = modos::sensibles_permitidos(
                    ModoAgente::ConAprobacion,
                    reevaluada.admision.herramienta,
                    true,
                );
            }
            Ok(Err(error)) => return Some(sigue_pendiente(error.mensaje)),
            Err(_) => {
                return Some(sigue_pendiente(
                    "MAGI no terminó de preparar la vía libre en el host a tiempo. Vuelve a \
                     intentarlo en un momento.",
                ));
            }
        }
    }
    let mut via: Option<(RefLibre, Option<PaseSudo>)> = None;
    let mut guarda = None;
    let mut aviso = None;
    if let Some((libre, bloqueo)) = por_la_via {
        remota.modo = ModoAgente::Libre;
        // El bloqueo del host en lo que corre sin sudo (T33), como en
        // `tramitar_libre`.
        preparada.fijar_bloqueo(bloqueo);
        if let PlanPeticion::Snippet(plan) = &preparada.plan {
            if let Err(error) = puerta_servicio::comprobar_snippet_libre(plan) {
                return Some(denegar(estado, peticion, error).await);
            }
        }
        if usa_sudo {
            let peticion_sudo = PeticionSudo {
                necesidad: instantanea.sudo,
                clave_nueva: clave_dada.clone(),
                visto: instantanea.visto.clone(),
                hasta_fin: hasta_fin && instantanea.sudo_libre,
                espera: puerta_libre::PLAZO_CERROJO_SUDO,
            };
            let dado = tokio::time::timeout(
                PLAZO_PERMISO_SUDO,
                puerta_libre::preparar_sudo(estado, libre, &destino, peticion_sudo),
            )
            .await;
            match dado {
                Ok(Ok(pase)) => via = Some((libre, Some(pase))),
                Ok(Err(SinPase::Arranque(cambio))) => {
                    return Some(arranque_cambiado(estado, peticion, cambio, Some(libre)).await);
                }
                Ok(Err(SinPase::Error(error))) => {
                    // La foto E con la contraseña de la persona: cuenta (P-4).
                    if error.causa == Some(CausaError::ClaveRechazada) && clave_dada.is_some() {
                        contar_clave_rechazada(estado, peticion).await;
                    }
                    return Some(sin_pase(&error));
                }
                Err(_) => {
                    return Some(sigue_pendiente(
                        "MAGI no terminó de comprobar el host antes de usar sudo a tiempo. \
                         Vuelve a intentarlo en un momento.",
                    ));
                }
            }
        } else {
            via = Some((libre, None));
        }
    } else {
        // La vía libre acabó (o el host ya no la tiene): «hasta que acabe la
        // ventana» no se guarda y se dice.
        if instantanea.sudo_libre && hasta_fin {
            aviso = Some(MENSAJE_HASTA_FIN_SIN_VIA.to_string());
        }
        // Aunque no vaya por la vía libre, la contraseña no sale hacia un host
        // en el que una vía libre hizo algo (suspendida, cerrándose, acabada
        // «sin comprobar» o sin salir limpia) sin comparar antes su arranque, y
        // nada libre corre en él mientras tanto (hallazgos 1, 16 y 24; L2).
        if usa_sudo && clave_dada.is_some() {
            let comprobado = tokio::time::timeout(
                PLAZO_PERMISO_SUDO,
                puerta_libre::comprobar_fuera_de_via(
                    estado,
                    &destino,
                    instantanea.visto.clone(),
                    puerta_libre::PLAZO_CERROJO_SUDO,
                ),
            )
            .await;
            match comprobado {
                Ok(Ok(cerrojo)) => guarda = cerrojo,
                Ok(Err(SinPase::Arranque(cambio))) => {
                    return Some(arranque_cambiado(estado, peticion, cambio, None).await);
                }
                Ok(Err(SinPase::Error(error))) => return Some(sigue_pendiente(error.mensaje)),
                Err(_) => {
                    return Some(sigue_pendiente(
                        "MAGI no terminó de comprobar el host antes de usar sudo a tiempo. \
                         Vuelve a intentarlo en un momento.",
                    ));
                }
            }
        }
    }

    // 3c. La contraseña que dio la persona se prueba una vez antes de pasar a en
    // curso (sin ejecutar nada, `agentes.sh sudo_validar`): si sudo la
    // rechaza, la petición sigue pendiente para escribirla otra vez (hallazgo
    // 18) y cuenta para el tope de la petición (P-4). Con vía libre, la foto E
    // ya la probó si se tomó con ella. Otro fallo (el host no responde, el
    // llavero) no para nada: lo dirá la orden. Solo si el plan usa sudo: una
    // contraseña que no va a ningún sudo no se manda a ninguno. Con «hasta que
    // acabe la ventana», el permiso se guarda solo ahora, con la contraseña ya
    // aceptada (P-1); si no se pudo probar, se aprueba solo esta orden.
    let por_probar = match &via {
        Some((_, Some(pase))) if pase.validada() => None,
        _ => clave_dada.as_ref().filter(|_| usa_sudo),
    };
    let mut probada_bien = false;
    if let Some(clave) = por_probar {
        let probada = tokio::time::timeout(
            PLAZO_VALIDAR_AL_APROBAR,
            puerta_exec::validar_sudo(estado, &remota, clave),
        )
        .await;
        match &probada {
            Ok(Err(error)) if error.causa == Some(CausaError::ClaveRechazada) => {
                contar_clave_rechazada(estado, peticion).await;
                return Some(sudo_no_vale());
            }
            Ok(Ok(_)) => probada_bien = true,
            _ => {}
        }
    }
    if let Some((libre, Some(pase))) = &mut via {
        if pase.hasta_fin_pendiente() {
            let guardado =
                probada_bien && puerta_libre::fijar_permiso_hasta_fin(estado, *libre, pase).await;
            if !guardado {
                aviso = Some(
                    if probada_bien {
                        MENSAJE_HASTA_FIN_SIN_VIA
                    } else {
                        MENSAJE_HASTA_FIN_SIN_PROBAR
                    }
                    .to_string(),
                );
            }
        }
    }
    let plan = preparada.plan;

    // 4. En curso, bajo el mismo bloqueo que comprueba que sigue pendiente, que
    // la deliberación no la usó otra cosa y que cabe en `simultaneas`.
    let lanzado = {
        let mut estado_bloqueado = estado.lock().await;
        if estado_bloqueado.apagando {
            return Some(sigue_pendiente(
                "El servidor de MAGI se está apagando: la petición no se ejecuta.",
            ));
        }
        let situacion = estado_bloqueado
            .peticiones_agentes
            .vivas
            .get(&peticion)
            .map(|viva| viva.estado);
        let Some(actual) = situacion else {
            drop(estado_bloqueado);
            return Some(ya_resuelta_ahora(estado, peticion).await);
        };
        if actual != EstadoPeticion::Pendiente {
            return Some(ya_resuelta(actual));
        }
        if let Some(fijada) = &fijada {
            if ejecuciones::deliberacion_usada(&estado_bloqueado, fijada.registro.id) {
                return Some(sigue_pendiente(ejecuciones::YA_USADA));
            }
        }
        let limite = estado_bloqueado.config.agentes.simultaneas_efectivo();
        if en_marcha_de_la_clave(&estado_bloqueado, instantanea.clave) >= limite {
            return Some(sigue_pendiente(format!(
                "El agente ya tiene {limite} operaciones en marcha (el máximo a la vez). \
                 Aprueba esta cuando termine alguna."
            )));
        }
        let cliente = instantanea.identidad.cliente;
        let gancho = gancho_de(&estado_bloqueado.rutas);
        let forzada = fijada.as_ref().is_some_and(|fijada| fijada.forzada);
        let cancelar = CancellationToken::new();
        let lanzada = Arc::new(AtomicBool::new(via.is_none()));
        if let Some(viva) = estado_bloqueado.peticiones_agentes.vivas.get_mut(&peticion) {
            viva.estado = EstadoPeticion::EnCurso;
            viva.aprobada = true;
            viva.aprobacion = if forzada { "forzada" } else { "aprobada" };
            viva.deliberacion = fijada;
            viva.en_curso_desde = Some(Instant::now());
            viva.cancelar = cancelar.clone();
            // El modo con el que se aprueba y corre, no el de cuando se pidió
            // (hallazgo 28).
            viva.modo = remota.modo;
            // Por la vía libre solo si aún la tiene: lo de una que ya acabó no
            // cuenta para ningún resumen.
            viva.libre = via.as_ref().map(|(libre, _)| *libre);
            viva.sudo_registro = via
                .as_ref()
                .map(|(_, pase)| pase.as_ref().map_or(SudoRegistro::No, PaseSudo::registro));
            viva.lanzada = lanzada.clone();
            viva.cambios.send_replace(EstadoPeticion::EnCurso);
        }
        // El cambio de estado se difunde antes de su efecto lento (T40).
        difundir_peticiones(&estado_bloqueado);
        marcar_actividad(&mut estado_bloqueado);
        // Solo `magi mcp` llega al llavero, y quizá sin una llamada en vuelo.
        let lanzamiento = Lanzamiento {
            clave: instantanea.clave,
            hash_clave: instantanea.hash_clave.clone(),
            llavero: cliente == ClientePuerta::Mcp,
        };
        (gancho, cancelar, lanzamiento, lanzada)
    };
    let (gancho, cancelar, lanzamiento, lanzada) = lanzado;
    let estado_tarea = estado.clone();
    let cancelar_tarea = cancelar.clone();
    let trabajo: Trabajo = match via {
        Some((libre, pase)) => Box::pin(async move {
            trabajo_libre(
                &estado_tarea,
                TrabajoLibre {
                    remota,
                    plan,
                    pase,
                    libre,
                    destino,
                    lanzada,
                },
                &cancelar_tarea,
                gancho,
                lanzamiento,
            )
            .await
        }),
        None => Box::pin(async move {
            // El cerrojo de sudo del host (si lo hubo que comparar), hasta que
            // acaba la orden que usa la contraseña.
            let _guarda = guarda;
            ejecutar_plan(
                &estado_tarea,
                &remota,
                &plan,
                clave_dada,
                &cancelar_tarea,
                gancho,
                lanzamiento,
            )
            .await
        }),
    };
    lanzar(estado, peticion, trabajo, cancelar, None);
    Some(resolucion(EstadoPeticion::EnCurso, None, aviso))
}

/// Lo que se contesta cuando sudo rechaza la contraseña que dio la persona al
/// aprobar, antes de ejecutar nada: la petición sigue pendiente (no falla ni
/// cuenta como rechazada) con `necesita_sudo`, para que la escriba otra vez.
fn sudo_no_vale() -> ResolucionAgente {
    resolucion(
        EstadoPeticion::Pendiente,
        Some(CodigoError::NecesitaSudo),
        Some(MENSAJE_SUDO_NO_VALE.to_string()),
    )
}

/// Una contraseña de sudo más que el host rechazó al aprobar la petición
/// (revisión de cierre, P-4): desde [`INTENTOS_SUDO_POR_PETICION`], `aprobar`
/// no prueba ninguna más.
async fn contar_clave_rechazada(estado: &Estado, peticion: u64) {
    let mut estado_bloqueado = estado.lock().await;
    if let Some(viva) = estado_bloqueado.peticiones_agentes.vivas.get_mut(&peticion) {
        viva.claves_rechazadas = viva.claves_rechazadas.saturating_add(1);
    }
}

/// Por qué la vía libre no dio el permiso de sudo al aprobar: la contraseña
/// rechazada (sigue pendiente, para escribirla otra vez) o lo que pasó, que la
/// deja pendiente con su mensaje.
fn sin_pase(error: &ErrorPuerta) -> ResolucionAgente {
    if error.causa == Some(CausaError::ClaveRechazada) {
        sudo_no_vale()
    } else {
        sigue_pendiente(error.mensaje.clone())
    }
}

/// Al aprobar el permiso de sudo de una vía libre, el arranque del host cambió
/// (o no hay foto de antes): la contraseña no salió. La petición sigue pendiente
/// con el aviso nuevo y la foto que lo enseña (se difunde: la persona lo ve) y
/// se le dice por qué. Con la vía libre abierta (`libre`), la petición pasa a
/// pedir su permiso de sudo (aunque llegara antes de abrirla): la persona la
/// vuelve a abrir con sus dos opciones.
async fn arranque_cambiado(
    estado: &Estado,
    peticion: u64,
    cambio: ArranqueCambiado,
    libre: Option<RefLibre>,
) -> ResolucionAgente {
    let mut estado_bloqueado = estado.lock().await;
    let ptrace = estado_bloqueado
        .peticiones_agentes
        .vivas
        .get(&peticion)
        .map(|viva| viva.host_id)
        .is_some_and(|host_id| estado_bloqueado.libres_agentes.ptrace_abierto(host_id));
    match estado_bloqueado.peticiones_agentes.vivas.get_mut(&peticion) {
        Some(viva) if viva.estado == EstadoPeticion::Pendiente => {
            // Cada aviso nuevo de la petición lleva el número siguiente: la
            // ventana tiene que aprobar con el último a la vista (hallazgo 31).
            let n = viva
                .aviso_arranque
                .as_ref()
                .map_or(0, |aviso| aviso.n)
                .saturating_add(1);
            viva.aviso_arranque = Some(AvisoArranque { n, ..cambio.aviso });
            viva.ptrace_abierto = ptrace
                || viva
                    .aviso_arranque
                    .as_ref()
                    .is_some_and(|aviso| aviso.ptrace_abierto);
            viva.arranque_visto = Some(cambio.visto);
            if let Some(libre) = libre {
                viva.libre = Some(libre);
                viva.sudo_libre = true;
                viva.modo = ModoAgente::Libre;
            }
        }
        Some(viva) => return ya_resuelta(viva.estado),
        None => {
            drop(estado_bloqueado);
            return ya_resuelta_ahora(estado, peticion).await;
        }
    }
    difundir_peticiones(&estado_bloqueado);
    sigue_pendiente(MENSAJE_ARRANQUE_CAMBIADO)
}

/// La evaluación de nuevo no vale: la petición queda denegada con su código y no
/// se ejecuta nada.
async fn denegar(estado: &Estado, peticion: u64, error: ErrorPuerta) -> ResolucionAgente {
    let codigo = error.codigo;
    let terminada = {
        let mut estado_bloqueado = estado.lock().await;
        let pendiente = estado_bloqueado
            .peticiones_agentes
            .vivas
            .get(&peticion)
            .is_some_and(|viva| viva.estado == EstadoPeticion::Pendiente);
        pendiente && terminar(&mut estado_bloqueado, peticion, Desenlace::Denegada(error))
    };
    if !terminada {
        return ya_resuelta_ahora(estado, peticion).await;
    }
    super::confirmar_escritura(estado).await;
    resolucion(
        EstadoPeticion::Denegada,
        Some(codigo),
        Some(mensaje_de_denegacion(codigo).to_string()),
    )
}

// ----------------------------------------------------------------- pruebas

#[cfg(test)]
mod pruebas {
    use super::*;

    fn salida_de_prueba(bytes: usize) -> Arc<Salida> {
        Arc::new(Salida::de_decision(
            EstadoPeticion::Hecha,
            CodigoError::FalloRemoto,
            "x".repeat(bytes),
        ))
    }

    fn info(id: u64) -> InfoActividadAgente {
        InfoActividadAgente {
            id,
            epoca: 1,
            agente: "claude".into(),
            host: "web-01".into(),
            herramienta: "ejecutar".into(),
            objetivo: "df -h".into(),
            estado: EstadoPeticion::Hecha,
            duracion_ms: Some(10),
            resumen: "0 · 0,1 s".into(),
            libre: false,
        }
    }

    /// [ciclo 1] Lo que queda del tramo descuenta lo que ya gastó la llamada y
    /// nunca pasa del tramo ni se queda negativo.
    #[test]
    fn lo_que_queda_del_tramo_descuenta_lo_gastado() {
        let tramo = Duration::from_secs(50);
        let ahora = Instant::now();
        assert!(restante_del_tramo(tramo, ahora) <= tramo);
        assert!(restante_del_tramo(tramo, ahora) > Duration::from_secs(49));
        // Una llamada que empezó hace 30 s tiene 20 s por delante, no 50.
        if let Some(hace_30) = ahora.checked_sub(Duration::from_secs(30)) {
            let queda = restante_del_tramo(tramo, hace_30);
            assert!(queda <= Duration::from_secs(20), "{queda:?}");
            assert!(queda > Duration::from_secs(19), "{queda:?}");
        }
        // Una que ya pasó del tramo no espera nada.
        if let Some(hace_90) = ahora.checked_sub(Duration::from_secs(90)) {
            assert_eq!(restante_del_tramo(tramo, hace_90), Duration::ZERO);
        }
    }

    /// [ciclo 5] La vigilia de cortes toma la cuenta al empezar y se entera de
    /// cada `X` posterior, también la que llegó antes de que se la consultara.
    #[tokio::test]
    async fn la_vigilia_de_cortes_se_entera_de_la_x_que_llega_mientras_corre_la_llamada() {
        let mut registro = Peticiones::default();
        let antes = registro.vigilar_cortes();
        assert!(!antes.hubo_corte());
        // Sin corte, esperar el corte no termina.
        assert!(
            tokio::time::timeout(Duration::from_millis(50), antes.corte())
                .await
                .is_err()
        );
        // Llega una `X` (lo que hace `cortar` con el registro).
        registro.cortes += 1;
        registro.corte.0.send_replace(registro.cortes);
        assert!(antes.hubo_corte());
        tokio::time::timeout(Duration::from_secs(1), antes.corte())
            .await
            .expect("el corte despierta a quien lo vigila");
        // Una llamada que empieza después de la `X` no la ve como suya.
        let despues = registro.vigilar_cortes();
        assert!(!despues.hubo_corte());
        assert!(
            tokio::time::timeout(Duration::from_millis(50), despues.corte())
                .await
                .is_err()
        );
        assert_eq!(despues.al_empezar(), 1);
        assert_eq!(antes.al_empezar(), 0);
    }

    #[test]
    fn el_error_de_una_llamada_cortada_es_el_de_la_x() {
        let error = cortada_error();
        assert_eq!(error.codigo, CodigoError::Cortada);
        assert!(error.mensaje.contains("cortó"), "{}", error.mensaje);
    }

    #[test]
    fn el_anillo_de_actividad_no_pasa_de_doscientas_entradas() {
        let mut peticiones = Peticiones::default();
        for id in 0..500 {
            peticiones.anadir_actividad(info(id), salida_de_prueba(10));
        }
        assert_eq!(peticiones.actividad.len(), MAX_ACTIVIDAD);
        // Se fueron las más antiguas.
        assert_eq!(peticiones.actividad.front().unwrap().info.id, 300);
        assert_eq!(peticiones.actividad.back().unwrap().info.id, 499);
    }

    #[test]
    fn el_anillo_de_actividad_no_pasa_de_sus_bytes_y_no_se_vacia_del_todo() {
        let mut peticiones = Peticiones::default();
        // Entradas de 3 MiB: caben cinco (15 MiB y pico), no seis.
        for id in 0..20 {
            peticiones.anadir_actividad(info(id), salida_de_prueba(3 * 1024 * 1024));
        }
        assert!(peticiones.actividad_bytes <= MAX_ACTIVIDAD_BYTES);
        assert!(
            peticiones.actividad.len() <= 5,
            "{}",
            peticiones.actividad.len()
        );
        assert_eq!(peticiones.actividad.back().unwrap().info.id, 19);
        // Una sola entrada enorme se conserva (es lo último que vio el agente).
        let mut sola = Peticiones::default();
        sola.anadir_actividad(info(1), salida_de_prueba(20 * 1024 * 1024));
        assert_eq!(sola.actividad.len(), 1);
    }

    #[test]
    fn lo_guardado_para_esperar_tiene_sus_propios_topes() {
        let mut peticiones = Peticiones::default();
        for id in 0..400 {
            peticiones.guardar_terminada(
                id,
                IdClave::de_prueba(7),
                1,
                salida_de_prueba(10),
                None,
                false,
            );
        }
        assert_eq!(peticiones.terminadas.len(), MAX_ACTIVIDAD);
        // Solo las del propio agente.
        assert!(peticiones
            .terminada_de(399, IdClave::de_prueba(7))
            .is_some());
        assert!(
            peticiones
                .terminada_de(399, IdClave::de_prueba(8))
                .is_none(),
            "de otro agente"
        );
        assert!(
            peticiones.terminada_de(5, IdClave::de_prueba(7)).is_none(),
            "ya desplazada"
        );
        let mut grandes = Peticiones::default();
        for id in 0..20 {
            grandes.guardar_terminada(
                id,
                IdClave::de_prueba(7),
                1,
                salida_de_prueba(3 * 1024 * 1024),
                None,
                false,
            );
        }
        assert!(grandes.terminadas_bytes <= MAX_ACTIVIDAD_BYTES);
    }

    #[test]
    fn una_deliberacion_de_una_terminada_sigue_usada_hasta_que_se_olvida() {
        let mut peticiones = Peticiones::default();
        assert!(!peticiones.deliberacion_usada(5));
        peticiones.guardar_terminada(
            1,
            IdClave::de_prueba(7),
            1,
            salida_de_prueba(10),
            Some(5),
            false,
        );
        assert!(peticiones.deliberacion_usada(5));
        assert!(!peticiones.deliberacion_usada(6));
    }

    /// D502: lo de la línea de órdenes que nadie ha recogido mantiene vivo al
    /// servidor aunque su agente no tenga ninguna conexión abierta; recogido, ya
    /// no (se sigue guardando para otro `Esperar`). Lo de `magi mcp`, solo con su
    /// agente conectado.
    #[test]
    fn lo_de_la_linea_de_ordenes_sin_recoger_retiene_al_servidor_hasta_que_se_recoge() {
        let mut peticiones = Peticiones::default();
        peticiones.guardar_terminada(
            1,
            IdClave::de_prueba(7),
            1,
            salida_de_prueba(10),
            None,
            false,
        );
        assert!(!peticiones.hay_guardadas_de([]));
        assert!(peticiones.hay_guardadas_de([IdClave::de_prueba(7)]));
        peticiones.guardar_terminada(
            2,
            IdClave::de_prueba(8),
            1,
            salida_de_prueba(10),
            None,
            true,
        );
        assert!(peticiones.hay_guardadas_de([]), "sin recoger, retiene");
        assert!(peticiones.terminada_de(2, IdClave::de_prueba(8)).is_some());
        assert!(!peticiones.hay_guardadas_de([]), "recogida, ya no");
        assert!(
            peticiones.terminada_de(2, IdClave::de_prueba(8)).is_some(),
            "y se sigue guardando"
        );
    }

    #[test]
    fn las_reservas_de_pendiente_se_cuentan_y_se_sueltan() {
        let mut peticiones = Peticiones::default();
        assert_eq!(peticiones.pendientes_de(IdClave::de_prueba(1)), 0);
        let a = peticiones.reservar(IdClave::de_prueba(1));
        let b = peticiones.reservar(IdClave::de_prueba(1));
        let otra = peticiones.reservar(IdClave::de_prueba(2));
        assert_eq!(peticiones.pendientes_de(IdClave::de_prueba(1)), 2);
        assert_eq!(peticiones.pendientes_de(IdClave::de_prueba(2)), 1);
        drop(a);
        assert_eq!(peticiones.pendientes_de(IdClave::de_prueba(1)), 1);
        drop((b, otra));
        assert_eq!(peticiones.pendientes_de(IdClave::de_prueba(1)), 0);
        assert_eq!(peticiones.pendientes_de(IdClave::de_prueba(2)), 0);
    }

    #[test]
    fn la_salida_de_un_resultado_y_la_de_un_error_contestan_con_el_id_de_la_llamada() {
        let respuesta = RespuestaHerramienta {
            texto: "salida".into(),
            datos: json!({"truncado": true, "salida": "x"}),
            codigo_salida: Some(3),
            bytes_devueltos: 6,
            tapados: 2,
        };
        let salida = Salida::de_respuesta(&respuesta, true);
        assert!(salida.truncado);
        assert_eq!(salida.tapados, 2);
        match salida.mensaje(7, 1 << 50) {
            MensajePuertaServidor::Resultado {
                id,
                peticion,
                estado,
                texto,
                codigo_salida,
                ..
            } => {
                assert_eq!((id, peticion, estado), (7, 1 << 50, EstadoPeticion::Hecha));
                assert_eq!((texto.as_str(), codigo_salida), ("salida", Some(3)));
            }
            otro => panic!("{otro:?}"),
        }
        let ligera = Salida::de_respuesta(&respuesta, false);
        assert!(matches!(
            ligera.cuerpo,
            Cuerpo::Resultado {
                datos: Value::Null,
                ..
            }
        ));
        let error = Salida::de_error(
            EstadoPeticion::Fallida,
            &ErrorPuerta::nuevo(CodigoError::HostInalcanzable, "no responde"),
        );
        assert!(matches!(
            error.mensaje(9, 1),
            MensajePuertaServidor::Error {
                id: Some(9),
                codigo: CodigoError::HostInalcanzable,
                ..
            }
        ));
    }

    #[test]
    fn las_decisiones_llegan_como_resultado_con_su_codigo_en_los_datos() {
        let rechazada = Desenlace::Rechazada(Some("usa reload, no restart".into())).salida(10);
        match rechazada.mensaje(1, 2) {
            MensajePuertaServidor::Resultado {
                estado,
                texto,
                datos,
                ..
            } => {
                assert_eq!(estado, EstadoPeticion::Rechazada);
                assert_eq!(texto, "usa reload, no restart");
                assert_eq!(datos["codigo"], "rechazada");
            }
            otro => panic!("{otro:?}"),
        }
        let sin_motivo = Desenlace::Rechazada(None).salida(10);
        assert!(sin_motivo.texto().contains("sin dar motivo"));
        assert!(Desenlace::Caducada.salida(10).texto().contains("10 min"));
        for (desenlace, estado) in [
            (Desenlace::Caducada, EstadoPeticion::Caducada),
            (Desenlace::Cancelada, EstadoPeticion::Cancelada),
            (Desenlace::Cortada, EstadoPeticion::Cortada),
        ] {
            let salida = desenlace.salida(10);
            assert_eq!(salida.estado, estado);
            assert!(matches!(
                salida.mensaje(1, 2),
                MensajePuertaServidor::Resultado { estado: e, .. } if e == estado
            ));
        }
    }

    #[test]
    fn el_resultado_de_lo_deliberado_sale_de_como_acabo() {
        let ok = RespuestaHerramienta {
            texto: String::new(),
            datos: Value::Null,
            codigo_salida: Some(0),
            bytes_devueltos: 0,
            tapados: 0,
        };
        let falla = RespuestaHerramienta {
            codigo_salida: Some(2),
            ..ok.clone()
        };
        assert_eq!(Desenlace::Hecha(ok).de_ejecucion(), EjecucionResultado::Ok);
        assert_eq!(
            Desenlace::Hecha(falla).de_ejecucion(),
            EjecucionResultado::Error
        );
        assert_eq!(
            Desenlace::Fallida(ErrorPuerta::nuevo(CodigoError::PlazoAgotado, "x")).de_ejecucion(),
            EjecucionResultado::Error
        );
        for desenlace in [
            Desenlace::Cortada,
            Desenlace::Cancelada,
            Desenlace::Caducada,
        ] {
            assert_eq!(desenlace.de_ejecucion(), EjecucionResultado::Cancelada);
        }
    }

    #[test]
    fn un_texto_de_la_lista_va_tapado_en_una_linea_y_acotado() {
        let secreto = format!("ghp_{}", "a".repeat(40));
        let texto = format!(
            "curl -H 'Authorization: {secreto}'\nrm -rf /\u{202e}x {}",
            "y".repeat(5000)
        );
        let visible = linea_visible(&texto, MAX_RESUMEN_LISTA);
        assert!(!visible.contains(&secreto), "{visible}");
        assert!(!visible.contains('\n'));
        assert!(!visible.contains('\u{202e}'));
        assert!(visible.len() <= MAX_RESUMEN_LISTA, "{}", visible.len());
    }

    #[test]
    fn el_detalle_enseña_lo_raro_en_vez_de_esconderlo() {
        let orden = "echo hola\n\tdos\u{1b}[31m\u{202e}fin\u{7}";
        let visible = visible_para_persona(orden);
        assert_eq!(visible, "echo hola\n\tdos\u{fffd}[31m\u{fffd}fin\u{fffd}");
        // Lo normal pasa tal cual.
        assert_eq!(visible_para_persona("ñandú ✓ 日本"), "ñandú ✓ 日本");
    }

    #[test]
    fn el_motivo_se_sanea_y_se_acota() {
        assert_eq!(sanear_motivo(None), None);
        assert_eq!(sanear_motivo(Some("   ")), None);
        assert_eq!(
            sanear_motivo(Some("usa reload\u{1b}[2J, no restart\n\n")),
            Some("usa reload[2J, no restart".to_string())
        );
        let largo = sanear_motivo(Some(&"ñ".repeat(2000))).unwrap();
        assert_eq!(largo.chars().count(), MAX_MOTIVO_CARACTERES);
    }

    #[test]
    fn los_textos_cortos_de_la_actividad_siguen_el_formato_del_informe() {
        assert_eq!(texto_duracion(Duration::from_millis(200)), "0,2 s");
        assert_eq!(texto_duracion(Duration::from_secs(12)), "12 s");
        assert_eq!(texto_duracion(Duration::from_secs(64)), "1 min 4 s");
        assert_eq!(texto_bytes(312), "312 B");
        assert_eq!(texto_bytes(3174), "3,1 KiB");
        assert_eq!(texto_bytes(2 * 1024 * 1024), "2,0 MiB");
        let con_codigo = RespuestaHerramienta {
            texto: String::new(),
            datos: Value::Null,
            codigo_salida: Some(0),
            bytes_devueltos: 100,
            tapados: 0,
        };
        assert_eq!(
            resumen_de_actividad(
                EstadoPeticion::Hecha,
                Some(&con_codigo),
                None,
                Duration::from_millis(200)
            ),
            "0 · 0,2 s"
        );
        let sin_codigo = RespuestaHerramienta {
            codigo_salida: None,
            bytes_devueltos: 3174,
            ..con_codigo
        };
        assert_eq!(
            resumen_de_actividad(
                EstadoPeticion::Hecha,
                Some(&sin_codigo),
                None,
                Duration::ZERO
            ),
            "3,1 KiB"
        );
        assert_eq!(
            resumen_de_actividad(
                EstadoPeticion::Fallida,
                None,
                Some(CodigoError::FicheroSensible),
                Duration::ZERO
            ),
            "fichero_sensible"
        );
    }

    #[test]
    fn la_accion_de_la_deliberacion_es_determinista_y_lleva_el_id() {
        let a =
            accion_de_deliberacion("claude", "ejecutar", "systemctl restart nginx", "web-01", 5);
        assert_eq!(
            a,
            "agente claude: ejecutar systemctl restart nginx → web-01 (#5)"
        );
        // Misma petición, mismo texto; otra petición, otro texto aunque el
        // resumen coincida.
        assert_eq!(
            a,
            accion_de_deliberacion("claude", "ejecutar", "systemctl restart nginx", "web-01", 5)
        );
        assert_ne!(
            a,
            accion_de_deliberacion("claude", "ejecutar", "systemctl restart nginx", "web-01", 6)
        );
        // Lo largo y lo raro del resumen no rompe la línea.
        let larga = accion_de_deliberacion(
            "claude",
            "ejecutar",
            &format!("x\n{}", "y".repeat(900)),
            "web-01",
            5,
        );
        assert!(!larga.contains('\n'));
        assert!(larga.len() < 200, "{}", larga.len());
    }

    #[test]
    fn el_objetivo_de_una_accion_de_servicio_lleva_su_tipo() {
        use magi_nucleo::servicios::TipoObjetivo;
        let casos = [
            ("nginx.service", TipoObjetivo::Unidad, "nginx.service"),
            ("backup.timer", TipoObjetivo::Timer, "backup.timer"),
            ("contenedor:web-app", TipoObjetivo::Contenedor, "web-app"),
            ("proyecto: tienda", TipoObjetivo::Proyecto, "tienda"),
            ("unidad:sshd.service", TipoObjetivo::Unidad, "sshd.service"),
        ];
        for (texto, tipo, nombre) in casos {
            let objetivo = objetivo_de_servicio(texto).unwrap();
            assert_eq!(
                (objetivo.tipo, objetivo.nombre.as_str()),
                (tipo, nombre),
                "{texto}"
            );
        }
        for malo in [
            "",
            "nginx",
            "ng inx",
            "x;rm -rf /",
            "contenedor:",
            "../etc",
            "a\nb",
        ] {
            let error = objetivo_de_servicio(malo).unwrap_err();
            assert_eq!(error.codigo, CodigoError::PeticionInvalida, "{malo:?}");
        }
    }

    #[test]
    fn la_lectura_de_un_sensible_se_prepara_con_la_ruta_y_el_tope_de_la_evaluacion() {
        use crate::agentes::modos::{Clase, Herramienta, Requisito};
        let admision = Admision {
            herramienta: Herramienta::LeerFichero,
            host: None,
            modo: Some(ModoAgente::ConAprobacion),
            clase: Clase::Sensible,
            sensibles: true,
            requisito: Requisito {
                aprobacion: true,
                ..Requisito::default()
            },
            libre: None,
            ruta: Some("/srv/app/.env".to_string()),
            tope_kib: 64,
            lineas: 0,
            plazo: Duration::ZERO,
        };
        let mensaje = MensajePuertaCliente::LeerFichero {
            id: 1,
            host: "db-01".into(),
            ruta: "/srv/app//.env".into(),
            desde: 10,
            tope: Some(64),
        };
        // La ruta y el tope son los que validó la evaluación, no los del agente.
        match solicitud_de(&mensaje, &admision).unwrap() {
            Solicitud::Leer {
                ruta,
                desde,
                tope_kib,
            } => assert_eq!((ruta.as_str(), desde, tope_kib), ("/srv/app/.env", 10, 64)),
            otra => panic!("{otra:?}"),
        }
        let sin_ruta = Admision {
            ruta: None,
            ..admision
        };
        assert_eq!(
            solicitud_de(&mensaje, &sin_ruta).unwrap_err().codigo,
            CodigoError::PeticionInvalida
        );
    }

    #[test]
    fn lo_que_se_dice_al_denegar_al_aprobar_habla_de_modos() {
        for codigo in [
            CodigoError::SinPermiso,
            CodigoError::ClaveNoValida,
            CodigoError::HostNoDisponible,
            CodigoError::NivelInsuficiente,
            CodigoError::RutaProtegida,
            CodigoError::FicheroSensible,
        ] {
            let texto = mensaje_de_denegacion(codigo);
            for viejo in ["ficha", "permiso", "nivel", "«sensibles»"] {
                assert!(!texto.contains(viejo), "{codigo:?}: {texto}");
            }
        }
        assert!(mensaje_de_denegacion(CodigoError::NivelInsuficiente).contains("modo"));
        assert!(mensaje_de_denegacion(CodigoError::SinPermiso).contains("modo"));
    }

    // ------------------------------------------------------- vía libre

    fn remota_de_prueba() -> PeticionRemota {
        let mut host = crate::modelo::host_de_prueba();
        host.id = 1;
        host.nombre = "web-01".to_string();
        PeticionRemota {
            puerta_id: 1,
            identidad: IdentidadAgente {
                nombre: "claude".to_string(),
                prefijo_clave: "magi_ag_AbCd".to_string(),
                cliente: ClientePuerta::Mcp,
            },
            host,
            hosts: HashMap::new(),
            config: crate::config::SeccionAgentes::default(),
            modo: ModoAgente::Libre,
            sensibles: true,
            patrones_sensibles: Vec::new(),
        }
    }

    fn preparada(plan: PlanPeticion, sudo: NecesidadSudo) -> PeticionPreparada {
        PeticionPreparada {
            plan,
            herramienta: "ejecutar",
            resumen: String::new(),
            detalle: puerta_servicio::detalle_base(&remota_de_prueba(), "ejecutar"),
            sudo,
            deliberacion: None,
        }
    }

    fn orden(sudo: bool) -> PlanPeticion {
        PlanPeticion::Orden(puerta_acciones::PlanOrden {
            orden: (!sudo).then(|| "touch /tmp/x".to_string()),
            argv: sudo.then(|| vec!["true".to_string()]),
            sudo,
            plazo: Duration::from_secs(30),
            bloqueo: None,
        })
    }

    fn escritura(con_sudo: bool) -> PlanPeticion {
        PlanPeticion::Escritura(puerta_acciones::PlanEscritura {
            ruta: "~/x".to_string(),
            real: "/home/usuario/x".to_string(),
            contenido: "hola\n".to_string(),
            crear: true,
            existente: None,
            con_sudo,
            sha256_nuevo: "0".repeat(64),
            marca: super::super::puerta_escritura::MarcaSustitucion::default(),
        })
    }

    fn servicio() -> PlanPeticion {
        PlanPeticion::Servicio(puerta_acciones::PlanServicio {
            objetivo: Objetivo {
                tipo: crate::protocolo::TipoObjetivo::Unidad,
                nombre: "nginx.service".to_string(),
            },
            accion: Accion::Reiniciar,
        })
    }

    fn snippet(comando: &str) -> PlanPeticion {
        PlanPeticion::Snippet(puerta_acciones::PlanSnippet {
            snippet_id: 3,
            nombre: "limpiar".to_string(),
            comando: comando.to_string(),
            critico: true,
            timeout_seg: 60,
            lleva_sudo: modos::snippet_lleva_sudo(comando),
            bloqueo: None,
        })
    }

    fn lectura() -> PlanPeticion {
        PlanPeticion::Lectura(puerta_acciones::PlanLectura {
            ruta: "~/.env".to_string(),
            real: "/home/usuario/.env".to_string(),
            desde: 0,
            tope_kib: 64,
        })
    }

    #[test]
    fn sin_la_contrasena_guardada_la_peticion_espera_a_la_persona() {
        let rechazada =
            ErrorPuerta::nuevo(CodigoError::FalloRemoto, "x").con_causa(CausaError::ClaveRechazada);
        assert!(falta_la_clave(&rechazada));
        assert!(falta_la_clave(&ErrorPuerta::nuevo(
            CodigoError::NecesitaSudo,
            "x"
        )));
        // Otro fallo (el host no responde, la vía acabó) va al agente.
        assert!(!falta_la_clave(&ErrorPuerta::nuevo(
            CodigoError::HostInalcanzable,
            "x"
        )));
        assert!(!falta_la_clave(
            &ErrorPuerta::nuevo(CodigoError::FalloRemoto, "x")
                .con_causa(CausaError::BloqueoPerdido)
        ));
    }

    #[test]
    fn con_via_libre_corre_ya_lo_que_no_usa_sudo_y_lo_demas_pide_el_permiso() {
        assert_eq!(ruta_libre(false, false), RutaLibre::Ya);
        assert_eq!(ruta_libre(false, true), RutaLibre::Ya);
        assert_eq!(ruta_libre(true, true), RutaLibre::ConPermiso);
        assert_eq!(ruta_libre(true, false), RutaLibre::PidePermiso);
    }

    /// Hallazgo 30: lo que correría ya en un host que ha ganado verificaciones
    /// previas va con aprobación (y delibera); lo que ya pasa por la persona
    /// sigue su camino.
    #[test]
    fn con_verificaciones_nuevas_nada_corre_sin_aprobacion() {
        assert_eq!(
            tras_las_verificaciones(RutaLibre::Ya, true),
            RutaLibre::ConVerificaciones
        );
        assert_eq!(tras_las_verificaciones(RutaLibre::Ya, false), RutaLibre::Ya);
        for ruta in [RutaLibre::ConPermiso, RutaLibre::PidePermiso] {
            assert_eq!(tras_las_verificaciones(ruta, true), ruta);
            assert_eq!(tras_las_verificaciones(ruta, false), ruta);
        }
    }

    /// Informe §7.6: `ejecutar` con sudo, una escritura que lo necesita, una
    /// acción que lo necesita (aunque sea con NOPASSWD) y un snippet cuyo
    /// comando lo lleva.
    #[test]
    fn lo_que_va_con_sudo_por_magi_es_lo_del_informe() {
        let casos = [
            (orden(false), NecesidadSudo::No, false),
            (orden(true), NecesidadSudo::ConClave, true),
            (orden(true), NecesidadSudo::SinClave, true),
            (escritura(false), NecesidadSudo::No, false),
            (escritura(true), NecesidadSudo::SinClave, true),
            (servicio(), NecesidadSudo::No, false),
            (servicio(), NecesidadSudo::SinClave, true),
            (servicio(), NecesidadSudo::ConClave, true),
            (snippet("rm -rf ~/.cache/pseudo"), NecesidadSudo::No, false),
            (
                snippet("sudo systemctl restart nginx"),
                NecesidadSudo::No,
                true,
            ),
            (lectura(), NecesidadSudo::No, false),
        ];
        for (plan, sudo, usa) in casos {
            let preparada = preparada(plan, sudo);
            assert_eq!(preparada.usa_sudo(), usa, "{:?}", preparada.plan);
        }
    }

    #[test]
    fn el_bloqueo_se_fija_solo_en_lo_que_corre_sin_sudo() {
        let bloqueo_de = |preparada: &PeticionPreparada| match &preparada.plan {
            PlanPeticion::Orden(plan) => plan.bloqueo,
            PlanPeticion::Snippet(plan) => plan.bloqueo,
            _ => None,
        };
        for (plan, esperado) in [
            (orden(false), Some(Bloqueo::Setpriv)),
            (orden(true), None),
            (snippet("uptime"), Some(Bloqueo::Setpriv)),
            (snippet("sudo reboot"), None),
            (escritura(false), None),
            (servicio(), None),
        ] {
            let mut preparada = preparada(plan, NecesidadSudo::No);
            preparada.fijar_bloqueo(Bloqueo::Setpriv);
            assert_eq!(bloqueo_de(&preparada), esperado, "{:?}", preparada.plan);
        }
        // Sin bloqueo (aceptado al abrir), la orden también va por la vía libre.
        let mut libre = preparada(orden(false), NecesidadSudo::No);
        libre.fijar_bloqueo(Bloqueo::No);
        assert_eq!(bloqueo_de(&libre), Some(Bloqueo::No));
    }

    #[test]
    fn lo_hecho_por_la_via_libre_se_cuenta_por_su_plan() {
        let hecho = |plan| hecho_de(Some(&preparada(plan, NecesidadSudo::No)));
        assert_eq!(hecho(orden(false)), Hecho::OrdenLibre);
        assert_eq!(hecho(orden(true)), Hecho::Orden);
        // La ruta real: la que abre Archivos desde el resumen.
        assert_eq!(
            hecho(escritura(true)),
            Hecho::Escritura("/home/usuario/x".to_string())
        );
        assert_eq!(
            hecho(servicio()),
            Hecho::Accion("nginx.service reiniciar".to_string())
        );
        assert_eq!(
            hecho(snippet("uptime")),
            Hecho::Snippet("limpiar".to_string())
        );
        assert_eq!(hecho(lectura()), Hecho::Lectura);
        // Una orden de lectura (sin plan).
        assert_eq!(hecho_de(None), Hecho::Lectura);
    }

    #[test]
    fn aligerar_vacia_el_contenido_y_deja_lo_demas() {
        let mensaje = MensajePuertaCliente::EscribirFichero {
            id: 3,
            host: "web-01".into(),
            ruta: "/etc/x".into(),
            contenido: "z".repeat(1000),
            crear: true,
        };
        match aligerar(&mensaje) {
            MensajePuertaCliente::EscribirFichero {
                id,
                host,
                ruta,
                contenido,
                crear,
            } => {
                assert_eq!(
                    (id, host.as_str(), ruta.as_str(), crear),
                    (3, "web-01", "/etc/x", true)
                );
                assert!(contenido.is_empty());
            }
            otro => panic!("{otro:?}"),
        }
        let orden = MensajePuertaCliente::Hosts { id: 1 };
        assert_eq!(aligerar(&orden), orden);
    }

    #[test]
    fn un_detalle_enorme_cabe_en_un_mensaje() {
        let mut diff = String::new();
        while diff.len() < 2 * 1024 * 1024 {
            diff.push_str("+línea \"con\" comillas y\ttabuladores\n");
        }
        let detalle = DetallePeticionAgente {
            ruta_real: None,
            peticion: 1 << 50,
            agente: "claude".into(),
            host_id: 1,
            host: "web-01".into(),
            herramienta: "escribir_fichero".into(),
            modo: "operar".into(),
            creada_epoca: 1,
            caduca_epoca: 2,
            sudo: NecesidadSudo::No,
            orden: None,
            plazo_seg: None,
            ruta: Some("/etc/x".into()),
            cabecera: None,
            diff: Some(diff),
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
        };
        let acotado = acotar_detalle(detalle);
        let codificado = crate::protocolo::codificar(&MensajeServidor::DetallePeticion {
            peticion_id: 1,
            detalle: Some(acotado),
        })
        .unwrap();
        assert!(codificado.len() < LINEA_MAXIMA, "{}", codificado.len());
    }
}
