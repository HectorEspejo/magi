//! Claves de agente (informe de la Fase 18, §7.10).
//!
//! Formato: `magi_ag_` y 43 caracteres base64url sin relleno (32 bytes
//! aleatorios del sistema). MAGI guarda solo el SHA-256 en hexadecimal y el
//! prefijo (los 12 primeros caracteres); la clave no se guarda nunca y no va
//! al log ni a REGISTRO (solo su prefijo). Los hashes se comparan en tiempo
//! constante, y cada petición de un agente recompara el hash, así que rehacer
//! la clave deja sin valor la anterior desde su siguiente petición.

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

/// Lo que precede al cuerpo aleatorio de toda clave de agente.
pub const PREFIJO_CLAVE: &str = "magi_ag_";

/// Caracteres del cuerpo: 32 bytes en base64url sin relleno.
pub const LONGITUD_CUERPO: usize = 43;

/// Caracteres del prefijo que se guarda para reconocer la clave (`magi_ag_` y
/// cuatro más).
pub const LONGITUD_PREFIJO: usize = 12;

/// Una clave recién generada. La clave en claro solo existe aquí y en lo que
/// se le enseña a la persona una vez: el resto de MAGI guarda `hash` y
/// `prefijo`.
pub struct ClaveGenerada {
    /// La clave entera, en `Zeroizing`.
    pub clave: Zeroizing<String>,
    /// SHA-256 de la clave, en hexadecimal minúscula (64 caracteres).
    pub hash: String,
    /// Los 12 primeros caracteres de la clave.
    pub prefijo: String,
}

impl std::fmt::Debug for ClaveGenerada {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ClaveGenerada")
            .field("clave", &"***")
            .field("prefijo", &self.prefijo)
            .finish_non_exhaustive()
    }
}

/// Genera una clave nueva con 32 bytes del generador del sistema. Falla solo
/// si el sistema no puede dar bytes aleatorios.
pub fn generar() -> Result<ClaveGenerada, String> {
    let mut bytes = Zeroizing::new([0u8; 32]);
    ssh_key::getrandom::fill(bytes.as_mut_slice())
        .map_err(|error| format!("no se pudo obtener aleatoriedad del sistema: {error}"))?;
    let clave = Zeroizing::new(format!("{PREFIJO_CLAVE}{}", URL_SAFE_NO_PAD.encode(*bytes)));
    let hash = hash_de(&clave);
    let prefijo = clave.chars().take(LONGITUD_PREFIJO).collect();
    Ok(ClaveGenerada {
        clave,
        hash,
        prefijo,
    })
}

/// SHA-256 de una clave, en hexadecimal minúscula.
#[must_use]
pub fn hash_de(clave: &str) -> String {
    let resumen = Sha256::digest(clave.as_bytes());
    let mut hex = String::with_capacity(64);
    for byte in resumen.iter() {
        hex.push(char::from_digit(u32::from(byte >> 4), 16).unwrap_or('0'));
        hex.push(char::from_digit(u32::from(byte & 0x0f), 16).unwrap_or('0'));
    }
    hex
}

/// ¿Tiene el aspecto de una clave de agente? `magi_ag_` y 43 caracteres
/// base64url. No dice si es la clave del equipo, solo si el texto es plausible
/// (para no anotar en REGISTRO el prefijo de cualquier cosa que alguien
/// escriba).
#[must_use]
pub fn tiene_formato(clave: &str) -> bool {
    let Some(cuerpo) = clave.strip_prefix(PREFIJO_CLAVE) else {
        return false;
    };
    cuerpo.len() == LONGITUD_CUERPO
        && cuerpo
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// El prefijo que se puede anotar de una clave presentada: solo si tiene el
/// formato de una clave de agente.
#[must_use]
pub fn prefijo_si_tiene_formato(clave: &str) -> Option<String> {
    tiene_formato(clave).then(|| clave.chars().take(LONGITUD_PREFIJO).collect())
}

/// Compara dos hashes (o cualquier par de textos) sin que el tiempo dependa de
/// en qué posición difieren. La longitud no es secreta.
#[must_use]
pub fn iguales_tiempo_constante(a: &str, b: &str) -> bool {
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn una_clave_generada_tiene_el_formato_del_informe() {
        let generada = generar().unwrap();
        assert!(generada.clave.starts_with("magi_ag_"));
        assert_eq!(generada.clave.len(), 8 + 43);
        assert!(tiene_formato(&generada.clave));
        assert_eq!(generada.prefijo.len(), LONGITUD_PREFIJO);
        assert!(generada.clave.starts_with(&generada.prefijo));
        assert_eq!(generada.hash.len(), 64);
        assert!(generada
            .hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)));
        assert_eq!(generada.hash, hash_de(&generada.clave));
    }

    #[test]
    fn dos_claves_nunca_se_repiten() {
        let claves: Vec<String> = (0..64)
            .map(|_| generar().unwrap().clave.to_string())
            .collect();
        let mut ordenadas = claves.clone();
        ordenadas.sort();
        ordenadas.dedup();
        assert_eq!(ordenadas.len(), claves.len());
    }

    #[test]
    fn el_hash_es_sha256_en_hexadecimal() {
        // Vectores de SHA-256 de la especificación (FIPS 180-4).
        assert_eq!(
            hash_de("abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hash_de(""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }

    #[test]
    fn el_formato_rechaza_lo_que_no_es_una_clave() {
        let buena = format!("magi_ag_{}", "A".repeat(43));
        assert!(tiene_formato(&buena));
        assert!(tiene_formato(&format!(
            "magi_ag_{}",
            "a-_9".repeat(10) + "abc"
        )));
        for mala in [
            "",
            "magi_ag_",
            "magi_ag_corta",
            &format!("magi_ag_{}", "A".repeat(42)),
            &format!("magi_ag_{}", "A".repeat(44)),
            &format!("MAGI_AG_{}", "A".repeat(43)),
            &format!("magi_xx_{}", "A".repeat(43)),
            &format!("magi_ag_{}!", "A".repeat(42)),
            &format!("magi_ag_{}", "á".repeat(22)),
            &format!(" magi_ag_{}", "A".repeat(43)),
            &format!("magi_ag_{}\n", "A".repeat(42)),
            &format!("magi_ag_{}=", "A".repeat(42)),
        ] {
            assert!(!tiene_formato(mala), "{mala:?}");
        }
    }

    #[test]
    fn solo_se_anota_el_prefijo_de_lo_que_tiene_formato_de_clave() {
        let clave = format!("magi_ag_Zx9Q{}", "b".repeat(39));
        assert_eq!(
            prefijo_si_tiene_formato(&clave).as_deref(),
            Some("magi_ag_Zx9Q")
        );
        assert_eq!(prefijo_si_tiene_formato("contrasena-de-alguien"), None);
        assert_eq!(prefijo_si_tiene_formato(""), None);
    }

    #[test]
    fn la_comparacion_en_tiempo_constante_distingue_y_no_panica() {
        let a = hash_de("una");
        let b = hash_de("otra");
        assert!(iguales_tiempo_constante(&a, &a.clone()));
        assert!(!iguales_tiempo_constante(&a, &b));
        assert!(!iguales_tiempo_constante(&a, ""));
        assert!(!iguales_tiempo_constante("", &a));
        assert!(iguales_tiempo_constante("", ""));
        assert!(!iguales_tiempo_constante(&a, &a[..63]));
        // Difieren solo en el último o en el primer carácter.
        let mut ultimo = a.clone();
        ultimo.replace_range(63..64, if a.ends_with('0') { "1" } else { "0" });
        assert!(!iguales_tiempo_constante(&a, &ultimo));
        let mut primero = a.clone();
        primero.replace_range(0..1, if a.starts_with('0') { "1" } else { "0" });
        assert!(!iguales_tiempo_constante(&a, &primero));
    }

    #[test]
    fn la_clave_no_sale_en_el_depurado() {
        let generada = generar().unwrap();
        let depurado = format!("{generada:?}");
        assert!(!depurado.contains(generada.clave.as_str()), "{depurado}");
        assert!(!depurado.contains(&generada.hash), "{depurado}");
        assert!(depurado.contains(&generada.prefijo));
    }
}
