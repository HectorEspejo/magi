//! `escribir_fichero` (informe de la Fase 18, §4.4, §7.4 y §7.7): diff en el
//! servidor, comprobación de que el fichero no cambió, escritura con el
//! renombrador de `sftp.rs` o con sudo por `agentes.sh`.
//!
//! # Preparar (`preparar`, antes de dejar la petición pendiente)
//!
//! 1. La ruta (absoluta o `~/…`, ya normalizada y sin `..`) se resuelve por SFTP:
//!    `symlink_metadata` y `realpath`. Un enlace se escribe sobre su destino
//!    real (un enlace roto se rechaza); un fichero que no existe lleva el
//!    `realpath` de su directorio más su nombre. Con `crear` falso y sin
//!    fichero, o sin el directorio, `no_existe` (MAGI no crea directorios).
//! 2. La ruta pedida, la absoluta y la **real** se clasifican (`rutas::clasificar_ambas`):
//!    una protegida da `ruta_protegida` (también con aprobación), y una sensible
//!    en un modo que no la deja escribir (*mirar*), `fichero_sensible`. En *con
//!    aprobación* un sensible se escribe con su diff, como toda escritura (Fase
//!    18b, §7.3). Esto va antes de leer nada.
//! 3. El fichero actual, si existe: solo un fichero normal, de texto UTF-8 y de
//!    hasta 1 MiB. Se guardan tamaño, fecha, modo, dueño y grupo y su SHA-256.
//! 4. El diff unificado (`similar`, tres líneas de contexto) se calcula aquí
//!    contra el actual; un fichero nuevo se enseña entero como añadido. Hasta
//!    2 MiB, y que quepa en el mensaje del detalle: **la persona ve el diff
//!    entero o la petición no pasa** (un diff recortado se podría aprobar sin
//!    haberlo visto).
//! 5. Con sudo o sin él: el usuario de la conexión escribe si es el dueño del
//!    fichero (si no, se perdería el dueño al sustituirlo) y puede crear y
//!    renombrar en el directorio. Por modo y dueño se decide cuando se puede;
//!    si depende de los grupos del usuario, lo dice el propio host (`test -w`,
//!    suborden `escribible`). Con sudo, `sudo -n true` fija si hará falta la
//!    contraseña.
//!
//! # Ejecutar (`ejecutar`, tras aprobar y volver a evaluar)
//!
//! Antes de escribir se repite todo lo de arriba (ruta real, clasificación,
//! fichero actual): si el destino ya no es el mismo, o el fichero tiene otro
//! tamaño, fecha, SHA-256, modo o dueño, `cambiado` y **no se escribe nada**. Y
//! se repite **otra vez, justo antes de sustituir** (la subida o la instalación
//! con sudo pueden tardar segundos y otro puede tocar el destino mientras): sin
//! sudo, la ruta real, el tipo, los atributos y el SHA-256 del destino (o que
//! siga sin existir si es nuevo); con sudo, `agentes.sh escribir` recibe el
//! SHA-256 del original (o `-` si no existía) y lo comprueba con sudo antes de
//! su `mv`.
//!
//! - **Sin sudo:** un temporal junto al destino (`<destino>.magi-nuevo-<id>`,
//!   creado en exclusiva y en 600), con el modo y el dueño del original
//!   reaplicados (un fichero nuevo, con el modo por defecto del usuario remoto;
//!   si no se puede conservar el dueño o el grupo, no se sustituye nada) y el
//!   renombrador de `servidor/sftp.rs` (`posix-rename@openssh.com` o tres pasos
//!   con deshacer; nunca el `rename` de SFTP v3 sobre un destino que existe).
//!   Un fichero nuevo va con el `rename` de SFTP v3 de siempre, que no pisa
//!   nada. La sustitución es una sección que no se interrumpe: si la petición se
//!   corta con el `rename` en marcha, termina sola y deja todo en orden (nunca
//!   un destino ausente ni un temporal olvidado); y si el destino llegó a
//!   sustituirse tras el corte, la propia tarea lo anota en REGISTRO (la
//!   petición ya salió como `cortada`).
//! - **Con sudo:** el contenido sube a un temporal propio (600, en `/tmp` o, si
//!   no sirve, en el directorio de inicio) y `agentes.sh escribir` lo instala
//!   junto al destino con `install` (en 0600, dueño y grupo del original), lo
//!   comprueba, le pone el modo del original con `chmod` y lo pone encima con
//!   `mv`, orden a orden con `sudo -S -p ''` y la contraseña por la entrada
//!   estándar (nunca en la línea de órdenes). Un fichero nuevo queda `root:root`
//!   en 0644. Si algo falla, el original queda como estaba. Si la petición se
//!   corta con el script ya lanzado (ssh no lo mata al cerrar el canal), el
//!   script se detiene en su siguiente latido, pero un `mv` ya arrancado se
//!   completa: una tarea desprendida (`seguir_tras_el_corte`, solo lectura, con
//!   plazo) mira por SFTP si el destino pasó a tener el SHA-256 nuevo y, si es
//!   así, lo anota en REGISTRO.
//!
//! # Una escritura hecha que la petición no llegó a contar
//!
//! Una petición puede acabar sin ser `hecha` (la `X`, el cierre de la conexión
//! del agente, el plazo máximo) con el destino ya sustituido: la ventana entre el
//! renombrado y el cierre de la petición, o el `mv` de una escritura con sudo que
//! ya estaba lanzada. REGISTRO anota cuando el efecto se ha producido: la fila
//! `hecha_tras_corte` (bytes y SHA-256) la escribe quien lo ve primero (el cierre
//! de la petición, la tarea del renombrado o el seguimiento de sudo), UNA vez,
//! gracias a `MarcaSustitucion`, que el plan comparte con todos.
//!
//! # Rutas protegidas por alias inverso
//!
//! Además de la ruta pedida, la absoluta y la real, se resuelve por SFTP la ruta
//! real de `~/.ssh` y `/etc/sudoers.d` (si existen y son directorios, una vez en
//! `preparar` y otra en `ejecutar`): si la real del destino cuelga de ellas
//! (`~/.ssh -> ~/dotfiles/ssh`), es `ruta_protegida`.
//!
//! El temporal propio se borra en **todas** las ramas, también si la petición se
//! corta o pasa su plazo (una guarda lo borra en segundo plano si el futuro se
//! suelta) y si el servidor se apaga a mitad: el apagado espera, como mucho 2 s,
//! a ese borrado y a una sustitución en marcha antes de cerrar el canal SFTP
//! (`servidor::limpiezas`, D505). Nada de lo que se escribe (contenido, rutas)
//! va al log.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use russh_sftp::client::SftpSession;
use russh_sftp::protocol::{FileAttributes, OpenFlags};
use serde_json::json;
use sha2::{Digest, Sha256};
use similar::TextDiff;
use tokio::io::AsyncWriteExt as _;
use tokio::time::timeout;
use tokio_util::sync::CancellationToken;

use crate::agentes::herramientas::{ErrorPuerta, PeticionRemota, RespuestaHerramienta};
use crate::agentes::peticiones::{DetallePeticionAgente, NecesidadSudo};
use crate::agentes::protocolo::CodigoError;
use crate::agentes::rutas as rutas_agentes;
use crate::protocolo::Secreto;

use super::limpiezas;
use super::puerta::{anotar_accion, Registro};
use super::puerta_acciones::{
    FicheroExistente, PeticionPreparada, PlanEscritura, PlanPeticion, Solicitud,
};
use super::puerta_exec::{
    comprobar_escribible, correr_escribir, error_de_sudo, probar_sudo, SALIDA_CAMBIADO,
    SALIDA_DESTINO_MOVIDO, SALIDA_FALLO_INSTALL, SALIDA_FALLO_MV, SALIDA_HASH_DISTINTO,
    SALIDA_SIN_HASH,
};
use super::puerta_herramientas::{clasificar_error_remoto, Estado, MENSAJE_INALCANZABLE};
use super::puerta_sftp::{leer_hasta, tipo_de, Contexto, TipoRemoto, PLAZO_METADATOS};
use super::sftp::{self, MapaNombres};

// ------------------------------------------------------------------ límites

/// El contenido nuevo y el fichero actual: hasta 1 MiB de texto.
pub(super) const MAX_CONTENIDO_BYTES: usize = 1024 * 1024;

/// El diff entero que ve la persona: hasta 2 MiB.
const MAX_DIFF_BYTES: usize = 2 * 1024 * 1024;

/// Lo que pesa el diff en el mensaje del detalle (escapado en JSON y con los
/// caracteres de control cambiados por `�`, como lo deja el ciclo de vida de las
/// peticiones): por encima, el ciclo de vida lo recortaría y la persona
/// aprobaría un diff que no ha visto entero. El mensaje máximo es 4 MiB.
const MAX_DIFF_EN_PANTALLA: usize = 3 * 1024 * 1024;

/// Un nombre de fichero más largo que esto no admite el sufijo del temporal
/// (255 bytes por nombre en casi todos los sistemas de ficheros).
const MAX_NOMBRE_BYTES: usize = 200;

/// Lo más que se tarda en calcular el diff: con dos ficheros de 1 MiB en los que
/// todo cambia, el algoritmo de Myers es cuadrático. Pasado el plazo, `similar`
/// da un diff válido pero menos fino (lo que queda se enseña como cambiado).
const PLAZO_DIFF: Duration = Duration::from_secs(2);

/// Subir el contenido (hasta 1 MiB) al temporal.
const PLAZO_SUBIDA: Duration = Duration::from_secs(30);

/// Borrar un temporal (en segundo plano o al terminar).
const PLAZO_BORRAR: Duration = Duration::from_secs(5);

/// El directorio del temporal propio de una escritura con sudo; si no sirve
/// (no existe, sin sitio), el directorio de inicio del usuario.
const DIRECTORIO_TEMPORAL_SUDO: &str = "/tmp";

/// Modo con el que MAGI crea un fichero nuevo con sudo (y su dueño, `root:root`).
const MODO_NUEVO_CON_SUDO: u32 = 0o644;

// -------------------------------------------------------------- sustitución

/// Si el destino de una escritura ya se sustituyó y si alguien ya lo anotó en
/// REGISTRO tras un corte. La comparten todas las copias del plan
/// (`PlanEscritura.marca`): la tarea que renombra y sustituye, el cierre de la
/// petición (`puerta_peticiones::terminar`) y el seguimiento de una escritura con
/// sudo. Tres estados que solo avanzan: sin sustituir, sustituido y anotado. Quien
/// consigue pasar a «anotado» es el único que escribe la fila `hecha_tras_corte`.
#[derive(Debug, Clone, Default)]
pub(super) struct MarcaSustitucion(Arc<AtomicU8>);

impl MarcaSustitucion {
    const SIN_SUSTITUIR: u8 = 0;
    const SUSTITUIDO: u8 = 1;
    const ANOTADO: u8 = 2;

    /// El destino acaba de sustituirse (el efecto ya se produjo).
    pub(super) fn sustituido(&self) {
        let _ = self.0.compare_exchange(
            Self::SIN_SUSTITUIR,
            Self::SUSTITUIDO,
            Ordering::SeqCst,
            Ordering::SeqCst,
        );
    }

    /// ¿Se sustituyó ya (esté o no anotado)?
    #[cfg(test)]
    fn esta_sustituido(&self) -> bool {
        self.0.load(Ordering::SeqCst) != Self::SIN_SUSTITUIR
    }

    /// De «sustituido» a «anotado»: cierto solo para quien lo consigue, que es
    /// quien tiene que escribir la fila. Falso si aún no se sustituyó o si otro la
    /// escribió ya.
    pub(super) fn reclamar_anotacion(&self) -> bool {
        self.0
            .compare_exchange(
                Self::SUSTITUIDO,
                Self::ANOTADO,
                Ordering::SeqCst,
                Ordering::SeqCst,
            )
            .is_ok()
    }

    /// Para quien acaba de ver el destino ya sustituido con sus propios ojos (el
    /// seguimiento de una escritura con sudo): pasa a «anotado» desde cualquier
    /// estado anterior. Cierto solo si nadie lo había anotado.
    fn ver_sustituido_y_reclamar(&self) -> bool {
        self.0.swap(Self::ANOTADO, Ordering::SeqCst) != Self::ANOTADO
    }
}

// ------------------------------------------------------------------ mensajes

const MENSAJE_PROTEGIDA: &str = "Esa ruta está protegida (claves SSH, sudoers, cuentas del sistema): ningún agente la escribe. Pide a la persona que lo haga ella desde MAGI.";
/// Un sensible en *mirar* (Fase 18b, §7.3): no se escribe. En *con aprobación*
/// se escribe con su diff, como toda escritura, y con la vía libre también.
const MENSAJE_SENSIBLE: &str = "Esa ruta, o el fichero al que apunta, es sensible (claves, secretos, .env…): en el modo «mirar» no se escriben ficheros sensibles. Pide a la persona el modo «con aprobación» para este host (verá el diff), o que lo escriba ella.";
const MENSAJE_CAMBIADO: &str = "El fichero cambió desde que se calculó el diff: MAGI no escribió nada. Vuelve a pedirlo para que la persona vea un diff nuevo.";
const MENSAJE_CAMBIA_AL_LEER: &str =
    "El fichero está cambiando mientras MAGI lo lee. Espera a que se quede quieto y vuelve a pedirlo.";
const MENSAJE_DEMASIADO_GRANDE: &str =
    "El fichero actual pasa de 1 MiB: MAGI solo sustituye ficheros de texto de hasta 1 MiB.";
const MENSAJE_NO_ES_TEXTO: &str = "El fichero actual no es texto UTF-8 (o lleva bytes NUL): MAGI solo sustituye ficheros de texto, y así la persona puede ver el diff.";
const MENSAJE_DIFF_GRANDE: &str = "El cambio es demasiado grande para que la persona lo revise entero (el diff pasa de 2 MiB). Trocéalo en cambios más pequeños.";
const MENSAJE_CONTENIDO_NO_ES_TEXTO: &str =
    "El contenido lleva caracteres NUL: MAGI solo escribe texto.";
const MENSAJE_CONTENIDO_GRANDE: &str =
    "El contenido pasa de 1 MiB. Trocéalo en ficheros más pequeños.";
const MENSAJE_ENLACE_ROTO: &str = "Esa ruta es un enlace roto (apunta a algo que no existe): MAGI no escribe a través de él. Escribe en la ruta de destino del enlace.";
const MENSAJE_ES_DIRECTORIO: &str = "Esa ruta es un directorio, no un fichero.";
const MENSAJE_NO_REGULAR: &str = "Esa ruta no es un fichero normal (es una tubería, un dispositivo, un socket u otra cosa): MAGI no la escribe.";
const MENSAJE_SIN_DIRECTORIO: &str = "El directorio de esa ruta no existe y MAGI no crea directorios. Pide a la persona que lo cree o escribe en uno que exista.";
const MENSAJE_NO_EXISTE_Y_NO_CREAR: &str =
    "El fichero no existe y «crear» es falso: MAGI solo sustituye ficheros que ya existen. Pon «crear» a cierto para crearlo.";
const MENSAJE_TIPO_DESCONOCIDO: &str =
    "El host no dijo de qué tipo es esa ruta, así que MAGI no se arriesga a escribirla.";
const MENSAJE_SIN_DUENO: &str =
    "El host no dijo quién es el dueño del fichero, así que MAGI no puede conservarlo al sustituirlo.";
const MENSAJE_NOMBRE_LARGO: &str = "El nombre del fichero es demasiado largo para escribirlo con seguridad (MAGI le añade un sufijo temporal).";
const MENSAJE_CANAL_PERDIDO: &str =
    "El canal SFTP del host se cerró mientras MAGI escribía. No se tocó el fichero: repite la petición.";
const MENSAJE_CORTADA: &str = "La persona cortó la petición.";
const MENSAJE_SIN_DUENO_NI_GRUPO: &str = "No se puede conservar el dueño y el grupo del fichero sin sudo (el usuario con el que MAGI entra en el host no pertenece a su grupo). No se escribió nada y el original queda como estaba: pide la escritura con sudo o que la haga la persona.";
const MENSAJE_RUTA_MOVIDA: &str = "La ruta del destino cambió en el host mientras MAGI escribía (un directorio de la ruta o el propio fichero es ahora un enlace). No se escribió nada: vuelve a pedirlo para que la persona vea un diff nuevo.";

fn invalida(mensaje: &str) -> ErrorPuerta {
    ErrorPuerta::nuevo(CodigoError::PeticionInvalida, mensaje)
}

fn fallo_remoto(mensaje: &str) -> ErrorPuerta {
    ErrorPuerta::nuevo(CodigoError::FalloRemoto, mensaje)
}

fn cambiado() -> ErrorPuerta {
    ErrorPuerta::nuevo(CodigoError::Cambiado, MENSAJE_CAMBIADO)
}

// -------------------------------------------------------------- lo que se mira

/// El directorio donde vive (o vivirá) el fichero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DirectorioDestino {
    uid: Option<u32>,
    /// Los bits de permiso (`0o7777`).
    modo: u32,
}

/// El fichero actual: lo que se guarda para compararlo y su texto para el diff.
#[derive(Debug)]
struct Existente {
    datos: FicheroExistente,
    texto: String,
}

/// El destino de una escritura tal como está ahora en el host.
#[derive(Debug)]
struct Destino {
    /// La ruta real (`realpath`), o la del directorio más el nombre si el
    /// fichero aún no existe.
    real: String,
    /// La ruta absoluta pedida (con el home resuelto), antes de seguir enlaces.
    absoluta: String,
    existente: Option<Existente>,
    directorio: DirectorioDestino,
}

/// SHA-256 en hexadecimal minúscula.
fn sha256_hex(bytes: &[u8]) -> String {
    let resumen = Sha256::digest(bytes);
    let mut hex = String::with_capacity(64);
    for byte in resumen.iter() {
        hex.push(char::from_digit(u32::from(byte >> 4), 16).unwrap_or('0'));
        hex.push(char::from_digit(u32::from(byte & 0x0f), 16).unwrap_or('0'));
    }
    hex
}

/// ¿Es texto que MAGI escribe o sustituye? UTF-8 sin NUL.
fn es_texto(texto: &str) -> bool {
    !texto.contains('\0')
}

/// El nombre de un fichero (lo que cuelga de su directorio).
fn nombre_de(ruta: &str) -> &str {
    ruta.rsplit('/').next().unwrap_or(ruta)
}

/// El nombre del temporal junto al destino. `None` si el nombre no admite el
/// sufijo.
fn nombre_temporal(real: &str, id: &str) -> Option<String> {
    (nombre_de(real).len() <= MAX_NOMBRE_BYTES).then(|| format!("{real}.magi-nuevo-{id}"))
}

/// Un identificador corto y único para los temporales de una escritura: 12 cifras
/// hexadecimales aleatorias.
fn nuevo_id() -> String {
    uuid::Uuid::new_v4()
        .simple()
        .to_string()
        .chars()
        .take(12)
        .collect()
}

/// El modo en octal sin ceros de más (`644`, `4755`).
fn modo_octal(modo: u32) -> String {
    format!("{:o}", modo & 0o7777)
}

// --------------------------------------------------------------------- diff

/// El diff unificado (tres líneas de contexto) del fichero actual al contenido
/// nuevo. Sin fichero actual, el contenido entero como añadido.
fn diff_unificado(ruta: &str, antes: Option<&str>, despues: &str) -> String {
    let (viejo, nombre_viejo) = match antes {
        Some(antes) => (antes, format!("{ruta} (actual)")),
        None => ("", "/dev/null".to_string()),
    };
    let nombre_nuevo = match antes {
        Some(_) => format!("{ruta} (nuevo contenido)"),
        None => format!("{ruta} (fichero nuevo)"),
    };
    let diff = TextDiff::configure()
        .timeout(PLAZO_DIFF)
        .diff_lines(viejo, despues);
    let texto = diff
        .unified_diff()
        .context_radius(3)
        .header(&nombre_viejo, &nombre_nuevo)
        .to_string();
    if texto.is_empty() {
        format!(
            "--- {nombre_viejo}\n+++ {nombre_nuevo}\n(sin cambios: el contenido es idéntico al actual)\n"
        )
    } else {
        texto
    }
}

/// Lo que pesa un texto en el mensaje del detalle: sus bytes, con los
/// caracteres de control (menos el salto de línea y el tabulador) como los tres
/// de `�`, y el escapado de JSON de las comillas, las barras y los saltos.
fn peso_en_pantalla(texto: &str) -> usize {
    texto
        .chars()
        .map(|caracter| match caracter {
            '\n' => 2,
            '\t' => 2,
            '"' | '\\' => 2,
            c if c.is_control() => 3,
            c => c.len_utf8(),
        })
        .sum()
}

/// El diff listo para el detalle, o `demasiado_grande` si la persona no podría
/// verlo entero.
fn diff_revisable(ruta: &str, antes: Option<&str>, despues: &str) -> Result<String, ErrorPuerta> {
    let diff = diff_unificado(ruta, antes, despues);
    if diff.len() > MAX_DIFF_BYTES || peso_en_pantalla(&diff) > MAX_DIFF_EN_PANTALLA {
        return Err(ErrorPuerta::nuevo(
            CodigoError::DemasiadoGrande,
            MENSAJE_DIFF_GRANDE,
        ));
    }
    Ok(diff)
}

// ----------------------------------------------------------- ¿hace falta sudo?

/// Lo que se sabe de si el usuario de la conexión puede escribir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DecisionSudo {
    /// Puede: sin sudo.
    No,
    /// No puede: con sudo.
    Si,
    /// Depende de los grupos del usuario o no se sabe quién es: lo dice el host.
    Duda,
}

/// Decide si hace falta sudo con el dueño y el modo del fichero y del directorio
/// y el uid del usuario de la conexión. Sustituir un fichero es crear un temporal
/// en su directorio y renombrarlo encima: pide poder escribir y entrar en el
/// directorio; y, para no perder el dueño, ser el dueño del fichero (salvo
/// root, que puede dar el dueño que quiera).
fn decidir_sudo(
    existente: Option<&FicheroExistente>,
    directorio: &DirectorioDestino,
    uid_conexion: Option<u32>,
) -> DecisionSudo {
    if uid_conexion == Some(0) {
        return DecisionSudo::No;
    }
    let Some(uid) = uid_conexion else {
        return DecisionSudo::Duda;
    };
    if existente.is_some_and(|existente| existente.uid != uid) {
        return DecisionSudo::Si;
    }
    if directorio.uid == Some(uid) {
        // Dueño del directorio: mandan los bits del dueño y solo ellos.
        return if directorio.modo & 0o300 == 0o300 {
            DecisionSudo::No
        } else {
            DecisionSudo::Si
        };
    }
    if directorio.modo & 0o003 == 0o003 {
        DecisionSudo::No
    } else if directorio.modo & 0o030 == 0o030 {
        // El grupo puede, y no se sabe si el usuario está en él.
        DecisionSudo::Duda
    } else {
        DecisionSudo::Si
    }
}

// ----------------------------------------------------------------- cabecera

fn nombre_de_dueno(nombres: &MapaNombres, uid: u32) -> String {
    nombres
        .usuario(uid)
        .map_or_else(|| uid.to_string(), str::to_string)
}

fn nombre_de_grupo(nombres: &MapaNombres, gid: u32) -> String {
    nombres
        .grupo(gid)
        .map_or_else(|| gid.to_string(), str::to_string)
}

/// La cabecera del diálogo: modo y dueño, si irá con sudo y a dónde apunta un
/// enlace. Ejemplo: `644 root:root · con sudo`.
fn cabecera_de(
    existente: Option<&FicheroExistente>,
    nombres: &MapaNombres,
    con_sudo: bool,
    enlace_a: Option<&str>,
) -> String {
    let mut partes = Vec::new();
    match existente {
        Some(existente) => partes.push(format!(
            "{} {}:{}",
            modo_octal(existente.modo),
            nombre_de_dueno(nombres, existente.uid),
            nombre_de_grupo(nombres, existente.gid)
        )),
        None if con_sudo => partes.push(format!(
            "nuevo · {} {}:{}",
            modo_octal(MODO_NUEVO_CON_SUDO),
            nombre_de_dueno(nombres, 0),
            nombre_de_grupo(nombres, 0)
        )),
        None => partes.push("nuevo · modo por defecto del usuario".to_string()),
    }
    if con_sudo {
        partes.push("con sudo".to_string());
    }
    if let Some(destino) = enlace_a {
        partes.push(format!("enlace a {destino}"));
    }
    partes.join(" · ")
}

// ------------------------------------------------------------- la inspección

/// La ruta pedida, la absoluta y la real contra las rutas protegidas y los
/// ficheros sensibles: un enlace no es una vía de escape.
fn comprobar_ruta(
    peticion: &PeticionRemota,
    ruta: &str,
    absoluta: &str,
    real: &str,
) -> Result<(), ErrorPuerta> {
    let por_pedida =
        rutas_agentes::clasificar_ambas(ruta, Some(real), &peticion.patrones_sensibles);
    let por_absoluta =
        rutas_agentes::clasificar_ambas(absoluta, Some(real), &peticion.patrones_sensibles);
    if por_pedida.protegida || por_absoluta.protegida {
        return Err(ErrorPuerta::nuevo(
            CodigoError::RutaProtegida,
            MENSAJE_PROTEGIDA,
        ));
    }
    if (por_pedida.sensible || por_absoluta.sensible) && !peticion.sensibles {
        return Err(ErrorPuerta::nuevo(
            CodigoError::FicheroSensible,
            MENSAJE_SENSIBLE,
        ));
    }
    Ok(())
}

/// Las raíces protegidas que son directorios y existen, con su ruta REAL en el
/// host (`realpath`): si `~/.ssh` es un enlace a `~/dotfiles/ssh`, escribir en
/// `~/dotfiles/ssh/config` es escribir en `~/.ssh`, y ni la ruta pedida ni su
/// real llevan un componente `.ssh`. Una vez por llamada, con el plazo de los
/// metadatos por cada consulta.
async fn raices_protegidas_reales(contexto: &Contexto<'_>) -> Result<Vec<String>, ErrorPuerta> {
    let mut reales = Vec::new();
    for raiz in rutas_agentes::RAICES_PROTEGIDAS_CON_ALIAS {
        // `~/…` con el directorio de inicio con el que se abrió el canal (no se
        // vuelve a preguntar al host: un host que no lo dijera no dejaría
        // escribir nada). Sin un inicio absoluto, esa raíz solo se protege por
        // su nombre, como siempre.
        let absoluta = match raiz.strip_prefix("~/") {
            Some(resto) => {
                let inicio = contexto.inicio.trim_end_matches('/');
                if !inicio.starts_with('/') {
                    continue;
                }
                format!("{inicio}/{resto}")
            }
            None => (*raiz).to_string(),
        };
        let Some(real) = contexto
            .consultar(PLAZO_METADATOS, contexto.sesion.canonicalize(absoluta))
            .await?
        else {
            continue;
        };
        let atributos = contexto
            .consultar(PLAZO_METADATOS, contexto.sesion.metadata(real.clone()))
            .await?;
        if atributos
            .is_some_and(|atributos| tipo_de(atributos.permissions) == TipoRemoto::Directorio)
        {
            reales.push(real);
        }
    }
    Ok(reales)
}

/// `ruta_protegida` si la ruta real del destino cuelga de una raíz protegida
/// (por un alias inverso: véase [`raices_protegidas_reales`]).
async fn comprobar_raices_protegidas(
    contexto: &Contexto<'_>,
    real: &str,
) -> Result<(), ErrorPuerta> {
    let raices = raices_protegidas_reales(contexto).await?;
    if rutas_agentes::cuelga_de_raiz_protegida(real, &raices) {
        return Err(ErrorPuerta::nuevo(
            CodigoError::RutaProtegida,
            MENSAJE_PROTEGIDA,
        ));
    }
    Ok(())
}

/// La ruta real: la del propio fichero si existe (siguiendo enlaces) o la de su
/// directorio más el nombre si no. `bool`: si el fichero existe.
async fn resolver_destino(
    contexto: &Contexto<'_>,
    absoluta: &str,
) -> Result<(String, bool), ErrorPuerta> {
    let nombre = nombre_de(absoluta);
    if absoluta == "/" || nombre.is_empty() {
        return Err(invalida(MENSAJE_ES_DIRECTORIO));
    }
    let existe = contexto
        .consultar(
            PLAZO_METADATOS,
            contexto.sesion.symlink_metadata(absoluta.to_owned()),
        )
        .await?
        .is_some();
    if existe {
        let real = contexto
            .consultar(
                PLAZO_METADATOS,
                contexto.sesion.canonicalize(absoluta.to_owned()),
            )
            .await?;
        // Un enlace roto: el `realpath` de OpenSSH da la ruta a la que apunta
        // aunque no exista. No se escribe a través de él.
        return match real {
            Some(real) => {
                let hay = contexto
                    .consultar(PLAZO_METADATOS, contexto.sesion.metadata(real.clone()))
                    .await?
                    .is_some();
                if hay {
                    Ok((real, true))
                } else {
                    Err(invalida(MENSAJE_ENLACE_ROTO))
                }
            }
            None => Err(invalida(MENSAJE_ENLACE_ROTO)),
        };
    }
    let padre = sftp::padre(absoluta);
    let real_padre = contexto
        .consultar(PLAZO_METADATOS, contexto.sesion.canonicalize(padre))
        .await?;
    match real_padre {
        Some(real_padre) => Ok((sftp::join(&real_padre, nombre), false)),
        None => Err(ErrorPuerta::nuevo(
            CodigoError::NoExiste,
            MENSAJE_SIN_DIRECTORIO,
        )),
    }
}

/// Los atributos del directorio de `real`. Tiene que existir y ser un
/// directorio.
async fn atributos_del_directorio(
    contexto: &Contexto<'_>,
    real: &str,
) -> Result<DirectorioDestino, ErrorPuerta> {
    let padre = sftp::padre(real);
    let atributos = contexto
        .consultar(PLAZO_METADATOS, contexto.sesion.metadata(padre))
        .await?;
    match atributos {
        Some(atributos) if tipo_de(atributos.permissions) == TipoRemoto::Directorio => {
            Ok(DirectorioDestino {
                uid: atributos.uid,
                modo: atributos.permissions.unwrap_or(0) & 0o7777,
            })
        }
        _ => Err(ErrorPuerta::nuevo(
            CodigoError::NoExiste,
            MENSAJE_SIN_DIRECTORIO,
        )),
    }
}

/// Lee el fichero actual: texto UTF-8 de hasta 1 MiB, con su SHA-256 y los
/// datos con los que se comprobará que no cambió.
async fn leer_existente(contexto: &Contexto<'_>, real: &str) -> Result<Existente, ErrorPuerta> {
    let atributos = contexto
        .consultar(PLAZO_METADATOS, contexto.sesion.metadata(real.to_owned()))
        .await?
        .ok_or_else(cambiado)?;
    match tipo_de(atributos.permissions) {
        TipoRemoto::Fichero => {}
        TipoRemoto::Directorio => return Err(invalida(MENSAJE_ES_DIRECTORIO)),
        TipoRemoto::Desconocido => return Err(fallo_remoto(MENSAJE_TIPO_DESCONOCIDO)),
        _ => return Err(invalida(MENSAJE_NO_REGULAR)),
    }
    let (Some(uid), Some(gid)) = (atributos.uid, atributos.gid) else {
        return Err(fallo_remoto(MENSAJE_SIN_DUENO));
    };
    if atributos.size.unwrap_or(0) > MAX_CONTENIDO_BYTES as u64 {
        return Err(ErrorPuerta::nuevo(
            CodigoError::DemasiadoGrande,
            MENSAJE_DEMASIADO_GRANDE,
        ));
    }
    let bytes = leer_hasta(contexto, real, MAX_CONTENIDO_BYTES + 1).await?;
    if bytes.len() > MAX_CONTENIDO_BYTES {
        return Err(ErrorPuerta::nuevo(
            CodigoError::DemasiadoGrande,
            MENSAJE_DEMASIADO_GRANDE,
        ));
    }
    let sha256 = sha256_hex(&bytes);
    let tamano = bytes.len() as u64;
    let texto = String::from_utf8(bytes).map_err(|_| invalida(MENSAJE_NO_ES_TEXTO))?;
    if !es_texto(&texto) {
        return Err(invalida(MENSAJE_NO_ES_TEXTO));
    }
    // Una segunda mirada: si mientras se leía cambió, no se fía de lo leído.
    let despues = contexto
        .consultar(PLAZO_METADATOS, contexto.sesion.metadata(real.to_owned()))
        .await?
        .ok_or_else(cambiado)?;
    if despues.size != atributos.size || despues.mtime != atributos.mtime {
        return Err(fallo_remoto(MENSAJE_CAMBIA_AL_LEER));
    }
    Ok(Existente {
        datos: FicheroExistente {
            tamano,
            mtime: i64::from(atributos.mtime.unwrap_or(0)),
            sha256,
            modo: atributos.permissions.unwrap_or(0) & 0o7777,
            uid,
            gid,
        },
        texto,
    })
}

/// Mira el destino en el host: la ruta real y su clasificación (antes de leer
/// nada), el fichero actual y el directorio. Con `crear` falso, un fichero que
/// no existe da `no_existe`; con `crear` cierto no es un error (al comprobar que
/// nada cambió, quien llama compara con lo que vio al preparar).
async fn inspeccionar(
    contexto: &Contexto<'_>,
    peticion: &PeticionRemota,
    ruta: &str,
    crear: bool,
) -> Result<Destino, ErrorPuerta> {
    let absoluta = contexto.ruta_absoluta(ruta).await?;
    let (real, existe) = resolver_destino(contexto, &absoluta).await?;
    comprobar_ruta(peticion, ruta, &absoluta, &real)?;
    comprobar_raices_protegidas(contexto, &real).await?;
    if !existe && !crear {
        return Err(ErrorPuerta::nuevo(
            CodigoError::NoExiste,
            MENSAJE_NO_EXISTE_Y_NO_CREAR,
        ));
    }
    let directorio = atributos_del_directorio(contexto, &real).await?;
    let existente = if existe {
        Some(leer_existente(contexto, &real).await?)
    } else {
        None
    };
    Ok(Destino {
        real,
        absoluta,
        existente,
        directorio,
    })
}

// ------------------------------------------------------------------ preparar

/// Mira el fichero actual, calcula el diff y fija el plan.
pub(super) async fn preparar(
    estado: &Estado,
    peticion: &PeticionRemota,
    solicitud: &Solicitud,
) -> Result<PeticionPreparada, ErrorPuerta> {
    let Solicitud::Escribir {
        ruta,
        contenido,
        crear,
    } = solicitud
    else {
        return Err(invalida("Petición no válida."));
    };
    if contenido.len() > MAX_CONTENIDO_BYTES {
        return Err(ErrorPuerta::nuevo(
            CodigoError::DemasiadoGrande,
            MENSAJE_CONTENIDO_GRANDE,
        ));
    }
    if !es_texto(contenido) {
        return Err(invalida(MENSAJE_CONTENIDO_NO_ES_TEXTO));
    }

    let contexto = Contexto::abrir(estado, peticion).await?;
    let destino = inspeccionar(&contexto, peticion, ruta, *crear).await?;
    if nombre_temporal(&destino.real, "000000000000").is_none() {
        return Err(invalida(MENSAJE_NOMBRE_LARGO));
    }
    // El diff es cálculo puro (con plazo): fuera del hilo del servidor.
    let diff = {
        let (ruta, antes, despues) = (
            ruta.clone(),
            destino.existente.as_ref().map(|e| e.texto.clone()),
            contenido.clone(),
        );
        tokio::task::spawn_blocking(move || diff_revisable(&ruta, antes.as_deref(), &despues))
            .await
            .map_err(|_| fallo_remoto("MAGI no pudo calcular el diff. Repite la petición."))??
    };
    let auxiliares = contexto.auxiliares().await;
    let uid_conexion = auxiliares.as_ref().and_then(|aux| aux.uid_conexion);
    let nombres = auxiliares
        .map(|aux| aux.nombres)
        .unwrap_or_else(|| Arc::new(MapaNombres::default()));
    // Se suelta el canal SFTP compartido: lo que sigue usa el pool de conexiones.
    drop(contexto);

    let existente_datos = destino.existente.as_ref().map(|e| &e.datos);
    let mut decision = decidir_sudo(existente_datos, &destino.directorio, uid_conexion);
    if decision == DecisionSudo::Duda {
        // Depende de los grupos del usuario: lo dice el host. Si no se puede
        // preguntar, se intenta sin sudo (y un permiso denegado saldrá claro).
        decision = match comprobar_escribible(estado, peticion, &sftp::padre(&destino.real)).await {
            Ok(Some(false)) => DecisionSudo::Si,
            _ => DecisionSudo::No,
        };
    }
    let con_sudo = decision == DecisionSudo::Si;
    let necesidad = if con_sudo {
        probar_sudo(estado, peticion).await?
    } else {
        NecesidadSudo::No
    };

    let enlace_a = (destino.real != destino.absoluta).then_some(destino.real.as_str());
    let cabecera = cabecera_de(existente_datos, &nombres, con_sudo, enlace_a);
    let sha256_nuevo = sha256_hex(contenido.as_bytes());
    let detalle = DetallePeticionAgente {
        ruta_real: None,
        peticion: 0,
        agente: String::new(),
        host_id: peticion.host.id,
        host: peticion.host.nombre.clone(),
        herramienta: "escribir_fichero".to_string(),
        modo: String::new(),
        libre: false,
        sudo_libre: false,
        aviso_arranque: None,
        creada_epoca: 0,
        caduca_epoca: 0,
        sudo: necesidad,
        orden: None,
        plazo_seg: None,
        ruta: Some(ruta.clone()),
        cabecera: Some(cabecera),
        diff: Some(diff),
        bytes_antes: existente_datos.map(|datos| datos.tamano),
        bytes_despues: Some(contenido.len() as u64),
        sha256_actual: existente_datos.map(|datos| datos.sha256.clone()),
        objetivo: None,
        accion: None,
        snippet: None,
        comando: None,
        plan: None,
    };
    let plan = PlanEscritura {
        ruta: ruta.clone(),
        real: destino.real.clone(),
        contenido: contenido.clone(),
        crear: *crear,
        existente: destino.existente.map(|existente| existente.datos),
        con_sudo,
        sha256_nuevo,
        marca: MarcaSustitucion::default(),
    };
    Ok(PeticionPreparada {
        plan: PlanPeticion::Escritura(plan),
        herramienta: "escribir_fichero",
        resumen: ruta.clone(),
        detalle,
        sudo: necesidad,
        deliberacion: None,
    })
}

// ------------------------------------------------------------- el temporal

/// Borra un temporal remoto por SFTP en todas las ramas: a mano con `borrar` en
/// el camino normal y, si el futuro se suelta con el temporal a medias
/// (cancelación, plazo de la herramienta, apagado), desde una tarea en segundo
/// plano. El nombre lleva un identificador aleatorio de 48 bits creado con la
/// guarda: no puede ser el de un fichero ajeno.
///
/// Mientras está armada cuenta como limpieza pendiente (`limpiezas`): el apagado
/// espera, como mucho `PLAZO_LIMPIEZAS`, a que el temporal se borre o se
/// renombre, y no cierra antes el canal SFTP que hace falta para borrarlo.
struct GuardaTemporal {
    sesion: Arc<SftpSession>,
    ruta: Option<String>,
    pendiente: Option<limpiezas::Pendiente>,
    /// Solo en las pruebas (`RetencionDePruebas::limpieza_lenta`): lo que tarda
    /// el borrado en segundo plano, como en un host lento.
    retardo_de_pruebas: Duration,
}

impl GuardaTemporal {
    fn nueva(sesion: Arc<SftpSession>, ruta: String) -> Self {
        Self::con_retardo(sesion, ruta, Duration::ZERO)
    }

    fn con_retardo(sesion: Arc<SftpSession>, ruta: String, retardo_de_pruebas: Duration) -> Self {
        Self {
            sesion,
            ruta: Some(ruta),
            pendiente: Some(limpiezas::apuntar()),
            retardo_de_pruebas,
        }
    }

    /// El temporal ya no existe (se renombró): nada que borrar.
    fn desarmar(mut self) {
        self.ruta = None;
    }

    /// Borra el temporal ahora, con plazo. Que no exista no es un fallo.
    async fn borrar(mut self) {
        if let Some(ruta) = self.ruta.take() {
            let _ = timeout(PLAZO_BORRAR, self.sesion.remove_file(ruta)).await;
        }
    }
}

impl Drop for GuardaTemporal {
    fn drop(&mut self) {
        // Lo pendiente se suelta al terminar la limpieza (o aquí, si no queda
        // nada que borrar).
        let pendiente = self.pendiente.take();
        let Some(ruta) = self.ruta.take() else {
            return;
        };
        let sesion = self.sesion.clone();
        let retardo = self.retardo_de_pruebas;
        limpiezas::lanzar(async move {
            let _pendiente = pendiente;
            if !retardo.is_zero() {
                tokio::time::sleep(retardo).await;
            }
            let _ = timeout(PLAZO_BORRAR, sesion.remove_file(ruta)).await;
        });
    }
}

/// Solo para las pruebas: con un destino de ese nombre, la escritura sin sudo
/// se queda parada `tras_subir`, con el temporal ya en el host (la ventana en la
/// que el servidor puede apagarse a mitad), y su borrado en segundo plano tarda
/// `limpieza_lenta` antes de mandarse, como en un host lento.
#[doc(hidden)]
#[derive(Debug, Clone, Copy, Default)]
pub struct RetencionDePruebas {
    pub tras_subir: Duration,
    pub limpieza_lenta: Duration,
}

/// Una entrada por nombre de destino: las pruebas que corren a la vez no se
/// pisan.
static RETENCION_DE_PRUEBAS: Mutex<Vec<(String, RetencionDePruebas)>> = Mutex::new(Vec::new());

/// Fija la retención de pruebas de los destinos que se llamen `nombre` (o la
/// quita, con `None`). Solo para tests.
#[doc(hidden)]
pub fn fijar_retencion_de_pruebas(nombre: &str, retencion: Option<RetencionDePruebas>) {
    if let Ok(mut guardado) = RETENCION_DE_PRUEBAS.lock() {
        guardado.retain(|(otro, _)| otro != nombre);
        if let Some(retencion) = retencion {
            guardado.push((nombre.to_string(), retencion));
        }
    }
}

fn retencion_de_pruebas(real: &str) -> RetencionDePruebas {
    RETENCION_DE_PRUEBAS
        .lock()
        .ok()
        .and_then(|guardado| {
            guardado
                .iter()
                .find(|(nombre, _)| nombre == nombre_de(real))
                .map(|(_, retencion)| *retencion)
        })
        .unwrap_or_default()
}

/// Sube el contenido a `ruta`: creada en exclusiva (si existe, falla: nunca
/// pisa nada) y, si se dan, con esos permisos desde el principio. Con plazo.
async fn subir(
    contexto: &Contexto<'_>,
    ruta: &str,
    contenido: &[u8],
    permisos: Option<u32>,
) -> Result<(), ErrorPuerta> {
    let atributos = FileAttributes {
        permissions: permisos,
        ..FileAttributes::default()
    };
    let abrir = contexto.sesion.open_with_flags_and_attributes(
        ruta.to_owned(),
        OpenFlags::WRITE | OpenFlags::CREATE | OpenFlags::EXCLUDE,
        atributos,
    );
    let mut fichero = contexto.fase(PLAZO_METADATOS, abrir).await?;
    let escribir = async {
        fichero.write_all(contenido).await?;
        fichero.shutdown().await
    };
    let resultado = contexto.fase(PLAZO_SUBIDA, escribir).await;
    // Si algo falló, el fichero se cierra al soltarse.
    drop(fichero);
    resultado
}

// ------------------------------------------------------------------ ejecutar

/// Escribe lo aprobado, tras comprobar que el fichero no cambió.
pub(super) async fn ejecutar(
    estado: &Estado,
    peticion: &PeticionRemota,
    plan: &PlanEscritura,
    sudo: Option<Secreto>,
    cancelar: &CancellationToken,
) -> Result<RespuestaHerramienta, ErrorPuerta> {
    if cancelar.is_cancelled() {
        return Err(ErrorPuerta::nuevo(CodigoError::Cortada, MENSAJE_CORTADA));
    }
    let contexto = Contexto::abrir(estado, peticion).await?;
    verificar_sin_cambios(&contexto, peticion, plan).await?;
    if cancelar.is_cancelled() {
        return Err(ErrorPuerta::nuevo(CodigoError::Cortada, MENSAJE_CORTADA));
    }
    let apartado = if plan.con_sudo {
        escribir_con_sudo(&contexto, estado, peticion, plan, sudo.as_ref(), cancelar).await?;
        None
    } else {
        escribir_por_sftp(&contexto, peticion, plan, cancelar).await?
    };
    // La contraseña, si la hubo, se suelta aquí en todas las ramas.
    drop(sudo);
    Ok(respuesta_de_escritura(plan, apartado.as_deref()))
}

/// Repite lo de `preparar` con lo que hay ahora en el host y lo compara con el
/// plan: si el destino, el fichero (tamaño, fecha, SHA-256, modo, dueño) o su
/// existencia no son los mismos, `cambiado` y no se escribe nada. La
/// clasificación de la ruta se vuelve a hacer con el modo de ahora.
async fn verificar_sin_cambios(
    contexto: &Contexto<'_>,
    peticion: &PeticionRemota,
    plan: &PlanEscritura,
) -> Result<(), ErrorPuerta> {
    // Un plan que no puede crear y no tiene fichero no debería existir: no se
    // escribe.
    if !plan.crear && plan.existente.is_none() {
        return Err(ErrorPuerta::nuevo(
            CodigoError::NoExiste,
            MENSAJE_NO_EXISTE_Y_NO_CREAR,
        ));
    }
    let ahora = inspeccionar(contexto, peticion, &plan.ruta, true).await?;
    if ahora.real != plan.real {
        return Err(cambiado());
    }
    match (&plan.existente, &ahora.existente) {
        (None, None) => Ok(()),
        (Some(antes), Some(ahora)) if *antes == ahora.datos => Ok(()),
        _ => Err(cambiado()),
    }
}

/// ¿Conserva el temporal el dueño y el grupo del original? El `chown` por SFTP
/// falla sin avisar si el usuario de la conexión no pertenece al grupo del
/// fichero: lo que se renombraría encima tendría otro grupo.
fn conserva_dueno_y_grupo(
    existente: &FicheroExistente,
    uid: Option<u32>,
    gid: Option<u32>,
) -> bool {
    uid == Some(existente.uid) && gid == Some(existente.gid)
}

/// Un error de `leer_existente` que dice que el fichero ya no es lo que era
/// (otro tipo, no es texto, creció…) es un cambio; los demás (red, plazo) siguen
/// siendo lo que son.
fn como_cambio_si_ya_no_es_lo_que_era(error: ErrorPuerta) -> ErrorPuerta {
    match error.codigo {
        CodigoError::PeticionInvalida | CodigoError::DemasiadoGrande | CodigoError::NoExiste => {
            cambiado()
        }
        _ => error,
    }
}

/// Lo último antes de sustituir el destino (el temporal ya está subido y con su
/// dueño y su modo: lo que se tarda en eso es la ventana en la que otro puede
/// tocar el fichero): la ruta real sigue siendo ella misma (ningún directorio de
/// la ruta es ahora un enlace) y el destino sigue como lo leyó MAGI (tipo,
/// atributos y SHA-256) o, si es nuevo, sigue sin existir. Si no, `cambiado`.
async fn verificar_antes_de_sustituir(
    contexto: &Contexto<'_>,
    plan: &PlanEscritura,
) -> Result<(), ErrorPuerta> {
    let real = contexto
        .consultar(
            PLAZO_METADATOS,
            contexto.sesion.canonicalize(plan.real.clone()),
        )
        .await?;
    if real.as_deref() != Some(plan.real.as_str()) {
        return Err(ErrorPuerta::nuevo(
            CodigoError::Cambiado,
            MENSAJE_RUTA_MOVIDA,
        ));
    }
    let vista = contexto
        .consultar(
            PLAZO_METADATOS,
            contexto.sesion.symlink_metadata(plan.real.clone()),
        )
        .await?;
    match (&plan.existente, vista) {
        (None, None) => Ok(()),
        (Some(antes), Some(atributos)) => {
            // Un enlace (o cualquier otra cosa) donde había un fichero normal.
            if tipo_de(atributos.permissions) != TipoRemoto::Fichero {
                return Err(cambiado());
            }
            let ahora = leer_existente(contexto, &plan.real)
                .await
                .map_err(como_cambio_si_ya_no_es_lo_que_era)?;
            if ahora.datos == *antes {
                Ok(())
            } else {
                Err(cambiado())
            }
        }
        _ => Err(cambiado()),
    }
}

/// Solo para las pruebas: tras renombrar un destino con ese nombre, la tarea de
/// sustitución espera este tiempo antes de acabar (simula un renombrado lento:
/// el efecto ya se produjo cuando llega el corte). Una entrada por nombre: las
/// pruebas que corren a la vez no se pisan.
static RETARDO_TRAS_RENOMBRAR_DE_PRUEBAS: Mutex<Vec<(String, Duration)>> = Mutex::new(Vec::new());

/// Fija el retardo de pruebas de la sustitución de los destinos que se llamen
/// `nombre` (sustituye el que ya tuviera ese nombre) o, con `None`, quita todos.
/// Solo para tests.
#[doc(hidden)]
pub fn fijar_retardo_tras_renombrar_de_pruebas(retardo: Option<(&str, Duration)>) {
    if let Ok(mut guardado) = RETARDO_TRAS_RENOMBRAR_DE_PRUEBAS.lock() {
        match retardo {
            Some((nombre, espera)) => {
                guardado.retain(|(otro, _)| otro != nombre);
                guardado.push((nombre.to_string(), espera));
            }
            None => guardado.clear(),
        }
    }
}

/// Quita el retardo de pruebas de los destinos que se llamen `nombre` (y solo ese:
/// otras pruebas en marcha conservan el suyo). Solo para tests.
#[doc(hidden)]
pub fn quitar_retardo_tras_renombrar_de_pruebas(nombre: &str) {
    if let Ok(mut guardado) = RETARDO_TRAS_RENOMBRAR_DE_PRUEBAS.lock() {
        guardado.retain(|(otro, _)| otro != nombre);
    }
}

fn retardo_de_pruebas(real: &str) -> Option<Duration> {
    let guardado = RETARDO_TRAS_RENOMBRAR_DE_PRUEBAS.lock().ok()?;
    guardado
        .iter()
        .find(|(nombre, _)| nombre == nombre_de(real))
        .map(|(_, espera)| *espera)
}

/// Anota en REGISTRO una escritura que se hizo después de que la petición se
/// cortara (la petición ya salió como `cortada`: el efecto se produjo igual y
/// REGISTRO anota cuando el efecto se ha producido). Quien llama ya consiguió
/// `MarcaSustitucion` para anotarla: es la única fila de esa escritura.
async fn anotar_escritura_tras_el_corte(
    estado: &Estado,
    peticion: &PeticionRemota,
    ruta: String,
    bytes: u64,
    sha256: String,
    con_sudo: bool,
) {
    let registro = Registro {
        herramienta: "escribir_fichero",
        host: Some(peticion.host.nombre.clone()),
        objetivo: ruta,
        modo: None,
        aprobacion: "aprobada",
        estado: "hecha_tras_corte",
        codigo: "-".to_string(),
        ms: 0,
        bytes: 0,
        tapados: 0,
        sudo: Some(crate::agentes::peticiones::SudoRegistro::segun(con_sudo)),
        escritura: Some((bytes, sha256)),
    };
    anotar_accion(
        estado,
        &peticion.identidad,
        Some(peticion.host.id),
        true,
        registro,
    )
    .await;
}

/// Sin sudo: temporal junto al destino, modo y dueño del original y el
/// renombrador de `sftp.rs`. Devuelve el original apartado que no se pudo
/// borrar tras sustituirlo, si lo hay (ver [`sftp::Sustitucion`]).
async fn escribir_por_sftp(
    contexto: &Contexto<'_>,
    peticion: &PeticionRemota,
    plan: &PlanEscritura,
    cancelar: &CancellationToken,
) -> Result<Option<String>, ErrorPuerta> {
    let auxiliares = contexto
        .auxiliares()
        .await
        .ok_or_else(|| fallo_remoto(MENSAJE_CANAL_PERDIDO))?;
    let temporal =
        nombre_temporal(&plan.real, &nuevo_id()).ok_or_else(|| invalida(MENSAJE_NOMBRE_LARGO))?;
    let retencion = retencion_de_pruebas(&plan.real);
    let guarda = GuardaTemporal::con_retardo(
        contexto.sesion.clone(),
        temporal.clone(),
        retencion.limpieza_lenta,
    );

    let resultado = async {
        // Nace en 600 si hay original (el contenido nunca está más abierto de lo
        // que estaba); un fichero nuevo, con el modo por defecto del usuario.
        let permisos = plan.existente.as_ref().map(|_| 0o600);
        subir(contexto, &temporal, plan.contenido.as_bytes(), permisos).await?;
        if !retencion.tras_subir.is_zero() {
            tokio::time::sleep(retencion.tras_subir).await;
        }
        if let Some(existente) = &plan.existente {
            // El dueño primero (cambiarlo puede quitar los bits setuid), el modo
            // después. El dueño es el mismo (si no, se habría ido por sudo); el
            // grupo puede no dejarse cambiar (el usuario no es de ese grupo): el
            // `chown` falla sin avisar, así que después se comprueba.
            let dueno = FileAttributes {
                uid: Some(existente.uid),
                gid: Some(existente.gid),
                ..FileAttributes::default()
            };
            let _ = timeout(
                PLAZO_METADATOS,
                contexto.sesion.set_metadata(temporal.clone(), dueno),
            )
            .await;
            let modo = FileAttributes {
                permissions: Some(existente.modo & 0o7777),
                ..FileAttributes::default()
            };
            contexto
                .fase(
                    PLAZO_METADATOS,
                    contexto.sesion.set_metadata(temporal.clone(), modo),
                )
                .await?;
            let puesto = contexto
                .consultar(PLAZO_METADATOS, contexto.sesion.metadata(temporal.clone()))
                .await?
                .ok_or_else(|| fallo_remoto(MENSAJE_CANAL_PERDIDO))?;
            if !conserva_dueno_y_grupo(existente, puesto.uid, puesto.gid) {
                return Err(fallo_remoto(MENSAJE_SIN_DUENO_NI_GRUPO));
            }
        }
        if cancelar.is_cancelled() {
            return Err(ErrorPuerta::nuevo(CodigoError::Cortada, MENSAJE_CORTADA));
        }
        // Lo último antes de sustituir: que el destino siga como estaba.
        verificar_antes_de_sustituir(contexto, plan).await?;
        if cancelar.is_cancelled() {
            return Err(ErrorPuerta::nuevo(CodigoError::Cortada, MENSAJE_CORTADA));
        }
        // La sustitución no se interrumpe: en tres pasos, soltarla a medias
        // dejaría el destino ausente y el original apartado. Si se corta con
        // ella en marcha, la tarea sigue sola y, si el destino llega a
        // sustituirse, lo anota en REGISTRO (la petición ya salió `cortada`).
        let sesion = contexto.sesion.clone();
        let renombrador = auxiliares.renombrador.clone();
        let real = plan.real.clone();
        let origen = temporal.clone();
        let es_nuevo = plan.existente.is_none();
        let estado = contexto.estado.clone();
        let peticion_tarea = peticion.clone();
        let ruta = plan.ruta.clone();
        let bytes = plan.contenido.len() as u64;
        let sha256 = plan.sha256_nuevo.clone();
        let cancelar_tarea = cancelar.clone();
        let marca = plan.marca.clone();
        // La tarea cuenta como limpieza pendiente: el apagado la espera (con su
        // tope) antes de cerrar el canal, para no dejar el original apartado.
        let tarea = limpiezas::lanzar_trabajo(async move {
            // Un fichero nuevo va con el `rename` de siempre, que no pisa nada
            // (en OpenSSH es `link()` + `unlink()`); uno existente, con el
            // renombrador que sustituye.
            let hecho = if es_nuevo {
                sftp::renombrar(&sesion, &origen, &real)
                    .await
                    .map(|()| None)
            } else {
                renombrador
                    .renombrar_sobre(&sesion, &origen, &real)
                    .await
                    .map(|sustitucion| sustitucion.apartado_sin_borrar)
            };
            if hecho.is_err() {
                let _ = timeout(PLAZO_BORRAR, sesion.remove_file(origen)).await;
            }
            // El efecto ya se produjo: se apunta antes de cualquier espera, para
            // que el cierre de la petición (si la `X` llega ahora, o ya llegó) lo
            // vea y lo anote.
            if hecho.is_ok() {
                marca.sustituido();
            }
            if let Some(espera) = retardo_de_pruebas(&real) {
                tokio::time::sleep(espera).await;
            }
            if hecho.is_ok() && cancelar_tarea.is_cancelled() && marca.reclamar_anotacion() {
                anotar_escritura_tras_el_corte(
                    &estado,
                    &peticion_tarea,
                    ruta,
                    bytes,
                    sha256,
                    false,
                )
                .await;
            }
            // Un fichero nuevo que no se pudo renombrar porque ya existe: alguien
            // lo creó mientras tanto.
            let existe_ahora = if hecho.is_err() && es_nuevo {
                timeout(PLAZO_METADATOS, sesion.symlink_metadata(real.clone()))
                    .await
                    .is_ok_and(|vista| vista.is_ok())
            } else {
                false
            };
            (hecho, existe_ahora)
        });
        match tarea.await {
            Ok((Ok(apartado), _)) => Ok(apartado),
            Ok((Err(_), true)) => Err(cambiado()),
            Ok((Err(motivo), false)) => Err(con_el_original_apartado(
                clasificar_error_remoto(&motivo),
                &motivo,
            )),
            Err(_) => Err(fallo_remoto(MENSAJE_CANAL_PERDIDO)),
        }
    }
    .await;
    match resultado {
        Ok(apartado) => {
            guarda.desarmar();
            Ok(apartado)
        }
        Err(error) => {
            guarda.borrar().await;
            Err(error)
        }
    }
}

/// Si la sustitución falló con el original apartado sin poder volver a su sitio
/// (lo dice el error del renombrador en tres pasos: [`sftp::original_apartado`]),
/// el agente lo sabe por el mensaje: es el contenido anterior de su fichero,
/// junto a él, y nadie más conoce su nombre. Del motivo no pasa nada más.
fn con_el_original_apartado(mut error: ErrorPuerta, motivo: &str) -> ErrorPuerta {
    match sftp::original_apartado(motivo) {
        Some((true, apartado)) => {
            error.mensaje = format!(
                "{} El contenido anterior del fichero quedó en {apartado}.",
                error.mensaje
            );
        }
        Some((false, apartado)) => {
            error.mensaje = format!(
                "{} Puede que el contenido anterior del fichero quedara en {apartado}.",
                error.mensaje
            );
        }
        None => {}
    }
    error
}

/// Cuánto se sigue mirando el destino, tras un corte con `agentes.sh escribir` ya
/// lanzado, por si el `mv` ya arrancado lo sustituye.
const PLAZO_SEGUIMIENTO: Duration = Duration::from_secs(20);

/// Lo más que se espera entre dos miradas del seguimiento (empiezan a 250 ms y se
/// duplican).
const ESPERA_MAXIMA_SEGUIMIENTO: Duration = Duration::from_secs(2);

/// Lo que se espera a cada lectura del destino en el seguimiento.
const PLAZO_LECTURA_SEGUIMIENTO: Duration = Duration::from_secs(8);

/// Solo para las pruebas: el plazo del seguimiento de los destinos que se llamen
/// así, para no esperar 20 s a lo que no ocurre. Una entrada por nombre: las
/// pruebas que corren a la vez no se pisan.
static PLAZO_SEGUIMIENTO_DE_PRUEBAS: Mutex<Vec<(String, Duration)>> = Mutex::new(Vec::new());

/// Fija el plazo del seguimiento de una escritura con sudo cortada, para los
/// destinos que se llamen `nombre` (o quita el de ese nombre, con `None`). Solo
/// para tests.
#[doc(hidden)]
pub fn fijar_plazo_de_seguimiento_de_pruebas(nombre: &str, plazo: Option<Duration>) {
    if let Ok(mut guardado) = PLAZO_SEGUIMIENTO_DE_PRUEBAS.lock() {
        guardado.retain(|(otro, _)| otro != nombre);
        if let Some(plazo) = plazo {
            guardado.push((nombre.to_string(), plazo));
        }
    }
}

fn plazo_de_seguimiento(real: &str) -> Duration {
    PLAZO_SEGUIMIENTO_DE_PRUEBAS
        .lock()
        .ok()
        .and_then(|guardado| {
            guardado
                .iter()
                .find(|(nombre, _)| nombre == nombre_de(real))
                .map(|(_, plazo)| *plazo)
        })
        .unwrap_or(PLAZO_SEGUIMIENTO)
}

/// Lo que hace falta para mirar, tras un corte, si el destino acabó sustituido.
struct DatosSeguimiento {
    estado: Estado,
    peticion: PeticionRemota,
    marca: MarcaSustitucion,
    /// Se pone a cierto cuando el host acepta el `exec` de `agentes.sh escribir`.
    lanzado: Arc<AtomicBool>,
    ruta: String,
    real: String,
    bytes: u64,
    sha256_nuevo: String,
    /// El SHA-256 del fichero que había (`None` si era nuevo).
    sha256_original: Option<String>,
}

/// Vigila que una escritura con sudo no se pierda de vista: si el futuro se suelta
/// (la petición se corta con `X`, se cierra la conexión del agente o pasa su
/// plazo máximo) o `correr_escribir` acaba sin saber cómo terminó el script, con
/// el script ya lanzado, el `mv` que ya hubiera arrancado se completa en el host
/// aunque nadie lo espere. En su `Drop` lanza una tarea desprendida
/// (`seguir_tras_el_corte`) que lo mira por SFTP, con plazo, y lo anota.
/// `desarmar` la quita cuando se sabe cómo acabó el script (un código de salida).
struct SeguimientoTrasCorte {
    datos: Option<DatosSeguimiento>,
}

impl SeguimientoTrasCorte {
    fn desarmar(&mut self) {
        self.datos = None;
    }
}

impl Drop for SeguimientoTrasCorte {
    fn drop(&mut self) {
        let Some(datos) = self.datos.take() else {
            return;
        };
        if !datos.lanzado.load(Ordering::SeqCst) {
            return;
        }
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        runtime.spawn(seguir_tras_el_corte(datos));
    }
}

/// El SHA-256 que tiene ahora el destino, leído por SFTP con el canal registrado
/// del host (sin diálogos). `None` si no se pudo (el fichero aún no existe, no es
/// legible, el host no contesta…).
async fn sha256_del_destino(datos: &DatosSeguimiento) -> Option<String> {
    let lectura = async {
        let contexto = Contexto::abrir(&datos.estado, &datos.peticion).await.ok()?;
        leer_existente(&contexto, &datos.real)
            .await
            .ok()
            .map(|existente| existente.datos.sha256)
    };
    timeout(PLAZO_LECTURA_SEGUIMIENTO, lectura)
        .await
        .ok()
        .flatten()
}

/// La tarea desprendida de [`SeguimientoTrasCorte`]: solo lee. Mira el destino
/// con un intervalo creciente hasta `plazo_de_seguimiento`; si pasa a tener el
/// SHA-256 nuevo, lo anota (`hecha_tras_corte`, una sola vez) y termina. Si el
/// servidor se apaga, para.
async fn seguir_tras_el_corte(datos: DatosSeguimiento) {
    // Con el mismo contenido de antes no se puede distinguir una escritura.
    if datos.sha256_original.as_deref() == Some(datos.sha256_nuevo.as_str()) {
        return;
    }
    let fin = tokio::time::Instant::now() + plazo_de_seguimiento(&datos.real);
    let mut espera = Duration::from_millis(250);
    loop {
        if datos.estado.lock().await.apagando {
            return;
        }
        if sha256_del_destino(&datos).await.as_deref() == Some(datos.sha256_nuevo.as_str()) {
            if datos.marca.ver_sustituido_y_reclamar() {
                anotar_escritura_tras_el_corte(
                    &datos.estado,
                    &datos.peticion,
                    datos.ruta,
                    datos.bytes,
                    datos.sha256_nuevo,
                    true,
                )
                .await;
            }
            return;
        }
        let ahora = tokio::time::Instant::now();
        if ahora >= fin {
            return;
        }
        tokio::time::sleep(espera.min(fin - ahora)).await;
        espera = (espera * 2).min(ESPERA_MAXIMA_SEGUIMIENTO);
    }
}

/// Con sudo: el contenido sube a un temporal propio y `agentes.sh escribir` lo
/// instala junto al destino y lo pone encima, orden a orden con sudo.
///
/// Límite: ssh no mata el script al cerrar el canal. Si la petición se corta (o
/// pasa su plazo) con el script ya lanzado, el script se para en su siguiente
/// latido (escribe en un canal cerrado), pero un `mv` que ya arrancó se completa.
/// Como el futuro se suelta sin poder mirar nada, el `SeguimientoTrasCorte` lanza
/// una tarea desprendida, de solo lectura y con plazo (`PLAZO_SEGUIMIENTO`), que lee
/// el destino por SFTP y, si es el nuevo, anota `hecha_tras_corte`. No se
/// reintenta nada ni se toca el host.
async fn escribir_con_sudo(
    contexto: &Contexto<'_>,
    estado: &Estado,
    peticion: &PeticionRemota,
    plan: &PlanEscritura,
    clave: Option<&Secreto>,
    cancelar: &CancellationToken,
) -> Result<(), ErrorPuerta> {
    if nombre_temporal(&plan.real, "000000000000").is_none() {
        return Err(invalida(MENSAJE_NOMBRE_LARGO));
    }
    let id = nuevo_id();
    let (modo, uid, gid) = match &plan.existente {
        Some(existente) => (existente.modo & 0o7777, existente.uid, existente.gid),
        None => (MODO_NUEVO_CON_SUDO, 0, 0),
    };

    // El temporal propio: en /tmp o, si no sirve, en el directorio de inicio.
    let mut candidatos = vec![format!("{DIRECTORIO_TEMPORAL_SUDO}/.magi-agente-{id}")];
    let inicio = contexto.inicio.trim_end_matches('/');
    if inicio.starts_with('/') && !inicio.contains(['\n', '\r', '\0']) {
        candidatos.push(format!("{inicio}/.magi-agente-{id}"));
    }
    let mut subido: Option<(String, GuardaTemporal)> = None;
    let mut ultimo_error = fallo_remoto(MENSAJE_CANAL_PERDIDO);
    for candidato in candidatos {
        let guarda = GuardaTemporal::nueva(contexto.sesion.clone(), candidato.clone());
        match subir(contexto, &candidato, plan.contenido.as_bytes(), Some(0o600)).await {
            Ok(()) => {
                subido = Some((candidato, guarda));
                break;
            }
            Err(error) => {
                guarda.borrar().await;
                ultimo_error = error;
            }
        }
    }
    let Some((temporal, guarda)) = subido else {
        return Err(ultimo_error);
    };

    let lanzado = Arc::new(AtomicBool::new(false));
    let mut seguimiento = SeguimientoTrasCorte {
        datos: Some(DatosSeguimiento {
            estado: estado.clone(),
            peticion: peticion.clone(),
            marca: plan.marca.clone(),
            lanzado: lanzado.clone(),
            ruta: plan.ruta.clone(),
            real: plan.real.clone(),
            bytes: plan.contenido.len() as u64,
            sha256_nuevo: plan.sha256_nuevo.clone(),
            sha256_original: plan
                .existente
                .as_ref()
                .map(|existente| existente.sha256.clone()),
        }),
    };
    let resultado = async {
        if cancelar.is_cancelled() {
            return Err(ErrorPuerta::nuevo(CodigoError::Cortada, MENSAJE_CORTADA));
        }
        // El SHA-256 del original (o `-` si no existía): el script comprueba con
        // sudo, justo antes del `mv`, que el destino sigue siendo ese.
        let sha256_original = plan
            .existente
            .as_ref()
            .map_or_else(|| "-".to_string(), |existente| existente.sha256.clone());
        let datos = [
            temporal.clone(),
            plan.real.clone(),
            format!("{modo:04o}"),
            uid.to_string(),
            gid.to_string(),
            id.clone(),
            plan.sha256_nuevo.clone(),
            sha256_original,
        ];
        let codigo_del_script = correr_escribir(estado, peticion, &datos, clave, &lanzado).await?;
        if codigo_del_script.is_some() {
            // Se sabe cómo acabó: nada que vigilar.
            seguimiento.desarmar();
        }
        match codigo_del_script {
            Some(0) => {
                // El `mv` se hizo: si la petición se corta ahora (antes de que
                // se cierre), el cierre lo anota.
                plan.marca.sustituido();
                Ok(())
            }
            Some(SALIDA_FALLO_INSTALL) => Err(fallo_remoto(
                "El host no pudo instalar el fichero nuevo junto al destino ni darle su modo (¿sin espacio \
                 o sin permiso?). El original queda como estaba.",
            )),
            Some(SALIDA_CAMBIADO) => Err(cambiado()),
            Some(SALIDA_DESTINO_MOVIDO) => Err(ErrorPuerta::nuevo(
                CodigoError::Cambiado,
                MENSAJE_RUTA_MOVIDA,
            )),
            Some(SALIDA_FALLO_MV) => Err(fallo_remoto(
                "El host no pudo poner el fichero nuevo en su sitio. El original queda como estaba.",
            )),
            Some(SALIDA_HASH_DISTINTO) => Err(ErrorPuerta::nuevo(
                CodigoError::Cambiado,
                "Lo que MAGI iba a instalar con sudo ya no era lo que subió (alguien cambió su temporal \
                 en el host). No se escribió nada: vuelve a pedirlo.",
            )),
            Some(SALIDA_SIN_HASH) => Err(fallo_remoto(
                "El host no tiene sha256sum ni shasum, así que MAGI no puede comprobar lo que instala \
                 con sudo y no escribe nada.",
            )),
            Some(66) => Err(fallo_remoto(
                "El directorio del destino o el temporal de MAGI ya no existen en el host. No se escribió nada.",
            )),
            Some(codigo) => Err(error_de_sudo(codigo)),
            None => Err(ErrorPuerta::nuevo(
                CodigoError::HostInalcanzable,
                MENSAJE_INALCANZABLE,
            )),
        }
    }
    .await;
    // El script ya lo borra; esto cubre el camino en que no llegó a correr.
    guarda.borrar().await;
    resultado
}

/// La respuesta al agente: ruta, bytes, SHA-256 y si fue con sudo.
fn respuesta_de_escritura(plan: &PlanEscritura, apartado: Option<&str>) -> RespuestaHerramienta {
    let bytes = plan.contenido.len();
    let creado = plan.existente.is_none();
    let mut texto = format!(
        "fichero {}: {} · {bytes} bytes · SHA-256 {}{}\n",
        if creado { "creado" } else { "escrito" },
        plan.ruta,
        plan.sha256_nuevo,
        if plan.con_sudo { " · con sudo" } else { "" },
    );
    // El original apartado que no se pudo borrar (en tres pasos): guarda el
    // contenido anterior del fichero del agente, junto a él, y nadie más sabe
    // su nombre. Va aquí y no al log.
    if let Some(apartado) = apartado {
        texto.push_str(&format!(
            "aviso: el contenido anterior quedó en {apartado} (no se pudo borrar)\n"
        ));
    }
    let mut datos = json!({
        "ruta": plan.ruta,
        "bytes": bytes,
        "sha256": plan.sha256_nuevo,
        "con_sudo": plan.con_sudo,
        "creado": creado,
    });
    if let Some(apartado) = apartado {
        datos["apartado_sin_borrar"] = json!(apartado);
    }
    RespuestaHerramienta {
        datos,
        bytes_devueltos: texto.len(),
        tapados: 0,
        texto,
        codigo_salida: None,
    }
}

// ----------------------------------------------------------------- pruebas

#[cfg(test)]
mod pruebas {
    use super::*;

    fn existente(modo: u32, uid: u32, gid: u32) -> FicheroExistente {
        FicheroExistente {
            tamano: 10,
            mtime: 1_800_000_000,
            sha256: "ab".repeat(32),
            modo,
            uid,
            gid,
        }
    }

    fn directorio(modo: u32, uid: u32) -> DirectorioDestino {
        DirectorioDestino {
            uid: Some(uid),
            modo,
        }
    }

    #[test]
    fn el_sha256_va_en_hexadecimal_minuscula() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn un_fichero_nuevo_se_ensena_entero_como_anadido() {
        let diff = diff_unificado("/etc/app.conf", None, "uno\ndos\n");
        assert!(
            diff.starts_with("--- /dev/null\n+++ /etc/app.conf (fichero nuevo)\n"),
            "{diff}"
        );
        assert!(diff.contains("@@ -0,0 +1,2 @@"), "{diff}");
        assert!(diff.contains("\n+uno\n+dos\n"), "{diff}");
        assert!(!diff.contains("\n-"), "{diff}");
    }

    #[test]
    fn el_diff_de_un_cambio_lleva_tres_lineas_de_contexto() {
        let antes: String = (1..=20).map(|n| format!("linea {n}\n")).collect();
        let despues = antes.replace("linea 10\n", "LINEA DIEZ\n");
        let diff = diff_unificado("/etc/app.conf", Some(&antes), &despues);
        assert!(
            diff.starts_with("--- /etc/app.conf (actual)\n+++ /etc/app.conf (nuevo contenido)\n"),
            "{diff}"
        );
        assert!(diff.contains("@@ -7,7 +7,7 @@"), "{diff}");
        assert!(diff.contains("-linea 10\n+LINEA DIEZ\n"), "{diff}");
        // Tres de contexto por cada lado y ninguna más.
        assert!(diff.contains(" linea 7\n"));
        assert!(diff.contains(" linea 13\n"));
        assert!(!diff.contains(" linea 6\n"));
        assert!(!diff.contains(" linea 14\n"));
    }

    #[test]
    fn un_diff_sin_cambios_lo_dice() {
        let diff = diff_unificado("/etc/app.conf", Some("igual\n"), "igual\n");
        assert!(diff.contains("sin cambios"), "{diff}");
    }

    #[test]
    fn un_fichero_sin_salto_de_linea_final_lo_marca() {
        let diff = diff_unificado("/etc/app.conf", Some("a\nb"), "a\nc");
        assert!(diff.contains("No newline at end of file"), "{diff}");
    }

    #[test]
    fn el_texto_nuevo_en_utf8_va_entero() {
        let diff = diff_unificado("/etc/app.conf", Some("año\n"), "año ñandú ✓\n");
        assert!(diff.contains("-año\n+año ñandú ✓\n"), "{diff}");
    }

    #[test]
    fn un_diff_que_la_persona_no_veria_entero_no_pasa() {
        // Todas las líneas cambian, con casi 1 MiB por cada lado: el diff pasa
        // de 2 MiB.
        let antes: String = (0..130_000).map(|n| format!("x{n}\n")).collect();
        let despues: String = (0..130_000).map(|n| format!("y{n}\n")).collect();
        assert!(antes.len() <= MAX_CONTENIDO_BYTES && despues.len() <= MAX_CONTENIDO_BYTES);
        let error = diff_revisable("/f", Some(&antes), &despues).unwrap_err();
        assert_eq!(error.codigo, CodigoError::DemasiadoGrande);
        // Un cambio normal pasa.
        assert!(diff_revisable("/f", Some("a\n"), "b\n").is_ok());
    }

    #[test]
    fn el_peso_en_pantalla_cuenta_el_escapado_y_los_controles() {
        assert_eq!(peso_en_pantalla("abc"), 3);
        assert_eq!(peso_en_pantalla("a\nb"), 4);
        assert_eq!(peso_en_pantalla("\"\\"), 4);
        assert_eq!(peso_en_pantalla("\u{1}"), 3);
        assert_eq!(peso_en_pantalla("ñ"), 2);
    }

    #[test]
    fn el_nombre_del_temporal_cuelga_del_destino_y_tiene_tope() {
        assert_eq!(
            nombre_temporal("/etc/nginx/app.conf", "0123456789ab").as_deref(),
            Some("/etc/nginx/app.conf.magi-nuevo-0123456789ab")
        );
        let largo = format!("/tmp/{}", "x".repeat(MAX_NOMBRE_BYTES + 1));
        assert_eq!(nombre_temporal(&largo, "0123456789ab"), None);
        let justo = format!("/tmp/{}", "x".repeat(MAX_NOMBRE_BYTES));
        assert!(nombre_temporal(&justo, "0123456789ab").is_some());
    }

    #[test]
    fn los_identificadores_son_doce_cifras_hexadecimales_y_no_se_repiten() {
        let uno = nuevo_id();
        let otro = nuevo_id();
        assert_eq!(uno.len(), 12);
        assert!(uno.chars().all(|c| c.is_ascii_hexdigit()), "{uno}");
        assert_ne!(uno, otro);
    }

    #[test]
    fn el_texto_con_nul_no_es_texto() {
        assert!(es_texto("hola\n"));
        assert!(!es_texto("ho\0la"));
    }

    #[test]
    fn el_modo_sale_en_octal_sin_ceros_de_mas() {
        assert_eq!(modo_octal(0o644), "644");
        assert_eq!(modo_octal(0o100_644), "644");
        assert_eq!(modo_octal(0o4755), "4755");
        assert_eq!(modo_octal(0o600), "600");
    }

    #[test]
    fn root_nunca_necesita_sudo() {
        let e = existente(0o644, 1000, 1000);
        assert_eq!(
            decidir_sudo(Some(&e), &directorio(0o755, 0), Some(0)),
            DecisionSudo::No
        );
    }

    #[test]
    fn sin_saber_quien_es_el_usuario_se_pregunta_al_host() {
        assert_eq!(
            decidir_sudo(None, &directorio(0o755, 0), None),
            DecisionSudo::Duda
        );
    }

    #[test]
    fn un_fichero_de_otro_usuario_va_con_sudo_aunque_el_directorio_se_pueda_escribir() {
        let e = existente(0o664, 33, 33);
        assert_eq!(
            decidir_sudo(Some(&e), &directorio(0o777, 1000), Some(1000)),
            DecisionSudo::Si
        );
    }

    #[test]
    fn en_su_propio_directorio_y_con_su_propio_fichero_no_hace_falta() {
        let e = existente(0o644, 1000, 1000);
        assert_eq!(
            decidir_sudo(Some(&e), &directorio(0o755, 1000), Some(1000)),
            DecisionSudo::No
        );
        assert_eq!(
            decidir_sudo(None, &directorio(0o700, 1000), Some(1000)),
            DecisionSudo::No
        );
    }

    #[test]
    fn un_directorio_propio_sin_escritura_pide_sudo_aunque_el_grupo_o_los_otros_puedan() {
        // Mandan los bits del dueño y solo ellos.
        assert_eq!(
            decidir_sudo(None, &directorio(0o577, 1000), Some(1000)),
            DecisionSudo::Si
        );
        assert_eq!(
            decidir_sudo(None, &directorio(0o600, 1000), Some(1000)),
            DecisionSudo::Si
        );
    }

    #[test]
    fn un_directorio_de_root_sin_escritura_para_otros_pide_sudo() {
        let e = existente(0o644, 1000, 1000);
        assert_eq!(
            decidir_sudo(Some(&e), &directorio(0o755, 0), Some(1000)),
            DecisionSudo::Si
        );
        assert_eq!(
            decidir_sudo(None, &directorio(0o750, 0), Some(1000)),
            DecisionSudo::Si
        );
    }

    #[test]
    fn un_directorio_para_todos_no_pide_sudo_y_uno_de_grupo_se_pregunta() {
        assert_eq!(
            decidir_sudo(None, &directorio(0o1777, 0), Some(1000)),
            DecisionSudo::No
        );
        assert_eq!(
            decidir_sudo(None, &directorio(0o775, 0), Some(1000)),
            DecisionSudo::Duda
        );
        // Escribible por todos pero sin poder entrar: no sirve.
        assert_eq!(
            decidir_sudo(None, &directorio(0o702, 0), Some(1000)),
            DecisionSudo::Si
        );
    }

    #[test]
    fn la_cabecera_dice_modo_dueno_sudo_y_enlace() {
        let nombres = MapaNombres::desde_textos(
            "root:x:0:0:root:/root:/bin/sh\nusuario:x:1000:1000::/home/usuario:/bin/sh\n",
            "root:x:0:\nusuario:x:1000:\n",
        );
        let e = existente(0o644, 0, 0);
        assert_eq!(
            cabecera_de(Some(&e), &nombres, true, None),
            "644 root:root · con sudo"
        );
        let e = existente(0o640, 1000, 1000);
        assert_eq!(
            cabecera_de(Some(&e), &nombres, false, Some("/srv/real.conf")),
            "640 usuario:usuario · enlace a /srv/real.conf"
        );
        let e = existente(0o600, 4242, 4243);
        assert_eq!(
            cabecera_de(Some(&e), &nombres, false, None),
            "600 4242:4243"
        );
        assert_eq!(
            cabecera_de(None, &nombres, true, None),
            "nuevo · 644 root:root · con sudo"
        );
        assert_eq!(
            cabecera_de(None, &nombres, false, None),
            "nuevo · modo por defecto del usuario"
        );
    }

    #[test]
    fn el_dueno_y_el_grupo_se_conservan_solo_si_los_dos_coinciden() {
        let e = existente(0o640, 1000, 33);
        assert!(conserva_dueno_y_grupo(&e, Some(1000), Some(33)));
        // El `chown` no pudo cambiar el grupo (el usuario no es de él): se queda
        // con el del usuario, y eso no es conservar.
        assert!(!conserva_dueno_y_grupo(&e, Some(1000), Some(1000)));
        assert!(!conserva_dueno_y_grupo(&e, Some(1001), Some(33)));
        // El host no dijo el dueño o el grupo: no se sabe, no se conserva.
        assert!(!conserva_dueno_y_grupo(&e, None, Some(33)));
        assert!(!conserva_dueno_y_grupo(&e, Some(1000), None));
        assert!(!conserva_dueno_y_grupo(&e, None, None));
    }

    #[test]
    fn un_fichero_que_ya_no_es_lo_que_era_es_un_cambio_y_un_fallo_de_red_sigue_siendolo() {
        for codigo in [
            CodigoError::PeticionInvalida,
            CodigoError::DemasiadoGrande,
            CodigoError::NoExiste,
        ] {
            let error = como_cambio_si_ya_no_es_lo_que_era(ErrorPuerta::nuevo(codigo, "x"));
            assert_eq!(error.codigo, CodigoError::Cambiado, "{codigo:?}");
        }
        for codigo in [
            CodigoError::HostInalcanzable,
            CodigoError::PlazoAgotado,
            CodigoError::FalloRemoto,
        ] {
            let error = como_cambio_si_ya_no_es_lo_que_era(ErrorPuerta::nuevo(codigo, "x"));
            assert_eq!(error.codigo, codigo);
        }
    }

    #[test]
    fn el_retardo_de_pruebas_solo_afecta_al_destino_que_se_nombra() {
        fijar_retardo_tras_renombrar_de_pruebas(Some(("lento.conf", Duration::from_millis(7))));
        assert_eq!(
            retardo_de_pruebas("/etc/lento.conf"),
            Some(Duration::from_millis(7))
        );
        assert_eq!(retardo_de_pruebas("/etc/otro.conf"), None);
        fijar_retardo_tras_renombrar_de_pruebas(None);
        assert_eq!(retardo_de_pruebas("/etc/lento.conf"), None);
    }

    #[test]
    fn la_marca_de_sustitucion_solo_se_anota_una_vez_y_solo_si_se_sustituyo() {
        let marca = MarcaSustitucion::default();
        // Sin sustituir, nadie tiene nada que anotar.
        assert!(!marca.esta_sustituido());
        assert!(!marca.reclamar_anotacion());
        marca.sustituido();
        assert!(marca.esta_sustituido());
        // Todas las copias del plan ven lo mismo, y solo una gana el derecho a
        // escribir la fila.
        let copia = marca.clone();
        assert!(copia.reclamar_anotacion());
        assert!(!marca.reclamar_anotacion());
        assert!(!copia.reclamar_anotacion());
        // Sustituir otra vez no deshace lo anotado.
        marca.sustituido();
        assert!(!marca.reclamar_anotacion());
        assert!(!marca.ver_sustituido_y_reclamar());
    }

    #[test]
    fn el_seguimiento_de_sudo_reclama_la_anotacion_aunque_nadie_hubiera_visto_la_sustitucion() {
        // Una escritura con sudo cortada: la marca sigue sin sustituir porque
        // nadie supo cómo acabó el script; el seguimiento la ve con sus ojos.
        let marca = MarcaSustitucion::default();
        assert!(marca.ver_sustituido_y_reclamar());
        // Y después, ni el cierre de la petición ni otra mirada la repiten.
        assert!(!marca.reclamar_anotacion());
        assert!(!marca.ver_sustituido_y_reclamar());

        // Si el cierre de la petición ya la había visto y anotado, tampoco.
        let marca = MarcaSustitucion::default();
        marca.sustituido();
        assert!(marca.reclamar_anotacion());
        assert!(!marca.ver_sustituido_y_reclamar());
    }

    #[test]
    fn varias_tareas_a_la_vez_anotan_exactamente_una_vez() {
        let marca = MarcaSustitucion::default();
        marca.sustituido();
        let ganadoras = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|ambito| {
            for _ in 0..16 {
                ambito.spawn(|| {
                    if marca.reclamar_anotacion() {
                        ganadoras.fetch_add(1, Ordering::SeqCst);
                    }
                });
            }
        });
        assert_eq!(ganadoras.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn el_plazo_de_seguimiento_se_puede_acortar_solo_para_el_destino_que_se_nombra() {
        assert_eq!(plazo_de_seguimiento("/etc/corto.conf"), PLAZO_SEGUIMIENTO);
        fijar_plazo_de_seguimiento_de_pruebas("corto.conf", Some(Duration::from_millis(5)));
        assert_eq!(
            plazo_de_seguimiento("/etc/corto.conf"),
            Duration::from_millis(5)
        );
        assert_eq!(plazo_de_seguimiento("/etc/otro.conf"), PLAZO_SEGUIMIENTO);
        fijar_plazo_de_seguimiento_de_pruebas("corto.conf", None);
        assert_eq!(plazo_de_seguimiento("/etc/corto.conf"), PLAZO_SEGUIMIENTO);
    }

    #[test]
    fn la_respuesta_lleva_ruta_bytes_sha_y_sudo() {
        let plan = PlanEscritura {
            ruta: "/etc/app.conf".into(),
            real: "/etc/app.conf".into(),
            contenido: "hola\n".into(),
            crear: true,
            existente: None,
            con_sudo: true,
            sha256_nuevo: sha256_hex(b"hola\n"),
            marca: MarcaSustitucion::default(),
        };
        let respuesta = respuesta_de_escritura(&plan, None);
        assert_eq!(respuesta.datos["ruta"], "/etc/app.conf");
        assert_eq!(respuesta.datos["bytes"], 5);
        assert_eq!(respuesta.datos["sha256"], sha256_hex(b"hola\n"));
        assert_eq!(respuesta.datos["con_sudo"], true);
        assert_eq!(respuesta.datos["creado"], true);
        assert!(respuesta.datos.get("apartado_sin_borrar").is_none());
        assert!(respuesta.texto.contains("fichero creado: /etc/app.conf"));
        assert!(respuesta.texto.contains("con sudo"));
        assert!(!respuesta.texto.contains("aviso"));
        assert_eq!(respuesta.bytes_devueltos, respuesta.texto.len());
        assert_eq!(respuesta.tapados, 0);
        assert_eq!(respuesta.codigo_salida, None);
    }

    /// D505: si la sustitución falla con el original apartado sin poder volver,
    /// el mensaje del agente dice dónde quedó; el resto del motivo, no.
    #[test]
    fn el_error_dice_donde_quedo_el_original_apartado() {
        let apartado = "/srv/app/app.conf.magi-viejo-0123456789ab";
        let base = || {
            ErrorPuerta::nuevo(
                CodigoError::FalloRemoto,
                "El host devolvió un fallo y MAGI no pudo completar la petición.",
            )
        };
        let error = con_el_original_apartado(
            base(),
            &format!("Failure: detalle del host; el original quedó en {apartado}"),
        );
        assert_eq!(error.codigo, CodigoError::FalloRemoto);
        assert!(
            error.mensaje.ends_with(&format!(
                "El contenido anterior del fichero quedó en {apartado}."
            )),
            "{}",
            error.mensaje
        );
        assert!(!error.mensaje.contains("detalle del host"));
        let error = con_el_original_apartado(
            base(),
            &format!("Failure; puede que el original quedara en {apartado}"),
        );
        assert!(
            error.mensaje.ends_with(&format!(
                "Puede que el contenido anterior del fichero quedara en {apartado}."
            )),
            "{}",
            error.mensaje
        );
        assert_eq!(
            con_el_original_apartado(base(), "Failure: otra cosa"),
            base()
        );
    }

    /// D505: el original apartado que no se pudo borrar tras sustituirlo (en
    /// tres pasos) guarda el contenido anterior con un nombre que nadie más
    /// conoce: el agente que escribió lo sabe por su resultado.
    #[test]
    fn la_respuesta_dice_el_original_apartado_que_no_se_pudo_borrar() {
        let apartado = "/srv/app/app.conf.magi-viejo-0123456789ab";
        let plan = PlanEscritura {
            ruta: "/srv/app/app.conf".into(),
            real: "/srv/app/app.conf".into(),
            contenido: "nuevo\n".into(),
            crear: false,
            existente: Some(existente(0o644, 1000, 1000)),
            con_sudo: false,
            sha256_nuevo: sha256_hex(b"nuevo\n"),
            marca: MarcaSustitucion::default(),
        };
        let respuesta = respuesta_de_escritura(&plan, Some(apartado));
        assert_eq!(respuesta.datos["apartado_sin_borrar"], apartado);
        assert_eq!(respuesta.datos["creado"], false);
        assert!(
            respuesta.texto.contains(&format!(
                "aviso: el contenido anterior quedó en {apartado} (no se pudo borrar)"
            )),
            "{}",
            respuesta.texto
        );
        assert_eq!(respuesta.bytes_devueltos, respuesta.texto.len());
    }
}
