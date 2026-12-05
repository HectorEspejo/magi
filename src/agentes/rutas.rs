//! Rutas de los agentes: normalización, ficheros sensibles y rutas protegidas
//! (informe de la Fase 18, §7.4).
//!
//! # Normalización
//!
//! [`normalizar`] deja la ruta en la forma única con la que se opera y se
//! compara: absoluta, o `~/…` (el home remoto, que resuelve el SFTP y que no se
//! expande aquí). Sin `..`, sin NUL ni caracteres de control, de 4096 bytes
//! como mucho, con las barras repetidas juntadas y sin barra final salvo la
//! raíz (`/`) y el propio home (`~/`). Los componentes `.` se resuelven (se
//! quitan: `/etc/./hosts` es `/etc/hosts`), porque nunca cambian de directorio.
//! Quien opere con una ruta del agente debe usar **la normalizada**, no la
//! pedida.
//!
//! # Clasificación
//!
//! [`clasificar`] mira la ruta pedida **y** la real (`realpath` por SFTP; para
//! un fichero que aún no existe, la real del directorio más el nombre) y se
//! queda con lo más restrictivo.
//!
//! - **Sensibles** (no se leen ni se escriben sin un permiso con «sensibles»):
//!   los patrones de `[archivos] avisar` aplicados al nombre del fichero (por
//!   defecto `.env*`, `*.pem`, `*.key` e `id_*`), `/etc/shadow` y
//!   `/etc/gshadow`, y cualquier ruta **bajo** un directorio `.ssh/`.
//! - **Protegidas** (ningún agente las escribe, ni con aprobación ni con
//!   «sensibles»): cualquier ruta con un componente `.ssh`, todo componente
//!   que empiece por `authorized_keys`, `/etc/sudoers` y todo lo que hay bajo
//!   `/etc/sudoers.d/`, `/etc/passwd`, `/etc/group`, `/etc/shadow` y
//!   `/etc/gshadow`.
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
//! - **Mayúsculas y minúsculas no cuentan**, y tampoco las formas Unicode que
//!   un sistema de ficheros insensible las igualaría (`.SSH`, `.ſsh`, el signo
//!   Kelvin en `authorized_Keys`): en macOS `~/.SSH/authorized_keys` es el
//!   fichero de siempre. Los patrones de `[archivos] avisar` también casan sin
//!   distinguir mayúsculas (`.ENV` es sensible). El precio son falsos
//!   positivos raros (`ID_notas.txt`).
//! - **`/private/etc/…`** vale como `/etc/…`: en macOS, `/etc` es un enlace a
//!   `/private/etc` y su `realpath` da esa forma.
//! - **Todo componente** que empiece por `authorized_keys` protege, no solo el
//!   nombre final: `/etc/ssh/authorized_keys/usuario` es un fichero de claves.
//! - `/etc/shadow-` y `/etc/gshadow-` (las copias de seguridad de las
//!   contraseñas) son sensibles.
//! - `clasificar` no exige una ruta normalizada: ante `..` o `.` evalúa la ruta
//!   tal cual y también resuelta, y se queda con lo más restrictivo.
//! - Un patrón de `[archivos] avisar` que no sea un glob válido se descarta sin
//!   más (una errata en `config.toml` no puede romper la puerta): con una lista
//!   vacía, solo quedan las reglas fijas.

use globset::{GlobBuilder, GlobSet, GlobSetBuilder};

/// Tope de una ruta, en bytes.
pub const MAX_BYTES_RUTA: usize = 4096;

/// Normaliza la ruta que pide un agente (véase el módulo). Los errores están
/// escritos para que el agente sepa qué hacer y no repiten la ruta.
pub fn normalizar(ruta: &str) -> Result<String, String> {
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
    let cuerpo = partes.join("/");
    Ok(if en_el_home {
        format!("~/{cuerpo}")
    } else {
        format!("/{cuerpo}")
    })
}

/// Lo más restrictivo que se sabe de una ruta (o de la pareja pedida y real).
/// Se ordenan de menos a más restrictivo: `Permitida < Sensible < Protegida`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum VeredictoRuta {
    /// Nada la restringe.
    Permitida,
    /// No se lee ni se escribe sin un permiso con «sensibles».
    Sensible,
    /// Ningún agente la escribe, ni con aprobación ni con «sensibles».
    Protegida,
}

/// Las dos propiedades por separado: una ruta puede ser protegida sin ser
/// sensible (`/etc/passwd`: se lee, no se escribe) y al revés (`.env`: se
/// escribe con permiso «sensibles»).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Clasificacion {
    /// No se lee ni se escribe sin un permiso con «sensibles».
    pub sensible: bool,
    /// Ningún agente la escribe, ni con aprobación ni con «sensibles».
    pub protegida: bool,
}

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
/// el más restrictivo de los dos. `patrones_avisar` son los de
/// `[archivos] avisar`.
pub fn clasificar(pedida: &str, real: Option<&str>, patrones_avisar: &[String]) -> VeredictoRuta {
    clasificar_ambas(pedida, real, patrones_avisar).veredicto()
}

/// Como [`clasificar`], pero con las dos propiedades por separado.
pub fn clasificar_ambas(
    pedida: &str,
    real: Option<&str>,
    patrones_avisar: &[String],
) -> Clasificacion {
    let patrones = compilar_patrones(patrones_avisar);
    std::iter::once(pedida)
        .chain(real)
        .map(|ruta| clasificar_una(ruta, &patrones))
        .fold(Clasificacion::default(), Clasificacion::unir)
}

/// `true` si la ruta (una sola, sin mirar su real) es sensible.
pub fn es_sensible(ruta: &str, patrones_avisar: &[String]) -> bool {
    clasificar_una(ruta, &compilar_patrones(patrones_avisar)).sensible
}

/// `true` si la ruta (una sola, sin mirar su real) es protegida.
pub fn es_protegida(ruta: &str) -> bool {
    clasificar_una(ruta, &GlobSet::empty()).protegida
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

/// Componentes de la ruta, ya plegados, sin vacíos ni `.`, y si es absoluta.
/// Los `..` se conservan: esta función no resuelve nada.
fn componentes(ruta: &str) -> (bool, Vec<String>) {
    let partes = ruta
        .split('/')
        .filter(|parte| !parte.is_empty() && *parte != ".")
        .map(plegar)
        .collect();
    (ruta.starts_with('/'), partes)
}

/// La ruta con los `..` resueltos de forma léxica. Un `..` que no se puede
/// resolver (en la raíz se queda en la raíz; en un home o en una ruta que ya
/// sube, se conserva) no abre nada.
fn resolver(absoluta: bool, partes: &[String]) -> Vec<String> {
    let mut resuelta: Vec<String> = Vec::with_capacity(partes.len());
    for parte in partes {
        if parte != ".." {
            resuelta.push(parte.clone());
            continue;
        }
        match resuelta.last().map(String::as_str) {
            Some(ultima) if ultima != ".." && ultima != "~" => {
                resuelta.pop();
            }
            None if absoluta => {}
            _ => resuelta.push(parte.clone()),
        }
    }
    resuelta
}

/// Lo que cuelga de `/etc` (o de `/private/etc`, que es lo mismo en macOS), si
/// la ruta es absoluta y empieza por ahí.
fn tras_etc(absoluta: bool, partes: &[String]) -> Option<&[String]> {
    if !absoluta {
        return None;
    }
    let partes = match partes.split_first() {
        Some((primera, resto)) if primera == "private" => resto,
        _ => partes,
    };
    match partes.split_first() {
        Some((primera, resto)) if primera == "etc" => Some(resto),
        _ => None,
    }
}

fn compilar_patrones(patrones: &[String]) -> GlobSet {
    let mut constructor = GlobSetBuilder::new();
    for patron in patrones {
        let patron = patron.trim();
        if patron.is_empty() {
            continue;
        }
        if let Ok(glob) = GlobBuilder::new(patron).case_insensitive(true).build() {
            constructor.add(glob);
        }
    }
    constructor.build().unwrap_or_else(|_| GlobSet::empty())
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

fn sensible_por_componentes(absoluta: bool, partes: &[String], patrones: &GlobSet) -> bool {
    // Cualquier ruta bajo un directorio `.ssh/` (el propio `.ssh` solo da
    // nombres al listarse).
    if let Some((_, ancestros)) = partes.split_last() {
        if ancestros.iter().any(|parte| parte == ".ssh") {
            return true;
        }
    }
    let en_etc = tras_etc(absoluta, partes)
        .and_then(|resto| resto.first())
        .is_some_and(|primera| {
            matches!(
                primera.as_str(),
                "shadow" | "gshadow" | "shadow-" | "gshadow-"
            )
        });
    if en_etc {
        return true;
    }
    // Los patrones de `[archivos] avisar` van contra el nombre del fichero.
    partes
        .last()
        .is_some_and(|nombre| nombre != ".." && patrones.is_match(nombre))
}

fn clasificar_una(ruta: &str, patrones: &GlobSet) -> Clasificacion {
    let (absoluta, tal_cual) = componentes(ruta);
    let resueltos = resolver(absoluta, &tal_cual);
    Clasificacion {
        sensible: sensible_por_componentes(absoluta, &tal_cual, patrones)
            || sensible_por_componentes(absoluta, &resueltos, patrones),
        protegida: protegida_por_componentes(absoluta, &tal_cual)
            || protegida_por_componentes(absoluta, &resueltos),
    }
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
    fn los_patrones_llegan_por_parametro() {
        let propios = vec!["*.secreto".to_string(), "token*".to_string()];
        for (ruta, esperado) in [
            ("/srv/app/a.secreto", VeredictoRuta::Sensible),
            ("/srv/app/TOKEN.txt", VeredictoRuta::Sensible),
            ("/srv/app/token", VeredictoRuta::Sensible),
            ("/srv/app/.env", VeredictoRuta::Permitida),
            ("/srv/app/id_rsa", VeredictoRuta::Permitida),
            ("/srv/app/a.pem", VeredictoRuta::Permitida),
        ] {
            assert_eq!(clasificar(ruta, None, &propios), esperado, "{ruta}");
        }
    }

    #[test]
    fn sin_patrones_solo_quedan_las_reglas_fijas() {
        let ninguno: Vec<String> = Vec::new();
        assert_eq!(
            clasificar("/srv/app/.env", None, &ninguno),
            VeredictoRuta::Permitida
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
        assert!(!es_sensible("/srv/app/.env", &ninguno));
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
            "/etc/shadowx",
            "/etc/gshadowx",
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
        sensible("/srv/app/x/../.env");
        sensible("/srv/app/.env/../.env");
        permitida("/srv/app/x/..");
        permitida("/srv/app/x/../y");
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
    fn la_raiz_la_ruta_vacia_y_las_barras_no_son_nada() {
        for ruta in [
            "/", "//", "///", "", "~", "~/", ".", "..", "./", "/.", "/..",
        ] {
            permitida(ruta);
        }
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
        // Subir más allá de la raíz se queda en la raíz.
        protegida("/../../../etc/shadow");
        protegida("/a/../../etc/passwd");
        // Subir desde el home no se resuelve, y lo que cuelga se sigue viendo.
        protegida("~/../.ssh/id_rsa");
        protegida("~/x/../../etc/../.ssh/id_rsa");
        sensible("~/../.env");
    }
}
