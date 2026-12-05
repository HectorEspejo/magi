//! Órdenes de lectura: lo único que `ejecutar` deja correr sin aprobación en
//! el nivel *mirar* (informe de la Fase 18, §7.3).
//!
//! Una orden de `ejecutar` es **de lectura** si cumple las tres reglas del
//! informe; si no, es una orden de shell (en *mirar* y *operar*,
//! `nivel_insuficiente`; en *shell*, pide aprobación). Ante la duda, no es de
//! lectura: aquí solo se acepta lo que el informe admite expresamente.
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
//! grupo (`-tK`), aunque fuese el valor de otra.
//!
//! # Restricciones propias (más estrictas que el informe)
//!
//! Solo cierran puertas que el informe deja abiertas por descuido; nunca
//! abren nada que el informe no admita. Van anotadas como desviación en el
//! informe de implementación:
//!
//! - `ps`: además de las opciones BSD con `e`, se rechaza el especificador de
//!   formato `environ` (`ps -eo pid,environ`), que enseña el mismo entorno.
//! - `du --files0-from=FICHERO` y `ss -F FICHERO` / `--filter`: leen un fichero
//!   y lo repiten en sus mensajes de error (verificado: `du: cannot access
//!   'root:…'`), saltándose `leer_fichero`.
//! - `journalctl --cursor-file`: escribe en el fichero que se le diga.
//! - `systemctl`: el verbo va el primero (solo admite antes banderas inocuas
//!   sin valor), no se admiten `-H`/`--host` ni `-M`/`--machine` (conectan con
//!   otra máquina) y una unidad no puede llevar `/` (`systemctl cat
//!   /ruta/de/un/fichero` lee ficheros).
//! - `docker` y `podman`: la orden va justo después del nombre y no se admiten
//!   las opciones que apuntan a otro demonio, otra configuración o otro
//!   almacén (`-H`, `--context`, `--url`, `--connection`, `--remote`,
//!   `--identity`, `--config`, `--tls*`, `--root`, `--runroot`) ni el
//!   seguimiento continuo (`-w`, `--watch`).
//!
//! Lo que esta función **no** puede decidir (y debe vigilar quien ejecuta):
//! algunas órdenes admitidas no terminan solas si se les pide (`vmstat 1`,
//! `free -s 1`, `findmnt -w`, `ss -E`), así que toda ejecución lleva su plazo
//! y su tope de salida.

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

/// `du`: `--files0-from` lee un fichero y repite su contenido en los errores.
const DU: Prohibidas = Prohibidas {
    cortas: &[],
    largas: &["files0-from"],
    seguras: &[],
};

/// `ss`: `-K`/`--kill` cierra sockets, `-D`/`--diag` vuelca a un fichero y
/// `-F`/`--filter` lee un fichero y repite su contenido en los errores.
const SS: Prohibidas = Prohibidas {
    cortas: &['K', 'D', 'F'],
    largas: &["kill", "diag", "filter"],
    seguras: &[],
};

/// `journalctl`: seguimiento continuo y todo lo que escribe o cambia el
/// diario (§7.3), más `--cursor-file`, que escribe en un fichero.
const JOURNALCTL: Prohibidas = Prohibidas {
    cortas: &['f'],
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
    ],
    seguras: &["cursor"],
};

/// `systemctl`: conectar con otra máquina o contenedor.
const SYSTEMCTL: Prohibidas = Prohibidas {
    cortas: &['H', 'M'],
    largas: &["host", "machine"],
    seguras: &[],
};

/// `docker` y `podman` (todas las órdenes admitidas): apuntar a otro demonio,
/// otra configuración u otro almacén, y seguir en continuo.
const CONTENEDOR: Prohibidas = Prohibidas {
    cortas: &['H', 'c', 'r', 'w'],
    largas: &[
        "host",
        "context",
        "config",
        "url",
        "connection",
        "remote",
        "identity",
        "tls",
        "root",
        "runroot",
        "watch",
    ],
    seguras: &[],
};

/// `docker logs` y `podman logs`: además, sin seguimiento (`-f`, `--follow`).
const CONTENEDOR_LOGS: Prohibidas = Prohibidas {
    cortas: &['H', 'c', 'r', 'w', 'f'],
    largas: &[
        "host",
        "context",
        "config",
        "url",
        "connection",
        "remote",
        "identity",
        "tls",
        "root",
        "runroot",
        "watch",
        "follow",
    ],
    seguras: &[],
};

/// Lo que se admite tras el nombre de cada orden.
enum Regla {
    /// Cualquier opción y argumento (la orden no escribe nada).
    Libre,
    /// Cualquier opción y argumento salvo las prohibidas.
    SinOpciones(&'static Prohibidas),
    /// Cualquier opción salvo las de estilo BSD con `e` (entorno).
    Ps,
    /// Solo `-u`, `-I` y `-R`.
    Fecha,
    /// Ningún argumento.
    SinArgumentos,
    /// `[-br|-j|-4|-6|-s|-d]… objeto [show|list|ls [dev nombre]]`.
    Ip,
    /// Un verbo de lectura, con sus opciones y unidades.
    Systemctl,
    /// `docker` y `podman`: `ps`, `images`, `inspect`, `version`, `info`,
    /// `logs` sin seguimiento y `stats --no-stream`.
    Contenedor,
}

/// La tabla fija de órdenes de lectura (§7.3). No se configura.
const TABLA: &[(&str, Regla)] = &[
    ("df", Regla::Libre),
    ("du", Regla::SinOpciones(&DU)),
    ("ls", Regla::Libre),
    ("lsblk", Regla::Libre),
    ("findmnt", Regla::Libre),
    ("free", Regla::Libre),
    ("uptime", Regla::Libre),
    ("uname", Regla::Libre),
    ("nproc", Regla::Libre),
    ("lscpu", Regla::Libre),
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

/// `true` si `texto` es una orden de lectura (§7.3): se puede ejecutar sin
/// aprobación en cualquier nivel. Nunca entra en pánico, sea cual sea el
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
/// llevan `e`, que enseñan el entorno de los procesos. Se vigila también el
/// formato `environ`, que enseña lo mismo.
fn es_ps(argumentos: &[&str]) -> bool {
    let mut siguiente_es_valor = false;
    for palabra in argumentos {
        if palabra.to_ascii_lowercase().contains("environ") {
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

/// Banderas sin valor que pueden ir antes del verbo. Cualquier otra opción
/// va detrás: una opción con valor delante del verbo (`-n 20 status`) haría
/// que no se supiera cuál es el verbo.
const SYSTEMCTL_ANTES_DEL_VERBO: &[&str] = &[
    "--no-pager",
    "--no-legend",
    "--no-ask-password",
    "--user",
    "--system",
    "--full",
    "--plain",
    "--quiet",
    "--all",
    "-l",
    "-q",
    "-a",
];

fn es_systemctl(argumentos: &[&str]) -> bool {
    let posicion = argumentos
        .iter()
        .take_while(|palabra| SYSTEMCTL_ANTES_DEL_VERBO.contains(palabra))
        .count();
    let Some((verbo, resto)) = argumentos[posicion..].split_first() else {
        return false;
    };
    if !SYSTEMCTL_VERBOS.contains(verbo) {
        return false;
    }
    resto.iter().all(|palabra| {
        if palabra.starts_with('-') {
            !SYSTEMCTL.rechaza(palabra)
        } else {
            // Una unidad no lleva `/`: con una ruta, `systemctl cat` lee el
            // fichero.
            !palabra.contains('/')
        }
    })
}

// ---------------------------------------------------------------------------
// docker y podman
// ---------------------------------------------------------------------------

fn es_contenedor(argumentos: &[&str]) -> bool {
    let Some((orden, resto)) = argumentos.split_first() else {
        return false;
    };
    match *orden {
        "ps" | "images" | "inspect" | "version" | "info" => CONTENEDOR.admite(resto),
        "logs" => CONTENEDOR_LOGS.admite(resto),
        "stats" => {
            // `--no-stream` exacto y una sola vez en forma corta: con
            // `--no-stream=false` (o dos formas) seguiría en continuo.
            resto.contains(&"--no-stream")
                && !resto
                    .iter()
                    .any(|palabra| palabra.starts_with("--no-stream="))
                && CONTENEDOR.admite(resto)
        }
        _ => false,
    }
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

    // ----- Regla 3: du -----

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
            "systemctl --failed",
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
            // El verbo ha de ir el primero (solo banderas inocuas delante).
            "systemctl -n 20 status nginx",
            "systemctl --lines=20 status nginx",
            "systemctl -t service status nginx",
            "systemctl --state running restart nginx",
            "systemctl --state status restart nginx",
            "systemctl -p status restart nginx",
            "systemctl -o json status nginx",
            "systemctl --type service list-units",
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
            "journalctl -oshort-iso",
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
            "journalctl --file=/var/log/journal/x.journal",
            "journalctl --directory=/var/log/journal",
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
            "journalctl --file=/x",
            "journalctl --fie",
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
