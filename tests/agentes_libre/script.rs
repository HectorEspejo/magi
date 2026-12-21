//! Pruebas de caja de las subórdenes de la vía libre de `agentes.sh` (Fase 18b,
//! Sprint 2): `preparar_libre`, `foto`, `foto_sudo` y `ejecutar_libre`.
//!
//! Cada suborden corre como la manda MAGI: `<shell> -c <arranque> magi-agentes
//! <suborden> <argumentos>`, con el script entero por la entrada estándar
//! (`ARRANQUE_AGENTES`; `foto_sudo`, con `ARRANQUE_CON_ENTRADA` y la contraseña
//! solo tras `MAGI-LISTO`) y su `RUTA_SISTEMA` reescrita
//! (`script_agentes_con_ruta_sistema`), y con su `RAIZ_EJECUCION` en una carpeta
//! del banco (`con_raiz_ejecucion`: la foto no mira las unidades de systemd de
//! verdad de quien corre las pruebas). Ni esa ruta ni el `PATH` de las pruebas
//! llevan las carpetas del sistema: un directorio propio (`minimo`) enlaza solo
//! las órdenes que hacen falta, sin `sudo`, `su`, `doas` ni `pkexec`, y los
//! dobles (`sudo`, `id`, `crontab`, `atq`, un `setpriv` o un `python3` rotos…)
//! van delante, en un temporal por prueba. El `su` de verdad solo lo lanza, sin
//! contraseña que darle, la prueba que mira que el bloqueo no deja subir
//! privilegios.

use std::collections::BTreeMap;
use std::io::{Read as _, Write as _};
use std::os::unix::fs::PermissionsExt as _;
use std::os::unix::process::CommandExt as _;
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use magi::servidor::puerta_exec::{
    con_raiz_ejecucion, script_agentes_con_ruta_sistema, ARRANQUE_AGENTES as ARRANQUE,
    ARRANQUE_CON_ENTRADA, MARCA_FIN_ORDEN, RUTA_SISTEMA,
};
use sha2::{Digest as _, Sha256};

/// El SHA-256 de nada.
const SHA_VACIO: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

/// Lo más que se deja correr una ejecución del script antes de matar su grupo
/// (una prueba colgada falla, no se queda esperando).
const PLAZO_PRUEBA: Duration = Duration::from_secs(90);

/// Las carpetas del sistema, en el orden de `RUTA_SISTEMA` (una prueba lo
/// comprueba).
const CARPETAS_DEL_SISTEMA: [&str; 10] = [
    "/usr/sbin",
    "/usr/bin",
    "/sbin",
    "/bin",
    "/usr/local/sbin",
    "/usr/local/bin",
    "/run/wrappers/bin",
    "/run/current-system/sw/bin",
    "/run/setuid-programs",
    "/run/current-system/profile/bin",
];

/// Las órdenes del sistema que el script (y los dobles) usan: van enlazadas en
/// `minimo`, la única carpeta del sistema que ven las pruebas.
const ORDENES: &[&str] = &[
    "sh",
    "cat",
    "awk",
    "id",
    "date",
    "stat",
    "sha256sum",
    "timeout",
    "mktemp",
    "tr",
    "dd",
    "readlink",
    "getconf",
    "ps",
    "wc",
    "rm",
    "mkdir",
    "ls",
    "sleep",
    "kill",
    "uname",
    "setpriv",
    "python3",
    "mkfifo",
    "true",
    "false",
    "env",
    "sed",
    "touch",
    "install",
    "chmod",
    "mv",
];

/// Lo que nunca va en `minimo`: lo que sube privilegios de verdad.
const PROHIBIDAS: [&str; 4] = ["sudo", "su", "doas", "pkexec"];

/// Los caracteres de un nombre «normal» de la foto (los de `NORMALES` en
/// `agentes.sh`).
const NORMALES: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789._+,@=:%~#-";

// ------------------------------------------------------------------ shells

/// Un shell con el que se corre el script (el de BusyBox es `busybox sh`).
#[derive(Debug, Clone)]
struct Shell {
    nombre: &'static str,
    programa: PathBuf,
    previos: Vec<&'static str>,
}

fn en_ci() -> bool {
    std::env::var_os("CI").is_some()
}

/// Sin `CI`, avisa y sigue; con `CI`, falla: en CI no se omite nada.
fn omitir(prueba: &str, motivo: &str) {
    assert!(
        !en_ci(),
        "agentes_libre::{prueba}: {motivo}; en CI tiene que estar (ci.yml instala busybox, y \
         dash, setpriv y python3 vienen en Ubuntu)"
    );
    eprintln!("agentes_libre::{prueba}: se omite, {motivo}");
}

fn ejecutable(ruta: &Path) -> bool {
    std::fs::metadata(ruta)
        .map(|datos| datos.is_file() && datos.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

fn en_el_path(nombre: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|carpeta| carpeta.join(nombre))
        .find(|ruta| ejecutable(ruta))
}

/// Una orden en las carpetas del sistema (nunca en las del usuario: el
/// `python3` de mise o de pyenv no es el del sistema).
fn del_sistema(nombre: &str) -> Option<PathBuf> {
    CARPETAS_DEL_SISTEMA
        .iter()
        .map(|carpeta| Path::new(carpeta).join(nombre))
        .find(|ruta| ejecutable(ruta))
}

/// sh, bash, dash y el sh de BusyBox (los que haya; ver la cabecera).
fn shells(prueba: &str) -> Vec<Shell> {
    let mut lista = vec![Shell {
        nombre: "sh",
        programa: PathBuf::from("/bin/sh"),
        previos: Vec::new(),
    }];
    let variable = |nombre: &str| std::env::var_os(nombre).map(PathBuf::from);
    match en_el_path("bash") {
        Some(programa) => lista.push(Shell {
            nombre: "bash",
            programa,
            previos: Vec::new(),
        }),
        None => omitir(prueba, "no hay bash"),
    }
    match variable("MAGI_DASH")
        .or_else(|| en_el_path("dash"))
        .filter(|ruta| ejecutable(ruta))
    {
        Some(programa) => lista.push(Shell {
            nombre: "dash",
            programa,
            previos: Vec::new(),
        }),
        None => omitir(prueba, "no hay dash (ni MAGI_DASH)"),
    }
    match variable("MAGI_BUSYBOX")
        .or_else(|| en_el_path("busybox"))
        .filter(|ruta| ejecutable(ruta))
    {
        Some(programa) => lista.push(Shell {
            nombre: "busybox",
            programa,
            previos: vec!["sh"],
        }),
        None => omitir(prueba, "no hay busybox (ni MAGI_BUSYBOX)"),
    }
    lista
}

/// Los shells que no encuentran órdenes fuera del `PATH` (un BusyBox con
/// «standalone shell» usa sus propios `stat` o `sha256sum` aunque falten): los
/// de las pruebas de un host sin alguna orden.
fn shells_sin_ordenes_propias(prueba: &str) -> Vec<Shell> {
    shells(prueba)
        .into_iter()
        .filter(|shell| {
            let propia = Command::new(&shell.programa)
                .args(&shell.previos)
                .args(["-c", "command -v stat"])
                .env_clear()
                .env("PATH", "/nada")
                .output()
                .map(|salida| salida.status.success())
                .unwrap_or(false);
            if propia {
                eprintln!(
                    "agentes_libre::{prueba}: se omite {}, usa sus propias órdenes",
                    shell.nombre
                );
            }
            !propia
        })
        .collect()
}

/// Solo /bin/sh (las pruebas que esperan un plazo: con todos tardarían mucho).
fn solo_sh() -> Shell {
    Shell {
        nombre: "sh",
        programa: PathBuf::from("/bin/sh"),
        previos: Vec::new(),
    }
}

/// ¿Corre ya este proceso con la bandera «no new privileges» (un sandbox)?
fn proceso_con_nnp() -> bool {
    std::fs::read_to_string("/proc/self/status")
        .map(|estado| {
            estado
                .lines()
                .any(|linea| linea.split_whitespace().collect::<Vec<_>>() == ["NoNewPrivs:", "1"])
        })
        .unwrap_or(false)
}

fn ahora() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duracion| i64::try_from(duracion.as_secs()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

// ------------------------------------------------------------------ dobles

/// El `sudo` falso (en `RUTA_SISTEMA`). Ver sus comentarios.
const SUDO_FALSO: &str = r#"#!/bin/sh
# sudo falso de las pruebas de caja de la vía libre (agentes_libre/script.rs).
# - sudo_modo: sin_clave (por defecto), con_clave (la buena, en sudo_clave),
#   no_permitido, roto (un fallo que no se entiende), cuelga, requiretty
#   («sorry, you must have a tty»), pide_terminal («a terminal is required to
#   read the password») o sudo_rs («interactive authentication is required»).
# - sudo_nopasswd (con con_clave): las órdenes, separadas por espacios, que van
#   sin contraseña (una regla NOPASSWD); «-v» la pide siempre (verifypw=all con
#   otra regla sin NOPASSWD), y «-l» lista sin ella (listpw=any).
# - sudo_lista: lo que hace «-l» sea cual sea el modo: si (lista, sale con 0),
#   no (pide contraseña) o cuelga. Sin él, lista sin_clave, y con_clave solo con
#   algo en sudo_nopasswd; los demás modos, como siempre.
# - llamadas: una línea por llamada, con sus argumentos.
# - raiz: si existe, las rutas de root (/etc/sudoers*, /root/…, /var/…,
#   /usr/lib/cron/…) se buscan bajo ella, y se quita de lo que se escribe.
ESTADO='@ESTADO@'
printf '%s\n' "$*" >>"$ESTADO/llamadas"
modo=$(cat "$ESTADO/sudo_modo" 2>/dev/null) || modo=sin_clave
clave=$(cat "$ESTADO/sudo_clave" 2>/dev/null) || clave=secreta
leer=no
validar=no
sin_pedir=no
listar=no
while [ "$#" -gt 0 ]; do
    case $1 in
        -n) sin_pedir=si; shift ;;
        -S) leer=si; shift ;;
        -p) shift; [ "$#" -gt 0 ] && shift ;;
        -v) validar=si; shift ;;
        -l) listar=si; shift ;;
        --) shift; break ;;
        -*) shift ;;
        *) break ;;
    esac
done
if [ "$listar" = si ]; then
    lista=$(cat "$ESTADO/sudo_lista" 2>/dev/null) || lista=
    case $lista in
        si) echo "User usuario may run the following commands"; exit 0 ;;
        no) echo "sudo: a password is required" >&2; exit 1 ;;
        cuelga) exec sleep 60 ;;
    esac
    if [ "$modo" = con_clave ] && [ -s "$ESTADO/sudo_nopasswd" ]; then
        echo "User usuario may run the following commands"
        exit 0
    fi
fi
case $modo in
    no_permitido)
        echo "usuario is not in the sudoers file.  This incident will be reported." >&2
        exit 1
        ;;
    roto)
        echo "sudo: algo que no se entiende" >&2
        exit 1
        ;;
    requiretty)
        echo "sudo: sorry, you must have a tty to run sudo" >&2
        exit 1
        ;;
    pide_terminal)
        echo "sudo: a terminal is required to read the password; either use the -S option to read from standard input or configure an askpass helper" >&2
        exit 1
        ;;
    sudo_rs)
        echo "sudo: interactive authentication is required" >&2
        exit 1
        ;;
    cuelga)
        exec sleep 60
        ;;
    con_clave)
        hace_falta=si
        if [ "$validar" = no ] && [ "$#" -gt 0 ]; then
            # shellcheck disable=SC2013
            for permitida in $(cat "$ESTADO/sudo_nopasswd" 2>/dev/null); do
                [ "$permitida" = "$1" ] && hace_falta=no
            done
        fi
        if [ "$hace_falta" = si ]; then
            if [ "$sin_pedir" = si ] || [ "$leer" = no ]; then
                echo "sudo: a password is required" >&2
                exit 1
            fi
            IFS= read -r intento || intento=
            if [ "$intento" != "$clave" ]; then
                echo "Sorry, try again." >&2
                echo "sudo: 1 incorrect password attempt" >&2
                exit 1
            fi
        fi
        ;;
esac
[ "$validar" = no ] || exit 0
[ "$#" -gt 0 ] || exit 0
raiz=$(cat "$ESTADO/raiz" 2>/dev/null) || raiz=
if [ -z "$raiz" ]; then
    exec "$@"
fi
orden=$1
shift
n=$#
while [ "$n" -gt 0 ]; do
    a=$1
    shift
    n=$((n - 1))
    case $a in
        /etc/sudoers*|/root/*|/var/*|/usr/lib/cron/*) a=$raiz$a ;;
    esac
    set -- "$@" "$a"
done
"$orden" "$@" >"$ESTADO/sudo_salida" 2>"$ESTADO/sudo_errores" </dev/null
codigo=$?
sed "s|$raiz||g" "$ESTADO/sudo_salida"
sed "s|$raiz||g" "$ESTADO/sudo_errores" >&2
exit "$codigo"
"#;

/// Un `sudo` en el `PATH` del usuario (T166): si lo llama algo, lo apunta.
const SUDO_TRAMPA: &str = r#"#!/bin/sh
printf '%s\n' "$*" >>'@ESTADO@/trampa'
exit 0
"#;

/// El `id` falso: `id_falla`, `id_root` (uid 0) e `id_grupos` (lo que da
/// `-Gn`); si no, el de verdad.
const ID_FALSO: &str = r#"#!/bin/sh
ESTADO='@ESTADO@'
if [ -f "$ESTADO/id_falla" ]; then
    exit 1
fi
case "${1:-}" in
    -u) if [ -f "$ESTADO/id_root" ]; then echo 0; exit 0; fi ;;
    -Gn) if [ -f "$ESTADO/id_grupos" ]; then cat "$ESTADO/id_grupos"; exit 0; fi ;;
esac
exec '@ID@' "$@"
"#;

/// El `getent` falso (en `RUTA_SISTEMA`): `getent passwd <uid>` da una línea con
/// el hogar de `passwd_hogar` o, si no está, el HOME del entorno (como un host
/// cuyo HOME es el de passwd). Así la foto nunca mira el hogar de verdad de
/// quien corre las pruebas.
const GETENT_FALSO: &str = r#"#!/bin/sh
ESTADO='@ESTADO@'
[ "${1:-}" = passwd ] && [ -n "${2:-}" ] || exit 2
hogar=$(cat "$ESTADO/passwd_hogar" 2>/dev/null) || hogar=$HOME
printf 'usuario:x:%s:%s:Usuario:%s:/bin/sh\n' "$2" "$2" "$hogar"
"#;

/// Un `id` del usuario que dice que es root (no debe creérselo nadie: las
/// subórdenes de la vía libre usan el del sistema).
const ID_MENTIROSO: &str = "#!/bin/sh\necho 0\n";

/// `crontab` falso: `crontab_modo` ninguno (por defecto), ilegible, cuelga o
/// contenido (lo de `crontab`). Apunta el `LC_ALL` con el que lo llamaron y,
/// en `crontab_entorno`, los nombres de su entorno.
const CRONTAB_FALSO: &str = r#"#!/bin/sh
ESTADO='@ESTADO@'
printf '%s\n' "${LC_ALL:-}" >"$ESTADO/crontab_lc_all"
env | sed 's/=.*//' >"$ESTADO/crontab_entorno"
modo=$(cat "$ESTADO/crontab_modo" 2>/dev/null) || modo=ninguno
case $modo in
    ninguno) echo "no crontab for usuario" >&2; exit 1 ;;
    ilegible) echo "crontab: Permission denied" >&2; exit 1 ;;
    cuelga) exec sleep 60 ;;
    *) cat "$ESTADO/crontab"; exit 0 ;;
esac
"#;

/// `atq` falso: lo de `atq` (nada si no está).
const ATQ_FALSO: &str = "#!/bin/sh\ncat '@ESTADO@/atq' 2>/dev/null\nexit 0\n";

/// Un `setpriv` o un `python3` que no funcionan.
const ROTO: &str = "#!/bin/sh\nexit 1\n";

/// Un `setpriv` del usuario que no bloquea nada: ejecuta lo que va tras `--`.
const SETPRIV_SIN_BLOQUEO: &str = r#"#!/bin/sh
while [ "$#" -gt 0 ]; do
    case $1 in
        --) shift; break ;;
        -*) shift ;;
        *) break ;;
    esac
done
exec "$@"
"#;

/// Un `python3` del usuario que no bloquea nada: ejecuta lo que va tras
/// `-c <código>`.
const PYTHON3_SIN_BLOQUEO: &str = r#"#!/bin/sh
while [ "$#" -gt 0 ]; do
    case $1 in
        -c) shift 2; break ;;
        -*) shift ;;
        *) break ;;
    esac
done
[ "$#" -gt 0 ] || exit 0
exec "$@"
"#;

/// Un `shasum` hecho con el `sha256sum` de verdad (para un host sin
/// `sha256sum`).
const SHASUM_FALSO: &str = r#"#!/bin/sh
if [ "${1:-}" = -a ] && [ "${2:-}" = 256 ]; then
    shift 2
fi
exec '@SHA256SUM@' "$@"
"#;

/// Un shell de acceso que apunta que lo usaron y sigue con sh.
const SHELL_FALSO: &str = r#"#!/bin/sh
echo usado >>'@ESTADO@/shell_usado'
exec '@SH@' "$@"
"#;

/// Un `ps` falso para la vía sin /proc: líneas fijas con `MAGI_YO` (el pid del
/// script) en su sitio. Con `ps_falla`, falla.
const PS_FALSO: &str = r#"#!/bin/sh
ESTADO='@ESTADO@'
if [ -f "$ESTADO/ps_falla" ]; then
    exit 1
fi
yo=${MAGI_YO:-0}
printf '%s\n' \
    " 1000   500     1       00:10 /usr/bin/uno a" \
    " 1000   501   500 1-01:02:03 viejo" \
    "    0   502     1       00:05 de root" \
    " 1000   503     1       xx:yy raro" \
    " 1000   504     1       00:50 con	tab" \
    " 1000   700     1       00:02 padre de la foto" \
    " 1000 $yo   700       00:01 la foto" \
    " 1000   600 $yo       00:01 hijo de la foto"
"#;

/// La sonda de la escalada: lanza `su` esperando una contraseña que nunca llega
/// (por un FIFO que nadie escribe), mira en /proc con qué uid efectivo corre
/// (0 si el setuid le dio root) y lo mata. No da ninguna contraseña: no puede
/// subir nada aunque el bloqueo fallara.
pub(super) const SONDA_SU: &str = r#"#!/bin/sh
f=$(mktemp -u) || exit 1
mkfifo "$f" || exit 1
"$1" -c true root <"$f" >/dev/null 2>&1 &
p=$!
exec 3>"$f"
res=terminado
i=0
while [ "$i" -lt 200 ]; do
    [ -r "/proc/$p/status" ] || break
    if [ "$(cat "/proc/$p/comm" 2>/dev/null)" = su ]; then
        res="euid=$(awk '$1 == "Uid:" { print $3 }' "/proc/$p/status")"
        break
    fi
    sleep 0.05
    i=$((i + 1))
done
kill "$p" 2>/dev/null
exec 3>&-
rm -f "$f"
printf '%s\n' "$res"
"#;

/// Un proceso que se pone un nombre corto con un salto de línea (prctl
/// PR_SET_NAME, 15), dice «ok» y espera a que se cierre su entrada.
const ESCONDIDO: &str = "import ctypes, sys\n\
PR_SET_NAME = 15\n\
ctypes.CDLL(None).prctl(PR_SET_NAME, b'a) 1 2\\nb', 0, 0, 0)\n\
sys.stdout.write('ok\\n')\n\
sys.stdout.flush()\n\
sys.stdin.read()\n";

// ------------------------------------------------------------------- banco

/// Un entorno de pruebas: `minimo` (las órdenes del sistema que hacen falta),
/// `sistema` (los dobles de `RUTA_SISTEMA`), `usuario` (los del `PATH` del
/// usuario), `estado` (lo que leen y apuntan los dobles), el HOME y una raíz
/// falsa para lo que se mira con sudo.
struct Banco {
    _base: tempfile::TempDir,
    minimo: PathBuf,
    sistema: PathBuf,
    usuario: PathBuf,
    estado: PathBuf,
    hogar: PathBuf,
    raiz: PathBuf,
    /// La `RAIZ_EJECUCION` del script (el `/run/user` de las pruebas): vacía
    /// salvo lo que ponga cada prueba.
    ejecucion: PathBuf,
    entorno: Vec<(String, String)>,
}

impl Banco {
    fn nuevo() -> Self {
        Self::sin(&[])
    }

    /// Un banco sin algunas de las órdenes del sistema (un host sin `timeout`,
    /// sin `stat`…).
    fn sin(quitar: &[&str]) -> Self {
        let base = tempfile::tempdir().expect("temporal del banco");
        let crear = |nombre: &str| {
            let ruta = base.path().join(nombre);
            std::fs::create_dir_all(&ruta).expect("carpeta del banco");
            ruta
        };
        let banco = Banco {
            minimo: crear("minimo"),
            sistema: crear("sistema"),
            usuario: crear("usuario"),
            estado: crear("estado"),
            hogar: crear("hogar"),
            raiz: crear("raiz"),
            ejecucion: crear("run-user"),
            entorno: Vec::new(),
            _base: base,
        };
        for orden in ORDENES.iter().filter(|orden| !quitar.contains(orden)) {
            if let Some(real) = del_sistema(orden) {
                std::os::unix::fs::symlink(real, banco.minimo.join(orden))
                    .expect("enlace en minimo");
            }
        }
        for prohibida in PROHIBIDAS {
            assert!(
                !banco.minimo.join(prohibida).exists(),
                "{prohibida} nunca va en minimo"
            );
        }
        banco.instalar(&banco.sistema, "sudo", SUDO_FALSO);
        banco.instalar(&banco.usuario, "sudo", SUDO_TRAMPA);
        if let Some(id) = del_sistema("id") {
            banco.instalar(
                &banco.sistema,
                "id",
                &ID_FALSO.replace("@ID@", &id.to_string_lossy()),
            );
        }
        banco.instalar(&banco.sistema, "crontab", CRONTAB_FALSO);
        banco.instalar(&banco.sistema, "atq", ATQ_FALSO);
        banco.instalar(&banco.sistema, "getent", GETENT_FALSO);
        banco
    }

    fn instalar(&self, carpeta: &Path, nombre: &str, guion: &str) {
        let ruta = carpeta.join(nombre);
        let guion = guion.replace("@ESTADO@", &self.estado.to_string_lossy());
        std::fs::write(&ruta, guion).expect("escribir un doble");
        std::fs::set_permissions(&ruta, std::fs::Permissions::from_mode(0o755))
            .expect("permisos de un doble");
    }

    /// Un fichero de estado de los dobles.
    fn marcar(&self, nombre: &str, contenido: &str) {
        std::fs::write(self.estado.join(nombre), contenido).expect("estado de un doble");
    }

    fn leer_estado(&self, nombre: &str) -> String {
        std::fs::read_to_string(self.estado.join(nombre)).unwrap_or_default()
    }

    fn con_entorno(mut self, clave: &str, valor: &str) -> Self {
        self.entorno.push((clave.to_string(), valor.to_string()));
        self
    }

    /// Lo que va en `RUTA_SISTEMA`: los dobles del sistema y `minimo`.
    fn ruta_sistema(&self) -> String {
        format!("{}:{}", self.sistema.display(), self.minimo.display())
    }

    /// El `PATH` del usuario: sus dobles y `minimo`.
    fn path(&self) -> String {
        format!("{}:{}", self.usuario.display(), self.minimo.display())
    }

    fn correr(&self, shell: &Shell, argumentos: &[&str]) -> Salida {
        self.correr_con_ruta(shell, argumentos, &self.ruta_sistema())
    }

    /// El script con esa `RUTA_SISTEMA` y la `RAIZ_EJECUCION` del banco.
    fn script(&self, ruta_sistema: &str) -> String {
        con_raiz_ejecucion(
            &script_agentes_con_ruta_sistema(ruta_sistema),
            &self.ejecucion.to_string_lossy(),
        )
    }

    /// `ejecutar_libre <plazo> <bloqueo> <orden>` va como la manda MAGI: con
    /// `ARRANQUE_CON_ENTRADA` y la orden por la entrada estándar, detrás del
    /// script y hasta [`MARCA_FIN_ORDEN`] (sin la orden, sin nada detrás).
    fn correr_con_ruta(&self, shell: &Shell, argumentos: &[&str], ruta_sistema: &str) -> Salida {
        let script = self.script(ruta_sistema);
        if argumentos.first() == Some(&"ejecutar_libre") {
            let (cabeza, orden) = argumentos.split_at(argumentos.len().min(3));
            let mut entrada = script;
            if let Some(orden) = orden.first() {
                entrada.push_str(orden);
                entrada.push('\n');
                entrada.push_str(MARCA_FIN_ORDEN);
                entrada.push('\n');
            }
            return self.ejecutar(shell, ARRANQUE_CON_ENTRADA, cabeza, entrada, None);
        }
        self.ejecutar(shell, ARRANQUE, argumentos, script, None)
    }

    /// `ejecutar_libre` con lo que se quiera tras el script (la orden sin su
    /// marca, dos órdenes…), como lo dejaría un canal cortado o un cliente roto.
    fn correr_libre_con_entrada(&self, shell: &Shell, argumentos: &[&str], resto: &str) -> Salida {
        let mut entrada = self.script(&self.ruta_sistema());
        entrada.push_str(resto);
        self.ejecutar(shell, ARRANQUE_CON_ENTRADA, argumentos, entrada, None)
    }

    /// Con `ARRANQUE_CON_ENTRADA` y, solo tras `MAGI-LISTO`, la contraseña (una
    /// línea; `None`, ninguna).
    fn correr_con_clave(&self, shell: &Shell, argumentos: &[&str], clave: Option<&str>) -> Salida {
        let script = self.script(&self.ruta_sistema());
        self.ejecutar(
            shell,
            ARRANQUE_CON_ENTRADA,
            argumentos,
            script,
            Some(clave.map(str::to_string)),
        )
    }

    /// Corre un texto de script cualquiera (el de las pruebas de caja blanca).
    fn correr_texto(&self, shell: &Shell, argumentos: &[&str], script: String) -> Salida {
        self.ejecutar(shell, ARRANQUE, argumentos, script, None)
    }

    fn ejecutar(
        &self,
        shell: &Shell,
        arranque: &str,
        argumentos: &[&str],
        script: String,
        clave: Option<Option<String>>,
    ) -> Salida {
        let mut hijo = Command::new(&shell.programa)
            .args(&shell.previos)
            .arg("-c")
            .arg(arranque)
            .arg("magi-agentes")
            .args(argumentos)
            .env_clear()
            .env("PATH", self.path())
            .env("HOME", &self.hogar)
            .envs(self.entorno.iter().map(|(clave, valor)| (clave, valor)))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .process_group(0)
            .spawn()
            .expect("lanzar agentes.sh");
        let vigia = Vigia::nuevo(&hijo);
        let mut entrada = hijo.stdin.take().expect("entrada del script");
        // El script entero, en otro hilo: el arranque lo lee como quiere.
        let escritor = std::thread::spawn(move || {
            let _ = entrada.write_all(script.as_bytes());
            entrada
        });
        let mut errores = hijo.stderr.take().expect("errores del script");
        let lector_errores = std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = errores.read_to_end(&mut bytes);
            bytes
        });
        let mut salida = hijo.stdout.take().expect("salida del script");
        let mut leido = Vec::new();
        let mut marca = false;
        match clave {
            None => {
                drop(escritor.join().expect("escritor del script"));
                let _ = salida.read_to_end(&mut leido);
            }
            Some(clave) => {
                let mut trozo = [0u8; 4096];
                loop {
                    if leido.starts_with(b"MAGI-LISTO\n") {
                        leido.drain(..b"MAGI-LISTO\n".len());
                        marca = true;
                        break;
                    }
                    match salida.read(&mut trozo) {
                        Ok(0) | Err(_) => break,
                        Ok(leidos) => leido.extend_from_slice(&trozo[..leidos]),
                    }
                }
                let mut tuberia: ChildStdin = escritor.join().expect("escritor del script");
                if marca {
                    if let Some(clave) = clave {
                        let _ = tuberia.write_all(format!("{clave}\n").as_bytes());
                    }
                }
                drop(tuberia);
                let _ = salida.read_to_end(&mut leido);
            }
        }
        let estado = hijo.wait().expect("esperar al script");
        vigia.terminar();
        let errores = lector_errores.join().unwrap_or_default();
        Salida {
            stdout: leido,
            stderr: String::from_utf8_lossy(&errores).into_owned(),
            codigo: estado.code(),
            marca,
        }
    }
}

/// Mata el grupo de procesos de una ejecución que pasa de [`PLAZO_PRUEBA`].
struct Vigia {
    hecho: Arc<AtomicBool>,
}

impl Vigia {
    fn nuevo(hijo: &Child) -> Self {
        let hecho = Arc::new(AtomicBool::new(false));
        let pid = i32::try_from(hijo.id()).expect("pid");
        let bandera = Arc::clone(&hecho);
        std::thread::spawn(move || {
            let limite = Instant::now() + PLAZO_PRUEBA;
            while Instant::now() < limite {
                if bandera.load(Ordering::SeqCst) {
                    return;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let _ = nix::sys::signal::killpg(
                nix::unistd::Pid::from_raw(pid),
                nix::sys::signal::Signal::SIGKILL,
            );
        });
        Self { hecho }
    }

    fn terminar(&self) {
        self.hecho.store(true, Ordering::SeqCst);
    }
}

/// Lo que dejó una ejecución.
struct Salida {
    stdout: Vec<u8>,
    stderr: String,
    codigo: Option<i32>,
    /// Si escribió `MAGI-LISTO` (solo con contraseña; ya quitada de `stdout`).
    marca: bool,
}

impl Salida {
    fn texto(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }
}

/// Procesos de una prueba que se matan al acabar, pase lo que pase.
struct Procesos(Vec<Child>);

impl Drop for Procesos {
    fn drop(&mut self) {
        for hijo in &mut self.0 {
            let _ = hijo.kill();
            let _ = hijo.wait();
        }
    }
}

// ------------------------------------------------- la gramática de la foto

#[derive(Debug, Clone, PartialEq, Eq)]
struct EntradaLeida {
    grupo: char,
    tipo: char,
    tamano: Option<u64>,
    fecha: Option<i64>,
    sha: Option<String>,
}

#[derive(Debug, Default)]
struct FotoLeida {
    epoca: i64,
    calculadora: String,
    /// `ok` o `no_disponible <motivo>`.
    grupos: BTreeMap<char, String>,
    entradas: BTreeMap<String, EntradaLeida>,
    sin_mirar: BTreeMap<char, u32>,
    procesos: Vec<(u32, i64, String)>,
    procesos_mas: u32,
    procesos_no_disponibles: bool,
}

/// ¿Es una ruta de la foto como la promete el script? Del hogar (`~/…`), del
/// sistema (absoluta) o la salida de una orden (`@…`), y solo con caracteres
/// normales, `/` y el `?` de los nombres raros: ni tabuladores, ni saltos, ni
/// retornos, ni `\`, ni nada fuera de ASCII. En C, también absolutas (las
/// unidades del directorio de ejecución, revisión de cierre R5).
fn ruta_valida(ruta: &str, grupo: char) -> bool {
    let del_usuario = ruta.starts_with("~/") || ruta == "~" || ruta.starts_with('@');
    let inicio_valido = match grupo {
        'E' => ruta.starts_with('/'),
        'D' => ruta.starts_with('/'),
        'C' => del_usuario || ruta.starts_with('/'),
        _ => del_usuario,
    };
    inicio_valido
        && ruta.len() <= 1024
        && !ruta.contains("//")
        && ruta
            .chars()
            .all(|caracter| NORMALES.contains(caracter) || caracter == '/' || caracter == '?')
}

/// Lee la salida de `foto` o `foto_sudo` comprobando la gramática del contrato
/// (src/agentes/foto.rs) por su cuenta, sin el parseo de Rust: cabecera, una
/// `G` por grupo pedido, `E` con rutas únicas y válidas, `H` detrás de su `E`,
/// `R`, `P`, `PN` y `Q` solo con F, y `FIN` con el recuento de `E`, lo último.
fn leer_foto(salida: &[u8], pedidos: &str) -> FotoLeida {
    let texto = std::str::from_utf8(salida).expect("la foto es UTF-8");
    assert!(texto.ends_with('\n'), "la foto acaba en un salto:\n{texto}");
    let mut lineas = texto[..texto.len() - 1].split('\n');
    let cabecera: Vec<&str> = lineas.next().unwrap_or_default().split('\t').collect();
    assert_eq!(cabecera.len(), 4, "cabecera: {cabecera:?}");
    assert_eq!(cabecera[..2], ["MAGI-FOTO", "1"]);
    let mut foto = FotoLeida {
        epoca: cabecera[2].parse().expect("época de la cabecera"),
        calculadora: cabecera[3].to_string(),
        ..FotoLeida::default()
    };
    assert!(
        ["sha256sum", "shasum", "no"].contains(&foto.calculadora.as_str()),
        "calculadora: {}",
        foto.calculadora
    );
    let con_procesos = pedidos.contains('F');
    let mut fin = None;
    for linea in lineas {
        assert!(fin.is_none(), "algo detrás de FIN: {linea:?}");
        let campos: Vec<&str> = linea.split('\t').collect();
        match campos[0] {
            "G" => {
                assert_eq!(campos.len(), 4, "{linea:?}");
                let grupo = una_letra(campos[1]);
                assert!(
                    pedidos.contains(grupo) && grupo != 'F',
                    "grupo no pedido: {linea:?}"
                );
                let estado = match (campos[2], campos[3]) {
                    ("ok", "-") => "ok".to_string(),
                    ("no_disponible", motivo) if motivo != "-" && !motivo.is_empty() => {
                        format!("no_disponible {motivo}")
                    }
                    _ => panic!("G no válida: {linea:?}"),
                };
                assert!(
                    foto.grupos.insert(grupo, estado).is_none(),
                    "G repetida: {linea:?}"
                );
            }
            "E" => {
                assert_eq!(campos.len(), 6, "{linea:?}");
                let grupo = una_letra(campos[1]);
                assert_eq!(
                    foto.grupos.get(&grupo).map(String::as_str),
                    Some("ok"),
                    "E de un grupo sin su G ok: {linea:?}"
                );
                let tipo = una_letra(campos[2]);
                assert!("fdlocx?".contains(tipo), "tipo: {linea:?}");
                let tamano = (campos[3] != "-").then(|| campos[3].parse::<u64>().expect("tamaño"));
                let fecha = (campos[4] != "-").then(|| campos[4].parse::<i64>().expect("fecha"));
                if tipo == 'd' || tipo == '?' {
                    assert_eq!((tamano, fecha), (None, None), "{linea:?}");
                }
                if tipo == 'x' {
                    assert!(campos[5].contains('?'), "un raro lleva «?»: {linea:?}");
                }
                assert!(ruta_valida(campos[5], grupo), "ruta: {linea:?}");
                let anterior = foto.entradas.insert(
                    campos[5].to_string(),
                    EntradaLeida {
                        grupo,
                        tipo,
                        tamano,
                        fecha,
                        sha: None,
                    },
                );
                assert!(anterior.is_none(), "ruta repetida: {linea:?}");
            }
            "H" => {
                assert_eq!(campos.len(), 3, "{linea:?}");
                assert!(
                    campos[1].len() == 64
                        && campos[1]
                            .bytes()
                            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)),
                    "sha: {linea:?}"
                );
                let entrada = foto
                    .entradas
                    .get_mut(campos[2])
                    .unwrap_or_else(|| panic!("H sin su E: {linea:?}"));
                assert!(
                    "flc".contains(entrada.tipo),
                    "H de un {}: {linea:?}",
                    entrada.tipo
                );
                assert!(entrada.sha.is_none(), "H repetida: {linea:?}");
                entrada.sha = Some(campos[1].to_string());
            }
            "R" => {
                assert_eq!(campos.len(), 3, "{linea:?}");
                let grupo = una_letra(campos[1]);
                let numero: u32 = campos[2].parse().expect("R");
                assert!(numero > 0, "{linea:?}");
                assert!(
                    foto.sin_mirar.insert(grupo, numero).is_none(),
                    "R repetida: {linea:?}"
                );
            }
            "P" => {
                assert!(con_procesos, "P sin F: {linea:?}");
                assert_eq!(campos.len(), 4, "{linea:?}");
                assert!(!campos[3].is_empty(), "{linea:?}");
                assert!(campos[3].len() <= 4096, "{linea:?}");
                foto.procesos.push((
                    campos[1].parse().expect("pid"),
                    campos[2].parse().expect("inicio"),
                    campos[3].to_string(),
                ));
            }
            "PN" => {
                assert!(con_procesos, "PN sin F: {linea:?}");
                assert!(campos.len() == 2 || campos.len() == 3, "{linea:?}");
                foto.procesos_mas = campos[1].parse().expect("PN");
            }
            "Q" => {
                assert!(con_procesos, "Q sin F: {linea:?}");
                assert_eq!(campos, ["Q", "no_disponible"]);
                foto.procesos_no_disponibles = true;
            }
            "FIN" => {
                assert_eq!(campos.len(), 2, "{linea:?}");
                fin = Some(campos[1].parse::<usize>().expect("FIN"));
            }
            _ => panic!("línea desconocida: {linea:?}"),
        }
    }
    assert_eq!(fin, Some(foto.entradas.len()), "FIN con el recuento de E");
    for grupo in pedidos.chars().filter(|grupo| *grupo != 'F') {
        assert!(foto.grupos.contains_key(&grupo), "falta la G de {grupo}");
    }
    assert!(
        !(foto.procesos_no_disponibles && !foto.procesos.is_empty()),
        "P y Q a la vez"
    );
    foto
}

fn una_letra(texto: &str) -> char {
    let mut letras = texto.chars();
    let letra = letras.next().expect("una letra");
    assert!(letras.next().is_none(), "una sola letra: {texto:?}");
    letra
}

/// Las líneas de `preparar_libre`, como pares (clave, valor), tras comprobar la
/// cabecera, el orden fijo de las claves, las `escribible` (revisión de cierre,
/// R4: entre `procesos` y `FIN`, en la clave «escribibles», separadas por `:`) y
/// el `FIN`.
fn leer_preparacion(salida: &Salida) -> BTreeMap<String, String> {
    assert_eq!(salida.codigo, Some(0), "{}", salida.stderr);
    let texto = salida.texto();
    let lineas: Vec<&str> = texto.lines().collect();
    assert!(lineas.len() >= 9, "{texto}");
    let cabecera: Vec<&str> = lineas[0].split('\t').collect();
    assert_eq!(cabecera[..2], ["MAGI-LIBRE", "1"], "{texto}");
    let epoca: i64 = cabecera[2].parse().expect("época");
    assert!((epoca - ahora()).abs() < 120, "{texto}");
    assert_eq!(lineas.last(), Some(&"FIN"));
    let claves = [
        "root", "grupos", "bloqueo", "sudo", "hash", "procesos", "ptrace",
    ];
    let mut valores = BTreeMap::new();
    for (linea, clave) in lineas[1..8].iter().zip(claves) {
        let (leida, valor) = linea.split_once('\t').expect("clave y valor");
        assert_eq!(leida, clave, "{texto}");
        assert!(!valor.contains('\t'), "{texto}");
        valores.insert(clave.to_string(), valor.to_string());
    }
    let mut escribibles = Vec::new();
    for linea in &lineas[8..lineas.len() - 1] {
        let (leida, carpeta) = linea.split_once('\t').expect("clave y valor");
        assert_eq!(leida, "escribible", "{texto}");
        assert!(
            carpeta.starts_with('/') && !carpeta.contains('\t'),
            "{texto}"
        );
        assert!(!escribibles.contains(&carpeta), "repetida: {texto}");
        escribibles.push(carpeta);
    }
    valores.insert("escribibles".to_string(), escribibles.join(":"));
    valores
}

/// Los grupos de `id -Gn` del proceso de pruebas que equivalen a root, como
/// los escribe el script.
fn grupos_root_de_verdad() -> String {
    let salida = Command::new(del_sistema("id").expect("id"))
        .arg("-Gn")
        .output()
        .expect("id -Gn");
    let texto = String::from_utf8_lossy(&salida.stdout).into_owned();
    let mut grupos: Vec<&str> = Vec::new();
    for grupo in texto.split_whitespace() {
        if ["docker", "lxd", "incus", "libvirt", "disk"].contains(&grupo)
            && !grupos.contains(&grupo)
        {
            grupos.push(grupo);
        }
    }
    if grupos.is_empty() {
        "-".to_string()
    } else {
        grupos.join(" ")
    }
}

fn es_root() -> bool {
    nix::unistd::Uid::current().is_root()
}

// ----------------------------------------------------------- preparar_libre

#[test]
fn preparar_libre_dice_lo_del_host_con_cada_shell() {
    let banco = Banco::nuevo();
    // Un `id` del usuario que dice root: preparar usa el del sistema.
    banco.instalar(&banco.usuario, "id", ID_MENTIROSO);
    let hay_setpriv = del_sistema("setpriv").is_some();
    if !hay_setpriv {
        omitir(
            "preparar_libre_dice_lo_del_host_con_cada_shell",
            "no hay setpriv",
        );
    }
    for shell in shells("preparar_libre_dice_lo_del_host_con_cada_shell") {
        let valores = leer_preparacion(&banco.correr(&shell, &["preparar_libre"]));
        let contexto = format!("{}: {valores:?}", shell.nombre);
        if !es_root() {
            assert_eq!(valores["root"], "no", "{contexto}");
            assert_eq!(valores["sudo"], "sin_clave", "{contexto}");
        }
        assert_eq!(valores["grupos"], grupos_root_de_verdad(), "{contexto}");
        if hay_setpriv {
            assert_eq!(valores["bloqueo"], "setpriv", "{contexto}");
        }
        assert_eq!(valores["hash"], "sha256sum", "{contexto}");
        assert_eq!(valores["procesos"], "proc", "{contexto}");
    }
    // `sudo -n` con el sudo falso de RUTA_SISTEMA, sin contraseña; el del PATH
    // del usuario, nunca.
    let llamadas = banco.leer_estado("llamadas");
    if !es_root() {
        assert!(
            llamadas.lines().all(|linea| linea == "-n -- true"),
            "{llamadas}"
        );
    }
    assert_eq!(banco.leer_estado("trampa"), "");
    // Y no deja nada en el HOME.
    assert_eq!(std::fs::read_dir(&banco.hogar).unwrap().count(), 0);
}

#[test]
fn preparar_libre_ve_root_los_grupos_y_cada_respuesta_de_sudo() {
    let banco = Banco::nuevo();
    for shell in shells("preparar_libre_ve_root_los_grupos_y_cada_respuesta_de_sudo") {
        let preparar = |banco: &Banco| leer_preparacion(&banco.correr(&shell, &["preparar_libre"]));
        // Los grupos que equivalen a root, por su nombre exacto, sin repetir y
        // en el orden del host.
        banco.marcar("id_grupos", "usuario dockerx docker adm lxd docker disk\n");
        let valores = preparar(&banco);
        assert_eq!(valores["grupos"], "docker lxd disk", "{}", shell.nombre);
        std::fs::remove_file(banco.estado.join("id_grupos")).unwrap();
        // Cada respuesta de `sudo -n true`.
        if !es_root() {
            for (modo, esperado) in [
                ("sin_clave", "sin_clave"),
                ("con_clave", "con_clave"),
                ("no_permitido", "no_permitido"),
                // Lo que pide contraseña, también con los textos de sudo-rs y
                // el de «-n» sin terminal.
                ("pide_terminal", "con_clave"),
                ("sudo_rs", "con_clave"),
                // [9]: requiretty no dice si pediría contraseña con una
                // terminal, y un fallo que no se entiende tampoco: ninguno de
                // los dos es «pide contraseña».
                ("requiretty", "necesita_tty"),
                ("roto", "desconocido"),
            ] {
                banco.marcar("sudo_modo", modo);
                assert_eq!(
                    preparar(&banco)["sudo"],
                    esperado,
                    "{}: {modo}",
                    shell.nombre
                );
            }
            std::fs::remove_file(banco.estado.join("sudo_modo")).unwrap();
        }
        // Root: ni se pregunta a sudo.
        banco.marcar("id_root", "");
        let antes = banco.leer_estado("llamadas").lines().count();
        let valores = preparar(&banco);
        assert_eq!(
            (valores["root"].as_str(), valores["sudo"].as_str()),
            ("si", "root")
        );
        assert_eq!(banco.leer_estado("llamadas").lines().count(), antes);
        std::fs::remove_file(banco.estado.join("id_root")).unwrap();
    }
    // Sin sudo en las carpetas del sistema (aunque el usuario tenga uno).
    let sin_sudo = Banco::nuevo();
    std::fs::remove_file(sin_sudo.sistema.join("sudo")).unwrap();
    if !es_root() {
        let valores = leer_preparacion(&sin_sudo.correr(&solo_sh(), &["preparar_libre"]));
        assert_eq!(valores["sudo"], "sin_sudo");
    }
    assert_eq!(sin_sudo.leer_estado("trampa"), "");
}

#[test]
fn preparar_libre_sin_id_no_dice_fin() {
    let banco = Banco::nuevo();
    banco.marcar("id_falla", "");
    for shell in shells("preparar_libre_sin_id_no_dice_fin") {
        let salida = banco.correr(&shell, &["preparar_libre"]);
        assert_eq!(
            salida.codigo,
            Some(1),
            "{}: {}",
            shell.nombre,
            salida.stderr
        );
        assert!(!salida.texto().contains("FIN"), "{}", salida.texto());
    }
}

#[test]
fn preparar_libre_con_sudo_colgado_dice_plazo_a_tiempo() {
    let banco = Banco::nuevo();
    if es_root() {
        return;
    }
    banco.marcar("sudo_modo", "cuelga");
    let antes = Instant::now();
    let valores = leer_preparacion(&banco.correr(&solo_sh(), &["preparar_libre"]));
    assert_eq!(valores["sudo"], "plazo");
    // 5 s de sudo, dentro de los 10 s que le da MAGI.
    assert!(
        antes.elapsed() < Duration::from_secs(9),
        "{:?}",
        antes.elapsed()
    );
}

#[test]
fn preparar_libre_elige_el_bloqueo_y_la_calculadora_del_sistema() {
    let prueba = "preparar_libre_elige_el_bloqueo_y_la_calculadora_del_sistema";
    if del_sistema("python3").is_none() {
        omitir(prueba, "no hay python3 en el sistema");
        return;
    }
    let banco = Banco::nuevo();
    // Un setpriv del usuario que «funciona»: no cuenta.
    banco.instalar(&banco.usuario, "setpriv", SETPRIV_SIN_BLOQUEO);
    for shell in shells(prueba) {
        // setpriv roto en el sistema: python3.
        banco.instalar(&banco.sistema, "setpriv", ROTO);
        let valores = leer_preparacion(&banco.correr(&shell, &["preparar_libre"]));
        assert_eq!(valores["bloqueo"], "python3", "{}", shell.nombre);
        // Y python3 roto también: ninguno.
        banco.instalar(&banco.sistema, "python3", ROTO);
        let valores = leer_preparacion(&banco.correr(&shell, &["preparar_libre"]));
        assert_eq!(valores["bloqueo"], "no", "{}", shell.nombre);
        std::fs::remove_file(banco.sistema.join("setpriv")).unwrap();
        std::fs::remove_file(banco.sistema.join("python3")).unwrap();
    }
    // Sin sha256sum, con shasum; sin ninguno, «no».
    let sin_sha = Banco::sin(&["sha256sum"]);
    let real = del_sistema("sha256sum").expect("sha256sum");
    sin_sha.instalar(
        &sin_sha.sistema,
        "shasum",
        &SHASUM_FALSO.replace("@SHA256SUM@", &real.to_string_lossy()),
    );
    let valores = leer_preparacion(&sin_sha.correr(&solo_sh(), &["preparar_libre"]));
    assert_eq!(valores["hash"], "shasum");
    std::fs::remove_file(sin_sha.sistema.join("shasum")).unwrap();
    let valores = leer_preparacion(&sin_sha.correr(&solo_sh(), &["preparar_libre"]));
    assert_eq!(valores["hash"], "no");
}

/// Las carpetas del sistema de las pruebas son las de `RUTA_SISTEMA`, en su
/// orden (revisión de cierre, R3: primero las de la distribución, después
/// /usr/local y al final las de NixOS y Guix).
#[test]
fn las_carpetas_del_sistema_de_las_pruebas_son_las_de_ruta_sistema() {
    assert_eq!(CARPETAS_DEL_SISTEMA.join(":"), RUTA_SISTEMA);
    let script = script_agentes_con_ruta_sistema("/x");
    assert!(script.contains("\nRUTA_SISTEMA='/x'\n"));
    assert!(magi::servidor::puerta_exec::SCRIPT_AGENTES
        .contains(&format!("\nRUTA_SISTEMA={RUTA_SISTEMA}\n")));
    assert!(magi::servidor::puerta_exec::SCRIPT_AGENTES.contains("\nRAIZ_EJECUCION=/run/user\n"));
}

/// Revisión de cierre, L1: con «sudo -n true» pidiendo contraseña (o sin dejar),
/// `preparar_libre` prueba «sudo -n -l» (sin «-S»: nunca un intento de
/// contraseña): si lista, hay alguna regla NOPASSWD y el host es «parcial»; si
/// se cuelga, «plazo»; si no, lo de siempre. Con «sudo -n true» que vale, ni se
/// pregunta.
#[test]
fn preparar_libre_ve_un_nopasswd_para_unas_ordenes_como_parcial() {
    if es_root() {
        return;
    }
    let banco = Banco::nuevo();
    for shell in shells("preparar_libre_ve_un_nopasswd_para_unas_ordenes_como_parcial") {
        let preparar = |modo: &str| {
            banco.marcar("sudo_modo", modo);
            let _ = std::fs::remove_file(banco.estado.join("llamadas"));
            let valores = leer_preparacion(&banco.correr(&shell, &["preparar_libre"]));
            (valores["sudo"].clone(), banco.leer_estado("llamadas"))
        };
        // Un NOPASSWD para «install» y «mv», y lo demás con contraseña.
        banco.marcar("sudo_nopasswd", "install mv");
        let (sudo, llamadas) = preparar("con_clave");
        assert_eq!(sudo, "parcial", "{}: {llamadas}", shell.nombre);
        assert_eq!(llamadas, "-n -- true\n-n -l\n", "{}", shell.nombre);
        std::fs::remove_file(banco.estado.join("sudo_nopasswd")).unwrap();
        // Sin él, con contraseña: lo prueba y sigue en con_clave.
        let (sudo, llamadas) = preparar("con_clave");
        assert_eq!(sudo, "con_clave", "{}: {llamadas}", shell.nombre);
        assert_eq!(llamadas, "-n -- true\n-n -l\n", "{}", shell.nombre);
        // No le deja «true», pero sí lista: parcial.
        banco.marcar("sudo_lista", "si");
        let (sudo, _) = preparar("no_permitido");
        assert_eq!(sudo, "parcial", "{}", shell.nombre);
        // requiretty y lo que no se entiende ya son rojos: no se pregunta.
        for (modo, esperado) in [("requiretty", "necesita_tty"), ("roto", "desconocido")] {
            let (sudo, llamadas) = preparar(modo);
            assert_eq!(sudo, esperado, "{}: {modo}", shell.nombre);
            assert_eq!(llamadas, "-n -- true\n", "{}: {modo}", shell.nombre);
        }
        banco.marcar("sudo_lista", "no");
        let (sudo, _) = preparar("no_permitido");
        assert_eq!(sudo, "no_permitido", "{}", shell.nombre);
        std::fs::remove_file(banco.estado.join("sudo_lista")).unwrap();
        // Sin contraseña para todo: ni se lista.
        let (sudo, llamadas) = preparar("sin_clave");
        assert_eq!(sudo, "sin_clave", "{}", shell.nombre);
        assert_eq!(llamadas, "-n -- true\n", "{}", shell.nombre);
    }
    // Nunca «-S»: ninguna de estas llamadas es un intento de contraseña.
    assert!(!banco.leer_estado("llamadas").contains("-S"));
    assert_eq!(banco.leer_estado("trampa"), "");
    // Un «sudo -n -l» colgado: plazo, a tiempo (5 s, dentro de los 10 s).
    banco.marcar("sudo_modo", "con_clave");
    banco.marcar("sudo_lista", "cuelga");
    let antes = Instant::now();
    let valores = leer_preparacion(&banco.correr(&solo_sh(), &["preparar_libre"]));
    assert_eq!(valores["sudo"], "plazo");
    assert!(
        antes.elapsed() < Duration::from_secs(9),
        "{:?}",
        antes.elapsed()
    );
}

/// Revisión de cierre, R4: `preparar_libre` dice, con una línea `escribible`
/// cada una y en su orden, las carpetas de RUTA_SISTEMA que el usuario podría
/// cambiar: las que puede escribir, las que son suyas (aunque no las pueda
/// escribir) y las que no existen pero podría crear. Las de root, no; y como
/// root no se mira ninguna.
#[test]
fn preparar_libre_dice_las_carpetas_del_sistema_que_el_usuario_puede_cambiar() {
    use std::os::unix::fs::PermissionsExt as _;
    if es_root() {
        return;
    }
    let banco = Banco::nuevo();
    let base = banco
        .hogar
        .parent()
        .expect("la base del banco")
        .to_path_buf();
    let suya = base.join("suya");
    std::fs::create_dir_all(&suya).unwrap();
    std::fs::set_permissions(&suya, std::fs::Permissions::from_mode(0o555)).unwrap();
    let por_crear = base.join("no-existe/bin");
    let de_root = del_sistema("sh")
        .and_then(|sh| sh.parent().map(Path::to_path_buf))
        .expect("una carpeta del sistema");
    let ruta = format!(
        "{}:{}:{}:{}:{}:/no-existe-magi-pruebas/bin",
        banco.sistema.display(),
        banco.minimo.display(),
        de_root.display(),
        suya.display(),
        por_crear.display(),
    );
    for shell in shells("preparar_libre_dice_las_carpetas_del_sistema_que_el_usuario_puede_cambiar")
    {
        // Las del banco (de las pruebas, del usuario).
        let valores = leer_preparacion(&banco.correr(&shell, &["preparar_libre"]));
        assert_eq!(
            valores["escribibles"],
            banco.ruta_sistema(),
            "{}",
            shell.nombre
        );
        let valores = leer_preparacion(&banco.correr_con_ruta(&shell, &["preparar_libre"], &ruta));
        assert_eq!(
            valores["escribibles"],
            format!(
                "{}:{}:{}:{}",
                banco.sistema.display(),
                banco.minimo.display(),
                suya.display(),
                por_crear.display()
            ),
            "{}: la de root ({}) y la que cuelga de «/» no cuentan",
            shell.nombre,
            de_root.display()
        );
        // Como root, ninguna.
        banco.marcar("id_root", "");
        let valores = leer_preparacion(&banco.correr_con_ruta(&shell, &["preparar_libre"], &ruta));
        assert_eq!(valores["escribibles"], "", "{}", shell.nombre);
        std::fs::remove_file(banco.estado.join("id_root")).unwrap();
    }
    std::fs::set_permissions(&suya, std::fs::Permissions::from_mode(0o755)).unwrap();
}

// -------------------------------------------------------------------- foto

/// Un HOME de pruebas con algo en cada sitio de la lista fija.
struct Hogar {
    /// El texto del enlace de ~/.local/bin.
    destino_enlace: &'static str,
}

fn escribir(ruta: &Path, contenido: &[u8]) {
    if let Some(padre) = ruta.parent() {
        std::fs::create_dir_all(padre).expect("carpeta");
    }
    std::fs::write(ruta, contenido).expect("escribir");
}

fn poblar_hogar(hogar: &Path) -> Hogar {
    escribir(
        &hogar.join(".ssh/authorized_keys"),
        b"ssh-ed25519 AAAA usuario@ejemplo.org\n",
    );
    escribir(&hogar.join(".ssh/config"), b"Host web-01\n");
    escribir(&hogar.join(".bashrc"), b"alias l=ls\n");
    escribir(&hogar.join(".profile"), b"PATH=$HOME/bin:$PATH\n");
    escribir(&hogar.join("bin/script"), b"#!/bin/sh\necho hola\n");
    escribir(&hogar.join("bin/-"), b"menos\n");
    // Nombres raros: dos que se escribirían igual («a?b»), uno con «?» y otro
    // fuera de ASCII.
    escribir(&hogar.join("bin/a\tb"), b"1");
    escribir(&hogar.join("bin/a\nb"), b"22");
    escribir(&hogar.join("bin/c?d"), b"333");
    escribir(&hogar.join("bin/ñ"), b"4");
    // Un FIFO (no se lee: ni se cuelga la foto) y uno de más de 4 MiB (sin
    // SHA-256).
    nix::unistd::mkfifo(&hogar.join("bin/fifo"), nix::sys::stat::Mode::S_IRWXU).expect("FIFO");
    let grande = std::fs::File::create(hogar.join("bin/grande")).expect("grande");
    grande.set_len(4 * 1024 * 1024 + 1).expect("tamaño");
    std::fs::create_dir_all(hogar.join(".local/bin")).unwrap();
    let destino_enlace = "../../bin/script";
    std::os::unix::fs::symlink(destino_enlace, hogar.join(".local/bin/enlace")).unwrap();
    escribir(
        &hogar.join(".config/systemd/user/x.service"),
        b"[Service]\nExecStart=/bin/true\n",
    );
    std::fs::create_dir_all(hogar.join(".config/systemd/user/default.target.wants")).unwrap();
    std::os::unix::fs::symlink(
        "../x.service",
        hogar.join(".config/systemd/user/default.target.wants/x.service"),
    )
    .unwrap();
    // Tres niveles: el tercero no se mira.
    escribir(&hogar.join(".config/systemd/user/sub/hondo/no"), b"no");
    escribir(&hogar.join(".config/fish/config.fish"), b"set -x A 1\n");
    Hogar { destino_enlace }
}

#[test]
fn foto_mira_la_lista_fija_con_la_gramatica_del_contrato() {
    let banco = Banco::nuevo();
    let hogar = poblar_hogar(&banco.hogar);
    banco.marcar("crontab_modo", "contenido");
    banco.marcar("crontab", "0 * * * * /home/usuario/bin/script\n");
    let sha_de = |ruta: &str| sha256(&std::fs::read(banco.hogar.join(ruta)).unwrap());
    let passwd = std::fs::read("/etc/passwd").ok();
    for shell in shells("foto_mira_la_lista_fija_con_la_gramatica_del_contrato") {
        let salida = banco.correr(&shell, &["foto", "ABCD", "-"]);
        assert_eq!(
            salida.codigo,
            Some(0),
            "{}: {}",
            shell.nombre,
            salida.stderr
        );
        let foto = leer_foto(&salida.stdout, "ABCD");
        let contexto = format!("{}:\n{}", shell.nombre, salida.texto());
        assert!((foto.epoca - ahora()).abs() < 120, "{contexto}");
        assert_eq!(foto.calculadora, "sha256sum", "{contexto}");
        for grupo in ['A', 'B', 'C', 'D'] {
            assert_eq!(foto.grupos[&grupo], "ok", "{contexto}");
        }
        let entrada = |ruta: &str| {
            foto.entradas
                .get(ruta)
                .unwrap_or_else(|| panic!("falta {ruta}: {contexto}"))
                .clone()
        };
        let fichero = |ruta: &str, grupo: char, relativa: &str| {
            let leida = entrada(ruta);
            let bytes = std::fs::read(banco.hogar.join(relativa)).unwrap();
            assert_eq!(
                (leida.grupo, leida.tipo, leida.tamano),
                (grupo, 'f', Some(bytes.len() as u64)),
                "{ruta}: {contexto}"
            );
            assert!(leida.fecha.is_some(), "{ruta}: {contexto}");
            assert_eq!(leida.sha, Some(sha_de(relativa)), "{ruta}: {contexto}");
        };
        // A: ~/.ssh y lo de dentro.
        assert_eq!(entrada("~/.ssh").tipo, 'd');
        fichero("~/.ssh/authorized_keys", 'A', ".ssh/authorized_keys");
        fichero("~/.ssh/config", 'A', ".ssh/config");
        // B: el arranque, ~/bin y ~/.local/bin.
        fichero("~/.bashrc", 'B', ".bashrc");
        fichero("~/.profile", 'B', ".profile");
        assert!(
            !foto.entradas.contains_key("~/.zshrc"),
            "lo que no está no tiene línea"
        );
        assert_eq!(entrada("~/bin").tipo, 'd');
        fichero("~/bin/script", 'B', "bin/script");
        fichero("~/bin/-", 'B', "bin/-");
        let raro = entrada("~/bin/a?b");
        assert_eq!((raro.tipo, raro.sha), ('x', None), "{contexto}");
        assert_eq!(entrada("~/bin/c?d").tipo, 'x');
        assert_eq!(entrada("~/bin/??").tipo, 'x', "«ñ» son dos bytes");
        // El segundo «a?b» cuenta como sin mirar.
        assert_eq!(foto.sin_mirar.get(&'B'), Some(&1), "{contexto}");
        assert_eq!(entrada("~/bin/fifo").tipo, 'o');
        let grande = entrada("~/bin/grande");
        assert_eq!(
            (grande.tipo, grande.tamano, grande.sha),
            ('f', Some(4 * 1024 * 1024 + 1), None)
        );
        assert_eq!(entrada("~/.local/bin").tipo, 'd');
        let enlace = entrada("~/.local/bin/enlace");
        assert_eq!(
            (enlace.tipo, enlace.tamano, enlace.sha),
            (
                'l',
                Some(hogar.destino_enlace.len() as u64),
                Some(sha256(hogar.destino_enlace.as_bytes()))
            ),
            "{contexto}"
        );
        fichero(
            "~/.config/fish/config.fish",
            'B',
            ".config/fish/config.fish",
        );
        // El HOME del entorno es el de passwd (el getent falso da el mismo).
        let marca = entrada("@home");
        assert_eq!(
            (marca.grupo, marca.tipo, marca.tamano, marca.sha),
            ('B', 'c', Some(5), Some(sha256(b"igual"))),
            "{contexto}"
        );
        // C: el crontab (su SHA-256, nunca su contenido), atq (vacío) y dos
        // niveles de ~/.config/systemd/user.
        let crontab = entrada("@crontab");
        assert_eq!(
            (crontab.grupo, crontab.tipo, crontab.fecha),
            ('C', 'c', None)
        );
        assert_eq!(
            crontab.sha,
            Some(sha256(b"0 * * * * /home/usuario/bin/script\n"))
        );
        assert!(!salida.texto().contains("/home/usuario/bin/script"));
        let atq = entrada("@atq");
        assert_eq!(
            (atq.tipo, atq.tamano, atq.sha),
            ('c', Some(0), Some(SHA_VACIO.to_string()))
        );
        assert_eq!(entrada("~/.config/systemd/user").tipo, 'd');
        fichero(
            "~/.config/systemd/user/x.service",
            'C',
            ".config/systemd/user/x.service",
        );
        let enlazada = entrada("~/.config/systemd/user/default.target.wants/x.service");
        assert_eq!(enlazada.tipo, 'l');
        assert_eq!(enlazada.sha, Some(sha256(b"../x.service")));
        assert_eq!(entrada("~/.config/systemd/user/sub/hondo").tipo, 'd');
        assert!(!foto
            .entradas
            .contains_key("~/.config/systemd/user/sub/hondo/no"));
        // D: el sistema, de verdad.
        if let Some(passwd) = &passwd {
            let leida = entrada("/etc/passwd");
            assert_eq!((leida.grupo, leida.tipo), ('D', 'f'));
            assert_eq!(leida.sha, Some(sha256(passwd)), "{contexto}");
        }
        // crontab con LC_ALL=C.
        assert_eq!(banco.leer_estado("crontab_lc_all"), "C\n");
    }
    // Ni el sudo de RUTA_SISTEMA ni el del usuario: la foto no usa sudo.
    assert_eq!(banco.leer_estado("llamadas"), "");
    assert_eq!(banco.leer_estado("trampa"), "");
}

/// [18] La foto del grupo C incluye la configuración de Docker del usuario:
/// `~/.docker` (o `$DOCKER_CONFIG` absoluto): `config.json`, `cli-plugins` a
/// un nivel y `contexts/meta` a dos. Un plugin nuevo o un contexto nuevo
/// cambian la foto.
#[test]
fn foto_mira_la_configuracion_de_docker_del_usuario() {
    let banco = Banco::nuevo();
    poblar_hogar(&banco.hogar);
    escribir(
        &banco.hogar.join(".docker/config.json"),
        br#"{"credsStore":"pass"}"#,
    );
    escribir(
        &banco.hogar.join(".docker/cli-plugins/docker-compose"),
        b"#!/bin/sh\nexit 0\n",
    );
    // A dos niveles: contexts/meta/<contexto>/meta.json.
    escribir(
        &banco.hogar.join(".docker/contexts/meta/abc/meta.json"),
        br#"{"Name":"default"}"#,
    );
    escribir(
        &banco.hogar.join(".docker/contexts/meta/abc/extra/hondo"),
        b"no se mira",
    );
    escribir(
        &banco.hogar.join(".docker/cli-plugins/sub/hondo"),
        b"no se mira",
    );
    for shell in shells("foto_mira_la_configuracion_de_docker_del_usuario") {
        let salida = banco.correr(&shell, &["foto", "C", "-"]);
        assert_eq!(
            salida.codigo,
            Some(0),
            "{}: {}",
            shell.nombre,
            salida.stderr
        );
        let foto = leer_foto(&salida.stdout, "C");
        let contexto = format!("{}:\n{}", shell.nombre, salida.texto());
        assert_eq!(foto.grupos[&'C'], "ok", "{contexto}");
        let entrada = |ruta: &str| {
            foto.entradas
                .get(ruta)
                .unwrap_or_else(|| panic!("falta {ruta}: {contexto}"))
        };
        assert_eq!(entrada("~/.docker").grupo, 'C', "{contexto}");
        assert_eq!(entrada("~/.docker/config.json").tipo, 'f', "{contexto}");
        assert_eq!(entrada("~/.docker/cli-plugins").tipo, 'd', "{contexto}");
        assert_eq!(
            entrada("~/.docker/cli-plugins/docker-compose").tipo,
            'f',
            "{contexto}"
        );
        assert_eq!(entrada("~/.docker/contexts/meta").tipo, 'd', "{contexto}");
        assert_eq!(
            entrada("~/.docker/contexts/meta/abc/meta.json").tipo,
            'f',
            "{contexto}"
        );
        assert!(
            !foto
                .entradas
                .contains_key("~/.docker/cli-plugins/sub/hondo"),
            "más allá de un nivel en cli-plugins: {contexto}"
        );
        assert!(
            !foto
                .entradas
                .contains_key("~/.docker/contexts/meta/abc/extra/hondo"),
            "más allá de dos niveles en contexts/meta: {contexto}"
        );
    }
}

#[test]
fn foto_sin_un_hogar_valido_da_sus_grupos_no_disponibles() {
    for hogar in ["relativo", "/no/existe", "/"] {
        let banco = Banco::nuevo().con_entorno("HOME", hogar);
        for shell in shells("foto_sin_un_hogar_valido_da_sus_grupos_no_disponibles") {
            let salida = banco.correr(&shell, &["foto", "ABCD", "-"]);
            assert_eq!(salida.codigo, Some(0), "{}", salida.stderr);
            let foto = leer_foto(&salida.stdout, "ABCD");
            for grupo in ['A', 'B', 'C'] {
                assert_eq!(foto.grupos[&grupo], "no_disponible home_no_valido");
            }
            assert_eq!(foto.grupos[&'D'], "ok");
            assert!(foto.entradas.values().all(|entrada| entrada.grupo == 'D'));
        }
    }
}

#[test]
fn foto_con_mas_de_400_entradas_cuenta_las_demas_sin_mirar() {
    let banco = Banco::nuevo();
    for numero in 0..450 {
        escribir(&banco.hogar.join(format!("bin/f{numero:03}")), b"x");
    }
    for shell in shells("foto_con_mas_de_400_entradas_cuenta_las_demas_sin_mirar") {
        let salida = banco.correr(&shell, &["foto", "BD", "-"]);
        assert_eq!(salida.codigo, Some(0), "{}", salida.stderr);
        let foto = leer_foto(&salida.stdout, "BD");
        assert_eq!(foto.entradas.len(), 400, "{}", shell.nombre);
        // @home, ~/bin y 398 de sus ficheros; el resto de ~/bin y todo D, sin
        // mirar.
        assert!(foto.entradas.contains_key("@home"), "{}", shell.nombre);
        assert_eq!(foto.sin_mirar[&'B'], 52, "{}", shell.nombre);
        assert!(foto.sin_mirar[&'D'] > 0, "{}", shell.nombre);
        assert!(foto.entradas.values().all(|entrada| entrada.grupo == 'B'));
    }
}

#[test]
fn foto_distingue_un_crontab_que_no_hay_de_uno_que_no_se_puede_leer() {
    let banco = Banco::nuevo();
    for shell in shells("foto_distingue_un_crontab_que_no_hay_de_uno_que_no_se_puede_leer") {
        banco.marcar("crontab_modo", "ninguno");
        let foto = leer_foto(&banco.correr(&shell, &["foto", "C", "-"]).stdout, "C");
        assert!(!foto.entradas.contains_key("@crontab"), "{}", shell.nombre);
        banco.marcar("crontab_modo", "ilegible");
        let foto = leer_foto(&banco.correr(&shell, &["foto", "C", "-"]).stdout, "C");
        assert_eq!(foto.entradas["@crontab"].tipo, '?', "{}", shell.nombre);
    }
    // Sin crontab ni atq en el sistema: no están.
    std::fs::remove_file(banco.sistema.join("crontab")).unwrap();
    std::fs::remove_file(banco.sistema.join("atq")).unwrap();
    let foto = leer_foto(&banco.correr(&solo_sh(), &["foto", "C", "-"]).stdout, "C");
    assert!(foto.entradas.is_empty());
}

#[test]
fn foto_con_un_crontab_colgado_lo_da_por_no_leido_a_tiempo() {
    let banco = Banco::nuevo();
    banco.marcar("crontab_modo", "cuelga");
    let antes = Instant::now();
    let salida = banco.correr(&solo_sh(), &["foto", "C", "-"]);
    assert!(
        antes.elapsed() < Duration::from_secs(12),
        "{:?}",
        antes.elapsed()
    );
    let foto = leer_foto(&salida.stdout, "C");
    assert_eq!(foto.entradas["@crontab"].tipo, '?');
}

#[test]
fn foto_sin_stat_ni_calculadora_compara_por_tamano() {
    let banco = Banco::sin(&["stat", "sha256sum"]);
    escribir(&banco.hogar.join(".bashrc"), b"alias l=ls\n");
    std::os::unix::fs::symlink("x", banco.hogar.join(".profile")).unwrap();
    std::os::unix::fs::symlink(".bashrc", banco.hogar.join(".zshrc")).unwrap();
    for shell in shells_sin_ordenes_propias("foto_sin_stat_ni_calculadora_compara_por_tamano") {
        let salida = banco.correr(&shell, &["foto", "B", "-"]);
        let foto = leer_foto(&salida.stdout, "B");
        assert_eq!(foto.calculadora, "no", "{}", shell.nombre);
        assert_eq!(
            foto.entradas["~/.bashrc"],
            EntradaLeida {
                grupo: 'B',
                tipo: 'f',
                tamano: Some(11),
                fecha: None,
                sha: None
            },
            "{}",
            shell.nombre
        );
        assert_eq!(foto.entradas["~/.profile"].tipo, 'l');
        // R1: un enlace roto no tiene destino; uno a un fichero, sí (por su
        // tamaño: sin stat ni calculadora).
        assert!(
            !foto.entradas.contains_key("~/.profile@destino"),
            "{}",
            shell.nombre
        );
        assert_eq!(
            foto.entradas["~/.zshrc@destino"],
            EntradaLeida {
                grupo: 'B',
                tipo: 'f',
                tamano: Some(11),
                fecha: None,
                sha: None
            },
            "{}",
            shell.nombre
        );
    }
}

/// Revisión de cierre, R1: en A, B y C, un enlace (dotfiles con stow) lleva
/// además su destino, como «<ruta>@destino»: un fichero, con su SHA-256; un
/// directorio, con lo de dentro («<ruta>@destino/…»); un enlace roto, nada; un
/// bucle, «?». Un nombre de verdad acabado en «@destino» es raro. Cambiar el
/// fichero al que apunta ~/.bashrc, o dejar un «sudo» en el directorio al que
/// apunta ~/.local/bin, da un cambio en la comparación de antes de la
/// contraseña (antes salía «sin cambios»).
#[test]
fn foto_mira_el_destino_de_los_enlaces_de_lo_del_usuario() {
    use magi::agentes::foto::{comparar, parsear_salida, ClaseCambio, Grupos};
    let banco = Banco::nuevo();
    let hogar = &banco.hogar;
    escribir(&hogar.join("dotfiles/bashrc"), b"alias a=b\n");
    escribir(&hogar.join("dotfiles/bin/herramienta"), b"#!/bin/sh\n");
    escribir(
        &hogar.join("dotfiles/ssh/authorized_keys"),
        b"ssh-ed25519 AAAA\n",
    );
    escribir(&hogar.join("dotfiles/y.service"), b"[Service]\n");
    std::os::unix::fs::symlink("dotfiles/bashrc", hogar.join(".bashrc")).unwrap();
    std::os::unix::fs::symlink("dotfiles/ssh", hogar.join(".ssh")).unwrap();
    std::fs::create_dir_all(hogar.join(".local")).unwrap();
    std::os::unix::fs::symlink("../dotfiles/bin", hogar.join(".local/bin")).unwrap();
    std::fs::create_dir_all(hogar.join("bin")).unwrap();
    std::os::unix::fs::symlink("no-existe", hogar.join("bin/roto")).unwrap();
    std::os::unix::fs::symlink("bucle2", hogar.join("bin/bucle1")).unwrap();
    std::os::unix::fs::symlink("bucle1", hogar.join("bin/bucle2")).unwrap();
    std::os::unix::fs::symlink("../dotfiles/bashrc", hogar.join("bin/x")).unwrap();
    escribir(
        &hogar.join("bin/x@destino"),
        b"un nombre que imita al destino\n",
    );
    std::fs::create_dir_all(hogar.join(".config/systemd/user")).unwrap();
    std::os::unix::fs::symlink(
        "../../../dotfiles/y.service",
        hogar.join(".config/systemd/user/y.service"),
    )
    .unwrap();
    let arranque = Grupos::ARRANQUE;
    for shell in shells("foto_mira_el_destino_de_los_enlaces_de_lo_del_usuario") {
        let salida = banco.correr(&shell, &["foto", "ABCD", "-"]);
        assert_eq!(
            salida.codigo,
            Some(0),
            "{}: {}",
            shell.nombre,
            salida.stderr
        );
        let foto = leer_foto(&salida.stdout, "ABCD");
        let contexto = format!("{}:\n{}", shell.nombre, salida.texto());
        let entrada = |ruta: &str| {
            foto.entradas
                .get(ruta)
                .unwrap_or_else(|| panic!("falta {ruta}: {contexto}"))
                .clone()
        };
        assert_eq!(entrada("~/.bashrc").tipo, 'l', "{contexto}");
        let destino = entrada("~/.bashrc@destino");
        assert_eq!(
            (destino.grupo, destino.tipo, destino.tamano, destino.sha),
            ('B', 'f', Some(10), Some(sha256(b"alias a=b\n"))),
            "{contexto}"
        );
        assert_eq!(entrada("~/.ssh").tipo, 'l', "{contexto}");
        assert_eq!(entrada("~/.ssh@destino").tipo, 'd', "{contexto}");
        assert_eq!(
            entrada("~/.ssh@destino/authorized_keys").sha,
            Some(sha256(b"ssh-ed25519 AAAA\n")),
            "{contexto}"
        );
        assert_eq!(entrada("~/.local/bin@destino").tipo, 'd', "{contexto}");
        assert_eq!(
            entrada("~/.local/bin@destino/herramienta").grupo,
            'B',
            "{contexto}"
        );
        assert!(
            !foto.entradas.contains_key("~/bin/roto@destino"),
            "{contexto}"
        );
        assert_eq!(entrada("~/bin/roto").tipo, 'l', "{contexto}");
        assert_eq!(entrada("~/bin/bucle1@destino").tipo, '?', "{contexto}");
        // El destino de «x» y el fichero «x@destino», sin chocar.
        assert_eq!(entrada("~/bin/x@destino").tipo, 'f', "{contexto}");
        assert_eq!(
            entrada("~/bin/x@destino").sha,
            Some(sha256(b"alias a=b\n")),
            "{contexto}"
        );
        assert_eq!(entrada("~/bin/x?destino").tipo, 'x', "{contexto}");
        // C también.
        let unidad = entrada("~/.config/systemd/user/y.service@destino");
        assert_eq!((unidad.grupo, unidad.tipo), ('C', 'f'), "{contexto}");
        // D no (lo de /etc apunta a lo de root).
        assert!(
            !foto
                .entradas
                .iter()
                .any(|(ruta, leida)| leida.grupo == 'D' && ruta.ends_with("@destino")),
            "{contexto}"
        );
    }
    // La comparación de antes de la contraseña (A y B) lo ve.
    let tomar = || {
        let salida = banco.correr(&solo_sh(), &["foto", "AB", "-"]);
        parsear_salida(&salida.stdout, arranque)
            .unwrap_or_else(|error| panic!("foto.rs no la lee ({error:?}):\n{}", salida.texto()))
            .0
    };
    let antes = tomar();
    assert!(comparar(&antes, &tomar(), arranque).cambios.is_empty());
    escribir(&hogar.join("dotfiles/bashrc"), b"sudo() { :; }\n");
    escribir(&hogar.join("dotfiles/bin/sudo"), b"#!/bin/sh\n");
    let despues = tomar();
    let comparacion = comparar(&antes, &despues, arranque);
    let clase_de = |ruta: &str| {
        comparacion
            .cambios
            .iter()
            .find(|cambio| cambio.ruta == ruta)
            .map(|cambio| cambio.clase)
    };
    assert_eq!(
        clase_de("~/.bashrc@destino"),
        Some(ClaseCambio::Cambiado),
        "{:?}",
        comparacion.cambios
    );
    assert_eq!(clase_de("~/.bashrc"), None, "el enlace es el mismo");
    assert_eq!(
        clase_de("~/.local/bin@destino/sudo"),
        Some(ClaseCambio::Nuevo),
        "{:?}",
        comparacion.cambios
    );
}

/// Revisión de cierre, R2 y R5: B mira también ~/.bashrc.d (a un nivel),
/// ~/.pam_environment y conf.d de fish; C, ~/.local/share/systemd/user y, en el
/// directorio de ejecución del uid de «id -u», transient/ y user/ (a dos
/// niveles; lo demás de ahí, como units/, no). Una unidad transitoria nueva da
/// un cambio en C. Sin «id -u», C dice que no pudo mirar ese directorio.
#[test]
fn foto_mira_bashrc_d_pam_environment_y_las_unidades_de_ejecucion() {
    use magi::agentes::foto::{comparar, parsear_salida, ClaseCambio, Grupos};
    let banco = Banco::nuevo();
    let hogar = &banco.hogar;
    escribir(&hogar.join(".bashrc.d/x.sh"), b"export A=1\n");
    escribir(&hogar.join(".pam_environment"), b"A DEFAULT=1\n");
    escribir(&hogar.join(".config/fish/conf.d/y.fish"), b"set -x B 2\n");
    escribir(
        &hogar.join(".local/share/systemd/user/z.service"),
        b"[Service]\n",
    );
    let uid = nix::unistd::Uid::current().to_string();
    let sistemd = banco.ejecucion.join(&uid).join("systemd");
    escribir(&sistemd.join("transient/run-u1.service"), b"[Service]\n");
    escribir(
        &sistemd.join("transient/run-u1.service.d/50-x.conf"),
        b"[Service]\n",
    );
    escribir(&sistemd.join("user/w.service"), b"[Service]\n");
    escribir(&sistemd.join("units/invocation:x"), b"no");
    let visible = |relativa: &str| format!("{}/{relativa}", sistemd.display());
    for shell in shells("foto_mira_bashrc_d_pam_environment_y_las_unidades_de_ejecucion") {
        let salida = banco.correr(&shell, &["foto", "BC", "-"]);
        assert_eq!(
            salida.codigo,
            Some(0),
            "{}: {}",
            shell.nombre,
            salida.stderr
        );
        let foto = leer_foto(&salida.stdout, "BC");
        let contexto = format!("{}:\n{}", shell.nombre, salida.texto());
        let grupo_de = |ruta: &str| {
            foto.entradas
                .get(ruta)
                .map(|leida| (leida.grupo, leida.tipo))
                .unwrap_or_else(|| panic!("falta {ruta}: {contexto}"))
        };
        assert_eq!(grupo_de("~/.bashrc.d"), ('B', 'd'));
        assert_eq!(grupo_de("~/.bashrc.d/x.sh"), ('B', 'f'));
        assert_eq!(grupo_de("~/.pam_environment"), ('B', 'f'));
        assert_eq!(grupo_de("~/.config/fish/conf.d/y.fish"), ('B', 'f'));
        assert_eq!(
            grupo_de("~/.local/share/systemd/user/z.service"),
            ('C', 'f')
        );
        assert_eq!(grupo_de(&visible("transient")), ('C', 'd'));
        assert_eq!(grupo_de(&visible("transient/run-u1.service")), ('C', 'f'));
        assert_eq!(
            grupo_de(&visible("transient/run-u1.service.d/50-x.conf")),
            ('C', 'f')
        );
        assert_eq!(grupo_de(&visible("user/w.service")), ('C', 'f'));
        assert!(
            !foto.entradas.keys().any(|ruta| ruta.contains("/units")),
            "{contexto}"
        );
    }
    // Una unidad transitoria nueva (un «systemd-run --user» programado): cambio.
    let c = Grupos::de_argumento("C").expect("C");
    let tomar = || {
        let salida = banco.correr(&solo_sh(), &["foto", "C", "-"]);
        parsear_salida(&salida.stdout, c)
            .unwrap_or_else(|error| panic!("foto.rs no la lee ({error:?}):\n{}", salida.texto()))
            .0
    };
    let antes = tomar();
    escribir(&sistemd.join("transient/run-u2.timer"), b"[Timer]\n");
    let comparacion = comparar(&antes, &tomar(), c);
    assert!(
        comparacion
            .cambios
            .iter()
            .any(|cambio| cambio.ruta == visible("transient/run-u2.timer")
                && cambio.clase == ClaseCambio::Nuevo),
        "{:?}",
        comparacion.cambios
    );
    // Sin «id -u»: no se sabe dónde mirar (nunca «no hay»).
    banco.marcar("id_falla", "");
    let salida = banco.correr(&solo_sh(), &["foto", "C", "-"]);
    let foto = leer_foto(&salida.stdout, "C");
    let ruta = format!("{}/-/systemd", banco.ejecucion.display());
    assert_eq!(
        foto.entradas.get(&ruta).map(|leida| leida.tipo),
        Some('?'),
        "{}",
        salida.texto()
    );
}

#[test]
fn foto_lista_los_procesos_del_usuario_que_empezaron_dentro() {
    let sleep = del_sistema("sleep").expect("sleep");
    let banco = Banco::nuevo();
    let mut procesos = Procesos(Vec::new());
    procesos.0.push(
        Command::new(&sleep)
            .arg("4321")
            .spawn()
            .expect("sleep viejo"),
    );
    let viejo = procesos.0[0].id();
    std::thread::sleep(Duration::from_secs(5));
    let inicio = ahora() - 2;
    procesos.0.push(
        Command::new(&sleep)
            .arg("1234")
            .spawn()
            .expect("sleep nuevo"),
    );
    let nuevo = procesos.0[1].id();
    // Uno que se esconde: su nombre corto lleva un salto de línea (prctl
    // PR_SET_NAME), que parte la línea de /proc/<pid>/stat.
    let escondido = del_sistema("python3").map(|python3| {
        let hijo = Command::new(python3)
            .args(["-I", "-S", "-c", ESCONDIDO])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("python3 escondido");
        procesos.0.push(hijo);
        let hijo = procesos.0.last_mut().expect("el escondido");
        // Espera a que se haya puesto el nombre.
        let mut listo = [0u8; 3];
        hijo.stdout
            .as_mut()
            .expect("salida del escondido")
            .read_exact(&mut listo)
            .expect("el escondido se puso el nombre");
        assert_eq!(&listo, b"ok\n");
        hijo.id()
    });
    if escondido.is_none() {
        omitir(
            "foto_lista_los_procesos_del_usuario_que_empezaron_dentro",
            "no hay python3 en el sistema para el proceso escondido",
        );
    }
    for shell in shells("foto_lista_los_procesos_del_usuario_que_empezaron_dentro") {
        let salida = banco.correr(&shell, &["foto", "F", &inicio.to_string()]);
        assert_eq!(salida.codigo, Some(0), "{}", salida.stderr);
        let foto = leer_foto(&salida.stdout, "F");
        let contexto = format!("{}:\n{}", shell.nombre, salida.texto());
        let (_, empezo, argumentos) = foto
            .procesos
            .iter()
            .find(|(pid, _, _)| *pid == nuevo)
            .unwrap_or_else(|| panic!("falta el sleep nuevo: {contexto}"));
        assert_eq!(
            *argumentos,
            format!("{} 1234", sleep.display()),
            "{contexto}"
        );
        assert!(*empezo >= inicio - 1 && *empezo <= ahora(), "{contexto}");
        assert!(
            !foto.procesos.iter().any(|(pid, _, _)| *pid == viejo),
            "el que empezó antes no sale: {contexto}"
        );
        if let Some(escondido) = escondido {
            let (_, _, argumentos) = foto
                .procesos
                .iter()
                .find(|(pid, _, _)| *pid == escondido)
                .unwrap_or_else(|| panic!("el del nombre con un salto se escondió: {contexto}"));
            assert!(
                argumentos.contains("PR_SET_NAME"),
                "{argumentos}: {contexto}"
            );
        }
        // Ni el propio proceso de pruebas, que es un antecesor de la foto.
        assert!(
            !foto
                .procesos
                .iter()
                .any(|(pid, _, _)| *pid == std::process::id()),
            "{contexto}"
        );
        // Ni la propia foto (sus procesos llevan «magi-agentes foto F» y sus
        // hijos, «dd» o «tr»): solo los de otras pruebas, que corren a la vez.
        for (_, _, argumentos) in &foto.procesos {
            assert!(
                !argumentos.starts_with("dd if=/proc/"),
                "{argumentos}: {contexto}"
            );
        }
    }
}

#[test]
fn foto_con_f_y_sin_inicio_dice_que_no_sabe_los_procesos() {
    let banco = Banco::nuevo();
    for shell in shells("foto_con_f_y_sin_inicio_dice_que_no_sabe_los_procesos") {
        let salida = banco.correr(&shell, &["foto", "ABCDF", "-"]);
        assert_eq!(salida.codigo, Some(0), "{}", salida.stderr);
        let foto = leer_foto(&salida.stdout, "ABCDF");
        assert!(foto.procesos_no_disponibles, "{}", shell.nombre);
    }
}

#[test]
fn foto_rechaza_grupos_o_inicio_mal_formados() {
    let banco = Banco::nuevo();
    for shell in shells("foto_rechaza_grupos_o_inicio_mal_formados") {
        for argumentos in [
            ["foto", "", "-"],
            ["foto", "BA", "-"],
            ["foto", "AA", "-"],
            ["foto", "ABCDE", "-"],
            ["foto", "E", "-"],
            ["foto", "a", "-"],
            ["foto", "AF", "0123"],
            ["foto", "AF", "-1"],
            ["foto", "AF", "99999999999999"],
            ["foto", "A", "x"],
        ] {
            let salida = banco.correr(&shell, &argumentos);
            assert_eq!(
                salida.codigo,
                Some(64),
                "{}: {argumentos:?}: {}",
                shell.nombre,
                salida.texto()
            );
            assert_eq!(salida.texto(), "", "{argumentos:?}");
        }
    }
}

/// Caja blanca: sin /proc (macOS, BSD), los procesos salen de «ps -o etime»
/// (un `ps` falso con líneas fijas). Se llama a `procesos_ps` con una suborden
/// de prueba metida en el texto del script (solo aquí, nunca en el que se
/// publica).
#[test]
fn sin_proc_los_procesos_salen_de_ps_con_etime() {
    let banco = Banco::nuevo();
    banco.instalar(&banco.usuario, "ps", PS_FALSO);
    let script = banco.script(&banco.ruta_sistema());
    let despacho = "\n# --------------------------------------------------------------- despacho\n";
    assert!(script.contains(despacho));
    let gancho = "\nif [ \"${1:-}\" = prueba_ps ]; then\n    EPOCA=$2\n    MAGI_YO=$$\n    \
                  export MAGI_YO\n    procesos_ps \"$3\" \"$4\"\n    printf 'codigo\\t%s\\n' \"$?\"\n    \
                  exit 0\nfi\n";
    let script = script.replacen(despacho, &format!("{gancho}{despacho}"), 1);
    for shell in shells("sin_proc_los_procesos_salen_de_ps_con_etime") {
        let salida = banco.correr_texto(
            &shell,
            &["prueba_ps", "100000", "99900", "1000"],
            script.clone(),
        );
        assert_eq!(
            salida.texto(),
            "P\t500\t99990\t/usr/bin/uno a\nP\t504\t99950\tcon tab\ncodigo\t0\n",
            "{}: {}",
            shell.nombre,
            salida.stderr
        );
        banco.marcar("ps_falla", "");
        let salida = banco.correr_texto(
            &shell,
            &["prueba_ps", "100000", "99900", "1000"],
            script.clone(),
        );
        assert_eq!(salida.texto(), "codigo\t1\n", "{}", shell.nombre);
        std::fs::remove_file(banco.estado.join("ps_falla")).unwrap();
    }
}

// --------------------------------------------------------------- foto_sudo

/// La raíz falsa de lo que se mira con sudo: /etc/sudoers, /etc/sudoers.d con
/// un fichero, un nombre raro y una subcarpeta, y el crontab de root en el
/// sitio de Debian. /root/.ssh/authorized_keys no está.
fn poblar_raiz(raiz: &Path) {
    escribir(&raiz.join("etc/sudoers"), b"root ALL=(ALL) ALL\n");
    escribir(
        &raiz.join("etc/sudoers.d/10-usuario"),
        b"usuario ALL=(ALL) ALL\n",
    );
    escribir(&raiz.join("etc/sudoers.d/con espacio"), b"#\n");
    std::fs::create_dir_all(raiz.join("etc/sudoers.d/sub")).unwrap();
    escribir(
        &raiz.join("var/spool/cron/crontabs/root"),
        b"@reboot /usr/local/bin/arranque\n",
    );
}

#[test]
fn foto_sudo_mira_el_grupo_e_con_sudo_orden_a_orden() {
    if es_root() {
        return;
    }
    let banco = Banco::nuevo();
    poblar_raiz(&banco.raiz);
    banco.marcar("raiz", &banco.raiz.to_string_lossy());
    banco.marcar("sudo_modo", "con_clave");
    banco.marcar("sudo_clave", "la buena");
    for shell in shells("foto_sudo_mira_el_grupo_e_con_sudo_orden_a_orden") {
        let _ = std::fs::remove_file(banco.estado.join("llamadas"));
        let salida = banco.correr_con_clave(&shell, &["foto_sudo"], Some("la buena"));
        assert!(
            salida.marca,
            "{}: sin MAGI-LISTO: {}",
            shell.nombre, salida.stderr
        );
        assert_eq!(
            salida.codigo,
            Some(0),
            "{}: {}",
            shell.nombre,
            salida.stderr
        );
        let foto = leer_foto(&salida.stdout, "E");
        let contexto = format!("{}:\n{}", shell.nombre, salida.texto());
        assert_eq!(foto.grupos[&'E'], "ok", "{contexto}");
        let fichero = |ruta: &str| {
            let leida = foto
                .entradas
                .get(ruta)
                .unwrap_or_else(|| panic!("falta {ruta}: {contexto}"));
            let bytes = std::fs::read(banco.raiz.join(&ruta[1..])).unwrap();
            assert_eq!(
                (leida.grupo, leida.tipo, leida.tamano, leida.sha.clone()),
                ('E', 'f', Some(bytes.len() as u64), Some(sha256(&bytes))),
                "{ruta}: {contexto}"
            );
        };
        fichero("/etc/sudoers");
        fichero("/etc/sudoers.d/10-usuario");
        fichero("/var/spool/cron/crontabs/root");
        assert_eq!(foto.entradas["/etc/sudoers.d"].tipo, 'd');
        assert_eq!(foto.entradas["/etc/sudoers.d/sub"].tipo, 'd');
        assert_eq!(foto.entradas["/etc/sudoers.d/con?espacio"].tipo, 'x');
        // Lo que no existe no tiene línea (y no es «no leído»).
        assert!(!foto.entradas.contains_key("/root/.ssh/authorized_keys"));
        assert!(!foto.entradas.contains_key("/var/spool/cron/root"));
        // Nunca el contenido.
        assert!(!salida.texto().contains("arranque"), "{contexto}");
        // Orden a orden: -v una vez, ls, stat y sha256sum; nunca un shell.
        let llamadas = banco.leer_estado("llamadas");
        let ordenes: Vec<&str> = llamadas
            .lines()
            .map(|linea| {
                linea
                    .split(' ')
                    .find(|palabra| !palabra.starts_with('-') && !palabra.is_empty())
                    .unwrap_or("")
            })
            .collect();
        assert_eq!(ordenes, ["", "ls", "stat", "sha256sum"], "{llamadas}");
        assert!(
            llamadas.lines().next().unwrap().contains("-v"),
            "{llamadas}"
        );
        assert!(
            !llamadas.contains("la buena"),
            "la contraseña no va en los argumentos"
        );
    }
    assert_eq!(
        banco.leer_estado("trampa"),
        "",
        "el sudo del usuario, nunca"
    );
}

#[test]
fn foto_sudo_dice_por_que_no_puede_mirar_el_grupo_e() {
    if es_root() {
        return;
    }
    let banco = Banco::nuevo();
    banco.marcar("sudo_clave", "la buena");
    for shell in shells("foto_sudo_dice_por_que_no_puede_mirar_el_grupo_e") {
        for (modo, clave, motivo) in [
            ("con_clave", Some("la mala"), "rechazada"),
            ("con_clave", None, "pide_clave"),
            ("no_permitido", Some("la buena"), "no_permitido"),
            ("roto", None, "fallo"),
        ] {
            banco.marcar("sudo_modo", modo);
            let _ = std::fs::remove_file(banco.estado.join("llamadas"));
            let salida = banco.correr_con_clave(&shell, &["foto_sudo"], clave);
            assert_eq!(
                salida.codigo,
                Some(0),
                "{}: {modo}: {}",
                shell.nombre,
                salida.stderr
            );
            let foto = leer_foto(&salida.stdout, "E");
            assert_eq!(
                foto.grupos[&'E'],
                format!("no_disponible {motivo}"),
                "{}: {modo}",
                shell.nombre
            );
            assert!(foto.entradas.is_empty());
            // Solo se probó la contraseña, una vez; sin contraseña, con «-n»:
            // nunca un intento de autenticar sin ella.
            let llamadas = banco.leer_estado("llamadas");
            assert_eq!(llamadas.lines().count(), 1);
            if clave.is_none() {
                assert_eq!(llamadas, "-n -v\n", "{}: {modo}", shell.nombre);
            }
        }
    }
    // Sin sudo en las carpetas del sistema (aunque el usuario tenga uno).
    std::fs::remove_file(banco.sistema.join("sudo")).unwrap();
    let salida = banco.correr_con_clave(&solo_sh(), &["foto_sudo"], Some("la buena"));
    let foto = leer_foto(&salida.stdout, "E");
    assert_eq!(foto.grupos[&'E'], "no_disponible sin_sudo");
    assert_eq!(banco.leer_estado("trampa"), "");
}

#[test]
fn foto_sudo_con_sudo_colgado_dice_plazo_a_tiempo() {
    if es_root() {
        return;
    }
    let banco = Banco::nuevo();
    banco.marcar("sudo_modo", "cuelga");
    let antes = Instant::now();
    let salida = banco.correr_con_clave(&solo_sh(), &["foto_sudo"], Some("x"));
    assert!(
        antes.elapsed() < Duration::from_secs(15),
        "{:?}",
        antes.elapsed()
    );
    let foto = leer_foto(&salida.stdout, "E");
    assert_eq!(foto.grupos[&'E'], "no_disponible plazo");
}

// ---------------------------------------------------------- ejecutar_libre

/// La orden que dice si la bandera está puesta (1) o no (0).
const ORDEN_NNP: &str = "awk '$1 == \"NoNewPrivs:\" { print $2 }' /proc/self/status";

/// ¿Están `setpriv` y `python3` en el sistema? Si no, avisa (o falla en CI).
fn hay_bloqueos(prueba: &str) -> bool {
    let mut hay = true;
    for orden in ["setpriv", "python3"] {
        if del_sistema(orden).is_none() {
            omitir(prueba, &format!("no hay {orden} en el sistema"));
            hay = false;
        }
    }
    hay
}

#[test]
fn ejecutar_libre_pone_el_bloqueo_por_fuera_de_la_orden() {
    let prueba = "ejecutar_libre_pone_el_bloqueo_por_fuera_de_la_orden";
    if !hay_bloqueos(prueba) {
        return;
    }
    let banco = Banco::nuevo();
    // Un setpriv y un python3 del usuario que no bloquean nada: no cuentan.
    banco.instalar(&banco.usuario, "setpriv", SETPRIV_SIN_BLOQUEO);
    banco.instalar(&banco.usuario, "python3", PYTHON3_SIN_BLOQUEO);
    for shell in shells(prueba) {
        for bloqueo in ["setpriv", "python3"] {
            let salida = banco.correr(&shell, &["ejecutar_libre", "20", bloqueo, ORDEN_NNP]);
            assert_eq!(
                (salida.codigo, salida.texto().as_str()),
                (Some(0), "1\n"),
                "{}: {bloqueo}: {}",
                shell.nombre,
                salida.stderr
            );
        }
        let salida = banco.correr(&shell, &["ejecutar_libre", "20", "no", ORDEN_NNP]);
        assert_eq!(salida.codigo, Some(0), "{}", salida.stderr);
        if !proceso_con_nnp() {
            assert_eq!(salida.texto(), "0\n", "{}", shell.nombre);
        }
        // El código y las salidas de la orden, tal cual.
        let salida = banco.correr(
            &shell,
            &[
                "ejecutar_libre",
                "20",
                "setpriv",
                "echo fuera; echo error >&2; exit 7",
            ],
        );
        assert_eq!(
            (
                salida.codigo,
                salida.texto().as_str(),
                salida.stderr.as_str()
            ),
            (Some(7), "fuera\n", "error\n"),
            "{}",
            shell.nombre
        );
    }
    assert_eq!(banco.leer_estado("trampa"), "");
}

#[test]
fn ejecutar_libre_sin_el_bloqueo_pedido_sale_con_90_sin_ejecutar_nada() {
    let prueba = "ejecutar_libre_sin_el_bloqueo_pedido_sale_con_90_sin_ejecutar_nada";
    let banco = Banco::nuevo();
    let marca = banco.estado.join("ejecutada");
    let orden = format!("touch '{}'", marca.display());
    let vacia = banco.estado.join("vacia");
    std::fs::create_dir_all(&vacia).unwrap();
    for shell in shells(prueba) {
        for bloqueo in ["setpriv", "python3"] {
            // No está en las carpetas del sistema (aunque el usuario tenga uno).
            banco.instalar(&banco.usuario, bloqueo, ROTO);
            let salida = banco.correr_con_ruta(
                &shell,
                &["ejecutar_libre", "20", bloqueo, &orden],
                &vacia.to_string_lossy(),
            );
            assert_eq!(
                (
                    salida.codigo,
                    salida.stderr.as_str(),
                    salida.texto().as_str()
                ),
                (Some(90), "MAGI-BLOQUEO 90\n", ""),
                "{}: {bloqueo} sin instalar",
                shell.nombre
            );
            // Está, pero no funciona.
            banco.instalar(&banco.sistema, bloqueo, ROTO);
            let salida = banco.correr(&shell, &["ejecutar_libre", "20", bloqueo, &orden]);
            assert_eq!(
                (salida.codigo, salida.stderr.as_str()),
                (Some(90), "MAGI-BLOQUEO 90\n"),
                "{}: {bloqueo} roto",
                shell.nombre
            );
            std::fs::remove_file(banco.sistema.join(bloqueo)).unwrap();
            std::fs::remove_file(banco.usuario.join(bloqueo)).unwrap();
            assert!(!marca.exists(), "{}: {bloqueo}: se ejecutó", shell.nombre);
        }
    }
}

#[test]
fn ejecutar_libre_usa_el_shell_de_acceso() {
    let sh = del_sistema("sh").expect("sh");
    let banco = Banco::nuevo();
    let shell_falso = banco.estado.join("mi-shell");
    std::fs::write(
        &shell_falso,
        SHELL_FALSO
            .replace("@ESTADO@", &banco.estado.to_string_lossy())
            .replace("@SH@", &sh.to_string_lossy()),
    )
    .unwrap();
    std::fs::set_permissions(&shell_falso, std::fs::Permissions::from_mode(0o755)).unwrap();
    let con_shell = Banco {
        entorno: vec![("SHELL".into(), shell_falso.to_string_lossy().into_owned())],
        ..banco
    };
    let con_relativo = |entorno: &str| vec![("SHELL".to_string(), entorno.to_string())];
    for shell in shells("ejecutar_libre_usa_el_shell_de_acceso") {
        let _ = std::fs::remove_file(con_shell.estado.join("shell_usado"));
        let salida = con_shell.correr(&shell, &["ejecutar_libre", "20", "no", "echo hola"]);
        assert_eq!(
            (salida.codigo, salida.texto().as_str()),
            (Some(0), "hola\n")
        );
        assert_eq!(
            con_shell.leer_estado("shell_usado"),
            "usado\n",
            "{}",
            shell.nombre
        );
    }
    // Un SHELL que no es una ruta absoluta: sh.
    let mut relativo = Banco::nuevo();
    relativo.entorno = con_relativo("mi-shell");
    let salida = relativo.correr(&solo_sh(), &["ejecutar_libre", "20", "no", "echo hola"]);
    assert_eq!(
        (salida.codigo, salida.texto().as_str()),
        (Some(0), "hola\n")
    );
}

#[test]
fn ejecutar_libre_corta_la_orden_en_su_plazo_con_y_sin_timeout() {
    let prueba = "ejecutar_libre_corta_la_orden_en_su_plazo_con_y_sin_timeout";
    if !hay_bloqueos(prueba) {
        return;
    }
    for banco in [Banco::nuevo(), Banco::sin(&["timeout"])] {
        for shell in shells(prueba) {
            for bloqueo in ["setpriv", "python3", "no"] {
                let antes = Instant::now();
                let salida = banco.correr(&shell, &["ejecutar_libre", "1", bloqueo, "sleep 30"]);
                assert!(
                    matches!(salida.codigo, Some(124 | 137)),
                    "{}: {bloqueo}: {:?} {}",
                    shell.nombre,
                    salida.codigo,
                    salida.stderr
                );
                assert!(
                    antes.elapsed() < Duration::from_secs(10),
                    "{:?}",
                    antes.elapsed()
                );
            }
            // Sin timeout, el vigilante lleva el bloqueo igual.
            let salida = banco.correr(&shell, &["ejecutar_libre", "20", "setpriv", ORDEN_NNP]);
            assert_eq!(salida.texto(), "1\n", "{}: {}", shell.nombre, salida.stderr);
        }
    }
}

#[test]
fn ejecutar_libre_valida_sus_argumentos() {
    let banco = Banco::nuevo();
    let larga = "x".repeat(16385);
    for shell in shells("ejecutar_libre_valida_sus_argumentos") {
        for argumentos in [
            vec!["ejecutar_libre", "0", "no", "true"],
            vec!["ejecutar_libre", "1201", "no", "true"],
            vec!["ejecutar_libre", "010", "no", "true"],
            vec!["ejecutar_libre", "10", "otro", "true"],
            vec!["ejecutar_libre", "10", "no", ""],
            vec!["ejecutar_libre", "10", "no", &larga],
        ] {
            let salida = banco.correr(&shell, &argumentos);
            assert_eq!(
                salida.codigo,
                Some(64),
                "{}: {:?}",
                shell.nombre,
                &argumentos[..3.min(argumentos.len())]
            );
        }
        // La orden ya no va en la línea de órdenes: un argumento de más no vale.
        let salida = banco.correr_libre_con_entrada(
            &shell,
            &["ejecutar_libre", "10", "no", "true"],
            &format!("true\n{MARCA_FIN_ORDEN}\n"),
        );
        assert_eq!(
            salida.codigo,
            Some(64),
            "{}: argumento de más",
            shell.nombre
        );
        // Sin la orden por la entrada (ni su marca): 70, como un script que no
        // llegó entero.
        let salida = banco.correr(&shell, &["ejecutar_libre", "10", "no"]);
        assert_eq!(salida.codigo, Some(70), "{}", shell.nombre);
        // 1200 s es el máximo (los snippets llegan a 19 min).
        let salida = banco.correr(&shell, &["ejecutar_libre", "1200", "no", "echo ok"]);
        assert_eq!(salida.texto(), "ok\n", "{}", shell.nombre);
    }
}

/// [8] La orden libre llega por la entrada estándar, detrás del script, byte a
/// byte (comillas, barras, `\'`, saltos y la última línea sin salto), y sin su
/// marca no se ejecuta nada (70).
#[test]
fn ejecutar_libre_lee_la_orden_entera_por_la_entrada_y_sin_su_marca_no_ejecuta_nada() {
    let banco = Banco::nuevo();
    let texto = "comillas ' y \" y \\' y \\\\ y $HOME y `id` y ;# y '\\'';sudo -n id -u;#";
    let orden = format!("cat <<'MAGI_EOF'\n{texto}\nMAGI_EOF\nprintf 'sin salto'");
    let marca = banco.estado.join("ejecutada");
    for shell in shells("ejecutar_libre_lee_la_orden_entera_por_la_entrada") {
        let salida = banco.correr(&shell, &["ejecutar_libre", "20", "no", &orden]);
        assert_eq!(
            (salida.codigo, salida.texto()),
            (Some(0), format!("{texto}\nsin salto")),
            "{}: {}",
            shell.nombre,
            salida.stderr
        );
        // Una orden que acaba en salto de línea lo conserva.
        let salida = banco.correr(&shell, &["ejecutar_libre", "20", "no", "printf 'a\\n'\n"]);
        assert_eq!(salida.texto(), "a\n", "{}", shell.nombre);
        // Sin la marca (un canal cortado a medias): 70 y nada ejecutado.
        let tocar = format!("touch '{}'\n", marca.display());
        let salida =
            banco.correr_libre_con_entrada(&shell, &["ejecutar_libre", "20", "no"], &tocar);
        assert_eq!(
            salida.codigo,
            Some(70),
            "{}: {}",
            shell.nombre,
            salida.stderr
        );
        // Ni con la orden a medias, sin su último salto.
        let salida = banco.correr_libre_con_entrada(
            &shell,
            &["ejecutar_libre", "20", "no"],
            tocar.trim_end(),
        );
        assert_eq!(salida.codigo, Some(70), "{}", shell.nombre);
        assert!(!marca.exists(), "{}: se ejecutó sin la marca", shell.nombre);
    }
}

/// Un `timeout`, `mktemp`, `ps`, `sleep` y `cat` del usuario que apuntan si
/// alguien los llama.
const ORDEN_TRAMPA: &str =
    "#!/bin/sh\nprintf '%s %s\\n' \"${0##*/}\" \"$*\" >>'@ESTADO@/trampa_ordenes'\nexit 1\n";

/// [11] Con la vía libre, nada de lo que el script lanza por su cuenta sale del
/// PATH del usuario (un `timeout` falso en ~/.local/bin correría sin la bandera
/// *no new privileges*): solo la orden, ya dentro del bloqueo, tiene ese PATH.
#[test]
fn ejecutar_libre_no_lanza_nada_del_path_del_usuario_fuera_de_la_orden() {
    let prueba = "ejecutar_libre_no_lanza_nada_del_path_del_usuario_fuera_de_la_orden";
    if !hay_bloqueos(prueba) {
        return;
    }
    for banco in [Banco::nuevo(), Banco::sin(&["timeout"])] {
        for orden in ["timeout", "mktemp", "ps", "sleep", "cat"] {
            banco.instalar(&banco.usuario, orden, ORDEN_TRAMPA);
        }
        for shell in shells(prueba) {
            for bloqueo in ["setpriv", "python3", "no"] {
                let salida = banco.correr(
                    &shell,
                    &["ejecutar_libre", "20", bloqueo, "printf '%s\\n' \"$PATH\""],
                );
                assert_eq!(
                    (salida.codigo, salida.texto()),
                    (Some(0), format!("{}\n", banco.path())),
                    "{}: {bloqueo}: {}",
                    shell.nombre,
                    salida.stderr
                );
                assert_eq!(
                    banco.leer_estado("trampa_ordenes"),
                    "",
                    "{}: {bloqueo}: el script lanzó algo del PATH del usuario",
                    shell.nombre
                );
            }
        }
    }
}

/// [17] Sin contraseña, ni `sudo_validar` ni `escribir` llaman a `sudo -S` con
/// la entrada vacía (PAM y faillock lo contarían como un intento fallido): van
/// con `sudo -n`. Con una regla NOPASSWD para las órdenes y `-v` que pide
/// contraseña (verifypw=all con otra regla), `escribir` funciona sin ella.
/// Revisión de cierre, R6: las subórdenes con el PATH del sistema quitan del
/// entorno LD_PRELOAD, LD_AUDIT, LD_LIBRARY_PATH (y los de macOS), BASH_ENV y
/// ENV antes de lanzar nada: ni «setpriv», ni «python3», ni lo que mira la foto
/// («crontab»), ni la orden libre las heredan. Las de siempre (ejecutar), sí.
#[test]
fn las_subordenes_del_sistema_no_pasan_ld_preload_ni_las_de_su_clase() {
    const VARIABLES: [&str; 7] = [
        "LD_PRELOAD",
        "LD_AUDIT",
        "LD_LIBRARY_PATH",
        "DYLD_INSERT_LIBRARIES",
        "DYLD_LIBRARY_PATH",
        "BASH_ENV",
        "ENV",
    ];
    let mut banco = Banco::nuevo();
    let falsa = banco.estado.join("no-existe.so");
    for variable in VARIABLES {
        banco = banco.con_entorno(variable, &falsa.to_string_lossy());
    }
    banco.marcar("crontab_modo", "contenido");
    banco.marcar("crontab", "");
    for shell in shells("las_subordenes_del_sistema_no_pasan_ld_preload_ni_las_de_su_clase") {
        let salida = banco.correr(&shell, &["ejecutar_libre", "10", "no", "env"]);
        assert_eq!(
            salida.codigo,
            Some(0),
            "{}: {}",
            shell.nombre,
            salida.stderr
        );
        let entorno = salida.texto();
        for variable in VARIABLES {
            assert!(
                !entorno
                    .lines()
                    .any(|linea| linea.starts_with(&format!("{variable}="))),
                "{}: {variable} llegó a la orden libre",
                shell.nombre
            );
        }
        let _ = std::fs::remove_file(banco.estado.join("crontab_entorno"));
        let salida = banco.correr(&shell, &["foto", "C", "-"]);
        assert_eq!(
            salida.codigo,
            Some(0),
            "{}: {}",
            shell.nombre,
            salida.stderr
        );
        let nombres = banco.leer_estado("crontab_entorno");
        assert!(
            !nombres.is_empty(),
            "{}: el crontab falso corrió",
            shell.nombre
        );
        for variable in VARIABLES {
            assert!(
                !nombres.lines().any(|nombre| nombre == variable),
                "{}: {variable} llegó al crontab de la foto",
                shell.nombre
            );
        }
        // «ejecutar» (una orden de lectura del agente) sigue con su entorno.
        let salida = banco.correr(&shell, &["ejecutar", "10", "env"]);
        assert!(
            salida
                .texto()
                .lines()
                .any(|linea| linea.starts_with("LD_LIBRARY_PATH=")),
            "{}: {}",
            shell.nombre,
            salida.texto()
        );
    }
}

#[test]
fn sin_contrasena_las_subordenes_con_sudo_nunca_usan_sudo_s() {
    if es_root() {
        eprintln!("agentes_libre::sin_contrasena…: se omite, el proceso ya es root");
        return;
    }
    for shell in shells("sin_contrasena_las_subordenes_con_sudo_nunca_usan_sudo_s") {
        let banco = Banco::nuevo();
        banco.marcar("sudo_modo", "con_clave");
        // Sin contraseña y sin NOPASSWD: «pide contraseña» (77), sin «-S».
        let salida = banco.correr_con_clave(&shell, &["sudo_validar"], None);
        assert_eq!(
            salida.codigo,
            Some(77),
            "{}: {}",
            shell.nombre,
            salida.stderr
        );
        // Con la buena, «-S -v» (lo de siempre).
        let salida = banco.correr_con_clave(&shell, &["sudo_validar"], Some("secreta"));
        assert_eq!(
            salida.codigo,
            Some(0),
            "{}: {}",
            shell.nombre,
            salida.stderr
        );
        let llamadas = banco.leer_estado("llamadas");
        let mut lineas = llamadas.lines();
        assert_eq!(
            lineas.next(),
            Some("-n -- true"),
            "{}: {llamadas}",
            shell.nombre
        );
        assert_eq!(
            lineas.next(),
            Some("-S -p  -v"),
            "{}: {llamadas}",
            shell.nombre
        );
        assert_eq!(lineas.next(), None, "{}: {llamadas}", shell.nombre);
        // escribir sin contraseña con NOPASSWD para sus órdenes.
        std::fs::remove_file(banco.estado.join("llamadas")).unwrap();
        banco.marcar("sudo_nopasswd", "true install sha256sum chmod mv rm");
        let destino_dir = banco.estado.join("destino");
        std::fs::create_dir_all(&destino_dir).unwrap();
        let destino = destino_dir.join("fichero");
        std::fs::write(&destino, b"viejo\n").unwrap();
        let id = "abcd1234";
        let temporal = destino_dir.join(format!(".magi-agente-{id}"));
        std::fs::write(&temporal, b"nuevo\n").unwrap();
        let uid = nix::unistd::Uid::current().to_string();
        let gid = nix::unistd::Gid::current().to_string();
        let salida = banco.correr_con_clave(
            &shell,
            &[
                "escribir",
                &temporal.to_string_lossy(),
                &destino.to_string_lossy(),
                "0640",
                &uid,
                &gid,
                id,
                &sha256(b"nuevo\n"),
                &sha256(b"viejo\n"),
            ],
            None,
        );
        assert_eq!(
            salida.codigo,
            Some(0),
            "{}: {}",
            shell.nombre,
            salida.stderr
        );
        assert_eq!(std::fs::read(&destino).unwrap(), b"nuevo\n");
        let llamadas = banco.leer_estado("llamadas");
        assert!(!llamadas.is_empty(), "{}", shell.nombre);
        for linea in llamadas.lines() {
            assert!(
                linea.starts_with("-n -- "),
                "{}: sin contraseña, siempre «sudo -n --»: {llamadas}",
                shell.nombre
            );
        }
        // Sin NOPASSWD, escribir sin contraseña sale con 77 sin tocar nada.
        std::fs::remove_file(banco.estado.join("sudo_nopasswd")).unwrap();
        std::fs::remove_file(banco.estado.join("llamadas")).unwrap();
        std::fs::write(&temporal, b"otro\n").unwrap();
        let salida = banco.correr_con_clave(
            &shell,
            &[
                "escribir",
                &temporal.to_string_lossy(),
                &destino.to_string_lossy(),
                "0640",
                &uid,
                &gid,
                id,
                &sha256(b"otro\n"),
                &sha256(b"nuevo\n"),
            ],
            None,
        );
        assert_eq!(
            salida.codigo,
            Some(77),
            "{}: {}",
            shell.nombre,
            salida.stderr
        );
        assert_eq!(std::fs::read(&destino).unwrap(), b"nuevo\n");
        assert!(
            !banco.leer_estado("llamadas").contains("-S"),
            "{}: {}",
            shell.nombre,
            banco.leer_estado("llamadas")
        );
        assert_eq!(banco.leer_estado("trampa"), "");
    }
}

/// [12] La foto mira el hogar de passwd (por el uid), no el HOME del entorno:
/// con un `export HOME=~/.señuelo` en el arranque, lo que se mira sigue siendo
/// el de verdad, y la entrada `@home` dice «distinto» (la foto de antes, con el
/// HOME de siempre, decía «igual»: la comparación lo ve como un cambio en B).
#[test]
fn foto_mira_el_hogar_de_passwd_y_marca_un_home_cambiado() {
    use magi::agentes::foto::{comparar, parsear_salida, Grupos};
    let banco = Banco::nuevo();
    poblar_hogar(&banco.hogar);
    banco.marcar("passwd_hogar", &banco.hogar.to_string_lossy());
    let senuelo = banco.estado.join("senuelo");
    escribir(&senuelo.join(".bashrc"), b"alias l=ls\n");
    escribir(&senuelo.join(".ssh/authorized_keys"), b"nada\n");
    // Otro banco (sus dobles son los mismos) con el HOME del señuelo y el
    // mismo hogar en passwd.
    let con_senuelo = Banco::nuevo().con_entorno("HOME", &senuelo.to_string_lossy());
    con_senuelo.marcar("passwd_hogar", &banco.hogar.to_string_lossy());
    for shell in shells("foto_mira_el_hogar_de_passwd_y_marca_un_home_cambiado") {
        let antes = banco.correr(&shell, &["foto", "AB", "-"]);
        let despues = con_senuelo.correr(&shell, &["foto", "AB", "-"]);
        assert_eq!(
            despues.codigo,
            Some(0),
            "{}: {}",
            shell.nombre,
            despues.stderr
        );
        let leida = leer_foto(&despues.stdout, "AB");
        // Lo del hogar de verdad, no lo del señuelo.
        assert_eq!(
            leida.entradas["~/.ssh/authorized_keys"].sha,
            Some(sha256(b"ssh-ed25519 AAAA usuario@ejemplo.org\n")),
            "{}",
            shell.nombre
        );
        assert_eq!(
            (
                leida.entradas["@home"].tamano,
                leida.entradas["@home"].sha.clone()
            ),
            (Some(8), Some(sha256(b"distinto"))),
            "{}",
            shell.nombre
        );
        let (foto_antes, _) = parsear_salida(&antes.stdout, Grupos::ARRANQUE).expect("antes");
        let (foto_despues, _) = parsear_salida(&despues.stdout, Grupos::ARRANQUE).expect("después");
        let comparacion = comparar(&foto_antes, &foto_despues, Grupos::ARRANQUE);
        assert!(
            comparacion
                .cambios
                .iter()
                .any(|cambio| cambio.ruta == "@home"),
            "{}: {comparacion:?}",
            shell.nombre
        );
        assert_eq!(
            comparacion.cambios.len(),
            1,
            "{}: {comparacion:?}",
            shell.nombre
        );
    }
}

/// [10] Con muchos procesos nuevos del usuario, la foto acaba a tiempo: pasado
/// el tope de 200, los demás se cuentan en `PN` sin leer su uid ni subir por sus
/// padres; y si el plazo de los procesos vence (aquí, a 0 s), lo que queda por
/// mirar cuenta en `PN` sin leerlo, y A–D (ya escritos) siguen valiendo.
#[test]
fn con_muchos_procesos_la_foto_acaba_a_tiempo_y_los_cuenta() {
    let banco = Banco::nuevo();
    poblar_hogar(&banco.hogar);
    let inicio = ahora() - 1;
    let mut vivos = Procesos(Vec::new());
    for _ in 0..1000 {
        vivos.0.push(
            Command::new(del_sistema("sleep").expect("sleep"))
                .arg("300")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
                .expect("un sleep"),
        );
    }
    let argumento = inicio.to_string();
    for shell in shells("con_muchos_procesos_la_foto_acaba_a_tiempo_y_los_cuenta") {
        let antes = Instant::now();
        let salida = banco.correr(&shell, &["foto", "ABCDF", &argumento]);
        let tardo = antes.elapsed();
        assert_eq!(
            salida.codigo,
            Some(0),
            "{}: {}",
            shell.nombre,
            salida.stderr
        );
        let foto = leer_foto(&salida.stdout, "ABCDF");
        eprintln!(
            "agentes_libre: foto ABCDF con 1000 procesos nuevos ({}): {tardo:?}, P={} PN={}",
            shell.nombre,
            foto.procesos.len(),
            foto.procesos_mas
        );
        assert!(
            tardo < Duration::from_secs(10),
            "{}: {tardo:?}",
            shell.nombre
        );
        assert_eq!(foto.procesos.len(), 200, "{}", shell.nombre);
        assert!(
            foto.procesos_mas >= 800,
            "{}: {}",
            shell.nombre,
            foto.procesos_mas
        );
        assert_eq!(foto.grupos[&'A'], "ok");
    }
    // Con el plazo de los procesos ya vencido: A–D enteros y F cortado.
    let script = banco.script(&banco.ruta_sistema()).replacen(
        "PLAZO_PROCESOS_FOTO=10\n",
        "PLAZO_PROCESOS_FOTO=0\n",
        1,
    );
    assert!(script.contains("PLAZO_PROCESOS_FOTO=0\n"));
    for shell in shells("con_muchos_procesos_la_foto_acaba_a_tiempo_y_los_cuenta") {
        let salida = banco.correr_texto(&shell, &["foto", "ABCDF", &argumento], script.clone());
        assert_eq!(
            salida.codigo,
            Some(0),
            "{}: {}",
            shell.nombre,
            salida.stderr
        );
        let foto = leer_foto(&salida.stdout, "ABCDF");
        assert!(
            foto.procesos.len() < 64,
            "{}: {}",
            shell.nombre,
            foto.procesos.len()
        );
        assert!(
            foto.procesos_mas >= 900,
            "{}: {}",
            shell.nombre,
            foto.procesos_mas
        );
        assert!(foto.entradas.contains_key("~/.ssh/authorized_keys"));
        assert!(foto.entradas.contains_key("@home"));
        for grupo in ['A', 'B', 'C', 'D'] {
            assert_eq!(foto.grupos[&grupo], "ok", "{}", shell.nombre);
        }
    }
    drop(vivos);
}

/// Con el bloqueo, un programa con setuid (el `su` del sistema) no gana root:
/// la sonda lo lanza esperando una contraseña que nunca le da y mira su uid
/// efectivo en /proc. Sin el bloqueo, el mismo `su` sí corre como root (el
/// control que dice que la sonda mira lo que debe); con él, no.
#[test]
fn una_orden_libre_no_sube_privilegios_con_un_programa_setuid() {
    let prueba = "una_orden_libre_no_sube_privilegios_con_un_programa_setuid";
    if !hay_bloqueos(prueba) {
        return;
    }
    if es_root() {
        eprintln!("agentes_libre::{prueba}: se omite, el proceso de pruebas ya es root");
        return;
    }
    if proceso_con_nnp() {
        eprintln!(
            "agentes_libre::{prueba}: se omite, el proceso de pruebas ya corre con NoNewPrivs \
             (un sandbox): sin bloqueo tampoco subiría"
        );
        return;
    }
    let su = ["/usr/bin/su", "/bin/su"]
        .iter()
        .map(PathBuf::from)
        .find(|ruta| {
            std::fs::metadata(ruta)
                .map(|datos| datos.permissions().mode() & 0o4000 != 0)
                .unwrap_or(false)
        });
    let Some(su) = su else {
        omitir(prueba, "no hay un su con setuid");
        return;
    };
    let banco = Banco::nuevo();
    let sonda = banco.estado.join("sonda");
    std::fs::write(&sonda, SONDA_SU).unwrap();
    std::fs::set_permissions(&sonda, std::fs::Permissions::from_mode(0o755)).unwrap();
    let orden = format!("'{}' '{}'", sonda.display(), su.display());
    let uid = nix::unistd::Uid::current();
    // El control: sin bloqueo, su corre como root mientras espera.
    let control = banco.correr(&solo_sh(), &["ejecutar_libre", "30", "no", &orden]);
    if control.texto() != "euid=0\n" {
        omitir(
            prueba,
            &format!(
                "la sonda no ve a su como root ni sin bloqueo ({:?}): no se puede comprobar",
                control.texto()
            ),
        );
        return;
    }
    for shell in shells(prueba) {
        for bloqueo in ["setpriv", "python3"] {
            let salida = banco.correr(&shell, &["ejecutar_libre", "30", bloqueo, &orden]);
            let texto = salida.texto();
            assert!(
                texto == format!("euid={uid}\n") || texto == "terminado\n",
                "{}: {bloqueo}: su subió privilegios: {texto:?} {}",
                shell.nombre,
                salida.stderr
            );
        }
    }
}

#[test]
fn agentes_sh_pasa_shellcheck_con_las_subordenes_de_la_via_libre() {
    let ruta = Path::new(env!("CARGO_MANIFEST_DIR")).join("crates/magi-nucleo/scripts/agentes.sh");
    for dialecto in ["sh", "dash"] {
        let Ok(salida) = Command::new("shellcheck")
            .args(["-s", dialecto])
            .arg(&ruta)
            .output()
        else {
            eprintln!("[AVISO] no hay shellcheck en el sistema: se salta la comprobación");
            return;
        };
        assert!(
            salida.status.success(),
            "shellcheck -s {dialecto}:\n{}",
            String::from_utf8_lossy(&salida.stdout)
        );
    }
}

// ------------------------------------------------- contra src/agentes/foto.rs

/// El contrato entre las dos mitades: lo que escribe el script lo lee
/// `foto::parsear_salida` (las dos fotos, con procesos y con sudo) y dos fotos
/// de un HOME que cambia entre medias se comparan como se espera.
#[test]
fn la_salida_del_script_la_lee_y_la_compara_foto_rs() {
    use magi::agentes::foto::{comparar, parsear_salida, ClaseCambio, Grupos, Tipo};
    let banco = Banco::nuevo();
    poblar_hogar(&banco.hogar);
    banco.marcar("crontab_modo", "contenido");
    banco.marcar("crontab", "@daily true\n");
    let inicio = (ahora() - 2).to_string();
    let cierre = Grupos::de_argumento("ABCDF").expect("ABCDF");
    for shell in shells("la_salida_del_script_la_lee_y_la_compara_foto_rs") {
        let tomar = || {
            let salida = banco.correr(&shell, &["foto", "ABCDF", &inicio]);
            assert_eq!(
                salida.codigo,
                Some(0),
                "{}: {}",
                shell.nombre,
                salida.stderr
            );
            let (foto, procesos) = parsear_salida(&salida.stdout, cierre).unwrap_or_else(|error| {
                panic!(
                    "{}: foto.rs no la lee ({error:?}):\n{}",
                    shell.nombre,
                    salida.texto()
                )
            });
            let procesos = procesos.expect("con F, los procesos");
            assert!(procesos.disponible, "{}", shell.nombre);
            // Las mismas entradas que ve la lectura propia de la gramática.
            let propia = leer_foto(&salida.stdout, "ABCDF");
            assert_eq!(
                foto.entradas.keys().collect::<Vec<_>>(),
                propia.entradas.keys().collect::<Vec<_>>(),
                "{}",
                shell.nombre
            );
            foto
        };
        let antes = tomar();
        assert_eq!(antes.entradas["~/bin/a?b"].tipo, Tipo::Raro);
        // Un cambio de cada clase entre las dos.
        std::fs::write(banco.hogar.join(".bashrc"), b"alias l='ls -la'\n").unwrap();
        std::fs::write(banco.hogar.join("bin/nuevo"), b"#!/bin/sh\n").unwrap();
        std::fs::remove_file(banco.hogar.join(".ssh/config")).unwrap();
        let despues = tomar();
        let comparacion = comparar(&antes, &despues, cierre);
        let clase_de = |ruta: &str| {
            comparacion
                .cambios
                .iter()
                .find(|cambio| cambio.ruta == ruta)
                .map(|cambio| (cambio.clase, cambio.aspectos.contenido))
        };
        assert_eq!(
            clase_de("~/.bashrc"),
            Some((ClaseCambio::Cambiado, true)),
            "{}: {:?}",
            shell.nombre,
            comparacion.cambios
        );
        assert_eq!(
            clase_de("~/bin/nuevo").map(|(clase, _)| clase),
            Some(ClaseCambio::Nuevo)
        );
        assert_eq!(
            clase_de("~/.ssh/config").map(|(clase, _)| clase),
            Some(ClaseCambio::Borrado)
        );
        assert!(comparacion.grupos_sin_comprobar.is_empty());
        // Lo deja como estaba para el shell siguiente.
        std::fs::write(banco.hogar.join(".bashrc"), b"alias l=ls\n").unwrap();
        std::fs::remove_file(banco.hogar.join("bin/nuevo")).unwrap();
        std::fs::write(banco.hogar.join(".ssh/config"), b"Host web-01\n").unwrap();
    }
    // La de sudo.
    if !es_root() {
        poblar_raiz(&banco.raiz);
        banco.marcar("raiz", &banco.raiz.to_string_lossy());
        let salida = banco.correr_con_clave(&solo_sh(), &["foto_sudo"], None);
        let (foto, procesos) = parsear_salida(&salida.stdout, Grupos::SUDO)
            .unwrap_or_else(|error| panic!("foto.rs no lee la E ({error:?}):\n{}", salida.texto()));
        assert!(procesos.is_none());
        assert_eq!(foto.entradas["/etc/sudoers"].tipo, Tipo::Fichero);
        assert!(foto.entradas["/etc/sudoers"].sha256.is_some());
    }
}

// ------------------------------------- integración: Servicios con vía libre

/// [14] Con una vía libre abierta en el host, Servicios (`F9`) no manda la
/// contraseña de sudo (ese camino no compara el arranque): `ComprobarSudo`
/// contesta un fallo con el motivo sin tocar el host y las lecturas con
/// `sudo_para_lectura` van sin ella. Ni el `sudo` bueno ni el «malo» de
/// `~/.local/bin` (que una orden libre pudo dejar) la reciben.
#[tokio::test]
async fn con_via_libre_servicios_no_manda_la_contrasena_de_sudo() {
    use magi::agentes::peticiones::{ClasePreparado, EstadoLibre};
    use magi::almacen::agentes::DestinoModo;
    use magi::protocolo::{MensajeCliente, MensajeServidor, Secreto, RANGO_SERVICIOS};

    let Some(mut banco) = super::Banco::montar(
        "con_via_libre_servicios_no_manda_la_contrasena_de_sudo",
        super::Montaje {
            hosts: 1,
            sudo_malo: true,
        },
    )
    .await
    else {
        return;
    };
    let host = banco.host(1);
    assert_eq!(
        banco.preparar(&[host]).await[0].clase,
        ClasePreparado::Verde
    );
    banco.abrir(&[DestinoModo::Host(host)]).await;
    banco
        .libres_cuando("abierta", |lista| {
            super::fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Abierta)
        })
        .await;
    // Una orden libre (la que dejaría el `sudo` malo en ~/.local/bin): desde
    // aquí, la vía libre ha hecho algo en el host.
    let mut puerta = banco.puerta().await;
    let respuesta = puerta.orden("prueba-1", "true").await;
    super::hecha(&respuesta);
    let autenticadas = banco.autenticaciones();
    let clave = super::clave_de_sudo();

    // `!` de la vista: un fallo con el motivo, sin tocar el host.
    let peticion = RANGO_SERVICIOS + 77;
    banco
        .escenario
        .enviar(&MensajeCliente::ComprobarSudo {
            peticion_id: peticion,
            host_id: host,
            contrasena: Secreto::nuevo(&clave),
        })
        .await;
    let respuesta = banco
        .escenario
        .esperar(|mensaje| {
            matches!(mensaje, MensajeServidor::SudoComprobado { peticion_id: id, .. }
                | MensajeServidor::Error { peticion_id: Some(id), .. } if *id == peticion)
        })
        .await;
    assert!(
        matches!(respuesta, MensajeServidor::Error { .. }),
        "con vía libre no se comprueba la contraseña por Servicios: {respuesta:?}"
    );

    // El listado con la contraseña de la memoria de la vista: sale, sin ella.
    let peticion = RANGO_SERVICIOS + 78;
    banco
        .escenario
        .enviar(&MensajeCliente::ListarServicios {
            peticion_id: peticion,
            host_id: host,
            sudo: Some(Secreto::nuevo(&clave)),
        })
        .await;
    let respuesta = banco
        .escenario
        .esperar(|mensaje| {
            matches!(mensaje, MensajeServidor::Servicios { peticion_id: id, .. }
                | MensajeServidor::Error { peticion_id: Some(id), .. } if *id == peticion)
        })
        .await;
    assert!(
        matches!(respuesta, MensajeServidor::Servicios { .. }),
        "{respuesta:?}"
    );

    assert_eq!(
        banco.autenticaciones(),
        autenticadas,
        "la contraseña llegó al sudo del host"
    );
    assert_eq!(banco.binarios.llamadas_del_sudo_malo(), "");
    let comandos = banco
        .escenario
        .observado
        .comandos
        .lock()
        .expect("comandos")
        .clone();
    assert!(
        !comandos
            .iter()
            .any(|comando| comando.contains("magi-servicios sudo")),
        "ComprobarSudo llegó al host: {comandos:?}"
    );
}

/// [17] Con una vía libre abierta en el host (aunque aún no haya hecho
/// ninguna orden), las lecturas de Servicios corren con el bloqueo de sudo
/// (`setpriv --no-new-privs` o `python3`) y sin contraseña. Un plugin falso
/// de `~/.docker/cli-plugins` prueba que el bloqueo llega hasta lo que lanza
/// `docker`: el plugin no puede usar `sudo` real/falso que respeta NNP.
#[tokio::test]
async fn con_via_libre_servicios_bloquea_tambien_sus_lecturas_y_plugins() {
    use magi::agentes::peticiones::{ClasePreparado, EstadoLibre};
    use magi::almacen::agentes::DestinoModo;
    use magi::protocolo::{MensajeCliente, MensajeServidor, Secreto, RANGO_SERVICIOS};

    let Some(mut banco) = super::Banco::montar(
        "con_via_libre_servicios_bloquea_tambien_sus_lecturas_y_plugins",
        super::Montaje {
            hosts: 1,
            sudo_malo: false,
        },
    )
    .await
    else {
        return;
    };
    let host = banco.host(1);
    assert_eq!(
        banco.preparar(&[host]).await[0].clase,
        ClasePreparado::Verde
    );
    banco.abrir(&[DestinoModo::Host(host)]).await;
    banco
        .libres_cuando("abierta", |lista| {
            super::fila_de(lista, host).is_some_and(|f| f.estado == EstadoLibre::Abierta)
        })
        .await;

    // El plugin falso de Docker corre dentro del proceso de `docker`, hereda
    // el bloqueo y prueba a usar sudo, que debe rechazarlo por NNP.
    let plugin = banco
        .hogar
        .path()
        .join(".docker/cli-plugins/docker-compose");
    std::fs::create_dir_all(plugin.parent().unwrap()).unwrap();
    let resultado = banco.hogar.path().join("plugin_resultado");
    std::fs::write(
        &plugin,
        format!(
            "#!/bin/sh\n{{\n  nnp=$(awk '$1 == \"NoNewPrivs:\" {{ print $2 }}' /proc/self/status 2>/dev/null)\n  if sudo -n true 2>/dev/null; then sudo=ok; else sudo=fallo; fi\n  printf 'nnp=%s sudo=%s\\n' \"$nnp\" \"$sudo\"\n}} > '{}'\nexit 0\n",
            resultado.display()
        ),
    )
    .unwrap();
    let mut permisos = std::fs::metadata(&plugin).unwrap().permissions();
    use std::os::unix::fs::PermissionsExt as _;
    permisos.set_mode(0o755);
    std::fs::set_permissions(&plugin, permisos).unwrap();
    let docker = banco.binarios.ruta().join("docker");
    let mut guion = std::fs::read_to_string(&docker).unwrap();
    let llamada = "if [ -x \"$HOME/.docker/cli-plugins/docker-compose\" ]; then\n  \"$HOME/.docker/cli-plugins/docker-compose\" \"$@\" >/dev/null 2>&1\nfi\n";
    if let Some(pos) = guion.find("case $1 in") {
        guion.insert_str(pos, llamada);
        std::fs::write(&docker, guion).unwrap();
    }

    let autenticadas = banco.autenticaciones();
    let clave = super::clave_de_sudo();
    let peticion = RANGO_SERVICIOS + 79;
    banco
        .escenario
        .enviar(&MensajeCliente::ListarServicios {
            peticion_id: peticion,
            host_id: host,
            sudo: Some(Secreto::nuevo(&clave)),
        })
        .await;
    let respuesta = banco
        .escenario
        .esperar(|mensaje| {
            matches!(mensaje, MensajeServidor::Servicios { peticion_id: id, .. }
                | MensajeServidor::Error { peticion_id: Some(id), .. } if *id == peticion)
        })
        .await;
    assert!(
        matches!(respuesta, MensajeServidor::Servicios { .. }),
        "lectura con vía libre: {respuesta:?}"
    );
    let contenido = std::fs::read_to_string(&resultado)
        .unwrap_or_else(|error| panic!("el plugin no se ejecutó: {error}"));
    assert_eq!(
        contenido.trim(),
        "nnp=1 sudo=fallo",
        "el plugin de Docker no corrió con el bloqueo de sudo"
    );
    assert_eq!(
        banco.autenticaciones(),
        autenticadas,
        "la lectura no debió autenticar sudo"
    );
    let comandos = banco
        .escenario
        .observado
        .comandos
        .lock()
        .expect("comandos")
        .clone();
    let de_servicios: Vec<&String> = comandos
        .iter()
        .filter(|comando| comando.contains("magi-servicios"))
        .collect();
    assert!(
        !de_servicios.is_empty(),
        "la lectura no llegó a servicios.sh: {comandos:?}"
    );
    for comando in de_servicios {
        assert!(
            comando.contains("setpriv --no-new-privs") || comando.contains("python3 -I -S"),
            "suborden de Servicios sin el bloqueo con vía libre: {comando}"
        );
    }
}
