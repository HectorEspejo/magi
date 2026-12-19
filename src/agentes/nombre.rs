//! El nombre de un agente (Fase 18b, informe §7.9).
//!
//! Desde la 18b no hay fichas: hay una sola clave por equipo y cada agente
//! **declara** su nombre (`MAGI_AGENTE_NOMBRE`; si no, el del cliente MCP,
//! `clientInfo.name`; si no, `agente`, o `cli` en `magi agente`, donde
//! `--nombre` manda sobre la variable). El nombre sirve para leer la barra, las
//! peticiones y REGISTRO, **nunca para la seguridad** (R231): REGISTRO lleva
//! además el prefijo de la clave y el tipo de cliente ([`IdentidadAgente`]).
//!
//! El servidor normaliza siempre lo que llega en `Hola.nombre`: minúsculas
//! ASCII, lo que no sea `[a-z0-9-]` pasa a `-`, sin guiones repetidos ni en los
//! extremos y 32 caracteres como mucho; vacío, `agente`. Así un nombre no puede
//! traer separadores de REGISTRO ni invisibles.

use super::protocolo::ClientePuerta;

/// La variable de entorno con el nombre que declara el agente.
pub const VARIABLE_NOMBRE: &str = "MAGI_AGENTE_NOMBRE";

/// Caracteres como mucho de un nombre normalizado.
pub const MAX_CARACTERES: usize = 32;

/// El nombre de quien no declara ninguno (`magi mcp`).
pub const POR_DEFECTO: &str = "agente";

/// El nombre de quien no declara ninguno desde la línea de órdenes
/// (`magi agente`).
pub const POR_DEFECTO_CLI: &str = "cli";

/// Lo que se mira de un nombre declarado: el coste de normalizarlo no depende
/// de lo que mande el agente.
pub const MIRADO_CARACTERES: usize = 256;

/// El nombre declarado, normalizado (ver el módulo): «Claude Code» queda
/// `claude-code`. Mira solo los [`MIRADO_CARACTERES`] primeros caracteres.
/// Nunca falla: lo que no deja nada queda [`POR_DEFECTO`].
#[must_use]
pub fn normalizar(declarado: &str) -> String {
    let mut nombre = String::with_capacity(MAX_CARACTERES);
    // ¿Hay un guion pendiente? Se pone solo delante de la siguiente letra o
    // cifra: así no quedan guiones repetidos ni al principio ni al final.
    let mut guion = false;
    for caracter in declarado.chars().take(MIRADO_CARACTERES) {
        if caracter.is_ascii_alphanumeric() {
            // El guion y el carácter cuentan juntos: si no caben los dos, el
            // nombre acaba aquí, sin un guion colgando.
            let ocupa = usize::from(guion) + 1;
            if nombre.len() + ocupa > MAX_CARACTERES {
                break;
            }
            if guion {
                nombre.push('-');
            }
            nombre.push(caracter.to_ascii_lowercase());
            guion = false;
        } else {
            guion = !nombre.is_empty();
        }
    }
    if nombre.is_empty() {
        POR_DEFECTO.to_string()
    } else {
        nombre
    }
}

/// El nombre de quien no declara ninguno, según su cliente.
#[must_use]
pub fn por_defecto(cliente: ClientePuerta) -> &'static str {
    match cliente {
        ClientePuerta::Mcp => POR_DEFECTO,
        ClientePuerta::Cli => POR_DEFECTO_CLI,
    }
}

/// El nombre de `MAGI_AGENTE_NOMBRE`, si está y no está vacío (sin
/// normalizar: lo normaliza el servidor). Se recorta a los
/// [`MIRADO_CARACTERES`] primeros caracteres, que son los únicos que mira el
/// servidor: un valor enorme no viaja entero en el `Hola`.
#[must_use]
pub fn de_entorno() -> Option<String> {
    de_valor(std::env::var_os(VARIABLE_NOMBRE).as_deref())
}

/// [`de_entorno`] con el valor ya leído (las pruebas no tocan el entorno del
/// proceso, que comparten todos los hilos).
fn de_valor(valor: Option<&std::ffi::OsStr>) -> Option<String> {
    let valor = valor?.to_string_lossy();
    let recortado: String = valor.chars().take(MIRADO_CARACTERES).collect();
    (!recortado.trim().is_empty()).then_some(recortado)
}

/// Quién es una conexión de la puerta, para leer: el nombre declarado (ya
/// normalizado), el prefijo de la clave con la que entró y su cliente. Nada de
/// esto da permisos: los da la clave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IdentidadAgente {
    pub nombre: String,
    /// Los 12 primeros caracteres de la clave (`magi_ag_` y cuatro más).
    pub prefijo_clave: String,
    pub cliente: ClientePuerta,
}

impl IdentidadAgente {
    /// El principio de una fila `agente_accion` de REGISTRO: «agente
    /// claude-code · clave magi_ag_AbCd · cliente mcp». El nombre normalizado
    /// solo lleva `[a-z0-9-]` y el prefijo es de una clave con formato, así que
    /// ninguno de los dos puede inventar segmentos.
    #[must_use]
    pub fn para_registro(&self) -> String {
        let cliente = match self.cliente {
            ClientePuerta::Mcp => "mcp",
            ClientePuerta::Cli => "cli",
        };
        format!(
            "agente {} · clave {} · cliente {cliente}",
            self.nombre, self.prefijo_clave
        )
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn el_nombre_por_defecto_depende_del_cliente() {
        assert_eq!(por_defecto(ClientePuerta::Mcp), "agente");
        assert_eq!(por_defecto(ClientePuerta::Cli), "cli");
    }

    #[test]
    fn el_nombre_se_normaliza_como_dice_el_informe() {
        for (declarado, esperado) in [
            ("Claude Code", "claude-code"),
            ("claude", "claude"),
            ("  --Raro__Nombre!! ", "raro-nombre"),
            ("Codex CLI 2.0", "codex-cli-2-0"),
            ("a---b", "a-b"),
            ("-a-", "a"),
            ("ya-normalizado-9", "ya-normalizado-9"),
            ("MAYÚSCULAS", "may-sculas"),
            ("Ñandú", "and"),
            ("agente\u{200b}oculto", "agente-oculto"),
            ("línea\nnueva\t·", "l-nea-nueva"),
            ("a · b | c", "a-b-c"),
        ] {
            assert_eq!(normalizar(declarado), esperado, "{declarado:?}");
        }
    }

    #[test]
    fn un_nombre_que_no_deja_nada_es_agente() {
        for declarado in ["", "   ", "---", "!!!", "ñññ", "\u{202e}\u{200b}", "日本語"] {
            assert_eq!(normalizar(declarado), POR_DEFECTO, "{declarado:?}");
        }
    }

    #[test]
    fn el_nombre_tiene_32_caracteres_como_mucho_y_no_acaba_en_guion() {
        let largo = "a".repeat(300);
        assert_eq!(normalizar(&largo), "a".repeat(MAX_CARACTERES));
        // El corte cae justo detrás de un separador: no queda el guion.
        let declarado = format!("{} resto", "b".repeat(MAX_CARACTERES - 1));
        let normalizado = normalizar(&declarado);
        assert_eq!(normalizado, "b".repeat(MAX_CARACTERES - 1));
        let declarado = format!("{} c", "b".repeat(MAX_CARACTERES - 2));
        assert_eq!(
            normalizar(&declarado),
            format!("{}-c", "b".repeat(MAX_CARACTERES - 2))
        );
        // Con muchos separadores y palabras cortas, tampoco pasa de 32.
        let palabras = "ab ".repeat(100);
        let normalizado = normalizar(&palabras);
        assert!(normalizado.len() <= MAX_CARACTERES, "{normalizado}");
        assert!(!normalizado.ends_with('-') && !normalizado.starts_with('-'));
    }

    #[test]
    fn solo_se_miran_los_primeros_256_caracteres() {
        // Lo que viene después de los 256 primeros no cuenta, aunque sea lo
        // único con letras.
        let declarado = format!("{}claude", " ".repeat(MIRADO_CARACTERES));
        assert_eq!(normalizar(&declarado), POR_DEFECTO);
        let declarado = format!("{}x", "·".repeat(MIRADO_CARACTERES - 1));
        assert_eq!(normalizar(&declarado), "x");
        // Un nombre enorme se normaliza sin problema.
        let enorme = "Á".repeat(1 << 20);
        assert_eq!(normalizar(&enorme), POR_DEFECTO);
    }

    #[test]
    fn el_nombre_normalizado_solo_lleva_minusculas_cifras_y_guiones() {
        let declarado: String = (0u32..0x3000).filter_map(char::from_u32).collect();
        for trozo in declarado.chars().collect::<Vec<_>>().chunks(40) {
            let trozo: String = trozo.iter().collect();
            let normalizado = normalizar(&trozo);
            assert!(
                normalizado
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-'),
                "{normalizado:?}"
            );
            assert!(!normalizado.is_empty() && normalizado.len() <= MAX_CARACTERES);
            assert!(!normalizado.contains("--"), "{normalizado:?}");
        }
    }

    #[test]
    fn el_nombre_del_entorno_se_toma_sin_normalizar_y_recortado() {
        use std::ffi::OsStr;
        assert_eq!(de_valor(None), None);
        assert_eq!(de_valor(Some(OsStr::new(""))), None);
        assert_eq!(de_valor(Some(OsStr::new("  \t"))), None);
        assert_eq!(
            de_valor(Some(OsStr::new("Claude Code"))).as_deref(),
            Some("Claude Code")
        );
        let largo = "x".repeat(1000);
        assert_eq!(
            de_valor(Some(OsStr::new(&largo))).map(|n| n.chars().count()),
            Some(MIRADO_CARACTERES)
        );
        // Bytes que no son UTF-8: se sustituyen y el servidor los normaliza.
        use std::os::unix::ffi::OsStrExt;
        let raro = de_valor(Some(OsStr::from_bytes(b"ag\xffente"))).unwrap();
        assert_eq!(normalizar(&raro), "ag-ente");
    }

    #[test]
    fn la_identidad_se_anota_con_nombre_prefijo_y_cliente() {
        let identidad = IdentidadAgente {
            nombre: "claude-code".into(),
            prefijo_clave: "magi_ag_AbCd".into(),
            cliente: ClientePuerta::Mcp,
        };
        assert_eq!(
            identidad.para_registro(),
            "agente claude-code · clave magi_ag_AbCd · cliente mcp"
        );
    }
}
