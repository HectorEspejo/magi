//! Contenido de un aviso UnifiedPush (Fase 27, §5.4 del informe): un código
//! opaco que solo lleva tipo, uuid de ficha, hora del host y, al terminar, el
//! código de salida. Nunca nombres, hosts ni salida del remoto (T189).

/// Tope de bytes de un contenido que se acepta.
pub const MAXIMO_CONTENIDO: usize = 128;

/// Tipo de aviso recibido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TipoAviso {
    /// Campana en una sesión con ficha: pide atención.
    Atencion,
    /// El comando de la sesión terminó con código.
    Fin,
    /// Aviso de prueba de «Probar avisos».
    Prueba,
}

/// Contenido válido de un aviso de MAGI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AvisoEntrante {
    pub tipo: TipoAviso,
    /// uuid de la ficha (o nonce en una prueba).
    pub ficha: String,
    /// Segundos Unix del host que lo mandó.
    pub hora: i64,
    /// Código de salida, solo en `Fin`.
    pub salida: Option<u32>,
}

impl AvisoEntrante {
    /// Texto que se reconoce como aviso propio del responsable, nunca una
    /// cadena arbitraria del remoto.
    #[must_use]
    pub fn es_de_magi(&self) -> bool {
        matches!(
            self.tipo,
            TipoAviso::Atencion | TipoAviso::Fin | TipoAviso::Prueba
        )
    }
}

fn es_hex_o_guion(texto: &str) -> bool {
    !texto.is_empty() && texto.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

/// `magi1 a|f|p <ficha> <hora> [<código>]`, con la ficha/nonce de 8 a 36
/// caracteres hexadecimales o guiones y los números sin signo. Devuelve `None`
/// si no es un aviso de MAGI o no cumple el formato.
#[must_use]
pub fn parsear(contenido: &str) -> Option<AvisoEntrante> {
    let contenido = contenido.trim();
    if contenido.is_empty() || contenido.len() > MAXIMO_CONTENIDO {
        return None;
    }
    let mut partes = contenido.split(' ');
    if partes.next()? != "magi1" {
        return None;
    }
    let tipo = match partes.next()? {
        "a" => TipoAviso::Atencion,
        "f" => TipoAviso::Fin,
        "p" => TipoAviso::Prueba,
        _ => return None,
    };
    let ficha = partes.next()?;
    if !(8..=36).contains(&ficha.len()) || !es_hex_o_guion(ficha) {
        return None;
    }
    let hora_texto = partes.next()?;
    if hora_texto.is_empty()
        || hora_texto.len() > 12
        || !hora_texto.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    let hora: i64 = hora_texto.parse().ok()?;
    let salida = match (tipo == TipoAviso::Fin, partes.next(), partes.next()) {
        (_, None, None) => None,
        (true, Some(codigo), None) => {
            if codigo.is_empty() || codigo.len() > 3 || !codigo.bytes().all(|b| b.is_ascii_digit())
            {
                return None;
            }
            Some(codigo.parse::<u32>().ok()?)
        }
        _ => return None,
    };
    Some(AvisoEntrante {
        tipo,
        ficha: ficha.to_string(),
        hora,
        salida,
    })
}

#[must_use]
pub fn contenido_atencion(ficha: &str, hora: i64) -> String {
    format!("magi1 a {ficha} {hora}")
}

#[must_use]
pub fn contenido_fin(ficha: &str, hora: i64, codigo: i32) -> String {
    format!("magi1 f {ficha} {hora} {codigo}")
}

#[must_use]
pub fn contenido_prueba(nonce: &str, hora: i64) -> String {
    format!("magi1 p {nonce} {hora}")
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn reconoce_los_tres_tipos_y_rechaza_lo_ajeno() {
        assert_eq!(
            parsear("magi1 a 12345678-1234-4123-8123-123456789abc 1700000000"),
            Some(AvisoEntrante {
                tipo: TipoAviso::Atencion,
                ficha: "12345678-1234-4123-8123-123456789abc".to_string(),
                hora: 1_700_000_000,
                salida: None,
            })
        );
        assert_eq!(
            parsear("magi1 f 12345678-1234-4123-8123-123456789abc 1700000000 1"),
            Some(AvisoEntrante {
                tipo: TipoAviso::Fin,
                ficha: "12345678-1234-4123-8123-123456789abc".to_string(),
                hora: 1_700_000_000,
                salida: Some(1),
            })
        );
        assert!(matches!(
            parsear("magi1 p deadbeef 12").map(|aviso| aviso.tipo),
            Some(TipoAviso::Prueba)
        ));
        for ajeno in [
            "",
            "hola",
            "hello 1",
            "magi1 x deadbeef 1",
            "magi1 a corto 1",
            "magi1 a deadbeef x",
            "magi1 a deadbeef 1 2",
            "magi1 f deadbeef 1 x",
            "magi1 a deadbeef 1 2 3",
            "magi1 a 'deadbeef' 1",
            "magi1 a deadbeef 9999999999999",
        ] {
            assert!(parsear(ajeno).is_none(), "{ajeno:?}");
        }
    }

    #[test]
    fn los_contenidos_que_se_arman_se_vuelven_a_leer() {
        let uno = contenido_atencion("deadbeef", 42);
        assert_eq!(parsear(&uno).unwrap().tipo, TipoAviso::Atencion);
        let dos = contenido_fin("deadbeef", 42, 255);
        assert_eq!(parsear(&dos).unwrap().salida, Some(255));
        let tres = contenido_prueba("0a1b2c3d", 42);
        assert_eq!(parsear(&tres).unwrap().ficha, "0a1b2c3d");
    }
}
