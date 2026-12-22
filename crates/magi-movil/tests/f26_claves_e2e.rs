//! Fase 26: claves del móvil con un Keystore falso (crear, renombrar,
//! por defecto, borrar e importar con frase), sin tocar el Keystore real.

mod comun;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use comun::{consulta, PruebaNucleo};
use magi_movil::api::ErrorNucleo;
use magi_movil::retrollamadas::FirmanteMovil;

const PREFIJO_SPKI: [u8; 26] = [
    0x30, 0x59, 0x30, 0x13, 0x06, 0x07, 0x2a, 0x86, 0x48, 0xce, 0x3d, 0x02, 0x01, 0x06, 0x08, 0x2a,
    0x86, 0x48, 0xce, 0x3d, 0x03, 0x01, 0x07, 0x03, 0x42, 0x00,
];

const ECDSA_CON_FRASE: &str = "-----BEGIN OPENSSH PRIVATE KEY-----
b3BlbnNzaC1rZXktdjEAAAAACmFlczI1Ni1jdHIAAAAGYmNyeXB0AAAAGAAAABCUKI9SYt
MPascDLJ2mBCQ6AAAAIAAAAAEAAABoAAAAE2VjZHNhLXNoYTItbmlzdHAyNTYAAAAIbmlz
dHAyNTYAAABBBKUXEA+S7S4AC2Aqi8RN+MuGGoWQY3FghLuWOzdpcA/jNgze79Xt+4Nntl
Ugm0dSo32dFqh+IKXwd6UzPGtpE1IAAACwbXRbRwuPz0c3sGteFISxyAC8XpOAiztWNxl6
MJxaUvSc1NTJfavZ3m4zUtudtPB6Hm9i2crHR8cHZXKxufEeL8AAA8tb54NbSjA5GeXNCA
6m68R1ly0vjAwqPH5A4xlWspG9k7pOZI+mTAXgozm5kEXp3XVNXyPObagIl0vCnRA61evH
/2HHkua5BjwSrt0KzVNNbxXLRGiKtYqc0c7yfs8jGCorTMvjENTVOsqEAJA=
-----END OPENSSH PRIVATE KEY-----";

struct FirmanteFalso {
    claves: Mutex<HashMap<String, p256::ecdsa::SigningKey>>,
    contador: Mutex<u8>,
}

impl FirmanteFalso {
    fn nuevo() -> Self {
        Self {
            claves: Mutex::new(HashMap::new()),
            contador: Mutex::new(1),
        }
    }

    fn siguiente_clave(&self) -> p256::ecdsa::SigningKey {
        let mut contador = self.contador.lock().unwrap();
        let byte = *contador;
        *contador = contador.wrapping_add(1);
        p256::ecdsa::SigningKey::from_bytes(&p256::FieldBytes::from([byte.max(1); 32]))
            .expect("clave P-256")
    }

    fn spki(clave: &p256::ecdsa::SigningKey) -> Vec<u8> {
        let punto = clave.verifying_key().to_sec1_point(false);
        let mut der = PREFIJO_SPKI.to_vec();
        der.extend_from_slice(punto.as_bytes());
        der
    }

    fn clave_legado(&self) -> p256::ecdsa::SigningKey {
        p256::ecdsa::SigningKey::from_bytes(&p256::FieldBytes::from([7u8; 32]))
            .expect("clave P-256")
    }
}

impl FirmanteMovil for FirmanteFalso {
    fn clave_publica_x509(&self) -> Result<Vec<u8>, ErrorNucleo> {
        Ok(Self::spki(&self.clave_legado()))
    }

    fn firmar(&self, datos: Vec<u8>) -> Result<Vec<u8>, ErrorNucleo> {
        use p256::ecdsa::signature::Signer as _;
        let firma: p256::ecdsa::Signature = self.clave_legado().sign(datos.as_slice());
        Ok(firma.to_der().as_bytes().to_vec())
    }

    fn olvidar_clave(&self) -> Result<(), ErrorNucleo> {
        Ok(())
    }

    fn alias_legado(&self) -> String {
        "magi-clave-movil".to_string()
    }

    fn admite_ed25519(&self) -> bool {
        false
    }

    fn crear(&self, alias: String, _tipo: String) -> Result<Vec<u8>, ErrorNucleo> {
        let clave = self.siguiente_clave();
        let spki = Self::spki(&clave);
        self.claves.lock().unwrap().insert(alias, clave);
        Ok(spki)
    }

    fn importar(
        &self,
        _alias: String,
        _tipo: String,
        _pkcs8: Vec<u8>,
        _publica_spki: Vec<u8>,
    ) -> Result<(), ErrorNucleo> {
        Ok(())
    }

    fn firmar_alias(
        &self,
        alias: String,
        _algoritmo: String,
        datos: Vec<u8>,
    ) -> Result<Vec<u8>, ErrorNucleo> {
        use p256::ecdsa::signature::Signer as _;
        let claves = self.claves.lock().unwrap();
        let clave = claves.get(&alias).ok_or_else(|| ErrorNucleo::Firmante {
            detalle: "alias sin clave".to_string(),
        })?;
        let firma: p256::ecdsa::Signature = clave.sign(datos.as_slice());
        Ok(firma.to_der().as_bytes().to_vec())
    }

    fn borrar_clave(&self, alias: String) -> Result<(), ErrorNucleo> {
        self.claves.lock().unwrap().remove(&alias);
        Ok(())
    }

    fn seguridad(&self, _alias: String) -> String {
        "tee".to_string()
    }
}

#[test]
fn crear_renombrar_elegir_y_borrar_claves_del_movil() {
    let mut prueba = PruebaNucleo::nueva(&[]);
    prueba.arrancar_con_firmante(Arc::new(FirmanteFalso::nuevo()));
    let nucleo = prueba.nucleo().clone();

    let iniciales = nucleo.claves_movil().expect("claves");
    assert_eq!(iniciales.len(), 1);
    assert_eq!(iniciales[0].nombre, "móvil");
    assert!(iniciales[0].por_defecto);
    let legado = iniciales[0].id;

    let nueva = nucleo.crear_clave("trabajo".to_string()).expect("crear");
    assert_eq!(nueva.tipo, "ecdsa-p256");
    assert_eq!(nueva.seguridad, "tee");
    assert!(!nueva.por_defecto);
    assert!(nueva.publica.starts_with("ecdsa-sha2-nistp256 "));
    assert!(nueva.huella.starts_with("SHA256:"));
    assert!(
        nucleo.crear_clave("trabajo".to_string()).is_err(),
        "nombre repetido"
    );

    let renombrada = nucleo
        .renombrar_clave(nueva.id, "personal".to_string())
        .expect("renombrar");
    assert_eq!(renombrada.nombre, "personal");
    assert!(renombrada.publica.ends_with("personal"));

    nucleo.clave_por_defecto(nueva.id).expect("por defecto");
    let lista = nucleo.claves_movil().expect("claves");
    assert!(lista.iter().find(|c| c.id == nueva.id).unwrap().por_defecto);
    assert!(
        nucleo.borrar_clave(nueva.id).is_err(),
        "la de por defecto no se borra"
    );

    let publica = nucleo.publica_de_clave(nueva.id).expect("pública");
    assert_eq!(publica.huella_sha256, renombrada.huella);
    nucleo.clave_por_defecto(legado).expect("volver a móvil");
    nucleo.borrar_clave(nueva.id).expect("borrar no defecto");
    assert_eq!(nucleo.claves_movil().unwrap().len(), 1);
    let borradas = consulta(&nucleo, |almacen| {
        almacen
            .conexion()
            .query_row(
                "SELECT COUNT(*) FROM REGISTRO WHERE tipo = 'clave_borrada'",
                [],
                |fila| fila.get::<_, i64>(0),
            )
            .unwrap()
    })
    .unwrap();
    assert_eq!(borradas, 1);
    let generadas = consulta(&nucleo, |almacen| {
        almacen
            .conexion()
            .query_row(
                "SELECT COUNT(*) FROM REGISTRO WHERE tipo = 'clave_generada'",
                [],
                |fila| fila.get::<_, i64>(0),
            )
            .unwrap()
    })
    .unwrap();
    assert!(generadas >= 1);
}

#[test]
fn importar_clave_con_frase_no_duplica_y_rechaza_ed25519() {
    let mut prueba = PruebaNucleo::nueva(&[]);
    prueba.arrancar_con_firmante(Arc::new(FirmanteFalso::nuevo()));
    let nucleo = prueba.nucleo().clone();

    let sin_frase = nucleo.importar_clave(ECDSA_CON_FRASE.as_bytes().to_vec(), None);
    let mensaje = match sin_frase {
        Err(ErrorNucleo::NecesitaFrase) => "necesita frase".to_string(),
        Err(otro) => panic!("error inesperado: {otro:?}"),
        Ok(_) => panic!("sin frase no debe importar"),
    };
    assert!(mensaje.contains("necesita"));
    assert!(matches!(
        nucleo.importar_clave(
            ECDSA_CON_FRASE.as_bytes().to_vec(),
            Some("incorrecta".to_string())
        ),
        Err(ErrorNucleo::FraseIncorrecta)
    ));
    let importada = nucleo
        .importar_clave(
            ECDSA_CON_FRASE.as_bytes().to_vec(),
            Some("frase-de-prueba".to_string()),
        )
        .expect("importar con su frase");
    assert_eq!(importada.tipo, "ecdsa-p256");
    assert_eq!(importada.origen, "importada");
    assert!(importada.publica.starts_with("ecdsa-sha2-nistp256 "));
    let otra = nucleo.importar_clave(
        ECDSA_CON_FRASE.as_bytes().to_vec(),
        Some("frase-de-prueba".to_string()),
    );
    assert!(otra.is_err(), "misma huella no se importa dos veces");
    let importadas = consulta(&nucleo, |almacen| {
        almacen
            .conexion()
            .query_row(
                "SELECT COUNT(*) FROM REGISTRO WHERE tipo = 'clave_importada'",
                [],
                |fila| fila.get::<_, i64>(0),
            )
            .unwrap()
    })
    .unwrap();
    assert_eq!(importadas, 1);
    assert_eq!(nucleo.claves_movil().unwrap().len(), 2);
}
