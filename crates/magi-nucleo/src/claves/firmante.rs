//! Firmante inyectable: la clave del móvil nunca está en la memoria del
//! proceso. El núcleo pide la clave pública y las firmas a la plataforma
//! (Android Keystore en el móvil; en el escritorio no se usa).
//!
//! Desde la Fase 26 admite varias claves por alias y varios tipos (Ed25519,
//! ECDSA P-256/P-384/P-521 y RSA). Los métodos de la Fase 11 se conservan para
//! la clave heredada y los dobles antiguos.

/// Servicio de firma con una clave que no está en memoria.
pub trait Firmante: Send + Sync {
    /// Clave pública en formato X.509 SubjectPublicKeyInfo (DER) de la clave
    /// heredada de la Fase 11.
    fn clave_publica_x509(&self) -> Result<Vec<u8>, String>;

    /// Firma SHA256withECDSA de los datos; devuelve la firma en DER. Es la
    /// firma de la clave heredada de la Fase 11.
    fn firmar(&self, datos: &[u8]) -> Result<Vec<u8>, String>;

    /// ¿El Keystore de este móvil crea e importa claves Ed25519?
    fn admite_ed25519(&self) -> bool {
        false
    }

    /// Crea una clave en el Keystore y devuelve su pública X.509 (DER).
    fn crear(&self, _alias: &str, _tipo: &str) -> Result<Vec<u8>, String> {
        Err("este firmante no crea claves".to_string())
    }

    /// Importa una clave PKCS#8 al Keystore. `NoAdmitido` (texto legible) si
    /// el Keystore la rechaza.
    fn importar(
        &self,
        _alias: &str,
        _tipo: &str,
        _pkcs8: &[u8],
        _publica_spki: &[u8],
    ) -> Result<(), String> {
        Err("este firmante no importa claves".to_string())
    }

    /// Firma datos con la clave del alias y el algoritmo SSH indicado
    /// (`ecdsa-sha2-nistp256`, `rsa-sha2-256`, `ssh-ed25519`…). Devuelve la
    /// firma en bruto: DER para ECDSA y bytes tal cual para RSA y Ed25519.
    fn firmar_alias(
        &self,
        _alias: &str,
        _algoritmo: &str,
        datos: &[u8],
    ) -> Result<Vec<u8>, String> {
        self.firmar(datos)
    }

    /// Borra una clave del Keystore por alias.
    fn borrar_clave(&self, _alias: &str) -> Result<(), String> {
        Err("este firmante no borra claves".to_string())
    }

    /// Dónde vive la privada: `strongbox` o `tee`.
    fn seguridad(&self, _alias: &str) -> String {
        "tee".to_string()
    }

    /// Alias de la clave heredada de la Fase 11 en el Keystore.
    fn alias_legado(&self) -> String {
        "magi-clave-movil".to_string()
    }

    /// Borra la clave heredada (solo para «borrar todos los datos»).
    fn olvidar_clave(&self) -> Result<(), String> {
        Ok(())
    }
}
