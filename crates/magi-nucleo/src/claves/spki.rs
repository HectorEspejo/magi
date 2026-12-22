//! Convierte una clave pública X.509 SubjectPublicKeyInfo (DER), como la que
//! devuelve el Android Keystore, a línea OpenSSH. Admite Ed25519, ECDSA
//! P-256/P-384/P-521 y RSA (Fase 26).

use base64::engine::general_purpose::STANDARD;
use base64::Engine as _;
use russh::keys::PublicKey;

use super::comun::{escribir_cadena, Lector};

const OID_EC_PUBLICA: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01];
const OID_P256: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07];
const OID_P384: &[u8] = &[0x2b, 0x81, 0x04, 0x00, 0x22];
const OID_P521: &[u8] = &[0x2b, 0x81, 0x04, 0x00, 0x23];
const OID_ED25519: &[u8] = &[0x2b, 0x65, 0x70];
const OID_RSA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 0x01, 0x01, 0x01];

fn leer_oid<'a>(lector: &mut Lector<'a>, contexto: &str) -> Result<&'a [u8], String> {
    lector.leer(0x06, contexto)
}

fn punto_de_bitstring<'a>(bytes: &'a [u8], contexto: &str) -> Result<&'a [u8], String> {
    let Some((&sin_usar, resto)) = bytes.split_first() else {
        return Err(format!("{contexto}: falta el punto"));
    };
    if sin_usar != 0 {
        return Err(format!("{contexto}: bits sin usar distintos de cero"));
    }
    Ok(resto)
}

fn escribir_mpint(salida: &mut Vec<u8>, entero_der: &[u8]) -> Result<(), String> {
    if entero_der.is_empty() {
        return Err("clave RSA: entero vacío".to_string());
    }
    if entero_der[0] & 0x80 != 0 {
        return Err("clave RSA: entero negativo".to_string());
    }
    let mut bytes = entero_der;
    while bytes.len() > 1 && bytes[0] == 0 {
        bytes = &bytes[1..];
    }
    if bytes.iter().all(|byte| *byte == 0) {
        return Err("clave RSA: entero a cero".to_string());
    }
    let mut valor = Vec::with_capacity(bytes.len() + 1);
    if bytes[0] & 0x80 != 0 {
        valor.push(0);
    }
    valor.extend_from_slice(bytes);
    escribir_cadena(salida, &valor);
    Ok(())
}

/// Convierte una SPKI DER en línea OpenSSH con el comentario dado.
pub fn spki_a_openssh(spki: &[u8], comentario: &str) -> Result<String, String> {
    let mut lector = Lector::nuevo(spki);
    let secuencia = lector.leer(0x30, "clave X.509")?;
    lector.terminar("clave X.509")?;
    let mut interior = Lector::nuevo(secuencia);
    let algoritmo = interior.leer(0x30, "clave X.509: algoritmo")?;
    let bits = interior.leer(0x03, "clave X.509: clave pública")?;
    interior.terminar("clave X.509")?;
    let mut alg = Lector::nuevo(algoritmo);
    let oid = leer_oid(&mut alg, "clave X.509: OID de algoritmo")?;
    let blob = if oid == OID_ED25519 {
        let _ = alg.terminar("clave X.509: algoritmo Ed25519");
        let clave = punto_de_bitstring(bits, "clave Ed25519")?;
        if clave.len() != 32 {
            return Err("clave X.509: Ed25519 debe tener 32 bytes".to_string());
        }
        let mut blob = Vec::new();
        escribir_cadena(&mut blob, b"ssh-ed25519");
        escribir_cadena(&mut blob, clave);
        blob
    } else if oid == OID_EC_PUBLICA {
        let curva_oid = leer_oid(&mut alg, "clave X.509: OID de curva")?;
        alg.terminar("clave X.509: algoritmo EC")?;
        let (algoritmo_ssh, curva, longitud) = if curva_oid == OID_P256 {
            ("ecdsa-sha2-nistp256", "nistp256", 65usize)
        } else if curva_oid == OID_P384 {
            ("ecdsa-sha2-nistp384", "nistp384", 97)
        } else if curva_oid == OID_P521 {
            ("ecdsa-sha2-nistp521", "nistp521", 133)
        } else {
            return Err("clave X.509: curva elíptica no admitida".to_string());
        };
        let punto = punto_de_bitstring(bits, "clave EC")?;
        if punto.len() != longitud || punto.first() != Some(&0x04) {
            return Err("clave X.509: punto EC no es sin comprimir de la curva".to_string());
        }
        let mut blob = Vec::new();
        escribir_cadena(&mut blob, algoritmo_ssh.as_bytes());
        escribir_cadena(&mut blob, curva.as_bytes());
        escribir_cadena(&mut blob, punto);
        blob
    } else if oid == OID_RSA {
        // Parámetros NULL opcionales.
        if alg.terminar("clave X.509: algoritmo RSA").is_err() {
            let _ = alg.leer(0x05, "clave X.509: parámetros RSA")?;
            alg.terminar("clave X.509: algoritmo RSA")?;
        }
        let rsa = punto_de_bitstring(bits, "clave RSA")?;
        let mut lector_rsa = Lector::nuevo(rsa);
        let secuencia_rsa = lector_rsa.leer(0x30, "clave RSA")?;
        lector_rsa.terminar("clave RSA")?;
        let mut rsa_interior = Lector::nuevo(secuencia_rsa);
        let modulo = rsa_interior.leer(0x02, "clave RSA: módulo")?;
        let exponente = rsa_interior.leer(0x02, "clave RSA: exponente")?;
        rsa_interior.terminar("clave RSA")?;
        let mut blob = Vec::new();
        escribir_cadena(&mut blob, b"ssh-rsa");
        escribir_mpint(&mut blob, exponente)?;
        escribir_mpint(&mut blob, modulo)?;
        blob
    } else {
        return Err("clave X.509: tipo de clave no admitido".to_string());
    };
    // Se valida con el lector de OpenSSH del núcleo y se guarda el comentario.
    let linea = format!("{} {}", algoritmo_de_blob(&blob)?, STANDARD.encode(&blob));
    let mut publica = PublicKey::from_openssh(&linea)
        .map_err(|error| format!("clave X.509 a OpenSSH no válida: {error}"))?;
    publica.set_comment(comentario.to_string());
    publica
        .to_openssh()
        .map_err(|error| format!("escribiendo la clave OpenSSH: {error}"))
}

fn algoritmo_de_blob(blob: &[u8]) -> Result<String, String> {
    if blob.len() < 4 {
        return Err("blob OpenSSH vacío".to_string());
    }
    let longitud = u32::from_be_bytes([blob[0], blob[1], blob[2], blob[3]]) as usize;
    if blob.len() < 4 + longitud {
        return Err("blob OpenSSH truncado".to_string());
    }
    std::str::from_utf8(&blob[4..4 + longitud])
        .map(str::to_string)
        .map_err(|_| "algoritmo OpenSSH no UTF-8".to_string())
}

/// Línea OpenSSH con el comentario cambiado, conservando tipo y clave.
pub fn cambiar_comentario(linea: &str, comentario: &str) -> Result<String, String> {
    let mut publica = PublicKey::from_openssh(linea.trim())
        .map_err(|error| format!("clave pública no válida: {error}"))?;
    publica.set_comment(comentario.to_string());
    publica
        .to_openssh()
        .map_err(|error| format!("escribiendo la clave pública: {error}"))
}

/// Tipo de clave del móvil (`ed25519`, `ecdsa-p256`…) y bits RSA a partir de
/// una línea OpenSSH pública.
pub fn tipo_y_bits_de_linea(linea: &str) -> Result<(String, Option<u32>), String> {
    let publica = PublicKey::from_openssh(linea.trim())
        .map_err(|error| format!("clave pública no válida: {error}"))?;
    Ok(match publica.key_data() {
        russh::keys::ssh_key::public::KeyData::Ed25519(_) => ("ed25519".to_string(), None),
        russh::keys::ssh_key::public::KeyData::Ecdsa(clave) => {
            use russh::keys::ssh_key::EcdsaCurve;
            let tipo = match clave.curve() {
                EcdsaCurve::NistP256 => "ecdsa-p256",
                EcdsaCurve::NistP384 => "ecdsa-p384",
                EcdsaCurve::NistP521 => "ecdsa-p521",
            };
            (tipo.to_string(), None)
        }
        russh::keys::ssh_key::public::KeyData::Rsa(clave) => {
            ("rsa".to_string(), Some(clave.key_size()))
        }
        _ => return Err("tipo de clave no admitido para el móvil".to_string()),
    })
}

/// Algoritmo SSH de firma según el tipo de clave y el hash pedido (RSA).
pub fn algoritmo_de_firma(
    tipo: &str,
    hash_rsa: Option<&str>,
) -> Result<(&'static str, usize), String> {
    match tipo {
        "ed25519" => Ok(("ssh-ed25519", 64)),
        "ecdsa-p256" => Ok(("ecdsa-sha2-nistp256", 32)),
        "ecdsa-p384" => Ok(("ecdsa-sha2-nistp384", 48)),
        "ecdsa-p521" => Ok(("ecdsa-sha2-nistp521", 66)),
        "rsa" => match hash_rsa {
            Some("sha2-512") | Some("sha512") => Ok(("rsa-sha2-512", 0)),
            _ => Ok(("rsa-sha2-256", 0)),
        },
        otro => Err(format!("tipo de clave del móvil desconocido: {otro}")),
    }
}

fn der_longitud(longitud: usize, salida: &mut Vec<u8>) {
    if longitud < 0x80 {
        salida.push(longitud as u8);
        return;
    }
    let mut bytes = Vec::new();
    let mut valor = longitud;
    while valor > 0 {
        bytes.push((valor & 0xff) as u8);
        valor >>= 8;
    }
    bytes.reverse();
    salida.push(0x80 | bytes.len() as u8);
    salida.extend_from_slice(&bytes);
}

fn der_tlv(etiqueta: u8, contenido: &[u8]) -> Vec<u8> {
    let mut salida = vec![etiqueta];
    der_longitud(contenido.len(), &mut salida);
    salida.extend_from_slice(contenido);
    salida
}

fn der_secuencia(partes: &[Vec<u8>]) -> Vec<u8> {
    let mut contenido = Vec::new();
    for parte in partes {
        contenido.extend_from_slice(parte);
    }
    der_tlv(0x30, &contenido)
}

fn der_entero(bytes: &[u8]) -> Result<Vec<u8>, String> {
    if bytes.is_empty() {
        return Err("clave RSA: entero vacío".to_string());
    }
    let mut resto = bytes;
    if resto[0] & 0x80 != 0 {
        return Err("clave RSA: entero negativo".to_string());
    }
    while resto.len() > 1 && resto[0] == 0 {
        resto = &resto[1..];
    }
    if resto.iter().all(|byte| *byte == 0) {
        return Err("clave RSA: entero a cero".to_string());
    }
    let mut contenido = Vec::with_capacity(resto.len() + 1);
    if resto[0] & 0x80 != 0 {
        contenido.push(0);
    }
    contenido.extend_from_slice(resto);
    Ok(der_tlv(0x02, &contenido))
}

fn leer_cadena_ssh<'a>(
    datos: &'a [u8],
    pos: &mut usize,
    contexto: &str,
) -> Result<&'a [u8], String> {
    if datos.len().saturating_sub(*pos) < 4 {
        return Err(format!("{contexto}: falta longitud"));
    }
    let longitud = u32::from_be_bytes([
        datos[*pos],
        datos[*pos + 1],
        datos[*pos + 2],
        datos[*pos + 3],
    ]) as usize;
    *pos += 4;
    if datos.len().saturating_sub(*pos) < longitud {
        return Err(format!("{contexto}: datos incompletos"));
    }
    let valor = &datos[*pos..*pos + longitud];
    *pos += longitud;
    Ok(valor)
}

/// Convierte una línea OpenSSH pública a X.509 SubjectPublicKeyInfo (DER),
/// para que el Keystore de Android pueda guardar la clave importada con su
/// certificado autofirmado (Fase 26).
pub fn openssh_a_spki(linea: &str) -> Result<Vec<u8>, String> {
    let mut palabras = linea.split_whitespace();
    let algoritmo = palabras
        .next()
        .ok_or_else(|| "clave pública vacía".to_string())?;
    let base64 = palabras
        .next()
        .ok_or_else(|| "clave pública sin datos".to_string())?;
    let blob = STANDARD
        .decode(base64)
        .map_err(|error| format!("clave pública base64 no válida: {error}"))?;
    let mut pos = 0usize;
    let tipo = leer_cadena_ssh(&blob, &mut pos, "clave pública")?;
    let tipo = std::str::from_utf8(tipo).map_err(|_| "algoritmo no UTF-8".to_string())?;
    if tipo != algoritmo {
        return Err("el algoritmo de la línea no coincide con su contenido".to_string());
    }
    let spki = match tipo {
        "ssh-ed25519" => {
            let clave = leer_cadena_ssh(&blob, &mut pos, "clave Ed25519")?;
            if clave.len() != 32 {
                return Err("clave Ed25519 de longitud no válida".to_string());
            }
            let algoritmo = der_secuencia(&[der_tlv(0x06, OID_ED25519)]);
            let mut punto = vec![0u8];
            punto.extend_from_slice(clave);
            der_secuencia(&[algoritmo, der_tlv(0x03, &punto)])
        }
        "ecdsa-sha2-nistp256" | "ecdsa-sha2-nistp384" | "ecdsa-sha2-nistp521" => {
            let curva = leer_cadena_ssh(&blob, &mut pos, "clave ECDSA: curva")?;
            let punto = leer_cadena_ssh(&blob, &mut pos, "clave ECDSA: punto")?;
            let (oid, esperada) = match tipo {
                "ecdsa-sha2-nistp384" => (OID_P384, b"nistp384".as_slice()),
                "ecdsa-sha2-nistp521" => (OID_P521, b"nistp521".as_slice()),
                _ => (OID_P256, b"nistp256".as_slice()),
            };
            if curva != esperada {
                return Err("curva ECDSA incoherente".to_string());
            }
            if punto.len()
                != match tipo {
                    "ecdsa-sha2-nistp384" => 97,
                    "ecdsa-sha2-nistp521" => 133,
                    _ => 65,
                }
                || punto.first() != Some(&0x04)
            {
                return Err("punto ECDSA no válido".to_string());
            }
            let algoritmo = der_secuencia(&[der_tlv(0x06, OID_EC_PUBLICA), der_tlv(0x06, oid)]);
            let mut datos = vec![0u8];
            datos.extend_from_slice(punto);
            der_secuencia(&[algoritmo, der_tlv(0x03, &datos)])
        }
        "ssh-rsa" => {
            let exponente = leer_cadena_ssh(&blob, &mut pos, "clave RSA: exponente")?;
            let modulo = leer_cadena_ssh(&blob, &mut pos, "clave RSA: módulo")?;
            let entero_e = der_entero(exponente)?;
            let entero_n = der_entero(modulo)?;
            let clave_rsa = der_secuencia(&[entero_n, entero_e]);
            let algoritmo = der_secuencia(&[der_tlv(0x06, OID_RSA), der_tlv(0x05, &[])]);
            let mut datos = vec![0u8];
            datos.extend_from_slice(&clave_rsa);
            der_secuencia(&[algoritmo, der_tlv(0x03, &datos)])
        }
        otro => return Err(format!("tipo de clave no admitido: {otro}")),
    };
    if pos != blob.len() {
        return Err("clave pública con datos sobrantes".to_string());
    }
    Ok(spki)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::claves::comun::vectores;

    #[test]
    fn convierte_p256_igual_que_la_funcion_de_la_f11() {
        let spki = vectores::de_hex(vectores::SPKI_HEX);
        let linea = spki_a_openssh(&spki, "magi@prueba").expect("SPKI válido");
        assert_eq!(linea, vectores::LINEA);
    }

    #[test]
    fn convierte_openssh_a_spki_de_vuelta() {
        let spki = vectores::de_hex(vectores::SPKI_HEX);
        assert_eq!(openssh_a_spki(vectores::LINEA).expect("SPKI"), spki);
    }

    #[test]
    fn cambiar_comentario_conserva_la_clave() {
        let nueva = cambiar_comentario(vectores::LINEA, "trabajo").expect("válida");
        assert!(nueva.ends_with(" trabajo"));
        assert!(nueva.starts_with("ecdsa-sha2-nistp256 "));
    }
}
