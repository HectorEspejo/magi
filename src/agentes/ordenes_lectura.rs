//! Órdenes de lectura: lo único que `ejecutar` deja correr sin aprobación en
//! el modo *mirar* (informe de la Fase 18, §7.3, y de la Fase 18b, §7.1).
//!
//! Una orden de `ejecutar` es **de lectura** si cumple las tres reglas del
//! informe; si no, es una orden de shell (en *mirar*, `nivel_insuficiente`; en
//! *con aprobación*, pide aprobación; con vía libre, corre sin preguntar). Ante
//! la duda, no es de lectura: aquí solo se acepta lo que el informe admite
//! expresamente.
//!
//! 1. Texto de 512 caracteres como mucho y 32 palabras separadas por espacios.
//! 2. Solo letras ASCII, cifras y `. _ / = : , + @ % -` (y el espacio como
//!    separador): el shell del host no tiene nada que interpretar. Ni
//!    tabuladores, ni saltos de línea, ni comillas, `~`, `*`, `?`, `$`, `\`,
//!    `;`, `|`, `&`, `<`, `>`, paréntesis, llaves, corchetes, `!`, `#`, acento
//!    grave ni Unicode.
//! 3. La primera palabra es el **nombre exacto** de una orden de la tabla (no
//!    `/bin/ls`, no `Ls`) y el resto cumple la regla de esa orden.
//!
//! La tabla es fija (`TABLA`) y no se configura. Las órdenes que leen el
//! contenido de ficheros (`cat`, `head`, `tail`, `grep`, `less`, `awk`, `sed`,
//! `find`…) no están a propósito: eso va por `leer_fichero`, que comprueba los
//! ficheros sensibles.
//!
//! # Opciones prohibidas
//!
//! Las opciones que el informe prohíbe se rechazan en todas las formas en que
//! el programa real las entendería: agrupadas (`journalctl -fu x`, `ss -tK`,
//! `docker logs -fn 5`), con valor (`--vacuum-size=1M`) y abreviadas
//! (`getopt_long` acepta cualquier prefijo no ambiguo de una opción larga:
//! `--follo`, `--vac=1M`, `--rot`, `--kil`). La regla es deliberadamente
//! generosa al rechazar: una opción larga cuyo nombre sea prefijo de una
//! prohibida (o la empiece) se rechaza aunque fuese ambigua para el programa,
//! y una opción corta se rechaza si su letra aparece en cualquier punto de un
//! grupo (`-tK`), aunque fuese el valor de otra (así `journalctl -oshort-iso`
//! cae por la `i` de `-i`; con el valor aparte, `-o short-iso`, pasa).
//!
//! # De dónde se lee y en qué hosts (cierre de la Fase 18, D504)
//!
//! - `journalctl` no admite las opciones que cambian de dónde se lee el
//!   diario: `-i`/`--file`, `-D`/`--directory`, `--root`, `--image` (y, por
//!   prefijo, `--image-policy`) y `-M`/`--machine`. Con ellas leería cualquier
//!   fichero o árbol que se le diga, o el diario de un contenedor local, no el
//!   del host.
//! - `systemctl` tampoco admite `--root` ni `--image` (ni detrás del verbo
//!   como `--opcion=valor`): leería las unidades de otro árbol.
//! - `ps` nunca con `-E`, en ningún grupo con guion (`-E`, `-eE`, `-Ef`), y
//!   solo en hosts Linux: en macOS y BSD, `-e` o `-E` enseñan el entorno de los
//!   procesos. Esta función no sabe qué host es; [`requiere_linux`] lo dice, y
//!   la puerta la corre con `agentes.sh ejecutar_linux`, que sale con 91 sin
//!   ejecutar nada si `uname -s` no es exactamente `Linux`.
//!
//! # Restricciones propias (más estrictas que el informe)
//!
//! Solo cierran puertas que el informe deja abiertas por descuido; nunca
//! abren nada que el informe no admita. Van anotadas como desviación en el
//! informe de implementación:
//!
//! - Las órdenes «libres» (`df`, `ls`, `free`, `uptime`, `uname`, `nproc`,
//!   `vmstat`, `id` y `whoami`) se han revisado una a una con su `--help`: ni
//!   una sola tiene una opción que lea un fichero o un directorio cualquiera
//!   y lo repita. Una orden que sí la tenga (como `du`, `findmnt`, `lsblk`,
//!   `lscpu` o `ss`) no puede estar entre las libres: una prueba fija ese
//!   conjunto, para que quien añada una la revise antes.
//! - `ps`: además de las opciones BSD con `e`, se rechaza el especificador de
//!   formato `environ` (`ps -eo pid,environ`), que enseña el mismo entorno.
//! - `du --files0-from=FICHERO` y `ss -F FICHERO` / `--filter`: leen un fichero
//!   y lo repiten en sus mensajes de error (verificado: `du: cannot access
//!   'root:…'`), saltándose `leer_fichero`. `du -X` / `--exclude-from` lo lee
//!   como lista de patrones (un oráculo de su existencia y su contenido).
//! - `findmnt -F` / `--tab-file`: lee un fichero cualquiera como si fuese una
//!   tabla de montajes e imprime sus líneas de 3 a 6 campos (verificado: así
//!   salen las de un `authorized_keys`), saltándose `leer_fichero`.
//! - `ss -N` / `--net` cambia de espacio de nombres de red; `lsblk --sysroot`
//!   y `lscpu -s` / `--sysroot` cambian el árbol del que se lee.
//! - `journalctl --cursor-file`: escribe en el fichero que se le diga.
//! - `systemctl`: se admiten solo las opciones de una lista conocida, para
//!   saber siempre cuál es el verbo y cuántas unidades se piden. Antes del verbo
//!   solo caben las de esa lista (`-t`, `--state`, `-n`, `-o`, `-p`, `-P`,
//!   `--failed` y las banderas sin valor); detrás, además, `--opcion=valor` de
//!   cualquier otra salvo las que conectan con otra máquina o cambian el árbol
//!   del que se lee (`--root` e `--image`, D504). No se admiten
//!   `-H`/`--host`, `-M`/`--machine` ni `-C`/`--capsule` (conectan con otro
//!   gestor), una unidad no puede llevar `/` (`systemctl cat
//!   /ruta/de/un/fichero` lee ficheros) y `show` y `cat` exigen al menos una
//!   unidad (`systemctl --user show -p Environment`, sin unidad, vuelca el
//!   entorno del gestor de la sesión). Sin verbo, `systemctl --failed` lista las
//!   unidades (`list-units`); el nombre solo sigue rechazado.
//! - `docker` y `podman`: lista **blanca** por subcomando (`ps`, `images`,
//!   `inspect`, `version`, `info`, `logs` y `stats`, cada uno con sus opciones).
//!   Las opciones globales (`--cpu-profile=FICHERO`, que crea y trunca un
//!   fichero, `--runtime`, `--conmon`, `--hooks-dir`, `--storage-opt`, `-H`,
//!   `--context`, `--root`…) y las seguidoras (`-f` en `logs`, `-w`) no están
//!   y se rechazan sin más. Una opción con valor consume la palabra siguiente
//!   (o va como `--opcion=valor`) y ese valor no puede empezar por `-`: así
//!   `docker stats --format --no-stream` no cuenta como `--no-stream`.
//!
//! Lo que esta función **no** puede decidir (y debe vigilar quien ejecuta):
//! algunas órdenes admitidas no terminan solas si se les pide (`vmstat 1`,
//! `free -s 1`, `findmnt -p` / `--poll`, `ss -E`), así que toda ejecución lleva
//! su plazo y su tope de salida. (`findmnt -w` es `--timeout`, que sí termina.)

/// Máximo de caracteres de una orden de lectura (regla 1).
pub const MAX_CARACTERES: usize = 512;
/// Máximo de palabras, separadas por espacios, de una orden de lectura.
pub const MAX_PALABRAS: usize = 32;
/// Signos permitidos además de letras ASCII, cifras y el espacio (regla 2).
const SIGNOS_PERMITIDOS: &[u8] = b"._/=:,+@%-";

/// Opciones que una orden de lectura no admite.
struct Prohibidas {
    /// Letras de opciones cortas (`-f`): se buscan en cualquier punto de un
    /// grupo (`-tfn`).
    cortas: &'static [char],
    /// Nombres de opciones largas (sin `--`): se rechaza todo nombre que sea
    /// prefijo de uno de estos o que lo empiece.
    largas: &'static [&'static str],
    /// Nombres completos de opciones largas inocuas que serían prefijo de una
    /// prohibida (`--cursor` frente a `--cursor-file`): el nombre exacto
    /// gana al prefijo, como en `getopt_long`.
    seguras: &'static [&'static str],
}

impl Prohibidas {
    /// `true` si la palabra es una opción prohibida, en cualquier forma.
    fn rechaza(&self, palabra: &str) -> bool {
        if let Some(larga) = palabra.strip_prefix("--") {
            // «--» solo marca el final de las opciones.
            if larga.is_empty() {
                return false;
            }
            let nombre = larga.split('=').next().unwrap_or("");
            if nombre.is_empty() {
                // «--=valor»: no es nada que el programa entienda.
                return true;
            }
            if self.seguras.contains(&nombre) {
                return false;
            }
            return self
                .largas
                .iter()
                .any(|prohibida| prohibida.starts_with(nombre) || nombre.starts_with(*prohibida));
        }
        match palabra.strip_prefix('-') {
            Some(grupo) => grupo.chars().any(|letra| self.cortas.contains(&letra)),
            None => false,
        }
    }

    /// `true` si ninguna palabra es una opción prohibida.
    fn admite(&self, palabras: &[&str]) -> bool {
        !palabras.iter().any(|palabra| self.rechaza(palabra))
    }
}

/// `du`: `--files0-from` lee un fichero y repite su contenido en los errores;
/// `-X` / `--exclude-from` lee un fichero como lista de patrones. `--exclude`
/// (un patrón en la línea de órdenes) es inocuo y gana al prefijo de la
/// prohibida.
const DU: Prohibidas = Prohibidas {
    cortas: &['X'],
    largas: &["files0-from", "exclude-from"],
    seguras: &["exclude"],
};

/// `findmnt`: `-F` / `--tab-file` lee un fichero cualquiera como tabla de
/// montajes e imprime sus líneas.
const FINDMNT: Prohibidas = Prohibidas {
    cortas: &['F'],
    largas: &["tab-file"],
    seguras: &[],
};

/// `lsblk`: `--sysroot` cambia el árbol del que lee.
const LSBLK: Prohibidas = Prohibidas {
    cortas: &[],
    largas: &["sysroot"],
    seguras: &[],
};

/// `lscpu`: `-s` / `--sysroot` cambia el árbol del que lee.
const LSCPU: Prohibidas = Prohibidas {
    cortas: &['s'],
    largas: &["sysroot"],
    seguras: &[],
};

/// `ss`: `-K`/`--kill` cierra sockets, `-D`/`--diag` vuelca a un fichero,
/// `-F`/`--filter` lee un fichero y repite su contenido en los errores y
/// `-N`/`--net` cambia de espacio de nombres de red.
const SS: Prohibidas = Prohibidas {
    cortas: &['K', 'D', 'F', 'N'],
    largas: &["kill", "diag", "filter", "net"],
    seguras: &[],
};

/// `journalctl`: seguimiento continuo y todo lo que escribe o cambia el
/// diario (§7.3), más `--cursor-file`, que escribe en un fichero. Desde el
/// cierre (D504), tampoco lo que cambia de dónde se lee: `-i`/`--file`,
/// `-D`/`--directory`, `--root` e `--image` (`--image-policy` empieza por
/// `image` y cae con ella), ni `-M`/`--machine`, que lee el diario de la raíz
/// de un contenedor local (como `systemctl -M`).
const JOURNALCTL: Prohibidas = Prohibidas {
    cortas: &['f', 'i', 'D', 'M'],
    largas: &[
        "follow",
        "vacuum",
        "vacuum-size",
        "vacuum-time",
        "vacuum-files",
        "rotate",
        "flush",
        "sync",
        "relinquish-var",
        "smart-relinquish-var",
        "setup-keys",
        "update-catalog",
        "new-id128",
        "cursor-file",
        "file",
        "directory",
        "root",
        "image",
        "machine",
    ],
    seguras: &["cursor"],
};

/// `systemctl`: conectar con otra máquina, contenedor o cápsula y, desde el
/// cierre (D504), leer las unidades de otro árbol (`--root`, `--image`). Solo
/// se consulta para las opciones desconocidas que llegan como `--opcion=valor`
/// detrás del verbo; las conocidas van por sus listas, y delante del verbo no
/// cabe ninguna desconocida.
const SYSTEMCTL: Prohibidas = Prohibidas {
    cortas: &['H', 'M', 'C'],
    largas: &["host", "machine", "capsule", "root", "image"],
    seguras: &[],
};

/// Lo que se admite tras el nombre de cada orden.
enum Regla {
    /// Cualquier opción y argumento: la orden no escribe nada ni tiene una
    /// opción que lea un fichero o un directorio cualquiera (revisado con su
    /// `--help`; una prueba fija qué órdenes son libres).
    Libre,
    /// Cualquier opción y argumento salvo las prohibidas.
    SinOpciones(&'static Prohibidas),
    /// Cualquier opción salvo las de estilo BSD con `e` y los grupos con guion
    /// con `E` (entorno). Solo en hosts Linux ([`requiere_linux`]).
    Ps,
    /// Solo `-u`, `-I` y `-R`.
    Fecha,
    /// Ningún argumento.
    SinArgumentos,
    /// `[-br|-j|-4|-6|-s|-d]… objeto [show|list|ls [dev nombre]]`.
    Ip,
    /// Un verbo de lectura, con sus opciones y unidades.
    Systemctl,
    /// `docker` y `podman`: lista blanca de opciones de `ps`, `images`,
    /// `inspect`, `version`, `info`, `logs` (sin seguimiento) y
    /// `stats --no-stream`.
    Contenedor,
}

/// La tabla fija de órdenes de lectura (§7.3). No se configura.
const TABLA: &[(&str, Regla)] = &[
    ("df", Regla::Libre),
    ("du", Regla::SinOpciones(&DU)),
    ("ls", Regla::Libre),
    ("lsblk", Regla::SinOpciones(&LSBLK)),
    ("findmnt", Regla::SinOpciones(&FINDMNT)),
    ("free", Regla::Libre),
    ("uptime", Regla::Libre),
    ("uname", Regla::Libre),
    ("nproc", Regla::Libre),
    ("lscpu", Regla::SinOpciones(&LSCPU)),
    ("vmstat", Regla::Libre),
    ("id", Regla::Libre),
    ("whoami", Regla::Libre),
    ("ps", Regla::Ps),
    ("date", Regla::Fecha),
    ("hostname", Regla::SinArgumentos),
    ("ss", Regla::SinOpciones(&SS)),
    ("ip", Regla::Ip),
    ("systemctl", Regla::Systemctl),
    ("journalctl", Regla::SinOpciones(&JOURNALCTL)),
    ("docker", Regla::Contenedor),
    ("podman", Regla::Contenedor),
];

/// Los nombres de las órdenes de lectura, para enseñárselos al agente.
pub fn nombres_de_ordenes() -> impl Iterator<Item = &'static str> {
    TABLA.iter().map(|(nombre, _)| *nombre)
}

/// ¿Es una orden de lectura que solo vale en un host Linux? Hoy, `ps`: en
/// macOS y BSD `-e` o `-E` enseñan el entorno de los procesos (D504), así que
/// `agentes.sh` la corre con `ejecutar_linux`, que sale con
/// `SALIDA_NO_ES_LINUX` sin ejecutar nada si el host no es Linux.
///
/// Solo es cierto para las órdenes que [`es_orden_de_lectura`] admite: lo que
/// no es de lectura no corre sin aprobación, y lo que la persona aprueba corre
/// tal cual, en cualquier host. Nunca entra en pánico, sea cual sea el texto.
pub fn requiere_linux(orden: &str) -> bool {
    let nombre = orden.split(' ').find(|palabra| !palabra.is_empty());
    let es_ps = TABLA
        .iter()
        .any(|(conocido, regla)| Some(*conocido) == nombre && matches!(regla, Regla::Ps));
    es_ps && es_orden_de_lectura(orden)
}

/// `true` si `texto` es una orden de lectura (§7.3): se puede ejecutar sin
/// aprobación en cualquier modo. Nunca entra en pánico, sea cual sea el
/// texto.
///
/// Los espacios sobrantes (al principio, al final o repetidos) no cuentan
/// como palabras: el shell del host los ignora igual.
pub fn es_orden_de_lectura(texto: &str) -> bool {
    // Regla 1. Como la regla 2 solo admite ASCII, los bytes son caracteres:
    // un texto más largo en bytes o lo es en caracteres o lleva Unicode.
    if texto.len() > MAX_CARACTERES {
        return false;
    }
    // Regla 2.
    if !texto.bytes().all(byte_permitido) {
        return false;
    }
    let palabras: Vec<&str> = texto.split(' ').filter(|p| !p.is_empty()).collect();
    if palabras.len() > MAX_PALABRAS {
        return false;
    }
    // Regla 3.
    let Some((nombre, argumentos)) = palabras.split_first() else {
        return false;
    };
    let Some((_, regla)) = TABLA.iter().find(|(conocido, _)| conocido == nombre) else {
        return false;
    };
    match regla {
        Regla::Libre => true,
        Regla::SinOpciones(prohibidas) => prohibidas.admite(argumentos),
        Regla::Ps => es_ps(argumentos),
        Regla::Fecha => argumentos
            .iter()
            .all(|argumento| matches!(*argumento, "-u" | "-I" | "-R")),
        Regla::SinArgumentos => argumentos.is_empty(),
        Regla::Ip => es_ip(argumentos),
        Regla::Systemctl => es_systemctl(argumentos),
        Regla::Contenedor => es_contenedor(argumentos),
    }
}

fn byte_permitido(byte: u8) -> bool {
    byte == b' ' || byte.is_ascii_alphanumeric() || SIGNOS_PERMITIDOS.contains(&byte)
}

// ---------------------------------------------------------------------------
// ps
// ---------------------------------------------------------------------------

/// Letras de opciones cortas con guion que toman un valor (`-o formato`).
const PS_CORTAS_CON_VALOR: &str = "CGgpqstuUDOo";
/// Letras de opciones BSD (sin guion) que toman un valor (`ps o formato`).
const PS_BSD_CON_VALOR: &str = "pqtUOok";
/// Opciones largas que toman un valor separado (`--sort -rss`).
const PS_LARGAS_CON_VALOR: &[&str] = &[
    "Group",
    "group",
    "pid",
    "ppid",
    "quick-pid",
    "sid",
    "tty",
    "user",
    "User",
    "delimiter",
    "cols",
    "columns",
    "width",
    "rows",
    "lines",
    "sort",
    "format",
];

/// Parte un grupo de opciones cortas: lo que va antes de la primera letra que
/// toma valor y si ese valor es la palabra siguiente (la letra va la última).
/// Lo que sigue a esa letra dentro del grupo es su valor, no más opciones.
fn separar_grupo<'a>(grupo: &'a str, con_valor: &str) -> (&'a str, bool) {
    for (posicion, letra) in grupo.char_indices() {
        if con_valor.contains(letra) {
            let es_la_ultima = posicion + letra.len_utf8() == grupo.len();
            return (&grupo[..posicion], es_la_ultima);
        }
    }
    (grupo, false)
}

/// `ps` admite cualquier opción salvo las de estilo BSD (sin guion) que
/// llevan `e`, que enseñan el entorno de los procesos, y los grupos con guion
/// que llevan `E` en cualquier punto (`-E`, `-eE`, `-Ef`, `-uE`), que lo enseñan
/// en macOS y BSD (D504; además, la orden solo corre en hosts Linux). Se vigila
/// también el formato `environ`, que enseña lo mismo.
fn es_ps(argumentos: &[&str]) -> bool {
    let mut siguiente_es_valor = false;
    for palabra in argumentos {
        if palabra.to_ascii_lowercase().contains("environ") {
            return false;
        }
        // Un grupo con guion y `E`, también donde iría el valor de la opción
        // anterior (`ps -u -E`): ante la duda, no es de lectura.
        if palabra
            .strip_prefix('-')
            .is_some_and(|grupo| !grupo.starts_with('-') && grupo.contains('E'))
        {
            return false;
        }
        if siguiente_es_valor {
            // El valor de la opción anterior (`-u usuario`, `-o pid,etime`).
            siguiente_es_valor = false;
            continue;
        }
        if let Some(larga) = palabra.strip_prefix("--") {
            siguiente_es_valor = !larga.contains('=') && PS_LARGAS_CON_VALOR.contains(&larga);
        } else if let Some(grupo) = palabra.strip_prefix('-') {
            siguiente_es_valor = separar_grupo(grupo, PS_CORTAS_CON_VALOR).1;
        } else {
            // Estilo BSD: cada letra es una opción; `e` enseña el entorno.
            let (opciones, valor_siguiente) = separar_grupo(palabra, PS_BSD_CON_VALOR);
            if opciones.contains('e') {
                return false;
            }
            siguiente_es_valor = valor_siguiente;
        }
    }
    true
}

// ---------------------------------------------------------------------------
// ip
// ---------------------------------------------------------------------------

const IP_OPCIONES: &[&str] = &["-br", "-j", "-4", "-6", "-s", "-d"];
const IP_OBJETOS: &[&str] = &[
    "addr", "a", "address", "link", "l", "route", "r", "neigh", "n", "rule",
];
const IP_ACCIONES: &[&str] = &["show", "list", "ls"];

/// `ip [opciones] objeto [show|list|ls [dev nombre]]`. Sin acción, `ip`
/// lista; `dev` solo existe detrás de una acción.
fn es_ip(argumentos: &[&str]) -> bool {
    let resto: Vec<&str> = argumentos
        .iter()
        .copied()
        .skip_while(|palabra| IP_OPCIONES.contains(palabra))
        .collect();
    match resto.as_slice() {
        [objeto] => IP_OBJETOS.contains(objeto),
        [objeto, accion] => IP_OBJETOS.contains(objeto) && IP_ACCIONES.contains(accion),
        [objeto, accion, "dev", nombre] => {
            IP_OBJETOS.contains(objeto)
                && IP_ACCIONES.contains(accion)
                && !nombre.is_empty()
                && !nombre.starts_with('-')
        }
        _ => false,
    }
}

// ---------------------------------------------------------------------------
// systemctl
// ---------------------------------------------------------------------------

const SYSTEMCTL_VERBOS: &[&str] = &[
    "status",
    "is-active",
    "is-enabled",
    "is-failed",
    "list-units",
    "list-unit-files",
    "list-timers",
    "show",
    "cat",
];

/// Verbos que exigen al menos una unidad. Sin ella, `show` enseña las
/// propiedades del propio gestor (`systemctl --user show -p Environment`
/// vuelca el entorno de la sesión, con lo que tenga exportado) y `cat` solo
/// da un error.
const SYSTEMCTL_VERBOS_CON_UNIDAD: &[&str] = &["show", "cat"];

/// Banderas largas sin valor (las únicas, junto a las cortas de
/// `SYSTEMCTL_CORTAS_SIN_VALOR`, que pueden ir antes del verbo sin que
/// quepa duda de cuál es).
const SYSTEMCTL_BANDERAS: &[&str] = &[
    "no-pager",
    "no-legend",
    "no-ask-password",
    "user",
    "system",
    "full",
    "plain",
    "quiet",
    "all",
    "failed",
    "value",
    "show-types",
    "with-dependencies",
    "global",
];
/// Letras de banderas cortas sin valor: `-l` (`--full`), `-q` y `-a`.
const SYSTEMCTL_CORTAS_SIN_VALOR: &str = "lqa";
/// Opciones largas que toman un valor (`--type service` o `--type=service`).
const SYSTEMCTL_LARGAS_CON_VALOR: &[&str] = &[
    "type",
    "state",
    "property",
    "lines",
    "output",
    "timestamp",
    "legend",
];
/// Letras de opciones cortas que toman un valor: `-t`, `-p`, `-n`, `-o` y
/// `-P`. El valor es el resto del grupo o, si no queda nada, la palabra
/// siguiente (como en `getopt`).
const SYSTEMCTL_CORTAS_CON_VALOR: &str = "tpnoP";

/// El valor de una opción de `systemctl` que va en una palabra aparte: no
/// empieza por `-` (no puede ser otra opción) ni lleva `/` (no es una ruta).
fn valor_de_systemctl(valor: &str) -> bool {
    !valor.starts_with('-') && !valor.contains('/')
}

/// `systemctl [opciones] verbo [unidades…]`, con las opciones de la lista
/// conocida en cualquier sitio (así el verbo es siempre la primera palabra que
/// no es una opción ni el valor de una) y, detrás del verbo, también
/// `--opcion=valor` de cualquier otra, que es autocontenida.
fn es_systemctl(argumentos: &[&str]) -> bool {
    let mut verbo: Option<&str> = None;
    let mut unidades = 0usize;
    let mut palabras = argumentos.iter().copied();
    while let Some(palabra) = palabras.next() {
        if let Some(larga) = palabra.strip_prefix("--") {
            let (nombre, valor) = match larga.split_once('=') {
                Some((nombre, valor)) => (nombre, Some(valor)),
                None => (larga, None),
            };
            if SYSTEMCTL_BANDERAS.contains(&nombre) {
                // Una bandera no admite valor.
                if valor.is_some() {
                    return false;
                }
            } else if SYSTEMCTL_LARGAS_CON_VALOR.contains(&nombre) {
                if valor.is_none() && !palabras.next().is_some_and(valor_de_systemctl) {
                    return false;
                }
            } else if verbo.is_none() || valor.is_none() || SYSTEMCTL.rechaza(palabra) {
                // Una opción desconocida sin `=` podría llevar valor (y
                // ocultar una unidad o el verbo); delante del verbo no se
                // admite ninguna desconocida; `--` tampoco.
                return false;
            }
        } else if let Some(grupo) = palabra.strip_prefix('-') {
            if grupo.is_empty() {
                return false;
            }
            for (posicion, letra) in grupo.char_indices() {
                if SYSTEMCTL_CORTAS_SIN_VALOR.contains(letra) {
                    continue;
                }
                if !SYSTEMCTL_CORTAS_CON_VALOR.contains(letra) {
                    return false;
                }
                let resto = &grupo[posicion + letra.len_utf8()..];
                if resto.is_empty() && !palabras.next().is_some_and(valor_de_systemctl) {
                    return false;
                }
                // Lo que queda del grupo es el valor, no más opciones.
                break;
            }
        } else if verbo.is_none() {
            if !SYSTEMCTL_VERBOS.contains(&palabra) {
                return false;
            }
            verbo = Some(palabra);
        } else {
            // Una unidad no lleva `/`: con una ruta, `systemctl cat` lee el
            // fichero.
            if palabra.contains('/') {
                return false;
            }
            unidades += 1;
        }
    }
    match verbo {
        Some(verbo) => unidades > 0 || !SYSTEMCTL_VERBOS_CON_UNIDAD.contains(&verbo),
        // Sin verbo, `systemctl` lista las unidades (`list-units`): se admite
        // con alguna opción conocida (`--failed`), no el nombre solo.
        None => !argumentos.is_empty(),
    }
}

// ---------------------------------------------------------------------------
// docker y podman
// ---------------------------------------------------------------------------

/// Una opción admitida de un subcomando de `docker` o `podman`.
struct OpcionContenedor {
    /// Letra de la forma corta (`-a`), si la hay.
    corta: Option<char>,
    /// Nombre de la forma larga, sin `--`. Solo se admite exacto: lo que no
    /// esté aquí, por abreviado que sea, se rechaza.
    larga: &'static str,
    /// `true` si toma un valor: la palabra siguiente o `--larga=valor`.
    toma_valor: bool,
}

const fn bandera(corta: Option<char>, larga: &'static str) -> OpcionContenedor {
    OpcionContenedor {
        corta,
        larga,
        toma_valor: false,
    }
}

const fn con_valor(corta: Option<char>, larga: &'static str) -> OpcionContenedor {
    OpcionContenedor {
        corta,
        larga,
        toma_valor: true,
    }
}

/// Un subcomando de lectura de `docker` o `podman` y lo único que admite.
struct OrdenContenedor {
    nombre: &'static str,
    /// La lista blanca de opciones. Las globales de `podman`
    /// (`--cpu-profile=FICHERO`, que crea y trunca un fichero, `--runtime`,
    /// `--conmon`, `--hooks-dir`…) no están en ninguna.
    opciones: &'static [OpcionContenedor],
    /// Admite nombres, ids o imágenes como argumentos (sin `-` inicial).
    posicionales: bool,
    /// Bandera larga sin valor que debe aparecer como opción propia.
    exigida: Option<&'static str>,
}

const ORDENES_CONTENEDOR: &[OrdenContenedor] = &[
    OrdenContenedor {
        nombre: "ps",
        opciones: &[
            bandera(Some('a'), "all"),
            bandera(Some('q'), "quiet"),
            con_valor(Some('n'), "last"),
            bandera(Some('l'), "latest"),
            bandera(Some('s'), "size"),
            bandera(None, "no-trunc"),
            con_valor(None, "format"),
            con_valor(Some('f'), "filter"),
        ],
        posicionales: false,
        exigida: None,
    },
    OrdenContenedor {
        nombre: "images",
        opciones: &[
            bandera(Some('a'), "all"),
            bandera(Some('q'), "quiet"),
            bandera(None, "no-trunc"),
            bandera(None, "digests"),
            con_valor(None, "format"),
            con_valor(Some('f'), "filter"),
        ],
        posicionales: true,
        exigida: None,
    },
    OrdenContenedor {
        nombre: "inspect",
        opciones: &[
            con_valor(Some('f'), "format"),
            bandera(Some('s'), "size"),
            con_valor(None, "type"),
        ],
        posicionales: true,
        exigida: None,
    },
    OrdenContenedor {
        nombre: "version",
        opciones: &[con_valor(Some('f'), "format")],
        posicionales: false,
        exigida: None,
    },
    OrdenContenedor {
        nombre: "info",
        opciones: &[con_valor(Some('f'), "format")],
        posicionales: false,
        exigida: None,
    },
    // Sin `-f` ni `--follow`: nada de seguimiento continuo.
    OrdenContenedor {
        nombre: "logs",
        opciones: &[
            con_valor(Some('n'), "tail"),
            bandera(Some('t'), "timestamps"),
            con_valor(None, "since"),
            con_valor(None, "until"),
            bandera(None, "details"),
        ],
        posicionales: true,
        exigida: None,
    },
    // Sin `--no-stream` seguiría en continuo.
    OrdenContenedor {
        nombre: "stats",
        opciones: &[
            bandera(Some('a'), "all"),
            bandera(None, "no-trunc"),
            con_valor(None, "format"),
            bandera(None, "no-stream"),
        ],
        posicionales: true,
        exigida: Some("no-stream"),
    },
];

impl OrdenContenedor {
    /// `true` si todo lo que sigue al nombre del subcomando es una opción de
    /// su lista blanca (con su valor), un argumento posicional (si lo admite)
    /// y aparece la opción exigida.
    ///
    /// Una opción corta con valor solo se admite al final de su grupo
    /// (`-tn 50`, no `-n50` ni `-nf`) y su valor es siempre la palabra
    /// siguiente. Un valor que empiece por `-` se rechaza: podría ser otra
    /// opción, y `--format --no-stream` no es `--no-stream`.
    fn admite(&self, argumentos: &[&str]) -> bool {
        let mut exigida_vista = self.exigida.is_none();
        let mut palabras = argumentos.iter().copied();
        while let Some(palabra) = palabras.next() {
            if let Some(larga) = palabra.strip_prefix("--") {
                let (nombre, valor) = match larga.split_once('=') {
                    Some((nombre, valor)) => (nombre, Some(valor)),
                    None => (larga, None),
                };
                // «--» solo y «--=valor» no coinciden con ninguna opción.
                let Some(opcion) = self.opciones.iter().find(|opcion| opcion.larga == nombre)
                else {
                    return false;
                };
                if opcion.toma_valor {
                    let Some(valor) = valor.or_else(|| palabras.next()) else {
                        return false;
                    };
                    if valor.starts_with('-') {
                        return false;
                    }
                } else {
                    // Una bandera no admite `=valor` (`--no-stream=false`).
                    if valor.is_some() {
                        return false;
                    }
                    if self.exigida == Some(nombre) {
                        exigida_vista = true;
                    }
                }
            } else if let Some(grupo) = palabra.strip_prefix('-') {
                let letras: Vec<char> = grupo.chars().collect();
                if letras.is_empty() {
                    return false;
                }
                for (indice, letra) in letras.iter().enumerate() {
                    let Some(opcion) = self
                        .opciones
                        .iter()
                        .find(|opcion| opcion.corta == Some(*letra))
                    else {
                        return false;
                    };
                    if opcion.toma_valor {
                        if indice + 1 != letras.len() {
                            return false;
                        }
                        match palabras.next() {
                            Some(valor) if !valor.starts_with('-') => {}
                            _ => return false,
                        }
                    }
                }
            } else if !self.posicionales {
                return false;
            }
        }
        exigida_vista
    }
}

/// `docker` y `podman`: el subcomando va justo después del nombre y es uno de
/// la tabla; el resto, solo lo que su lista blanca admite.
fn es_contenedor(argumentos: &[&str]) -> bool {
    let Some((orden, resto)) = argumentos.split_first() else {
        return false;
    };
    ORDENES_CONTENEDOR
        .iter()
        .find(|conocida| conocida.nombre == *orden)
        .is_some_and(|conocida| conocida.admite(resto))
}

#[cfg(test)]
mod pruebas {
    use super::*;

    fn si(orden: &str) {
        assert!(
            es_orden_de_lectura(orden),
            "debería ser de lectura: {orden:?}"
        );
    }

    fn no(orden: &str) {
        assert!(
            !es_orden_de_lectura(orden),
            "no debería ser de lectura: {orden:?}"
        );
    }

    fn todas_si(ordenes: &[&str]) {
        for orden in ordenes {
            si(orden);
        }
    }

    fn todas_no(ordenes: &[&str]) {
        for orden in ordenes {
            no(orden);
        }
    }

    // ----- La tabla -----

    /// Un ejemplo aceptado de cada orden de la tabla.
    const EJEMPLOS: &[&str] = &[
        "df -h",
        "du -sh /var/log",
        "ls -la /etc",
        "lsblk",
        "findmnt",
        "free -m",
        "uptime",
        "uname -a",
        "nproc",
        "lscpu",
        "vmstat",
        "id",
        "whoami",
        "ps aux",
        "date",
        "hostname",
        "ss -tlnp",
        "ip -br a",
        "systemctl status nginx",
        "journalctl -u nginx -n 50",
        "docker ps",
        "podman ps -a",
    ];

    #[test]
    fn cada_orden_de_la_tabla_tiene_su_ejemplo_aceptado() {
        let nombres: Vec<&str> = nombres_de_ordenes().collect();
        assert_eq!(nombres.len(), 22);
        for nombre in &nombres {
            assert!(
                EJEMPLOS
                    .iter()
                    .any(|ejemplo| ejemplo.split(' ').next() == Some(*nombre)),
                "falta un ejemplo para {nombre}"
            );
        }
        todas_si(EJEMPLOS);
    }

    #[test]
    fn cada_orden_acepta_su_nombre_solo_si_lo_admite() {
        // Las que se pueden dar sin argumentos.
        for nombre in [
            "df", "du", "ls", "lsblk", "findmnt", "free", "uptime", "uname", "nproc", "lscpu",
            "vmstat", "id", "whoami", "ps", "date", "hostname", "ss",
        ] {
            si(nombre);
        }
        // Las que necesitan un objeto, un verbo o una orden.
        todas_no(&["ip", "systemctl", "journalctl --follow", "docker", "podman"]);
        si("journalctl");
    }

    #[test]
    fn las_ordenes_libres_admiten_cualquier_opcion_y_argumento() {
        todas_si(&[
            "df -h /",
            "df -hT --output=source,size,used,avail,pcent,target",
            "du -sh --max-depth=1 /var/log",
            "ls -la --time-style=long-iso /etc/nginx",
            "ls -R /srv/app",
            "ls /home/usuario/.ssh",
            "ls /etc/shadow",
            "lsblk -f",
            "lsblk -o NAME,SIZE,MOUNTPOINT",
            "findmnt -t ext4",
            "free -h",
            "uptime -p",
            "uname -srm",
            "nproc --all",
            "lscpu -e",
            "vmstat -s",
            "id usuario",
            "id -Gn usuario",
            "whoami",
        ]);
    }

    #[test]
    fn el_nombre_es_exacto() {
        todas_no(&[
            "/bin/ls",
            "/usr/bin/df -h",
            "./ls",
            "Ls",
            "LS -la",
            "DF",
            "lsx",
            "ls2",
            "xls",
            "dff",
            "ps2",
            "date2",
            "docke ps",
            "dockerx ps",
            "systemctl2 status x",
            "ls: -la",
            "ls.sh",
            "ls=",
        ]);
    }

    #[test]
    fn las_ordenes_que_leen_contenido_no_estan() {
        todas_no(&[
            "cat /etc/hostname",
            "head -n 5 /var/log/syslog",
            "tail -n 5 /var/log/syslog",
            "tail -f /var/log/syslog",
            "grep error /var/log/syslog",
            "egrep error /var/log/syslog",
            "less /etc/hostname",
            "more /etc/hostname",
            "awk x",
            "sed x",
            "find /etc -name x",
            "xxd /etc/hostname",
            "strings /bin/ls",
            "wc -l /etc/hostname",
            "sort /etc/hostname",
            "cut -d: -f1 /etc/passwd",
            "stat /etc/hostname",
            "file /etc/hostname",
            "tee /tmp/x",
            "echo hola",
            "printf hola",
            "env",
            "printenv",
            "set",
            "export",
        ]);
    }

    #[test]
    fn lo_que_ejecuta_o_cambia_cosas_no_esta() {
        todas_no(&[
            "sudo ls",
            "sudo",
            "sh",
            "bash -c ls",
            "bash",
            "rm -rf /tmp/x",
            "touch /tmp/x",
            "mkdir /tmp/x",
            "mv a b",
            "cp a b",
            "chmod 777 x",
            "kill 1",
            "reboot",
            "shutdown now",
            "curl http://ejemplo.org",
            "wget http://ejemplo.org",
            "ssh usuario@192.0.2.10",
            "scp a b",
            "nc 192.0.2.10 22",
            "ping 192.0.2.10",
            "python3 x",
            "perl x",
            "xargs ls",
            "time ls",
            "nice ls",
            "env ls",
            "watch ls",
            "timeout 1 ls",
            "exec ls",
            "command ls",
            "eval ls",
            "nohup ls",
            "tmux ls",
            "screen -ls",
            "mount",
            "umount /mnt",
            "ifconfig",
            "route",
            "dmesg",
            "last",
            "who",
            "w",
            "top",
            "htop",
        ]);
    }

    // ----- Regla 1: tamaño -----

    #[test]
    fn cadena_vacia_y_solo_espacios_no_son_ordenes() {
        todas_no(&["", " ", "   ", "          "]);
    }

    #[test]
    fn el_limite_de_512_caracteres() {
        let justo = format!("ls {}", "a".repeat(MAX_CARACTERES - 3));
        assert_eq!(justo.len(), 512);
        si(&justo);
        let pasado = format!("ls {}", "a".repeat(MAX_CARACTERES - 2));
        assert_eq!(pasado.len(), 513);
        no(&pasado);
    }

    #[test]
    fn el_limite_de_32_palabras() {
        let justo = format!("ls {}", vec!["a"; MAX_PALABRAS - 1].join(" "));
        assert_eq!(justo.split(' ').count(), 32);
        si(&justo);
        let pasado = format!("ls {}", vec!["a"; MAX_PALABRAS].join(" "));
        assert_eq!(pasado.split(' ').count(), 33);
        no(&pasado);
    }

    #[test]
    fn los_espacios_sobrantes_no_cuentan_como_palabras() {
        si("  ls   -la  ");
        si("ls    /etc");
        // 32 palabras con espacios repetidos: siguen siendo 32.
        let con_huecos = format!("ls   {}   ", vec!["a"; MAX_PALABRAS - 1].join("   "));
        assert!(con_huecos.len() <= MAX_CARACTERES);
        si(&con_huecos);
    }

    #[test]
    fn texto_enorme() {
        no(&"ls ".repeat(1_000_000));
        no(&format!("ls {}", "a".repeat(10_000_000)));
        no(&"a".repeat(MAX_CARACTERES + 1));
        no(&"é".repeat(1_000_000));
        no(&" ".repeat(10_000_000));
    }

    // ----- Regla 2: caracteres -----

    #[test]
    fn cada_byte_ascii_esta_permitido_o_prohibido_como_dice_el_informe() {
        for byte in 0u8..128 {
            let caracter = byte as char;
            if caracter == ' ' {
                // El espacio es el separador, no un carácter de argumento.
                continue;
            }
            let permitido = caracter.is_ascii_alphanumeric() || "._/=:,+@%-".contains(caracter);
            // En medio de un argumento y suelto.
            let en_medio = format!("ls a{caracter}b");
            let suelto = format!("ls {caracter}");
            if permitido {
                si(&en_medio);
                si(&suelto);
            } else {
                no(&en_medio);
                no(&suelto);
            }
        }
    }

    #[test]
    fn cada_caracter_prohibido_del_informe() {
        for prohibido in [
            '\'', '"', '~', '*', '?', '$', '\\', ';', '|', '&', '<', '>', '(', ')', '{', '}', '[',
            ']', '!', '#', '`', '\n', '\r', '\t', '\0', '\u{b}', '\u{c}', '\u{1b}', '\u{7f}',
        ] {
            no(&format!("ls a{prohibido}b"));
            no(&format!("ls {prohibido}"));
            no(&format!("ls{prohibido}"));
            no(&format!("{prohibido}ls"));
        }
    }

    #[test]
    fn intentos_de_escape_del_shell() {
        todas_no(&[
            "ls\trm x",
            "ls\t-la",
            "ls\n",
            "ls\nrm x",
            "ls\r\nrm x",
            "ls $(id)",
            "ls ${HOME}",
            "ls $HOME",
            "ls;id",
            "ls ; id",
            "ls`id`",
            "ls `id`",
            "ls && id",
            "ls || id",
            "ls & id",
            "ls | cat",
            "df -h | cat",
            "ls > /tmp/x",
            "ls >> /tmp/x",
            "ls < /etc/passwd",
            "ls 2>&1",
            "ls (id)",
            "ls {a,b}",
            "ls [a-z]*",
            "ls *",
            "ls ?",
            "ls ~",
            "ls ~/",
            "ls ~usuario",
            "ls 'x'",
            "ls \"x\"",
            "ls \\x",
            "ls !!",
            "ls # comentario",
            "ls -la\0",
            "id; rm -rf /",
            "uname -a\nrm x",
            "hostname\nid",
            "date\t-s",
        ]);
    }

    #[test]
    fn unicode_no_se_admite() {
        todas_no(&[
            "ls /home/usuario/ñandú",
            "ls /tmp/é",
            "ls á",
            "lś",
            "ls \u{ff3c}",
            // Espacios Unicode que un shell no trata como separadores.
            "ls\u{a0}-la",
            "ls\u{2003}-la",
            "ls\u{3000}-la",
            "ls \u{200b}",
            // Letras que parecen ASCII.
            "ls /etc/р\u{430}sswd",
            "\u{ff4c}\u{ff53}",
        ]);
    }

    #[test]
    fn mayusculas_y_signos_permitidos_en_los_argumentos() {
        todas_si(&[
            "ls /var/log/Apache2",
            "ls a.b_c-d=e:f,g+h@i%j",
            "df /dev/sda1",
            "ls /tmp/a@b",
        ]);
    }

    // ----- Regla 3: ps -----

    #[test]
    fn ps_admite_cualquier_opcion_salvo_las_bsd_con_e() {
        todas_si(&[
            "ps",
            "ps aux",
            "ps ax",
            "ps axf",
            "ps auxww",
            "ps -ef",
            "ps -e",
            "ps -eF",
            "ps -ef --forest",
            "ps -eo pid,comm",
            "ps -eo pid,etime,cmd",
            "ps -eo pid,user,%cpu,%mem --sort=-%cpu",
            "ps aux --sort -rss",
            "ps axo pid,etime,comm",
            "ps -u usuario",
            "ps -u deploy",
            "ps -fu deploy",
            "ps -p 1",
            "ps -p 1,2,3 -o pid,etime",
            "ps --pid 1",
            "ps --user deploy",
            "ps -C nginx",
            "ps -C sshd -o pid,etime",
            "ps U deploy",
            "ps p 1",
            "ps 1",
            "ps --no-headers",
            "ps -o pid=",
        ]);
    }

    #[test]
    fn ps_rechaza_las_opciones_bsd_con_e() {
        todas_no(&[
            "ps e",
            "ps ae",
            "ps ex",
            "ps axe",
            "ps auxe",
            "ps aexu",
            "ps eww",
            "ps ewww",
            "ps e -p 1",
            "ps -p 1 e",
            "ps -o pid e",
            "ps -eo pid e",
            "ps -ef e",
            "ps ax e",
            "ps o pid e",
            "ps aux e",
            "ps -ef --forest e",
            "ps --pid 1 e",
            "ps --sort=pid e",
            "ps 1 e",
            "ps -u usuario e",
            "ps -fu usuario ae",
            // El valor de una opción BSD no es el grupo de opciones.
            "ps U deploy e",
            "ps p 1 e",
        ]);
    }

    #[test]
    fn ps_rechaza_el_formato_environ() {
        todas_no(&[
            "ps -eo pid,environ",
            "ps -eo pid,ENVIRON",
            "ps -eo pid,Environ",
            "ps -eo pid,ENVIRONM",
            "ps -o environ",
            "ps o environ",
            "ps axo pid,environ",
            "ps --format=environ",
            "ps --format environ",
            "ps -eo environ=",
            "ps -eo pid,environ:20",
            "ps --sort=environ",
        ]);
    }

    #[test]
    fn ps_rechaza_la_e_mayuscula_en_cualquier_grupo_con_guion() {
        // D504: en macOS y BSD, `-E` enseña el entorno de los procesos.
        todas_no(&[
            "ps -E",
            "ps -eE",
            "ps -Ee",
            "ps -Ef",
            "ps -efE",
            "ps -AE",
            "ps aux -E",
            "ps -E aux",
            "ps -ef -E",
            "ps -A -E",
            "ps -p 1 -E",
            "ps -E -p 1",
            "ps -o pid -E",
            "ps --forest -E",
            "ps -eoE",
            "ps -uE",
            // También donde iría el valor de la opción anterior.
            "ps -u -E",
            "ps -o -E",
            "ps --sort -E",
            "ps p 1 -E",
        ]);
        // La minúscula y la mayúscula sin guion o en un valor aparte siguen como
        // estaban.
        todas_si(&[
            "ps -e",
            "ps -ef",
            "ps -eF",
            "ps -U usuario",
            "ps -u Edgar",
            "ps -C Exim",
            "ps -o pid,ETIME",
            "ps --sort=-etime",
            "ps --sort -etime",
        ]);
    }

    #[test]
    fn requiere_linux_es_cierto_solo_para_las_ordenes_ps_que_se_admiten() {
        todas_si(&["ps", "ps aux", "  ps   -ef  ", "ps -eo pid,etime,cmd"]);
        for orden in ["ps", "ps aux", "  ps   -ef  ", "ps -eo pid,etime,cmd"] {
            assert!(requiere_linux(orden), "{orden:?}");
        }
        // De cada orden de la tabla, solo la de ps.
        for ejemplo in EJEMPLOS {
            assert_eq!(
                requiere_linux(ejemplo),
                ejemplo.split(' ').next() == Some("ps"),
                "{ejemplo:?}"
            );
        }
        // Lo que no es de lectura no corre sin aprobación: no es cosa suya.
        for orden in [
            "ps e",
            "ps -E",
            "ps -eo pid,environ",
            "ps aux; id",
            "ps\taux",
            "/bin/ps aux",
            "PS aux",
            "ps2",
            "docker ps",
            "podman ps -a",
            "ls ps",
            "",
            " ",
        ] {
            assert!(!requiere_linux(orden), "{orden:?}");
        }
        // Nunca entra en pánico.
        let _ = requiere_linux(&"ps ".repeat(1_000_000));
        let _ = requiere_linux(&" ".repeat(10_000_000));
        let _ = requiere_linux("é");
    }

    // ----- Regla 3: date y hostname -----

    #[test]
    fn date_solo_admite_u_i_y_r() {
        todas_si(&[
            "date",
            "date -u",
            "date -I",
            "date -R",
            "date -u -R",
            "date -u -I",
        ]);
        todas_no(&[
            "date -s 2020-01-01",
            "date -s",
            "date --set=2020-01-01",
            "date --set 2020-01-01",
            "date 010112002020",
            "date +%s",
            "date +%Y-%m-%d",
            "date -d yesterday",
            "date --date=yesterday",
            "date -Iseconds",
            "date --iso-8601",
            "date --utc",
            "date -uR",
            "date -u -s 2020-01-01",
            "date -f /etc/passwd",
            "date -r /etc/passwd",
            "date --file=/etc/passwd",
            "date x",
            "date -",
        ]);
    }

    #[test]
    fn hostname_no_admite_argumentos() {
        si("hostname");
        todas_no(&[
            "hostname nuevo",
            "hostname -f",
            "hostname -I",
            "hostname -s",
            "hostname -b nuevo",
            "hostname -F /etc/hostname",
            "hostname --file=/etc/hostname",
            "hostname web-01",
        ]);
    }

    // ----- Regla 3: ss -----

    #[test]
    fn ss_admite_cualquier_opcion_salvo_las_prohibidas() {
        todas_si(&[
            "ss",
            "ss -s",
            "ss -a",
            "ss -tlnp",
            "ss -tulpn",
            "ss -4",
            "ss -6 -t",
            "ss -d",
            "ss --tcp --listening --numeric",
            "ss --dccp",
            "ss -o state established",
            "ss state established",
            "ss -A tcp,udp",
            "ss dst 192.0.2.1",
            "ss -n dport = :22",
            "ss --processes",
            "ss -e",
            "ss -i",
            "ss -m",
        ]);
    }

    #[test]
    fn ss_rechaza_kill_y_diag_en_todas_las_formas() {
        todas_no(&[
            "ss -K",
            "ss --kill",
            "ss -D",
            "ss --diag",
            // Agrupadas.
            "ss -tK",
            "ss -Kt",
            "ss -tuK",
            "ss -tulnpK",
            "ss -tD",
            "ss -Dt",
            "ss -aK",
            // Con valor.
            "ss --kill=1",
            "ss --diag=/tmp/x",
            "ss -D /tmp/x",
            "ss -D/tmp/x",
            // Abreviadas.
            "ss --kil",
            "ss --ki",
            "ss --k",
            "ss --dia",
            "ss --di",
            "ss --d",
            "ss --kil=1",
            // Con otras opciones antes o después.
            "ss -t -K",
            "ss -K -t",
            "ss -t -l --kill",
            "ss state established -K",
            "ss -n --diag=/tmp/x",
            "ss -tln --kil",
        ]);
    }

    #[test]
    fn ss_rechaza_leer_un_fichero_de_filtro() {
        todas_no(&[
            "ss -F /etc/shadow",
            "ss -F/etc/shadow",
            "ss -tF /etc/shadow",
            "ss --filter=/etc/shadow",
            "ss --filter /etc/shadow",
            "ss --filt=/etc/shadow",
            "ss --fi /etc/shadow",
        ]);
    }

    #[test]
    fn ss_rechaza_cambiar_de_espacio_de_nombres() {
        todas_no(&[
            "ss -N x",
            "ss -Nx",
            "ss -tN x",
            "ss -Nt x",
            "ss -tlnN x",
            "ss -a -N x",
            "ss --net=x",
            "ss --net x",
            "ss --ne=x",
            "ss --ne x",
            "ss --n x",
            "ss -t --net=x",
            "ss state established -N x",
        ]);
        // `-n`, `--numeric` y `--no-header` no son `-N`.
        todas_si(&[
            "ss -n",
            "ss -tln",
            "ss --numeric",
            "ss --no-header",
            "ss --no-queues",
            "ss -H",
            "ss -tlnp",
        ]);
    }

    // ----- Regla 3: du, findmnt, lsblk y lscpu -----

    #[test]
    fn du_rechaza_leer_nombres_de_un_fichero() {
        todas_si(&[
            "du",
            "du -sh /var",
            "du -h --max-depth=1 /var/log",
            "du --exclude=x /var",
        ]);
        todas_no(&[
            "du --files0-from=/etc/shadow",
            "du --files0-from /etc/shadow",
            "du --files0=/etc/shadow",
            "du --files0-fr=/etc/shadow",
            "du --f=/etc/shadow",
            "du --files0-from=-",
            "du -sh --files0-from=/etc/shadow",
        ]);
    }

    #[test]
    fn du_rechaza_leer_patrones_de_un_fichero() {
        // `-X` y `--exclude-from` leen un fichero cualquiera como patrones:
        // enseñan si existe y, por lo que excluyen, qué contiene.
        todas_no(&[
            "du -X /etc/shadow",
            "du -X/etc/shadow",
            "du -sX /etc/shadow",
            "du -shX /etc/shadow",
            "du -Xs /etc/shadow",
            "du -s -X /etc/shadow",
            "du /var -X /etc/shadow",
            "du --exclude-from=/etc/shadow /var",
            "du --exclude-from /etc/shadow /var",
            "du --exclude-fro=/etc/shadow",
            "du --exclude-f=/etc/shadow",
            "du --exclude-=/etc/shadow",
            // Ambiguas para `du` (`--exclude` y `--exclude-from`): se rechazan.
            "du --exclud=/etc/shadow",
            "du --exclu=/etc/shadow",
            "du --excl /etc/shadow",
            "du --ex /etc/shadow",
            "du --e /etc/shadow",
            "du --exclude-fromx=/etc/shadow",
        ]);
        // `--exclude=PATRÓN` (el patrón va en la línea de órdenes) y `-x`
        // (un solo sistema de ficheros) son otra cosa.
        todas_si(&[
            "du --exclude=cache /var",
            "du --exclude=x --exclude=y /var",
            "du -x /",
            "du -sx /",
            "du -shx /var",
            "du -sh --exclude=log /var",
        ]);
    }

    #[test]
    fn findmnt_rechaza_leer_un_fichero_como_tabla_de_montajes() {
        // `findmnt -F FICHERO -s` imprime las líneas de 3 a 6 campos de
        // cualquier fichero: un `authorized_keys`, un historial, las
        // credenciales de AWS…
        todas_no(&[
            "findmnt -F /etc/hostname",
            "findmnt -F /home/usuario/.ssh/authorized_keys",
            "findmnt -F/home/usuario/.ssh/authorized_keys",
            "findmnt -sF /home/usuario/.ssh/authorized_keys",
            "findmnt -mF /etc/shadow",
            "findmnt -kF /etc/shadow",
            "findmnt -s -F /etc/shadow",
            "findmnt -F /etc/shadow -s",
            "findmnt -s /etc/shadow -F /etc/shadow",
            "findmnt -nlF /etc/shadow",
            "findmnt --tab-file=/etc/shadow",
            "findmnt --tab-file /etc/shadow",
            "findmnt -s --tab-file=/etc/shadow",
            "findmnt -x --tab-file=/etc/shadow",
            "findmnt --tab-file",
            // Abreviadas (`getopt_long` acepta cualquier prefijo no ambiguo).
            "findmnt --tab-fil=/etc/shadow",
            "findmnt --tab-fi=/etc/shadow",
            "findmnt --tab-f=/etc/shadow",
            "findmnt --tab-=/etc/shadow",
            "findmnt --tab=/etc/shadow",
            "findmnt --tab /etc/shadow",
            "findmnt -s --tab /etc/shadow",
            // Ambiguas para `findmnt`, y por tanto sin valor: se rechazan.
            "findmnt --ta /etc/shadow",
            "findmnt --t /etc/shadow",
            "findmnt --tab-filex=/etc/shadow",
        ]);
        todas_si(&[
            "findmnt",
            "findmnt -t ext4",
            "findmnt -J",
            "findmnt -l",
            "findmnt -n",
            "findmnt -f -n /",
            "findmnt -sn",
            "findmnt -D",
            "findmnt -x",
            "findmnt -T /var",
            "findmnt -M /",
            "findmnt -S /dev/sda1",
            "findmnt -O ro",
            "findmnt -o TARGET,SOURCE,FSTYPE",
            "findmnt --output=TARGET,SOURCE",
            "findmnt --types=ext4,xfs",
            "findmnt --target=/var",
            "findmnt --task 1",
            "findmnt --timeout 5",
            "findmnt --tree",
            "findmnt --list",
            "findmnt --json",
            "findmnt --fstab",
            "findmnt --mtab",
            "findmnt --kernel",
            "findmnt --real",
            "findmnt --pseudo",
        ]);
    }

    #[test]
    fn lsblk_y_lscpu_rechazan_cambiar_el_arbol_del_que_leen() {
        todas_no(&[
            "lsblk --sysroot=/tmp/x",
            "lsblk --sysroot /tmp/x",
            "lsblk --sysroo=/tmp/x",
            "lsblk --sysro=/tmp/x",
            "lsblk --sysr=/tmp/x",
            "lsblk --sys=/tmp/x",
            "lsblk -f --sysroot=/tmp/x",
            "lsblk --sysroot=/tmp/x -f",
            "lscpu --sysroot=/tmp/x",
            "lscpu --sysroot /tmp/x",
            "lscpu --sysroo=/tmp/x",
            "lscpu --sys=/tmp/x",
            "lscpu -s /tmp/x",
            "lscpu -s/tmp/x",
            "lscpu -es /tmp/x",
            "lscpu -ps /tmp/x",
            "lscpu -e -s /tmp/x",
        ]);
        todas_si(&[
            "lsblk",
            "lsblk -f",
            "lsblk -a",
            "lsblk -o NAME,SIZE,TYPE,MOUNTPOINT",
            "lsblk --output=NAME,SIZE",
            "lsblk --scsi",
            "lsblk --json",
            "lsblk --paths",
            "lsblk --properties-by=file,udev",
            "lsblk /dev/sda",
            "lscpu",
            "lscpu -e",
            "lscpu -J",
            "lscpu --json",
            "lscpu --extended",
            "lscpu -p",
            "lscpu --parse=cpu,core",
            "lscpu -x",
            "lscpu --caches",
        ]);
    }

    #[test]
    fn las_ordenes_libres_son_solo_las_revisadas() {
        // Cada una se ha leído con su `--help`: ninguna tiene una opción que
        // lea un fichero o un directorio cualquiera. Si una orden nueva (o
        // una que se mueva) entra entre las libres, hay que revisarla antes
        // y añadirla aquí.
        let mut libres: Vec<&str> = TABLA
            .iter()
            .filter(|(_, regla)| matches!(regla, Regla::Libre))
            .map(|(nombre, _)| *nombre)
            .collect();
        libres.sort_unstable();
        assert_eq!(
            libres,
            ["df", "free", "id", "ls", "nproc", "uname", "uptime", "vmstat", "whoami"]
        );
    }

    // ----- Regla 3: ip -----

    #[test]
    fn ip_admite_los_objetos_de_lectura() {
        todas_si(&[
            "ip a",
            "ip addr",
            "ip address",
            "ip l",
            "ip link",
            "ip r",
            "ip route",
            "ip n",
            "ip neigh",
            "ip rule",
            "ip a show",
            "ip addr show",
            "ip addr list",
            "ip addr ls",
            "ip link show",
            "ip route show",
            "ip route list",
            "ip neigh show",
            "ip rule show",
            "ip rule list",
            "ip rule ls",
            "ip addr show dev eth0",
            "ip link show dev eth0",
            "ip route show dev eth0",
            "ip neigh show dev eth0",
            "ip a ls dev eth0",
            "ip a list dev eth0:1",
            "ip -br a",
            "ip -br addr",
            "ip -br link",
            "ip -j a",
            "ip -j route show",
            "ip -4 a",
            "ip -6 route",
            "ip -s link",
            "ip -d link show",
            "ip -4 -j a",
            "ip -br -4 a show dev eth0",
            "ip -s -s link show dev eth0",
        ]);
    }

    #[test]
    fn ip_rechaza_lo_que_cambia_algo_o_no_es_lectura() {
        todas_no(&[
            "ip",
            "ip -br",
            "ip -4",
            "ip addr add 192.0.2.1/24 dev eth0",
            "ip a add 192.0.2.1/24 dev eth0",
            "ip addr del 192.0.2.1/24 dev eth0",
            "ip addr flush dev eth0",
            "ip addr change 192.0.2.1/24 dev eth0",
            "ip link set eth0 down",
            "ip link set dev eth0 up",
            "ip link add dummy0 type dummy",
            "ip link delete dummy0",
            "ip route add 192.0.2.0/24 via 192.0.2.1",
            "ip route del default",
            "ip route flush all",
            "ip route replace default via 192.0.2.1",
            "ip route get 192.0.2.1",
            "ip neigh add 192.0.2.1 lladdr 00:00:5e:00:53:01 dev eth0",
            "ip neigh flush dev eth0",
            "ip rule add from 192.0.2.0/24 lookup 100",
            "ip rule del from 192.0.2.0/24",
            "ip netns list",
            "ip netns exec x sh",
            "ip netns add x",
            "ip monitor",
            "ip tunnel show",
            "ip maddress",
            "ip tcp_metrics",
            "ip xfrm state",
            "ip help",
            "ip -V",
            // Detrás de la acción solo cabe `dev nombre`.
            "ip addr show eth0",
            "ip addr show dev",
            "ip addr show dev eth0 extra",
            "ip addr show dev eth0 dev eth1",
            "ip addr show dev -x",
            "ip addr show to 192.0.2.1",
            "ip addr show up",
            "ip route show table 100",
            "ip route show 192.0.2.0/24",
            "ip addr dev eth0",
            "ip a dev eth0",
            "ip addr show scope global",
            "ip addr show label eth0:1",
            // Opciones no admitidas o mal puestas.
            "ip -o a",
            "ip -c a",
            "ip -p a",
            "ip -brief a",
            "ip -json a",
            "ip -ss link",
            "ip -n x a",
            "ip -b /etc/passwd",
            "ip -batch /etc/passwd",
            "ip -force a",
            "ip -br a -j",
            "ip a -j",
            "ip -br -br",
            "ip -4a",
            // Palabras que no son del objeto.
            "ip Addr",
            "ip ADDR",
            "ip addr SHOW",
            "ip add",
            "ip ad",
            "ip li",
            "ip ro",
            "ip ne",
            "ip show",
            "ip dev eth0",
            "ip addr show dev eth0 ; id",
        ]);
    }

    // ----- Regla 3: systemctl -----

    #[test]
    fn systemctl_admite_solo_verbos_de_lectura() {
        todas_si(&[
            "systemctl status",
            "systemctl status nginx",
            "systemctl status nginx.service",
            "systemctl status nginx sshd",
            "systemctl status -l nginx",
            "systemctl status --no-pager nginx",
            "systemctl --no-pager status nginx",
            "systemctl --no-pager --full status nginx",
            "systemctl --user status mi-servicio",
            "systemctl status --lines=50 nginx",
            "systemctl status -n 50 nginx",
            "systemctl is-active nginx",
            "systemctl is-active --quiet nginx",
            "systemctl is-enabled nginx",
            "systemctl is-failed nginx",
            "systemctl list-units",
            "systemctl list-units --type=service",
            "systemctl list-units --type=service --state=running",
            "systemctl list-units --failed",
            "systemctl list-units -t service --all",
            "systemctl list-unit-files",
            "systemctl list-unit-files --state=enabled",
            "systemctl list-timers",
            "systemctl list-timers --all",
            "systemctl show nginx",
            "systemctl show nginx --property=ActiveState,SubState",
            "systemctl show -p MainPID nginx",
            "systemctl show --value -p MainPID nginx",
            "systemctl cat nginx",
            "systemctl cat nginx.service",
            "systemctl status user@1000.service",
            "systemctl status dev-sda1.device",
            "systemctl status getty@tty1",
        ]);
    }

    #[test]
    fn systemctl_rechaza_lo_que_cambia_algo() {
        todas_no(&[
            "systemctl",
            "systemctl restart x",
            "systemctl restart nginx",
            "systemctl start nginx",
            "systemctl stop nginx",
            "systemctl reload nginx",
            "systemctl reload-or-restart nginx",
            "systemctl try-restart nginx",
            "systemctl enable nginx",
            "systemctl disable nginx",
            "systemctl enable --now nginx",
            "systemctl mask nginx",
            "systemctl unmask nginx",
            "systemctl kill nginx",
            "systemctl kill -s KILL nginx",
            "systemctl daemon-reload",
            "systemctl daemon-reexec",
            "systemctl set-property nginx CPUShares=10",
            "systemctl set-environment A=b",
            "systemctl unset-environment A",
            "systemctl edit nginx",
            "systemctl edit --full nginx",
            "systemctl revert nginx",
            "systemctl link /etc/x.service",
            "systemctl reboot",
            "systemctl poweroff",
            "systemctl halt",
            "systemctl suspend",
            "systemctl hibernate",
            "systemctl isolate rescue.target",
            "systemctl default",
            "systemctl rescue",
            "systemctl emergency",
            "systemctl switch-root /x",
            "systemctl exit",
            "systemctl import-environment",
            "systemctl show-environment",
            "systemctl list-jobs",
            "systemctl list-dependencies",
            "systemctl list-sockets",
            "systemctl list-machines",
            "systemctl help",
            "systemctl --version",
            "systemctl -h",
            // Mayúsculas y prefijos.
            "systemctl Status nginx",
            "systemctl STATUS nginx",
            "systemctl stat nginx",
            "systemctl statu nginx",
            "systemctl list nginx",
            "systemctl is-act nginx",
            "systemctl show-x nginx",
            "systemctl catx nginx",
            // Delante del verbo solo caben las opciones conocidas: el verbo
            // real es el que queda al descontar sus valores.
            "systemctl --state running restart nginx",
            "systemctl --state status restart nginx",
            "systemctl -p status restart nginx",
            "systemctl -t service restart nginx",
            "systemctl -n 20 restart nginx",
            "systemctl --foo status nginx",
            "systemctl -- status nginx",
            // Conectar con otra máquina o contenedor.
            "systemctl -H usuario@192.0.2.10 status nginx",
            "systemctl status -H usuario@192.0.2.10 nginx",
            "systemctl status nginx -H 192.0.2.10",
            "systemctl status --host=192.0.2.10 nginx",
            "systemctl status --host 192.0.2.10 nginx",
            "systemctl status --hos=192.0.2.10 nginx",
            "systemctl status --h=192.0.2.10 nginx",
            "systemctl status -M x nginx",
            "systemctl status --machine=x nginx",
            "systemctl status --mach=x nginx",
            "systemctl status -lH 192.0.2.10 nginx",
            "systemctl is-active -H 192.0.2.10 nginx",
            // Rutas en lugar de unidades.
            "systemctl cat /etc/shadow",
            "systemctl cat /etc/passwd",
            "systemctl cat nginx /etc/shadow",
            "systemctl status /dev/sda1",
            "systemctl show /etc/shadow",
            "systemctl cat ../etc/shadow",
            "systemctl cat etc/shadow",
        ]);
    }

    #[test]
    fn systemctl_admite_las_opciones_conocidas_delante_del_verbo() {
        todas_si(&[
            // Sin verbo, `systemctl` lista las unidades.
            "systemctl --failed",
            "systemctl --user --failed",
            "systemctl --no-pager --failed",
            "systemctl --type=service",
            "systemctl --state=failed",
            "systemctl -t service",
            // Con verbo.
            "systemctl --failed list-units",
            "systemctl --type=service list-units",
            "systemctl --type service list-units",
            "systemctl -t service list-units",
            "systemctl -t service --state running list-units",
            "systemctl --state=failed list-units --no-pager",
            "systemctl -n 20 status nginx",
            "systemctl -n20 status nginx",
            "systemctl --lines=20 status nginx",
            "systemctl --lines 20 status nginx",
            "systemctl -o json status nginx",
            "systemctl --output=json-pretty status nginx",
            "systemctl -p MainPID show nginx",
            "systemctl --property=MainPID show nginx",
            "systemctl -P MainPID show nginx",
            "systemctl --user -t timer list-timers --all",
            "systemctl -lq status nginx",
            "systemctl -ln 5 status nginx",
            "systemctl -t service -n 5 --no-pager --user status nginx",
            "systemctl status nginx -n 5",
            "systemctl --no-legend --plain list-units",
        ]);
    }

    #[test]
    fn systemctl_el_verbo_no_se_esconde_detras_de_un_valor() {
        todas_no(&[
            // El valor de la opción no es el verbo: el verbo real es `restart`.
            "systemctl -t status restart nginx",
            "systemctl --type status restart nginx",
            "systemctl --property status restart nginx",
            "systemctl --lines status restart nginx",
            "systemctl -n status restart nginx",
            "systemctl -o status restart nginx",
            "systemctl -P status restart nginx",
            "systemctl --state=x --lines status restart nginx",
            "systemctl -ln status restart nginx",
            "systemctl -lt status restart nginx",
            // Un valor que parece otra opción no se admite.
            "systemctl -n --user status nginx",
            "systemctl -t -a status nginx",
            "systemctl status -n --user nginx",
            "systemctl --type --failed list-units",
            // Falta el valor.
            "systemctl -t",
            "systemctl -n",
            "systemctl --type",
            "systemctl --lines",
            "systemctl status -n",
            "systemctl status --property",
            "systemctl status nginx -p",
            // Un valor con ruta no es nada que se pueda leer.
            "systemctl -t /etc/shadow list-units",
            "systemctl status -o /etc/shadow nginx",
        ]);
    }

    #[test]
    fn systemctl_show_y_cat_exigen_una_unidad() {
        // Sin unidad, `show` enseña el gestor: con `--user`, su `Environment`
        // es todo lo que la sesión tenga exportado (secretos incluidos).
        todas_no(&[
            "systemctl show",
            "systemctl --user show",
            "systemctl show --user",
            "systemctl --user --no-pager show",
            "systemctl --user show -p Environment",
            "systemctl --user show --property=Environment",
            "systemctl --user show --property Environment",
            "systemctl --user show -P Environment",
            "systemctl --user show -pEnvironment",
            "systemctl --user show --value -p Environment",
            "systemctl --system show -p Environment --no-pager",
            "systemctl show -p MainPID -p Environment",
            "systemctl -p Environment show",
            "systemctl -p Environment --user show",
            "systemctl show -a",
            "systemctl show --all",
            "systemctl show -n 5",
            "systemctl show --lines 5",
            "systemctl show -o json",
            "systemctl show -t service",
            "systemctl show --type=service",
            "systemctl show --state=running",
            "systemctl show --timestamp utc",
            "systemctl show --legend false",
            "systemctl cat",
            "systemctl --user cat",
            "systemctl cat --no-pager",
            "systemctl cat -n 5",
            "systemctl cat -t service",
            // Una opción desconocida con valor aparte podría esconder la
            // unidad (`--job-mode` se come la palabra siguiente): se rechaza.
            "systemctl --user show --job-mode Environment",
            "systemctl --user show -p Environment --job-mode x",
            "systemctl --user show --no-block Environment",
            "systemctl --user show -i Environment",
            "systemctl --user show -s Environment",
            "systemctl --user show --kill-whom Environment",
        ]);
        todas_si(&[
            "systemctl show nginx",
            "systemctl show -p MainPID nginx",
            "systemctl show nginx -p MainPID",
            "systemctl show -P MainPID nginx",
            "systemctl show --property=MainPID nginx sshd",
            "systemctl --user show mi-servicio",
            "systemctl --user show -p ActiveState mi-servicio",
            "systemctl cat nginx",
            "systemctl cat nginx sshd",
            "systemctl --user cat mi-servicio",
            "systemctl cat --no-pager nginx",
        ]);
        // `status` sin unidad enseña el estado del sistema (y el árbol de
        // procesos con sus líneas de órdenes, como `ps`), no un entorno.
        todas_si(&["systemctl status", "systemctl --user status"]);
    }

    #[test]
    fn systemctl_rechaza_las_opciones_desconocidas_que_podrian_llevar_valor() {
        todas_no(&[
            "systemctl status --no-block nginx",
            "systemctl status --job-mode x nginx",
            "systemctl status --root /tmp/x nginx",
            "systemctl status -i nginx",
            "systemctl status -s KILL nginx",
            "systemctl status -r nginx",
            "systemctl status -f nginx",
            "systemctl status -- nginx",
            "systemctl status --no-pag nginx",
            "systemctl status --prop MainPID nginx",
            "systemctl status --typ service nginx",
            "systemctl status -h",
            "systemctl status --help",
            "systemctl status --version",
            "systemctl status -",
            "systemctl status --",
            "systemctl status --=x",
            // Una bandera no lleva valor.
            "systemctl status --user=x nginx",
            "systemctl status --all=true nginx",
            "systemctl --user=x status nginx",
            // Conectar con otro gestor, también con `=`.
            "systemctl status --capsule=x nginx",
            "systemctl status --caps=x nginx",
            "systemctl status -C x nginx",
            "systemctl -C x status nginx",
            "systemctl --capsule x status nginx",
            "systemctl --host=192.0.2.10 status nginx",
            "systemctl --machine=x status nginx",
        ]);
    }

    #[test]
    fn systemctl_rechaza_root_e_image_en_todas_sus_formas() {
        // D504: leerían las unidades de otro árbol. Detrás del verbo, como
        // `--opcion=valor`, pasaban por desconocidas.
        todas_no(&[
            "systemctl status --root=/mnt nginx",
            "systemctl status nginx --root=/mnt",
            "systemctl cat --root=/mnt nginx",
            "systemctl show --root=/mnt -p MainPID nginx",
            "systemctl list-units --root=/mnt",
            "systemctl list-unit-files --root=/mnt --state=enabled",
            "systemctl is-enabled --root=/mnt nginx",
            "systemctl status --roo=/mnt nginx",
            "systemctl status --ro=/mnt nginx",
            "systemctl status --image=/srv/disco.raw nginx",
            "systemctl cat nginx --image=/srv/disco.raw",
            "systemctl status --ima=/srv/disco.raw nginx",
            "systemctl status --im=x nginx",
            "systemctl status --image-policy=root=verity nginx",
            // Con el valor aparte o delante del verbo ya no pasaban.
            "systemctl status --root /mnt nginx",
            "systemctl --root=/mnt status nginx",
            "systemctl --root /mnt status nginx",
            "systemctl --image=/srv/disco.raw status nginx",
        ]);
        // Las unidades con esos nombres no son opciones.
        todas_si(&[
            "systemctl status root.mount",
            "systemctl status image.service",
            "systemctl cat root-fs.mount",
            "systemctl status --no-pager root.mount",
        ]);
    }

    // ----- Regla 3: journalctl -----

    #[test]
    fn journalctl_admite_cualquier_opcion_salvo_las_prohibidas() {
        todas_si(&[
            "journalctl",
            "journalctl -u nginx",
            "journalctl -u nginx -n 50",
            "journalctl -u nginx.service -n 50 --no-pager",
            "journalctl -n 100 -p err",
            "journalctl -p err -b",
            "journalctl -b -1",
            "journalctl --boot",
            "journalctl --list-boots",
            "journalctl -k",
            "journalctl --dmesg",
            "journalctl -r",
            "journalctl --reverse",
            "journalctl --since=2026-01-01",
            "journalctl --since today --until now",
            "journalctl --since=2026-01-01T10:00:00",
            "journalctl -o json",
            "journalctl -o json-pretty -n 5",
            "journalctl --output=short-iso",
            "journalctl -o short-iso",
            "journalctl --unit=nginx",
            "journalctl --user",
            "journalctl --system",
            "journalctl --user-unit=mi-servicio",
            "journalctl -t sshd",
            "journalctl --identifier=sshd",
            "journalctl -g error",
            "journalctl --grep=error",
            "journalctl --utc",
            "journalctl --disk-usage",
            "journalctl --header",
            "journalctl --verify",
            "journalctl --list-catalog",
            "journalctl --catalog",
            "journalctl --fields",
            "journalctl -F _SYSTEMD_UNIT",
            "journalctl --field=_SYSTEMD_UNIT",
            "journalctl --namespace=x",
            "journalctl --merge",
            "journalctl --quiet",
            "journalctl --lines=20",
            "journalctl --lines 20",
            "journalctl _SYSTEMD_UNIT=nginx.service",
            "journalctl _PID=1 -n 5",
            "journalctl /usr/sbin/sshd",
            "journalctl --after-cursor=abc",
            "journalctl --show-cursor",
            "journalctl --no-hostname",
            "journalctl --no-tail",
            "journalctl --output-fields=MESSAGE",
            "journalctl --case-sensitive=yes",
            "journalctl --facility=auth",
            "journalctl -a",
            "journalctl -x",
            "journalctl -e",
            "journalctl -S today -U now",
            "journalctl -m",
            "journalctl -q",
            "journalctl -N",
            "journalctl -h",
            "journalctl --help",
            "journalctl --version",
            "journalctl --sys",
            "journalctl --si=today",
        ]);
    }

    #[test]
    fn journalctl_rechaza_cada_opcion_prohibida() {
        todas_no(&[
            "journalctl -f",
            "journalctl --follow",
            "journalctl --follow=yes",
            "journalctl --vacuum-size=1M",
            "journalctl --vacuum-size 1M",
            "journalctl --vacuum-time=2d",
            "journalctl --vacuum-time 2d",
            "journalctl --vacuum-files=2",
            "journalctl --vacuum-files 2",
            "journalctl --rotate",
            "journalctl --flush",
            "journalctl --sync",
            "journalctl --relinquish-var",
            "journalctl --smart-relinquish-var",
            "journalctl --setup-keys",
            "journalctl --update-catalog",
            "journalctl --new-id128",
            "journalctl --cursor-file=/tmp/x",
            "journalctl --cursor-file /tmp/x",
        ]);
    }

    #[test]
    fn journalctl_rechaza_las_prohibidas_agrupadas() {
        todas_no(&[
            "journalctl -fu nginx",
            "journalctl -fu x",
            "journalctl -uf nginx",
            "journalctl -n 50 -fu nginx",
            "journalctl -fn 5",
            "journalctl -fn5",
            "journalctl -nf",
            "journalctl -kf",
            "journalctl -bf",
            "journalctl -xef",
            "journalctl -efu nginx",
            "journalctl -rf",
            "journalctl -u nginx -f",
            "journalctl -f -u nginx",
            "journalctl -u nginx -n 50 -f",
            "journalctl -n 50 -f -u nginx",
            "journalctl --no-pager -f",
            "journalctl -u nginx --since=today -f",
            "journalctl -f --no-pager",
        ]);
    }

    #[test]
    fn journalctl_rechaza_las_prohibidas_abreviadas() {
        todas_no(&[
            // follow
            "journalctl --follo",
            "journalctl --fol",
            "journalctl --fo",
            "journalctl --f",
            "journalctl --follo=yes",
            "journalctl -u nginx --fol",
            // vacuum
            "journalctl --vac=1M",
            "journalctl --vacu=1M",
            "journalctl --vacuum=1M",
            "journalctl --vacuum-s=1M",
            "journalctl --vacuum-si=1M",
            "journalctl --vacuum-t=2d",
            "journalctl --vacuum-f=2",
            "journalctl --vacuum-fi=2",
            "journalctl --va=1M",
            "journalctl --v=1M",
            "journalctl --vacuum-otra=1",
            // rotate
            "journalctl --rot",
            "journalctl --rota",
            "journalctl --rotat",
            "journalctl --ro",
            "journalctl --r",
            // flush, sync, relinquish
            "journalctl --flus",
            "journalctl --fl",
            "journalctl --syn",
            "journalctl --sy",
            "journalctl --s",
            "journalctl --relinq",
            "journalctl --rel",
            "journalctl --relinquish",
            "journalctl --smart",
            "journalctl --smart-r",
            "journalctl --sm",
            // setup-keys, update-catalog, new-id128
            "journalctl --setup",
            "journalctl --setup-k",
            "journalctl --se",
            "journalctl --updat",
            "journalctl --update",
            "journalctl --up",
            "journalctl --u",
            "journalctl --new",
            "journalctl --new-id",
            "journalctl --ne",
            "journalctl --n",
            // cursor-file
            "journalctl --cursor-",
            "journalctl --cursor-f=/tmp/x",
            "journalctl --cursor-file=/tmp/x",
            "journalctl --cursor-fil",
            // Cualquier nombre que empiece por una prohibida.
            "journalctl --rotatex",
            "journalctl --syncx",
            "journalctl --flushx",
            "journalctl --follows",
        ]);
    }

    #[test]
    fn journalctl_acepta_las_abreviaturas_que_no_lo_son_de_una_prohibida() {
        // Sirven a otra opción distinta y no hay ambigüedad con una prohibida.
        todas_si(&[
            "journalctl --sys",
            "journalctl --syst",
            "journalctl --sin=today",
            "journalctl --sinc=today",
            "journalctl --reve",
            "journalctl --unt=now",
            "journalctl --unti=now",
            "journalctl --cursor=abc",
            "journalctl --after=abc",
            "journalctl --no-p",
            "journalctl --fie",
        ]);
    }

    #[test]
    fn journalctl_rechaza_las_opciones_que_cambian_de_donde_se_lee() {
        // D504: con ellas, journalctl lee el fichero, el directorio o el árbol
        // que se le diga, no el diario del host.
        todas_no(&[
            // El criterio de aceptación del cierre.
            "journalctl --root=/mnt -u x",
            // --file y su corta, -i.
            "journalctl --file=/var/log/journal/x.journal",
            "journalctl --file /var/log/journal/x.journal",
            "journalctl --file=/home/usuario/.ssh/id_ed25519",
            "journalctl -i /etc/shadow",
            "journalctl -i/etc/shadow",
            "journalctl --fil=/x",
            "journalctl --fi=/x",
            "journalctl --file",
            // --directory y su corta, -D.
            "journalctl --directory=/var/log/journal",
            "journalctl --directory /mnt/x",
            "journalctl -D /mnt/x",
            "journalctl -D/mnt/x",
            "journalctl --dir=/x",
            "journalctl --direc /x",
            "journalctl --di=/x",
            "journalctl --d=/x",
            // --root.
            "journalctl --root=/mnt",
            "journalctl --root /mnt -u x",
            "journalctl -u x --root=/mnt",
            "journalctl --roo=/mnt",
            "journalctl --root",
            // --image (y --image-policy, que empieza por ella).
            "journalctl --image=/srv/disco.raw",
            "journalctl --image /srv/disco.raw",
            "journalctl --ima=/srv/disco.raw",
            "journalctl --im=x",
            "journalctl --i=x",
            "journalctl --image-policy=root=verity",
            // Agrupadas con otras cortas, en cualquier punto del grupo.
            "journalctl -nD /x",
            "journalctl -nD/x",
            "journalctl -Dn 5 /x",
            "journalctl -xi /x",
            "journalctl -ri /x",
            "journalctl -bi /x",
            "journalctl -u x -D /y",
            "journalctl -n 5 -i /x",
            // La regla generosa: la letra cuenta también dentro de un valor
            // pegado (con el valor aparte, `-o short-iso`, sí pasa).
            "journalctl -oshort-iso",
            "journalctl -oshort-precise",
            "journalctl -uDocker",
            // --machine y su corta, -M: el diario de la raíz de un
            // contenedor local (también por prefijo, «--m…»).
            "journalctl -M web",
            "journalctl -Mweb",
            "journalctl --machine=web",
            "journalctl --machine web -u x",
            "journalctl --mach=web",
            "journalctl --ma=web",
            "journalctl --m=web",
            "journalctl -nM web",
            "journalctl -u x -M web",
            "journalctl -uMiServicio",
            // Detrás del fin de opciones también se vigilan.
            "journalctl -- --root=/x",
            "journalctl -- -D /x",
            "journalctl -- -M web",
        ]);
        // Las que se parecen y no lo son.
        todas_si(&[
            "journalctl -o short-iso",
            "journalctl -o short-precise",
            "journalctl -u Docker",
            "journalctl -u image.service",
            "journalctl -u root-fs.mount",
            "journalctl -u nginx-i",
            "journalctl -t file-indexer",
            "journalctl _SYSTEMD_UNIT=root.mount",
            "journalctl /usr/bin/image-tool",
            "journalctl --identifier=init",
            "journalctl --dmesg",
            "journalctl --disk-usage",
            "journalctl --fields",
            "journalctl --field=_PID",
            "journalctl --reverse",
            "journalctl -m",
            "journalctl --merge",
            "journalctl -u machine.slice",
            "journalctl -u Mi-servicio",
        ]);
    }

    #[test]
    fn journalctl_no_se_deja_enganar_por_otras_palabras() {
        // Una palabra que contiene `f` pero no es una opción corta.
        todas_si(&[
            "journalctl -u foo-f",
            "journalctl -u nginx-fix",
            "journalctl _SYSTEMD_UNIT=f.service",
            "journalctl /usr/bin/f",
            "journalctl -u follow",
            "journalctl -u rotate.service",
            "journalctl -u sync.service",
        ]);
        // El nombre de la unidad no esconde la opción.
        todas_no(&["journalctl -u foo -f", "journalctl -u foo --follow"]);
    }

    // ----- Regla 3: docker y podman -----

    #[test]
    fn docker_y_podman_admiten_las_ordenes_de_lectura() {
        for programa in ["docker", "podman"] {
            todas_si(&[
                &format!("{programa} ps"),
                &format!("{programa} ps -a"),
                &format!("{programa} ps -aq"),
                &format!("{programa} ps --all --no-trunc"),
                &format!("{programa} ps -f status=running"),
                &format!("{programa} ps --filter=name=web-01"),
                &format!("{programa} ps --format=json"),
                &format!("{programa} ps -n 5"),
                &format!("{programa} ps -l"),
                &format!("{programa} ps -s"),
                &format!("{programa} images"),
                &format!("{programa} images -a"),
                &format!("{programa} images --digests"),
                &format!("{programa} images -q"),
                &format!("{programa} inspect web-01"),
                &format!("{programa} inspect --type=container web-01"),
                &format!("{programa} inspect -s web-01"),
                &format!("{programa} inspect web-01 demo-db"),
                &format!("{programa} version"),
                &format!("{programa} version --format=json"),
                &format!("{programa} info"),
                &format!("{programa} info --format=json"),
                &format!("{programa} logs web-01"),
                &format!("{programa} logs -n 100 web-01"),
                &format!("{programa} logs --tail=100 web-01"),
                &format!("{programa} logs --tail 100 web-01"),
                &format!("{programa} logs -t web-01"),
                &format!("{programa} logs --timestamps web-01"),
                &format!("{programa} logs --since=10m web-01"),
                &format!("{programa} logs --since 2026-01-01T10:00:00 web-01"),
                &format!("{programa} logs --until=5m web-01"),
                &format!("{programa} logs --details web-01"),
                &format!("{programa} logs -tn 50 web-01"),
                &format!("{programa} stats --no-stream"),
                &format!("{programa} stats --no-stream web-01"),
                &format!("{programa} stats --no-stream -a"),
                &format!("{programa} stats -a --no-stream"),
                &format!("{programa} stats --no-stream --no-trunc"),
                &format!("{programa} stats --no-stream --format=json"),
            ]);
        }
    }

    #[test]
    fn docker_y_podman_rechazan_lo_que_no_es_lectura() {
        for programa in ["docker", "podman"] {
            todas_no(&[
                programa,
                &format!("{programa} run x"),
                &format!("{programa} run -it alpine sh"),
                &format!("{programa} exec web-01 ls"),
                &format!("{programa} exec -it web-01 sh"),
                &format!("{programa} start web-01"),
                &format!("{programa} stop web-01"),
                &format!("{programa} restart web-01"),
                &format!("{programa} kill web-01"),
                &format!("{programa} rm web-01"),
                &format!("{programa} rm -f web-01"),
                &format!("{programa} rmi x"),
                &format!("{programa} pull x"),
                &format!("{programa} push x"),
                &format!("{programa} build ."),
                &format!("{programa} cp web-01:/etc/passwd /tmp/x"),
                &format!("{programa} create x"),
                &format!("{programa} commit web-01 x"),
                &format!("{programa} save x"),
                &format!("{programa} load"),
                &format!("{programa} export web-01"),
                &format!("{programa} import x"),
                &format!("{programa} attach web-01"),
                &format!("{programa} top web-01"),
                &format!("{programa} port web-01"),
                &format!("{programa} diff web-01"),
                &format!("{programa} events"),
                &format!("{programa} network ls"),
                &format!("{programa} volume ls"),
                &format!("{programa} system prune"),
                &format!("{programa} system df"),
                &format!("{programa} container ls"),
                &format!("{programa} image ls"),
                &format!("{programa} compose ps"),
                &format!("{programa} compose up"),
                &format!("{programa} login"),
                &format!("{programa} PS"),
                &format!("{programa} Ps"),
                &format!("{programa} p"),
                &format!("{programa} psx"),
                &format!("{programa} stat"),
                &format!("{programa} stats"),
                &format!("{programa} log web-01"),
                &format!("{programa} --version"),
                &format!("{programa} -v"),
                &format!("{programa} --help"),
                &format!("{programa} inspects x"),
            ]);
        }
    }

    #[test]
    fn docker_logs_rechaza_el_seguimiento_en_todas_las_formas() {
        for programa in ["docker", "podman"] {
            todas_no(&[
                &format!("{programa} logs -f x"),
                &format!("{programa} logs -f"),
                &format!("{programa} logs --follow x"),
                &format!("{programa} logs --follow=true x"),
                &format!("{programa} logs --follow=false x"),
                &format!("{programa} logs x -f"),
                &format!("{programa} logs x --follow"),
                &format!("{programa} logs -fn 5 x"),
                &format!("{programa} logs -fn5 x"),
                &format!("{programa} logs -nf 5 x"),
                &format!("{programa} logs -tf x"),
                &format!("{programa} logs -ft x"),
                &format!("{programa} logs -n 5 -f x"),
                &format!("{programa} logs --tail=5 --follow x"),
                &format!("{programa} logs --follo x"),
                &format!("{programa} logs --fol x"),
                &format!("{programa} logs --f x"),
                &format!("{programa} logs --followx x"),
            ]);
        }
    }

    #[test]
    fn docker_ps_si_admite_f_porque_alli_es_un_filtro() {
        todas_si(&["docker ps -f name=web-01", "podman ps -f status=exited"]);
        todas_si(&["docker images -f dangling=true", "docker inspect -f json x"]);
    }

    #[test]
    fn docker_stats_exige_no_stream() {
        for programa in ["docker", "podman"] {
            todas_no(&[
                &format!("{programa} stats"),
                &format!("{programa} stats web-01"),
                &format!("{programa} stats -a"),
                &format!("{programa} stats --no-stream=false"),
                &format!("{programa} stats --no-stream=true"),
                &format!("{programa} stats --no-stream --no-stream=false"),
                &format!("{programa} stats --no-stream=false --no-stream"),
                &format!("{programa} stats --no-strea"),
                &format!("{programa} stats --no-str"),
                &format!("{programa} stats --nostream"),
                &format!("{programa} stats -no-stream"),
                &format!("{programa} stats no-stream"),
                &format!("{programa} stats --stream"),
            ]);
        }
    }

    #[test]
    fn docker_y_podman_no_apuntan_a_otra_maquina_ni_almacen() {
        for programa in ["docker", "podman"] {
            todas_no(&[
                // Delante de la orden: no hay opciones globales.
                &format!("{programa} -H tcp://192.0.2.10:2375 ps"),
                &format!("{programa} --host=tcp://192.0.2.10:2375 ps"),
                &format!("{programa} --context otro ps"),
                &format!("{programa} -c otro ps"),
                &format!("{programa} --remote ps"),
                &format!("{programa} -r ps"),
                &format!("{programa} --url=ssh://usuario@192.0.2.10 ps"),
                &format!("{programa} --root=/tmp/x ps"),
                &format!("{programa} -l debug ps"),
                &format!("{programa} --log-level=debug ps"),
                // Detrás: las opciones globales también valen en la orden.
                &format!("{programa} ps -H tcp://192.0.2.10:2375"),
                &format!("{programa} ps -H=tcp://192.0.2.10:2375"),
                &format!("{programa} ps --host=tcp://192.0.2.10:2375"),
                &format!("{programa} ps --host tcp://192.0.2.10:2375"),
                &format!("{programa} ps --hos=tcp://192.0.2.10:2375"),
                &format!("{programa} ps --context=otro"),
                &format!("{programa} ps --contex=otro"),
                &format!("{programa} ps -c otro"),
                &format!("{programa} ps --config=/tmp/x"),
                &format!("{programa} ps --conf=/tmp/x"),
                &format!("{programa} ps --connection=otro"),
                &format!("{programa} ps --conn=otro"),
                &format!("{programa} ps --remote"),
                &format!("{programa} ps -r"),
                &format!("{programa} ps --url=ssh://usuario@192.0.2.10"),
                &format!("{programa} ps --identity=/home/usuario/.ssh/id_ed25519"),
                &format!("{programa} ps --tls"),
                &format!("{programa} ps --tlsverify"),
                &format!("{programa} ps --tlscacert=/tmp/x"),
                &format!("{programa} ps --root=/tmp/x"),
                &format!("{programa} ps --runroot=/tmp/x"),
                &format!("{programa} images --host=x"),
                &format!("{programa} inspect -H x web-01"),
                &format!("{programa} info -H x"),
                &format!("{programa} version --host x"),
                &format!("{programa} logs -H x web-01"),
                &format!("{programa} stats --no-stream -H x"),
                // Seguimiento continuo.
                &format!("{programa} ps -w"),
                &format!("{programa} ps --watch=1"),
                &format!("{programa} ps --watch 1"),
                &format!("{programa} ps --wat=1"),
            ]);
        }
    }

    /// Opciones globales de `podman` (y de `docker`) que escriben ficheros,
    /// ejecutan binarios o apuntan a otro almacén, demonio o configuración.
    /// Ningún subcomando de lectura las admite.
    const OPCIONES_GLOBALES_PELIGROSAS: &[&str] = &[
        // `--cpu-profile` hace `os.Create` (y trunca) el fichero que se le dé.
        "--cpu-profile=/tmp/x",
        "--out=/tmp/x",
        "--trace",
        "--runtime=/tmp/x",
        "--conmon=/tmp/x",
        "--network-cmd-path=/tmp/x",
        "--module=/tmp/x",
        "--registries-conf=/tmp/x",
        "--tmpdir=/tmp/x",
        "--volumepath=/tmp/x",
        "--imagestore=/tmp/x",
        "--network-config-dir=/tmp/x",
        "--hooks-dir=/tmp/x",
        "--storage-opt=x",
        "--storage-driver=vfs",
        "--cgroup-manager=cgroupfs",
        "--events-backend=file",
        "--log-level=debug",
        "--syslog",
        "--root=/tmp/x",
        "--runroot=/tmp/x",
        "--url=ssh://usuario@192.0.2.10",
        "--identity=/tmp/x",
        "--connection=x",
        "--remote",
        "--config=/tmp/x",
        "--context=x",
        "--host=tcp://192.0.2.10:2375",
        "--tls",
        "--tlsverify",
        "--tlscacert=/tmp/x",
        "-H",
        "-c",
        "-r",
        "-D",
    ];

    /// Un subcomando de lectura con lo mínimo para que sea válido.
    const SUBCOMANDOS_DE_LECTURA: &[&str] = &[
        "ps",
        "images",
        "inspect web-01",
        "version",
        "info",
        "logs web-01",
        "stats --no-stream",
    ];

    #[test]
    fn docker_y_podman_rechazan_las_opciones_globales_que_escriben_o_ejecutan() {
        for programa in ["docker", "podman"] {
            for subcomando in SUBCOMANDOS_DE_LECTURA {
                // El mínimo válido sigue valiendo.
                si(&format!("{programa} {subcomando}"));
                let nombre = subcomando.split(' ').next().unwrap();
                for opcion in OPCIONES_GLOBALES_PELIGROSAS {
                    // Detrás del subcomando, con y sin valor aparte.
                    no(&format!("{programa} {subcomando} {opcion}"));
                    no(&format!("{programa} {subcomando} {opcion} /tmp/x"));
                    no(&format!("{programa} {nombre} {opcion} {subcomando}"));
                    // Entre el nombre y el subcomando, y delante de todo.
                    no(&format!("{programa} {opcion} {subcomando}"));
                    no(&format!("{programa} {opcion} /tmp/x {subcomando}"));
                    // Agarrada al valor de una opción legítima no sirve.
                    no(&format!("{programa} {subcomando} --format json {opcion}"));
                }
            }
        }
    }

    #[test]
    fn docker_y_podman_cpu_profile_no_pasa_en_ninguna_forma() {
        // El caso que lo destapó: `podman ps --cpu-profile=FICHERO` crea y
        // trunca ese fichero.
        for programa in ["docker", "podman"] {
            todas_no(&[
                &format!("{programa} ps --cpu-profile=/tmp/x"),
                &format!("{programa} ps --cpu-profile /tmp/x"),
                &format!("{programa} ps --cpu-profil=/tmp/x"),
                &format!("{programa} ps --cpu=/tmp/x"),
                &format!("{programa} ps -a --cpu-profile=/tmp/x"),
                &format!("{programa} ps --cpu-profile=/tmp/x -a"),
                &format!("{programa} --cpu-profile=/tmp/x ps"),
                &format!("{programa} images --cpu-profile=/tmp/x"),
                &format!("{programa} info --cpu-profile=/home/usuario/.ssh/authorized_keys"),
                &format!("{programa} version --cpu-profile=/tmp/x"),
                &format!("{programa} logs --cpu-profile=/tmp/x web-01"),
                &format!("{programa} inspect --cpu-profile=/tmp/x web-01"),
                &format!("{programa} stats --no-stream --cpu-profile=/tmp/x"),
            ]);
        }
    }

    #[test]
    fn docker_y_podman_solo_admiten_las_opciones_de_cada_subcomando() {
        for programa in ["docker", "podman"] {
            todas_si(&[
                // Las de una orden valen en esa y en ninguna otra.
                &format!("{programa} ps -a -q -n 5 -l -s --no-trunc --format json -f name=web"),
                &format!(
                    "{programa} ps --all --quiet --last 5 --latest --size --filter status=exited"
                ),
                &format!(
                    "{programa} images -a -q --no-trunc --digests --format json -f dangling=true"
                ),
                &format!("{programa} images --all --quiet --filter=reference=web"),
                &format!("{programa} inspect --format json -s --type container web-01"),
                &format!("{programa} inspect -f json --size web-01"),
                &format!("{programa} version -f json"),
                &format!("{programa} info -f json"),
                &format!("{programa} logs -n 5 -t --since 10m --until 1m --details web-01"),
                &format!("{programa} logs --tail 5 --timestamps web-01"),
                &format!("{programa} stats --no-stream -a --no-trunc --format json web-01"),
                &format!("{programa} stats --all --no-stream"),
            ]);
            todas_no(&[
                // `ps` no es `images` ni `logs`.
                &format!("{programa} ps --digests"),
                &format!("{programa} ps --since 1m"),
                &format!("{programa} ps --tail 5"),
                &format!("{programa} ps -t"),
                &format!("{programa} ps --type container"),
                &format!("{programa} images -s"),
                &format!("{programa} images -n 5"),
                &format!("{programa} images --latest"),
                &format!("{programa} inspect -a web-01"),
                &format!("{programa} inspect -q web-01"),
                &format!("{programa} inspect --all web-01"),
                &format!("{programa} inspect --no-trunc web-01"),
                &format!("{programa} version -a"),
                &format!("{programa} version --short"),
                &format!("{programa} info -a"),
                &format!("{programa} info --debug"),
                &format!("{programa} logs -a web-01"),
                &format!("{programa} logs --all web-01"),
                &format!("{programa} logs --format json web-01"),
                &format!("{programa} logs --names web-01"),
                &format!("{programa} logs --color web-01"),
                &format!("{programa} logs -l"),
                &format!("{programa} logs --latest"),
                &format!("{programa} stats --no-stream --interval 1"),
                &format!("{programa} stats --no-stream -i 1"),
                &format!("{programa} stats --no-stream --no-reset"),
                &format!("{programa} stats --no-stream -l"),
                &format!("{programa} stats --no-stream --latest"),
                &format!("{programa} stats --no-stream --since 1m"),
            ]);
        }
    }

    #[test]
    fn docker_stats_format_no_se_come_el_no_stream() {
        for programa in ["docker", "podman"] {
            // El valor de `--format` sería `--no-stream`: no cuenta como tal
            // (y empieza por `-`, así que ni siquiera es un valor).
            todas_no(&[
                &format!("{programa} stats --format --no-stream"),
                &format!("{programa} stats --format --no-stream -a"),
                &format!("{programa} stats --format=--no-stream"),
                &format!("{programa} stats -a --format --no-stream"),
                &format!("{programa} stats --no-stream --format --no-stream"),
                &format!("{programa} stats --format json"),
                &format!("{programa} stats --format=json"),
                &format!("{programa} stats --format json web-01"),
            ]);
            todas_si(&[
                &format!("{programa} stats --no-stream --format json"),
                &format!("{programa} stats --format json --no-stream"),
                &format!("{programa} stats --format=json --no-stream"),
                &format!("{programa} stats --no-stream --format=table"),
                &format!("{programa} stats --format json --no-stream web-01"),
            ]);
        }
    }

    #[test]
    fn docker_y_podman_rechazan_un_valor_que_empieza_por_guion_o_falta() {
        for programa in ["docker", "podman"] {
            todas_no(&[
                &format!("{programa} ps --format -x"),
                &format!("{programa} ps --format=-x"),
                &format!("{programa} ps -f -x"),
                &format!("{programa} ps --filter=-x"),
                &format!("{programa} ps -n -1"),
                &format!("{programa} ps --last -1"),
                &format!("{programa} ps --format --all"),
                &format!("{programa} ps --format -a"),
                &format!("{programa} logs --tail -1 web-01"),
                &format!("{programa} logs -n -5 web-01"),
                &format!("{programa} logs --since -5m web-01"),
                &format!("{programa} logs --until=-5m web-01"),
                &format!("{programa} inspect --type --size web-01"),
                &format!("{programa} version -f -x"),
                &format!("{programa} info --format --debug"),
                // Falta el valor.
                &format!("{programa} ps --format"),
                &format!("{programa} ps -f"),
                &format!("{programa} ps -n"),
                &format!("{programa} ps -an"),
                &format!("{programa} logs --tail"),
                &format!("{programa} logs web-01 -n"),
                &format!("{programa} logs -tn"),
                &format!("{programa} version -f"),
                &format!("{programa} info --format"),
                &format!("{programa} inspect --type"),
                &format!("{programa} stats --no-stream --format"),
            ]);
        }
    }

    #[test]
    fn docker_y_podman_opciones_cortas_agrupadas_y_largas_exactas() {
        for programa in ["docker", "podman"] {
            todas_si(&[
                &format!("{programa} ps -aq"),
                &format!("{programa} ps -aqs"),
                &format!("{programa} ps -aqn 5"),
                &format!("{programa} ps -as -n 5"),
                &format!("{programa} images -aq"),
                &format!("{programa} inspect -sf json web-01"),
                &format!("{programa} logs -tn 5 web-01"),
                &format!("{programa} stats -a --no-stream"),
            ]);
            todas_no(&[
                // Una letra con valor va la última de su grupo, con su valor
                // en la palabra siguiente: nada de `-n5`, `-n=5` ni `-nt`.
                &format!("{programa} logs -n5 web-01"),
                &format!("{programa} logs -n=5 web-01"),
                &format!("{programa} logs --tail5 web-01"),
                &format!("{programa} logs -nt 5 web-01"),
                &format!("{programa} logs -nf 5 web-01"),
                &format!("{programa} ps -n5"),
                &format!("{programa} ps -nq 5"),
                &format!("{programa} ps -fname=web"),
                &format!("{programa} ps -a5"),
                &format!("{programa} ps -aX"),
                &format!("{programa} ps -A"),
                &format!("{programa} ps -"),
                &format!("{programa} ps --"),
                &format!("{programa} ps --=x"),
                &format!("{programa} logs -- web-01"),
                &format!("{programa} stats --no-stream --"),
                // Las largas, exactas: nada de abreviaturas ni mayúsculas.
                &format!("{programa} ps --al"),
                &format!("{programa} ps --a"),
                &format!("{programa} ps --ALL"),
                &format!("{programa} ps --All"),
                &format!("{programa} ps --form json"),
                &format!("{programa} ps --fil name=web"),
                &format!("{programa} ps --no-tru"),
                &format!("{programa} logs --tai 5 web-01"),
                &format!("{programa} logs --timestamp web-01"),
                &format!("{programa} logs --since5m web-01"),
                &format!("{programa} logs --detail web-01"),
                &format!("{programa} images --digest"),
                // Una bandera no lleva `=valor`.
                &format!("{programa} ps --all=true"),
                &format!("{programa} ps --all=false"),
                &format!("{programa} ps --quiet=1"),
                &format!("{programa} ps --no-trunc=true"),
                &format!("{programa} logs --timestamps=true web-01"),
                &format!("{programa} logs --details=false web-01"),
                &format!("{programa} inspect --size=true web-01"),
                &format!("{programa} stats --no-trunc=false --no-stream"),
            ]);
        }
    }

    #[test]
    fn docker_y_podman_solo_admiten_nombres_donde_los_toma_la_orden() {
        for programa in ["docker", "podman"] {
            todas_si(&[
                &format!("{programa} images nginx"),
                &format!("{programa} images registry.ejemplo.org/web:1.2"),
                &format!("{programa} inspect web-01 demo-db"),
                &format!("{programa} inspect 0123456789ab"),
                &format!("{programa} logs web-01"),
                &format!("{programa} stats --no-stream web-01 demo-db"),
            ]);
            todas_no(&[
                &format!("{programa} ps web-01"),
                &format!("{programa} ps -a web-01"),
                &format!("{programa} version x"),
                &format!("{programa} info x"),
                &format!("{programa} info -f json x"),
            ]);
        }
    }

    #[test]
    fn ejemplos_legitimos_habituales_de_los_agentes() {
        todas_si(&[
            "docker ps -a",
            "docker ps",
            "docker ps --format json",
            "docker logs --tail 100 web",
            "docker logs -n 100 web-01",
            "docker inspect web",
            "docker stats --no-stream",
            "docker images",
            "docker info",
            "docker version",
            "podman ps --format json",
            "podman ps -a --format json",
            "podman logs --tail 100 web",
            "podman stats --no-stream --format json",
            "systemctl status nginx",
            "systemctl is-active nginx",
            "systemctl list-units --failed",
            "systemctl list-units --type=service --state=running --no-pager",
            "systemctl --failed",
            "journalctl -u nginx -n 100 --no-pager",
            "journalctl -u nginx --since today --no-pager",
            "ss -tlnp",
            "ss -tulpn",
            "findmnt",
            "findmnt -t ext4",
            "df -h",
            "df -hT",
            "du -sh /var/log",
            "lsblk",
            "lscpu",
            "free -h",
            "uptime",
            "ip -br a",
            "ip -j addr show dev eth0",
            "ps aux",
            "ps -ef",
            "ls -la /var/log",
        ]);
    }

    // ----- Combinaciones y abusos varios -----

    #[test]
    fn opciones_prohibidas_no_se_cuelan_en_otras_ordenes() {
        // Cada prohibición es de su orden: en una libre no estorba.
        si("ls -f");
        si("ls --follow");
        si("df -K");
        si("df --kill");
        si("ls -D");
        si("id -F");
        // Y las de una orden no pasan a otra restringida.
        no("ss -f -K");
        no("journalctl -u x -K -f");
    }

    #[test]
    fn el_fin_de_opciones_no_oculta_nada() {
        si("journalctl -n 5 -- _SYSTEMD_UNIT=nginx.service");
        si("ss --");
        // Detrás del «--» también se vigilan las palabras.
        no("journalctl -- -f");
        no("ss -- -K");
        no("journalctl --follow --");
    }

    #[test]
    fn sin_panicos_con_entradas_raras() {
        for texto in [
            "-",
            "--",
            "---",
            "-- --",
            "--=",
            "journalctl --=x",
            "journalctl -",
            "journalctl --",
            "ss -",
            "ps -",
            "ps --",
            "ps -o",
            "ps --sort",
            "ip -",
            "ip --",
            "ip a show dev",
            "systemctl -",
            "systemctl --",
            "systemctl status -",
            "docker -",
            "docker --",
            "docker ps -",
            "docker ps --",
            "docker stats --no-stream --",
            "date -",
            "ls =",
            "ls ==",
            "%",
            "@",
            "=",
            ",",
            ":",
        ] {
            // Solo importa que no entre en pánico; el resultado lo fijan
            // otras pruebas.
            let _ = es_orden_de_lectura(texto);
        }
        no("--");
        no("-");
        no("--=");
        no("journalctl --=x");
    }

    #[test]
    fn el_resultado_no_depende_del_orden_de_las_opciones_permitidas() {
        si("journalctl -u nginx -n 5 --no-pager");
        si("journalctl --no-pager -n 5 -u nginx");
        si("journalctl -n 5 --no-pager -u nginx");
        no("journalctl -n 5 --no-pager -u nginx -f");
        no("journalctl -f -n 5 --no-pager -u nginx");
    }
}
