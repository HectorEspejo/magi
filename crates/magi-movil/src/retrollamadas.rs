//! Retrollamadas que implementa Kotlin (informe §5.2).
//!
//! Son interfaces foreign (las implementa la app, no Rust): la carpeta por SAF,
//! el llavero con AES-GCM sobre el Keystore, el firmante de la clave del móvil
//! y el oyente que pinta pantallas y listas completas en Compose. El núcleo las
//! recibe una sola vez en Nucleo::iniciar.

use crate::api::{
    AccionServicioMovil, EjecucionMovil, ErrorNucleo, EstadoLogs, EstadoSincronizacion, HostFlota,
    Pantalla, PeticionDialogo, ResultadoServicioMovil, Sesion, TunelVivo,
};

/// Fichero de la carpeta compartida tal como lo lista SAF (informe §5.2):
/// nombre, tamaño y fecha de modificación.
#[derive(Debug, Clone, uniffi::Record)]
pub struct FicheroCarpeta {
    pub nombre: String,
    pub tamano: u64,
    /// Fecha de modificación (epoch en segundos).
    pub modificado_en: i64,
}

/// Carpeta compartida por SAF. La app la implementa con DocumentsContract
/// sobre el árbol elegido, con permiso persistente solo de lectura.
#[uniffi::export(foreign)]
pub trait CarpetaMovil: Send + Sync {
    /// Lista los ficheros de la carpeta (la app filtra a magi-<uuid>.age).
    fn listar(&self) -> Result<Vec<FicheroCarpeta>, ErrorNucleo>;

    /// Lee un fichero de la carpeta, como mucho maximo bytes.
    fn leer(&self, nombre: String, maximo: u64) -> Result<Vec<u8>, ErrorNucleo>;

    /// ¿El permiso SAF actual incluye escritura?
    fn puede_escribir(&self) -> bool;

    /// Escribe el fichero propio (`nombre` = magi-<uuid>.age) de forma atómica:
    /// la app usa un temporal con un nombre que no casa con magi-<uuid>.age y
    /// luego sustituye. Nunca escribe el fichero de otro equipo.
    fn escribir_propio(&self, nombre: String, bytes: Vec<u8>) -> Result<(), ErrorNucleo>;

    /// Borra el fichero propio (nunca el de otro equipo). No falla si no está.
    fn borrar_propio(&self, nombre: String) -> Result<(), ErrorNucleo>;
}

/// Llavero del móvil: ficheros cifrados con AES-256-GCM y una clave del
/// Keystore. Guarda la clave de sincronización (y la anterior) y las
/// contraseñas de host, nunca en magi.db ni en DataStore.
#[uniffi::export(foreign)]
pub trait LlaveroMovil: Send + Sync {
    /// Lee un secreto; None si no existe.
    fn leer(&self, clave: String) -> Result<Option<Vec<u8>>, ErrorNucleo>;

    /// Guarda un secreto (los bytes viajan ya cifrados por la app).
    fn guardar(&self, clave: String, secreto: Vec<u8>) -> Result<(), ErrorNucleo>;

    /// Borra un secreto; no falla si no existía.
    fn borrar(&self, clave: String) -> Result<(), ErrorNucleo>;
}

/// Firmante de las claves del móvil: las privadas viven en el Android Keystore
/// y nunca salen de él (Fase 26). Los métodos de la Fase 11 (`clave_publica_x509`,
/// `firmar`, `olvidar_clave`) se conservan para la clave heredada.
#[uniffi::export(foreign)]
pub trait FirmanteMovil: Send + Sync {
    /// Clave pública X.509 (DER) de la clave heredada de la Fase 11.
    fn clave_publica_x509(&self) -> Result<Vec<u8>, ErrorNucleo>;

    /// Firma SHA256withECDSA de la clave heredada; devuelve la firma DER.
    fn firmar(&self, datos: Vec<u8>) -> Result<Vec<u8>, ErrorNucleo>;

    /// Borra del Keystore la clave heredada (solo para «borrar todos los datos»).
    fn olvidar_clave(&self) -> Result<(), ErrorNucleo>;

    /// Alias de la clave heredada en el Keystore.
    fn alias_legado(&self) -> String;

    /// ¿Este Keystore crea e importa claves Ed25519?
    fn admite_ed25519(&self) -> bool;

    /// Crea una clave (`ed25519` o `ecdsa-p256`) y devuelve la pública X.509
    /// (DER). StrongBox si existe; si no, TEE.
    fn crear(&self, alias: String, tipo: String) -> Result<Vec<u8>, ErrorNucleo>;

    /// Importa una clave PKCS#8 DER al Keystore. Falla con `NoAdmitido` si el
    /// movil no la admite.
    fn importar(
        &self,
        alias: String,
        tipo: String,
        pkcs8: Vec<u8>,
        publica_spki: Vec<u8>,
    ) -> Result<(), ErrorNucleo>;

    /// Firma con la clave del alias y el algoritmo SSH indicado; devuelve la
    /// firma en bruto (DER para ECDSA, bytes para RSA y Ed25519).
    fn firmar_alias(
        &self,
        alias: String,
        algoritmo: String,
        datos: Vec<u8>,
    ) -> Result<Vec<u8>, ErrorNucleo>;

    /// Borra la clave del alias del Keystore.
    fn borrar_clave(&self, alias: String) -> Result<(), ErrorNucleo>;

    /// `strongbox` o `tee`.
    fn seguridad(&self, alias: String) -> String;
}

/// Oyente del núcleo: pantallas en tramos (como mucho a 30 fps), listas
/// completas de sesiones y túneles, diálogos y estado de la sincronización.
/// Lo implementan los ViewModels de Compose que la app tenga suscritos.
#[uniffi::export(foreign)]
pub trait OyenteNucleo: Send + Sync {
    /// Pantalla por tramos: solo las filas que cambiaron.
    fn pantalla(&self, pantalla: Pantalla);

    /// Lista completa de sesiones (nunca mensajes finos).
    fn sesiones(&self, lista: Vec<Sesion>);

    /// Lista completa de túneles activos y del inventario.
    fn tuneles(&self, lista: Vec<TunelVivo>);

    /// Petición de diálogo (huella nueva, huella cambiada o contraseña).
    fn dialogo(&self, peticion: PeticionDialogo);

    /// Estado completo de la sincronización (lo pinta Ajustes y el indicador ⇅).
    fn sincronizacion(&self, estado: EstadoSincronizacion);

    // -------------------- Fase 14 (informe §5.2) --------------------

    /// Lista completa de hosts de Flota, al empezar y al terminar cada sondeo.
    fn flota(&self, lista: Vec<HostFlota>);

    /// Lista completa de acciones de servicio en curso, en cada cambio y antes
    /// del efecto.
    fn acciones_servicio(&self, lista: Vec<AccionServicioMovil>);

    /// Una acción de servicio terminada, aunque la pantalla que la pidió ya no
    /// esté.
    fn accion_servicio_hecha(&self, resultado: ResultadoServicioMovil);

    /// Novedades de una suscripción de logs, como mucho cada 100 ms.
    fn logs(&self, estado: EstadoLogs);

    /// Lista completa de ejecuciones de snippets (sin la salida), en cada
    /// cambio.
    fn ejecuciones(&self, lista: Vec<EjecucionMovil>);

    // -------------------- Fase 25 --------------------

    /// Lista completa de marcas de sudo de otros equipos, cuando cambia.
    fn marcas_cambiadas(&self, lista: Vec<crate::api::MarcaSudoMovil>);

    /// Título del remoto (OSC 0/2) de una pestaña.
    fn titulo(&self, sesion: u64, titulo: String);

    /// Aviso del remoto (campana, OSC 9 u OSC 777).
    fn aviso(&self, aviso: crate::api::AvisoMovil);

    /// Copia del remoto por OSC 52 (con o sin permiso).
    fn copia_remota(&self, copia: crate::api::CopiaRemotaMovil);

    /// Estado de la reconexión automática de una pestaña.
    fn estado_reconexion(&self, estado: crate::api::EstadoReconexionMovil);

    // -------------------- Fase 26 --------------------

    /// Ajustes de deliberación publicados por los equipos, cuando cambian.
    fn ajustes_cambiados(&self, lista: Vec<crate::api::AjustesEquipoMovil>);

    /// Avisos de la sincronización que la app debe enseñar (por ejemplo, el
    /// aviso único al pasar a escritor o la falta de permiso de escritura).
    fn aviso_sincronizacion(&self, texto: String);

    // -------------------- Fase 27 --------------------

    /// Lista completa de sesiones persistentes, cuando cambia o al acabar una
    /// consulta.
    fn sesiones_persistentes_cambiadas(&self, lista: crate::api::ListaPersistentesMovil);
}
