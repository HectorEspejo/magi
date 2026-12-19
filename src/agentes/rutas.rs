//! Rutas de los agentes: normalización, ficheros sensibles y rutas protegidas
//! (informe de la Fase 18, §7.4, y de la Fase 18b, §7.3).
//!
//! # Normalización
//!
//! [`normalizar`] deja la ruta en la forma única con la que se opera y se
//! compara: absoluta, o `~/…` (el home remoto, que resuelve el SFTP y que no se
//! expande aquí). Sin `..`, sin NUL ni caracteres de control, sin caracteres
//! invisibles o de formato (véase más abajo), de 4096 bytes como mucho, con las
//! barras repetidas juntadas y sin barra final salvo la raíz (`/`) y el propio
//! home (`~/`). Los componentes `.` se resuelven (se quitan: `/etc/./hosts` es
//! `/etc/hosts`), porque nunca cambian de directorio. Quien opere con una ruta
//! del agente debe usar **la normalizada**, no la pedida.
//!
//! # Clasificación
//!
//! [`clasificar`] mira la ruta pedida **y** la real (`realpath` por SFTP; para
//! un fichero que aún no existe, la real del directorio más el nombre) y se
//! queda con lo más restrictivo.
//!
//! - **Sensibles** (lo que se puede hacer con ellos lo decide el modo del host,
//!   `modos::sensibles_permitidos`: en *mirar* no se leen ni se escriben; en
//!   *con aprobación*, solo lo que aprueba la persona con `Ctrl+K`; con vía
//!   libre, sin preguntar. CONTRATO-S2-T6: hasta que la vía libre se enganche
//!   a la evaluación, un modo *libre* cuenta como *con aprobación*):
//!   - los patrones de `[archivos] avisar` aplicados al nombre del fichero (por
//!     defecto `.env*`, `*.pem`, `*.key` e `id_*`);
//!   - `/etc/shadow` y `/etc/gshadow`, y todo nombre de `/etc` que empiece por
//!     `shadow` o `gshadow` (las copias: `shadow-`, `shadow.bak`, `shadow~`…);
//!   - cualquier ruta **bajo** un directorio `.ssh/`;
//!   - la ampliación que decidió el desarrollador el 5 dic 2026 (véase
//!     `NOMBRES_SENSIBLES` y las demás constantes): credenciales y
//!     historiales por nombre de fichero, extensiones de almacenes de claves,
//!     directorios de credenciales de la nube y de GnuPG, `~/.docker/config.json`,
//!     `~/.config/gcloud/`, las claves privadas de `/etc/ssh`, `/etc/ssl/private/`,
//!     `/etc/wireguard/`, `/etc/security/opasswd` y `/proc/<pid>/environ`.
//! - **Protegidas** (ningún agente las escribe, en ningún modo: ni con
//!   aprobación ni con vía libre): cualquier ruta con un componente `.ssh`,
//!   todo componente que empiece por `authorized_keys`, `/etc/sudoers` y todo
//!   lo que hay bajo `/etc/sudoers.d/`, `/etc/passwd`, `/etc/group`,
//!   `/etc/shadow` y `/etc/gshadow`. La ampliación de sensibles **no** añade
//!   protegidas.
//!
//! La lista es fija. Ojo con lo que dice el veredicto: una ruta puede ser
//! protegida sin ser sensible (`/etc/passwd` se lee con normalidad, pero no se
//! escribe). Quien decide si se puede **leer** debe mirar
//! [`Clasificacion::sensible`] (o [`es_sensible`]); quien decide si se puede
//! **escribir**, [`Clasificacion::protegida`] y [`Clasificacion::sensible`].
//! El [`VeredictoRuta`] resume ambas cosas en la más restrictiva
//! (`Protegida > Sensible > Permitida`). Listar un directorio sensible sí se
//! puede, porque solo da nombres: eso lo decide quien llama.
//!
//! # Criterios propios (más estrictos que el informe, nunca más laxos)
//!
//! - **Falla cerrado.** [`clasificar`] normaliza la ruta pedida por su cuenta:
//!   si no se puede normalizar (vacía, relativa, con `..`, con NUL o caracteres
//!   de control, de más de 4096 bytes), o si la real viene y no es absoluta y
//!   normalizable, el veredicto es el más restrictivo (sensible **y**
//!   protegida). Con `~/` y un `..` no hay forma de saber hasta dónde sube
//!   (no se conoce el home): también es el más restrictivo. Un llamador que
//!   no normaliza, o que no trae la ruta real, nunca abre nada.
//! - **Los patrones por defecto no se apagan.** Los de
//!   `AVISO_POR_DEFECTO` (`archivos::sensibles`) se
//!   aplican siempre; la lista que llega por parámetro (`[archivos] avisar`)
//!   son los **adicionales** del usuario. Un patrón inválido se descarta solo
//!   él; hay un tope de [`MAX_PATRONES_ADICIONALES`] patrones y de
//!   [`MAX_BYTES_PATRON`] bytes por patrón (el exceso se descarta, nunca los
//!   de por defecto). Una lista vacía, con basura o enorme no quita ninguna
//!   protección.
//! - **Mayúsculas y minúsculas no cuentan**, y tampoco las formas Unicode que
//!   un sistema de ficheros insensible las igualaría (`.SSH`, `.ſsh`, el signo
//!   Kelvin en `authorized_Keys`): en macOS `~/.SSH/authorized_keys` es el
//!   fichero de siempre. Los patrones de `[archivos] avisar` también casan sin
//!   distinguir mayúsculas (`.ENV` es sensible). El precio son falsos
//!   positivos raros (`ID_notas.txt`).
//! - **Caracteres invisibles.** [`normalizar`] rechaza los caracteres de
//!   formato que suplantan la ruta a la vista o que algunos sistemas de
//!   ficheros (HFS+) ignoran al comparar nombres (marcas de dirección como
//!   U+202E, separadores de línea, ancho cero, etiquetas…). Y [`clasificar`]
//!   clasifica la ruta tal cual y también **sin** ellos, y se queda con lo más
//!   restrictivo: `/etc/sha\u{200b}dow` es `/etc/shadow` en HFS+.
//! - **Otros árboles hacia el mismo fichero.** Se quitan los prefijos que
//!   apuntan al mismo fichero y se reclasifica el resto: `/proc/<n|self|
//!   thread-self>/root/…` (y con `task/<n>/`), `/System/Volumes/Data/…` y
//!   `/private/…` (en macOS, `/etc` es `/private/etc`). `/proc/<id>/cwd` y
//!   `/proc/<id>/fd/*` no se pueden resolver sin `realpath`: son sensibles y
//!   protegidos.
//! - **Todo componente** que empiece por `authorized_keys` protege, no solo el
//!   nombre final: `/etc/ssh/authorized_keys/usuario` es un fichero de claves.
//! - **Alias inverso.** Las protegidas se detectan por el nombre, y un enlace
//!   las deja alcanzables por otro nombre: con `~/.ssh -> ~/dotfiles/ssh`, la
//!   ruta `~/dotfiles/ssh/config` no lleva ningún componente `.ssh`. Quien
//!   escribe resuelve en el host la ruta real de las raíces de
//!   [`RAICES_PROTEGIDAS_CON_ALIAS`] (`realpath`, solo si son directorios) y
//!   pregunta con [`cuelga_de_raiz_protegida`] si la real de lo que se escribe
//!   cuelga de alguna.

use std::borrow::Cow;

use globset::{Glob, GlobBuilder, GlobSet, GlobSetBuilder};

use crate::archivos::sensibles::AVISO_POR_DEFECTO;

/// Tope de una ruta, en bytes.
pub const MAX_BYTES_RUTA: usize = 4096;

/// Cuántos patrones adicionales de `[archivos] avisar` se tienen en cuenta. Con
/// decenas de miles, la construcción del conjunto falla entera: el exceso se
/// descarta (nunca los patrones por defecto).
pub const MAX_PATRONES_ADICIONALES: usize = 256;

/// Tope de un patrón adicional, en bytes. Uno más largo se descarta.
pub const MAX_BYTES_PATRON: usize = 256;

// ---------------------------------------------------------------------------
// Ampliación de sensibles
// ---------------------------------------------------------------------------

// DECISIÓN DEL DESARROLLADOR (5 dic 2026): el informe de la Fase 18 (§7.4)
// listaba solo los patrones de `[archivos] avisar`, `/etc/shadow`,
// `/etc/gshadow` y `.ssh/`. Una revisión adversarial demostró que un agente
// podía leer entera una lista de credenciales que no estaba ahí. Se añaden
// como sensibles (lo que se puede hacer con ellas lo decide el modo, como con
// las demás; NO se vuelven protegidas) las siguientes. Todo en minúsculas: se
// compara con `plegar`.

/// Nombres de fichero sensibles en cualquier directorio: credenciales de
/// herramientas y historiales de intérpretes.
const NOMBRES_SENSIBLES: &[&str] = &[
    // Credenciales.
    ".netrc",
    ".pgpass",
    ".git-credentials",
    ".npmrc",
    ".pypirc",
    ".htpasswd",
    ".my.cnf",
    ".s3cfg",
    ".boto",
    // Historiales (guardan contraseñas y tokens escritos en la línea de órdenes).
    ".bash_history",
    ".zsh_history",
    ".history",
    ".mysql_history",
    ".psql_history",
    ".python_history",
    ".node_repl_history",
    ".lesshst",
    ".rediscli_history",
];

/// Extensiones (con el punto) de almacenes de claves y de ficheros cifrados.
const EXTENSIONES_SENSIBLES: &[&str] = &[".p12", ".pfx", ".jks", ".kdbx", ".ppk", ".gpg"];

/// Directorios cuyo contenido es sensible, como `.ssh/` (el propio directorio
/// solo da nombres al listarse y no lo es).
const DIRECTORIOS_SENSIBLES: &[&str] = &[".aws", ".kube", ".gnupg", ".azure", ".password-store"];

// ---------------------------------------------------------------------------
// Caracteres invisibles
// ---------------------------------------------------------------------------

/// Caracteres de formato e invisibles que `normalizar` rechaza: suplantan la
/// ruta a la vista (marcas de dirección, U+202E) o desaparecen al comparar en
/// algunos sistemas de ficheros. Lista cerrada de la decisión del 5 dic 2026.
fn es_invisible(letra: char) -> bool {
    matches!(
        letra as u32,
        0x00AD
            | 0x061C
            | 0x180E
            | 0x200B..=0x200F
            | 0x2028..=0x202E
            | 0x2060..=0x2064
            | 0x2066..=0x206F
            | 0x3164
            | 0xFEFF
            | 0xFFF9..=0xFFFB
            | 0xE0000..=0xE007F
            | 0xE0100..=0xE01EF
    )
}

/// Lo que `clasificar` quita antes de comparar: los invisibles y, de forma
/// explícita, U+200C y U+200D (que HFS+ también ignora; hoy ya caen en el
/// rango de [`es_invisible`], pero esta función no depende de que siga así).
fn es_ignorado(letra: char) -> bool {
    es_invisible(letra) || letra == '\u{200c}' || letra == '\u{200d}'
}

fn quitar_ignorados(ruta: &str) -> Cow<'_, str> {
    if ruta.chars().any(es_ignorado) {
        Cow::Owned(ruta.chars().filter(|letra| !es_ignorado(*letra)).collect())
    } else {
        Cow::Borrowed(ruta)
    }
}

// ---------------------------------------------------------------------------
// Normalización
// ---------------------------------------------------------------------------

/// Comprueba la forma de la ruta y la parte en componentes (sin vacíos ni
/// `.`). Devuelve si es absoluta (si no, empieza por `~/` y los componentes
/// cuelgan del home) y los componentes. `admite_ignorados` deja pasar los
/// caracteres invisibles: lo usa la clasificación, que los quita aparte.
fn analizar(ruta: &str, admite_ignorados: bool) -> Result<(bool, Vec<&str>), String> {
    if ruta.len() > MAX_BYTES_RUTA {
        return Err(format!(
            "La ruta pasa de {MAX_BYTES_RUTA} bytes: usa una más corta."
        ));
    }
    if ruta.is_empty() {
        return Err(
            "La ruta está vacía: indica una ruta absoluta (por ejemplo /var/log/syslog) \
             o una que empiece por ~/."
                .to_string(),
        );
    }
    if ruta.contains('\0') {
        return Err("La ruta lleva un carácter NUL: quítalo.".to_string());
    }
    if ruta.chars().any(char::is_control) {
        return Err(
            "La ruta lleva caracteres de control (saltos de línea, tabuladores…): quítalos."
                .to_string(),
        );
    }
    if !admite_ignorados && ruta.chars().any(es_invisible) {
        return Err(
            "La ruta lleva caracteres invisibles o de formato (marcas de dirección, \
             espacios de ancho cero, separadores de línea…): quítalos."
                .to_string(),
        );
    }
    let absoluta = ruta.starts_with('/');
    let en_el_home = ruta.starts_with("~/");
    if !absoluta && !en_el_home {
        return Err(
            "La ruta debe ser absoluta (empezar por /) o empezar por ~/ para el directorio \
             del usuario en el host; las rutas relativas no se admiten."
                .to_string(),
        );
    }
    let resto = if en_el_home { &ruta[2..] } else { ruta };
    let mut partes: Vec<&str> = Vec::new();
    for parte in resto.split('/') {
        match parte {
            "" | "." => {}
            ".." => {
                return Err(
                    "La ruta lleva «..»: escribe la ruta completa ya resuelta, sin «..»."
                        .to_string(),
                );
            }
            nombre => partes.push(nombre),
        }
    }
    Ok((absoluta, partes))
}

/// Normaliza la ruta que pide un agente (véase el módulo). Los errores están
/// escritos para que el agente sepa qué hacer y no repiten la ruta.
pub fn normalizar(ruta: &str) -> Result<String, String> {
    let (absoluta, partes) = analizar(ruta, false)?;
    let cuerpo = partes.join("/");
    Ok(if absoluta {
        format!("/{cuerpo}")
    } else {
        format!("~/{cuerpo}")
    })
}

// ---------------------------------------------------------------------------
// Veredictos
// ---------------------------------------------------------------------------

/// Lo más restrictivo que se sabe de una ruta (o de la pareja pedida y real).
/// Se ordenan de menos a más restrictivo: `Permitida < Sensible < Protegida`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum VeredictoRuta {
    /// Nada la restringe.
    Permitida,
    /// En *mirar* no se lee ni se escribe; en *con aprobación*, solo con la
    /// aprobación de la persona.
    Sensible,
    /// Ningún agente la escribe, en ningún modo.
    Protegida,
}

/// Las dos propiedades por separado: una ruta puede ser protegida sin ser
/// sensible (`/etc/passwd`: se lee, no se escribe) y al revés (`.env`: en
/// *con aprobación* se escribe con su diff, aprobado).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Clasificacion {
    /// En *mirar* no se lee ni se escribe; en *con aprobación*, solo con la
    /// aprobación de la persona.
    pub sensible: bool,
    /// Ningún agente la escribe, en ningún modo.
    pub protegida: bool,
}

/// El veredicto cuando no se puede decir nada con seguridad: todo a la vez.
const MAS_RESTRICTIVA: Clasificacion = Clasificacion {
    sensible: true,
    protegida: true,
};

impl Clasificacion {
    /// Resume las dos propiedades en la más restrictiva.
    pub fn veredicto(self) -> VeredictoRuta {
        if self.protegida {
            VeredictoRuta::Protegida
        } else if self.sensible {
            VeredictoRuta::Sensible
        } else {
            VeredictoRuta::Permitida
        }
    }

    fn unir(self, otra: Clasificacion) -> Clasificacion {
        Clasificacion {
            sensible: self.sensible || otra.sensible,
            protegida: self.protegida || otra.protegida,
        }
    }
}

/// Veredicto de una ruta pedida y, si se conoce, su ruta real (`realpath`):
/// el más restrictivo de los dos. `patrones_adicionales` son los de
/// `[archivos] avisar` del usuario: se suman siempre a los de por defecto
/// (véase el módulo). Una pedida que no se pueda normalizar, o una real que
/// no sea absoluta y normalizable, dan el veredicto más restrictivo.
pub fn clasificar(
    pedida: &str,
    real: Option<&str>,
    patrones_adicionales: &[String],
) -> VeredictoRuta {
    clasificar_ambas(pedida, real, patrones_adicionales).veredicto()
}

/// Como [`clasificar`], pero con las dos propiedades por separado.
pub fn clasificar_ambas(
    pedida: &str,
    real: Option<&str>,
    patrones_adicionales: &[String],
) -> Clasificacion {
    let patrones = compilar_patrones(patrones_adicionales);
    let mut total = clasificar_ruta(pedida, false, &patrones);
    if let Some(real) = real {
        total = total.unir(clasificar_ruta(real, true, &patrones));
    }
    total
}

/// `true` si la ruta (una sola, sin mirar su real) es sensible.
pub fn es_sensible(ruta: &str, patrones_adicionales: &[String]) -> bool {
    clasificar_ruta(ruta, false, &compilar_patrones(patrones_adicionales)).sensible
}

/// `true` si la ruta (una sola, sin mirar su real) es protegida.
pub fn es_protegida(ruta: &str) -> bool {
    // Los patrones solo deciden lo sensible: aquí no hacen falta.
    clasificar_ruta(ruta, false, &GlobSet::empty()).protegida
}

/// Directorios protegidos que otro nombre puede alcanzar si son (o cuelgan de)
/// un enlace: `~/.ssh` (los gestores de dotfiles lo enlazan a `~/dotfiles/ssh`)
/// y `/etc/sudoers.d`. Con `~/` se resuelve con el home del host. Quien escribe
/// resuelve su ruta real en el host y usa [`cuelga_de_raiz_protegida`].
pub const RAICES_PROTEGIDAS_CON_ALIAS: &[&str] = &["~/.ssh", "/etc/sudoers.d"];

/// Los componentes (plegados) de una ruta real absoluta, con la forma tal cual y
/// también sin los caracteres que algunos sistemas de ficheros ignoran.
fn componentes_reales(ruta: &str) -> Vec<Vec<String>> {
    let mut formas = vec![ruta.to_string()];
    let sin_ignorados = quitar_ignorados(ruta);
    if sin_ignorados != ruta {
        formas.push(sin_ignorados.into_owned());
    }
    formas
        .iter()
        .filter_map(|forma| match analizar(forma, true) {
            Ok((true, partes)) => Some(partes.into_iter().map(plegar).collect()),
            _ => None,
        })
        .collect()
}

/// `true` si la ruta real `real` es una de las raíces (ya resueltas con
/// `realpath` en el host) o cuelga de ella: se escribe en un directorio
/// protegido por otro nombre. Una ruta que no se pueda analizar no cuelga de
/// nada (quien llama la ha clasificado antes: una real irregular ya sale como la
/// más restrictiva); una raíz vacía (`/`) se ignora.
pub fn cuelga_de_raiz_protegida(real: &str, raices_reales: &[String]) -> bool {
    let candidatas = componentes_reales(real);
    raices_reales.iter().any(|raiz| {
        componentes_reales(raiz)
            .into_iter()
            .filter(|raiz| !raiz.is_empty())
            .any(|raiz| {
                candidatas
                    .iter()
                    .any(|candidata| candidata.starts_with(&raiz))
            })
    })
}

// ---------------------------------------------------------------------------
// Detalle
// ---------------------------------------------------------------------------

/// Nombre en la forma que se compara: minúsculas y el pliegue de `ſ` (la «s»
/// larga) que un sistema de ficheros insensible también iguala con `s`.
fn plegar(nombre: &str) -> String {
    nombre
        .chars()
        .flat_map(char::to_lowercase)
        .map(|letra| if letra == '\u{17f}' { 's' } else { letra })
        .collect()
}

fn es_numero(texto: &str) -> bool {
    !texto.is_empty() && texto.bytes().all(|byte| byte.is_ascii_digit())
}

/// Lo que va tras `/proc/` y nombra un proceso o un hilo.
fn es_id_de_proceso(texto: &str) -> bool {
    texto == "self" || texto == "thread-self" || es_numero(texto)
}

/// Qué queda de una ruta absoluta tras quitar los prefijos que llevan a otro
/// árbol con los mismos ficheros.
enum Destino<'a> {
    /// Lo que cuelga de la raíz «de verdad».
    Resto(&'a [String]),
    /// Lleva a un sitio que no se puede saber sin `realpath`.
    Irresoluble,
}

/// Quita (las veces que haga falta, una sola pasada) los prefijos que apuntan
/// al mismo fichero que otra ruta: `/private` (macOS: `/etc` es
/// `/private/etc`), `/System/Volumes/Data` (macOS) y `/proc/<id>/root` (con
/// `task/<n>/` o sin él). `/proc/<id>/cwd` y `/proc/<id>/fd/*` no se pueden
/// resolver sin `realpath`.
fn quitar_prefijos_de_otro_arbol(absoluta: bool, partes: &[String]) -> Destino<'_> {
    if !absoluta {
        return Destino::Resto(partes);
    }
    let mut resto = partes;
    loop {
        match resto {
            [privado, tras @ ..] if privado == "private" => resto = tras,
            [sistema, volumenes, datos, tras @ ..]
                if sistema == "system" && volumenes == "volumes" && datos == "data" =>
            {
                resto = tras;
            }
            [proc, id, cola @ ..] if proc == "proc" && es_id_de_proceso(id) => {
                let cola = match cola {
                    [tarea, numero, tras @ ..] if tarea == "task" && es_numero(numero) => tras,
                    _ => cola,
                };
                match cola {
                    [raiz, tras @ ..] if raiz == "root" => resto = tras,
                    [directorio, ..] if directorio == "cwd" => return Destino::Irresoluble,
                    [directorio, _, ..] if directorio == "fd" => return Destino::Irresoluble,
                    _ => return Destino::Resto(resto),
                }
            }
            _ => return Destino::Resto(resto),
        }
    }
}

/// Lo que cuelga de `/etc`, si la ruta es absoluta y empieza por ahí (el
/// `/private` de macOS ya se ha quitado).
fn tras_etc(absoluta: bool, partes: &[String]) -> Option<&[String]> {
    if !absoluta {
        return None;
    }
    match partes.split_first() {
        Some((primera, resto)) if primera == "etc" => Some(resto),
        _ => None,
    }
}

fn glob_de(patron: &str) -> Option<Glob> {
    GlobBuilder::new(patron).case_insensitive(true).build().ok()
}

fn construir<'a>(globs: impl IntoIterator<Item = &'a Glob>) -> Option<GlobSet> {
    let mut constructor = GlobSetBuilder::new();
    for glob in globs {
        constructor.add(glob.clone());
    }
    constructor.build().ok()
}

/// El conjunto de patrones sobre nombres de fichero: **siempre** los de por
/// defecto, más los adicionales del usuario que valgan (véase el módulo). Un
/// patrón inválido se descarta solo él.
fn compilar_patrones(adicionales: &[String]) -> GlobSet {
    let por_defecto: Vec<Glob> = AVISO_POR_DEFECTO
        .iter()
        .filter_map(|patron| glob_de(patron))
        .collect();
    let mut propios: Vec<Glob> = Vec::new();
    for patron in adicionales {
        if propios.len() >= MAX_PATRONES_ADICIONALES {
            break;
        }
        let patron = patron.trim();
        if patron.is_empty() || patron.len() > MAX_BYTES_PATRON {
            continue;
        }
        if let Some(glob) = glob_de(patron) {
            propios.push(glob);
        }
    }
    if let Some(conjunto) = construir(por_defecto.iter().chain(&propios)) {
        return conjunto;
    }
    // Camino raro (con los topes no debería darse): el conjunto entero no
    // compila. Se descarta lo que no compile solo y, si aun así falla, los
    // adicionales; los de por defecto se conservan siempre.
    let buenos: Vec<&Glob> = propios
        .iter()
        .filter(|glob| construir([*glob]).is_some())
        .collect();
    construir(por_defecto.iter().chain(buenos))
        .or_else(|| construir(&por_defecto))
        .unwrap_or_else(GlobSet::empty)
}

fn protegida_por_componentes(absoluta: bool, partes: &[String]) -> bool {
    if partes
        .iter()
        .any(|parte| parte == ".ssh" || parte.starts_with("authorized_keys"))
    {
        return true;
    }
    match tras_etc(absoluta, partes).and_then(|resto| resto.first()) {
        Some(primera) => matches!(
            primera.as_str(),
            "sudoers" | "sudoers.d" | "passwd" | "group" | "shadow" | "gshadow"
        ),
        None => false,
    }
}

/// Lo sensible que cuelga de `/etc` (véase el módulo).
fn sensible_en_etc(absoluta: bool, partes: &[String]) -> bool {
    let Some(resto) = tras_etc(absoluta, partes) else {
        return false;
    };
    match resto {
        // `shadow` y `gshadow` y sus copias (`shadow-`, `shadow.bak`, `shadow~`…).
        [primera, ..] if primera.starts_with("shadow") || primera.starts_with("gshadow") => true,
        // Las claves privadas del host de OpenSSH; las públicas (`.pub`) no.
        [ssh, nombre, ..]
            if ssh == "ssh" && nombre.starts_with("ssh_host_") && !nombre.ends_with(".pub") =>
        {
            true
        }
        // `/etc/ssl/private/` y lo que cuelga de él (el directorio solo da nombres).
        [ssl, privado, _, ..] if ssl == "ssl" && privado == "private" => true,
        // `/etc/wireguard/` y lo que cuelga de él.
        [wireguard, _, ..] if wireguard == "wireguard" => true,
        [seguridad, opasswd, ..] if seguridad == "security" && opasswd == "opasswd" => true,
        _ => false,
    }
}

/// `/proc/<número|self|thread-self>/environ` (con `task/<n>/` o sin él): el
/// entorno de un proceso lleva secretos.
fn sensible_en_proc(absoluta: bool, partes: &[String]) -> bool {
    if !absoluta {
        return false;
    }
    match partes {
        [proc, id, entorno] => proc == "proc" && es_id_de_proceso(id) && entorno == "environ",
        [proc, id, tarea, numero, entorno] => {
            proc == "proc"
                && es_id_de_proceso(id)
                && tarea == "task"
                && es_numero(numero)
                && entorno == "environ"
        }
        _ => false,
    }
}

fn sensible_por_componentes(absoluta: bool, partes: &[String], patrones: &GlobSet) -> bool {
    let Some((nombre, ancestros)) = partes.split_last() else {
        return false;
    };
    // Cualquier ruta bajo un directorio `.ssh/` o de credenciales (el propio
    // directorio solo da nombres al listarse).
    if ancestros
        .iter()
        .any(|parte| parte == ".ssh" || DIRECTORIOS_SENSIBLES.contains(&parte.as_str()))
    {
        return true;
    }
    // `~/.config/gcloud/` y lo que cuelga de él.
    if ancestros
        .windows(2)
        .any(|par| par[0] == ".config" && par[1] == "gcloud")
    {
        return true;
    }
    // `~/.docker/config.json` (lleva las credenciales de los registros).
    if partes
        .windows(2)
        .any(|par| par[0] == ".docker" && par[1] == "config.json")
    {
        return true;
    }
    if sensible_en_etc(absoluta, partes) || sensible_en_proc(absoluta, partes) {
        return true;
    }
    let nombre = nombre.as_str();
    if NOMBRES_SENSIBLES.contains(&nombre)
        || EXTENSIONES_SENSIBLES
            .iter()
            .any(|extension| nombre.ends_with(extension))
    {
        return true;
    }
    // Los patrones de `[archivos] avisar` van contra el nombre del fichero.
    patrones.is_match(nombre)
}

/// Clasifica una forma concreta de la ruta (la pedida o la real, con o sin
/// invisibles). Si no se puede normalizar, el veredicto más restrictivo.
fn clasificar_forma(ruta: &str, patrones: &GlobSet) -> Clasificacion {
    let Ok((absoluta, partes)) = analizar(ruta, true) else {
        return MAS_RESTRICTIVA;
    };
    let plegadas: Vec<String> = partes.into_iter().map(plegar).collect();
    match quitar_prefijos_de_otro_arbol(absoluta, &plegadas) {
        Destino::Irresoluble => MAS_RESTRICTIVA,
        Destino::Resto(resto) => Clasificacion {
            sensible: sensible_por_componentes(absoluta, resto, patrones),
            protegida: protegida_por_componentes(absoluta, resto),
        },
    }
}

/// Clasifica una ruta tal cual y también sin los caracteres que algunos
/// sistemas de ficheros ignoran, y se queda con lo más restrictivo.
/// `solo_absoluta` es para la ruta real, que nunca es `~/…`.
fn clasificar_ruta(ruta: &str, solo_absoluta: bool, patrones: &GlobSet) -> Clasificacion {
    // Antes de mirar nada: el tope y la forma de la real cuestan poco.
    if ruta.len() > MAX_BYTES_RUTA || (solo_absoluta && !ruta.starts_with('/')) {
        return MAS_RESTRICTIVA;
    }
    let tal_cual = clasificar_forma(ruta, patrones);
    let sin_ignorados = quitar_ignorados(ruta);
    if sin_ignorados == ruta {
        return tal_cual;
    }
    tal_cual.unir(clasificar_forma(&sin_ignorados, patrones))
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::archivos::sensibles::AVISO_POR_DEFECTO;

    fn por_defecto() -> Vec<String> {
        AVISO_POR_DEFECTO.iter().map(|p| p.to_string()).collect()
    }

    fn veredicto(pedida: &str) -> VeredictoRuta {
        clasificar(pedida, None, &por_defecto())
    }

    fn permitida(ruta: &str) {
        assert_eq!(
            veredicto(ruta),
            VeredictoRuta::Permitida,
            "debería ser permitida: {ruta:?}"
        );
    }

    fn sensible(ruta: &str) {
        assert_eq!(
            veredicto(ruta),
            VeredictoRuta::Sensible,
            "debería ser sensible (y no protegida): {ruta:?}"
        );
    }

    fn protegida(ruta: &str) {
        assert_eq!(
            veredicto(ruta),
            VeredictoRuta::Protegida,
            "debería ser protegida: {ruta:?}"
        );
    }

    fn ok(ruta: &str) -> String {
        normalizar(ruta).unwrap_or_else(|error| panic!("{ruta:?} debería normalizarse: {error}"))
    }

    fn error(ruta: &str) -> String {
        match normalizar(ruta) {
            Ok(normalizada) => panic!("{ruta:?} debería rechazarse, dio {normalizada:?}"),
            Err(mensaje) => mensaje,
        }
    }

    // ----- Normalización -----

    #[test]
    fn rutas_absolutas_y_del_home_se_dejan_igual() {
        assert_eq!(ok("/"), "/");
        assert_eq!(ok("/etc/hosts"), "/etc/hosts");
        assert_eq!(ok("/var/log/syslog"), "/var/log/syslog");
        assert_eq!(ok("~/"), "~/");
        assert_eq!(ok("~/notas.txt"), "~/notas.txt");
        assert_eq!(ok("~/a/b/c"), "~/a/b/c");
    }

    #[test]
    fn el_home_no_se_expande() {
        assert!(ok("~/x").starts_with("~/"));
        assert!(!ok("~/x").contains("/home/"));
    }

    #[test]
    fn junta_las_barras_repetidas() {
        assert_eq!(ok("//etc///passwd"), "/etc/passwd");
        assert_eq!(ok("/etc//shadow"), "/etc/shadow");
        assert_eq!(ok("/a//b///c////d"), "/a/b/c/d");
        assert_eq!(ok("///"), "/");
        assert_eq!(ok("//"), "/");
        assert_eq!(ok("~//a//b"), "~/a/b");
        assert_eq!(ok("~//"), "~/");
        assert_eq!(ok("~///"), "~/");
    }

    #[test]
    fn quita_la_barra_final_salvo_la_raiz_y_el_home() {
        assert_eq!(ok("/etc/"), "/etc");
        assert_eq!(ok("/etc///"), "/etc");
        assert_eq!(ok("/var/log/"), "/var/log");
        assert_eq!(ok("~/a/"), "~/a");
        assert_eq!(ok("/"), "/");
        assert_eq!(ok("~/"), "~/");
    }

    #[test]
    fn resuelve_los_componentes_punto() {
        assert_eq!(ok("/etc/./hosts"), "/etc/hosts");
        assert_eq!(ok("/./etc"), "/etc");
        assert_eq!(ok("/etc/."), "/etc");
        assert_eq!(ok("/etc/./././shadow"), "/etc/shadow");
        assert_eq!(ok("/."), "/");
        assert_eq!(ok("~/./a"), "~/a");
        assert_eq!(ok("~/."), "~/");
        assert_eq!(ok("/etc/.//shadow"), "/etc/shadow");
    }

    #[test]
    fn un_nombre_con_puntos_no_es_el_punto_punto() {
        assert_eq!(ok("/a/..b/c"), "/a/..b/c");
        assert_eq!(ok("/a/b../c"), "/a/b../c");
        assert_eq!(ok("/a/.../c"), "/a/.../c");
        assert_eq!(ok("/a/a..b"), "/a/a..b");
        assert_eq!(ok("/a/.hidden"), "/a/.hidden");
        assert_eq!(ok("/a/..."), "/a/...");
        assert_eq!(ok("~/..a"), "~/..a");
    }

    #[test]
    fn rechaza_el_punto_punto_en_cualquier_sitio() {
        for ruta in [
            "/..",
            "/../etc/passwd",
            "/a/../b",
            "/a/b/..",
            "/a/b/../",
            "/a/../../b",
            "/a/..//b",
            "/a/./../b",
            "~/..",
            "~/../x",
            "~/a/../b",
            "//..//",
        ] {
            let mensaje = error(ruta);
            assert!(mensaje.contains(".."), "{mensaje}");
        }
    }

    #[test]
    fn rechaza_nul_y_caracteres_de_control() {
        for ruta in [
            "/etc/passwd\0",
            "/etc/pass\0wd",
            "\0/etc/passwd",
            "/etc/\0",
            "~/\0",
            "/a/\n/b",
            "/a\nb",
            "/a\rb",
            "/a\tb",
            "/a\u{1b}[31mb",
            "/a\u{7f}b",
            "/a\u{85}b",
            "/a\u{9b}b",
            "/a\u{b}b",
        ] {
            let mensaje = error(ruta);
            assert!(
                mensaje.contains("NUL") || mensaje.contains("control"),
                "{mensaje}"
            );
        }
    }

    #[test]
    fn solo_absolutas_o_con_tilde_barra() {
        for ruta in [
            "",
            "..",
            "etc/passwd",
            "a",
            "./a",
            "./etc",
            "~",
            "~usuario/x",
            "~usuario",
            "~~/x",
            "\\etc\\passwd",
            " /etc/passwd",
            "$HOME/x",
            "C:/x",
            "file:///etc/passwd",
            "-x",
        ] {
            let mensaje = error(ruta);
            assert!(!mensaje.is_empty());
        }
    }

    #[test]
    fn los_errores_dicen_que_puede_hacer_el_agente_y_no_repiten_la_ruta() {
        assert!(error("").contains("absoluta"));
        assert!(error("relativa/x").contains("absoluta"));
        assert!(error("relativa/x").contains("~/"));
        assert!(error("~").contains("~/"));
        assert!(error("/a/../b").contains("sin «..»"));
        assert!(error(&format!("/{}", "a".repeat(5000))).contains("4096"));
        assert!(error("/a\0b").contains("NUL"));
        // La ruta pedida no vuelve en el mensaje (puede llevar de todo).
        assert!(!error("/secreto/../ñ").contains("secreto"));
        assert!(!error("secreto/x").contains("secreto"));
    }

    #[test]
    fn el_limite_de_4096_bytes() {
        let justo = format!("/{}", "a".repeat(MAX_BYTES_RUTA - 1));
        assert_eq!(justo.len(), 4096);
        assert_eq!(ok(&justo), justo);
        let pasado = format!("/{}", "a".repeat(MAX_BYTES_RUTA));
        assert_eq!(pasado.len(), 4097);
        assert!(error(&pasado).contains("4096"));
        // El límite es de bytes, no de caracteres.
        let con_acentos = format!("/{}", "é".repeat(2048));
        assert_eq!(con_acentos.len(), 4097);
        assert!(error(&con_acentos).contains("4096"));
        let con_acentos_justo = format!("/{}", "é".repeat(2047));
        assert_eq!(con_acentos_justo.len(), 4095);
        assert_eq!(ok(&con_acentos_justo), con_acentos_justo);
        // Con el home también.
        let home = format!("~/{}", "a".repeat(MAX_BYTES_RUTA - 2));
        assert_eq!(home.len(), 4096);
        assert_eq!(ok(&home), home);
        assert!(error(&format!("{home}a")).contains("4096"));
    }

    #[test]
    fn texto_enorme_no_hace_nada_raro() {
        assert!(normalizar(&"/a".repeat(10_000_000)).is_err());
        assert!(normalizar(&"/".repeat(10_000_000)).is_err());
        assert!(normalizar(&"é".repeat(10_000_000)).is_err());
        // Un montón de barras que cabe en el tope se junta sin más.
        assert_eq!(ok(&"/".repeat(4000)), "/");
    }

    #[test]
    fn unicode_y_espacios_son_nombres_validos() {
        assert_eq!(ok("/home/usuario/ñandú.txt"), "/home/usuario/ñandú.txt");
        assert_eq!(ok("/srv/日本語/文書"), "/srv/日本語/文書");
        assert_eq!(
            ok("/home/usuario/mis docs/a b.txt"),
            "/home/usuario/mis docs/a b.txt"
        );
        assert_eq!(ok("~/mis docs//a b.txt/"), "~/mis docs/a b.txt");
        // Cadenas con apariencia de «..» no lo son.
        assert_eq!(ok("/a/\u{2025}/b"), "/a/\u{2025}/b");
        assert_eq!(ok("/a/\u{ff0e}\u{ff0e}/b"), "/a/\u{ff0e}\u{ff0e}/b");
    }

    #[test]
    fn la_normalizacion_es_idempotente() {
        for ruta in [
            "/",
            "//a//b/",
            "/a/./b",
            "~/",
            "~//a/./b//",
            "/etc//shadow",
            "/home/usuario/ñ/",
        ] {
            let una = ok(ruta);
            assert_eq!(ok(&una), una, "{ruta:?}");
        }
    }

    // ----- Sensibles -----

    #[test]
    fn los_patrones_por_defecto_son_sensibles_por_el_nombre() {
        for ruta in [
            "/srv/app/.env",
            "/srv/app/.env.production",
            "/srv/app/.env.local",
            "/srv/app/.envrc",
            "~/.env",
            "/.env",
            "/etc/ssl/private/servidor.pem",
            "/etc/ssl/private/servidor.key",
            "/srv/app/clave.pem",
            "/srv/app/a.b.key",
            "/home/usuario/id_rsa",
            "/home/usuario/id_ed25519",
            "/home/usuario/id_rsa.pub",
            "/srv/app/id_loquesea",
            "/srv/app/id_",
            "~/proyecto/.env",
        ] {
            sensible(ruta);
        }
    }

    #[test]
    fn los_patrones_no_distinguen_mayusculas() {
        for ruta in [
            "/srv/app/.ENV",
            "/srv/app/.Env.production",
            "/srv/app/CLAVE.PEM",
            "/srv/app/Servidor.Key",
            "/home/usuario/ID_RSA",
            "/home/usuario/Id_Ed25519",
        ] {
            sensible(ruta);
        }
    }

    #[test]
    fn falsos_positivos_de_los_patrones() {
        for ruta in [
            "/srv/app/envio.txt",
            "/srv/app/env",
            "/srv/app/environment",
            "/home/usuario/ssh-notas.txt",
            "/home/usuario/idea.txt",
            "/home/usuario/id.txt",
            "/home/usuario/id",
            "/home/usuario/mid_rsa",
            "/srv/app/key.txt",
            "/srv/app/monkey",
            "/srv/app/pemfile",
            "/srv/app/pem",
            "/srv/app/clave.pem.txt",
            "/srv/app/clave.key.bak",
            "/srv/app/donkey.json",
            "/var/log/syslog",
            "/etc/hosts",
            "/",
        ] {
            permitida(ruta);
        }
        // `.env*` cubre cualquier nombre que empiece por `.env`.
        sensible("/srv/app/.environment");
    }

    #[test]
    fn solo_cuenta_el_nombre_del_fichero_no_los_directorios() {
        // Un directorio con nombre sensible no hace sensible lo que cuelga.
        permitida("/srv/app/.env.d/lista.txt");
        permitida("/srv/id_rsa/lista.txt");
        permitida("/srv/claves.pem/lista.txt");
        // El propio directorio sí, por su nombre.
        sensible("/srv/app/.env.d");
    }

    #[test]
    fn los_patrones_adicionales_llegan_por_parametro_y_se_suman_a_los_de_por_defecto() {
        // Antes de la corrección, la lista del parámetro sustituía a los de por
        // defecto: con estos dos, `.env`, `id_rsa` y `a.pem` quedaban permitidos.
        let propios = vec!["*.secreto".to_string(), "token*".to_string()];
        for (ruta, esperado) in [
            ("/srv/app/a.secreto", VeredictoRuta::Sensible),
            ("/srv/app/TOKEN.txt", VeredictoRuta::Sensible),
            ("/srv/app/token", VeredictoRuta::Sensible),
            ("/srv/app/.env", VeredictoRuta::Sensible),
            ("/srv/app/id_rsa", VeredictoRuta::Sensible),
            ("/srv/app/a.pem", VeredictoRuta::Sensible),
            ("/srv/app/otro.txt", VeredictoRuta::Permitida),
        ] {
            assert_eq!(clasificar(ruta, None, &propios), esperado, "{ruta}");
        }
    }

    #[test]
    fn sin_patrones_adicionales_quedan_los_de_por_defecto_y_las_reglas_fijas() {
        let ninguno: Vec<String> = Vec::new();
        assert_eq!(
            clasificar("/srv/app/.env", None, &ninguno),
            VeredictoRuta::Sensible
        );
        assert_eq!(
            clasificar("/etc/shadow", None, &ninguno),
            VeredictoRuta::Protegida
        );
        assert_eq!(
            clasificar("/home/usuario/.ssh/id_rsa", None, &ninguno),
            VeredictoRuta::Protegida
        );
        assert!(es_sensible("/etc/shadow", &ninguno));
        assert!(es_sensible("/home/usuario/.ssh/config", &ninguno));
        assert!(es_sensible("/srv/app/.env", &ninguno));
        assert!(!es_sensible("/srv/app/notas.txt", &ninguno));
    }

    #[test]
    fn un_patron_invalido_se_descarta_sin_romper_los_demas() {
        let patrones = vec![
            "[abc".to_string(),
            "".to_string(),
            "   ".to_string(),
            "{a,".to_string(),
            "*.secreto".to_string(),
        ];
        assert_eq!(
            clasificar("/srv/app/a.secreto", None, &patrones),
            VeredictoRuta::Sensible
        );
        assert_eq!(
            clasificar("/srv/app/otro", None, &patrones),
            VeredictoRuta::Permitida
        );
    }

    #[test]
    fn un_patron_con_espacios_se_recorta() {
        let patrones = vec!["  *.secreto  ".to_string()];
        assert_eq!(
            clasificar("/srv/app/a.secreto", None, &patrones),
            VeredictoRuta::Sensible
        );
    }

    #[test]
    fn etc_shadow_y_gshadow_son_sensibles_y_protegidas() {
        for ruta in ["/etc/shadow", "/etc/gshadow"] {
            protegida(ruta);
            let c = clasificar_ambas(ruta, None, &por_defecto());
            assert!(c.sensible && c.protegida, "{ruta}");
        }
    }

    #[test]
    fn las_copias_de_shadow_son_sensibles() {
        for ruta in ["/etc/shadow-", "/etc/gshadow-"] {
            sensible(ruta);
        }
    }

    #[test]
    fn bajo_ssh_es_sensible_y_protegida() {
        for ruta in [
            "/home/usuario/.ssh/id_rsa",
            "/home/usuario/.ssh/config",
            "/home/usuario/.ssh/known_hosts",
            "/home/usuario/.ssh/authorized_keys",
            "/home/usuario/.ssh/notas.txt",
            "/home/usuario/.ssh/dir/dentro/de/otro",
            "/root/.ssh/id_ed25519",
            "~/.ssh/config",
            "~/.ssh/authorized_keys",
            "/.ssh/x",
        ] {
            protegida(ruta);
            let c = clasificar_ambas(ruta, None, &por_defecto());
            assert!(c.sensible, "debería ser sensible: {ruta}");
            assert!(c.protegida, "debería ser protegida: {ruta}");
        }
    }

    #[test]
    fn el_propio_directorio_ssh_es_protegido_pero_listable() {
        for ruta in [
            "/home/usuario/.ssh",
            "/home/usuario/.ssh/",
            "~/.ssh",
            "/.ssh",
        ] {
            let c = clasificar_ambas(ruta, None, &por_defecto());
            assert!(c.protegida, "{ruta}");
            // «Bajo .ssh/»: el directorio mismo solo da nombres al listarse.
            assert!(!c.sensible, "{ruta}");
        }
    }

    // ----- Protegidas -----

    #[test]
    fn authorized_keys_en_cualquier_sitio_es_protegido() {
        for ruta in [
            "/home/usuario/authorized_keys",
            "/home/usuario/authorized_keys2",
            "/home/usuario/authorized_keys.bak",
            "/etc/ssh/authorized_keys/usuario",
            "/etc/ssh/authorized_keys.d/usuario",
            "/srv/authorized_keys",
            "~/authorized_keys",
            "/Authorized_Keys",
            "/AUTHORIZED_KEYS",
        ] {
            protegida(ruta);
        }
    }

    #[test]
    fn authorized_keys_solo_si_el_componente_empieza_asi() {
        for ruta in [
            "/home/usuario/mis_authorized_keys",
            "/home/usuario/no-authorized_keys",
            "/home/usuario/authorized-keys",
            "/home/usuario/authorizedkeys",
            "/home/usuario/authorized_key",
            "/home/usuario/authorised_keys",
            "/home/usuario/claves-autorizadas",
        ] {
            permitida(ruta);
        }
    }

    #[test]
    fn sudoers_y_lo_que_cuelga_de_sudoers_d_son_protegidos() {
        for ruta in [
            "/etc/sudoers",
            "/etc/sudoers.d",
            "/etc/sudoers.d/",
            "/etc/sudoers.d/90-usuario",
            "/etc/sudoers.d/a/b",
            "/etc/sudoers.d/README",
            "/etc/sudoers.d/.oculto",
        ] {
            protegida(ruta);
        }
    }

    #[test]
    fn sudoers_no_se_lee_como_sensible_salvo_que_lo_sea_por_otra_regla() {
        // Protegida (no se escribe) pero legible: no hay regla de lectura.
        let c = clasificar_ambas("/etc/sudoers", None, &por_defecto());
        assert!(c.protegida);
        assert!(!c.sensible);
        let c = clasificar_ambas("/etc/passwd", None, &por_defecto());
        assert!(c.protegida);
        assert!(!c.sensible);
        assert!(!es_sensible("/etc/passwd", &por_defecto()));
        assert!(es_protegida("/etc/passwd"));
    }

    #[test]
    fn passwd_group_shadow_y_gshadow_son_protegidos() {
        for ruta in ["/etc/passwd", "/etc/group", "/etc/shadow", "/etc/gshadow"] {
            protegida(ruta);
        }
    }

    #[test]
    fn falsos_positivos_de_las_protegidas() {
        for ruta in [
            // No cuelga de sudoers.d.
            "/etc/sudoers.d.bak",
            "/etc/sudoers.d.bak/x",
            "/etc/sudoersx",
            "/etc/sudoers-viejo",
            "/etc/sudoers.bak",
            "/etc/sudo.conf",
            "/etc/sudo",
            "/etc/sudo_logsrvd.conf",
            // Vecinos de passwd, group y shadow.
            "/etc/passwd-",
            "/etc/passwd.bak",
            "/etc/passwdx",
            "/etc/group-",
            "/etc/groups",
            "/etc/group.bak",
            // (`/etc/shadowx` y `/etc/gshadowx` ya no están aquí: todo nombre
            // de /etc que empieza por `shadow` o `gshadow` es sensible.)
            // Nombres que se parecen a .ssh.
            "/home/usuario/ssh-notas.txt",
            "/home/usuario/.sshrc",
            "/home/usuario/.ssh2/x",
            "/home/usuario/.ssh_config",
            "/home/usuario/ssh/config",
            "/home/usuario/.ssh-viejo/x",
            "/home/usuario/x.ssh/config",
            "/home/usuario/mi.ssh",
            "/etc/ssh/sshd_config",
            "/etc/ssh/ssh_config",
            // Rutas con los mismos nombres fuera de /etc.
            "/srv/etc/passwd",
            "/srv/etc/shadow",
            "/home/usuario/etc/sudoers",
            "/home/usuario/passwd",
            "/srv/app/shadow",
            "/usr/etc/shadow",
            "/etcetera/shadow",
            "/srv/envio.txt",
            "/srv/app/envio.txt",
        ] {
            permitida(ruta);
        }
    }

    #[test]
    fn rutas_con_trampas_de_forma() {
        for ruta in [
            // Barras repetidas, puntos y barra final.
            "/etc//shadow",
            "//etc/shadow",
            "/etc///shadow",
            "/etc/./shadow",
            "/./etc/shadow",
            "/etc/shadow/",
            "/etc/shadow/.",
            "//etc//./sudoers.d//x",
            "/etc//passwd",
            "/home/usuario/.ssh//authorized_keys",
            "/home/usuario/./.ssh/./authorized_keys",
            "/home/usuario//.ssh//",
            "~//.ssh//authorized_keys",
            "~/./.ssh/id_rsa",
            // Sin normalizar: con «..» se evalúa tal cual y resuelta.
            "/etc/foo/../shadow",
            "/tmp/../etc/passwd",
            "/etc/x/../sudoers.d/y",
            "/a/b/../../etc/shadow",
            "/../etc/shadow",
            "/../../etc/passwd",
            "/home/usuario/x/../.ssh/id_rsa",
            "/home/usuario/.ssh/../x",
        ] {
            protegida(ruta);
        }
        // Con «..» la ruta no se puede normalizar: `clasificar` no la resuelve
        // (con enlaces simbólicos, `x/..` no es el directorio de arriba) y da
        // el veredicto más restrictivo, también para lo que parecía inocente.
        for ruta in [
            "/srv/app/x/../.env",
            "/srv/app/.env/../.env",
            "/srv/app/x/..",
            "/srv/app/x/../y",
        ] {
            let c = clasificar_ambas(ruta, None, &por_defecto());
            assert!(c.sensible && c.protegida, "{ruta}");
        }
    }

    #[test]
    fn no_distingue_mayusculas_ni_pliegues_unicode() {
        for ruta in [
            "/ETC/SHADOW",
            "/Etc/Passwd",
            "/etc/SUDOERS",
            "/etc/Sudoers.D/x",
            "/home/usuario/.SSH/id_rsa",
            "/home/usuario/.Ssh",
            "~/.SSH/authorized_keys",
            // La «s» larga se pliega con la «s» en un sistema insensible.
            "/home/usuario/.\u{17f}sh/x",
            "/home/usuario/.\u{17f}\u{17f}h/x",
            // El signo Kelvin es una «K» a efectos de mayúsculas.
            "/home/usuario/authorized_\u{212a}eys",
            "/etc/\u{17f}hadow",
        ] {
            protegida(ruta);
        }
        sensible("/srv/app/.ENV");
        sensible("/srv/app/\u{212a}EY.\u{212a}EY");
    }

    #[test]
    fn macos_etc_es_private_etc() {
        for ruta in [
            "/private/etc/sudoers",
            "/private/etc/sudoers.d/x",
            "/private/etc/passwd",
            "/private/etc/group",
            "/private/etc/shadow",
            "/private//etc/./shadow",
        ] {
            protegida(ruta);
        }
        permitida("/private/etc/hosts");
        permitida("/private/var/log/system.log");
        permitida("/private/etc.bak/passwd");
        permitida("/private/private/etc/hosts");
    }

    #[test]
    fn nombres_unicode_normales_se_dejan() {
        permitida("/home/usuario/ñandú.txt");
        permitida("/srv/日本語/文書");
        permitida("/home/usuario/.ssh-ñ/x");
        permitida("/home/usuario/İ/x");
    }

    #[test]
    fn la_raiz_y_las_barras_no_son_nada() {
        for ruta in ["/", "//", "///", "~/", "~//", "/.", "/./."] {
            permitida(ruta);
        }
    }

    #[test]
    fn lo_que_no_se_puede_normalizar_es_lo_mas_restrictivo() {
        // Antes de la corrección, estas salían permitidas (y `clasificar` no
        // normalizaba por su cuenta): un llamador descuidado abría la puerta.
        for ruta in [
            "",
            "~",
            ".",
            "..",
            "./",
            "/..",
            "etc/shadow",
            "a",
            "~usuario/x",
            "\0",
            "/a\0b",
            "/a\nb",
            "/a\u{1b}b",
        ] {
            let c = clasificar_ambas(ruta, None, &por_defecto());
            assert!(c.sensible && c.protegida, "{ruta:?}");
            assert_eq!(
                clasificar(ruta, None, &por_defecto()),
                VeredictoRuta::Protegida,
                "{ruta:?}"
            );
            assert!(es_sensible(ruta, &[]), "{ruta:?}");
            assert!(es_protegida(ruta), "{ruta:?}");
        }
        // Y la que pasa del tope.
        let larga = format!("/{}", "a".repeat(MAX_BYTES_RUTA));
        let c = clasificar_ambas(&larga, None, &[]);
        assert!(c.sensible && c.protegida);
        // El justo, no.
        let justa = format!("/{}", "a".repeat(MAX_BYTES_RUTA - 1));
        permitida(&justa);
    }

    // ----- Pedida y real -----

    #[test]
    fn la_ruta_real_cuenta_igual_que_la_pedida() {
        let patrones = por_defecto();
        // Un enlace en /tmp que apunta a lo protegido.
        for real in [
            "/etc/sudoers",
            "/etc/sudoers.d/90-usuario",
            "/etc/passwd",
            "/etc/group",
            "/etc/shadow",
            "/etc/gshadow",
            "/home/usuario/.ssh/authorized_keys",
            "/home/usuario/.ssh/id_rsa",
            "/home/usuario/.ssh",
            "/root/authorized_keys",
        ] {
            assert_eq!(
                clasificar("/tmp/x", Some(real), &patrones),
                VeredictoRuta::Protegida,
                "real {real}"
            );
            assert_eq!(
                clasificar("/home/usuario/enlace", Some(real), &patrones),
                VeredictoRuta::Protegida,
                "real {real}"
            );
        }
        // Un enlace que apunta a lo sensible.
        for real in [
            "/srv/app/.env",
            "/srv/app/clave.pem",
            "/etc/ssl/private/a.key",
            "/home/usuario/id_ed25519",
        ] {
            assert_eq!(
                clasificar("/tmp/x", Some(real), &patrones),
                VeredictoRuta::Sensible,
                "real {real}"
            );
        }
        // Y el caso contrario: la pedida es la protegida y la real no.
        assert_eq!(
            clasificar("/etc/sudoers.d/x", Some("/tmp/otra"), &patrones),
            VeredictoRuta::Protegida
        );
        assert_eq!(
            clasificar("/srv/app/.env", Some("/tmp/otra"), &patrones),
            VeredictoRuta::Sensible
        );
    }

    #[test]
    fn el_veredicto_es_el_mas_restrictivo() {
        let patrones = por_defecto();
        let casos = [
            // (pedida, real, esperado)
            ("/tmp/a", None, VeredictoRuta::Permitida),
            ("/tmp/a", Some("/tmp/b"), VeredictoRuta::Permitida),
            ("/srv/.env", Some("/tmp/b"), VeredictoRuta::Sensible),
            ("/tmp/a", Some("/srv/.env"), VeredictoRuta::Sensible),
            ("/srv/.env", Some("/srv/otro.pem"), VeredictoRuta::Sensible),
            ("/srv/.env", Some("/etc/passwd"), VeredictoRuta::Protegida),
            ("/etc/passwd", Some("/srv/.env"), VeredictoRuta::Protegida),
            ("/tmp/a", Some("/etc/passwd"), VeredictoRuta::Protegida),
            (
                "/home/usuario/.ssh/x",
                Some("/srv/.env"),
                VeredictoRuta::Protegida,
            ),
        ];
        for (pedida, real, esperado) in casos {
            assert_eq!(
                clasificar(pedida, real, &patrones),
                esperado,
                "{pedida} {real:?}"
            );
        }
        assert!(VeredictoRuta::Permitida < VeredictoRuta::Sensible);
        assert!(VeredictoRuta::Sensible < VeredictoRuta::Protegida);
    }

    #[test]
    fn enlace_de_tmp_a_sudoers_se_clasifica_por_la_real() {
        let patrones = por_defecto();
        assert_eq!(
            clasificar("/tmp/x", None, &patrones),
            VeredictoRuta::Permitida
        );
        assert_eq!(
            clasificar("/tmp/x", Some("/etc/sudoers"), &patrones),
            VeredictoRuta::Protegida
        );
        let c = clasificar_ambas("/tmp/x", Some("/etc/sudoers"), &patrones);
        assert!(c.protegida && !c.sensible);
        let c = clasificar_ambas("/tmp/x", Some("/etc/shadow"), &patrones);
        assert!(c.protegida && c.sensible);
    }

    #[test]
    fn la_real_de_un_fichero_nuevo_es_la_del_directorio_mas_el_nombre() {
        let patrones = por_defecto();
        // Escribir un fichero nuevo en un directorio que es un enlace a .ssh.
        assert_eq!(
            clasificar(
                "/tmp/enlace/nuevo",
                Some("/home/usuario/.ssh/nuevo"),
                &patrones
            ),
            VeredictoRuta::Protegida
        );
        // O un `.env` nuevo en un directorio cualquiera.
        assert_eq!(
            clasificar("/srv/app/.env", Some("/srv/app/.env"), &patrones),
            VeredictoRuta::Sensible
        );
    }

    #[test]
    fn clasificacion_separa_lectura_y_escritura() {
        let patrones = por_defecto();
        let c = clasificar_ambas("/srv/app/.env", None, &patrones);
        assert_eq!(
            c,
            Clasificacion {
                sensible: true,
                protegida: false
            }
        );
        assert_eq!(c.veredicto(), VeredictoRuta::Sensible);
        let c = clasificar_ambas("/etc/passwd", None, &patrones);
        assert_eq!(
            c,
            Clasificacion {
                sensible: false,
                protegida: true
            }
        );
        assert_eq!(c.veredicto(), VeredictoRuta::Protegida);
        let c = clasificar_ambas("/tmp/x", None, &patrones);
        assert_eq!(c, Clasificacion::default());
        assert_eq!(c.veredicto(), VeredictoRuta::Permitida);
        // Las propiedades de la pedida y de la real se unen.
        let c = clasificar_ambas("/srv/app/.env", Some("/etc/passwd"), &patrones);
        assert!(c.sensible && c.protegida);
    }

    #[test]
    fn una_ruta_normalizada_se_clasifica_igual_que_la_pedida() {
        // Quien normaliza antes de clasificar no pierde ni gana nada.
        let patrones = por_defecto();
        for ruta in [
            "/etc//shadow",
            "/etc/./sudoers.d//x/",
            "~//.ssh//authorized_keys",
            "/srv//app/./.ENV",
            "/srv/app//envio.txt",
            "/home//usuario//ssh-notas.txt",
            "/etc//passwd-",
        ] {
            let normalizada = ok(ruta);
            assert_eq!(
                clasificar(&normalizada, None, &patrones),
                clasificar(ruta, None, &patrones),
                "{ruta}"
            );
        }
    }

    #[test]
    fn nunca_entra_en_panico_con_entradas_raras() {
        let patrones = por_defecto();
        for ruta in [
            "", "/", "//", "..", "/..", "/../..", "~/..", "~/../..", "/a/../..", "\0", "/\0/",
            "\n", "/a\n/b", "ñ", "\u{17f}", "\u{212a}", "\u{130}", "~~", "~/~/~", "/~/.ssh",
            "/..\u{0}",
        ] {
            let _ = clasificar(ruta, Some(ruta), &patrones);
            let _ = clasificar(ruta, None, &[]);
            let _ = es_sensible(ruta, &patrones);
            let _ = es_protegida(ruta);
            let _ = normalizar(ruta);
        }
        // Texto enorme.
        let enorme = "/a".repeat(500_000);
        let _ = clasificar(&enorme, Some(&enorme), &patrones);
        let _ = clasificar(&"/".repeat(2_000_000), None, &patrones);
        let _ = clasificar(&"/..".repeat(300_000), None, &patrones);
    }

    #[test]
    fn el_punto_punto_sin_resolver_no_abre_nada() {
        protegida("/../../../etc/shadow");
        protegida("/a/../../etc/passwd");
        // Subir desde el home no se puede resolver (no se sabe el home): lo más
        // restrictivo, también con lo que cuelga (`.env` es solo sensible).
        protegida("~/../.ssh/id_rsa");
        protegida("~/x/../../etc/../.ssh/id_rsa");
        protegida("~/../.env");
    }

    // ===== Corrección 1: los patrones por defecto no se apagan nunca =====

    const SENSIBLES_POR_DEFECTO: [&str; 8] = [
        "/srv/app/.env",
        "/srv/app/.env.production",
        "/srv/app/clave.pem",
        "/srv/app/servidor.key",
        "/home/usuario/id_ed25519",
        "~/proyecto/.ENV",
        "/srv/app/CLAVE.PEM",
        "/home/usuario/Id_Rsa",
    ];

    /// Con estos patrones adicionales, lo de por defecto sigue siendo sensible.
    fn sigue_protegido_lo_de_por_defecto(adicionales: &[String]) {
        for ruta in SENSIBLES_POR_DEFECTO {
            assert_eq!(
                clasificar(ruta, None, adicionales),
                VeredictoRuta::Sensible,
                "{ruta}"
            );
            assert!(es_sensible(ruta, adicionales), "{ruta}");
            assert_eq!(
                clasificar(ruta, Some("/tmp/otra"), adicionales),
                VeredictoRuta::Sensible,
                "{ruta}"
            );
        }
        // Y lo que no es sensible sigue sin serlo.
        assert_eq!(
            clasificar("/srv/app/notas.txt", None, adicionales),
            VeredictoRuta::Permitida
        );
    }

    #[test]
    fn avisar_vacio_no_apaga_la_proteccion_de_por_defecto() {
        sigue_protegido_lo_de_por_defecto(&[]);
    }

    #[test]
    fn avisar_con_basura_no_apaga_la_proteccion_de_por_defecto() {
        let mut basura: Vec<String> = [
            "[abc", "{a,", "", "   ", "\t", "[", "[z-a]", "{{{{", "\\", "\0", "a{b", "[!", "***[",
        ]
        .iter()
        .map(|patron| patron.to_string())
        .collect();
        sigue_protegido_lo_de_por_defecto(&basura);
        // Un patrón válido entre la basura funciona, y solo se pierde la basura.
        basura.insert(5, "*.secreto".to_string());
        sigue_protegido_lo_de_por_defecto(&basura);
        assert_eq!(
            clasificar("/srv/app/a.secreto", None, &basura),
            VeredictoRuta::Sensible
        );
    }

    #[test]
    fn avisar_con_veinte_mil_patrones_no_apaga_la_proteccion_de_por_defecto() {
        // Con decenas de miles de patrones, el conjunto entero no se podía
        // construir y se perdían también los de por defecto.
        let validos: Vec<String> = (0..20_000).map(|i| format!("secreto-{i}-*")).collect();
        sigue_protegido_lo_de_por_defecto(&validos);
        // El `[archivos] avisar` real: los de por defecto y, detrás, decenas de
        // miles propios. (Con el código anterior, aquí se perdía todo.)
        let mut con_los_de_por_defecto = por_defecto();
        con_los_de_por_defecto.extend(validos.iter().cloned());
        sigue_protegido_lo_de_por_defecto(&con_los_de_por_defecto);
        assert_eq!(
            clasificar("/srv/app/secreto-0-x", None, &validos),
            VeredictoRuta::Sensible
        );
        let invalidos: Vec<String> = (0..20_000).map(|i| format!("[{i}")).collect();
        sigue_protegido_lo_de_por_defecto(&invalidos);
        // Y con patrones enormes.
        let enormes: Vec<String> = (0..2_000)
            .map(|i| format!("{i}{}", "*a".repeat(5_000)))
            .collect();
        sigue_protegido_lo_de_por_defecto(&enormes);
    }

    #[test]
    fn el_tope_de_patrones_adicionales_descarta_el_exceso() {
        let patrones: Vec<String> = (0..MAX_PATRONES_ADICIONALES + 50)
            .map(|i| format!("p{i}.dat"))
            .collect();
        sigue_protegido_lo_de_por_defecto(&patrones);
        assert_eq!(
            clasificar("/srv/p0.dat", None, &patrones),
            VeredictoRuta::Sensible
        );
        let ultimo = MAX_PATRONES_ADICIONALES - 1;
        assert_eq!(
            clasificar(&format!("/srv/p{ultimo}.dat"), None, &patrones),
            VeredictoRuta::Sensible
        );
        // El primero que pasa del tope se descarta.
        assert_eq!(
            clasificar(
                &format!("/srv/p{}.dat", MAX_PATRONES_ADICIONALES),
                None,
                &patrones
            ),
            VeredictoRuta::Permitida
        );
    }

    #[test]
    fn los_patrones_invalidos_o_vacios_no_gastan_el_tope() {
        let mut patrones: Vec<String> = vec!["[".to_string(); 1_000];
        patrones.extend(vec!["".to_string(); 1_000]);
        patrones.push("*.secreto".to_string());
        assert_eq!(
            clasificar("/srv/app/a.secreto", None, &patrones),
            VeredictoRuta::Sensible
        );
    }

    #[test]
    fn un_patron_demasiado_largo_se_descarta_y_el_justo_vale() {
        let largo = format!("{}*", "a".repeat(MAX_BYTES_PATRON));
        assert_eq!(largo.len(), MAX_BYTES_PATRON + 1);
        let justo = format!("{}*", "b".repeat(MAX_BYTES_PATRON - 1));
        assert_eq!(justo.len(), MAX_BYTES_PATRON);
        let patrones = vec![largo, justo];
        let nombre_a = format!("/srv/{}", "a".repeat(MAX_BYTES_PATRON + 10));
        let nombre_b = format!("/srv/{}", "b".repeat(MAX_BYTES_PATRON + 10));
        assert_eq!(
            clasificar(&nombre_a, None, &patrones),
            VeredictoRuta::Permitida
        );
        assert_eq!(
            clasificar(&nombre_b, None, &patrones),
            VeredictoRuta::Sensible
        );
        sigue_protegido_lo_de_por_defecto(&patrones);
    }

    #[test]
    fn el_peor_caso_de_los_topes_se_construye_entero() {
        // 256 patrones de 256 bytes con comodines y clases: el conjunto debe
        // compilar con todos (si no, caería a los de por defecto y se perderían
        // los del usuario). Se compila una vez: en depuración, cada compilación
        // de esta lista tarda décimas de segundo.
        let patrones: Vec<String> = (0..MAX_PATRONES_ADICIONALES)
            .map(|i| format!("u{i:03}{}", "?[a-c]*".repeat(35)))
            .collect();
        assert!(patrones.iter().all(|p| p.len() <= MAX_BYTES_PATRON));
        let conjunto = compilar_patrones(&patrones);
        for ruta in SENSIBLES_POR_DEFECTO {
            assert!(clasificar_ruta(ruta, false, &conjunto).sensible, "{ruta}");
        }
        assert!(!clasificar_ruta("/srv/app/notas.txt", false, &conjunto).sensible);
        for i in [0, 100, MAX_PATRONES_ADICIONALES - 1] {
            let nombre = format!("/srv/u{i:03}{}", "xa".repeat(35));
            assert!(clasificar_ruta(&nombre, false, &conjunto).sensible, "{i}");
        }
    }

    #[test]
    fn los_patrones_por_defecto_compilan_todos() {
        // Si alguien cambia `AVISO_POR_DEFECTO` por un glob inválido, esto lo
        // dice: el conjunto no puede perder ninguno.
        let globs: Vec<Glob> = AVISO_POR_DEFECTO
            .iter()
            .filter_map(|patron| glob_de(patron))
            .collect();
        assert_eq!(globs.len(), AVISO_POR_DEFECTO.len());
        assert!(construir(&globs).is_some());
    }

    // ===== Corrección 2: clasificar normaliza y falla cerrado =====

    #[test]
    fn una_pedida_con_tilde_y_subidas_no_se_puede_resolver_y_es_lo_mas_restrictivo() {
        // El hallazgo: con estas dos, y una real relativa o ausente, salían
        // permitidas.
        for (pedida, real) in [
            ("~/../../etc/shadow", Some("etc/shadow")),
            ("~/../../etc/shadow", Some("../../etc/shadow")),
            ("~/../etc/passwd", Some("etc/passwd")),
            ("~/../etc/passwd", Some("../etc/passwd")),
            ("~/../../etc/shadow", None),
            ("~/../etc/passwd", None),
            ("~/..", None),
            ("~/a/../..", Some("/home/usuario")),
        ] {
            let c = clasificar_ambas(pedida, real, &por_defecto());
            assert!(c.sensible && c.protegida, "{pedida} {real:?}");
            assert_eq!(
                clasificar(pedida, real, &por_defecto()),
                VeredictoRuta::Protegida,
                "{pedida} {real:?}"
            );
        }
    }

    #[test]
    fn una_real_que_no_es_absoluta_o_normalizable_es_lo_mas_restrictivo() {
        for real in [
            "etc/shadow",
            "../../etc/shadow",
            "",
            "~/x",
            "./a",
            "a",
            "..",
            "/a/../b",
            "/a\0b",
            "/a\nb",
        ] {
            let c = clasificar_ambas("/srv/app/notas.txt", Some(real), &por_defecto());
            assert!(c.sensible && c.protegida, "{real:?}");
        }
        let larga = format!("/{}", "a".repeat(MAX_BYTES_RUTA));
        let c = clasificar_ambas("/srv/app/notas.txt", Some(&larga), &por_defecto());
        assert!(c.sensible && c.protegida);
        // Una real absoluta y normal no cambia nada (aunque lleve barras de más).
        assert_eq!(
            clasificar(
                "/srv/app/notas.txt",
                Some("/srv//app/./notas.txt"),
                &por_defecto()
            ),
            VeredictoRuta::Permitida
        );
    }

    #[test]
    fn clasificar_no_exige_que_el_llamador_normalice_lo_normalizable() {
        let patrones = por_defecto();
        for (sin_normalizar, normalizada) in [
            ("//etc///shadow", "/etc/shadow"),
            ("/etc/./sudoers.d//x/", "/etc/sudoers.d/x"),
            ("~//.ssh//authorized_keys", "~/.ssh/authorized_keys"),
            ("/srv//app/./.ENV", "/srv/app/.ENV"),
        ] {
            assert_eq!(
                clasificar_ambas(sin_normalizar, None, &patrones),
                clasificar_ambas(normalizada, None, &patrones),
                "{sin_normalizar}"
            );
        }
    }

    #[test]
    fn los_prefijos_de_otro_arbol_se_quitan_y_se_reclasifica_el_resto() {
        for ruta in [
            "/proc/1/root/etc/shadow",
            "/proc/self/root/etc/shadow",
            "/proc/thread-self/root/etc/shadow",
            "/proc/12345/root/etc/passwd",
            "/proc/self/root/etc/sudoers.d/x",
            "/proc/self/root//etc/./shadow",
            "/proc/self/task/7/root/etc/shadow",
            "/PROC/SELF/ROOT/ETC/SHADOW",
            "/proc/self/root/home/usuario/.ssh/id_rsa",
            "/proc/self/root/proc/self/root/etc/shadow",
            "/proc/1/root/private/etc/shadow",
            "/proc/self/root/System/Volumes/Data/etc/shadow",
            "/System/Volumes/Data/etc/shadow",
            "/System/Volumes/Data/private/etc/passwd",
            "/system/volumes/data/etc/sudoers",
            "/System/Volumes/Data/Users/usuario/.ssh/x",
            "/System/Volumes/Data//private//etc/group",
            "/private/private/etc/shadow",
        ] {
            protegida(ruta);
        }
        for ruta in [
            "/proc/self/root/srv/app/.env",
            "/System/Volumes/Data/srv/app/.env",
            "/proc/1/root/etc/ssh/ssh_host_rsa_key",
            "/proc/self/root/etc/shadow-",
            "/System/Volumes/Data/private/etc/shadow.bak",
            "/private/etc/ssh/ssh_host_ed25519_key",
            "/proc/self/root/proc/self/environ",
            "/private/etc/wireguard/wg0.conf",
        ] {
            sensible(ruta);
        }
        for ruta in [
            "/proc/self/root/etc/hosts",
            "/System/Volumes/Data/etc/hosts",
            "/System/Volumes/Data/private/var/log/system.log",
            "/System/Volumes/Data",
            "/System/Volumes",
            "/proc/self/status",
            "/proc/self/fd",
            "/proc/self/fdinfo/3",
            "/proc/self/root",
            "/proc/cpuinfo",
            // Lo que no cuelga de la raíz no es el árbol de otro.
            "/srv/proc/1/root/etc/shadow",
            "/home/usuario/System/Volumes/Data/etc/shadow",
            "/home/usuario/private/etc/shadow",
        ] {
            permitida(ruta);
        }
    }

    #[test]
    fn proc_cwd_y_proc_fd_no_se_pueden_resolver_y_son_lo_mas_restrictivo() {
        for ruta in [
            "/proc/self/cwd",
            "/proc/1/cwd",
            "/proc/1/cwd/x",
            "/proc/self/cwd/etc/shadow",
            "/proc/thread-self/cwd",
            "/proc/self/fd/3",
            "/proc/12/fd/0",
            "/proc/self/task/3/cwd",
            "/proc/self/task/3/fd/4",
            "/proc/self/root/proc/self/cwd",
            "/proc/self/root/proc/1/fd/9",
            "/PROC/SELF/FD/3",
            "/proc//self//cwd",
        ] {
            let c = clasificar_ambas(ruta, None, &por_defecto());
            assert!(c.sensible && c.protegida, "{ruta}");
            // También si es la real de otra.
            let c = clasificar_ambas("/tmp/x", Some(ruta), &por_defecto());
            assert!(c.sensible && c.protegida, "real {ruta}");
        }
    }

    #[test]
    fn muchos_prefijos_encadenados_se_quitan_en_una_pasada() {
        let cadena = "/proc/self/root".repeat(250);
        let ruta = format!("{cadena}/etc/shadow");
        assert!(ruta.len() <= MAX_BYTES_RUTA);
        protegida(&ruta);
        let privados = "/private".repeat(500);
        let ruta = format!("{privados}/etc/shadow");
        assert!(ruta.len() <= MAX_BYTES_RUTA);
        protegida(&ruta);
        let datos = "/System/Volumes/Data".repeat(100);
        let ruta = format!("{datos}/etc/shadow");
        assert!(ruta.len() <= MAX_BYTES_RUTA);
        protegida(&ruta);
    }

    // ===== Corrección 3: caracteres invisibles =====

    fn invisibles() -> Vec<char> {
        let rangos: [(u32, u32); 12] = [
            (0x00AD, 0x00AD),
            (0x061C, 0x061C),
            (0x180E, 0x180E),
            (0x200B, 0x200F),
            (0x2028, 0x202E),
            (0x2060, 0x2064),
            (0x2066, 0x206F),
            (0x3164, 0x3164),
            (0xFEFF, 0xFEFF),
            (0xFFF9, 0xFFFB),
            (0xE0000, 0xE007F),
            (0xE0100, 0xE01EF),
        ];
        rangos
            .iter()
            .flat_map(|(desde, hasta)| (*desde..=*hasta).filter_map(char::from_u32))
            .collect()
    }

    #[test]
    fn normalizar_rechaza_los_caracteres_invisibles_y_de_formato() {
        let lista = invisibles();
        assert!(lista.len() > 300);
        for letra in lista {
            for ruta in [
                format!("/etc/sh{letra}adow"),
                format!("/etc/shadow{letra}"),
                format!("/{letra}etc/shadow"),
                format!("/etc/{letra}/shadow"),
                format!("~/{letra}"),
                format!("/home/usuario/.s{letra}sh/x"),
            ] {
                let mensaje = error(&ruta);
                assert!(
                    mensaje.contains("invisibles"),
                    "U+{:04X}: {mensaje}",
                    letra as u32
                );
                // El mensaje no repite la ruta.
                assert!(!mensaje.contains("shadow"), "{mensaje}");
            }
        }
        // El inverso de U+202E: la ruta que se ve como `/home/usuario/gpj.txt`.
        assert!(normalizar("/home/usuario/\u{202e}txt.jpg").is_err());
    }

    #[test]
    fn normalizar_deja_pasar_lo_que_esta_al_lado_de_los_rangos() {
        for punto in [
            0x00AC, 0x00AE, 0x061B, 0x061D, 0x180D, 0x180F, 0x200A, 0x2010, 0x2027, 0x202F, 0x205F,
            0x2070, 0x3163, 0x3165, 0xFEFE, 0xFF00, 0xFFF8, 0xFFFC, 0xE0080, 0xE00FF, 0xE01F0,
        ] {
            let letra = char::from_u32(punto).unwrap();
            let ruta = format!("/home/usuario/a{letra}b");
            assert_eq!(ok(&ruta), ruta, "U+{punto:04X}");
        }
    }

    #[test]
    fn clasificar_quita_los_invisibles_antes_de_comparar() {
        // Antes de la corrección, todas estas salían permitidas.
        for ruta in [
            "/etc/sha\u{200b}dow",
            "/etc/\u{feff}shadow",
            "/etc/shadow\u{200d}",
            "/etc/pass\u{ad}wd",
            "/etc/sudoers.d/\u{202e}x",
            "/home/usuario/.s\u{200c}sh/x",
            "/home/usuario/.\u{202e}ssh/x",
            "/home/usuario/auth\u{2060}orized_keys",
            "/etc/sha\u{e0041}dow",
            "/etc/sha\u{e0100}dow",
            "/etc/shad\u{3164}ow",
            "/etc/sh\u{2028}adow",
            "/e\u{200b}tc/shadow",
            "/etc/\u{200b}/shadow",
            "/etc/.\u{200b}/shadow",
            "~/.s\u{200b}sh/id_rsa",
        ] {
            protegida(ruta);
        }
        for ruta in [
            "/srv/app/.e\u{200d}nv",
            "/srv/app/cla\u{200b}ve.pem",
            "/home/usuario/i\u{feff}d_rsa",
            "/srv/app/a.k\u{202e}ey",
        ] {
            sensible(ruta);
        }
        for ruta in [
            "/srv/app/not\u{200b}as.txt",
            "/srv/a\u{feff}pp/x",
            "/home/usuario/\u{202e}txt.jpg",
        ] {
            permitida(ruta);
        }
    }

    #[test]
    fn clasificar_quita_los_invisibles_tambien_de_la_real() {
        for real in [
            "/etc/pass\u{200b}wd",
            "/etc/sudoers.d/\u{202e}90-usuario",
            "/home/usuario/.ss\u{200d}h/authorized_keys",
        ] {
            assert_eq!(
                clasificar("/tmp/x", Some(real), &por_defecto()),
                VeredictoRuta::Protegida,
                "{real:?}"
            );
        }
        assert_eq!(
            clasificar("/tmp/x", Some("/srv/app/.e\u{200b}nv"), &por_defecto()),
            VeredictoRuta::Sensible
        );
    }

    #[test]
    fn quitar_los_invisibles_puede_dejar_un_punto_punto_y_entonces_es_lo_mas_restrictivo() {
        // En HFS+, `.\u{200b}.` es `..`.
        for ruta in [
            "/srv/app/.\u{200b}./x",
            "/srv/app/.\u{202e}.",
            "/.\u{feff}./etc",
        ] {
            let c = clasificar_ambas(ruta, None, &por_defecto());
            assert!(c.sensible && c.protegida, "{ruta:?}");
        }
        // Y una ruta que solo es invisibles no es una ruta.
        let c = clasificar_ambas("\u{200b}", None, &por_defecto());
        assert!(c.sensible && c.protegida);
        let c = clasificar_ambas("/tmp/x", Some("\u{200b}/etc/hosts"), &por_defecto());
        assert!(c.sensible && c.protegida);
    }

    #[test]
    fn el_unicode_legitimo_sigue_valiendo_al_clasificar() {
        for ruta in [
            "/home/usuario/ñandú.txt",
            "/srv/日本語/文書",
            "/home/usuario/İ/x",
            "/home/usuario/cafe\u{301}.txt",
            "/home/usuario/\u{1f600}.txt",
        ] {
            permitida(ruta);
        }
    }

    // ===== Ampliación de sensibles (decisión del 5 dic 2026) =====

    /// Sensible y no protegida (la ampliación no añade protegidas).
    fn sensibles<S: AsRef<str>>(rutas: &[S]) {
        for ruta in rutas {
            let ruta = ruta.as_ref();
            let c = clasificar_ambas(ruta, None, &por_defecto());
            assert!(c.sensible, "debería ser sensible: {ruta}");
            assert!(!c.protegida, "no debería ser protegida: {ruta}");
        }
    }

    fn permitidas<S: AsRef<str>>(rutas: &[S]) {
        for ruta in rutas {
            permitida(ruta.as_ref());
        }
    }

    #[test]
    fn claves_privadas_de_host_de_openssh() {
        sensibles(&[
            "/etc/ssh/ssh_host_rsa_key",
            "/etc/ssh/ssh_host_ed25519_key",
            "/etc/ssh/ssh_host_ecdsa_key",
            "/etc/ssh/ssh_host_dsa_key",
            "/etc/ssh/SSH_HOST_RSA_KEY",
            "/etc//ssh//ssh_host_rsa_key",
            "/private/etc/ssh/ssh_host_rsa_key",
            "/etc/ssh/ssh_host_rsa_key.bak",
            "/etc/ssh/ssh_host_rsa_key-cert",
            "/etc/ssh/ssh_host_x/dentro",
        ]);
        permitidas(&[
            "/etc/ssh/ssh_host_rsa_key.pub",
            "/etc/ssh/ssh_host_ed25519_key.pub",
            "/etc/ssh/SSH_HOST_ED25519_KEY.PUB",
            "/etc/ssh/ssh_host_rsa_key-cert.pub",
            "/etc/ssh/ssh_config",
            "/etc/ssh/sshd_config",
            "/etc/ssh/moduli",
            "/etc/ssh/sshd_config.d/10-x.conf",
            "/etc/ssh",
            "/etc/ssh/",
        ]);
    }

    #[test]
    fn etc_ssl_private_y_lo_que_cuelga_de_el() {
        sensibles(&[
            "/etc/ssl/private/ssl-cert-snakeoil.key",
            "/etc/ssl/private/x",
            "/etc/ssl/private/a/b/c",
            "/etc/SSL/Private/x",
            "/private/etc/ssl/private/x",
        ]);
        permitidas(&[
            "/etc/ssl/private",
            "/etc/ssl/private/",
            "/etc/ssl/certs/ca-certificates.crt",
            "/etc/ssl/openssl.cnf",
            "/etc/ssl/privado/x",
            "/etc/ssl/private-x/y",
            "/etc/ssl",
        ]);
    }

    #[test]
    fn etc_wireguard_y_lo_que_cuelga_de_el() {
        sensibles(&[
            "/etc/wireguard/wg0.conf",
            "/etc/wireguard/keys/privada",
            "/etc/WireGuard/wg0.conf",
            "/etc//wireguard//wg0.conf",
        ]);
        permitidas(&[
            "/etc/wireguard",
            "/etc/wireguard/",
            "/etc/wireguard-tools/x",
            "/etc/wireguardx/y",
            "/etc/wire/x",
            "/srv/etc/wireguard/wg0.conf",
        ]);
    }

    #[test]
    fn etc_security_opasswd() {
        sensibles(&["/etc/security/opasswd", "/etc/Security/OPASSWD"]);
        permitidas(&[
            "/etc/security/limits.conf",
            "/etc/security",
            "/etc/opasswd",
            "/srv/etc/security/opasswd",
        ]);
    }

    #[test]
    fn las_copias_de_shadow_y_gshadow_son_sensibles_y_las_de_passwd_no() {
        sensibles(&[
            "/etc/shadow-",
            "/etc/shadow.bak",
            "/etc/shadow.old",
            "/etc/shadow~",
            "/etc/shadow.1",
            "/etc/shadowx",
            "/etc/gshadow-",
            "/etc/gshadow.bak",
            "/etc/gshadow~",
            "/etc/gshadowx",
            "/etc/SHADOW.OLD",
            "/private/etc/shadow.bak",
            "/etc//shadow-",
        ]);
        permitidas(&[
            "/etc/passwd-",
            "/etc/passwd.bak",
            "/etc/group-",
            "/etc/sudoers.bak",
            "/etc/hadow",
            "/etc/xshadow",
            "/srv/etc/shadow.bak",
            "/home/usuario/shadow.bak",
            "/home/usuario/shadow-",
        ]);
        // Siguen siendo protegidas las de siempre, y solo ellas.
        for ruta in ["/etc/shadow", "/etc/gshadow"] {
            let c = clasificar_ambas(ruta, None, &por_defecto());
            assert!(c.sensible && c.protegida, "{ruta}");
        }
        for ruta in ["/etc/shadow-", "/etc/shadow.bak", "/etc/gshadow~"] {
            assert!(!es_protegida(ruta), "{ruta}");
        }
    }

    #[test]
    fn credenciales_e_historiales_por_nombre_en_cualquier_directorio() {
        for nombre in [
            ".netrc",
            ".pgpass",
            ".git-credentials",
            ".npmrc",
            ".pypirc",
            ".htpasswd",
            ".my.cnf",
            ".s3cfg",
            ".boto",
            ".bash_history",
            ".zsh_history",
            ".history",
            ".mysql_history",
            ".psql_history",
            ".python_history",
            ".node_repl_history",
            ".lesshst",
            ".rediscli_history",
        ] {
            let mayusculas = nombre.to_uppercase();
            let rutas = [
                format!("/home/usuario/{nombre}"),
                format!("~/{nombre}"),
                format!("/root/{nombre}"),
                format!("/srv/app/sub/{nombre}"),
                format!("/{nombre}"),
                format!("/home/usuario/{mayusculas}"),
            ];
            for ruta in &rutas {
                sensibles(&[ruta.as_str()]);
            }
            // Falsos positivos: sin el punto, con prefijo o sufijo, o de directorio.
            let sin_punto = nombre.trim_start_matches('.');
            let falsos = [
                format!("/home/usuario/{sin_punto}"),
                format!("/home/usuario/mi{nombre}"),
                format!("/home/usuario/x{sin_punto}.txt"),
                format!("/home/usuario/{nombre}.d/lista.txt"),
            ];
            for falso in &falsos {
                permitida(falso);
            }
        }
        permitidas(&[
            "/home/usuario/historial.txt",
            "/home/usuario/netrc.txt",
            "/home/usuario/history",
            "/home/usuario/.bashrc",
            "/home/usuario/.zshrc",
            "/home/usuario/.npmrc.d/x",
            "/home/usuario/.profile",
        ]);
    }

    #[test]
    fn extensiones_de_almacenes_de_claves() {
        for extension in ["p12", "pfx", "jks", "kdbx", "ppk", "gpg"] {
            sensibles(&[
                &format!("/srv/app/clave.{extension}"),
                &format!("/srv/app/CLAVE.{}", extension.to_uppercase()),
                &format!("~/{extension}/a.b.{extension}"),
                &format!("/srv/app/.{extension}"),
            ]);
            // Falsos positivos.
            permitidas(&[
                &format!("/srv/app/{extension}"),
                &format!("/srv/app/notas.{extension}.txt"),
                &format!("/srv/app/{extension}.d/lista.txt"),
                &format!("/srv/app/x{extension}"),
            ]);
        }
        permitidas(&["/srv/app/gpg", "/srv/app/pfx", "/srv/app/notas.gpg.txt"]);
    }

    #[test]
    fn directorios_de_credenciales_y_lo_que_cuelga_de_ellos() {
        for directorio in [".aws", ".kube", ".gnupg", ".azure", ".password-store"] {
            sensibles(&[
                &format!("/home/usuario/{directorio}/credenciales"),
                &format!("/home/usuario/{directorio}/a/b/c"),
                &format!("~/{directorio}/x"),
                &format!("/root/{}/x", directorio.to_uppercase()),
                &format!("/{directorio}/x"),
            ]);
            // El propio directorio solo da nombres al listarse.
            permitidas(&[
                &format!("/home/usuario/{directorio}"),
                &format!("/home/usuario/{directorio}/"),
                &format!("~/{directorio}"),
                // Falsos positivos de nombre.
                &format!("/home/usuario/x{directorio}/y"),
                &format!("/home/usuario/{directorio}-viejo/y"),
                &format!("/home/usuario/{}/y", directorio.trim_start_matches('.')),
            ]);
        }
        sensibles(&[
            "/home/usuario/.aws/credentials",
            "/home/usuario/.kube/config",
            "/home/usuario/.gnupg/private-keys-v1.d/abc.key",
            "/home/usuario/.azure/accessTokens.json",
            "/home/usuario/.password-store/web/x.gpg",
        ]);
        permitidas(&[
            "/srv/app/aws-notas.txt",
            "/home/usuario/aws/credentials",
            "/home/usuario/.kubernetes/x",
            "/home/usuario/.awsome/x",
        ]);
    }

    #[test]
    fn docker_config_json_y_gcloud() {
        sensibles(&[
            "~/.docker/config.json",
            "/home/usuario/.docker/config.json",
            "/root/.docker/config.json",
            "/home/usuario/.DOCKER/CONFIG.JSON",
            "~/.config/gcloud/credentials.db",
            "/home/usuario/.config/gcloud/legacy_credentials/x/adc.json",
            "/home/usuario/.config/gcloud/a",
            "/home/usuario/.CONFIG/GCLOUD/a",
        ]);
        permitidas(&[
            "/home/usuario/.docker/otro.json",
            "/home/usuario/.docker/config.json.bak",
            "/home/usuario/.docker/contextos/config.json",
            "/home/usuario/.docker",
            "/home/usuario/docker/config.json",
            "/srv/app/config.json",
            "/home/usuario/.config/gcloud",
            "/home/usuario/.config/gcloud/",
            "/home/usuario/.config/gcloudx/y",
            "/home/usuario/.config/otro/gcloud/x",
            "/home/usuario/gcloud/x",
            "/home/usuario/.config/htop/htoprc",
        ]);
    }

    #[test]
    fn proc_environ() {
        sensibles(&[
            "/proc/1/environ",
            "/proc/self/environ",
            "/proc/thread-self/environ",
            "/proc/12345/environ",
            "/proc/self/task/7/environ",
            "/PROC/SELF/ENVIRON",
            "/proc//self//environ",
            "/proc/self/root/proc/self/environ",
        ]);
        permitidas(&[
            "/proc/self/status",
            "/proc/self/cmdline",
            "/proc/environ",
            "/proc/abc/environ",
            "/proc/1/environment",
            "/proc/self/environ/x",
            "/srv/proc/1/environ",
            "/home/usuario/proc/self/environ",
            "/proc",
        ]);
        // `~/proc/...` no es el de proc.
        permitida("~/proc/self/environ");
    }

    #[test]
    fn la_ampliacion_cuenta_tambien_por_la_real() {
        for real in [
            "/etc/ssh/ssh_host_rsa_key",
            "/etc/ssl/private/x.key2",
            "/etc/wireguard/wg0.conf",
            "/etc/security/opasswd",
            "/etc/shadow.bak",
            "/home/usuario/.netrc",
            "/home/usuario/.bash_history",
            "/srv/app/almacen.p12",
            "/home/usuario/.aws/credentials",
            "/home/usuario/.docker/config.json",
            "/home/usuario/.config/gcloud/x",
            "/proc/1234/environ",
        ] {
            let c = clasificar_ambas("/tmp/enlace", Some(real), &por_defecto());
            assert!(c.sensible && !c.protegida, "{real}");
        }
    }

    // ===== Barridos deterministas =====

    /// Generador congruencial para los barridos: sin dependencias y repetible.
    struct Azar(u64);

    impl Azar {
        fn siguiente(&mut self) -> u64 {
            self.0 = self
                .0
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            self.0 >> 33
        }

        fn hasta(&mut self, tope: usize) -> usize {
            (self.siguiente() % tope as u64) as usize
        }
    }

    const PIEZAS: &[&str] = &[
        "/",
        "/",
        "/",
        "/",
        "//",
        "/",
        "~/",
        "~",
        ".",
        "..",
        "etc",
        "ETC",
        "shadow",
        "gshadow",
        "passwd",
        "sudoers.d",
        "ssh",
        "ssh_host_rsa_key",
        "ssl",
        "private",
        "wireguard",
        "security",
        "opasswd",
        ".ssh",
        "authorized_keys",
        ".env",
        "id_rsa",
        "a.pem",
        "proc",
        "self",
        "thread-self",
        "1",
        "task",
        "root",
        "cwd",
        "fd",
        "environ",
        "System",
        "Volumes",
        "Data",
        ".aws",
        ".config",
        "gcloud",
        ".docker",
        "config.json",
        ".netrc",
        ".bash_history",
        "x.p12",
        "usuario",
        "x",
        "é",
        "ſ",
        "\u{212a}",
        " ",
        "\n",
        "\0",
        "\u{200b}",
        "\u{200d}",
        "\u{202e}",
        "\u{feff}",
        "\u{ad}",
        "\u{2028}",
        "\u{e0041}",
        "\u{3164}",
        "\u{1f600}",
    ];

    fn ruta_al_azar(azar: &mut Azar) -> String {
        let piezas = 1 + azar.hasta(14);
        (0..piezas)
            .map(|_| PIEZAS[azar.hasta(PIEZAS.len())])
            .collect()
    }

    fn con_un_invisible_mas(azar: &mut Azar, ruta: &str) -> String {
        let lista = invisibles();
        let letra = lista[azar.hasta(lista.len())];
        let limites: Vec<usize> = ruta
            .char_indices()
            .map(|(i, _)| i)
            .chain(std::iter::once(ruta.len()))
            .collect();
        let en = limites[azar.hasta(limites.len())];
        let mut nueva = String::with_capacity(ruta.len() + 4);
        nueva.push_str(&ruta[..en]);
        nueva.push(letra);
        nueva.push_str(&ruta[en..]);
        nueva
    }

    fn al_menos(a: Clasificacion, b: Clasificacion) -> bool {
        (!b.sensible || a.sensible) && (!b.protegida || a.protegida)
    }

    #[test]
    fn barrido_sin_panico_ni_perdidas_con_cadenas_pseudoaleatorias() {
        let mut azar = Azar(0x4d41_4749_2018);
        let patrones = compilar_patrones(&[]);
        let con_invisible = |ruta: &str| ruta.chars().any(es_invisible);
        for vuelta in 0..30_000 {
            let ruta = ruta_al_azar(&mut azar);
            let real = ruta_al_azar(&mut azar);
            let c = clasificar_ruta(&ruta, false, &patrones);
            // Sin pánico en nada de lo público (compila los patrones en cada
            // llamada: solo en una de cada cien vueltas, por el tiempo).
            let _ = normalizar(&ruta);
            let _ = es_protegida(&ruta);
            if vuelta % 100 == 0 {
                let _ = clasificar(&ruta, Some(&real), &[]);
                let _ = es_sensible(&ruta, &[]);
            }
            // Una real solo puede restringir más.
            let con_real = clasificar_ruta(&ruta, false, &patrones)
                .unir(clasificar_ruta(&real, true, &patrones));
            assert!(al_menos(con_real, c), "{ruta:?} {real:?}");
            // Lo que no se puede normalizar (y no es por un invisible, que se
            // quita aparte) es lo más restrictivo.
            if !con_invisible(&ruta) {
                match normalizar(&ruta) {
                    Err(_) => assert_eq!(c, MAS_RESTRICTIVA, "{ruta:?}"),
                    Ok(normalizada) => {
                        // Idempotente, sin invisibles y con el mismo veredicto.
                        assert_eq!(normalizar(&normalizada), Ok(normalizada.clone()));
                        assert_eq!(
                            clasificar_ruta(&normalizada, false, &patrones),
                            c,
                            "{ruta:?}"
                        );
                    }
                }
            } else {
                assert!(normalizar(&ruta).is_err(), "{ruta:?}");
            }
            // Meter un invisible en una ruta limpia nunca quita nada: la forma
            // sin él, que es la limpia, también se compara.
            if !con_invisible(&ruta) {
                let con_mas = con_un_invisible_mas(&mut azar, &ruta);
                let c_mas = clasificar_ruta(&con_mas, false, &patrones);
                assert!(al_menos(c_mas, c), "{ruta:?} -> {con_mas:?}");
            }
            if !con_invisible(&real) {
                let real_con_mas = con_un_invisible_mas(&mut azar, &real);
                assert!(
                    al_menos(
                        clasificar_ruta(&real_con_mas, true, &patrones),
                        clasificar_ruta(&real, true, &patrones)
                    ),
                    "{real:?} -> {real_con_mas:?}"
                );
            }
        }
    }

    #[test]
    fn barrido_de_bytes_arbitrarios_sin_panico() {
        // Cadenas de caracteres cualesquiera (de todo el rango de Unicode).
        let mut azar = Azar(0x5eed_1802);
        let patrones = compilar_patrones(&["*.secreto".to_string()]);
        for _ in 0..20_000 {
            let largo = azar.hasta(40);
            let texto: String = (0..largo)
                .filter_map(|_| {
                    let punto = match azar.hasta(4) {
                        0 => azar.hasta(0x80) as u32,
                        1 => 0x2000 + azar.hasta(0x100) as u32,
                        2 => 0xE0000 + azar.hasta(0x200) as u32,
                        _ => azar.hasta(0x11_0000) as u32,
                    };
                    char::from_u32(punto)
                })
                .collect();
            let _ = normalizar(&texto);
            let _ = clasificar_ruta(&texto, false, &patrones);
            let _ = clasificar_ruta(&format!("/{texto}"), true, &patrones);
            let _ = clasificar_ruta(&format!("~/{texto}"), false, &patrones);
            let _ = clasificar_ruta(&format!("/etc/{texto}"), false, &patrones);
        }
    }

    #[test]
    fn rutas_del_tamano_del_tope_se_clasifican_sin_costes_raros() {
        let patrones = por_defecto();
        for ruta in [
            "/a".repeat(MAX_BYTES_RUTA / 2),
            "/.".repeat(MAX_BYTES_RUTA / 2),
            "/\u{200b}".repeat(MAX_BYTES_RUTA / 4),
            format!("/{}", "\u{202e}".repeat((MAX_BYTES_RUTA - 1) / 3)),
            "/proc/self/root".repeat(MAX_BYTES_RUTA / 15),
            "/..".repeat(MAX_BYTES_RUTA / 3),
        ] {
            assert!(ruta.len() <= MAX_BYTES_RUTA);
            let _ = clasificar(&ruta, Some(&ruta), &patrones);
            let _ = normalizar(&ruta);
        }
        // Y con patrones adicionales enormes y de más.
        let enormes: Vec<String> = (0..50_000).map(|i| format!("x{i}*")).collect();
        let _ = clasificar("/srv/app/x1", None, &enormes);
    }

    // ------------------------------------------------ alias inverso (escritura[8])

    fn raices(lista: &[&str]) -> Vec<String> {
        lista.iter().map(|ruta| (*ruta).to_string()).collect()
    }

    #[test]
    fn lo_que_cuelga_de_una_raiz_protegida_resuelta_es_protegido_aunque_no_lleve_ssh() {
        // `~/.ssh -> ~/dotfiles/ssh`: la real de la raíz es `/home/usuario/dotfiles/ssh`.
        let reales = raices(&["/home/usuario/dotfiles/ssh", "/etc/sudoers.d"]);
        for real in [
            "/home/usuario/dotfiles/ssh/config",
            "/home/usuario/dotfiles/ssh/rc",
            "/home/usuario/dotfiles/ssh/sub/dir/fichero",
            // La propia raíz.
            "/home/usuario/dotfiles/ssh",
            // Mayúsculas y minúsculas no cuentan (macOS).
            "/Home/Usuario/DotFiles/SSH/config",
            "/etc/sudoers.d/90-agente",
        ] {
            assert!(cuelga_de_raiz_protegida(real, &reales), "{real}");
        }
        // Un invisible no esconde la raíz.
        assert!(cuelga_de_raiz_protegida(
            "/home/usuario/dot\u{200b}files/ssh/config",
            &reales
        ));
    }

    #[test]
    fn lo_que_no_cuelga_de_ninguna_raiz_no_lo_es() {
        let reales = raices(&["/home/usuario/dotfiles/ssh"]);
        for real in [
            "/home/usuario/dotfiles/ssh-otro/config",
            "/home/usuario/dotfiles/ssh2",
            "/home/usuario/dotfiles",
            "/home/usuario/dotfiles/zsh/rc",
            "/etc/hosts",
            "/",
        ] {
            assert!(!cuelga_de_raiz_protegida(real, &reales), "{real}");
        }
        // Sin raíces (no hay `~/.ssh` o no es un directorio): nada.
        assert!(!cuelga_de_raiz_protegida("/home/usuario/x", &[]));
        // Una raíz vacía (`/`) no protege el mundo entero, y la basura no cuelga.
        assert!(!cuelga_de_raiz_protegida(
            "/home/usuario/x",
            &raices(&["/"])
        ));
        assert!(!cuelga_de_raiz_protegida("relativa/x", &reales));
        assert!(!cuelga_de_raiz_protegida("/a/../b", &raices(&["/b"])));
        assert!(!cuelga_de_raiz_protegida(
            "/home/usuario/x",
            &raices(&["relativa"])
        ));
    }

    #[test]
    fn las_raices_con_alias_son_directorios_conocidos() {
        assert_eq!(RAICES_PROTEGIDAS_CON_ALIAS, ["~/.ssh", "/etc/sudoers.d"]);
        for raiz in RAICES_PROTEGIDAS_CON_ALIAS {
            // Por nombre ya son protegidas: el alias inverso solo añade otras rutas.
            assert!(es_protegida(&format!("{raiz}/algo")), "{raiz}");
        }
    }
}
