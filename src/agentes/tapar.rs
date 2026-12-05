//! Tapado de secretos en lo que vuelve a un agente (informe de la Fase 18,
//! §7.5).
//!
//! Todo texto que vuelve al agente (salidas, ficheros, logs, servicios,
//! snippets y mensajes de error del host) pasa por [`tapar`], y también el
//! objetivo que se anota en REGISTRO. Es una red, no una garantía (R208): lo
//! seguro es no darle al agente los hosts o ficheros donde viven los secretos.
//!
//! Los patrones son fijos (la constante [`PATRONES`]): no se configuran ni se
//! amplían en tiempo de ejecución. Cada coincidencia se sustituye por una marca
//! `⟦tapado: …⟧` y se cuenta.
//!
//! Reglas de aplicación:
//!
//! - Los bloques de clave privada (multilínea) van primero, para que un token
//!   dentro de un bloque no cuente dos veces. Un bloque sin `END` llega hasta el
//!   final del texto.
//! - Después van las familias de tokens, en el orden de [`PATRONES`]. Cada una
//!   se aplica sobre el resultado de las anteriores, y una marca no casa con
//!   ningún patrón: no hay solapes ni doble recuento, y el resultado es
//!   determinista.
//! - Los tokens son «N o más»: la coincidencia se come toda la racha de
//!   caracteres del token, también cuando el informe da una longitud exacta
//!   (AWS, Google, clave de agente), para no dejar a la vista el resto de un
//!   secreto más largo de lo esperado. Tampoco se exige ningún límite delante:
//!   un secreto pegado a otros caracteres se tapa igual.
//! - Es idempotente: tapar un texto ya tapado no cambia nada y da cero.
//!
//! Los patrones se evalúan con la crate `regex`, que garantiza tiempo lineal en
//! el texto (sin retroceso catastrófico): un texto de varios MiB no es un
//! problema, y se prueba.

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
/// Marca de los tokens de GitHub.
pub const MARCA_GITHUB: &str = "⟦tapado: token de GitHub⟧";
/// Marca de los tokens de GitLab.
pub const MARCA_GITLAB: &str = "⟦tapado: token de GitLab⟧";
/// Marca de los tokens de Slack.
pub const MARCA_SLACK: &str = "⟦tapado: token de Slack⟧";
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
/// Marca de los JWT.
pub const MARCA_JWT: &str = "⟦tapado: JWT⟧";
/// Marca de la clave de un agente de MAGI.
pub const MARCA_CLAVE_AGENTE: &str = "⟦tapado: clave de agente⟧";

/// Los patrones y su marca, en el orden en que se aplican: primero los bloques
/// multilínea y después los tokens. La longitud mínima de cada familia es la del
/// informe de la Fase 18 (§7.5). En los bloques, el cuerpo es todo (saltos
/// incluidos) hasta el primer `END` y, si no hay, hasta el final del texto.
const PATRONES: [(&str, &str); 12] = [
    // Clave privada: RSA, EC, DSA, OPENSSH, ENCRYPTED y PKCS#8 (sin tipo).
    (
        r"(?s)-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY-----.*?(?:-----END (?:[A-Z0-9]+ )*PRIVATE KEY-----|\z)",
        MARCA_CLAVE_PRIVADA,
    ),
    // Clave PGP: el nombre del bloque no termina en `PRIVATE KEY-----`.
    (
        r"(?s)-----BEGIN PGP PRIVATE KEY BLOCK-----.*?(?:-----END PGP PRIVATE KEY BLOCK-----|\z)",
        MARCA_CLAVE_PGP,
    ),
    // GitHub: `gh[pousr]_` y 36 o más alfanuméricos; `github_pat_` y 22 o más
    // (esos tokens llevan un `_` en medio, así que el guion bajo cuenta).
    (
        r"gh[pousr]_[A-Za-z0-9]{36,}|github_pat_[A-Za-z0-9_]{22,}",
        MARCA_GITHUB,
    ),
    // GitLab: `glpat-` y 20 o más.
    (r"glpat-[A-Za-z0-9_-]{20,}", MARCA_GITLAB),
    // Slack: `xox[abprs]-` y 10 o más (llevan guiones en medio).
    (r"xox[abprs]-[A-Za-z0-9-]{10,}", MARCA_SLACK),
    // AWS: `AKIA` o `ASIA` y 16 mayúsculas o cifras.
    (r"A[KS]IA[A-Z0-9]{16,}", MARCA_AWS),
    // Stripe: `sk_live_` o `rk_live_` y 16 o más.
    (r"[sr]k_live_[A-Za-z0-9]{16,}", MARCA_STRIPE),
    // Google: `AIza` y 35.
    (r"AIza[A-Za-z0-9_-]{35,}", MARCA_GOOGLE),
    // Anthropic: `sk-ant-` y 20 o más. Va antes que OpenAI.
    (r"sk-ant-[A-Za-z0-9_-]{20,}", MARCA_ANTHROPIC),
    // OpenAI: `sk-proj-` y 20 o más, o `sk-` y 32 o más alfanuméricos.
    (
        r"sk-proj-[A-Za-z0-9_-]{20,}|sk-[A-Za-z0-9]{32,}",
        MARCA_OPENAI,
    ),
    // JWT: `eyJ` y tres trozos base64url de 10 o más separados por puntos (el
    // primero cuenta `eyJ`).
    (
        r"eyJ[A-Za-z0-9_-]{7,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
        MARCA_JWT,
    ),
    // Clave de agente de MAGI: `magi_ag_` y 43 base64url.
    (r"magi_ag_[A-Za-z0-9_-]{43,}", MARCA_CLAVE_AGENTE),
];

/// Un patrón ya compilado y su marca.
struct Patron {
    expresion: Regex,
    marca: &'static str,
}

/// Los patrones, compilados una sola vez.
static COMPILADOS: LazyLock<Vec<Patron>> = LazyLock::new(|| {
    PATRONES
        .iter()
        .map(|(patron, marca)| Patron {
            expresion: Regex::new(patron)
                .expect("los patrones fijos de §7.5 son expresiones regulares válidas"),
            marca,
        })
        .collect()
});

/// Tapa los posibles secretos de `texto` y cuenta cuántos tapó.
///
/// Los patrones, su orden y sus marcas son fijos (informe de la Fase 18, §7.5).
/// Nunca entra en pánico, sea cual sea el texto, y es idempotente.
pub fn tapar(texto: &str) -> Tapado {
    let mut actual = texto.to_owned();
    let mut tapados = 0usize;
    for patron in COMPILADOS.iter() {
        let mut nuevo = String::new();
        let mut ultimo = 0usize;
        let mut encontrados = 0usize;
        for coincidencia in patron.expresion.find_iter(&actual) {
            if encontrados == 0 {
                nuevo.reserve(actual.len());
            }
            // Los límites de una coincidencia de `regex` caen siempre en
            // fronteras de carácter: el corte no puede fallar.
            nuevo.push_str(&actual[ultimo..coincidencia.start()]);
            nuevo.push_str(patron.marca);
            ultimo = coincidencia.end();
            encontrados += 1;
        }
        if encontrados > 0 {
            nuevo.push_str(&actual[ultimo..]);
            actual = nuevo;
            tapados += encontrados;
        }
    }
    Tapado {
        texto: actual,
        tapados,
    }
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
        no_tapa(&junta(&["ey", "J", &alfanum(20), ".", &alfanum(30), "."]));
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
        no_tapa("");
        no_tapa("   \n\t  ");
        no_tapa("texto con acentos, eñes y emojis 🙂 ⟦tal cual⟧");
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
