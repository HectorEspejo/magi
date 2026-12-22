//! Claves privadas importadas al Keystore (Fase 26): lee un fichero OpenSSH o
//! PEM (RSA o EC, PKCS#1, SEC1 o PKCS#8, con o sin frase), extrae la pública,
//! la huella y la codifica en PKCS#8 para que la plataforma la importe.
//!
//! Nada de lo que pasa por aquí se escribe en disco ni se registra: el
//! contenido y la frase llegan en estructuras que el llamador borra con
//! `Zeroizing`.

use russh::keys::{decode_secret_key, pkcs8::encode_pkcs8, ssh_key};
use zeroize::Zeroize;

use super::spki::{cambiar_comentario, openssh_a_spki, tipo_y_bits_de_linea};
use crate::conexion::huellas::huella;

/// Clave privada ya descifrada y preparada para importar.
pub struct ClaveImportada {
    /// `ed25519`, `ecdsa-p256`, `ecdsa-p384`, `ecdsa-p521` o `rsa`.
    pub tipo: String,
    pub bits: Option<u32>,
    /// Línea OpenSSH de la pública, con el comentario propuesto.
    pub publica: String,
    pub huella: String,
    /// PKCS#8 DER que se pasa al Keystore.
    pub pkcs8: Vec<u8>,
    /// Clave pública SPKI DER (para el certificado autofirmado del Keystore).
    pub publica_spki: Vec<u8>,
    /// Comentario original del fichero, si lo tenía (nombre propuesto).
    pub comentario: Option<String>,
}

impl Drop for ClaveImportada {
    fn drop(&mut self) {
        self.pkcs8.zeroize();
    }
}

/// Motivo por el que no se pudo leer la clave privada.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ErrorImportacion {
    /// El fichero está cifrado y no se ha dado la frase.
    NecesitaFrase,
    /// La frase dada no abre la clave.
    FraseIncorrecta,
    /// No es una clave admitida; el motivo es para la persona.
    Invalida(String),
}

fn parece_cifrada(contenido: &str) -> bool {
    contenido.contains("-----BEGIN ENCRYPTED PRIVATE KEY-----")
        || contenido.contains("Proc-Type: 4,ENCRYPTED")
        || contenido.contains("DEK-Info:")
}

fn tipo_de_private(clave: &ssh_key::PrivateKey) -> Result<(String, Option<u32>), String> {
    use ssh_key::private::KeypairData;
    match clave.key_data() {
        KeypairData::Ed25519(_) => Ok(("ed25519".to_string(), None)),
        KeypairData::Ecdsa(par) => {
            use ssh_key::EcdsaCurve;
            let tipo = match par.curve() {
                EcdsaCurve::NistP256 => "ecdsa-p256",
                EcdsaCurve::NistP384 => "ecdsa-p384",
                EcdsaCurve::NistP521 => "ecdsa-p521",
            };
            Ok((tipo.to_string(), None))
        }
        KeypairData::Rsa(_) => {
            let (_, bits) =
                tipo_y_bits_de_linea(&clave.public_key().to_openssh().map_err(|e| e.to_string())?)?;
            Ok(("rsa".to_string(), bits))
        }
        _ => Err("tipo de clave no admitido".to_string()),
    }
}

/// Lee un fichero de clave privada (OpenSSH o PEM) con o sin frase.
pub fn leer_clave(
    contenido: &str,
    frase: Option<&str>,
) -> Result<ClaveImportada, ErrorImportacion> {
    if contenido.contains('\0') || contenido.trim().is_empty() {
        return Err(ErrorImportacion::Invalida(
            "no es una clave privada OpenSSH ni PEM".to_string(),
        ));
    }
    let texto = contenido.trim();
    let privada = if texto.contains("-----BEGIN OPENSSH PRIVATE KEY-----") {
        let leida = ssh_key::PrivateKey::from_openssh(texto).map_err(|_| {
            ErrorImportacion::Invalida("no es una clave privada OpenSSH ni PEM".to_string())
        })?;
        if leida.is_encrypted() {
            let Some(frase) = frase else {
                return Err(ErrorImportacion::NecesitaFrase);
            };
            leida
                .decrypt(frase.as_bytes())
                .map_err(|_| ErrorImportacion::FraseIncorrecta)?
        } else {
            leida
        }
    } else {
        if !texto.contains("-----BEGIN ") {
            return Err(ErrorImportacion::Invalida(
                "no es una clave privada OpenSSH ni PEM".to_string(),
            ));
        }
        let cifrada = parece_cifrada(texto);
        if cifrada && frase.is_none() {
            return Err(ErrorImportacion::NecesitaFrase);
        }
        match decode_secret_key(texto, frase) {
            Ok(clave) => {
                if clave.is_encrypted() {
                    return Err(ErrorImportacion::NecesitaFrase);
                }
                clave
            }
            Err(_) if cifrada => return Err(ErrorImportacion::FraseIncorrecta),
            Err(_) => {
                return Err(ErrorImportacion::Invalida(
                    "no es una clave privada OpenSSH ni PEM".to_string(),
                ))
            }
        }
    };
    if privada.is_encrypted() {
        return Err(ErrorImportacion::NecesitaFrase);
    }
    let (tipo, bits) = tipo_de_private(&privada).map_err(ErrorImportacion::Invalida)?;
    if tipo == "rsa" {
        let Some(bits) = bits else {
            return Err(ErrorImportacion::Invalida(
                "RSA de 2048 a 4096 bits".to_string(),
            ));
        };
        if !(2048..=4096).contains(&bits) {
            return Err(ErrorImportacion::Invalida(
                "RSA de 2048 a 4096 bits".to_string(),
            ));
        }
    }
    let comentario = privada
        .comment()
        .as_str()
        .ok()
        .map(str::trim)
        .filter(|texto| !texto.is_empty())
        .map(str::to_string);
    let propuesto = comentario
        .clone()
        .unwrap_or_else(|| "importada".to_string());
    let linea_base = privada
        .public_key()
        .to_openssh()
        .map_err(|error| ErrorImportacion::Invalida(error.to_string()))?;
    let publica =
        cambiar_comentario(&linea_base, &propuesto).map_err(ErrorImportacion::Invalida)?;
    let llave = russh::keys::PublicKey::from_openssh(&publica)
        .map_err(|error| ErrorImportacion::Invalida(error.to_string()))?;
    let pkcs8 = encode_pkcs8(&privada).map_err(|error| {
        ErrorImportacion::Invalida(format!("la clave no se puede exportar a PKCS#8: {error}"))
    })?;
    let publica_spki = openssh_a_spki(&publica).map_err(ErrorImportacion::Invalida)?;
    Ok(ClaveImportada {
        tipo,
        bits,
        publica,
        huella: huella(&llave),
        pkcs8,
        publica_spki,
        comentario: Some(propuesto),
    })
}

#[cfg(test)]
mod pruebas {
    use super::*;

    // Claves de prueba generadas con ssh-keygen (sin datos reales).
    const ED25519_SIN_FRASE: &str = "-----BEGIN OPENSSH PRIVATE KEY-----
b3BlbnNzaC1rZXktdjEAAAAABG5vbmUAAAAEbm9uZQAAAAAAAAABAAAAMwAAAAtzc2gtZW
QyNTUxOQAAACAKRAW+8HVjdbK/TYTdquFHKvVhUFatwBVsKpO6HtjwvwAAAJAh6afpIemn
6QAAAAtzc2gtZWQyNTUxOQAAACAKRAW+8HVjdbK/TYTdquFHKvVhUFatwBVsKpO6Htjwvw
AAAEDckpOZ9WrXer4dAowm+92HmiTh27ivn/18XdQu9wmrcgpEBb7wdWN1sr9NhN2q4Ucq
9WFQVq3AFWwqk7oe2PC/AAAAC3BydWViYUBtYWdpAQI=
-----END OPENSSH PRIVATE KEY-----";

    const ECDSA_CON_FRASE: &str = "-----BEGIN OPENSSH PRIVATE KEY-----
b3BlbnNzaC1rZXktdjEAAAAACmFlczI1Ni1jdHIAAAAGYmNyeXB0AAAAGAAAABCUKI9SYt
MPascDLJ2mBCQ6AAAAIAAAAAEAAABoAAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIbmlz
dHAyNTYAAABBBKUXEA+S7S4AC2Aqi8RN+MuGGoWQY3FghLuWOzdpcA/jNgze79Xt+4Nntl
Ugm0dSo32dFqh+IKXwd6UzPGtpE1IAAACwbXRbRwuPz0c3sGteFISxyAC8XpOAiztWNxl6
MJxaUvSc1NTJfavZ3m4zUtudtPB6Hm9i2crHR8cHZXKxufEeL8AAA8tb54NbSjA5GeXNCA
6m68R1ly0vjAwqPH5A4xlWspG9k7pOZI+mTAXgozm5kEXp3XVNXyPObagIl0vCnRA61evH
/2HHkua5BjwSrt0KzVNNbxXLRGiKtYqc0c7yfs8jGCorTMvjENTVOsqEAJA=
-----END OPENSSH PRIVATE KEY-----";

    #[test]
    fn lee_ed25519_sin_frase_y_prepara_pkcs8() {
        let clave = leer_clave(ED25519_SIN_FRASE, None).expect("clave válida");
        assert_eq!(clave.tipo, "ed25519");
        assert_eq!(clave.bits, None);
        assert!(clave.publica.starts_with("ssh-ed25519 "));
        assert!(clave.huella.starts_with("SHA256:"));
        assert!(!clave.pkcs8.is_empty());
    }

    #[test]
    fn pide_frase_y_descifra_ecdsa() {
        assert_eq!(
            leer_clave(ECDSA_CON_FRASE, None).err().unwrap(),
            ErrorImportacion::NecesitaFrase
        );
        assert_eq!(
            leer_clave(ECDSA_CON_FRASE, Some("otra")).err().unwrap(),
            ErrorImportacion::FraseIncorrecta
        );
        let clave = leer_clave(ECDSA_CON_FRASE, Some("frase-de-prueba")).expect("clave válida");
        assert_eq!(clave.tipo, "ecdsa-p256");
        assert!(clave.publica.starts_with("ecdsa-sha2-nistp256 "));
        assert!(!clave.pkcs8.is_empty());
    }

    #[test]
    fn rechaza_texto_que_no_es_clave() {
        for texto in [
            "",
            "no es una clave",
            "-----BEGIN FOO-----\nabc\n-----END FOO-----",
        ] {
            assert!(matches!(
                leer_clave(texto, None),
                Err(ErrorImportacion::Invalida(_))
            ));
        }
    }
}
