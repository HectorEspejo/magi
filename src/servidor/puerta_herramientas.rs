//! Las herramientas de la puerta que tocan un host: lo que `evaluar` del
//! núcleo de la puerta (`servidor/puerta.rs`) ya dejó pasar. Todo lo remoto va
//! por el pool (`conexion_para_canal`), sin diálogos, con plazo, y todo lo que
//! vuelve al agente pasa por `agentes::salida::salida_para_agente`.
//!
//! Este módulo reúne lo común y reexporta las herramientas, que viven en dos
//! ficheros: `puerta_sftp` (listar y leer) y `puerta_exec` (estado, logs,
//! servicios y órdenes de lectura). Las órdenes de lectura pasan por
//! [`ejecutar_lectura`], que con vía libre en el host las corre bajo el bloqueo.
//!
//! **Lo que ve el agente nunca lleva datos del inventario** (D478): los textos
//! de error de la conexión incluyen la dirección real del host («huella
//! desconocida de 192.0.2.10 en known_hosts»), así que aquí se traducen a
//! mensajes constantes y nunca se reenvía el texto original.

use std::collections::HashMap;
use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::Mutex;

use crate::agentes::herramientas::{ErrorPuerta, PeticionRemota, RespuestaHerramienta};
use crate::agentes::protocolo::{ClientePuerta, CodigoError};
use crate::modelo::Host;

use super::conexiones::{conexion_para_canal, ConexionTomada, PoliticaConexion, UsoCanal};
use super::EstadoServidor;

pub(super) use super::puerta_exec::{estado_host, logs, servicios};
pub(super) use super::puerta_sftp::{leer_fichero, listar_directorio};

pub(super) type Estado = Arc<Mutex<EstadoServidor>>;
pub(super) type Resultado = Result<RespuestaHerramienta, ErrorPuerta>;

/// `ejecutar` con una orden de lectura (`puerta_exec::ejecutar_lectura`). Con
/// vía libre en el host (decisión de Hector del 19 dic 2026), la orden corre
/// también bajo el bloqueo (`setpriv` o `python3`), como una libre
/// (`puerta_exec::ejecutar_lectura_con_bloqueo`), y con el turno de lectura del
/// cerrojo de sudo del host, que se conserva hasta que acaba el `exec`: así
/// tampoco corre mientras MAGI usa la contraseña de sudo de la persona en el
/// host. Si el cerrojo no llega a tiempo, `ocupado` sin ejecutar nada. Sin vía
/// libre con bloqueo, como siempre. Ni REGISTRO, ni la actividad, ni el resto
/// de la lectura cambian: sigue siendo una lectura. Si el bloqueo ya no está
/// (salida 90), se le dice a la vía libre como con una orden libre
/// (`puerta_libre::bloqueo_perdido`: el host queda suspendido y suelta su
/// permiso de sudo; revisión de cierre de la 18b, L9).
pub(super) async fn ejecutar_lectura(
    estado: &Estado,
    peticion: &PeticionRemota,
    orden: &str,
    plazo: Duration,
) -> Resultado {
    let host = &peticion.host;
    match super::puerta_libre::lectura_con_bloqueo(estado, host.id, &host.nombre).await? {
        Some((bloqueo, turno)) => {
            let resultado = super::puerta_exec::ejecutar_lectura_con_bloqueo(
                estado, peticion, orden, plazo, bloqueo,
            )
            .await;
            if let Err(error) = &resultado {
                if error.causa == Some(crate::agentes::herramientas::CausaError::BloqueoPerdido) {
                    super::puerta_libre::bloqueo_perdido(&mut *estado.lock().await, host.id);
                }
            }
            // El turno, hasta que acaba el `exec` (y la conexión ya se soltó).
            drop(turno);
            resultado
        }
        None => super::puerta_exec::ejecutar_lectura(estado, peticion, orden, plazo).await,
    }
}

/// Mensajes constantes para el agente: dicen qué puede hacer, sin direcciones,
/// usuarios, puertos, rutas de claves ni identidades.
pub(super) const MENSAJE_HUELLA: &str = "La huella de ese host no está aceptada en MAGI, o ha cambiado. Pide a la persona que se conecte una vez al host desde MAGI y la revise.";
pub(super) const MENSAJE_FRASE: &str = "La clave de ese host necesita su frase y MAGI no puede pedirla desde aquí. Pide a la persona que la cargue en su agente SSH o que se conecte una vez al host desde MAGI.";
/// Lo que hay que hacer de verdad sin credenciales (D503): guardar la contraseña
/// en el llavero o usar una clave. Conectarse desde MAGI solo sirve con
/// `multiplexar`: sin él, la conexión de una pestaña no entra en el pool.
pub(super) const MENSAJE_CREDENCIALES: &str = "MAGI no tiene credenciales válidas para ese host (la contraseña no está en el llavero, no vale, o la línea de órdenes no llega al llavero). Usa las herramientas MCP; si no basta, pide a la persona que guarde la contraseña en el llavero o use una clave (conectarse desde MAGI solo sirve con multiplexar).";
pub(super) const MENSAJE_INALCANZABLE: &str =
    "El host no responde ahora mismo. No insistas: prueba más tarde o avisa a la persona.";
pub(super) const MENSAJE_FALLO_CONEXION: &str =
    "MAGI no pudo abrir una conexión con ese host. Avisa a la persona.";

// ------------------------------------------- comprobación al conectar (R-1)

/// Lo que comprueba una lectura directa de la puerta (las que no pasan por el
/// registro de peticiones ni por la aprobación) en cuanto tiene su conexión con
/// el host y antes de lanzar nada en él (R-1 de la revisión del Sprint 1 de la
/// 18b): que la clave de la sesión sigue siendo la vigente y el host sigue
/// cubierto por algún modo y sin `sin-agentes` (`puerta::comprobar_cobertura`).
/// Conectar puede tardar (el plazo de la conexión, el llavero de `magi mcp`), y
/// quitar el modo o poner `sin-agentes` mientras tanto vale desde ese momento.
/// Una sola vez por lectura: en la primera conexión que toma.
#[derive(Clone)]
struct ComprobarAlConectar {
    clave: super::puerta::IdClave,
    hash_clave: Arc<str>,
    hecha: Arc<AtomicBool>,
}

tokio::task_local! {
    /// La comprobación de la lectura directa que corre en esta tarea, si la hay.
    /// Solo la ponen las lecturas directas ([`con_comprobacion_al_conectar`]): lo
    /// aprobado y la preparación de lo que pide aprobación no la llevan (lo
    /// aprobado se comprueba una vez antes de lanzar su plan, y lo que ya se lanzó
    /// termina con su plazo).
    static AL_CONECTAR: ComprobarAlConectar;
}

/// Corre una lectura directa (`puerta::ejecutar_remota`) con la comprobación de
/// cobertura en cuanto tome su primera conexión con el host ([`tomar_conexion`]
/// o el canal SFTP de `puerta_sftp::Contexto::abrir`). Las herramientas no
/// cambian: lo que validan antes de conectar (y lo que falla sin llegar a
/// conectar) sigue igual, sin abrir ninguna conexión.
pub(super) async fn con_comprobacion_al_conectar<F: Future>(
    clave: super::puerta::IdClave,
    hash_clave: &str,
    lectura: F,
) -> F::Output {
    let comprobacion = ComprobarAlConectar {
        clave,
        hash_clave: Arc::from(hash_clave),
        hecha: Arc::new(AtomicBool::new(false)),
    };
    AL_CONECTAR.scope(comprobacion, lectura).await
}

/// Si la tarea es una lectura directa que aún no comprobó su cobertura, la
/// comprueba ahora (con la conexión con `host_id` ya hecha). Fuera de una
/// lectura directa no hace nada. Solo cuenta como hecha si pasó: una que no pasa
/// se vuelve a mirar en la siguiente conexión (si la herramienta siguiera).
pub(super) async fn comprobar_al_conectar(
    estado: &Estado,
    host_id: i64,
) -> Result<(), ErrorPuerta> {
    let Ok(comprobacion) = AL_CONECTAR.try_with(Clone::clone) else {
        return Ok(());
    };
    if comprobacion.hecha.load(Ordering::SeqCst) {
        return Ok(());
    }
    super::puerta::comprobar_cobertura(
        estado,
        comprobacion.clave,
        &comprobacion.hash_clave,
        host_id,
    )
    .await?;
    comprobacion.hecha.store(true, Ordering::SeqCst);
    Ok(())
}

/// Toma una conexión del pool para una herramienta de la puerta: **sin
/// diálogos** (política no interactiva con la conexión de la puerta como
/// solicitante: solo el diálogo del llavero llega al cliente de la puerta, y
/// huella, frase y contraseña se descartan). Quien la toma la suelta con
/// `soltar().await` en TODAS las ramas, por identidad.
///
/// Un host que acaba de fallar de una forma que no cambia sola (no responde,
/// huella o frase sin aceptar, sin credenciales) no se vuelve a intentar durante
/// [`TTL_FALLO`]: se devuelve el mismo error al instante (ver
/// [`fallo_reciente`]).
///
/// En una lectura directa, con la conexión ya tomada, comprueba antes de
/// devolverla que el host sigue cubierto ([`comprobar_al_conectar`]): si no, la
/// suelta y da el error que daría una petición nueva, sin lanzar nada.
pub(super) async fn tomar_conexion(
    estado: &Estado,
    peticion: &PeticionRemota,
    uso: UsoCanal,
) -> Result<ConexionTomada, ErrorPuerta> {
    tomar_conexion_para(
        estado,
        &peticion.host,
        &peticion.hosts,
        Some(peticion.puerta_id),
        uso,
    )
    .await
}

/// Como [`tomar_conexion`], para lo que la puerta hace en un host sin una
/// petición detrás o con otro solicitante (la vía libre, Fase 18b: preparar el
/// host y las fotos de antes y de después). La conexión es igual de **no
/// interactiva**: el `solicitante` solo puede recibir `PideLlavero`, que nunca
/// abre un diálogo (huella, frase y contraseña se descartan). Puede ser:
///
/// - una conexión de la puerta (`magi mcp`), como en [`tomar_conexion`]: el
///   llavero lo resuelve `magi mcp` si tiene una llamada en vuelo
///   (`puerta::destino_de_dialogo`);
/// - una ventana (la que prepara la vía libre con `PrepararLibre`): el
///   llavero lo resuelve ella, sin diálogo, como en una operación masiva;
/// - nadie (`None`: el cierre sin una conexión `magi mcp` viva), que solo
///   puede usar el pool o claves.
///
/// Comparte la caché de fallos con [`tomar_conexion`] (`sin_credenciales` solo
/// se recuerda si lo provocó `magi mcp`: ni una ventana ni nadie dicen nada de
/// lo que haría su llavero) y la comprobación de cobertura de una lectura
/// directa. Sin plazo propio más allá de los de la conexión no interactiva:
/// quien necesite uno menor (preparar, 10 s para todo) la envuelve.
pub(super) async fn tomar_conexion_para(
    estado: &Estado,
    host: &Host,
    hosts: &HashMap<i64, Host>,
    solicitante: Option<u32>,
    uso: UsoCanal,
) -> Result<ConexionTomada, ErrorPuerta> {
    if let Some(error) = fallo_reciente(estado, host.id).await {
        return Err(error);
    }
    let (rutas, id_solicitud, control) = {
        let mut bloqueado = estado.lock().await;
        let id = bloqueado.siguiente_sesion_id;
        bloqueado.siguiente_sesion_id += 1;
        (
            bloqueado.rutas.clone(),
            id,
            bloqueado.puerta_control.clone(),
        )
    };
    // Registrada solo para saber si el llavero se aplazó (sin agente: muere con
    // su conexión y no se pregunta a otra).
    let guarda = control.registrar_llavero(id_solicitud, None);
    let politica = PoliticaConexion::NoInteractiva {
        solicitante,
        id_solicitud,
    };
    let resultado = conexion_para_canal(estado, host, hosts, &rutas, politica, uso)
        .await
        .map_err(|motivo| clasificar_error_conexion(&motivo));
    match &resultado {
        Ok(_) => olvidar_fallo(estado, host.id).await,
        // `magi mcp` ya no tenía la llamada (la abandonó su anfitrión) o nadie
        // pudo contestar: «aún no», no «no hay contraseña». No se recuerda: la
        // siguiente llamada vuelve a preguntar (D503).
        Err(error) if error.codigo == CodigoError::SinCredenciales && guarda.aplazada() => {}
        Err(error) => recordar_fallo_de(estado, host.id, error, solicitante).await,
    }
    drop(guarda);
    let tomada = resultado?;
    if let Err(error) = comprobar_al_conectar(estado, host.id).await {
        tomada.soltar().await;
        return Err(error);
    }
    Ok(tomada)
}

/// Lo que espera, como mucho, una petición aprobada a la siguiente llamada del
/// agente para pedir la contraseña del llavero (D503).
pub(super) const ESPERA_LLAVERO: Duration = Duration::from_secs(10 * 60);

/// Deja lista en el pool la conexión con el host de una petición que ya corre
/// sin una llamada del agente detrás (lo aprobado), **antes** de hacer su plan:
/// así el plan la encuentra hecha y no pide nada.
///
/// `magi mcp` solo puede aportar la contraseña del llavero con una llamada en
/// vuelo, y una persona puede aprobar entre dos llamadas del agente. Si el host
/// pide la contraseña y ninguna conexión `magi mcp` con su clave (`clave`)
/// tiene una llamada en vuelo, `sesiones::decidir` no la pide: la marca como
/// aplazada ([`super::puerta::destino_de_dialogo`]). Lo mismo si se la pide a
/// una conexión que el servidor aún cuenta con llamada pero que `magi mcp` ya
/// soltó: contesta `Llavero{aplazar}` y esa conexión deja de contar hasta su
/// siguiente llamada (`puerta::aplazar_llavero`). Entonces se espera a la
/// siguiente llamada del agente (como mucho [`ESPERA_LLAVERO`] desde el primer
/// aplazamiento) y se vuelve a intentar, ya con alguien a quien preguntar. Si no
/// llega ninguna, `sin_credenciales`, y ese fallo **no se recuerda** (no es que
/// no haya contraseña: nadie pudo darla). La espera la interrumpen la `X` y el
/// apagado, que abortan la tarea de la petición. Lo que no se aplaza falla y se
/// recuerda como en [`tomar_conexion`].
///
/// Solo para peticiones de `magi mcp`: la línea de órdenes nunca llega al
/// llavero (su plan da `sin_credenciales` como siempre).
pub(super) async fn preconectar(
    estado: &Estado,
    peticion: &PeticionRemota,
    clave: super::puerta::IdClave,
) -> Result<(), ErrorPuerta> {
    if let Some(error) = fallo_reciente(estado, peticion.host.id).await {
        return Err(error);
    }
    let espera = {
        let rutas = estado.lock().await.rutas.clone();
        super::puerta::gancho_de(&rutas)
            .map(|gancho| gancho.espera_llavero)
            .filter(|espera| !espera.is_zero())
            .unwrap_or(ESPERA_LLAVERO)
    };
    let mut limite: Option<tokio::time::Instant> = None;
    loop {
        let (rutas, id_solicitud, control) = {
            let mut bloqueado = estado.lock().await;
            let id = bloqueado.siguiente_sesion_id;
            bloqueado.siguiente_sesion_id += 1;
            (
                bloqueado.rutas.clone(),
                id,
                bloqueado.puerta_control.clone(),
            )
        };
        let guarda = control.registrar_llavero(id_solicitud, Some(clave));
        let politica = PoliticaConexion::NoInteractiva {
            solicitante: Some(peticion.puerta_id),
            id_solicitud,
        };
        let resultado = conexion_para_canal(
            estado,
            &peticion.host,
            &peticion.hosts,
            &rutas,
            politica,
            UsoCanal::Subsistema,
        )
        .await;
        let motivo = match resultado {
            Ok(tomada) => {
                tomada.soltar().await;
                olvidar_fallo(estado, peticion.host.id).await;
                return Ok(());
            }
            Err(motivo) => motivo,
        };
        let error = clasificar_error_conexion(&motivo);
        let aplazada = error.codigo == CodigoError::SinCredenciales && guarda.aplazada();
        drop(guarda);
        if !aplazada {
            recordar_fallo(estado, peticion.host.id, &error, peticion.puerta_id).await;
            return Err(error);
        }
        let limite = *limite.get_or_insert_with(|| tokio::time::Instant::now() + espera);
        if !super::puerta::esperar_llamada_mcp(estado, clave, limite).await {
            return Err(error);
        }
    }
}

// ------------------------------------------------- caché de fallos de conexión

/// Cuánto vale un fallo de conexión recordado: 30 s. Es lo que tarda un intento
/// contra un host que no contesta (el plazo de la conexión no interactiva) y
/// mantiene tomado el cerrojo de conexión del host: un agente que reintente sin
/// pausa tendría la cola ocupada para siempre y las conexiones de la persona al
/// mismo host esperarían detrás.
pub const TTL_FALLO: Duration = Duration::from_secs(30);

/// Lo que dura un fallo recordado, en milisegundos. Es [`TTL_FALLO`] salvo que
/// una prueba lo acorte con [`fijar_ttl_fallo_para_pruebas`].
static TTL_FALLO_MS: AtomicU64 = AtomicU64::new(30_000);

/// Para pruebas: cuánto duran los fallos recordados (en este proceso). No hay
/// otro uso: el servidor no lo toca.
#[doc(hidden)]
pub fn fijar_ttl_fallo_para_pruebas(ttl: Duration) {
    let milisegundos = u64::try_from(ttl.as_millis()).unwrap_or(u64::MAX);
    TTL_FALLO_MS.store(milisegundos, Ordering::SeqCst);
}

fn ttl_fallo() -> Duration {
    Duration::from_millis(TTL_FALLO_MS.load(Ordering::SeqCst))
}

/// ¿Es un fallo de los que no cambian solos en unos segundos? Solo esos se
/// recuerdan: un plazo del cerrojo o un fallo raro de la conexión sí pueden ser
/// pasajeros.
fn es_fallo_estable(codigo: CodigoError) -> bool {
    matches!(
        codigo,
        CodigoError::HostInalcanzable
            | CodigoError::HuellaPendiente
            | CodigoError::FrasePendiente
            | CodigoError::SinCredenciales
    )
}

/// El fallo de `host_id` anotado en `fallos` que sigue valiendo en `ahora`. Los
/// anotados hace `ttl` o más ya no valen y se quitan.
fn fallo_vigente(
    fallos: &mut HashMap<i64, (Instant, ErrorPuerta)>,
    host_id: i64,
    ahora: Instant,
    ttl: Duration,
) -> Option<ErrorPuerta> {
    let (cuando, error) = fallos.get(&host_id)?;
    if ahora.saturating_duration_since(*cuando) < ttl {
        return Some(error.clone());
    }
    fallos.remove(&host_id);
    None
}

/// ¿Se recuerda este fallo si lo provocó la conexión de la puerta `solicitante`
/// (`None` si ya no está)? `sin_credenciales` es el de la contraseña del llavero:
/// solo `magi mcp` la puede aportar. Si el fallo lo provocó `magi agente`, que
/// nunca tiene llavero (a ella ni se le preguntó), no dice nada de lo que haría
/// `magi mcp`: recordarlo 30 s se lo serviría a `magi mcp` y a los demás agentes
/// sin dejarles ni intentarlo. Los demás fallos estables (huella, frase, host que
/// no responde) no dependen de quién pregunta.
fn se_recuerda_para(codigo: CodigoError, solicitante: Option<ClientePuerta>) -> bool {
    codigo != CodigoError::SinCredenciales || solicitante == Some(ClientePuerta::Mcp)
}

/// Anota un fallo de conexión de `host_id` (si es de los estables). Con más de
/// 256 anotados se tiran los vencidos: hay una por host del inventario y esto
/// solo acota lo que un inventario enorme podría acumular.
fn anotar_fallo(
    fallos: &mut HashMap<i64, (Instant, ErrorPuerta)>,
    host_id: i64,
    error: &ErrorPuerta,
    ahora: Instant,
    ttl: Duration,
) {
    if !es_fallo_estable(error.codigo) {
        return;
    }
    if fallos.len() >= 256 {
        fallos.retain(|_, (cuando, _)| ahora.saturating_duration_since(*cuando) < ttl);
    }
    fallos.insert(host_id, (ahora, error.clone()));
}

/// El último fallo de conexión de la puerta con el host, si es de hace menos de
/// [`TTL_FALLO`] y de los que no cambian solos. Si el host tiene una entrada en
/// el pool (alguien consiguió conectar con él, quizá la persona desde una
/// ventana), no vale: se intenta de nuevo.
pub(super) async fn fallo_reciente(estado: &Estado, host_id: i64) -> Option<ErrorPuerta> {
    let mut bloqueado = estado.lock().await;
    if bloqueado.pool.tiene(host_id) {
        bloqueado.puerta_fallos.remove(&host_id);
        return None;
    }
    fallo_vigente(
        &mut bloqueado.puerta_fallos,
        host_id,
        Instant::now(),
        ttl_fallo(),
    )
}

/// Recuerda que la conexión con el host acaba de fallar así, al intentarla la
/// conexión de la puerta `puerta_id` (ver [`se_recuerda_para`]).
pub(super) async fn recordar_fallo(
    estado: &Estado,
    host_id: i64,
    error: &ErrorPuerta,
    puerta_id: u32,
) {
    recordar_fallo_de(estado, host_id, error, Some(puerta_id)).await;
}

/// Como [`recordar_fallo`], con el solicitante de [`tomar_conexion_para`]: una
/// ventana o nadie cuentan como una conexión de la puerta que ya no está.
async fn recordar_fallo_de(
    estado: &Estado,
    host_id: i64,
    error: &ErrorPuerta,
    solicitante: Option<u32>,
) {
    let mut bloqueado = estado.lock().await;
    let solicitante = solicitante
        .and_then(|id| bloqueado.puertas.get(&id))
        .map(|conexion| conexion.identidad.cliente);
    if !se_recuerda_para(error.codigo, solicitante) {
        return;
    }
    anotar_fallo(
        &mut bloqueado.puerta_fallos,
        host_id,
        error,
        Instant::now(),
        ttl_fallo(),
    );
}

/// Se consiguió una conexión con el host: el fallo recordado ya no vale.
pub(super) async fn olvidar_fallo(estado: &Estado, host_id: i64) {
    estado.lock().await.puerta_fallos.remove(&host_id);
}

// ------------------------------------------------------ tamaño de las respuestas

/// Presupuesto de JSON de una respuesta (texto y datos juntos, ya escapados): el
/// mensaje entero no puede pasar de `LINEA_MAXIMA` (4 MiB), y el contenido de un
/// host va dos veces, en el texto y en los datos. Con el escapado (cada salto de
/// línea o comilla ocupa el doble) un `tope_salida_kib` alto puede pasarse.
pub(super) const PRESUPUESTO_JSON: usize = 3 * 1024 * 1024;

/// Lo que ocupa una cadena en JSON.
pub(super) fn largo_json(texto: &str) -> usize {
    serde_json::to_string(texto).map_or(usize::MAX, |json| json.len())
}

/// Lo que ocupa en el mensaje de la puerta una respuesta: su texto y sus datos.
fn tamano_del_mensaje(respuesta: &RespuestaHerramienta) -> usize {
    let datos = serde_json::to_string(&respuesta.datos).map_or(usize::MAX, |json| json.len());
    largo_json(&respuesta.texto).saturating_add(datos)
}

/// Veces que se rehace una respuesta que no cabe, como mucho.
const MAX_INTENTOS_DE_ACOTADO: usize = 12;

/// Arma una respuesta y, si pasa de [`PRESUPUESTO_JSON`], la vuelve a armar con
/// un tope de salida menor hasta que quepa (`salida_para_agente` vuelve a
/// recortar lo que el host dio con el tope nuevo). `construir` recibe el tope en
/// KiB con el que armar la respuesta. Así `ejecutar`, `logs`, `servicios` y
/// `estado_host` nunca devuelven `demasiado_grande` por culpa de un
/// `tope_salida_kib` alto: el agente recibe menos, no un error.
pub(super) fn acotar_respuesta(
    tope_kib: usize,
    mut construir: impl FnMut(usize) -> RespuestaHerramienta,
) -> RespuestaHerramienta {
    let mut tope = tope_kib.max(1);
    let mut respuesta = construir(tope);
    for _ in 0..MAX_INTENTOS_DE_ACOTADO {
        let tamano = tamano_del_mensaje(&respuesta);
        if tamano <= PRESUPUESTO_JSON || tope == 1 {
            break;
        }
        // Proporcional al exceso (con un 10 % de holgura), y como poco, un KiB
        // menos: converge en dos o tres vueltas.
        let proporcional = tope.saturating_mul(PRESUPUESTO_JSON) / tamano;
        tope = (proporcional - proporcional / 10).clamp(1, tope - 1);
        respuesta = construir(tope);
    }
    respuesta
}

/// Traduce el texto de un fallo de conexión al código estable de la puerta,
/// con un mensaje CONSTANTE (el original lleva la dirección del host).
#[must_use]
pub(super) fn clasificar_error_conexion(motivo: &str) -> ErrorPuerta {
    let minusculas = motivo.to_lowercase();
    let contiene = |trozos: &[&str]| trozos.iter().any(|trozo| minusculas.contains(trozo));
    if contiene(&["huella"]) {
        return ErrorPuerta::nuevo(CodigoError::HuellaPendiente, MENSAJE_HUELLA);
    }
    if contiene(&["requiere frase", "frase incorrecta", "pide frase"]) {
        return ErrorPuerta::nuevo(CodigoError::FrasePendiente, MENSAJE_FRASE);
    }
    if contiene(&[
        magi_nucleo::conexion::cliente::SIN_CONTRASENA_EN_LLAVERO,
        "autenticación rechazada",
        "credenciales rechazadas",
        "usa contraseña",
        "ssh-add",
    ]) {
        return ErrorPuerta::nuevo(CodigoError::SinCredenciales, MENSAJE_CREDENCIALES);
    }
    if contiene(&[
        "tiempo",
        "timed out",
        "timeout",
        "rechazada",
        "refused",
        "no route",
        "unreachable",
        "no se pudo conectar",
        "no se pudo resolver",
        "resolve",
        "dns",
        "se cayó",
        "connection reset",
        "broken pipe",
        "eof",
        "no abrió el canal",
        "closed",
    ]) {
        return ErrorPuerta::nuevo(CodigoError::HostInalcanzable, MENSAJE_INALCANZABLE);
    }
    ErrorPuerta::nuevo(CodigoError::FalloRemoto, MENSAJE_FALLO_CONEXION)
}

/// Traduce el texto de un fallo de SFTP o de un canal ya abierto: ruta que no
/// existe, permiso denegado, conexión caída u otro fallo, con mensajes
/// constantes (el texto original puede llevar rutas del host).
#[must_use]
pub(super) fn clasificar_error_remoto(motivo: &str) -> ErrorPuerta {
    let minusculas = motivo.to_lowercase();
    let contiene = |trozos: &[&str]| trozos.iter().any(|trozo| minusculas.contains(trozo));
    if contiene(&[
        "no such file",
        "nosuchfile",
        "la ruta no existe",
        "no existe",
    ]) {
        return ErrorPuerta::nuevo(CodigoError::NoExiste, "Esa ruta no existe en el host.");
    }
    if contiene(&["permission denied", "permissiondenied", "permiso denegado"]) {
        return ErrorPuerta::nuevo(
            CodigoError::SinPermisoEnHost,
            "El usuario con el que MAGI entra en ese host no tiene permiso para eso.",
        );
    }
    if contiene(&[
        "no connection",
        "noconnection",
        "unexpectedeof",
        "unexpected eof",
        "broken pipe",
        "connection reset",
        "session closed",
        "sender dropped",
        "se cayó la conexión",
    ]) {
        return ErrorPuerta::nuevo(CodigoError::HostInalcanzable, MENSAJE_INALCANZABLE);
    }
    ErrorPuerta::nuevo(
        CodigoError::FalloRemoto,
        "El host devolvió un fallo y MAGI no pudo completar la petición.",
    )
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use serde_json::{json, Value};

    /// Ningún mensaje que ve el agente lleva direcciones, usuarios ni rutas.
    fn limpio(error: &ErrorPuerta) {
        for prohibido in [
            "192.0.2.",
            "usuario@",
            "known_hosts",
            "/home/",
            "id_ed25519",
            "ssh-add",
        ] {
            assert!(
                !error.mensaje.contains(prohibido),
                "{prohibido:?} en {:?}",
                error.mensaje
            );
        }
    }

    #[test]
    fn la_huella_pendiente_no_filtra_la_direccion() {
        for texto in [
            "huella desconocida de 192.0.2.10 en known_hosts; conéctate una vez con ↵",
            "huella cambiada de 192.0.2.10 (anterior SHA256:abc); conéctate una vez con ↵",
        ] {
            let error = clasificar_error_conexion(texto);
            assert_eq!(error.codigo, CodigoError::HuellaPendiente, "{texto}");
            assert_eq!(error.mensaje, MENSAJE_HUELLA);
            limpio(&error);
        }
    }

    #[test]
    fn la_frase_pendiente_no_filtra_la_ruta_de_la_clave() {
        let error = clasificar_error_conexion(
            "la clave /home/usuario/.ssh/id_ed25519 requiere frase y no hay diálogo posible; cárgala en el agente con ssh-add; conéctate una vez con ↵",
        );
        assert_eq!(error.codigo, CodigoError::FrasePendiente);
        limpio(&error);
        let incorrecta = clasificar_error_conexion("frase incorrecta tras 3 intentos en id_rsa");
        assert_eq!(incorrecta.codigo, CodigoError::FrasePendiente);
    }

    #[test]
    fn sin_credenciales_cubre_el_llavero_vacio_y_la_autenticacion_rechazada() {
        for texto in [
            "«web-01» usa contraseña y no hay ninguna guardada en el llavero; conéctate una vez con ↵ y marca «recordar»",
            "autenticación rechazada",
            "autenticación rechazada: agente y claves por defecto agotados",
            "la clave /home/usuario/.ssh/x no está cargada en el agente; ejecuta ssh-add",
        ] {
            let error = clasificar_error_conexion(texto);
            assert_eq!(error.codigo, CodigoError::SinCredenciales, "{texto}");
            assert_eq!(error.mensaje, MENSAJE_CREDENCIALES);
            limpio(&error);
        }
    }

    /// D503: el mensaje dice qué hacer de verdad. Con `multiplexar` apagado, la
    /// conexión de una pestaña no entra en el pool: «conéctate desde MAGI» a
    /// secas no sirve.
    #[test]
    fn sin_credenciales_dice_que_hacer_de_verdad() {
        for trozo in [
            "Usa las herramientas MCP",
            "guarde la contraseña en el llavero",
            "use una clave",
            "conectarse desde MAGI solo sirve con multiplexar",
        ] {
            assert!(MENSAJE_CREDENCIALES.contains(trozo), "{trozo}");
        }
        assert!(!MENSAJE_CREDENCIALES.contains("se conecte una vez al host desde MAGI"));
    }

    #[test]
    fn lo_que_no_responde_es_inalcanzable_y_lo_raro_es_fallo_remoto() {
        for texto in [
            "se agotó el tiempo de conexión con 192.0.2.10:22 (10 s)",
            "no se pudo conectar con 192.0.2.10:22: Connection refused (os error 111)",
            "el host no abrió el canal a tiempo",
            "failed to lookup address information: Name or service not known (dns)",
            "Connection reset by peer",
        ] {
            let error = clasificar_error_conexion(texto);
            assert_eq!(error.codigo, CodigoError::HostInalcanzable, "{texto}");
            limpio(&error);
        }
        let raro = clasificar_error_conexion("el host «web-01» no tiene identidad configurada");
        assert_eq!(raro.codigo, CodigoError::FalloRemoto);
        assert_eq!(raro.mensaje, MENSAJE_FALLO_CONEXION);
        limpio(&raro);
    }

    #[test]
    fn la_autenticacion_rechazada_no_se_confunde_con_la_conexion_rechazada() {
        assert_eq!(
            clasificar_error_conexion("autenticación rechazada").codigo,
            CodigoError::SinCredenciales
        );
        assert_eq!(
            clasificar_error_conexion("conexión rechazada").codigo,
            CodigoError::HostInalcanzable
        );
    }

    #[test]
    fn los_errores_de_sftp_se_traducen_sin_rutas() {
        for (texto, codigo) in [
            (
                "No such file (/home/usuario/secreto.txt)",
                CodigoError::NoExiste,
            ),
            ("la ruta no existe", CodigoError::NoExiste),
            (
                "Permission denied: /etc/shadow",
                CodigoError::SinPermisoEnHost,
            ),
            ("permiso denegado", CodigoError::SinPermisoEnHost),
            ("se cayó la conexión", CodigoError::HostInalcanzable),
            ("broken pipe", CodigoError::HostInalcanzable),
            (
                "algo inesperado en /home/usuario/x",
                CodigoError::FalloRemoto,
            ),
        ] {
            let error = clasificar_error_remoto(texto);
            assert_eq!(error.codigo, codigo, "{texto}");
            limpio(&error);
            assert!(!error.mensaje.contains("/etc/shadow"), "{}", error.mensaje);
        }
    }

    // ---- caché de fallos de conexión

    fn error_de(codigo: CodigoError) -> ErrorPuerta {
        ErrorPuerta::nuevo(codigo, "mensaje constante")
    }

    #[test]
    fn un_fallo_estable_se_devuelve_durante_el_ttl_y_despues_se_vuelve_a_intentar() {
        let mut fallos = HashMap::new();
        let inicio = Instant::now();
        let error = error_de(CodigoError::HostInalcanzable);
        anotar_fallo(&mut fallos, 7, &error, inicio, TTL_FALLO);
        // La segunda llamada, justo después: el mismo error, sin conectar.
        let casi = inicio + TTL_FALLO - Duration::from_millis(1);
        assert_eq!(fallo_vigente(&mut fallos, 7, casi, TTL_FALLO), Some(error));
        // Otro host no se ve afectado.
        assert_eq!(fallo_vigente(&mut fallos, 8, casi, TTL_FALLO), None);
        // A los 30 s ya no vale (se vuelve a intentar) y se quita.
        let pasado = inicio + TTL_FALLO;
        assert_eq!(fallo_vigente(&mut fallos, 7, pasado, TTL_FALLO), None);
        assert!(fallos.is_empty());
    }

    #[test]
    fn solo_los_fallos_que_no_cambian_solos_se_recuerdan() {
        let ahora = Instant::now();
        for codigo in [
            CodigoError::HostInalcanzable,
            CodigoError::HuellaPendiente,
            CodigoError::FrasePendiente,
            CodigoError::SinCredenciales,
        ] {
            let mut fallos = HashMap::new();
            anotar_fallo(&mut fallos, 1, &error_de(codigo), ahora, TTL_FALLO);
            assert_eq!(fallos.len(), 1, "{codigo:?}");
        }
        for codigo in [
            CodigoError::FalloRemoto,
            CodigoError::PlazoAgotado,
            CodigoError::NoExiste,
            CodigoError::SinPermisoEnHost,
        ] {
            let mut fallos = HashMap::new();
            anotar_fallo(&mut fallos, 1, &error_de(codigo), ahora, TTL_FALLO);
            assert!(fallos.is_empty(), "{codigo:?} no es estable");
        }
    }

    #[test]
    fn sin_credenciales_solo_se_recuerda_si_lo_provoco_magi_mcp() {
        // El llavero solo lo tiene `magi mcp`: lo que falla porque `magi agente`
        // no tiene ninguno no se le sirve a `magi mcp` durante 30 s.
        assert!(se_recuerda_para(
            CodigoError::SinCredenciales,
            Some(ClientePuerta::Mcp)
        ));
        assert!(!se_recuerda_para(
            CodigoError::SinCredenciales,
            Some(ClientePuerta::Cli)
        ));
        // Una conexión que ya no está no aportó ninguna contraseña.
        assert!(!se_recuerda_para(CodigoError::SinCredenciales, None));
        // Lo demás no depende de quién pregunta.
        for codigo in [
            CodigoError::HostInalcanzable,
            CodigoError::HuellaPendiente,
            CodigoError::FrasePendiente,
        ] {
            for cliente in [Some(ClientePuerta::Mcp), Some(ClientePuerta::Cli), None] {
                assert!(se_recuerda_para(codigo, cliente), "{codigo:?} {cliente:?}");
            }
        }
    }

    #[test]
    fn un_fallo_nuevo_sustituye_al_anterior_y_la_caché_no_crece_sin_tope() {
        let mut fallos = HashMap::new();
        let inicio = Instant::now();
        anotar_fallo(
            &mut fallos,
            1,
            &error_de(CodigoError::HuellaPendiente),
            inicio,
            TTL_FALLO,
        );
        anotar_fallo(
            &mut fallos,
            1,
            &error_de(CodigoError::SinCredenciales),
            inicio,
            TTL_FALLO,
        );
        assert_eq!(fallos[&1].1.codigo, CodigoError::SinCredenciales);
        // Con muchos hosts vencidos, al llegar a 256 se tiran los vencidos.
        for host in 100..400 {
            anotar_fallo(
                &mut fallos,
                host,
                &error_de(CodigoError::HostInalcanzable),
                inicio,
                TTL_FALLO,
            );
        }
        let mucho_despues = inicio + TTL_FALLO * 2;
        anotar_fallo(
            &mut fallos,
            999,
            &error_de(CodigoError::HostInalcanzable),
            mucho_despues,
            TTL_FALLO,
        );
        assert_eq!(fallos.len(), 1, "solo queda el nuevo: {}", fallos.len());
    }

    // ---- tamaño de las respuestas

    fn respuesta_con(texto: String, datos: Value) -> RespuestaHerramienta {
        RespuestaHerramienta {
            bytes_devueltos: texto.len(),
            texto,
            datos,
            codigo_salida: None,
            tapados: 0,
        }
    }

    #[test]
    fn una_respuesta_que_cabe_se_arma_una_sola_vez_con_el_tope_de_siempre() {
        let mut vueltas = 0;
        let respuesta = acotar_respuesta(64, |tope| {
            vueltas += 1;
            assert_eq!(tope, 64);
            respuesta_con("hola".to_string(), json!({ "salida": "hola" }))
        });
        assert_eq!(vueltas, 1);
        assert_eq!(respuesta.texto, "hola");
    }

    #[test]
    fn una_respuesta_que_pasa_del_presupuesto_se_rehace_con_menos_tope_hasta_que_cabe() {
        // Cada KiB de tope da 4 KiB de mensaje (los saltos de línea se
        // duplican al escapar y el contenido va en el texto y en los datos).
        let mut topes = Vec::new();
        let respuesta = acotar_respuesta(1024, |tope| {
            topes.push(tope);
            let contenido = "\n".repeat(tope * 1024);
            respuesta_con(contenido.clone(), json!({ "salida": contenido }))
        });
        assert!(topes.len() >= 2 && topes.len() <= 5, "{topes:?}");
        assert!(topes.windows(2).all(|par| par[1] < par[0]), "{topes:?}");
        assert!(
            tamano_del_mensaje(&respuesta) <= PRESUPUESTO_JSON,
            "{} bytes",
            tamano_del_mensaje(&respuesta)
        );
        // Y no se pasó de rosca: el agente recibe lo máximo que cabe, no un KiB.
        assert!(*topes.last().unwrap() > 256, "{topes:?}");
    }

    #[test]
    fn el_acotado_termina_aunque_nada_quepa() {
        let mut vueltas = 0;
        let respuesta = acotar_respuesta(1024, |_| {
            vueltas += 1;
            let contenido = "x".repeat(PRESUPUESTO_JSON);
            respuesta_con(contenido.clone(), json!({ "salida": contenido }))
        });
        assert!(vueltas <= MAX_INTENTOS_DE_ACOTADO + 1, "{vueltas}");
        assert!(!respuesta.texto.is_empty());
        // Con tope 1 no se vuelve a rehacer.
        let mut vueltas = 0;
        let _ = acotar_respuesta(1, |_| {
            vueltas += 1;
            respuesta_con("x".repeat(PRESUPUESTO_JSON * 2), json!({}))
        });
        assert_eq!(vueltas, 1);
    }
}
