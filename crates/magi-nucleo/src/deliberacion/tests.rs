//! CASPER-3 · tests: un comando local que escribe el propio usuario en la
//! ficha (gh run list …, curl a un CI, test -f) se ejecuta con sh -c; código 0
//! aprueba, otro código rechaza con la última línea de stderr. Con plazo duro:
//! al vencer se mata el grupo entero y se rechaza.
//!
//! En el móvil este proveedor no existe: la comprobación rechaza con «solo en
//! el escritorio» (T116), nunca se omite en silencio.
//!
//! El proceso corre en una sesión propia (setsid): sin terminal de control no
//! puede leer las teclas de la TUI (que está en modo raw), y todo lo que lance
//! queda en su grupo, así que matarlo mata también a sus hijos.

use std::path::Path;
use std::process::Stdio;

use tokio::io::AsyncReadExt as _;

/// Lo más que se lee de stderr (solo interesa la última línea).
const TOPE_STDERR: usize = 64 * 1024;

/// Mata el grupo del proceso al soltarse (una deliberación cancelada con la
/// comprobación en marcha, un plazo vencido): no queda nada corriendo.
struct GrupoProceso(Option<u32>);

impl GrupoProceso {
    fn matar(&mut self) {
        if let Some(pid) = self.0.take() {
            let _ = nix::sys::signal::killpg(
                nix::unistd::Pid::from_raw(pid as i32),
                nix::sys::signal::Signal::SIGKILL,
            );
        }
    }
}

impl Drop for GrupoProceso {
    fn drop(&mut self) {
        self.matar();
    }
}

/// Ruta del sistema para la línea endurecida del `exec` de CASPER-3 por SSH
/// (la misma de la Fase 18b, T168).
pub const RUTA_SISTEMA: &str = "/usr/sbin:/usr/bin:/sbin:/bin:/usr/local/sbin:/usr/local/bin:\
/run/wrappers/bin:/run/current-system/sw/bin:/run/setuid-programs:/run/current-system/profile/bin";

/// Línea endurecida para ejecutar el `tests_comando` de CASPER-3 por SSH en el
/// equipo de pruebas (Fase 25): `PATH` del sistema delante, `command sh -c`,
/// sin funciones importadas ni `LD_*`/`DYLD_*` y con `set +xv`. La entrada
/// estándar va vacía (el ejecutor manda EOF) y el plazo lo pone quien llama.
#[must_use]
pub fn linea_endurecida(comando: &str) -> String {
    let script = format!(
        "set +xv; case ${{BASH_VERSION-}} in ?*) unset -f unset set compgen; set +o posix; \
unset -f -- $(compgen -A function 2>/dev/null); set -o posix;; esac; \
unset LD_PRELOAD LD_AUDIT LD_LIBRARY_PATH DYLD_INSERT_LIBRARIES DYLD_LIBRARY_PATH BASH_ENV ENV 2>/dev/null; {comando}"
    );
    let ruta = crate::servicios::orden::entrecomillar(RUTA_SISTEMA);
    let script = crate::servicios::orden::entrecomillar(&script);
    format!("PATH={ruta}:\"$PATH\" command sh -c {script}")
}

/// Ejecuta el comando de tests en dir con plazo hasta limite. Devuelve si
/// aprueba y el dato que lo justifica.
pub async fn ejecutar(comando: &str, limite: tokio::time::Instant, dir: &Path) -> (bool, String) {
    ejecutar_con(Path::new("sh"), comando, limite, dir).await
}

/// Como [`ejecutar`], con la shell que se indica en vez del `sh` del `PATH`
/// (en Termux no existe `/bin/sh`: la plataforma pasa la de su prefijo). La
/// mecánica es la misma —sesión propia, plazo duro, grupo entero muerto al
/// vencer y la última línea de stderr como motivo— y solo cambia qué
/// programa se lanza con `-c`.
pub async fn ejecutar_con(
    sh: &Path,
    comando: &str,
    limite: tokio::time::Instant,
    dir: &Path,
) -> (bool, String) {
    let mut orden = tokio::process::Command::new(sh);
    orden
        .arg("-c")
        .arg(comando)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    // SAFETY: entre fork y exec solo se llama a setsid, que es
    // async-signal-safe y no reserva memoria.
    unsafe {
        orden.pre_exec(|| {
            nix::unistd::setsid()
                .map_err(|error| std::io::Error::from_raw_os_error(error as i32))?;
            Ok(())
        });
    }
    let mut hijo = match orden.spawn() {
        Ok(hijo) => hijo,
        Err(error) => return (false, format!("no se pudo lanzar sh: {error}")),
    };
    let mut grupo = GrupoProceso(hijo.id());
    let Some(mut errores) = hijo.stderr.take() else {
        return (false, "sin stderr".to_string());
    };
    let lector = tokio::spawn(async move {
        let mut leido = Vec::new();
        let mut bufer = vec![0u8; 8 * 1024];
        loop {
            match errores.read(&mut bufer).await {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    leido.extend_from_slice(&bufer[..n]);
                    if leido.len() > TOPE_STDERR {
                        let sobra = leido.len() - TOPE_STDERR;
                        leido.drain(..sobra);
                    }
                }
            }
        }
        leido
    });
    match tokio::time::timeout_at(limite, hijo.wait()).await {
        Ok(Ok(estado)) => {
            // Lo que el comando dejara corriendo en su grupo no sobrevive, ni
            // puede sostener abierto el stderr que se está leyendo.
            grupo.matar();
            let stderr = tokio::time::timeout(std::time::Duration::from_millis(500), lector)
                .await
                .ok()
                .and_then(Result::ok)
                .unwrap_or_default();
            if estado.success() {
                (true, "verde".to_string())
            } else {
                let linea =
                    crate::snippets::salida::sanear_linea(&String::from_utf8_lossy(&stderr), 60);
                let codigo = estado
                    .code()
                    .map(|codigo| format!("código {codigo}"))
                    .unwrap_or_else(|| "terminado por una señal".to_string());
                if linea.is_empty() {
                    (false, codigo)
                } else {
                    (false, format!("{codigo}: {linea}"))
                }
            }
        }
        Ok(Err(error)) => {
            lector.abort();
            (false, format!("no se pudo esperar al comando: {error}"))
        }
        Err(_) => {
            grupo.matar();
            // Recoger al hijo: un zombi seguiría «existiendo» para kill.
            let _ = tokio::time::timeout(std::time::Duration::from_millis(500), hijo.wait()).await;
            lector.abort();
            (false, "plazo vencido".to_string())
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::time::Duration;

    fn limite(segundos: u64) -> tokio::time::Instant {
        tokio::time::Instant::now() + Duration::from_secs(segundos)
    }

    #[tokio::test]
    async fn true_aprueba_y_false_rechaza() {
        let dir = std::env::temp_dir();
        assert_eq!(
            ejecutar("true", limite(2), &dir).await,
            (true, "verde".to_string())
        );
        let (aprueba, texto) = ejecutar("false", limite(2), &dir).await;
        assert!(!aprueba);
        assert_eq!(texto, "código 1");
    }

    #[tokio::test]
    async fn el_rechazo_dice_la_ultima_linea_de_stderr() {
        let dir = std::env::temp_dir();
        let (aprueba, texto) = ejecutar(
            "echo primero >&2; printf '\\033[31mtests en rojo\\033[0m\\n' >&2; exit 3",
            limite(2),
            &dir,
        )
        .await;
        assert!(!aprueba);
        assert_eq!(texto, "código 3: tests en rojo");
    }

    /// AC (checklist l. 86): sleep 3 con plazo de 2 s rechaza «plazo
    /// vencido» a los 2 s y el proceso ya no existe.
    #[tokio::test]
    async fn al_vencer_el_plazo_se_mata_el_proceso() {
        let dir = tempfile::tempdir().unwrap();
        let marca = dir.path().join("pid");
        let comando = format!("echo $$ > {}; exec sleep 3", marca.display());
        let inicio = std::time::Instant::now();
        let (aprueba, texto) = ejecutar(&comando, limite(2), dir.path()).await;
        let tardado = inicio.elapsed();
        assert!(!aprueba);
        assert_eq!(texto, "plazo vencido");
        assert!(
            tardado >= Duration::from_millis(1900) && tardado < Duration::from_millis(2900),
            "tardó {tardado:?}"
        );
        let pid: i32 = std::fs::read_to_string(&marca)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let vivo = nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_ok();
        assert!(!vivo, "el proceso {pid} sigue vivo");
    }

    /// Un `sh` que es un enlace al del sistema, con un nombre propio: dentro
    /// de `sh -c`, `$0` es el programa tal como se lanzó, así que el comando
    /// dice qué shell le ha tocado sin escribir un ejecutable nuevo.
    fn sh_propio(raiz: &Path) -> std::path::PathBuf {
        let sh = raiz.join("sh-propio");
        std::os::unix::fs::symlink("/bin/sh", &sh).unwrap();
        sh
    }

    /// La shell es un parámetro: `ejecutar_con` lanza la que se le da, con la
    /// misma mecánica que `ejecutar` (código, última línea de stderr).
    #[tokio::test]
    async fn ejecutar_con_lanza_la_shell_que_se_le_da() {
        let dir = tempfile::tempdir().unwrap();
        let sh = sh_propio(dir.path());
        let marca = dir.path().join("shell-usada");
        let comando = format!("printf '%s' \"$0\" > '{}'", marca.display());
        let (aprueba, texto) = ejecutar_con(&sh, &comando, limite(5), dir.path()).await;
        assert!(aprueba, "{texto}");
        assert_eq!(texto, "verde");
        assert_eq!(
            std::fs::read_to_string(&marca).unwrap(),
            sh.to_str().unwrap()
        );

        let (aprueba, texto) = ejecutar_con(
            &sh,
            "echo '\x1b[31mtests en rojo\x1b[0m' >&2; exit 3",
            limite(5),
            dir.path(),
        )
        .await;
        assert!(!aprueba);
        assert_eq!(texto, "código 3: tests en rojo");
    }

    #[tokio::test]
    async fn ejecutar_con_una_shell_que_no_existe_rechaza_con_un_motivo() {
        let dir = tempfile::tempdir().unwrap();
        let sh = dir.path().join("usr/bin/sh");
        let (aprueba, texto) = ejecutar_con(&sh, "true", limite(5), dir.path()).await;
        assert!(!aprueba);
        assert!(texto.starts_with("no se pudo lanzar sh"), "{texto}");
    }

    /// Un nieto que se queda con el stderr abierto no alarga la espera ni
    /// sobrevive.
    #[tokio::test]
    async fn un_nieto_no_sobrevive_ni_bloquea() {
        let dir = tempfile::tempdir().unwrap();
        let marca = dir.path().join("nieto");
        let comando = format!("(sleep 5 & echo $! > {}; wait) ; true", marca.display());
        let (aprueba, texto) = ejecutar(&comando, limite(2), dir.path()).await;
        assert!(!aprueba);
        assert_eq!(texto, "plazo vencido");
        tokio::time::sleep(Duration::from_millis(100)).await;
        let pid: i32 = std::fs::read_to_string(&marca)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        assert!(nix::sys::signal::kill(nix::unistd::Pid::from_raw(pid), None).is_err());
    }
    #[test]
    fn linea_endurecida_lleva_el_path_del_sistema_y_limpia_el_entorno() {
        let linea = linea_endurecida("printf hola");
        assert!(linea.starts_with("PATH='"), "{linea}");
        assert!(linea.contains(RUTA_SISTEMA), "{linea}");
        assert!(linea.contains("command sh -c"), "{linea}");
        assert!(linea.contains("set +xv"), "{linea}");
        assert!(linea.contains("unset LD_PRELOAD"), "{linea}");
        assert!(linea.contains("DYLD_INSERT_LIBRARIES"), "{linea}");
        assert!(linea.contains("unset -f"), "{linea}");
        assert!(linea.contains("printf hola"), "{linea}");
    }

    #[test]
    fn linea_endurecida_ejecuta_el_comando_en_sh() {
        let salida = std::process::Command::new("sh")
            .arg("-c")
            .arg(linea_endurecida("printf '%s' \"$((6 * 7))-verde\""))
            .env("LD_PRELOAD", "/no/existe.so")
            .env("BASH_ENV", "/no/existe.sh")
            .output()
            .expect("lanzando sh");
        assert!(salida.status.success(), "{salida:?}");
        assert_eq!(String::from_utf8_lossy(&salida.stdout), "42-verde");
    }
}
