//! Tapado de secretos en lo que vuelve a un agente (informe de la Fase 18,
//! §7.5).
//!
//! Todo texto que vuelve al agente (salidas, ficheros, logs, servicios,
//! snippets y mensajes de error del host) pasa por [`tapar`] o por
//! [`tapar_con_contexto`], y también el objetivo que se anota en REGISTRO. Es una
//! red, no una garantía (R208): lo seguro es no darle al agente los hosts o
//! ficheros donde viven los secretos.
//!
//! Los patrones son fijos (la constante [`FAMILIAS`]): no se configuran ni se
//! amplían en tiempo de ejecución. Cada coincidencia se sustituye por una marca
//! `⟦tapado: …⟧` y se cuenta.
//!
//! Reglas de aplicación:
//!
//! - Los bloques de clave privada (multilínea) van primero, para que un token
//!   dentro de un bloque no cuente dos veces. Un bloque sin `END` llega hasta el
//!   final del texto.
//! - Después van las familias de tokens, en el orden de [`FAMILIAS`]. Cada una
//!   se aplica sobre el resultado de las anteriores, y una marca no casa con
//!   ningún patrón: no hay solapes ni doble recuento, y el resultado es
//!   determinista.
//! - Los tokens son «N o más»: la coincidencia se come toda la racha de
//!   caracteres del token, también cuando el informe da una longitud exacta
//!   (AWS, Google, clave de agente), para no dejar a la vista el resto de un
//!   secreto más largo de lo esperado.
//! - Límite por delante: los prefijos cortos que pueden aparecer dentro de una
//!   palabra corriente (`sk-` en `task-…` o `disk-…`, `hf_`, `npm_`…) exigen que
//!   lo que los precede no sea una letra, una cifra ni `_`; ese carácter se
//!   conserva. Los de prefijo largo y único (`ghp_`, `github_pat_`, `glpat-`,
//!   `xox`, `AKIA`/`ASIA`, `AIza`, `sk-ant-`, `magi_ag_`, `eyJ`, `AGE-SECRET-KEY-1`
//!   y los bloques `BEGIN` y `PuTTY`) no lo exigen: un secreto pegado a otro
//!   texto se tapa igual. A cambio, `REGION=ASIAPACIFICREGIONHEAD` se tapa como
//!   una clave de AWS: es un falso positivo conocido (rebuscado) y se acepta
//!   antes que dejar un secreto pegado al texto que lo rodea.
//! - Al final, y sobre lo que ya queda, los valores sensibles por su nombre, en
//!   este orden: la credencial de las cabeceras `Authorization`, los valores de
//!   las opciones `--password`, `--passwd` y `--token` y sus abreviaturas
//!   (`ps` los enseña en las líneas de órdenes; las dos, desde el cierre de la
//!   Fase 18, D504) y los valores de los pares `CLAVE=valor` de nombre sensible
//!   (ver [`tapar_con_contexto`] y [`MARCA_VALOR`]).
//! - Es idempotente: tapar un texto ya tapado no cambia nada y da cero. Un valor
//!   que ya es [`MARCA_VALOR`] acaba justo tras ella, aunque lo siga algo que
//!   sin comillas sería parte del valor (el `]` de `["--password", ⟦…⟧]`).
//!
//! Los patrones se evalúan con la crate `regex`, que garantiza tiempo lineal en
//! el texto (sin retroceso catastrófico): un texto de varios MiB no es un
//! problema, y se prueba. Los valores de los pares se miden a mano, de una
//! pasada, con el mismo cuidado.
//!
//! # Tramos con contexto
//!
//! Un fichero grande se lee por tramos y un secreto puede caer partido entre
//! dos. [`tapar_con_contexto`] busca los secretos sobre `antes + texto +
//! después` y devuelve solo lo que corresponde a `texto`: lo que cae fuera no
//! sale, y cada secreto que se solapa con `texto` cuenta una vez.

use std::sync::LazyLock;

use regex::Regex;

/// Resultado de tapar un texto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tapado {
    /// El texto con cada secreto sustituido por su marca.
    pub texto: String,
    /// Cuántos posibles secretos se taparon.
    pub tapados: usize,
}

/// Marca de las claves privadas (bloques `-----BEGIN … PRIVATE KEY-----`).
pub const MARCA_CLAVE_PRIVADA: &str = "⟦tapado: clave privada⟧";
/// Marca de los bloques de clave privada PGP.
pub const MARCA_CLAVE_PGP: &str = "⟦tapado: clave PGP⟧";
/// Marca de los bloques de clave PuTTY (`.ppk`).
pub const MARCA_CLAVE_PUTTY: &str = "⟦tapado: clave de PuTTY⟧";
/// Marca de los tokens de GitHub.
pub const MARCA_GITHUB: &str = "⟦tapado: token de GitHub⟧";
/// Marca de los tokens de GitLab.
pub const MARCA_GITLAB: &str = "⟦tapado: token de GitLab⟧";
/// Marca de los tokens de Slack.
pub const MARCA_SLACK: &str = "⟦tapado: token de Slack⟧";
/// Marca de los tokens de aplicación de Slack (`xapp-`).
pub const MARCA_SLACK_APP: &str = "⟦tapado: token de aplicación de Slack⟧";
/// Marca de las claves de acceso de AWS.
pub const MARCA_AWS: &str = "⟦tapado: clave de AWS⟧";
/// Marca de las claves de Stripe.
pub const MARCA_STRIPE: &str = "⟦tapado: clave de Stripe⟧";
/// Marca de las claves de Google.
pub const MARCA_GOOGLE: &str = "⟦tapado: clave de Google⟧";
/// Marca de las claves de Anthropic.
pub const MARCA_ANTHROPIC: &str = "⟦tapado: clave de Anthropic⟧";
/// Marca de las claves de OpenAI.
pub const MARCA_OPENAI: &str = "⟦tapado: clave de OpenAI⟧";
/// Marca de las claves de OpenRouter.
pub const MARCA_OPENROUTER: &str = "⟦tapado: clave de OpenRouter⟧";
/// Marca de los tokens de npm.
pub const MARCA_NPM: &str = "⟦tapado: token de npm⟧";
/// Marca de los tokens de PyPI.
pub const MARCA_PYPI: &str = "⟦tapado: token de PyPI⟧";
/// Marca de los tokens de Hugging Face.
pub const MARCA_HUGGING_FACE: &str = "⟦tapado: token de Hugging Face⟧";
/// Marca de los tokens de DigitalOcean.
pub const MARCA_DIGITALOCEAN: &str = "⟦tapado: token de DigitalOcean⟧";
/// Marca de las claves privadas de `age`.
pub const MARCA_AGE: &str = "⟦tapado: clave de age⟧";
/// Marca de los JWT.
pub const MARCA_JWT: &str = "⟦tapado: JWT⟧";
/// Marca de los JWT sin firma (el último trozo, vacío).
pub const MARCA_JWT_SIN_FIRMA: &str = "⟦tapado: JWT sin firma⟧";
/// Marca de los JWE (cinco trozos).
pub const MARCA_JWE: &str = "⟦tapado: JWE⟧";
/// Marca de la clave de un agente de MAGI.
pub const MARCA_CLAVE_AGENTE: &str = "⟦tapado: clave de agente⟧";
/// Marca del valor de un par `CLAVE=valor` de nombre sensible, de la credencial
/// de una cabecera `Authorization` y del valor de `--password`, `--passwd` y
/// `--token` (y sus abreviaturas).
pub const MARCA_VALOR: &str = "⟦tapado: valor sensible⟧";

/// Una familia de secretos: su patrón, su marca y si exige límite por delante.
struct Familia {
    patron: &'static str,
    marca: &'static str,
    /// Lo que precede al patrón no puede ser una letra, una cifra ni `_`.
    limite_delante: bool,
}

/// Las familias, en el orden en que se aplican: primero los bloques multilínea y
/// después los tokens. La longitud mínima de cada una es la del informe de la
/// Fase 18 (§7.5) y las ampliaciones que decidió el desarrollador el 5 dic 2026.
/// En los bloques, el cuerpo es todo (saltos incluidos) hasta el primer `END` y,
/// si no hay, hasta el final del texto.
const FAMILIAS: &[Familia] = &[
    // Clave privada: RSA, EC, DSA, OPENSSH, ENCRYPTED y PKCS#8 (sin tipo).
    Familia {
        patron: r"(?s)-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY-----.*?(?:-----END (?:[A-Z0-9]+ )*PRIVATE KEY-----|\z)",
        marca: MARCA_CLAVE_PRIVADA,
        limite_delante: false,
    },
    // Clave PGP: el nombre del bloque no termina en `PRIVATE KEY-----`.
    Familia {
        patron: r"(?s)-----BEGIN PGP PRIVATE KEY BLOCK-----.*?(?:-----END PGP PRIVATE KEY BLOCK-----|\z)",
        marca: MARCA_CLAVE_PGP,
        limite_delante: false,
    },
    // Clave PuTTY (`.ppk`): desde la cabecera hasta la línea `Private-MAC:` con
    // su valor; sin ella, hasta el final.
    Familia {
        patron: r"(?s)PuTTY-User-Key-File-.*?(?:Private-MAC:[^\r\n]*|\z)",
        marca: MARCA_CLAVE_PUTTY,
        limite_delante: false,
    },
    // GitHub: `gh[pousr]_` y 36 o más alfanuméricos; `github_pat_` y 22 o más
    // (esos tokens llevan un `_` en medio, así que el guion bajo cuenta).
    Familia {
        patron: r"gh[pousr]_[A-Za-z0-9]{36,}|github_pat_[A-Za-z0-9_]{22,}",
        marca: MARCA_GITHUB,
        limite_delante: false,
    },
    // GitLab: `glpat-` y 20 o más.
    Familia {
        patron: r"glpat-[A-Za-z0-9_-]{20,}",
        marca: MARCA_GITLAB,
        limite_delante: false,
    },
    // Slack: `xox[abprs]-` y 10 o más (llevan guiones en medio).
    Familia {
        patron: r"xox[abprs]-[A-Za-z0-9-]{10,}",
        marca: MARCA_SLACK,
        limite_delante: false,
    },
    // Slack de aplicación: `xapp-1-` y 20 o más entre alfanuméricos y guiones.
    Familia {
        patron: r"xapp-1-[A-Za-z0-9-]{20,}",
        marca: MARCA_SLACK_APP,
        limite_delante: true,
    },
    // AWS: `AKIA` o `ASIA` y 16 mayúsculas o cifras.
    Familia {
        patron: r"A[KS]IA[A-Z0-9]{16,}",
        marca: MARCA_AWS,
        limite_delante: false,
    },
    // Stripe: `sk_live_` o `rk_live_` y 16 o más (`task_live_…` no es una clave).
    Familia {
        patron: r"[sr]k_live_[A-Za-z0-9]{16,}",
        marca: MARCA_STRIPE,
        limite_delante: true,
    },
    // Google: `AIza` y 35.
    Familia {
        patron: r"AIza[A-Za-z0-9_-]{35,}",
        marca: MARCA_GOOGLE,
        limite_delante: false,
    },
    // Anthropic: `sk-ant-` y 20 o más. Va antes que OpenAI.
    Familia {
        patron: r"sk-ant-[A-Za-z0-9_-]{20,}",
        marca: MARCA_ANTHROPIC,
        limite_delante: false,
    },
    // OpenRouter: `sk-or-` (también `sk-or-v1-`) y 20 o más.
    Familia {
        patron: r"sk-or-[A-Za-z0-9_-]{20,}",
        marca: MARCA_OPENROUTER,
        limite_delante: true,
    },
    // OpenAI: `sk-proj-`, `sk-svcacct-` o `sk-admin-` y 20 o más, o `sk-` y 32 o
    // más alfanuméricos. El límite por delante evita `task-…`, `disk-…`, `mask-…`.
    Familia {
        patron: r"sk-(?:proj|svcacct|admin)-[A-Za-z0-9_-]{20,}|sk-[A-Za-z0-9]{32,}",
        marca: MARCA_OPENAI,
        limite_delante: true,
    },
    // npm: `npm_` y 36 alfanuméricos.
    Familia {
        patron: r"npm_[A-Za-z0-9]{36,}",
        marca: MARCA_NPM,
        limite_delante: true,
    },
    // PyPI: `pypi-AgEI` y 50 o más base64url.
    Familia {
        patron: r"pypi-AgEI[A-Za-z0-9_-]{50,}",
        marca: MARCA_PYPI,
        limite_delante: true,
    },
    // Hugging Face: `hf_` y 34 o más alfanuméricos.
    Familia {
        patron: r"hf_[A-Za-z0-9]{34,}",
        marca: MARCA_HUGGING_FACE,
        limite_delante: true,
    },
    // DigitalOcean: `dop_v1_`, `doo_v1_` o `dor_v1_` y 64 hexadecimales.
    Familia {
        patron: r"do[opr]_v1_[0-9A-Fa-f]{64,}",
        marca: MARCA_DIGITALOCEAN,
        limite_delante: true,
    },
    // age: `AGE-SECRET-KEY-1` y 58 mayúsculas o cifras.
    Familia {
        patron: r"AGE-SECRET-KEY-1[A-Z0-9]{58,}",
        marca: MARCA_AGE,
        limite_delante: false,
    },
    // JWE: cinco trozos base64url (el segundo, la clave cifrada, puede ir vacío).
    // Va antes que los JWT para que no se coma solo los tres primeros trozos.
    Familia {
        patron: r"eyJ[A-Za-z0-9_-]{7,}\.[A-Za-z0-9_-]*\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]{10,}",
        marca: MARCA_JWE,
        limite_delante: false,
    },
    // JWT: `eyJ` y tres trozos base64url de 10 o más separados por puntos (el
    // primero cuenta `eyJ`).
    Familia {
        patron: r"eyJ[A-Za-z0-9_-]{7,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
        marca: MARCA_JWT,
        limite_delante: false,
    },
    // JWT sin firma: los dos primeros trozos y el punto final, sin nada detrás
    // (`\B` tras el punto: lo siguiente no es una letra, una cifra ni `_`).
    Familia {
        patron: r"eyJ[A-Za-z0-9_-]{7,}\.[A-Za-z0-9_-]{10,}\.(?-u:\B)",
        marca: MARCA_JWT_SIN_FIRMA,
        limite_delante: false,
    },
    // Clave de agente de MAGI: `magi_ag_` y 43 base64url.
    Familia {
        patron: r"magi_ag_[A-Za-z0-9_-]{43,}",
        marca: MARCA_CLAVE_AGENTE,
        limite_delante: false,
    },
];

/// El nombre de un par `CLAVE=valor` de nombre sensible, hasta el separador (y los
/// espacios que lo siguen): contiene, sin distinguir mayúsculas, alguna de las
/// palabras de la lista, con un `=` o un `:` detrás (y, si el nombre iba entre
/// comillas, la de cierre). No consume el valor: lo mide [`medir_valor`].
const NOMBRE_SENSIBLE: &str = r#"(?i-u)(?:password|passwd|secret|token|api_key|apikey|api-key|private_key|private-key|access_key|credential)[A-Za-z0-9_.-]*["']?[ \t]*[=:][ \t]*"#;

/// El nombre de una cabecera `Authorization`, sin distinguir mayúsculas y con
/// la palabra que la lleva entera desde su comienzo (`Proxy-Authorization`,
/// `HTTP_AUTHORIZATION`), hasta el separador: `:` o `=`, con espacios
/// opcionales y, si el nombre iba entre comillas (`"Authorization": …`), la de
/// cierre. No consume la credencial: la mide [`medir_autorizacion`].
const NOMBRE_AUTORIZACION: &str = r#"(?i-u)[A-Za-z0-9_.-]*authorization["']?[ \t]*[:=][ \t]*"#;

/// Una opción `--password`, `--passwd` o `--token` de una línea de órdenes, con
/// el nombre entero o abreviado como lo admite `getopt_long` (`mysql --pass=…`):
/// `--pass`, `--passw`, `--passwo`, `--passwor`, `--tok` y `--toke`. Nada más
/// corto, que sería de otras opciones, ni más largo (no `--password-file`,
/// `--passphrase` ni `--token-ttl`), sin distinguir mayúsculas, hasta su valor:
/// tras `=`, tras espacios o, en una lista JSON o de Python (`"--password",
/// "x"`), tras la comilla de cierre y la coma. Lo que la precede no es una
/// letra, una cifra ni `_` (`x--token` no es la opción). No consume el valor:
/// lo mide [`medir_opcion`].
const OPCION_SENSIBLE: &str = r#"(?i-u)(?-u:\B)--(?:password|passwor|passwo|passwd|passw|pass|token|toke|tok)(?:=|[ \t]+|["'][ \t]*,[ \t]*)"#;

/// Esquemas de autenticación de HTTP que se dejan a la vista delante de la
/// credencial (`Authorization: Bearer ⟦…⟧`), sin distinguir mayúsculas. Solo
/// estos: con otro, o sin esquema, se tapa todo lo que sigue al nombre.
const ESQUEMAS_AUTORIZACION: [&str; 9] = [
    "basic",
    "bearer",
    "digest",
    "token",
    "negotiate",
    "ntlm",
    "dpop",
    "oauth",
    "aws4-hmac-sha256",
];

/// Valores de un par sensible que no son un secreto: booleanos, nulos y
/// conmutadores sin significado secreto (sin distinguir mayúsculas).
const VALORES_SIN_SECRETO: [&str; 14] = [
    "yes", "no", "true", "false", "on", "off", "none", "null", "0", "1", "enabled", "disabled",
    "required", "optional",
];

/// Largo máximo, en bytes, de una marca `⟦…⟧` cuando se busca su cierre dentro de
/// un valor: más allá no se mira (el recorrido sigue siendo lineal).
const MAX_MARCA: usize = 64;

/// Una familia ya compilada.
struct Patron {
    expresion: Regex,
    marca: &'static str,
}

/// Las familias, compiladas una sola vez.
static COMPILADOS: LazyLock<Vec<Patron>> = LazyLock::new(|| {
    FAMILIAS
        .iter()
        .map(|familia| {
            let patron = if familia.limite_delante {
                format!(r"(?-u:\b)(?:{})", familia.patron)
            } else {
                familia.patron.to_owned()
            };
            Patron {
                expresion: Regex::new(&patron)
                    .expect("los patrones fijos de §7.5 son expresiones regulares válidas"),
                marca: familia.marca,
            }
        })
        .collect()
});

/// El patrón del nombre de los pares sensibles, compilado una sola vez.
static NOMBRES_SENSIBLES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(NOMBRE_SENSIBLE).expect("el patrón de nombres sensibles es una expresión válida")
});

/// El patrón del nombre de las cabeceras `Authorization`, compilado una vez.
static NOMBRES_AUTORIZACION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(NOMBRE_AUTORIZACION)
        .expect("el patrón de las cabeceras Authorization es una expresión válida")
});

/// El patrón de las opciones sensibles, compilado una sola vez.
static OPCIONES_SENSIBLES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(OPCION_SENSIBLE)
        .expect("el patrón de las opciones sensibles es una expresión válida")
});

/// Tapa los posibles secretos de `texto` y cuenta cuántos tapó.
///
/// Los patrones, su orden y sus marcas son fijos (informe de la Fase 18, §7.5).
/// Nunca entra en pánico, sea cual sea el texto, y es idempotente. Equivale a
/// [`tapar_con_contexto`] sin contexto.
pub fn tapar(texto: &str) -> Tapado {
    tapar_con_contexto("", texto, "")
}

/// Tapa los posibles secretos de `texto` mirando también lo que hay `antes` y
/// `despues` de él (un tramo de un fichero leído por partes), y cuenta cuántos
/// tapó.
///
/// Los secretos se buscan sobre `antes + texto + despues`, pero solo se devuelve
/// lo que corresponde a `texto`:
///
/// - el trozo de un secreto que cae dentro de `texto` se sustituye por su marca, y
///   cada secreto que se solapa con `texto` cuenta una vez;
/// - lo que cae fuera de `texto` (en `antes` o `despues`) no sale ni cuenta;
/// - un bloque `BEGIN` sin `END` dentro del contexto sigue «hasta el final» del
///   contexto: tapa todo `texto` desde su comienzo.
///
/// El contexto debe venir ya saneado igual que `texto`. Con `texto` vacío no hay
/// nada que devolver. Un bloque cuyo `BEGIN` queda más allá de `antes` no se ve:
/// es el límite de la ventana de contexto.
///
/// Después de los bloques y los tokens, y sin doble recuento, se tapan los
/// valores de los pares `CLAVE=valor` cuyo nombre contiene `PASSWORD`, `PASSWD`,
/// `SECRET`, `TOKEN`, `API_KEY`, `APIKEY`, `API-KEY`, `PRIVATE_KEY`,
/// `PRIVATE-KEY`, `ACCESS_KEY` o `CREDENTIAL` (sin distinguir mayúsculas):
///
/// - el separador es `=` o `:`, con espacios opcionales alrededor;
/// - el valor va entre comillas dobles o simples (hasta la de cierre en la misma
///   línea; sin cierre, hasta el final de la línea) o sin comillas (hasta el
///   primer espacio, coma, punto y coma o final de línea). Se tapa el valor
///   entero, comillas incluidas, y se conservan el nombre y el separador:
///   `DB_PASSWORD=⟦tapado: valor sensible⟧`;
/// - no se tapan los valores vacíos, los que ya son una marca ni los booleanos o
///   nulos sin significado secreto (`yes`, `no`, `true`, `false`, `on`, `off`,
///   `none`, `null`, `0`, `1`, `enabled`, `disabled`, `required`, `optional`);
/// - un valor que lleva dentro una marca y algo más (un token ya tapado con texto
///   pegado) se tapa entero sin contarlo otra vez.
///
/// Falsos positivos aceptados: `TOKEN_FILE=/etc/x` se tapa; `PasswordAuthentication
/// no` (sin `=` ni `:`) no se toca; `PasswordAuthentication=no` no se tapa por ser
/// un booleano.
///
/// Antes de los pares, y con la misma marca y las mismas excepciones (vacíos, ya
/// tapados y booleanos), dos clases más (D504):
///
/// - La credencial de una cabecera `Authorization` (también `Proxy-Authorization`
///   y `HTTP_AUTHORIZATION`), con `:` o `=`: se tapa entera, y solo queda a la
///   vista el esquema si es uno de los conocidos (`Basic`, `Bearer`, `Digest`,
///   `Token`, `Negotiate`, `NTLM`, `DPoP`, `OAuth` y `AWS4-HMAC-SHA256`, sin
///   distinguir mayúsculas): `Authorization: Bearer ⟦tapado: valor sensible⟧`. Con
///   otro, o sin esquema, se tapa todo lo que sigue al nombre. Llega hasta el
///   final de la línea, porque `Digest` o `AWS4-HMAC-SHA256` llevan espacios y
///   comas y en `ps` no hay comillas que la cierren; si la cabecera va entre comillas
///   (`-H 'Authorization: …'`, `"HTTP_AUTHORIZATION=…"`), hasta la que la
///   cierra, y si la credencial lleva las suyas (`"Authorization": "…"`), lo de
///   dentro. Si el nombre se queda solo en su línea (una cabecera plegada, o
///   YAML con el valor en la línea de abajo) y la línea siguiente empieza, tras
///   sus espacios, por uno de esos esquemas, se tapa la credencial de esa línea;
///   con otra cosa debajo no se toca nada. Falso positivo aceptado:
///   `authorization: denied path=/x` tapa todo lo que sigue a los dos puntos.
/// - El valor de `--password`, `--passwd` y `--token` (el nombre entero o las
///   abreviaturas `--pass`, `--passw`, `--passwo`, `--passwor`, `--tok` y
///   `--toke`), tras `=` o tras espacios, entre comillas (enteras, comillas
///   incluidas) o sin ellas (hasta el primer espacio en blanco, porque en una
///   línea de órdenes una coma o un punto y coma son parte del valor), y se
///   conserva la opción: `--password ⟦tapado: valor sensible⟧`. Tras espacios,
///   una palabra que empieza por `--` es la opción siguiente, no un valor.
///   `--password-file /ruta`, `--passphrase x` y `--token-ttl 3600` no se tocan;
///   con `=` (`--password-file=/ruta`) los tapa la regla de los pares, como
///   `TOKEN_FILE`.
pub fn tapar_con_contexto(antes: &str, texto: &str, despues: &str) -> Tapado {
    if texto.is_empty() {
        return Tapado {
            texto: String::new(),
            tapados: 0,
        };
    }
    let mut ini = antes.len();
    let mut fin = ini + texto.len();
    let mut actual = if antes.is_empty() && despues.is_empty() {
        texto.to_owned()
    } else {
        let mut junto = String::with_capacity(antes.len() + texto.len() + despues.len());
        junto.push_str(antes);
        junto.push_str(texto);
        junto.push_str(despues);
        junto
    };
    let mut tapados = 0usize;

    for patron in COMPILADOS.iter() {
        let tramos = patron
            .expresion
            .find_iter(&actual)
            .map(|c| (c.start(), c.end(), true));
        if let Some(pasada) = aplicar(&actual, ini, fin, tramos, patron.marca) {
            actual = pasada.texto;
            ini = pasada.ini;
            fin = pasada.fin;
            tapados += pasada.contados;
        }
    }

    for clase in CLASES_DE_VALOR {
        let valores = ValoresSensibles {
            texto: &actual,
            desde: 0,
            clase,
        };
        if let Some(pasada) = aplicar(&actual, ini, fin, valores, MARCA_VALOR) {
            actual = pasada.texto;
            ini = pasada.ini;
            fin = pasada.fin;
            tapados += pasada.contados;
        }
    }

    // Solo sale lo que corresponde a `texto`.
    actual.truncate(fin);
    if ini > 0 {
        actual.drain(..ini);
    }
    Tapado {
        texto: actual,
        tapados,
    }
}

/// El resultado de aplicar una familia sobre el texto de trabajo: el texto nuevo,
/// dónde caen ahora los límites de `texto` y cuántos secretos se solapaban con él.
struct Pasada {
    texto: String,
    ini: usize,
    fin: usize,
    contados: usize,
}

/// Sustituye cada tramo `(inicio, fin, contar)` de `actual` por `marca` y
/// recoloca los límites `ini..fin` (lo que es `texto`): un tramo que cruza un
/// límite deja su marca dentro de `texto` y lo que cae fuera no entra. Cuenta los
/// tramos con `contar` que se solapan con `ini..fin`. Los tramos llegan en orden y
/// sin solaparse. Devuelve `None` si no hay ninguno.
fn aplicar(
    actual: &str,
    ini: usize,
    fin: usize,
    tramos: impl Iterator<Item = (usize, usize, bool)>,
    marca: &str,
) -> Option<Pasada> {
    let mut nuevo = String::new();
    let mut ultimo = 0usize;
    let mut nuevo_ini: Option<usize> = None;
    let mut nuevo_fin: Option<usize> = None;
    let mut contados = 0usize;
    let mut hay = false;
    for (desde, hasta, contar) in tramos {
        if !hay {
            nuevo.reserve(actual.len());
            hay = true;
        }
        // El hueco anterior a este tramo. Un límite que cae en él (o justo en sus
        // bordes) se desplaza lo mismo que el hueco.
        let base = nuevo.len();
        nuevo.push_str(actual.get(ultimo..desde).unwrap_or_default());
        if nuevo_ini.is_none() && ultimo <= ini && ini <= desde {
            nuevo_ini = Some(base + (ini - ultimo));
        }
        if nuevo_fin.is_none() && ultimo <= fin && fin <= desde {
            nuevo_fin = Some(base + (fin - ultimo));
        }
        // Un límite que cae dentro del tramo: el comienzo de `texto` se queda al
        // principio de la marca y su final, tras ella, para que la marca entre.
        let inicio_marca = nuevo.len();
        nuevo.push_str(marca);
        if nuevo_ini.is_none() && desde < ini && ini < hasta {
            nuevo_ini = Some(inicio_marca);
        }
        if nuevo_fin.is_none() && desde < fin && fin < hasta {
            nuevo_fin = Some(nuevo.len());
        }
        if contar && desde < fin && hasta > ini {
            contados += 1;
        }
        ultimo = hasta;
    }
    if !hay {
        return None;
    }
    let base = nuevo.len();
    nuevo.push_str(actual.get(ultimo..).unwrap_or_default());
    let nuevo_ini = nuevo_ini.unwrap_or(base + ini.saturating_sub(ultimo));
    let nuevo_fin = nuevo_fin.unwrap_or(base + fin.saturating_sub(ultimo));
    Some(Pasada {
        texto: nuevo,
        ini: nuevo_ini,
        fin: nuevo_fin,
        contados,
    })
}

// ---------------------------------------------------------------------------
// Valores sensibles por su nombre: cabeceras, opciones y pares CLAVE=valor
// ---------------------------------------------------------------------------

/// Las clases de valores que se tapan por el nombre que los precede.
#[derive(Debug, Clone, Copy)]
enum ClaseDeValor {
    /// La credencial de una cabecera `Authorization`.
    Autorizacion,
    /// El valor de `--password`, `--passwd` o `--token` (o sus abreviaturas).
    Opcion,
    /// El valor de un par `CLAVE=valor` de nombre sensible.
    Par,
}

/// Las clases, en el orden en que se aplican: la cabecera y la opción antes que
/// los pares, que cortarían su valor en la primera coma (`--password=a,b`) o se
/// comerían la comilla de cierre (`-H 'Authorization: token=x'`).
const CLASES_DE_VALOR: [ClaseDeValor; 3] = [
    ClaseDeValor::Autorizacion,
    ClaseDeValor::Opcion,
    ClaseDeValor::Par,
];

/// Un valor encontrado tras un nombre sensible.
struct Valor<'a> {
    /// Lo que se sustituye por la marca (comillas incluidas en los pares y las
    /// opciones; sin el esquema en las cabeceras).
    tramo: (usize, usize),
    /// Lo que se juzga: el valor sin comillas ni esquema.
    contenido: &'a str,
    /// Desde dónde se sigue buscando.
    siguiente: usize,
}

/// Recorre los valores que hay que tapar de una clase, como tramos `(inicio,
/// fin, contar)` del texto. `contar` es falso cuando el valor ya lleva dentro una
/// marca de otra familia (ya se contó).
struct ValoresSensibles<'a> {
    texto: &'a str,
    desde: usize,
    clase: ClaseDeValor,
}

impl Iterator for ValoresSensibles<'_> {
    type Item = (usize, usize, bool);

    fn next(&mut self) -> Option<Self::Item> {
        while self.desde <= self.texto.len() {
            let patron = match self.clase {
                ClaseDeValor::Autorizacion => &*NOMBRES_AUTORIZACION,
                ClaseDeValor::Opcion => &*OPCIONES_SENSIBLES,
                ClaseDeValor::Par => &*NOMBRES_SENSIBLES,
            };
            let nombre = patron.find_at(self.texto, self.desde)?;
            let valor = match self.clase {
                ClaseDeValor::Autorizacion => {
                    medir_autorizacion(self.texto, nombre.start(), nombre.end())
                }
                ClaseDeValor::Opcion => medir_opcion(self.texto, nombre.start(), nombre.end()),
                ClaseDeValor::Par => {
                    medir_valor(self.texto, nombre.end()).map(|(fin, contenido)| Valor {
                        tramo: (nombre.end(), fin),
                        contenido,
                        siguiente: fin,
                    })
                }
            };
            let Some(valor) = valor else {
                // Sin valor (vacío o fin de línea): se sigue tras el separador.
                self.desde = nombre.end();
                continue;
            };
            // Siempre hacia delante: el nombre no es vacío y el valor va detrás.
            self.desde = valor.siguiente.max(nombre.end());
            let (inicio, fin) = valor.tramo;
            match juzgar_valor(valor.contenido) {
                Juicio::Dejar => continue,
                Juicio::Tapar => return Some((inicio, fin, true)),
                Juicio::TaparSinContar => return Some((inicio, fin, false)),
            }
        }
        None
    }
}

/// La comilla que precede a `posicion`, si la hay: la que abre la cabecera
/// (`-H 'Authorization: …'`, `"HTTP_AUTHORIZATION=…"`).
fn comilla_antes(texto: &str, posicion: usize) -> Option<u8> {
    let anterior = *texto.as_bytes().get(posicion.checked_sub(1)?)?;
    matches!(anterior, b'"' | b'\'').then_some(anterior)
}

/// La credencial de la cabecera cuyo nombre (con su separador) ocupa
/// `inicio..tras_nombre`. Ver [`tapar_con_contexto`].
fn medir_autorizacion(texto: &str, inicio: usize, tras_nombre: usize) -> Option<Valor<'_>> {
    let b = texto.as_bytes();
    // Si el nombre lleva su comilla de cierre (`"Authorization": …`), la que lo
    // precede era la suya, no una que abra la cabecera entera.
    let nombre_cerrado = b
        .get(inicio..tras_nombre)?
        .iter()
        .find(|c| !(c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-')))
        .is_some_and(|c| matches!(c, b'"' | b'\''));
    let primero = *b.get(tras_nombre)?;
    let (desde, hasta, siguiente) = if primero == b'"' || primero == b'\'' {
        // La credencial lleva sus comillas: lo de dentro (hasta la de cierre o,
        // sin ella, hasta el final de la línea).
        let (fin, contenido) = medir_valor(texto, tras_nombre)?;
        let desde = tras_nombre + 1;
        (desde, desde + contenido.len(), fin)
    } else {
        // Sin comillas propias: hasta la que abre la cabecera, si la hay, o hasta
        // el final de la línea.
        let cierre = if nombre_cerrado {
            None
        } else {
            comilla_antes(texto, inicio)
        };
        let p = fin_de_credencial(b, tras_nombre, cierre);
        if sin_credencial(b, tras_nombre, p) {
            // Nada en su línea: puede seguir en la de abajo.
            if let Some(valor) = credencial_en_la_linea_siguiente(texto, p, cierre) {
                return Some(valor);
            }
        }
        (tras_nombre, p, p)
    };
    // Los espacios del final no son parte de la credencial.
    let hasta = sin_espacios_al_final(b, desde, hasta);
    let desde = desde + largo_de_esquema(texto.get(desde..hasta)?);
    Some(Valor {
        tramo: (desde, hasta),
        contenido: texto.get(desde..hasta)?,
        siguiente,
    })
}

/// Dónde acaba una credencial sin comillas propias que empieza en `desde`: en
/// el final de la línea o en `cierre`, la comilla que abre la cabecera. Una
/// comilla doble escapada no cierra.
fn fin_de_credencial(b: &[u8], desde: usize, cierre: Option<u8>) -> usize {
    let mut p = desde;
    while let Some(&c) = b.get(p) {
        match c {
            b'\n' | b'\r' => break,
            b'\\'
                if cierre == Some(b'"') && !matches!(b.get(p + 1), None | Some(b'\n' | b'\r')) =>
            {
                p += 2;
            }
            c if Some(c) == cierre => break,
            _ => p += 1,
        }
    }
    p.min(b.len())
}

/// `hasta`, sin los espacios y tabuladores que lo preceden (sin pasar de
/// `desde`).
fn sin_espacios_al_final(b: &[u8], desde: usize, mut hasta: usize) -> usize {
    while hasta > desde && matches!(b.get(hasta - 1), Some(b' ' | b'\t')) {
        hasta -= 1;
    }
    hasta
}

/// ¿Solo hay espacios entre `desde` y `hasta`?
fn sin_credencial(b: &[u8], desde: usize, hasta: usize) -> bool {
    sin_espacios_al_final(b, desde, hasta) == desde
}

/// La credencial de una cabecera `Authorization` que se quedó sin nada en su
/// línea (acaba en `fin`, en su salto): una cabecera plegada, que sigue en la
/// línea siguiente con sangría, o un valor de YAML en la línea de abajo. Solo
/// cuenta si esa línea empieza, tras sus espacios, por un esquema de
/// [`ESQUEMAS_AUTORIZACION`] con algo detrás (`Bearer …`); el esquema queda a la
/// vista. Con cualquier otra cosa (`enabled: true`, otra cabecera, una línea en
/// blanco), nada: no se sabe que sea una credencial.
fn credencial_en_la_linea_siguiente(
    texto: &str,
    fin: usize,
    cierre: Option<u8>,
) -> Option<Valor<'_>> {
    let b = texto.as_bytes();
    // Un solo salto: `\n`, `\r\n` o `\r`.
    let mut p = fin;
    match b.get(p)? {
        b'\r' => {
            p += 1;
            if b.get(p) == Some(&b'\n') {
                p += 1;
            }
        }
        b'\n' => p += 1,
        _ => return None,
    }
    while matches!(b.get(p), Some(b' ' | b'\t')) {
        p += 1;
    }
    let fin_linea = fin_de_credencial(b, p, cierre);
    let hasta = sin_espacios_al_final(b, p, fin_linea);
    let esquema = largo_de_esquema(texto.get(p..hasta)?);
    let desde = p + esquema;
    if esquema == 0 || desde >= hasta {
        return None;
    }
    Some(Valor {
        tramo: (desde, hasta),
        contenido: texto.get(desde..hasta)?,
        siguiente: fin_linea,
    })
}

/// Cuántos bytes ocupan, al principio de la credencial, un esquema de
/// [`ESQUEMAS_AUTORIZACION`] y los espacios que lo siguen (0 si no empieza por
/// uno, o si lo que sigue al nombre del esquema no es un espacio ni el final).
fn largo_de_esquema(credencial: &str) -> usize {
    let b = credencial.as_bytes();
    for esquema in ESQUEMAS_AUTORIZACION {
        let Some(principio) = b.get(..esquema.len()) else {
            continue;
        };
        if !principio.eq_ignore_ascii_case(esquema.as_bytes()) {
            continue;
        }
        let resto = &b[esquema.len()..];
        let espacios = resto
            .iter()
            .take_while(|c| matches!(c, b' ' | b'\t'))
            .count();
        if espacios > 0 || resto.is_empty() {
            return esquema.len() + espacios;
        }
    }
    0
}

/// El valor de la opción cuyo nombre (con su separador) ocupa
/// `inicio..tras_nombre`. Ver [`tapar_con_contexto`].
fn medir_opcion(texto: &str, inicio: usize, tras_nombre: usize) -> Option<Valor<'_>> {
    let b = texto.as_bytes();
    // Lo que separa el nombre del valor: el primer byte tras `--` y las letras.
    let nombre = b.get(inicio + 2..tras_nombre)?;
    let separador = nombre.iter().find(|c| !c.is_ascii_alphabetic())?;
    let primero = *b.get(tras_nombre)?;
    if matches!(separador, b' ' | b'\t')
        && b.get(tras_nombre..)
            .is_some_and(|resto| resto.starts_with(b"--"))
    {
        // `--password --host x`: lo que sigue es otra opción, no un valor.
        return None;
    }
    if primero == b'"' || primero == b'\'' {
        let (fin, contenido) = medir_valor(texto, tras_nombre)?;
        return Some(Valor {
            tramo: (tras_nombre, fin),
            contenido,
            siguiente: fin,
        });
    }
    if let Some(fin) = tras_marca_de_valor(b, tras_nombre) {
        // Ya tapado: lo que sigue a la marca no es del valor.
        return Some(Valor {
            tramo: (tras_nombre, fin),
            contenido: texto.get(tras_nombre..fin)?,
            siguiente: fin,
        });
    }
    // Sin comillas: hasta el primer espacio en blanco, como en una línea de
    // órdenes (una coma o un punto y coma son parte del valor). En una cadena
    // JSON (`"--password=x",`), la comilla de cierre se va con el valor, como en
    // los pares de `docker inspect`. Una marca `⟦…⟧` cuenta como una sola cosa,
    // aunque lleve espacios.
    let mut p = tras_nombre;
    while let Some(&c) = b.get(p) {
        match c {
            b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c => break,
            0xe2 => p = fin_de_marca(b, p).unwrap_or(p + 1),
            _ => p += 1,
        }
    }
    if p == tras_nombre {
        return None;
    }
    Some(Valor {
        tramo: (tras_nombre, p),
        contenido: texto.get(tras_nombre..p)?,
        siguiente: p,
    })
}

/// Qué hacer con un valor.
enum Juicio {
    /// Vacío, ya tapado o sin significado secreto: se deja como está.
    Dejar,
    /// Se tapa y se cuenta.
    Tapar,
    /// Se tapa pero no se cuenta: lo que lleva dentro ya se contó.
    TaparSinContar,
}

fn juzgar_valor(contenido: &str) -> Juicio {
    let limpio = contenido.trim_matches(|c: char| c.is_ascii_whitespace());
    if limpio.is_empty() {
        return Juicio::Dejar;
    }
    if limpio.starts_with('⟦') && limpio.ends_with('⟧') && limpio.matches('⟦').count() == 1 {
        // Una sola marca y nada más: ya está tapado.
        return Juicio::Dejar;
    }
    if limpio.contains('⟦') {
        return Juicio::TaparSinContar;
    }
    if VALORES_SIN_SECRETO
        .iter()
        .any(|v| limpio.eq_ignore_ascii_case(v))
    {
        return Juicio::Dejar;
    }
    Juicio::Tapar
}

/// El valor que empieza en `desde`: dónde acaba (el valor entero, comillas
/// incluidas) y su contenido (sin comillas). `None` si no hay valor.
fn medir_valor(texto: &str, desde: usize) -> Option<(usize, &str)> {
    let b = texto.as_bytes();
    let primero = *b.get(desde)?;
    if primero == b'"' || primero == b'\'' {
        let mut p = desde + 1;
        let mut cierre = None;
        while let Some(&c) = b.get(p) {
            match c {
                b'\n' | b'\r' => break,
                // Una comilla doble escapada no cierra (salvo ante el final de línea).
                b'\\' if primero == b'"' && !matches!(b.get(p + 1), None | Some(b'\n' | b'\r')) => {
                    p += 2;
                }
                c if c == primero => {
                    cierre = Some(p);
                    break;
                }
                _ => p += 1,
            }
        }
        return match cierre {
            // Con cierre: el valor llega hasta él.
            Some(c) => Some((c + 1, texto.get(desde + 1..c)?)),
            // Sin cierre en la línea: hasta el final de la línea, para no dejar a
            // la vista el resto.
            None => {
                let fin = p.min(texto.len());
                Some((fin, texto.get(desde + 1..fin)?))
            }
        };
    }
    if let Some(fin) = tras_marca_de_valor(b, desde) {
        // Ya tapado: lo que sigue a la marca no es del valor.
        return Some((fin, texto.get(desde..fin)?));
    }
    // Sin comillas: hasta el primer espacio, coma, punto y coma o fin de línea. Una
    // marca `⟦…⟧` cuenta como una sola cosa, aunque lleve espacios.
    let mut p = desde;
    while let Some(&c) = b.get(p) {
        match c {
            b' ' | b'\t' | b'\n' | b'\r' | 0x0b | 0x0c | b',' | b';' => break,
            0xe2 => p = fin_de_marca(b, p).unwrap_or(p + 1),
            _ => p += 1,
        }
    }
    if p == desde {
        return None;
    }
    Some((p, texto.get(desde..p)?))
}

/// Si en `p` empieza [`MARCA_VALOR`], dónde acaba. Un valor sin comillas que ya
/// es esa marca (la dejan estas mismas reglas, también en lugar de un valor que
/// iba entre comillas) acaba justo tras ella: si no, tapar otra vez se comería
/// lo que la sigue (el `]` de `["--password", ⟦…⟧]`, la coma de una lista o el
/// `;siguiente` de `--token "abc";siguiente`), y el tapado dejaría de ser
/// idempotente. Solo esa marca: tras la de un token pegado al principio del
/// valor puede quedar un trozo del mismo secreto (`--token ⟦…⟧!resto`), y ese
/// valor se sigue tapando entero.
fn tras_marca_de_valor(b: &[u8], p: usize) -> Option<usize> {
    b.get(p..)?
        .starts_with(MARCA_VALOR.as_bytes())
        .then_some(p + MARCA_VALOR.len())
}

/// Si en `p` empieza una marca `⟦…⟧` de a lo sumo [`MAX_MARCA`] bytes, dónde acaba.
fn fin_de_marca(b: &[u8], p: usize) -> Option<usize> {
    // `⟦` es E2 9F A6 y `⟧` es E2 9F A7.
    if b.get(p..p + 3)? != [0xe2, 0x9f, 0xa6] {
        return None;
    }
    let ventana = b.get(p + 3..)?;
    let ventana = ventana.get(..MAX_MARCA.min(ventana.len()))?;
    let cierre = ventana.windows(3).position(|w| w == [0xe2, 0x9f, 0xa7])?;
    Some(p + 3 + cierre + 3)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::time::{Duration, Instant};

    /// Junta trozos: los secretos de prueba se arman por concatenación para que
    /// ni este repositorio ni un escáner de secretos vean uno de verdad.
    fn junta(partes: &[&str]) -> String {
        partes.concat()
    }

    /// `n` caracteres alfanuméricos claramente falsos.
    fn alfanum(n: usize) -> String {
        "aB3xZ9".repeat(n / 6 + 1).chars().take(n).collect()
    }

    /// `n` caracteres base64url (con `-` y `_`) claramente falsos.
    fn base64url(n: usize) -> String {
        "Qz_-9aB".repeat(n / 7 + 1).chars().take(n).collect()
    }

    /// `n` caracteres hexadecimales en minúscula.
    fn hex(n: usize) -> String {
        "0a1b2c3d4e5f6789"
            .repeat(n / 16 + 1)
            .chars()
            .take(n)
            .collect()
    }

    /// `n` mayúsculas o cifras.
    fn mayusculas(n: usize) -> String {
        "AB3XZ9QK".repeat(n / 8 + 1).chars().take(n).collect()
    }

    fn cabecera(tipo: &str) -> String {
        junta(&["-----BE", "GIN ", tipo, "PRIVATE KEY-----"])
    }

    fn pie(tipo: &str) -> String {
        junta(&["-----E", "ND ", tipo, "PRIVATE KEY-----"])
    }

    fn bloque(tipo: &str) -> String {
        format!(
            "{}\nAAAAB3NzaC1yc2EAAAADAQABAAABAQDfalsofalsofalso\nZmFsc29mYWxzb2ZhbHNvZmFsc29mYWxzbw==\n{}",
            cabecera(tipo),
            pie(tipo)
        )
    }

    fn tapa_uno(secreto: &str, marca: &str) {
        let entrada = format!("antes {secreto} despues");
        let r = tapar(&entrada);
        assert_eq!(r.tapados, 1, "debía taparse una vez: {entrada}");
        assert_eq!(r.texto, format!("antes {marca} despues"));
    }

    fn no_tapa(texto: &str) {
        let r = tapar(texto);
        assert_eq!(r.tapados, 0, "no debía taparse: {texto}");
        assert_eq!(r.texto, texto);
    }

    // ---------- un caso positivo por patrón ----------

    #[test]
    fn tapa_los_bloques_de_clave_privada_de_cada_tipo() {
        for tipo in ["RSA ", "EC ", "DSA ", "OPENSSH ", "ENCRYPTED ", ""] {
            let b = bloque(tipo);
            let entrada = format!("antes\n{b}\ndespues\n");
            let r = tapar(&entrada);
            assert_eq!(r.tapados, 1, "tipo {tipo:?}");
            assert_eq!(r.texto, format!("antes\n{MARCA_CLAVE_PRIVADA}\ndespues\n"));
            assert!(!r.texto.contains("AAAAB3Nza"));
        }
    }

    #[test]
    fn un_bloque_de_clave_sin_end_se_tapa_hasta_el_final() {
        let entrada = format!(
            "antes\n{}\nAAAAB3NzaC1yc2EAAAADAQABAAABAQDfalso\nmas lineas\ny mas",
            cabecera("OPENSSH ")
        );
        let r = tapar(&entrada);
        assert_eq!(r.tapados, 1);
        assert_eq!(r.texto, format!("antes\n{MARCA_CLAVE_PRIVADA}"));
    }

    #[test]
    fn dos_bloques_de_clave_son_dos_y_el_texto_entre_ellos_se_conserva() {
        let entrada = format!("{}\nentre medias\n{}\n", bloque("RSA "), bloque("EC "));
        let r = tapar(&entrada);
        assert_eq!(r.tapados, 2);
        assert_eq!(
            r.texto,
            format!("{MARCA_CLAVE_PRIVADA}\nentre medias\n{MARCA_CLAVE_PRIVADA}\n")
        );
    }

    #[test]
    fn un_token_dentro_de_un_bloque_de_clave_no_cuenta_dos_veces() {
        let token = junta(&["gh", "p_", &alfanum(40)]);
        let entrada = format!(
            "{}\n{token}\nAAAAB3Nza\n{}\n",
            cabecera("RSA "),
            pie("RSA ")
        );
        let r = tapar(&entrada);
        assert_eq!(r.tapados, 1);
        assert_eq!(r.texto, format!("{MARCA_CLAVE_PRIVADA}\n"));
    }

    #[test]
    fn tapa_el_bloque_de_clave_pgp() {
        let entrada = format!(
            "x\n{}\n\nlQVYBGfalsofalsofalso\n=abcd\n{}\ny",
            junta(&["-----BE", "GIN PGP PRIV", "ATE KEY BLOCK-----"]),
            junta(&["-----E", "ND PGP PRIV", "ATE KEY BLOCK-----"])
        );
        let r = tapar(&entrada);
        assert_eq!(r.tapados, 1);
        assert_eq!(r.texto, format!("x\n{MARCA_CLAVE_PGP}\ny"));
    }

    #[test]
    fn un_bloque_pgp_sin_end_se_tapa_hasta_el_final() {
        let entrada = format!(
            "x\n{}\nlQVYBGfalso",
            junta(&["-----BE", "GIN PGP PRIV", "ATE KEY BLOCK-----"])
        );
        let r = tapar(&entrada);
        assert_eq!(r.tapados, 1);
        assert_eq!(r.texto, format!("x\n{MARCA_CLAVE_PGP}"));
    }

    #[test]
    fn la_clave_publica_y_el_certificado_no_se_tapan() {
        let publica = junta(&[
            "-----BE",
            "GIN PUBLIC KEY-----\nMIIBIjANfalso\n-----E",
            "ND PUBLIC KEY-----",
        ]);
        no_tapa(&publica);
        let certificado = junta(&[
            "-----BE",
            "GIN CERTIFICATE-----\nMIIDfalso\n-----E",
            "ND CERTIFICATE-----",
        ]);
        no_tapa(&certificado);
        let pgp_publica = junta(&[
            "-----BE",
            "GIN PGP PUBLIC KEY BLOCK-----\nmQENfalso\n-----E",
            "ND PGP PUBLIC KEY BLOCK-----",
        ]);
        no_tapa(&pgp_publica);
    }

    #[test]
    fn tapa_los_tokens_de_github() {
        for prefijo in ["ghp_", "gho_", "ghu_", "ghs_", "ghr_"] {
            tapa_uno(
                &junta(&[&prefijo[..2], &prefijo[2..], &alfanum(36)]),
                MARCA_GITHUB,
            );
        }
        tapa_uno(&junta(&["gh", "p_", &alfanum(60)]), MARCA_GITHUB);
        tapa_uno(&junta(&["github", "_pat_", &alfanum(22)]), MARCA_GITHUB);
        tapa_uno(
            &junta(&["github", "_pat_", &alfanum(11), "_", &alfanum(59)]),
            MARCA_GITHUB,
        );
    }

    #[test]
    fn tapa_los_tokens_de_gitlab() {
        tapa_uno(&junta(&["gl", "pat-", &base64url(20)]), MARCA_GITLAB);
        tapa_uno(&junta(&["gl", "pat-", &base64url(26)]), MARCA_GITLAB);
    }

    #[test]
    fn tapa_los_tokens_de_slack() {
        for letra in ["a", "b", "p", "r", "s"] {
            tapa_uno(&junta(&["xo", "x", letra, "-", &alfanum(10)]), MARCA_SLACK);
        }
        tapa_uno(
            &junta(&["xo", "xb-", "1234567890-1234567890-", &alfanum(24)]),
            MARCA_SLACK,
        );
    }

    #[test]
    fn tapa_las_claves_de_aws() {
        tapa_uno(&junta(&["AK", "IA", &mayusculas(16)]), MARCA_AWS);
        tapa_uno(&junta(&["AS", "IA", &mayusculas(16)]), MARCA_AWS);
    }

    #[test]
    fn tapa_las_claves_de_stripe() {
        tapa_uno(&junta(&["sk", "_live_", &alfanum(16)]), MARCA_STRIPE);
        tapa_uno(&junta(&["rk", "_live_", &alfanum(30)]), MARCA_STRIPE);
    }

    #[test]
    fn tapa_las_claves_de_google() {
        tapa_uno(&junta(&["AI", "za", &base64url(35)]), MARCA_GOOGLE);
    }

    #[test]
    fn tapa_las_claves_de_anthropic() {
        tapa_uno(&junta(&["sk", "-ant-", &base64url(20)]), MARCA_ANTHROPIC);
        tapa_uno(
            &junta(&["sk", "-ant-", "api03-", &base64url(80)]),
            MARCA_ANTHROPIC,
        );
    }

    #[test]
    fn tapa_las_claves_de_openai() {
        tapa_uno(&junta(&["sk", "-proj-", &base64url(20)]), MARCA_OPENAI);
        tapa_uno(&junta(&["sk", "-proj-", &base64url(100)]), MARCA_OPENAI);
        tapa_uno(&junta(&["sk", "-", &alfanum(32)]), MARCA_OPENAI);
        tapa_uno(&junta(&["sk", "-", &alfanum(48)]), MARCA_OPENAI);
    }

    #[test]
    fn tapa_los_jwt() {
        let jwt = junta(&[
            "ey",
            "J",
            &alfanum(17),
            ".",
            &alfanum(30),
            ".",
            &base64url(43),
        ]);
        tapa_uno(&jwt, MARCA_JWT);
        // El primer trozo de un JWT real.
        let real = junta(&[
            "ey",
            "JhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9",
            ".",
            "ey",
            "JzdWIiOiIxMjM0NTY3ODkwIn0",
            ".",
            "firmafalsafirmafalsa",
        ]);
        tapa_uno(&real, MARCA_JWT);
    }

    #[test]
    fn tapa_la_clave_de_un_agente_de_magi() {
        tapa_uno(
            &junta(&["magi", "_ag_", &base64url(43)]),
            MARCA_CLAVE_AGENTE,
        );
    }

    // ---------- falsos positivos, por familia ----------

    #[test]
    fn no_tapa_palabras_parecidas_a_las_claves_de_openai_y_anthropic() {
        no_tapa("risk-assessment");
        no_tapa("el risk-assessment-framework-for-internal-operations quedó listo");
        no_tapa("sk-");
        no_tapa("sk-corto");
        no_tapa(&junta(&["sk", "-", &alfanum(31)]));
        no_tapa(&junta(&["sk", "-proj-", &base64url(19)]));
        no_tapa(&junta(&["sk", "-ant-", &base64url(19)]));
        no_tapa("task-force y disk-usage");
        // Un guion en medio corta la racha alfanumérica de `sk-`.
        no_tapa(&junta(&["sk", "-", &alfanum(20), "-", &alfanum(20)]));
    }

    #[test]
    fn no_tapa_palabras_parecidas_a_los_tokens_de_github() {
        no_tapa("ghost_");
        no_tapa("ghost_writer");
        no_tapa("gh_token");
        no_tapa("ghp");
        no_tapa("ghp_");
        no_tapa(&junta(&["gh", "p_", &alfanum(35)]));
        no_tapa(&junta(&["gh", "x_", &alfanum(40)]));
        no_tapa(&junta(&["github", "_pat_", &alfanum(21)]));
        no_tapa("github_pat_");
    }

    #[test]
    fn no_tapa_palabras_parecidas_a_los_tokens_de_gitlab_slack_y_stripe() {
        no_tapa(&junta(&["gl", "pat-", &base64url(19)]));
        no_tapa("glpat-");
        no_tapa(&junta(&["xo", "xb-", &alfanum(9)]));
        no_tapa(&junta(&["xo", "xz-", &alfanum(20)]));
        no_tapa("xoxb");
        no_tapa(&junta(&["sk", "_live_", &alfanum(15)]));
        no_tapa(&junta(&["sk", "_test_", &alfanum(30)]));
        no_tapa("sk_live_");
    }

    #[test]
    fn no_tapa_palabras_parecidas_a_las_claves_de_aws_y_google() {
        no_tapa("AKIA");
        no_tapa(&junta(&["AK", "IA", &mayusculas(15)]));
        no_tapa(&junta(&["AK", "IA", &mayusculas(16)]).to_lowercase());
        no_tapa(&junta(&["AK", "IB", &mayusculas(16)]));
        no_tapa("AKIAxxxxxxxxxxxxxxxx");
        no_tapa(&junta(&["AI", "za", &base64url(34)]));
        no_tapa("AIza");
        no_tapa("AIzaSyCorto");
    }

    #[test]
    fn no_tapa_palabras_parecidas_a_los_jwt_y_a_la_clave_de_agente() {
        no_tapa("eyJ");
        no_tapa(&junta(&["ey", "J", &alfanum(30)]));
        // Dos trozos, no tres.
        no_tapa(&junta(&["ey", "J", &alfanum(20), ".", &alfanum(30)]));
        // Trozos de menos de 10.
        no_tapa(&junta(&[
            "ey",
            "J",
            &alfanum(20),
            ".",
            &alfanum(9),
            ".",
            &alfanum(30),
        ]));
        no_tapa(&junta(&[
            "ey",
            "J",
            &alfanum(20),
            ".",
            &alfanum(30),
            ".",
            &alfanum(9),
        ]));
        no_tapa("eyJ.a.b");
        no_tapa("magi_ag_");
        no_tapa(&junta(&["magi", "_ag_", &base64url(42)]));
        no_tapa("magi_agente_uno");
    }

    #[test]
    fn no_tapa_el_texto_normal_de_logs_y_de_configuracion() {
        let log = "\
Dec  5 10:12:01 web-01 sshd[1234]: Accepted publickey for usuario from 192.0.2.10 port 51234 ssh2: ED25519 SHA256:abcdefghijklmnopqrstuvwxyz0123456789ABCDEFG
Dec  5 10:12:02 web-01 systemd[1]: Started Session 42 of User usuario.
2026-12-05T10:12:03Z INFO request_id=3f2a9c1e-7b4d-4e6f-9a1b-2c3d4e5f6a7b status=200 path=/api/v1/status duration_ms=12
2026-12-05T10:12:04Z WARN risk-assessment pending for task-force-ghost_writer";
        no_tapa(log);
        let nginx = "\
server {
    listen 80;
    server_name ejemplo.org www.ejemplo.org;
    root /var/www/ejemplo.org/html;
    location / { try_files $uri $uri/ =404; }
    location /api/ { proxy_pass http://127.0.0.1:8080; proxy_set_header Host $host; }
    ssl_certificate /etc/letsencrypt/live/ejemplo.org/fullchain.pem;
    ssl_certificate_key /etc/letsencrypt/live/ejemplo.org/privkey.pem;
}
";
        no_tapa(nginx);
        let sshd = "\
PermitRootLogin no
PasswordAuthentication no
PermitEmptyPasswords no
PubkeyAuthentication yes
KbdInteractiveAuthentication no
Dec  5 10:12:05 web-01 sshd[1234]: Failed password for usuario from 192.0.2.10 port 51234 ssh2
Dec  5 10:12:06 web-01 sudo: pam_unix(sudo:auth): authentication failure; token refreshed
[Service]
Environment=LANG=C
ExecStart=/usr/bin/web --port 8080
";
        no_tapa(sshd);
        no_tapa("");
        no_tapa("   \n\t  ");
        no_tapa("texto con acentos, eñes y emojis 🙂 ⟦tal cual⟧");
    }

    // ---------- límite por delante (falsos positivos que se comían contexto) ----------

    #[test]
    fn un_sk_dentro_de_una_palabra_no_es_una_clave_de_openai() {
        // El caso que se comía el nombre de un pod: `task-` lleva un `sk-`.
        let hex = "3f2a9c1e7b4d4e6f9a1b2c3d4e5f6a7b";
        for palabra in ["task-", "disk-", "mask-", "desk-", "risk-", "frisk-"] {
            no_tapa(&format!("pod/{palabra}{hex}"));
        }
        no_tapa(&format!("pod/task-{hex} y disk-{hex}"));
        // Lo mismo con los de guion bajo de Stripe y las demás familias cortas.
        for palabra in ["task_live_", "risk_live_", "work_live_", "disk_live_"] {
            no_tapa(&format!("{palabra}{}", alfanum(24)));
        }
        no_tapa(&junta(&["pn", "pm_", &alfanum(36)]));
        no_tapa(&junta(&["shel", "f_", &alfanum(10)]));
        no_tapa(&junta(&["x", "hf_", &alfanum(34)]));
    }

    #[test]
    fn el_limite_por_delante_acepta_lo_que_no_es_una_letra_una_cifra_ni_guion_bajo() {
        let clave = junta(&["sk", "-", &alfanum(32)]);
        for (antes, despues) in [
            ("", ""),
            (" ", ""),
            ("\n", "\n"),
            ("=", ""),
            ("OPENAI_API_KEY=", ""),
            ("\"", "\""),
            ("'", "'"),
            ("(", ")"),
            ("Bearer ", ";"),
            ("x-", ""),
            ("/", ""),
            (":", ""),
            // Una letra fuera del ASCII no cuenta como letra del prefijo.
            ("ñ", ""),
        ] {
            let r = tapar(&format!("{antes}{clave}{despues}"));
            assert_eq!(r.tapados, 1, "{antes:?} {despues:?}");
            // El carácter de delante se conserva tal cual.
            assert_eq!(
                r.texto,
                format!("{antes}{MARCA_OPENAI}{despues}"),
                "{antes:?} {despues:?}"
            );
        }
        for antes in ["a", "Z", "7", "_"] {
            no_tapa(&format!("{antes}{clave}"));
        }
    }

    #[test]
    fn el_limite_por_delante_lo_ve_a_traves_del_contexto() {
        let clave = junta(&["sk", "-", &alfanum(32)]);
        // El tramo empieza en `sk-`: lo de antes decide si es una clave o `task-…`.
        let r = tapar_con_contexto("pod/ta", &clave, "");
        assert_eq!((r.texto.as_str(), r.tapados), (clave.as_str(), 0));
        let r = tapar_con_contexto("pod/ ", &clave, "");
        assert_eq!((r.texto.as_str(), r.tapados), (MARCA_OPENAI, 1));
    }

    #[test]
    fn los_prefijos_largos_y_unicos_se_taparon_siempre_pegados_a_otro_texto() {
        // Sin límite por delante: un secreto pegado a otra cosa no se queda a la vista.
        let casos = [
            (junta(&["gh", "p_", &alfanum(40)]), MARCA_GITHUB),
            (junta(&["github", "_pat_", &alfanum(30)]), MARCA_GITHUB),
            (junta(&["gl", "pat-", &base64url(25)]), MARCA_GITLAB),
            (junta(&["xo", "xb-", &alfanum(20)]), MARCA_SLACK),
            (junta(&["AK", "IA", &mayusculas(16)]), MARCA_AWS),
            (junta(&["AI", "za", &base64url(35)]), MARCA_GOOGLE),
            (junta(&["sk", "-ant-", &base64url(30)]), MARCA_ANTHROPIC),
            (junta(&["magi", "_ag_", &base64url(43)]), MARCA_CLAVE_AGENTE),
            (junta(&["AGE-SEC", "RET-KEY-1", &mayusculas(58)]), MARCA_AGE),
        ];
        for (secreto, marca) in casos {
            for antes in ["x", "_", "7", "id"] {
                let r = tapar(&format!("{antes}{secreto}"));
                assert_eq!(r.texto, format!("{antes}{marca}"), "{antes}{secreto}");
            }
        }
    }

    #[test]
    fn la_region_de_aws_pegada_a_asia_es_un_falso_positivo_conocido() {
        // Rebuscado: `ASIA` y 16 mayúsculas seguidas. Se acepta antes que dejar un
        // secreto pegado a otro texto a la vista (ver la documentación del módulo).
        let r = tapar("REGION=ASIAPACIFICREGIONHEAD");
        assert_eq!(r.tapados, 1);
        assert_eq!(r.texto, format!("REGION={MARCA_AWS}"));
    }

    // ---------- familias nuevas: positivo, falso positivo y límite ----------

    #[test]
    fn tapa_los_tokens_de_npm() {
        tapa_uno(&junta(&["np", "m_", &alfanum(36)]), MARCA_NPM);
        // La racha entera, aunque pase de 36.
        tapa_uno(&junta(&["np", "m_", &alfanum(60)]), MARCA_NPM);
        // Límites: 35 no, y un guion corta la racha.
        no_tapa(&junta(&["np", "m_", &alfanum(35)]));
        no_tapa(&junta(&["np", "m_", &alfanum(20), "-", &alfanum(20)]));
        no_tapa("npm_");
        no_tapa("npm_config_registry");
    }

    #[test]
    fn tapa_los_tokens_de_pypi() {
        tapa_uno(&junta(&["py", "pi-AgEI", &base64url(50)]), MARCA_PYPI);
        tapa_uno(&junta(&["py", "pi-AgEI", &base64url(180)]), MARCA_PYPI);
        no_tapa(&junta(&["py", "pi-AgEI", &base64url(49)]));
        // Otro `pypi-` cualquiera no es un token.
        no_tapa(&junta(&["py", "pi-AgEX", &base64url(60)]));
        no_tapa("pypi-simple-index-url-de-pruebas");
    }

    #[test]
    fn tapa_los_tokens_de_hugging_face() {
        tapa_uno(&junta(&["h", "f_", &alfanum(34)]), MARCA_HUGGING_FACE);
        tapa_uno(&junta(&["h", "f_", &alfanum(50)]), MARCA_HUGGING_FACE);
        no_tapa(&junta(&["h", "f_", &alfanum(33)]));
        no_tapa("hf_");
        no_tapa("hf_transfer");
    }

    #[test]
    fn tapa_los_tokens_de_digitalocean() {
        for prefijo in ["dop_v1_", "doo_v1_", "dor_v1_"] {
            tapa_uno(
                &junta(&[&prefijo[..2], &prefijo[2..], &hex(64)]),
                MARCA_DIGITALOCEAN,
            );
        }
        no_tapa(&junta(&["do", "p_v1_", &hex(63)]));
        // Un carácter que no es hexadecimal corta la racha.
        no_tapa(&junta(&["do", "p_v1_", &hex(40), "g", &hex(40)]));
        no_tapa(&junta(&["do", "x_v1_", &hex(64)]));
        no_tapa("dop_v1_");
    }

    #[test]
    fn tapa_los_tokens_de_aplicacion_de_slack() {
        let cuerpo = junta(&["A0123456789-0123456789012-", &alfanum(30)]);
        tapa_uno(&junta(&["xa", "pp-1-", &cuerpo]), MARCA_SLACK_APP);
        tapa_uno(&junta(&["xa", "pp-1-", &alfanum(20)]), MARCA_SLACK_APP);
        no_tapa(&junta(&["xa", "pp-1-", &alfanum(19)]));
        no_tapa(&junta(&["xa", "pp-2-", &alfanum(30)]));
        no_tapa("xapp-1-");
    }

    #[test]
    fn tapa_las_claves_ampliadas_de_openai_y_de_openrouter() {
        tapa_uno(&junta(&["sk", "-svcacct-", &base64url(20)]), MARCA_OPENAI);
        tapa_uno(&junta(&["sk", "-svcacct-", &base64url(120)]), MARCA_OPENAI);
        tapa_uno(&junta(&["sk", "-admin-", &base64url(20)]), MARCA_OPENAI);
        no_tapa(&junta(&["sk", "-svcacct-", &base64url(19)]));
        no_tapa(&junta(&["sk", "-admin-", &base64url(19)]));
        // OpenRouter: `sk-or-v1-` y 64 hexadecimales, o `sk-or-` y 20 o más.
        tapa_uno(&junta(&["sk", "-or-v1-", &hex(64)]), MARCA_OPENROUTER);
        tapa_uno(&junta(&["sk", "-or-", &base64url(20)]), MARCA_OPENROUTER);
        no_tapa(&junta(&["sk", "-or-", &base64url(19)]));
        no_tapa(&junta(&["sk", "-or-v1-", &hex(10)]));
        no_tapa("sk-or-");
    }

    #[test]
    fn tapa_las_claves_privadas_de_age() {
        tapa_uno(
            &junta(&["AGE-SEC", "RET-KEY-1", &mayusculas(58)]),
            MARCA_AGE,
        );
        tapa_uno(
            &junta(&["AGE-SEC", "RET-KEY-1", &mayusculas(70)]),
            MARCA_AGE,
        );
        no_tapa(&junta(&["AGE-SEC", "RET-KEY-1", &mayusculas(57)]));
        no_tapa(&junta(&["AGE-SEC", "RET-KEY-1", &mayusculas(58)]).to_lowercase());
        // La clave pública de age no es secreta.
        no_tapa(&junta(&["age1", &alfanum(58).to_lowercase()]));
        no_tapa("AGE-SECRET-KEY-1");
    }

    fn ppk(cierre: &str) -> String {
        format!(
            "PuTTY-User-Key-File-3: ssh-ed25519\nEncryption: none\nComment: usuario@ejemplo.org\nPublic-Lines: 2\nAAAAC3NzaC1lZDI1NTE5AAAAIFalsofalsofalso\nZmFsc29mYWxzb2ZhbHNvZmFsc29mYWxzbw==\nPrivate-Lines: 1\nAAAAIQCfalsofalsofalsofalsofalsofalsofalso\n{cierre}"
        )
    }

    #[test]
    fn tapa_el_bloque_putty_hasta_la_linea_private_mac() {
        let entrada = format!("antes\n{}\ndespues\n", ppk("Private-MAC: 0123abcd4567ef89"));
        let r = tapar(&entrada);
        assert_eq!(r.tapados, 1);
        assert_eq!(r.texto, format!("antes\n{MARCA_CLAVE_PUTTY}\ndespues\n"));
        assert!(!r.texto.contains("AAAAC3Nza"));
        // Con CRLF (un `.ppk` de Windows): la línea acaba antes del `\r`.
        let crlf = format!(
            "{}\r\nfin",
            ppk("Private-MAC: 0123abcd").replace('\n', "\r\n")
        );
        let r = tapar(&crlf);
        assert_eq!(r.tapados, 1);
        assert_eq!(r.texto, format!("{MARCA_CLAVE_PUTTY}\r\nfin"));
    }

    #[test]
    fn un_bloque_putty_sin_private_mac_se_tapa_hasta_el_final() {
        let entrada = format!("antes\n{}", ppk("Private-Lines: 2\nmas lineas"));
        let r = tapar(&entrada);
        assert_eq!(r.tapados, 1);
        assert_eq!(r.texto, format!("antes\n{MARCA_CLAVE_PUTTY}"));
        // La línea `Private-MAC:` al final, sin salto.
        let r = tapar(&ppk("Private-MAC: 00"));
        assert_eq!(r.texto, MARCA_CLAVE_PUTTY);
        // Sin la cabecera completa no es un bloque.
        no_tapa("PuTTY-User-Key-File sin guion final y sin version");
        no_tapa("el cliente PuTTY lee su fichero de claves");
    }

    #[test]
    fn tapa_los_jwt_sin_firma() {
        let cabecera = junta(&["ey", "J", &alfanum(17)]);
        let sin_firma = format!("{cabecera}.{}.", alfanum(30));
        tapa_uno(&sin_firma, MARCA_JWT_SIN_FIRMA);
        // Pegado a un final de frase o de línea.
        let r = tapar(&format!("token {sin_firma}\nfin"));
        assert_eq!(r.texto, format!("token {MARCA_JWT_SIN_FIRMA}\nfin"));
        let r = tapar(&sin_firma);
        assert_eq!(r.texto, MARCA_JWT_SIN_FIRMA);
        // Con firma sigue siendo un JWT, entero.
        let con_firma = format!("{sin_firma}{}", base64url(43));
        tapa_uno(&con_firma, MARCA_JWT);
        // Límites: si detrás hay letras, es un JWT con una firma demasiado corta, no un
        // JWT sin firma; y un payload de menos de 10 no cuenta.
        no_tapa(&format!("{sin_firma}{}", alfanum(9)));
        no_tapa(&format!("{cabecera}.{}.", alfanum(9)));
        no_tapa("eyJ.a.");
    }

    #[test]
    fn tapa_los_jwe_de_cinco_trozos() {
        let cabecera = junta(&["ey", "J", &alfanum(30)]);
        let jwe = format!(
            "{cabecera}.{}.{}.{}.{}",
            base64url(40),
            base64url(16),
            base64url(60),
            base64url(22)
        );
        tapa_uno(&jwe, MARCA_JWE);
        // El segundo trozo (la clave cifrada) va vacío con `alg: dir`.
        let dir = format!(
            "{cabecera}..{}.{}.{}",
            base64url(16),
            base64url(60),
            base64url(22)
        );
        tapa_uno(&dir, MARCA_JWE);
        // Un solo secreto: una marca, no una de JWE y otra de JWT.
        assert_eq!(tapar(&jwe).tapados, 1);
        // Cuatro trozos no son un JWE.
        no_tapa(&format!(
            "{cabecera}.{}.{}.{}",
            alfanum(5),
            alfanum(5),
            alfanum(5)
        ));
        // Y uno con trozos de menos de 10 tampoco.
        no_tapa(&format!(
            "{cabecera}.{}.{}.{}.{}",
            alfanum(5),
            alfanum(5),
            alfanum(5),
            alfanum(5)
        ));
    }

    // ---------- valores de pares CLAVE=valor ----------

    /// El texto con el valor tapado, como lo deja `tapar` en un par sensible.
    fn con_valor_tapado(antes: &str, despues: &str) -> String {
        format!("{antes}{MARCA_VALOR}{despues}")
    }

    #[test]
    fn tapa_solo_el_valor_y_conserva_el_nombre_y_el_separador() {
        let r = tapar("DB_PASSWORD=hunter2");
        assert_eq!(r.tapados, 1);
        assert_eq!(r.texto, "DB_PASSWORD=⟦tapado: valor sensible⟧");
        for (entrada, antes) in [
            ("db_password=hunter2", "db_password="),
            ("DB_PASSWORD = hunter2", "DB_PASSWORD = "),
            ("DB_PASSWORD: hunter2", "DB_PASSWORD: "),
            ("DB_PASSWORD :hunter2", "DB_PASSWORD :"),
            ("password\t=\thunter2", "password\t=\t"),
            ("export DB_PASSWORD=hunter2", "export DB_PASSWORD="),
            ("  password: hunter2", "  password: "),
            ("Password=hunter2", "Password="),
        ] {
            let r = tapar(entrada);
            assert_eq!(r.tapados, 1, "{entrada:?}");
            assert_eq!(r.texto, con_valor_tapado(antes, ""), "{entrada:?}");
        }
    }

    #[test]
    fn cada_palabra_sensible_del_nombre_se_reconoce_y_en_cualquier_posicion() {
        for nombre in [
            "PASSWORD",
            "PASSWD",
            "SECRET",
            "TOKEN",
            "API_KEY",
            "APIKEY",
            "API-KEY",
            "PRIVATE_KEY",
            "PRIVATE-KEY",
            "ACCESS_KEY",
            "CREDENTIAL",
            // Rodeadas de letras, cifras, `_`, `.` y `-`.
            "MY_API_KEY_ID",
            "db.password.main",
            "x-api-key",
            "AWS_SECRET_ACCESS_KEY",
            "clientSecret",
            "githubToken2",
            "DB_PASSWORD_FILE_V2",
            "Credentials",
            "PRIVATE_KEY_PATH",
        ] {
            for variante in [nombre.to_owned(), nombre.to_lowercase()] {
                let r = tapar(&format!("{variante}=valor-secreto-1"));
                assert_eq!(r.tapados, 1, "{variante}");
                assert_eq!(r.texto, format!("{variante}={MARCA_VALOR}"), "{variante}");
            }
        }
    }

    #[test]
    fn un_nombre_sin_palabra_sensible_no_se_toca() {
        for texto in [
            "DB_USER=usuario",
            "HOST: web-01",
            "PATH=/usr/local/bin:/usr/bin",
            "SSH_AUTH_SOCK=/run/user/1000/ssh-agent.sock",
            "LANG=es_ES.UTF-8",
            "user:pass@host",
            "tokens in the bucket",
            "passwords are hashed",
            "Failed password for usuario from 192.0.2.10 port 22 ssh2",
        ] {
            no_tapa(texto);
        }
    }

    #[test]
    fn los_valores_entre_comillas_se_tapan_enteros_hasta_la_comilla_de_cierre() {
        for (entrada, esperado) in [
            (
                r#"DB_PASSWORD="hunter 2 con espacios" resto"#,
                con_valor_tapado("DB_PASSWORD=", " resto"),
            ),
            (
                "DB_PASSWORD='hunter 2' resto",
                con_valor_tapado("DB_PASSWORD=", " resto"),
            ),
            // YAML y JSON.
            (r#"password: "hunter2""#, con_valor_tapado("password: ", "")),
            (
                r#"{"password":"hunter2","usuario":"usuario"}"#,
                format!(r#"{{"password":{MARCA_VALOR},"usuario":"usuario"}}"#),
            ),
            (
                r#"{"api_key": "abc,def;ghi", "ok": true}"#,
                format!(r#"{{"api_key": {MARCA_VALOR}, "ok": true}}"#),
            ),
            // Una comilla escapada no cierra.
            (
                r#"TOKEN="ab\"cd" resto"#,
                con_valor_tapado("TOKEN=", " resto"),
            ),
            // La otra clase de comilla dentro no cierra.
            (
                r#"TOKEN="it's" resto"#,
                con_valor_tapado("TOKEN=", " resto"),
            ),
            (
                r#"TOKEN='say "hi"' resto"#,
                con_valor_tapado("TOKEN=", " resto"),
            ),
        ] {
            let r = tapar(entrada);
            assert_eq!(r.tapados, 1, "{entrada:?}");
            assert_eq!(r.texto, esperado, "{entrada:?}");
        }
    }

    #[test]
    fn una_comilla_sin_cierre_tapa_hasta_el_final_de_la_linea() {
        let r = tapar("TOKEN=\"sin cierre y con espacios\nlinea siguiente\n");
        assert_eq!(r.tapados, 1);
        assert_eq!(r.texto, con_valor_tapado("TOKEN=", "\nlinea siguiente\n"));
        // Con CRLF, el `\r` no entra en el valor.
        let r = tapar("TOKEN='abc def\r\nsiguiente");
        assert_eq!(r.texto, con_valor_tapado("TOKEN=", "\r\nsiguiente"));
        // Una comilla sola al final de la línea no es un valor.
        no_tapa("TOKEN=\"\nsiguiente");
        no_tapa("TOKEN='");
    }

    #[test]
    fn el_valor_sin_comillas_acaba_en_espacio_coma_punto_y_coma_o_fin_de_linea() {
        for (entrada, resto) in [
            ("DB_PASSWORD=hunter2 resto", " resto"),
            ("DB_PASSWORD=hunter2\tresto", "\tresto"),
            ("DB_PASSWORD=hunter2,resto", ",resto"),
            ("DB_PASSWORD=hunter2;resto", ";resto"),
            ("DB_PASSWORD=hunter2\nresto", "\nresto"),
            ("DB_PASSWORD=hunter2\r\nresto", "\r\nresto"),
            ("DB_PASSWORD=hunter2", ""),
        ] {
            let r = tapar(entrada);
            assert_eq!(r.tapados, 1, "{entrada:?}");
            assert_eq!(
                r.texto,
                con_valor_tapado("DB_PASSWORD=", resto),
                "{entrada:?}"
            );
        }
        // Un valor con `=`, `:`, `/` o comillas en medio es un solo valor.
        for valor in [
            "abc=def",
            "a:b:c",
            "https://ejemplo.org/x?t=1",
            "pa\"ss",
            "ñandú🙂",
        ] {
            let r = tapar(&format!("PASSWORD={valor} fin"));
            assert_eq!(r.texto, con_valor_tapado("PASSWORD=", " fin"), "{valor}");
        }
    }

    #[test]
    fn cubre_el_entorno_de_docker_inspect_y_de_systemd() {
        // `docker inspect`: el valor llega hasta la coma, así que se lleva la comilla de cierre.
        let docker = r#"        "Env": [
            "PATH=/usr/local/bin",
            "DB_PASSWORD=hunter2",
            "API_KEY=abc123",
            "LANG=C"
        ],"#;
        let r = tapar(docker);
        assert_eq!(r.tapados, 2);
        assert!(!r.texto.contains("hunter2") && !r.texto.contains("abc123"));
        assert!(r.texto.contains("\"PATH=/usr/local/bin\","));
        assert!(r.texto.contains(&format!("\"DB_PASSWORD={MARCA_VALOR},")));
        assert!(r.texto.contains("\"LANG=C\""));
        // `systemctl show`/`cat`: varios pares en una línea.
        let r = tapar("Environment=A=1 DB_PASSWORD=x API_KEY=y B=2");
        assert_eq!(r.tapados, 2);
        assert_eq!(
            r.texto,
            format!("Environment=A=1 DB_PASSWORD={MARCA_VALOR} API_KEY={MARCA_VALOR} B=2")
        );
        let r = tapar("Environment=\"DB_PASSWORD=x\" \"TOKEN=y\"");
        assert!(!r.texto.contains("=x") && !r.texto.contains("=y"));
        // INI y YAML.
        let ini = "[db]\nuser = usuario\npassword = hunter2\nsecret_key: abc\n";
        let r = tapar(ini);
        assert_eq!(r.tapados, 2);
        assert_eq!(
            r.texto,
            format!("[db]\nuser = usuario\npassword = {MARCA_VALOR}\nsecret_key: {MARCA_VALOR}\n")
        );
    }

    #[test]
    fn no_tapa_valores_vacios_ni_ya_tapados_ni_booleanos() {
        for texto in [
            "PASSWORD=",
            "PASSWORD= ",
            "PASSWORD=\nsiguiente",
            "PASSWORD:",
            "PASSWORD: \n",
            "PASSWORD=\"\"",
            "PASSWORD=''",
            "PASSWORD=,otro",
            "PASSWORD=;",
            "password:",
            "TOKEN=⟦tapado: token de GitHub⟧",
            "TOKEN=\"⟦tapado: token de GitHub⟧\"",
            "PASSWORD=⟦tapado: valor sensible⟧",
            "PASSWORD = ⟦tapado: valor sensible⟧ fin",
        ] {
            no_tapa(texto);
        }
        for valor in [
            "yes", "no", "true", "false", "on", "off", "none", "null", "0", "1", "enabled",
            "disabled", "required", "optional", "YES", "No", "True", "FALSE", "NULL", "None",
            "Enabled",
        ] {
            no_tapa(&format!("PASSWORD={valor}"));
            no_tapa(&format!("secret: {valor}\n"));
            no_tapa(&format!("TOKEN=\"{valor}\" resto"));
            no_tapa(&format!("TOKEN='{valor}'"));
            no_tapa(&format!("{{\"api_key\": {valor}, \"x\": 1}}"));
        }
        // Pero un valor que solo empieza como un booleano sí se tapa.
        for valor in ["no1", "yesterday", "true!", "10", "00", "nulls"] {
            let r = tapar(&format!("PASSWORD={valor}"));
            assert_eq!(r.tapados, 1, "{valor}");
        }
    }

    #[test]
    fn los_falsos_positivos_aceptados_por_el_desarrollador_se_documentan_aqui() {
        // Se tapa: el nombre contiene `TOKEN` y el valor no es un booleano.
        let r = tapar("TOKEN_FILE=/etc/x");
        assert_eq!(r.tapados, 1);
        assert_eq!(r.texto, con_valor_tapado("TOKEN_FILE=", ""));
        // No se toca: sin `=` ni `:` no es un par.
        no_tapa("PasswordAuthentication no");
        no_tapa("PasswordAuthentication yes");
        // No se tapa: es un booleano.
        no_tapa("PasswordAuthentication=no");
        no_tapa("PasswordAuthentication: yes");
        // Se tapa: el valor no lo es (pasa también con un `secret_name` de Kubernetes).
        let r = tapar("secret_name: db-credentials");
        assert_eq!(r.texto, con_valor_tapado("secret_name: ", ""));
    }

    #[test]
    fn un_valor_con_una_marca_dentro_se_tapa_entero_sin_contarlo_otra_vez() {
        // Un token pegado a otro texto: el token ya se contó, el valor entero se tapa.
        let token = junta(&["gh", "p_", &alfanum(40)]);
        let r = tapar(&format!("PASSWORD=pre_{token} fin"));
        assert_eq!(r.tapados, 1);
        assert_eq!(r.texto, con_valor_tapado("PASSWORD=", " fin"));
        // Sin nada pegado: ya es una marca y se deja.
        let r = tapar(&format!("PASSWORD={token} fin"));
        assert_eq!(r.tapados, 1);
        assert_eq!(r.texto, format!("PASSWORD={MARCA_GITHUB} fin"));
        // Entre comillas.
        let r = tapar(&format!("TOKEN=\"{token}\""));
        assert_eq!(r.tapados, 1);
        assert_eq!(r.texto, format!("TOKEN=\"{MARCA_GITHUB}\""));
        // Una clave en un par: el bloque va primero y el valor ya no existe.
        let r = tapar(&format!("PRIVATE_KEY={}", bloque("RSA ")));
        assert_eq!(r.tapados, 1);
        assert_eq!(r.texto, format!("PRIVATE_KEY={MARCA_CLAVE_PRIVADA}"));
    }

    #[test]
    fn el_tapado_de_valores_es_idempotente() {
        let entrada = "DB_PASSWORD=hunter2\n{\"api_key\": \"abc\", \"ok\": true}\nTOKEN='x y'\nsecret: \nPASSWORD=no\nEnvironment=A=1 CREDENTIAL=zz\nTOKEN=\"sin cierre\n";
        let primera = tapar(entrada);
        assert_eq!(primera.tapados, 5);
        let segunda = tapar(&primera.texto);
        assert_eq!(segunda.tapados, 0);
        assert_eq!(segunda.texto, primera.texto);
    }

    #[test]
    fn muchos_pares_en_un_texto_grande_se_cuentan_todos() {
        let entrada = "DB_PASSWORD=hunter2 otra=cosa\n".repeat(20_000);
        let r = tapar(&entrada);
        assert_eq!(r.tapados, 20_000);
        assert!(!r.texto.contains("hunter2"));
        assert_eq!(r.texto.matches(MARCA_VALOR).count(), 20_000);
    }

    // ---------- cabeceras Authorization y opciones de línea de órdenes (D504) ----------

    /// Cada entrada se tapa una vez y queda como se espera.
    fn tapa_una_vez(casos: &[(&str, String)]) {
        for (entrada, esperado) in casos {
            let r = tapar(entrada);
            assert_eq!(r.texto, *esperado, "{entrada:?}");
            assert_eq!(r.tapados, 1, "{entrada:?}");
        }
    }

    #[test]
    fn tapa_la_credencial_de_las_cabeceras_authorization_y_deja_el_esquema() {
        tapa_una_vez(&[
            (
                "Authorization: Bearer abc.def-123",
                con_valor_tapado("Authorization: Bearer ", ""),
            ),
            (
                "authorization: basic dXNlcjpjbGF2ZQ==",
                con_valor_tapado("authorization: basic ", ""),
            ),
            (
                "AUTHORIZATION:Bearer abc",
                con_valor_tapado("AUTHORIZATION:Bearer ", ""),
            ),
            (
                "Authorization: Bearer    abc",
                con_valor_tapado("Authorization: Bearer    ", ""),
            ),
            (
                "Authorization: Token abc123",
                con_valor_tapado("Authorization: Token ", ""),
            ),
            // Sin esquema, o con uno que no es de la lista: todo.
            (
                "Authorization: abc123secreto",
                con_valor_tapado("Authorization: ", ""),
            ),
            (
                "Authorization: Raro abc123",
                con_valor_tapado("Authorization: ", ""),
            ),
            (
                "Authorization: Bearerabc123",
                con_valor_tapado("Authorization: ", ""),
            ),
            // Esquemas con espacios y comas: hasta el final de la línea.
            (
                r#"Authorization: Digest username="usuario", realm="x", nonce="n0", response="r1""#,
                con_valor_tapado("Authorization: Digest ", ""),
            ),
            (
                "Authorization: AWS4-HMAC-SHA256 Credential=AKIDEJEMPLO/20261218/eu/s3/aws4_request, SignedHeaders=host, Signature=0a1b2c",
                con_valor_tapado("Authorization: AWS4-HMAC-SHA256 ", ""),
            ),
            // Las demás formas del nombre.
            (
                "Proxy-Authorization: Basic abc",
                con_valor_tapado("Proxy-Authorization: Basic ", ""),
            ),
            (
                "HTTP_AUTHORIZATION=Bearer abc",
                con_valor_tapado("HTTP_AUTHORIZATION=Bearer ", ""),
            ),
            (
                "Authorization = Bearer abc",
                con_valor_tapado("Authorization = Bearer ", ""),
            ),
            // `curl -v`: hasta el final de la línea, sin el `\r`.
            (
                "> Authorization: Bearer abc\r\n< HTTP/1.1 200 OK\r\n",
                con_valor_tapado("> Authorization: Bearer ", "\r\n< HTTP/1.1 200 OK\r\n"),
            ),
            // Los espacios del final no son la credencial.
            (
                "Authorization: Bearer abc   \nsiguiente",
                con_valor_tapado("Authorization: Bearer ", "   \nsiguiente"),
            ),
        ]);
    }

    #[test]
    fn la_credencial_llega_hasta_la_comilla_de_la_cabecera_o_el_final_de_la_linea() {
        tapa_una_vez(&[
            (
                "curl -H 'Authorization: Bearer abc' https://ejemplo.org/api",
                con_valor_tapado("curl -H 'Authorization: Bearer ", "' https://ejemplo.org/api"),
            ),
            (
                r#"curl -H "Authorization: Bearer abc" https://ejemplo.org/api"#,
                con_valor_tapado(
                    r#"curl -H "Authorization: Bearer "#,
                    r#"" https://ejemplo.org/api"#,
                ),
            ),
            // Una comilla doble escapada no cierra la cabecera.
            (
                r#"curl -H "Authorization: Digest response=\"abc\"" https://ejemplo.org"#,
                con_valor_tapado(
                    r#"curl -H "Authorization: Digest "#,
                    r#"" https://ejemplo.org"#,
                ),
            ),
            // JSON: lo de dentro de las comillas de la credencial.
            (
                r#"{"Authorization": "Bearer abc", "Accept": "application/json"}"#,
                con_valor_tapado(
                    r#"{"Authorization": "Bearer "#,
                    r#"", "Accept": "application/json"}"#,
                ),
            ),
            (
                r#"{"authorization":"abc123"}"#,
                con_valor_tapado(r#"{"authorization":""#, r#""}"#),
            ),
            // `docker inspect`: hasta la comilla que abre la variable.
            (
                r#"            "HTTP_AUTHORIZATION=Bearer abc","#,
                con_valor_tapado(r#"            "HTTP_AUTHORIZATION=Bearer "#, r#"","#),
            ),
            // YAML con el nombre entre comillas: hasta el final de la línea.
            (
                "'Authorization': Bearer abc def\nsiguiente: 1",
                con_valor_tapado("'Authorization': Bearer ", "\nsiguiente: 1"),
            ),
            // En `ps` no quedan comillas: hasta el final de la línea, aunque se
            // lleve la URL (falso positivo aceptado antes que dejar el token).
            (
                "usuario 4244 curl -H Authorization: Bearer abc https://ejemplo.org/api\nusuario 4245 sleep 60",
                con_valor_tapado(
                    "usuario 4244 curl -H Authorization: Bearer ",
                    "\nusuario 4245 sleep 60",
                ),
            ),
        ]);
    }

    #[test]
    fn la_cabecera_no_deja_el_token_ni_lo_cuenta_dos_veces() {
        let github = junta(&["gh", "p_", &alfanum(40)]);
        let jwt = junta(&[
            "ey",
            "J",
            &alfanum(17),
            ".",
            &alfanum(30),
            ".",
            &base64url(43),
        ]);
        for (entrada, esperado) in [
            // El token ya tapado por su familia se queda con su marca.
            (
                format!("curl -H 'Authorization: token {github}' https://ejemplo.org"),
                format!("curl -H 'Authorization: token {MARCA_GITHUB}' https://ejemplo.org"),
            ),
            (
                format!("Authorization: {github}"),
                format!("Authorization: {MARCA_GITHUB}"),
            ),
            (
                format!("Authorization: Bearer {jwt}"),
                format!("Authorization: Bearer {MARCA_JWT}"),
            ),
            // Con algo pegado al token: todo, sin contarlo otra vez.
            (
                format!("Authorization: Bearer x{github}"),
                format!("Authorization: Bearer {MARCA_VALOR}"),
            ),
            // La prueba de la puerta (`agentes_servidor`): la URL sigue a la vista.
            (
                format!("curl -H 'Authorization: {github}' https://ejemplo.org/x"),
                format!("curl -H 'Authorization: {MARCA_GITHUB}' https://ejemplo.org/x"),
            ),
        ] {
            let r = tapar(&entrada);
            assert_eq!(r.texto, esperado, "{entrada:?}");
            assert_eq!(r.tapados, 1, "{entrada:?}");
        }
    }

    #[test]
    fn no_tapa_las_cabeceras_sin_credencial_ni_lo_que_no_es_la_cabecera() {
        for texto in [
            "Authorization:",
            "Authorization: ",
            "Authorization:\nsiguiente",
            "Authorization: \r\n",
            "Authorization: Bearer",
            "Authorization: Bearer \n",
            "Authorization: none",
            "authorization: required",
            "Authorization: \"\"",
            "Authorization: ⟦tapado: valor sensible⟧",
            "Authorization: Bearer ⟦tapado: valor sensible⟧",
            "curl -H 'Authorization: Bearer ⟦tapado: valor sensible⟧' https://ejemplo.org",
            // No es la cabecera.
            "Authorization failed for usuario",
            "authorization header missing",
            "authorizations: 3",
            "Authorization-Info: nextnonce=n0",
            "WWW-Authenticate: Bearer realm=\"ejemplo\"",
        ] {
            no_tapa(texto);
        }
        // Falso positivo aceptado: lo que sigue a `authorization:` en un log.
        let r = tapar("nivel=info authorization: denied path=/x");
        assert_eq!(r.texto, con_valor_tapado("nivel=info authorization: ", ""));
    }

    #[test]
    fn tapa_los_valores_de_password_passwd_y_token_y_conserva_la_opcion() {
        tapa_una_vez(&[
            ("--password=x1y2z3", con_valor_tapado("--password=", "")),
            ("--password x1y2z3", con_valor_tapado("--password ", "")),
            ("--passwd x1y2z3", con_valor_tapado("--passwd ", "")),
            ("--passwd=x1y2z3", con_valor_tapado("--passwd=", "")),
            ("--token abc", con_valor_tapado("--token ", "")),
            ("--token=abc", con_valor_tapado("--token=", "")),
            ("--TOKEN abc", con_valor_tapado("--TOKEN ", "")),
            ("--Password abc", con_valor_tapado("--Password ", "")),
            ("--password\tx1", con_valor_tapado("--password\t", "")),
            (
                "--password   x1y2z3 --port 5432",
                con_valor_tapado("--password   ", " --port 5432"),
            ),
            // Entre comillas: enteras.
            (
                "--password 'x y z' --port 1",
                con_valor_tapado("--password ", " --port 1"),
            ),
            (
                "--password=\"x y\" resto",
                con_valor_tapado("--password=", " resto"),
            ),
            // En una línea de órdenes, la coma y el punto y coma son del valor.
            (
                "--password=a,b;c resto",
                con_valor_tapado("--password=", " resto"),
            ),
            ("--token abc,def", con_valor_tapado("--token ", "")),
            // Un valor que empieza por un guion solo también es un valor.
            ("--password -Xy7", con_valor_tapado("--password ", "")),
            // Tras una opción que no lleva valor, la siguiente sí se tapa.
            (
                "--token --password secreto",
                con_valor_tapado("--token --password ", ""),
            ),
            // Listas de JSON y de Python, y la opción entre comillas.
            (
                r#"["/usr/bin/app", "--password", "x1y2z3", "--port", "1"]"#,
                con_valor_tapado(r#"["/usr/bin/app", "--password", "#, r#", "--port", "1"]"#),
            ),
            ("['--token', 'abc']", con_valor_tapado("['--token', ", "]")),
            // En una cadena JSON, la comilla de cierre se va con el valor (como
            // en los pares de `docker inspect`).
            (
                r#""Cmd": ["app", "--password=x1y2z3"]"#,
                con_valor_tapado(r#""Cmd": ["app", "--password="#, ""),
            ),
            (
                r#"["--token=abc", "--port"]"#,
                con_valor_tapado(r#"["--token="#, r#" "--port"]"#),
            ),
            // `systemctl show`: la línea de órdenes del servicio.
            (
                "ExecStart={ path=/usr/bin/app ; argv[]=/usr/bin/app --token abc ; ignore_errors=no }",
                con_valor_tapado(
                    "ExecStart={ path=/usr/bin/app ; argv[]=/usr/bin/app --token ",
                    " ; ignore_errors=no }",
                ),
            ),
        ]);
    }

    #[test]
    fn no_tapa_las_opciones_parecidas_ni_la_opcion_siguiente() {
        for texto in [
            "--password-file /run/secrets/db",
            "--token-ttl 3600",
            "--passwords x",
            "--tokens 3",
            "x--token abc",
            "--password",
            "--password ",
            "--password\nsiguiente",
            "--password --host db",
            "--password ''",
            "--token \"\"",
            "--password=⟦tapado: valor sensible⟧",
            "--password ⟦tapado: valor sensible⟧ fin",
        ] {
            no_tapa(texto);
        }
        // Con `=`, `--password-file` y `--token-ttl` los tapa la regla de los
        // pares (falso positivo aceptado, como `TOKEN_FILE=/etc/x`).
        let r = tapar("--password-file=/run/secrets/db");
        assert_eq!(r.texto, con_valor_tapado("--password-file=", ""));
        let r = tapar("--token-ttl=3600");
        assert_eq!(r.texto, con_valor_tapado("--token-ttl=", ""));
    }

    #[test]
    fn tapa_las_abreviaturas_de_password_passwd_y_token() {
        // Las que admite `getopt_long` (`mysql --pass=…`, `--passw x`).
        tapa_una_vez(&[
            (
                "mysql --pass=x1y2z3 -u root",
                con_valor_tapado("mysql --pass=", " -u root"),
            ),
            ("--pass x1y2z3", con_valor_tapado("--pass ", "")),
            ("--passw x1y2z3", con_valor_tapado("--passw ", "")),
            ("--passw=x1y2z3", con_valor_tapado("--passw=", "")),
            ("--passwo x1y2z3", con_valor_tapado("--passwo ", "")),
            ("--passwor=x1y2z3", con_valor_tapado("--passwor=", "")),
            ("--PASS x1y2z3", con_valor_tapado("--PASS ", "")),
            ("--tok abc", con_valor_tapado("--tok ", "")),
            ("--toke=abc", con_valor_tapado("--toke=", "")),
            (
                "--pass 'x y' --port 1",
                con_valor_tapado("--pass ", " --port 1"),
            ),
            (
                r#"["app", "--pass", "x1y2z3", "--port", "1"]"#,
                con_valor_tapado(r#"["app", "--pass", "#, r#", "--port", "1"]"#),
            ),
        ]);
        // Ni más cortas (serían de otras opciones) ni otras más largas.
        for texto in [
            "--pas x1y2z3",
            "--pa x1y2z3",
            "--p x1y2z3",
            "--to x1y2z3",
            "--t x1y2z3",
            "--passphrase x1y2z3",
            "--passive x1y2z3",
            "--pass-file /run/secrets/db",
            "--passport x1y2z3",
            "--tokenizer x1y2z3",
            "--toks 3",
            "--tool x1y2z3",
            "x--pass x1y2z3",
            "--pass",
            "--pass --host db",
        ] {
            no_tapa(texto);
        }
    }

    #[test]
    fn tapa_la_credencial_de_una_cabecera_plegada_o_en_la_linea_siguiente() {
        tapa_una_vez(&[
            // Cabecera plegada (obs-fold de HTTP): la credencial sigue sangrada.
            (
                "Authorization:\n Bearer abc.def-123\nAccept: */*\n",
                con_valor_tapado("Authorization:\n Bearer ", "\nAccept: */*\n"),
            ),
            (
                "Authorization:\r\n\tBasic dXNlcjpwYXNz\r\nHost: ejemplo.org\r\n",
                con_valor_tapado("Authorization:\r\n\tBasic ", "\r\nHost: ejemplo.org\r\n"),
            ),
            // YAML con el valor en la línea de abajo.
            (
                "headers:\n  Authorization:\n    Bearer abc123  \n  Accept: x\n",
                con_valor_tapado(
                    "headers:\n  Authorization:\n    Bearer ",
                    "  \n  Accept: x\n",
                ),
            ),
            (
                "proxy-authorization: \nDigest username=\"u\", response=\"r\"",
                con_valor_tapado("proxy-authorization: \nDigest ", ""),
            ),
            (
                "authorization:\n  token abc",
                con_valor_tapado("authorization:\n  token ", ""),
            ),
            // Dentro de las comillas que abren la cabecera, hasta la que cierra.
            (
                "curl -H 'Authorization:\n Bearer abc123' https://ejemplo.org",
                con_valor_tapado("curl -H 'Authorization:\n Bearer ", "' https://ejemplo.org"),
            ),
        ]);
        // Sin un esquema conocido delante, o más allá de la línea siguiente, no
        // se sabe que sea una credencial.
        for texto in [
            "Authorization:\nsiguiente",
            "authorization:\n  enabled: true\n",
            "authorization:\n  basic: true\n",
            "Authorization:\n\n Bearer abc123",
            "Authorization:\n Bearer\n",
            "Authorization:\n Bearer   \n",
            "Authorization:\nAuthorization-Info: x\n",
            "Authorization:\n Bearer ⟦tapado: valor sensible⟧\n",
        ] {
            no_tapa(texto);
        }
        // Y la cabecera de la línea siguiente se sigue tapando como siempre.
        let r = tapar("Authorization:\nAuthorization: Bearer abc123");
        assert_eq!(
            r.texto,
            con_valor_tapado("Authorization:\nAuthorization: Bearer ", "")
        );
        assert_eq!(r.tapados, 1);
        // Por tramos, con el corte en cualquier punto, tampoco queda nada.
        let secreto = cuerpo_distintivo(24);
        let todo = format!("antes\nAuthorization:\r\n Bearer {secreto}\r\nAccept: x\n");
        for corte in (1..todo.len()).filter(|&c| todo.is_char_boundary(c)) {
            let junto = unidos(&por_tramos(&todo, &[corte]));
            sin_trozos_de(&junto, &secreto, 4);
            assert!(junto.contains("\r\nAccept: x\n"), "corte {corte}");
        }
    }

    /// El tapado es idempotente también con lo que sigue a un valor que iba
    /// entre comillas: antes, la segunda pasada medía el valor ya tapado hasta
    /// el siguiente espacio y se comía el `]`, la coma o el `;siguiente` (en la
    /// puerta, el listado de un directorio se tapa dos veces).
    #[test]
    fn tapar_lo_tapado_no_se_come_lo_que_sigue_a_la_marca() {
        for (entrada, esperado) in [
            (
                r#"["--password", "secreto9"]"#,
                con_valor_tapado(r#"["--password", "#, "]"),
            ),
            (
                r#""Args": ["--password", "s3cr3t", "--port", "80"]"#,
                con_valor_tapado(r#""Args": ["--password", "#, r#", "--port", "80"]"#),
            ),
            (
                r#"app --token "abc";next"#,
                con_valor_tapado("app --token ", ";next"),
            ),
            (
                "['--token', 'abc'])",
                con_valor_tapado("['--token', ", "])"),
            ),
            (
                r#"{"password": "x1y2z3"}"#,
                con_valor_tapado(r#"{"password": "#, "}"),
            ),
            (
                r#"{"db": {"token": 'abc'}, "n": 1}"#,
                con_valor_tapado(r#"{"db": {"token": "#, r#"}, "n": 1}"#),
            ),
            ("secret='x y z')]", con_valor_tapado("secret=", ")]")),
        ] {
            let primera = tapar(entrada);
            assert_eq!(primera.texto, esperado, "{entrada:?}");
            assert_eq!(primera.tapados, 1, "{entrada:?}");
            let segunda = tapar(&primera.texto);
            assert_eq!(segunda.texto, primera.texto, "{entrada:?}");
            assert_eq!(segunda.tapados, 0, "{entrada:?}");
            // Y con contexto, igual.
            let tercera = tapar_con_contexto("antes ", &primera.texto, " después");
            assert_eq!(tercera.texto, primera.texto, "{entrada:?}");
            assert_eq!(tercera.tapados, 0, "{entrada:?}");
        }
        // Lo que sigue a la marca de un token pegado al principio del valor sí
        // puede ser del mismo secreto: ese valor se sigue tapando entero.
        let github = junta(&["gh", "p_", &alfanum(40)]);
        let r = tapar(&format!("--token {github}!resto fin"));
        assert_eq!(r.texto, con_valor_tapado("--token ", " fin"));
        assert_eq!(r.tapados, 1);
        let r = tapar(&format!("PASSWORD={github}!resto fin"));
        assert_eq!(r.texto, con_valor_tapado("PASSWORD=", " fin"));
        assert_eq!(r.tapados, 1);
    }

    #[test]
    fn la_salida_de_ps_aux_llega_tapada_y_cuenta_en_tapados() {
        // El criterio de aceptación del cierre (D504): con `=` ya se tapaba por la
        // regla de los pares; con espacio y en la cabecera, no.
        let ps = "USER         PID %CPU %MEM    VSZ   RSS TTY      STAT START   TIME COMMAND\n\
                  root           1  0.0  0.1 167812 11520 ?        Ss   10:00   0:02 /sbin/init\n\
                  usuario     4242  0.3  1.2 812345 98765 ?        Sl   10:01   0:12 /usr/bin/app --user=usuario --password=x1y2z3 --port 5432\n\
                  usuario     4243  0.0  0.4  51234  4321 ?        S    10:02   0:00 mysqldump --passwd x1y2z3 --host 192.0.2.10 basedatos\n\
                  usuario     4244  0.0  0.4  51234  4321 ?        S    10:02   0:00 curl -H Authorization: Bearer x1y2z3 https://ejemplo.org/api\n\
                  usuario     4245  0.0  0.4  51234  4321 ?        S    10:03   0:00 vault login --token x1y2z3\n";
        let r = tapar(ps);
        assert!(!r.texto.contains("x1y2z3"), "{}", r.texto);
        assert_eq!(r.tapados, 4, "{}", r.texto);
        assert!(r.texto.contains(&format!(
            "/usr/bin/app --user=usuario --password={MARCA_VALOR} --port 5432\n"
        )));
        assert!(r.texto.contains(&format!(
            "mysqldump --passwd {MARCA_VALOR} --host 192.0.2.10 basedatos\n"
        )));
        assert!(r
            .texto
            .contains(&format!("curl -H Authorization: Bearer {MARCA_VALOR}\n")));
        assert!(r
            .texto
            .contains(&format!("vault login --token {MARCA_VALOR}\n")));
        // Y lo mismo por el camino que lleva al agente.
        let salida = crate::agentes::salida::salida_para_agente(
            "web-01",
            crate::agentes::salida::Origen::Orden,
            ps.as_bytes(),
            64,
        );
        assert_eq!(salida.tapados, 4);
        assert!(!salida.texto.contains("x1y2z3"));
    }

    #[test]
    fn las_cabeceras_y_las_opciones_tapadas_son_idempotentes() {
        let entrada = "curl -H 'Authorization: Bearer abc' --token t1 https://ejemplo.org\n\
                       {\"Authorization\": \"Basic dXNlcg==\"}\n\
                       app --password=a,b --passwd 'x y' --password-file=/x\n\
                       > Authorization: Digest username=\"u\", response=\"r\"\r\n\
                       authorization: abc\n";
        let primera = tapar(entrada);
        assert_eq!(primera.tapados, 8, "{}", primera.texto);
        let segunda = tapar(&primera.texto);
        assert_eq!(segunda.tapados, 0, "{}", segunda.texto);
        assert_eq!(segunda.texto, primera.texto);
    }

    #[test]
    fn las_cabeceras_y_las_opciones_partidas_por_el_borde_se_tapan() {
        let secreto = cuerpo_distintivo(24);
        let todo = format!(
            "linea previa\ncurl -H 'Authorization: Bearer {secreto}' https://ejemplo.org\n\
             app --password {secreto} --port 1\nps --token={secreto}\n"
        );
        for corte in (1..todo.len()).filter(|&c| todo.is_char_boundary(c)) {
            let tramos = por_tramos(&todo, &[corte]);
            let junto = unidos(&tramos);
            sin_trozos_de(&junto, &secreto, 4);
            assert!(junto.contains("https://ejemplo.org\n"), "corte {corte}");
            assert!(junto.contains(" --port 1\n"), "corte {corte}");
        }
    }

    // ---------- tramos con contexto ----------

    /// Procesa `todo` por tramos de `cortes` (posiciones en bytes, ascendentes),
    /// con el contexto que de verdad tendría la puerta (todo lo de antes y 1 KiB de
    /// después), y devuelve la salida de cada tramo con su recuento.
    fn por_tramos(todo: &str, cortes: &[usize]) -> Vec<Tapado> {
        let mut limites = vec![0usize];
        limites.extend_from_slice(cortes);
        limites.push(todo.len());
        limites
            .windows(2)
            .map(|v| {
                let (desde, hasta) = (v[0], v[1]);
                let fin_contexto = (hasta + 1024).min(todo.len());
                tapar_con_contexto(
                    &todo[..desde],
                    &todo[desde..hasta],
                    &todo[hasta..fin_contexto],
                )
            })
            .collect()
    }

    /// Junta las salidas de los tramos.
    fn unidos(tramos: &[Tapado]) -> String {
        tramos.iter().map(|t| t.texto.as_str()).collect()
    }

    /// Ninguna ventana de `largo` caracteres de `secreto` aparece en `texto`.
    fn sin_trozos_de(texto: &str, secreto: &str, largo: usize) {
        for ventana in secreto.as_bytes().windows(largo) {
            let ventana = std::str::from_utf8(ventana).unwrap();
            assert!(
                !texto.contains(ventana),
                "quedó un trozo del secreto ({ventana}) en: {texto}"
            );
        }
    }

    fn clave_openssh() -> String {
        // Tres líneas de cuerpo distintivas: ninguna ventana de 10 caracteres de
        // una aparece en otro sitio de los textos de prueba.
        format!(
            "{}\nb3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtzc2gtZW\nQyNTUxOQAAACD7nqWz9Vx2hBk3lP0sTuYgKcR4aJf8dDmXo1ZyQeNvUAAAAIhP3zQ6T98\nz0EIcWpsb2FkZGVtb3NlbGNsYXZlZmFsc2FwYXJhbG9zdGVzdGVz0AAAAAtzc2gtZWQyNTU\n{}",
            cabecera("OPENSSH "),
            pie("OPENSSH ")
        )
    }

    #[test]
    fn una_clave_partida_en_tres_tramos_se_tapa_en_cada_uno_y_no_deja_ni_el_cuerpo_ni_el_end() {
        let clave = clave_openssh();
        let todo = format!("# clave del despliegue\n{clave}\n# fin del fichero\n");
        let inicio = todo.find("-----BEGIN").unwrap();
        let cuerpo = todo.find("b3BlbnNz").unwrap();
        let fin = todo.find("-----END").unwrap();
        // La partición en mitad del cuerpo, en la línea BEGIN y en la END, y juntas.
        let casos: Vec<[usize; 2]> = vec![
            [cuerpo + 20, cuerpo + 90],
            [inicio + 7, cuerpo + 90],
            [cuerpo + 20, fin + 9],
            [inicio + 12, fin + 12],
            [cuerpo - 1, cuerpo + 1],
            [fin - 1, fin + 1],
            [inicio, fin],
            [inicio + 1, inicio + 2],
        ];
        for cortes in casos {
            let tramos = por_tramos(&todo, &cortes);
            let junto = unidos(&tramos);
            for ventana in clave.as_bytes().windows(10).skip(11) {
                let ventana = std::str::from_utf8(ventana).unwrap();
                assert!(
                    !junto.contains(ventana),
                    "{cortes:?}: quedó un trozo de la clave ({ventana}):\n{junto}"
                );
            }
            assert!(!junto.contains("-----END"), "{cortes:?}: {junto}");
            assert!(!junto.contains("PRIVATE KEY-----"), "{cortes:?}: {junto}");
            // El tramo central (en medio de la clave) es solo la marca.
            if cortes[0] > inicio + 30 && cortes[1] < fin {
                assert_eq!(tramos[1].texto, MARCA_CLAVE_PRIVADA, "{cortes:?}");
                assert_eq!(tramos[1].tapados, 1, "{cortes:?}");
            }
            // Cada tramo que toca la clave cuenta una vez, y el resto del fichero se conserva.
            assert!(junto.starts_with("# clave del despliegue\n"), "{cortes:?}");
            assert!(junto.ends_with("\n# fin del fichero\n"), "{cortes:?}");
        }
    }

    #[test]
    fn sin_contexto_el_tramo_de_en_medio_de_una_clave_no_se_tapa_como_siempre() {
        // El comportamiento de siempre (y el defecto que motivó el contexto): un
        // tramo sin su BEGIN deja el cuerpo y el END a la vista.
        let clave = clave_openssh();
        let cuerpo = &clave[clave.find("QyNTUxOQ").unwrap()..];
        let medio = &cuerpo[..cuerpo.find("-----END").unwrap() + 20];
        let r = tapar(medio);
        assert_eq!(r.tapados, 0);
        assert_eq!(r.texto, medio);
        // Con contexto vacío es lo mismo que sin él.
        let r = tapar_con_contexto("", medio, "");
        assert_eq!((r.texto.as_str(), r.tapados), (medio, 0));
        // Y con el contexto que de verdad tiene, se tapa.
        let todo = format!("{clave}\nfin\n");
        let desde = todo.find("QyNTUxOQ").unwrap();
        let hasta = todo.find("-----END").unwrap() + 20;
        let r = tapar_con_contexto(&todo[..desde], &todo[desde..hasta], &todo[hasta..]);
        assert_eq!((r.texto.as_str(), r.tapados), (MARCA_CLAVE_PRIVADA, 1));
    }

    #[test]
    fn un_token_cortado_en_cualquier_borde_se_tapa_en_los_dos_tramos() {
        let token = junta(&["gh", "p_", &cuerpo_distintivo(40)]);
        let todo = format!("export GITHUB_TOKEN_X={token} # y mas\n");
        let (desde, hasta) = (
            todo.find(&token).unwrap(),
            todo.find(&token).unwrap() + token.len(),
        );
        // El corte en cada posición del token y una más a cada lado.
        for corte in desde.saturating_sub(1)..=hasta + 1 {
            let tramos = por_tramos(&todo, &[corte]);
            let junto = unidos(&tramos);
            sin_trozos_de(&junto, &token[3..], 6);
            assert!(!junto.contains("ghp_"), "corte {corte}: {junto}");
            // El token contado una vez por cada tramo que lo toca.
            let tocan = usize::from(corte > desde) + usize::from(corte < hasta);
            let contados: usize = tramos.iter().map(|t| t.tapados).sum();
            assert_eq!(contados, tocan, "corte {corte}");
            assert!(junto.starts_with("export GITHUB_TOKEN_X="), "corte {corte}");
            assert!(junto.ends_with(" # y mas\n"), "corte {corte}");
        }
    }

    /// Un cuerpo distintivo (ninguna ventana de 6 caracteres se repite en los
    /// textos de las pruebas de contexto).
    fn cuerpo_distintivo(n: usize) -> String {
        "Q7mK2vX9pL4wR8tY"
            .repeat(n / 16 + 1)
            .chars()
            .take(n)
            .collect()
    }

    #[test]
    fn un_token_cuyo_prefijo_queda_al_final_del_tramo_anterior_se_tapa() {
        // `ghp_` al final de un tramo con el cuerpo en el siguiente (y al revés).
        let token = junta(&["gh", "p_", &cuerpo_distintivo(40)]);
        let todo = format!("a={token}\n");
        for corte in 3..3 + 4 + 8 {
            let tramos = por_tramos(&todo, &[corte]);
            assert_eq!(tramos.len(), 2);
            let junto = unidos(&tramos);
            sin_trozos_de(&junto, &token, 5);
            assert!(
                tramos[0].tapados == 1 && tramos[1].tapados == 1,
                "corte {corte}"
            );
        }
        // El cuerpo corto del tramo siguiente, que sin prefijo no casaría.
        let r = tapar_con_contexto(&format!("x={}", &token[..4]), &token[4..], "\n");
        assert_eq!((r.texto.as_str(), r.tapados), (MARCA_GITHUB, 1));
        // La mitad sin prefijo, sin contexto, sí se ve (como siempre).
        let r = tapar(&token[4..]);
        assert_eq!(r.tapados, 0);
    }

    #[test]
    fn lo_que_cae_fuera_del_tramo_no_sale_ni_cuenta() {
        let token = junta(&["gh", "p_", &cuerpo_distintivo(40)]);
        // El secreto entero en `antes`, justo pegado al tramo.
        let r = tapar_con_contexto(&token, " resto", "");
        assert_eq!((r.texto.as_str(), r.tapados), (" resto", 0));
        // El secreto entero en `antes`, lejos.
        let r = tapar_con_contexto(&format!("{token}\n"), "hola\n", "");
        assert_eq!((r.texto.as_str(), r.tapados), ("hola\n", 0));
        // El secreto entero en `despues`, pegado al tramo y lejos.
        let r = tapar_con_contexto("", "hola ", &token);
        assert_eq!((r.texto.as_str(), r.tapados), ("hola ", 0));
        let r = tapar_con_contexto("", "hola\n", &format!("\n{token}"));
        assert_eq!((r.texto.as_str(), r.tapados), ("hola\n", 0));
        // Un secreto en cada lado y otro dentro: solo cuenta el de dentro.
        let r = tapar_con_contexto(
            &format!("{token}\n"),
            &format!("x {token} y"),
            &format!("\n{token}"),
        );
        assert_eq!(
            (r.texto.as_str(), r.tapados),
            (format!("x {MARCA_GITHUB} y").as_str(), 1)
        );
        // Texto vacío: nada que devolver, aunque haya secretos alrededor.
        let r = tapar_con_contexto(&token, "", &token);
        assert_eq!((r.texto.as_str(), r.tapados), ("", 0));
    }

    #[test]
    fn un_begin_sin_end_en_el_contexto_tapa_el_tramo_desde_su_comienzo() {
        let begin = cabecera("RSA ");
        // El BEGIN en el tramo anterior y ningún END a la vista: todo el tramo.
        let r = tapar_con_contexto(
            &format!("x\n{begin}\nAAAA\n"),
            "BBBB\nCCCC\nDDDD\n",
            "EEEE\n",
        );
        assert_eq!((r.texto.as_str(), r.tapados), (MARCA_CLAVE_PRIVADA, 1));
        // El BEGIN dentro del tramo: se queda lo de antes y se tapa el resto.
        let r = tapar_con_contexto("", &format!("hola\n{begin}\nAAAA\n"), "BBBB\n");
        assert_eq!(r.texto, format!("hola\n{MARCA_CLAVE_PRIVADA}"));
        assert_eq!(r.tapados, 1);
        // Con el END en el tramo: lo que sigue al END se conserva.
        let r = tapar_con_contexto(
            &format!("{begin}\nAAAA\n"),
            &format!("BBBB\n{}\nfin\n", pie("RSA ")),
            "",
        );
        assert_eq!(r.texto, format!("{MARCA_CLAVE_PRIVADA}\nfin\n"));
        assert_eq!(r.tapados, 1);
        // Con el END en `despues`: el tramo es solo la marca.
        let r = tapar_con_contexto(
            &format!("{begin}\nAAAA\n"),
            "BBBB\nCCCC\n",
            &format!("{}\nfin\n", pie("RSA ")),
        );
        assert_eq!((r.texto.as_str(), r.tapados), (MARCA_CLAVE_PRIVADA, 1));
        // Un bloque ya cerrado antes del tramo no lo tapa.
        let r = tapar_con_contexto(&format!("{}\n", bloque("RSA ")), "hola\n", "");
        assert_eq!((r.texto.as_str(), r.tapados), ("hola\n", 0));
    }

    #[test]
    fn los_valores_y_los_nombres_partidos_por_el_borde_se_tapan() {
        let todo = "linea previa\nDB_PASSWORD=hunter2 resto\n";
        let desde = todo.find("DB_").unwrap();
        for corte in desde..desde + "DB_PASSWORD=hunter2".len() + 1 {
            let tramos = por_tramos(todo, &[corte]);
            let junto = unidos(&tramos);
            assert!(!junto.contains("hunter"), "corte {corte}: {junto}");
            assert!(!junto.contains("ter2"), "corte {corte}: {junto}");
        }
    }

    #[test]
    fn el_tapado_por_tramos_equivale_al_de_todo_el_texto_en_cada_punto_de_corte() {
        let token = junta(&["gh", "p_", &cuerpo_distintivo(40)]);
        let aws = junta(&["AK", "IA", &mayusculas(16)]);
        let jwt = junta(&[
            "ey",
            "J",
            &alfanum(17),
            ".",
            &alfanum(30),
            ".",
            &base64url(43),
        ]);
        let todo = format!(
            "inicio\nGH={token}\nDB_PASSWORD=hunter2 y TOKEN=\"dos palabras\" fin\n{}\nclave: {aws}; jwt={jwt}\nsk-corto y pod/task-{} fin\n{}\nPASSWORD=no\ncola",
            clave_openssh(),
            hex(32),
            junta(&["np", "m_", &alfanum(36)]),
        );
        let entero = tapar(&todo);
        assert!(entero.tapados >= 7, "{}", entero.texto);
        // Una marca partida en dos tramos queda repetida: se junta.
        let normal = |t: &str| -> String {
            let mut t = t.to_owned();
            for marca in [
                MARCA_GITHUB,
                MARCA_AWS,
                MARCA_JWT,
                MARCA_NPM,
                MARCA_VALOR,
                MARCA_CLAVE_PRIVADA,
            ] {
                // Un tramo de un solo byte en medio de un secreto deja tres marcas.
                while t.contains(&format!("{marca}{marca}")) {
                    t = t.replace(&format!("{marca}{marca}"), marca);
                }
            }
            t
        };
        let esperado = normal(&entero.texto);
        // Un corte en cada frontera de carácter.
        for corte in (1..todo.len()).filter(|&c| todo.is_char_boundary(c)) {
            let tramos = por_tramos(&todo, &[corte]);
            assert_eq!(normal(&unidos(&tramos)), esperado, "corte {corte}");
        }
        // Y con tres tramos, a saltos.
        for a in (1..todo.len())
            .step_by(37)
            .filter(|&c| todo.is_char_boundary(c))
        {
            for b in (a + 1..todo.len())
                .step_by(53)
                .filter(|&c| todo.is_char_boundary(c))
            {
                let tramos = por_tramos(&todo, &[a, b]);
                assert_eq!(normal(&unidos(&tramos)), esperado, "cortes {a} {b}");
            }
        }
    }

    #[test]
    fn el_tapado_con_contexto_es_idempotente_y_no_inventa_texto() {
        let token = junta(&["gh", "p_", &cuerpo_distintivo(40)]);
        let todo = format!("a={token}\nDB_PASSWORD=hunter2\n");
        let corte = todo.find("Q7mK2vX9pL4w").unwrap() + 10;
        let tramos = por_tramos(&todo, &[corte]);
        for t in &tramos {
            let otra = tapar(&t.texto);
            assert_eq!(otra.tapados, 0);
            assert_eq!(otra.texto, t.texto);
        }
        // Texto de un solo carácter y contextos con multibyte.
        let r = tapar_con_contexto("ñ🙂", "é", "日");
        assert_eq!((r.texto.as_str(), r.tapados), ("é", 0));
    }

    #[test]
    fn cada_familia_de_la_tabla_tiene_su_secreto_de_prueba_y_el_conjunto_es_idempotente() {
        let cabecera_jwt = junta(&["ey", "J", &alfanum(17)]);
        let secretos: Vec<(String, &str)> = vec![
            (bloque("OPENSSH "), MARCA_CLAVE_PRIVADA),
            (
                format!(
                    "{}\nlQVYBGfalso\n{}",
                    junta(&["-----BE", "GIN PGP PRIV", "ATE KEY BLOCK-----"]),
                    junta(&["-----E", "ND PGP PRIV", "ATE KEY BLOCK-----"])
                ),
                MARCA_CLAVE_PGP,
            ),
            (ppk("Private-MAC: 00ff"), MARCA_CLAVE_PUTTY),
            (junta(&["gh", "p_", &alfanum(40)]), MARCA_GITHUB),
            (junta(&["gl", "pat-", &base64url(25)]), MARCA_GITLAB),
            (junta(&["xo", "xb-", &alfanum(20)]), MARCA_SLACK),
            (junta(&["xa", "pp-1-", &alfanum(30)]), MARCA_SLACK_APP),
            (junta(&["AK", "IA", &mayusculas(16)]), MARCA_AWS),
            (junta(&["sk", "_live_", &alfanum(24)]), MARCA_STRIPE),
            (junta(&["AI", "za", &base64url(35)]), MARCA_GOOGLE),
            (junta(&["sk", "-ant-", &base64url(30)]), MARCA_ANTHROPIC),
            (junta(&["sk", "-or-v1-", &hex(64)]), MARCA_OPENROUTER),
            (junta(&["sk", "-proj-", &base64url(30)]), MARCA_OPENAI),
            (junta(&["np", "m_", &alfanum(36)]), MARCA_NPM),
            (junta(&["py", "pi-AgEI", &base64url(60)]), MARCA_PYPI),
            (junta(&["h", "f_", &alfanum(40)]), MARCA_HUGGING_FACE),
            (junta(&["do", "p_v1_", &hex(64)]), MARCA_DIGITALOCEAN),
            (junta(&["AGE-SEC", "RET-KEY-1", &mayusculas(58)]), MARCA_AGE),
            (
                format!(
                    "{cabecera_jwt}.{}.{}.{}.{}",
                    base64url(40),
                    base64url(16),
                    base64url(60),
                    base64url(22)
                ),
                MARCA_JWE,
            ),
            (
                format!("{cabecera_jwt}.{}.{}", alfanum(30), base64url(43)),
                MARCA_JWT,
            ),
            (
                format!("{cabecera_jwt}.{}.", alfanum(30)),
                MARCA_JWT_SIN_FIRMA,
            ),
            (junta(&["magi", "_ag_", &base64url(43)]), MARCA_CLAVE_AGENTE),
        ];
        // Todas las familias de la tabla tienen su caso (las claves `sk-proj-` y
        // `sk-or-` van en familias distintas, y GitHub tiene dos formas en una).
        assert_eq!(
            secretos.len(),
            FAMILIAS.len(),
            "falta o sobra un secreto de prueba: la tabla tiene {} familias",
            FAMILIAS.len()
        );
        let mut entrada = String::new();
        let mut esperado = String::new();
        for (secreto, marca) in &secretos {
            // Cada uno solo en su línea: se ve qué marca le toca.
            entrada.push_str(&format!("# {marca}\n{secreto}\n"));
            esperado.push_str(&format!("# {marca}\n{marca}\n"));
        }
        entrada.push_str("DB_PASSWORD=hunter2\n");
        esperado.push_str(&format!("DB_PASSWORD={MARCA_VALOR}\n"));
        let r = tapar(&entrada);
        assert_eq!(r.texto, esperado);
        assert_eq!(r.tapados, secretos.len() + 1);
        let otra = tapar(&r.texto);
        assert_eq!((otra.texto.as_str(), otra.tapados), (r.texto.as_str(), 0));
        // Y cada uno por separado da su marca y su único recuento.
        for (secreto, marca) in &secretos {
            let r = tapar(secreto);
            assert_eq!((r.texto.as_str(), r.tapados), (*marca, 1), "{marca}");
        }
    }

    // ---------- propiedades ----------

    #[test]
    fn tapar_dos_veces_es_idempotente() {
        let entrada = format!(
            "a {} b {} c {}\n{}\nfin",
            junta(&["gh", "p_", &alfanum(40)]),
            junta(&["AK", "IA", &mayusculas(16)]),
            junta(&[
                "ey",
                "J",
                &alfanum(17),
                ".",
                &alfanum(30),
                ".",
                &base64url(43)
            ]),
            bloque("OPENSSH "),
        );
        let primera = tapar(&entrada);
        assert_eq!(primera.tapados, 4);
        let segunda = tapar(&primera.texto);
        assert_eq!(segunda.tapados, 0);
        assert_eq!(segunda.texto, primera.texto);
    }

    #[test]
    fn varios_secretos_en_una_linea_se_cuentan_uno_a_uno() {
        let a = junta(&["gh", "p_", &alfanum(40)]);
        let b = junta(&["AK", "IA", &mayusculas(16)]);
        let c = junta(&["sk", "-ant-", &base64url(30)]);
        let d = junta(&["magi", "_ag_", &base64url(43)]);
        let entrada = format!("{a} {b} {c} {d} {a}");
        let r = tapar(&entrada);
        assert_eq!(r.tapados, 5);
        assert_eq!(
            r.texto,
            format!(
                "{MARCA_GITHUB} {MARCA_AWS} {MARCA_ANTHROPIC} {MARCA_CLAVE_AGENTE} {MARCA_GITHUB}"
            )
        );
    }

    #[test]
    fn un_secreto_pegado_a_otros_caracteres_se_tapa_igual() {
        let token = junta(&["gh", "p_", &alfanum(40)]);
        for (antes, despues) in [
            ("TOKEN=", ""),
            ("\"", "\""),
            ("'", "'"),
            ("Bearer ", ";"),
            ("x", "y"),
            ("<", ">"),
            ("(", ")"),
            ("é", "ñ"),
            ("🙂", "🙂"),
            ("", "."),
            ("\n", "\n"),
        ] {
            let entrada = format!("{antes}{token}{despues}");
            let r = tapar(&entrada);
            assert_eq!(r.tapados, 1, "{antes:?} {despues:?}");
            assert!(
                r.texto.contains(MARCA_GITHUB),
                "{antes:?} {despues:?}: {}",
                r.texto
            );
            assert!(
                !r.texto.contains(&token[4..]),
                "el cuerpo del token no puede sobrevivir ({antes:?} {despues:?})"
            );
        }
    }

    #[test]
    fn un_token_pegado_a_otro_se_tapa_sin_dejar_restos_del_secreto() {
        let a = junta(&["gh", "p_", &alfanum(40)]);
        let b = junta(&["AK", "IA", &mayusculas(16)]);
        let r = tapar(&format!("{a}{b}"));
        assert!(r.tapados >= 1);
        assert!(!r.texto.contains(&a[4..]));
        assert!(
            r.texto
                .chars()
                .filter(|c| c.is_ascii_alphanumeric())
                .count()
                < 80
        );
    }

    #[test]
    fn el_token_se_come_la_racha_entera_sin_dejar_a_la_vista_su_cola() {
        // Más largo de lo que dice el informe: la cola tampoco se ve.
        let aws = junta(&["AK", "IA", &mayusculas(30)]);
        let r = tapar(&format!("k={aws} fin"));
        assert_eq!(r.texto, format!("k={MARCA_AWS} fin"));
        let agente = junta(&["magi", "_ag_", &base64url(60)]);
        let r = tapar(&format!("k={agente} fin"));
        assert_eq!(r.texto, format!("k={MARCA_CLAVE_AGENTE} fin"));
    }

    #[test]
    fn los_saltos_de_linea_y_el_unicode_alrededor_se_conservan() {
        let token = junta(&["sk", "_live_", &alfanum(24)]);
        let entrada = format!("línea ñ 🙂\r\n{token}\r\n\tfin ✓");
        let r = tapar(&entrada);
        assert_eq!(r.tapados, 1);
        assert_eq!(r.texto, format!("línea ñ 🙂\r\n{MARCA_STRIPE}\r\n\tfin ✓"));
    }

    #[test]
    fn el_texto_vacio_y_el_de_un_caracter_no_fallan() {
        for t in ["", "a", "é", "🙂", "\n", "\0"] {
            no_tapa(t);
        }
    }

    // ---------- rendimiento ----------

    fn medir(nombre: &str, entrada: &str, esperados: usize) {
        let inicio = Instant::now();
        let r = tapar(entrada);
        let tardado = inicio.elapsed();
        assert_eq!(r.tapados, esperados, "{nombre}");
        assert!(
            tardado < Duration::from_secs(15),
            "{nombre}: {tardado:?} para {} bytes",
            entrada.len()
        );
    }

    #[test]
    fn ocho_mib_adversarios_se_tapan_en_tiempo_lineal() {
        // Los patrones nuevos (PuTTY, JWT sin firma, JWE, límites por delante) y
        // los pares CLAVE=valor, con lo peor que puede mandar un host: muchas
        // cabeceras sin cuerpo, una línea enorme y miles de `PASSWORD=`. Un
        // recorrido que fuese cuadrático tardaría horas; en depuración, a
        // 8 MiB, esto son segundos. Cada caso en su hilo.
        let mib8 = 8 * 1024 * 1024;
        let casos: Vec<(&str, String, Option<usize>)> = vec![
            (
                "cabeceras de clave sin cuerpo",
                "-----BEGIN PRIVATE KEY-----".repeat(mib8 / 27),
                Some(1),
            ),
            (
                "cabeceras PuTTY sin cuerpo",
                "PuTTY-User-Key-File-".repeat(mib8 / 20),
                Some(1),
            ),
            (
                "cabeceras PGP sin cuerpo",
                "-----BEGIN PGP PRIVATE KEY BLOCK-----\n".repeat(mib8 / 37),
                Some(1),
            ),
            ("una línea enorme", "a".repeat(mib8), Some(0)),
            (
                "una línea enorme y un par al final",
                format!("{}PASSWORD=x", "a".repeat(mib8)),
                Some(1),
            ),
            (
                "miles de PASSWORD= pegados",
                "PASSWORD=".repeat(mib8 / 9),
                Some(1),
            ),
            (
                "miles de PASSWORD=x",
                "PASSWORD=x ".repeat(mib8 / 11),
                Some(mib8 / 11),
            ),
            (
                "miles de PASSWORD=no",
                "PASSWORD=no ".repeat(mib8 / 12),
                Some(0),
            ),
            ("comillas sin cerrar", "TOKEN=\"".repeat(mib8 / 7), None),
            ("eyJ con puntos", "eyJ.".repeat(mib8 / 4), Some(0)),
            // Las cabeceras y las opciones del cierre (D504).
            (
                "miles de Authorization: sin salto de línea",
                "Authorization: ".repeat(mib8 / 15),
                Some(1),
            ),
            (
                "miles de Authorization: con su credencial",
                "Authorization: Bearer x\n".repeat(mib8 / 24),
                Some(mib8 / 24),
            ),
            (
                "miles de cabeceras entre comillas sin cerrar",
                "'Authorization: ".repeat(mib8 / 16),
                None,
            ),
            (
                "una palabra enorme y la cabecera al final",
                format!("{}authorization: x", "a".repeat(mib8)),
                Some(1),
            ),
            (
                "miles de --password sin valor",
                "--password ".repeat(mib8 / 11),
                Some(0),
            ),
            (
                "miles de --token x",
                "--token x ".repeat(mib8 / 10),
                Some(mib8 / 10),
            ),
            (
                "miles de --password con comillas sin cerrar",
                "--password \"".repeat(mib8 / 12),
                None,
            ),
        ];
        std::thread::scope(|ambito| {
            let hilos: Vec<_> = casos
                .iter()
                .map(|(nombre, entrada, esperados)| {
                    ambito.spawn(move || {
                        let inicio = Instant::now();
                        let r = tapar(entrada);
                        let tardado = inicio.elapsed();
                        assert!(
                            tardado < Duration::from_secs(60),
                            "{nombre}: {tardado:?} para {} bytes",
                            entrada.len()
                        );
                        if let Some(esperados) = esperados {
                            assert_eq!(r.tapados, *esperados, "{nombre}");
                        }
                    })
                })
                .collect();
            for hilo in hilos {
                hilo.join().expect("un caso adversario entró en pánico");
            }
        });
    }

    #[test]
    fn la_basura_con_contexto_tampoco_provoca_tiempo_superlineal() {
        // Un tramo de 4 MiB con 16 KiB de contexto por detrás y 1 KiB por delante.
        let antes = format!("{}\n", "PASSWORD=".repeat(16 * 1024 / 9));
        let texto = "-----BEGIN PRIVATE KEY-----".repeat(4 * 1024 * 1024 / 27);
        let despues = "x".repeat(1024);
        let inicio = Instant::now();
        let r = tapar_con_contexto(&antes, &texto, &despues);
        assert!(
            inicio.elapsed() < Duration::from_secs(60),
            "{:?}",
            inicio.elapsed()
        );
        assert_eq!(r.tapados, 1);
        assert_eq!(r.texto, MARCA_CLAVE_PRIVADA);
    }

    #[test]
    fn un_mib_de_texto_sin_secretos_se_tapa_en_tiempo_razonable() {
        let linea = "Dec  5 10:12:02 web-01 systemd[1]: Started Session 42 of User usuario (risk-assessment, task-force, ghost_writer, sk-corto)\n";
        let entrada = linea.repeat(1024 * 1024 / linea.len() + 1);
        assert!(entrada.len() >= 1024 * 1024);
        medir("log", &entrada, 0);
    }

    #[test]
    fn la_basura_adversaria_no_provoca_retroceso_catastrofico() {
        let mib = 1024 * 1024;
        let casos: Vec<(&str, String)> = vec![
            ("una sola letra", "a".repeat(mib)),
            ("begin repetido", "-----BEGIN ".repeat(mib / 11)),
            (
                "begin con tipos largos",
                "-----BEGIN AB CD EF ".repeat(mib / 20),
            ),
            ("prefijos cortos de aws", "AKIA".repeat(mib / 4)),
            ("prefijos de openai", "sk-".repeat(mib / 3)),
            ("prefijos de github", "ghp_".repeat(mib / 4)),
            ("prefijos de jwt", "eyJ.".repeat(mib / 4)),
            ("racha casi token", format!("sk-{}", "a".repeat(mib))),
            ("racha de guiones", "-".repeat(mib)),
            (
                "jwt casi completo",
                format!("eyJ{}.{}.", "a".repeat(mib / 2), "b".repeat(mib / 2)),
            ),
            ("unicode", "ñ🙂⟦⟧".repeat(mib / 12)),
            ("casi authorization", "authorizatio".repeat(mib / 12)),
            (
                "authorization pegadas sin separador",
                "authorization".repeat(mib / 13),
            ),
            ("casi --password", "--passwor".repeat(mib / 9)),
            ("guiones y token", "-token".repeat(mib / 6)),
        ];
        for (nombre, entrada) in &casos {
            let inicio = Instant::now();
            let r = tapar(entrada);
            let tardado = inicio.elapsed();
            assert!(
                tardado < Duration::from_secs(15),
                "{nombre}: {tardado:?} para {} bytes",
                entrada.len()
            );
            // La salida no puede ser más grande que unas pocas veces la
            // entrada (las marcas son cortas) ni quedarse vacía sin motivo.
            assert!(r.texto.len() <= entrada.len() * 4, "{nombre}");
        }
        medir("sk- con racha larga", &format!("sk-{}", "a".repeat(mib)), 1);
        medir(
            "bloque sin end de 1 MiB",
            &format!("{}{}", cabecera("RSA "), "A".repeat(mib)),
            1,
        );
    }

    #[test]
    fn muchos_secretos_en_un_texto_grande_se_cuentan_todos() {
        let token = junta(&["gh", "p_", &alfanum(40)]);
        let entrada = format!("clave={token}\n").repeat(20_000);
        let r = tapar(&entrada);
        assert_eq!(r.tapados, 20_000);
        assert!(!r.texto.contains("ghp_"));
    }
}
