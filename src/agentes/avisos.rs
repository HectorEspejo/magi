//! Avisos del escritorio por las peticiones de agente que esperan aprobación
//! (informe de la Fase 18, §4.3 y §7.13).
//!
//! Cuando una petición queda pendiente y no hay ninguna ventana de MAGI
//! conectada (`[agentes] aviso_escritorio = "sin_ventana"`, lo normal), el
//! servidor lanza un aviso del escritorio con **solo el agente y el host** (T140):
//! «MAGI · claude pide aprobación · web-01». Nunca la orden, la ruta, el diff ni
//! nada del inventario más allá del nombre del host. Si llegan varias en la
//! misma ráfaga (10 s), sale **un** aviso: «MAGI · 3 peticiones de agentes».
//!
//! - **Linux:** `notify-send --app-name=MAGI MAGI "<texto>"`.
//! - **macOS:** `osascript -e 'on run argv' -e 'display notification (item 1 of
//!   argv) with title "MAGI"' -e 'end run' "<texto>"`: el texto va como
//!   **argumento**, nunca dentro del script (no hay nada que escapar ni nada que
//!   se pueda inyectar).
//!
//! Siempre sin shell, con plazo de [`PLAZO_ORDEN`] y matando el proceso si lo
//! vence, y sin bloquear el servidor (se lanza desde una tarea). Si la
//! herramienta no está en el `PATH`, no sale nada y se deja una línea en el log
//! sin datos. Lo puro (textos, argumentos, política y ráfagas) está aquí, con sus
//! pruebas; quien decide cuándo avisar es `servidor::puerta_peticiones`.

use std::collections::HashMap;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{LazyLock, Mutex, PoisonError};
use std::time::Duration;

use tracing::{debug, info};

use crate::config::{AvisoEscritorioAgentes, Rutas};

/// Si llegan varias peticiones en este tiempo, sale un solo aviso.
pub const VENTANA_RAFAGA: Duration = Duration::from_secs(10);

/// Plazo de la orden del aviso: si lo vence se mata el proceso.
pub const PLAZO_ORDEN: Duration = Duration::from_secs(5);

/// Largo máximo (en caracteres) del nombre del agente y del host en el texto.
const MAX_NOMBRE: usize = 48;

/// La herramienta de avisos de esta plataforma.
#[cfg(target_os = "macos")]
pub const HERRAMIENTA: &str = "osascript";
#[cfg(not(target_os = "macos"))]
pub const HERRAMIENTA: &str = "notify-send";

// ------------------------------------------------------------------ textos

/// Quita de un nombre lo que no debe llegar a un aviso: caracteres de control,
/// espacios raros y marcas de dirección o de anchura cero (un nombre de host
/// lo escribe una persona, y el del agente, aunque se valida al crearlo, no
/// debe dar por hecho nada). Colapsa los espacios y lo acota.
#[must_use]
pub fn sanear(texto: &str) -> String {
    let mut limpio = String::new();
    let mut separar = false;
    for caracter in texto.chars() {
        let invisible = matches!(
            caracter,
            '\u{200B}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{206F}'
                | '\u{00AD}'
                | '\u{FEFF}'
                | '\u{FFF9}'..='\u{FFFB}'
                | '\u{E0000}'..='\u{E007F}'
        );
        if caracter.is_control() || caracter.is_whitespace() || invisible {
            separar = !limpio.is_empty();
            continue;
        }
        if separar {
            limpio.push(' ');
            separar = false;
        }
        limpio.push(caracter);
    }
    if limpio.chars().count() > MAX_NOMBRE {
        limpio = limpio.chars().take(MAX_NOMBRE - 1).collect::<String>() + "…";
    }
    limpio
}

/// «MAGI · claude pide aprobación · web-01».
#[must_use]
pub fn texto_individual(agente: &str, host: &str) -> String {
    let agente = sanear(agente);
    let host = sanear(host);
    let agente = if agente.is_empty() {
        "un agente".to_string()
    } else {
        agente
    };
    let host = if host.is_empty() {
        "un host".to_string()
    } else {
        host
    };
    format!("MAGI · {agente} pide aprobación · {host}")
}

/// «MAGI · 3 peticiones de agentes».
#[must_use]
pub fn texto_resumen(cuantas: usize) -> String {
    format!("MAGI · {cuantas} peticiones de agentes")
}

/// El texto del aviso de una ráfaga: el de la petición si es una, el resumen si
/// son varias y nada si no queda ninguna. `pendientes` son pares (agente, host).
#[must_use]
pub fn texto_de_rafaga(pendientes: &[(String, String)]) -> Option<String> {
    match pendientes {
        [] => None,
        [(agente, host)] => Some(texto_individual(agente, host)),
        varias => Some(texto_resumen(varias.len())),
    }
}

// ------------------------------------------------------------- argumentos

/// Argumentos de `notify-send`: el texto va suelto, nunca por un shell.
#[must_use]
pub fn argumentos_notify_send(texto: &str) -> Vec<String> {
    vec![
        "--app-name=MAGI".to_string(),
        "MAGI".to_string(),
        texto.to_string(),
    ]
}

/// Argumentos de `osascript`: el script es fijo y el texto entra como
/// argumento (`item 1 of argv`), nunca dentro del script.
#[must_use]
pub fn argumentos_osascript(texto: &str) -> Vec<String> {
    vec![
        "-e".to_string(),
        "on run argv".to_string(),
        "-e".to_string(),
        "display notification (item 1 of argv) with title \"MAGI\"".to_string(),
        "-e".to_string(),
        "end run".to_string(),
        texto.to_string(),
    ]
}

/// Los argumentos de la herramienta de esta plataforma.
#[must_use]
pub fn argumentos(texto: &str) -> Vec<String> {
    if cfg!(target_os = "macos") {
        argumentos_osascript(texto)
    } else {
        argumentos_notify_send(texto)
    }
}

// --------------------------------------------------------------- política

/// ¿Sale el aviso con esta política y estas ventanas conectadas?
#[must_use]
pub fn debe_avisar(politica: AvisoEscritorioAgentes, ventanas: usize) -> bool {
    match politica {
        AvisoEscritorioAgentes::Nunca => false,
        AvisoEscritorioAgentes::Siempre => true,
        AvisoEscritorioAgentes::SinVentana => ventanas == 0,
    }
}

/// Una ráfaga de avisos: la primera petición pendiente la abre y las que lleguen
/// mientras siga abierta no abren otra. Quien la abrió la cierra al terminar su
/// ventana de [`VENTANA_RAFAGA`] y lanza **un** aviso con todas.
#[derive(Debug, Default)]
pub struct Rafaga {
    abierta: bool,
}

impl Rafaga {
    /// Abre la ráfaga. `true` si la abre esta llamada (quien la abre es quien
    /// espera la ventana); `false` si ya estaba abierta.
    pub fn abrir(&mut self) -> bool {
        if self.abierta {
            false
        } else {
            self.abierta = true;
            true
        }
    }

    pub fn cerrar(&mut self) {
        self.abierta = false;
    }

    #[must_use]
    pub fn abierta(&self) -> bool {
        self.abierta
    }
}

// ---------------------------------------------------------------- lanzar

/// Cómo acabó el intento de avisar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResultadoAviso {
    /// La herramienta salió con 0.
    Enviado,
    /// No hay herramienta de avisos en el `PATH`: no sale nada.
    SinHerramienta,
    /// La herramienta falló, no arrancó o venció su plazo.
    Fallo,
}

/// `PATH` que usan las pruebas de un servidor (por su directorio de puerta) en
/// vez del del proceso: así una prueba pone su `notify-send` falso sin tocar el
/// entorno de todo el proceso de pruebas.
static PATH_DE_PRUEBAS: LazyLock<Mutex<HashMap<PathBuf, OsString>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

/// Fija (o quita, con `None`) el `PATH` con el que ese servidor busca la
/// herramienta de avisos. Solo pruebas.
#[doc(hidden)]
pub fn fijar_path_de_pruebas(rutas: &Rutas, path: Option<OsString>) {
    let clave = crate::servidor::puerta::dir_puerta(rutas);
    let mut mapa = PATH_DE_PRUEBAS
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    match path {
        Some(path) => {
            mapa.insert(clave, path);
        }
        None => {
            mapa.remove(&clave);
        }
    }
}

/// El `PATH` en el que se busca la herramienta de ese servidor: el de pruebas
/// si lo hay y, si no, el del proceso.
#[must_use]
pub fn path_de(rutas: &Rutas) -> Option<OsString> {
    let del_servidor = PATH_DE_PRUEBAS
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&crate::servidor::puerta::dir_puerta(rutas))
        .cloned();
    del_servidor.or_else(|| std::env::var_os("PATH"))
}

/// Dónde está la herramienta de avisos de esta plataforma en ese `PATH`
/// (`magi diagnostico` lo enseña).
#[must_use]
pub fn herramienta_en(path: Option<&OsStr>) -> Option<PathBuf> {
    crate::termux::ordenes::buscar_en_path(HERRAMIENTA, path)
}

/// Lanza el aviso: el programa tal cual, sin shell, con los argumentos sueltos,
/// sin entrada ni salida y con un plazo; si lo vence, se mata.
///
/// Nunca escribe el texto en el log: solo si salió o no.
pub async fn avisar(texto: &str, path: Option<&OsStr>, plazo: Duration) -> ResultadoAviso {
    let Some(programa) = herramienta_en(path) else {
        info!("no hay {HERRAMIENTA} en el PATH: sin aviso del escritorio");
        return ResultadoAviso::SinHerramienta;
    };
    lanzar(&programa, &argumentos(texto), plazo).await
}

/// El proceso y su plazo, separado de `avisar` para probarlo con un programa
/// cualquiera.
pub async fn lanzar(programa: &Path, argumentos: &[String], plazo: Duration) -> ResultadoAviso {
    let mut orden = tokio::process::Command::new(programa);
    orden
        .args(argumentos)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    let mut hijo = match orden.spawn() {
        Ok(hijo) => hijo,
        Err(error) => {
            debug!(
                "no se pudo lanzar el aviso del escritorio: {}",
                error.kind()
            );
            return ResultadoAviso::Fallo;
        }
    };
    match tokio::time::timeout(plazo, hijo.wait()).await {
        Ok(Ok(estado)) if estado.success() => {
            debug!("aviso del escritorio enviado");
            ResultadoAviso::Enviado
        }
        Ok(Ok(_)) => {
            debug!("el aviso del escritorio terminó con error");
            ResultadoAviso::Fallo
        }
        Ok(Err(error)) => {
            debug!(
                "no se pudo esperar al aviso del escritorio: {}",
                error.kind()
            );
            ResultadoAviso::Fallo
        }
        Err(_) => {
            // Vencido el plazo: se mata y se recoge para no dejar un zombi.
            let _ = hijo.kill().await;
            info!("el aviso del escritorio pasó su plazo: se mató el proceso");
            ResultadoAviso::Fallo
        }
    }
}

// ----------------------------------------------------------------- pruebas

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::os::unix::fs::PermissionsExt as _;
    use std::time::Instant;

    /// Deja un guion ejecutable en `dir`. Lo copia un `cp` aparte: si lo
    /// escribiera este proceso, otra prueba que haga `fork` en ese instante
    /// heredaría el descriptor de escritura hasta su `exec`, y el `exec` del
    /// guion daría «Text file busy» (ETXTBSY) sin que el código tenga la culpa.
    fn instalar(dir: &Path, nombre: &str, cuerpo: &str) -> PathBuf {
        let origen = dir.join(format!("{nombre}.origen"));
        let ruta = dir.join(nombre);
        std::fs::write(&origen, cuerpo).unwrap();
        std::fs::set_permissions(&origen, std::fs::Permissions::from_mode(0o755)).unwrap();
        let copia = std::process::Command::new("cp")
            .arg(&origen)
            .arg(&ruta)
            .status()
            .unwrap();
        assert!(copia.success(), "no se pudo copiar el guion de prueba");
        ruta
    }

    #[test]
    fn el_aviso_de_una_peticion_lleva_solo_el_agente_y_el_host() {
        assert_eq!(
            texto_individual("claude", "web-01"),
            "MAGI · claude pide aprobación · web-01"
        );
    }

    #[test]
    fn varias_peticiones_son_un_solo_aviso_con_la_cuenta() {
        let par = |a: &str, h: &str| (a.to_string(), h.to_string());
        assert_eq!(texto_de_rafaga(&[]), None);
        assert_eq!(
            texto_de_rafaga(&[par("claude", "web-01")]),
            Some("MAGI · claude pide aprobación · web-01".to_string())
        );
        assert_eq!(
            texto_de_rafaga(&[par("a", "h1"), par("b", "h2"), par("c", "h3")]),
            Some("MAGI · 3 peticiones de agentes".to_string())
        );
    }

    #[test]
    fn los_nombres_salen_saneados_y_acotados() {
        // Un host con saltos de línea, controles y marcas bidireccionales no
        // puede forjar un segundo renglón ni cambiar el orden de lo que se lee.
        let texto = texto_individual("clau\u{7}de", "web\n01\u{202e}fin\r\n\ttrampa");
        assert!(!texto.chars().any(char::is_control), "{texto:?}");
        assert!(!texto.contains('\u{202e}'), "{texto:?}");
        assert_eq!(texto, "MAGI · clau de pide aprobación · web 01 fin trampa");
        // Largo acotado.
        let largo = texto_individual(&"a".repeat(500), &"h".repeat(500));
        assert!(largo.chars().count() < 140, "{}", largo.chars().count());
        // Sin nada que enseñar, un texto neutro.
        assert_eq!(
            texto_individual("\u{200b}", "  "),
            "MAGI · un agente pide aprobación · un host"
        );
    }

    #[test]
    fn los_argumentos_llevan_el_texto_suelto_y_el_script_de_macos_es_fijo() {
        let texto = "MAGI · claude pide aprobación · web-01; touch /tmp/x \"$(id)\"";
        let nsend = argumentos_notify_send(texto);
        assert_eq!(nsend, ["--app-name=MAGI", "MAGI", texto]);
        let osa = argumentos_osascript(texto);
        // El texto es el último argumento y no aparece en ningún otro: no entra
        // en el script.
        assert_eq!(osa.last().map(String::as_str), Some(texto));
        assert!(osa[..osa.len() - 1].iter().all(|a| !a.contains("touch")));
        assert_eq!(
            osa[..osa.len() - 1],
            [
                "-e",
                "on run argv",
                "-e",
                "display notification (item 1 of argv) with title \"MAGI\"",
                "-e",
                "end run"
            ]
        );
    }

    #[test]
    fn la_politica_decide_segun_las_ventanas() {
        use AvisoEscritorioAgentes::{Nunca, Siempre, SinVentana};
        assert!(debe_avisar(SinVentana, 0));
        assert!(!debe_avisar(SinVentana, 1));
        assert!(!debe_avisar(SinVentana, 3));
        assert!(debe_avisar(Siempre, 0));
        assert!(debe_avisar(Siempre, 2));
        assert!(!debe_avisar(Nunca, 0));
        assert!(!debe_avisar(Nunca, 2));
    }

    #[test]
    fn la_rafaga_se_abre_una_vez_hasta_que_se_cierra() {
        let mut rafaga = Rafaga::default();
        assert!(!rafaga.abierta());
        assert!(rafaga.abrir(), "la primera abre");
        assert!(!rafaga.abrir(), "las demás se suman a la abierta");
        assert!(!rafaga.abrir());
        rafaga.cerrar();
        assert!(rafaga.abrir(), "cerrada, la siguiente abre otra");
    }

    #[tokio::test]
    async fn una_herramienta_ausente_no_saca_nada() {
        let vacio = tempfile::tempdir().unwrap();
        let resultado = avisar("x", Some(vacio.path().as_os_str()), PLAZO_ORDEN).await;
        assert_eq!(resultado, ResultadoAviso::SinHerramienta);
        assert_eq!(
            avisar("x", None, PLAZO_ORDEN).await,
            ResultadoAviso::SinHerramienta
        );
    }

    #[tokio::test]
    async fn la_herramienta_recibe_los_argumentos_sin_shell() {
        let dir = tempfile::tempdir().unwrap();
        let nota = dir.path().join("nota");
        let programa = instalar(
            dir.path(),
            "doble",
            &format!(
                "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\"; done > '{}'\n",
                nota.display()
            ),
        );
        let texto = "MAGI · x pide aprobación · web-01; touch /tmp/nunca \"$(id)\"";
        let resultado = lanzar(&programa, &argumentos_notify_send(texto), PLAZO_ORDEN).await;
        assert_eq!(resultado, ResultadoAviso::Enviado);
        let escrito = std::fs::read_to_string(&nota).unwrap();
        assert_eq!(escrito, format!("--app-name=MAGI\nMAGI\n{texto}\n"));
        assert!(!Path::new("/tmp/nunca").exists());
    }

    #[tokio::test]
    async fn una_herramienta_que_se_cuelga_se_mata_al_vencer_el_plazo() {
        let dir = tempfile::tempdir().unwrap();
        let pid = dir.path().join("pid");
        let programa = instalar(
            dir.path(),
            "cuelga",
            &format!("#!/bin/sh\necho $$ > '{}'\nexec sleep 30\n", pid.display()),
        );
        let inicio = Instant::now();
        // El plazo da de sobra para que el guion arranque aun con la máquina
        // cargada; mientras corre, se espera a que anote su pid.
        let (resultado, pid) =
            tokio::join!(lanzar(&programa, &[], Duration::from_millis(2500)), async {
                let fin = Instant::now() + Duration::from_secs(2);
                loop {
                    if let Ok(texto) = std::fs::read_to_string(&pid) {
                        if let Ok(pid) = texto.trim().parse::<i32>() {
                            break Some(pid);
                        }
                    }
                    if Instant::now() > fin {
                        break None;
                    }
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
            });
        assert_eq!(resultado, ResultadoAviso::Fallo);
        assert!(
            inicio.elapsed() < Duration::from_secs(10),
            "{:?}",
            inicio.elapsed()
        );
        // El proceso ya no está.
        let pid = pid.expect("el guion anotó su pid");
        let fin = Instant::now() + Duration::from_secs(5);
        loop {
            let vivo = nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_ok();
            if !vivo {
                break;
            }
            assert!(Instant::now() < fin, "el proceso {pid} sigue vivo");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    #[tokio::test]
    async fn una_herramienta_que_falla_es_un_fallo_y_no_un_pánico() {
        let dir = tempfile::tempdir().unwrap();
        let programa = instalar(dir.path(), "falla", "#!/bin/sh\nexit 3\n");
        assert_eq!(
            lanzar(&programa, &[], PLAZO_ORDEN).await,
            ResultadoAviso::Fallo
        );
        assert_eq!(
            lanzar(&dir.path().join("no-existe"), &[], PLAZO_ORDEN).await,
            ResultadoAviso::Fallo
        );
    }
}
