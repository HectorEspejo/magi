//! La clave de agentes del equipo (Fase 18b, informe §7.9): una sola para toda
//! la puerta, en `agentes.clave` (600, en la carpeta de datos de MAGI) para
//! `magi mcp` y `magi agente`, con su SHA-256 y su prefijo en `CLAVE_AGENTES`.
//!
//! - **Crear y rehacer** (la vista Agentes y `magi agentes config`): bajo un
//!   `flock` de `agentes.clave.lock`, se escribe un temporal 600 junto al
//!   fichero, se actualiza `CLAVE_AGENTES` en una transacción y solo entonces se
//!   renombra el temporal encima; si la transacción falla, el temporal se borra.
//!   Así dos «rehacer» a la vez (la ventana y la línea de órdenes) no dejan el
//!   hash de una y el fichero de otra.
//! - **Leer** (`magi mcp`, `magi agente`, la vista, `magi agentes` y
//!   `diagnostico`): con `lstat` y `O_NOFOLLOW`, comprobando que es un fichero
//!   normal del usuario, sin permisos para grupo ni otros y con un tope de
//!   tamaño (T163). **El servidor no lo lee nunca** (T25): compara el hash.
//! - La clave no va nunca al log ni a REGISTRO: solo su prefijo. Quien crea o
//!   rehace la clave (la ventana o la línea de órdenes) anota la fila de
//!   REGISTRO con [`ClaveEscrita::para_registro`], después de que el fichero
//!   esté en su sitio.

use std::fs;
use std::io::Read as _;
use std::os::unix::fs::{MetadataExt as _, OpenOptionsExt as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use anyhow::Context as _;
use nix::fcntl::{Flock, FlockArg};
use zeroize::Zeroizing;

use crate::almacen::agentes::{CambioClave, ClaveAgentes};
use crate::almacen::Almacen;
use crate::config::Rutas;
use crate::protocolo::Secreto;

use super::claves;

/// Nombre del fichero de la clave, en la carpeta de datos.
pub const NOMBRE_FICHERO: &str = "agentes.clave";

/// Bytes como mucho de `agentes.clave` (la clave son 51 caracteres; lo demás es
/// margen para un salto de línea y espacios).
pub const TAMANO_MAXIMO: u64 = 256;

/// Lo que genera una clave nueva: `claves::generar` (inyectable en las
/// pruebas). Es lo que en la F18 era `app::agentes::GeneradorClave`.
pub type Generador = fn() -> Result<claves::ClaveGenerada, String>;

/// Ruta de `agentes.clave`.
#[must_use]
pub fn ruta(rutas: &Rutas) -> PathBuf {
    rutas.datos.join(NOMBRE_FICHERO)
}

/// Lo que dejó una creación o un cambio de clave: el prefijo de la nueva y si se
/// creó o se cambió (para la fila de REGISTRO).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaveEscrita {
    pub prefijo: String,
    pub cambio: CambioClave,
}

impl ClaveEscrita {
    /// El tipo de la fila de REGISTRO (`clave_agentes_creada` o
    /// `clave_agentes_cambiada`) y su detalle, que lleva solo el prefijo.
    #[must_use]
    pub fn para_registro(&self) -> (&'static str, String) {
        let tipo = match self.cambio {
            CambioClave::Creada => crate::registro::CLAVE_AGENTES_CREADA,
            CambioClave::Cambiada => crate::registro::CLAVE_AGENTES_CAMBIADA,
        };
        (tipo, format!("prefijo {}", self.prefijo))
    }
}

/// Cuánto se espera al cerrojo de otro proceso que está creando o rehaciendo
/// la clave (la ventana y `magi agentes config` a la vez): lo suelta en cuanto
/// renombra, y si no, no se espera para siempre.
const PLAZO_CERROJO: Duration = Duration::from_secs(10);

/// Pausa entre intentos de tomar el cerrojo.
const PAUSA_CERROJO: Duration = Duration::from_millis(20);

/// Permisos de `agentes.clave`, de su temporal y de su cerrojo.
const MODO_FICHERO: u32 = 0o600;

/// Crea la clave si no hay ninguna en `CLAVE_AGENTES` (`None`: ya había fila y
/// no se toca nada, aunque falte el fichero: eso lo arregla [`rehacer`]).
pub fn asegurar(
    almacen: &Almacen,
    rutas: &Rutas,
    generador: Generador,
) -> anyhow::Result<Option<ClaveEscrita>> {
    escribir(almacen, &ruta(rutas), generador, true)
}

/// Rehace la clave: la anterior deja de valer desde la siguiente petición de
/// cualquier conexión. Sin clave previa, la crea (`CambioClave::Creada`).
pub fn rehacer(
    almacen: &Almacen,
    rutas: &Rutas,
    generador: Generador,
) -> anyhow::Result<ClaveEscrita> {
    escribir(almacen, &ruta(rutas), generador, false)?
        .context("no se pudo rehacer la clave de agentes")
}

/// Cuerpo de [`asegurar`] y [`rehacer`], todo bajo el cerrojo: mirar la fila
/// (si `solo_si_falta`), generar, escribir el temporal 600, la transacción de
/// `CLAVE_AGENTES` y el `rename`. Si la transacción falla, el temporal se borra
/// al soltarlo y no queda nada a medias. Los errores no llevan nunca la clave.
fn escribir(
    almacen: &Almacen,
    ruta: &Path,
    generador: Generador,
    solo_si_falta: bool,
) -> anyhow::Result<Option<ClaveEscrita>> {
    let _cerrojo = tomar_cerrojo(ruta)?;
    if solo_si_falta
        && almacen
            .clave_agentes()
            .context("leyendo la clave de agentes de MAGI")?
            .is_some()
    {
        return Ok(None);
    }
    let generada = generador()
        .map_err(anyhow::Error::msg)
        .context("generando la clave de agentes")?;
    // Con su capacidad exacta: el texto no se realoja y no deja copias sueltas
    // de la clave en memoria.
    let mut contenido = Zeroizing::new(String::with_capacity(generada.clave.len() + 1));
    contenido.push_str(&generada.clave);
    contenido.push('\n');
    let temporal = crate::ficheros::preparar_temporal(ruta, contenido.as_bytes(), MODO_FICHERO)
        .context("escribiendo la clave de agentes")?;
    // Si la transacción falla, `temporal` se suelta aquí y se borra.
    let cambio = almacen
        .fijar_clave_agentes(&generada.hash, &generada.prefijo)
        .context("guardando la clave de agentes en MAGI")?;
    temporal.colocar().with_context(|| {
        format!(
            "MAGI ya tiene la clave nueva, pero no se pudo colocar {}: rehazla (R en la vista \
             Agentes)",
            ruta.display()
        )
    })?;
    Ok(Some(ClaveEscrita {
        prefijo: generada.prefijo,
        cambio,
    }))
}

/// La transacción de `CLAVE_AGENTES` se confirmó pero `agentes.clave` no se
/// pudo colocar ni se pudo volver a la fila anterior: la clave anterior ya no
/// vale. Va dentro del `anyhow::Error` de [`asegurar`] y [`rehacer`]; quien
/// llama la saca con `downcast_ref` para anotar REGISTRO con el error.
// CONTRATO-S1-CORRECCIONES: lo devuelve `escribir` (pista B) y lo tratan la
// ventana (pista D) y `magi agentes config` (pista B).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClaveSinColocar {
    pub escrita: ClaveEscrita,
    /// Sin la clave: solo la ruta y el error del sistema.
    pub motivo: String,
}

impl std::fmt::Display for ClaveSinColocar {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "la clave de agentes cambió en MAGI ({}), pero no se pudo colocar el fichero: {}",
            self.escrita.prefijo, self.motivo
        )
    }
}

impl std::error::Error for ClaveSinColocar {}

/// `<ruta>.lock`, el cerrojo de crear y rehacer.
fn ruta_cerrojo(ruta: &Path) -> PathBuf {
    let mut texto = ruta.as_os_str().to_owned();
    texto.push(".lock");
    PathBuf::from(texto)
}

/// El `flock` exclusivo de `agentes.clave.lock`: se suelta al salir de ámbito.
struct Cerrojo {
    _flock: Flock<fs::File>,
}

/// Toma el cerrojo de crear y rehacer, con plazo. Cubre el temporal, la
/// transacción y el `rename`: dos «rehacer» a la vez (la ventana y la línea de
/// órdenes) no dejan el hash de uno y el fichero del otro.
fn tomar_cerrojo(ruta: &Path) -> anyhow::Result<Cerrojo> {
    if let Some(directorio) = ruta.parent() {
        fs::create_dir_all(directorio)
            .with_context(|| format!("creando {}", directorio.display()))?;
    }
    let ruta_cerrojo = ruta_cerrojo(ruta);
    let mut fichero = fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .mode(MODO_FICHERO)
        // Un enlace plantado en el nombre del cerrojo no se sigue.
        .custom_flags(nix::libc::O_NOFOLLOW)
        .open(&ruta_cerrojo)
        .with_context(|| format!("abriendo {}", ruta_cerrojo.display()))?;
    let limite = Instant::now() + PLAZO_CERROJO;
    loop {
        match Flock::lock(fichero, FlockArg::LockExclusiveNonblock) {
            Ok(flock) => return Ok(Cerrojo { _flock: flock }),
            Err((_, errno)) if errno != nix::errno::Errno::EWOULDBLOCK => {
                // El sistema de ficheros no sabe cerrar: esperar no lo arregla.
                anyhow::bail!(
                    "no se pudo bloquear {}: error del sistema {}",
                    ruta_cerrojo.display(),
                    errno as i32
                );
            }
            Err((devuelto, _)) => {
                fichero = devuelto;
                if Instant::now() >= limite {
                    anyhow::bail!(
                        "otra ventana de MAGI está cambiando la clave de agentes; vuelve a \
                         intentarlo en unos segundos"
                    );
                }
                std::thread::sleep(PAUSA_CERROJO);
            }
        }
    }
}

/// Por qué no se puede usar `agentes.clave` (el agente recibe `sin_clave` con
/// este motivo).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MotivoSinClave {
    NoExiste,
    EsEnlace,
    NoEsFichero,
    DeOtroUsuario,
    /// Con permisos para el grupo o para otros.
    PermisosAbiertos,
    DemasiadoGrande,
    Ilegible,
    /// No tiene el formato de una clave de agente.
    SinFormato,
}

impl MotivoSinClave {
    /// El motivo en castellano, para el agente y para la persona. No lleva
    /// nada del contenido del fichero.
    #[must_use]
    pub fn texto(self) -> &'static str {
        match self {
            Self::NoExiste => "no existe agentes.clave",
            Self::EsEnlace => "agentes.clave es un enlace simbólico y no se sigue",
            Self::NoEsFichero => "agentes.clave no es un fichero normal",
            Self::DeOtroUsuario => "agentes.clave es de otro usuario",
            Self::PermisosAbiertos => {
                "agentes.clave tiene permisos para el grupo u otros usuarios (debe ser 600)"
            }
            Self::DemasiadoGrande => "agentes.clave es demasiado grande para ser una clave",
            Self::Ilegible => "agentes.clave no se pudo leer",
            Self::SinFormato => "agentes.clave no contiene una clave de agentes válida",
        }
    }
}

/// Lee `agentes.clave` con todas sus comprobaciones (ver el módulo): `lstat`
/// sin seguir enlaces; apertura con `O_NOFOLLOW` (y `O_NONBLOCK`, por si lo
/// han cambiado por un FIFO); `fstat` de lo abierto, que tiene que ser lo mismo
/// que miró el `lstat` (dispositivo e inodo) y pasar las mismas
/// comprobaciones; un tope de [`TAMANO_MAXIMO`] bytes; y una clave con formato,
/// sin los espacios ni el salto de línea de los extremos.
pub fn leer(ruta: &Path) -> Result<Secreto, MotivoSinClave> {
    leer_como(ruta, nix::unistd::geteuid().as_raw())
}

/// [`leer`] para el usuario `uid` (las pruebas no pueden crear un fichero de
/// otro usuario, pero sí preguntar como si fueran otro).
fn leer_como(ruta: &Path, uid: u32) -> Result<Secreto, MotivoSinClave> {
    let antes = fs::symlink_metadata(ruta).map_err(|error| motivo_io(&error))?;
    comprobar_metadatos(&antes, uid)?;
    let mut fichero = fs::OpenOptions::new()
        .read(true)
        .custom_flags(nix::libc::O_NOFOLLOW | nix::libc::O_NONBLOCK)
        .open(ruta)
        .map_err(|error| motivo_io(&error))?;
    let despues = fichero.metadata().map_err(|_| MotivoSinClave::Ilegible)?;
    // Lo abierto tiene que ser lo que se miró: si alguien cambió el fichero
    // entre el `lstat` y el `open`, no se usa.
    if (despues.dev(), despues.ino()) != (antes.dev(), antes.ino()) {
        return Err(MotivoSinClave::Ilegible);
    }
    comprobar_metadatos(&despues, uid)?;
    // Un búfer fijo de un byte más que el tope, sin realojos (no quedan copias
    // de la clave sueltas en memoria), que se borra al soltarlo.
    let tope = usize::try_from(TAMANO_MAXIMO).unwrap_or(usize::MAX);
    let mut bufer = Zeroizing::new(vec![0u8; tope + 1]);
    let mut leidos = 0;
    while leidos < bufer.len() {
        match fichero.read(&mut bufer[leidos..]) {
            Ok(0) => break,
            Ok(n) => leidos += n,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return Err(MotivoSinClave::Ilegible),
        }
    }
    if leidos > tope {
        return Err(MotivoSinClave::DemasiadoGrande);
    }
    let texto = std::str::from_utf8(&bufer[..leidos]).map_err(|_| MotivoSinClave::SinFormato)?;
    let clave = texto.trim();
    if !claves::tiene_formato(clave) {
        return Err(MotivoSinClave::SinFormato);
    }
    Ok(Secreto::nuevo(clave))
}

/// Las comprobaciones de `agentes.clave` sobre sus metadatos (los del `lstat`
/// o los del descriptor abierto).
fn comprobar_metadatos(metadatos: &fs::Metadata, uid: u32) -> Result<(), MotivoSinClave> {
    if metadatos.file_type().is_symlink() {
        return Err(MotivoSinClave::EsEnlace);
    }
    if !metadatos.is_file() {
        return Err(MotivoSinClave::NoEsFichero);
    }
    if metadatos.uid() != uid {
        return Err(MotivoSinClave::DeOtroUsuario);
    }
    if metadatos.mode() & 0o077 != 0 {
        return Err(MotivoSinClave::PermisosAbiertos);
    }
    if metadatos.len() > TAMANO_MAXIMO {
        return Err(MotivoSinClave::DemasiadoGrande);
    }
    Ok(())
}

/// El motivo de un fallo al mirar o abrir el fichero: `ELOOP` es el
/// `O_NOFOLLOW` que encontró un enlace (puesto después del `lstat`).
fn motivo_io(error: &std::io::Error) -> MotivoSinClave {
    if error.kind() == std::io::ErrorKind::NotFound {
        MotivoSinClave::NoExiste
    } else if error.raw_os_error() == Some(nix::libc::ELOOP) {
        MotivoSinClave::EsEnlace
    } else {
        MotivoSinClave::Ilegible
    }
}

/// Cómo está `agentes.clave` respecto a `CLAVE_AGENTES`, para la vista, `magi
/// agentes` y `diagnostico` (nunca para el servidor, que no lo lee).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EstadoFichero {
    Bien,
    Falta,
    NoSeguro(MotivoSinClave),
    /// Es una clave, pero no la de `CLAVE_AGENTES`.
    NoCoincide,
}

/// El estado del fichero frente a la clave guardada: lo lee con [`leer`] y
/// compara su SHA-256 con el de `CLAVE_AGENTES` en tiempo constante. Un fichero
/// con clave y sin fila en `CLAVE_AGENTES` no coincide (los agentes darían
/// `clave_no_valida` hasta rehacerla).
#[must_use]
pub fn estado(clave: Option<&ClaveAgentes>, ruta: &Path) -> EstadoFichero {
    match leer(ruta) {
        Err(MotivoSinClave::NoExiste) => EstadoFichero::Falta,
        Err(motivo) => EstadoFichero::NoSeguro(motivo),
        Ok(secreto) => match clave {
            Some(guardada)
                if claves::iguales_tiempo_constante(
                    &claves::hash_de(secreto.como_str()),
                    &guardada.clave_hash,
                ) =>
            {
                EstadoFichero::Bien
            }
            _ => EstadoFichero::NoCoincide,
        },
    }
}

#[cfg(test)]
mod pruebas {
    use std::os::unix::fs::PermissionsExt as _;

    use super::*;

    /// Una clave fija con formato (`magi_ag_` y 43 caracteres), para buscarla
    /// en errores y depurados.
    const CLAVE_FIJA: &str = "magi_ag_FIJAfijaFIJAfijaFIJAfijaFIJAfijaFIJAfija-_9";

    fn generador_fijo() -> Result<claves::ClaveGenerada, String> {
        assert!(claves::tiene_formato(CLAVE_FIJA));
        Ok(claves::ClaveGenerada {
            clave: Zeroizing::new(CLAVE_FIJA.to_string()),
            hash: claves::hash_de(CLAVE_FIJA),
            prefijo: CLAVE_FIJA[..claves::LONGITUD_PREFIJO].to_string(),
        })
    }

    fn generador_roto() -> Result<claves::ClaveGenerada, String> {
        Err("no se pudo obtener aleatoriedad del sistema: prueba".to_string())
    }

    /// Un entorno aislado: la carpeta de datos (que no existe todavía) y su
    /// `magi.db`.
    struct Entorno {
        _dir: tempfile::TempDir,
        rutas: Rutas,
    }

    impl Entorno {
        fn nuevo() -> Self {
            let dir = tempfile::tempdir().unwrap();
            let base = dir.path();
            let rutas = Rutas::nuevas(
                base.join("datos"),
                base.join("config"),
                base.join("estado"),
                base.join("hogar"),
                base.join("run"),
            );
            Self { _dir: dir, rutas }
        }

        fn almacen(&self) -> Almacen {
            fs::create_dir_all(&self.rutas.datos).unwrap();
            crate::almacen::abrir(&self.rutas.base_datos()).unwrap()
        }

        fn fichero(&self) -> PathBuf {
            ruta(&self.rutas)
        }

        /// Los temporales que hayan quedado en la carpeta de datos.
        fn temporales(&self) -> Vec<String> {
            let Ok(entradas) = fs::read_dir(&self.rutas.datos) else {
                return Vec::new();
            };
            entradas
                .map(|entrada| entrada.unwrap().file_name().to_string_lossy().into_owned())
                .filter(|nombre| nombre.ends_with(".tmp"))
                .collect()
        }
    }

    fn modo(ruta: &Path) -> u32 {
        fs::metadata(ruta).unwrap().mode() & 0o777
    }

    /// Escribe `contenido` en `ruta` con `permisos`, fijados después (la umask
    /// solo podría quitar bits).
    fn escribir_con(ruta: &Path, contenido: &[u8], permisos: u32) {
        if let Some(padre) = ruta.parent() {
            fs::create_dir_all(padre).unwrap();
        }
        // Se borra antes: uno anterior puede no tener permiso de escritura.
        let _ = fs::remove_file(ruta);
        fs::write(ruta, contenido).unwrap();
        fs::set_permissions(ruta, fs::Permissions::from_mode(permisos)).unwrap();
    }

    fn clave_buena() -> String {
        claves::generar().unwrap().clave.to_string()
    }

    // ----------------------------------------------------------- crear y rehacer

    #[test]
    fn asegurar_crea_la_fila_y_el_fichero_600_con_la_misma_clave() {
        let entorno = Entorno::nuevo();
        let almacen = entorno.almacen();
        let escrita = asegurar(&almacen, &entorno.rutas, claves::generar)
            .unwrap()
            .expect("sin clave previa, se crea");
        assert_eq!(escrita.cambio, CambioClave::Creada);

        let fichero = entorno.fichero();
        assert_eq!(modo(&fichero), 0o600);
        let leida = leer(&fichero).expect("el fichero recién escrito se lee");
        let guardada = almacen.clave_agentes().unwrap().expect("fila");
        assert_eq!(guardada.clave_hash, claves::hash_de(leida.como_str()));
        assert_eq!(guardada.clave_prefijo, escrita.prefijo);
        assert!(leida.como_str().starts_with(&escrita.prefijo));
        assert_eq!(
            estado(Some(&guardada), &fichero),
            EstadoFichero::Bien,
            "el fichero y la fila casan"
        );
        assert_eq!(entorno.temporales(), Vec::<String>::new(), "sin temporales");
        // El cerrojo queda, también 600.
        assert_eq!(modo(&ruta_cerrojo(&fichero)), 0o600);

        let (tipo, detalle) = escrita.para_registro();
        assert_eq!(tipo, crate::registro::CLAVE_AGENTES_CREADA);
        assert_eq!(detalle, format!("prefijo {}", escrita.prefijo));
        assert!(!detalle.contains(leida.como_str()));
    }

    #[test]
    fn asegurar_con_fila_no_toca_nada_aunque_falte_el_fichero() {
        let entorno = Entorno::nuevo();
        let almacen = entorno.almacen();
        asegurar(&almacen, &entorno.rutas, claves::generar)
            .unwrap()
            .unwrap();
        let fichero = entorno.fichero();
        let contenido = fs::read(&fichero).unwrap();
        let fila = almacen.clave_agentes().unwrap().unwrap();

        // Con fila y fichero: nada.
        assert_eq!(
            asegurar(&almacen, &entorno.rutas, claves::generar).unwrap(),
            None
        );
        assert_eq!(fs::read(&fichero).unwrap(), contenido);
        assert_eq!(almacen.clave_agentes().unwrap().unwrap(), fila);

        // Con fila y sin fichero tampoco: eso lo arregla rehacer (R).
        fs::remove_file(&fichero).unwrap();
        assert_eq!(
            asegurar(&almacen, &entorno.rutas, claves::generar).unwrap(),
            None
        );
        assert!(!fichero.exists());
        assert_eq!(almacen.clave_agentes().unwrap().unwrap(), fila);
        assert_eq!(estado(Some(&fila), &fichero), EstadoFichero::Falta);
    }

    #[test]
    fn rehacer_cambia_el_hash_y_el_fichero_y_conserva_la_creacion() {
        let entorno = Entorno::nuevo();
        let almacen = entorno.almacen();
        asegurar(&almacen, &entorno.rutas, claves::generar)
            .unwrap()
            .unwrap();
        let fichero = entorno.fichero();
        let antes = leer(&fichero).unwrap();
        let fila_antes = almacen.clave_agentes().unwrap().unwrap();

        let escrita = rehacer(&almacen, &entorno.rutas, claves::generar).unwrap();
        assert_eq!(escrita.cambio, CambioClave::Cambiada);
        assert_eq!(
            escrita.para_registro().0,
            crate::registro::CLAVE_AGENTES_CAMBIADA
        );
        let despues = leer(&fichero).unwrap();
        let fila = almacen.clave_agentes().unwrap().unwrap();
        assert_ne!(despues.como_str(), antes.como_str(), "otra clave");
        assert_ne!(fila.clave_hash, fila_antes.clave_hash, "otro hash");
        assert_eq!(fila.clave_hash, claves::hash_de(despues.como_str()));
        assert_eq!(fila.clave_prefijo, escrita.prefijo);
        assert_eq!(fila.creada_en, fila_antes.creada_en);
        assert_eq!(modo(&fichero), 0o600);
        assert_eq!(entorno.temporales(), Vec::<String>::new(), "sin temporales");
        // El fichero de antes ya no casa con la fila nueva.
        let vieja = entorno.rutas.datos.join("vieja.clave");
        escribir_con(&vieja, antes.como_str().as_bytes(), 0o600);
        assert_eq!(estado(Some(&fila), &vieja), EstadoFichero::NoCoincide);
    }

    #[test]
    fn rehacer_sin_clave_previa_la_crea_y_repara_un_fichero_que_falta() {
        let entorno = Entorno::nuevo();
        let almacen = entorno.almacen();
        let escrita = rehacer(&almacen, &entorno.rutas, claves::generar).unwrap();
        assert_eq!(escrita.cambio, CambioClave::Creada);
        fs::remove_file(entorno.fichero()).unwrap();
        let escrita = rehacer(&almacen, &entorno.rutas, claves::generar).unwrap();
        assert_eq!(escrita.cambio, CambioClave::Cambiada);
        let fila = almacen.clave_agentes().unwrap().unwrap();
        assert_eq!(estado(Some(&fila), &entorno.fichero()), EstadoFichero::Bien);
    }

    /// Hace fallar toda escritura de CLAVE_AGENTES, como un fallo de la
    /// transacción.
    fn romper_la_tabla(almacen: &Almacen) {
        almacen
            .conexion()
            .execute_batch(
                "CREATE TRIGGER romper_insercion BEFORE INSERT ON CLAVE_AGENTES \
                   BEGIN SELECT RAISE(ABORT, 'fallo de prueba'); END; \
                 CREATE TRIGGER romper_cambio BEFORE UPDATE ON CLAVE_AGENTES \
                   BEGIN SELECT RAISE(ABORT, 'fallo de prueba'); END;",
            )
            .unwrap();
    }

    fn arreglar_la_tabla(almacen: &Almacen) {
        almacen
            .conexion()
            .execute_batch("DROP TRIGGER romper_insercion; DROP TRIGGER romper_cambio;")
            .unwrap();
    }

    #[test]
    fn si_la_transaccion_falla_al_crear_no_queda_ni_temporal_ni_fila_ni_fichero() {
        let entorno = Entorno::nuevo();
        let almacen = entorno.almacen();
        romper_la_tabla(&almacen);
        let error = asegurar(&almacen, &entorno.rutas, generador_fijo).unwrap_err();
        let texto = format!("{error:#} {error:?}");
        assert!(texto.contains("guardando la clave de agentes"), "{texto}");
        assert!(!texto.contains(CLAVE_FIJA), "la clave no sale en el error");
        assert!(!texto.contains(&claves::hash_de(CLAVE_FIJA)));
        assert!(!entorno.fichero().exists(), "sin fichero");
        assert_eq!(entorno.temporales(), Vec::<String>::new(), "sin temporales");
        assert_eq!(almacen.clave_agentes().unwrap(), None, "sin fila");
    }

    #[test]
    fn si_la_transaccion_falla_al_rehacer_queda_la_clave_de_antes_entera() {
        let entorno = Entorno::nuevo();
        let almacen = entorno.almacen();
        asegurar(&almacen, &entorno.rutas, claves::generar)
            .unwrap()
            .unwrap();
        let fichero = entorno.fichero();
        let contenido = fs::read(&fichero).unwrap();
        let fila = almacen.clave_agentes().unwrap().unwrap();

        romper_la_tabla(&almacen);
        let error = rehacer(&almacen, &entorno.rutas, generador_fijo).unwrap_err();
        assert!(!format!("{error:#} {error:?}").contains(CLAVE_FIJA));
        assert_eq!(fs::read(&fichero).unwrap(), contenido, "el fichero sigue");
        assert_eq!(
            almacen.clave_agentes().unwrap().unwrap(),
            fila,
            "la fila sigue"
        );
        assert_eq!(entorno.temporales(), Vec::<String>::new(), "sin temporales");
        assert_eq!(estado(Some(&fila), &fichero), EstadoFichero::Bien);

        // Arreglada la tabla, rehacer funciona.
        arreglar_la_tabla(&almacen);
        rehacer(&almacen, &entorno.rutas, generador_fijo).unwrap();
        assert_eq!(leer(&fichero).unwrap().como_str(), CLAVE_FIJA);
    }

    #[test]
    fn si_el_generador_falla_no_se_escribe_nada() {
        let entorno = Entorno::nuevo();
        let almacen = entorno.almacen();
        let error = asegurar(&almacen, &entorno.rutas, generador_roto).unwrap_err();
        assert!(format!("{error:#}").contains("aleatoriedad"), "{error:#}");
        assert!(!entorno.fichero().exists());
        assert_eq!(entorno.temporales(), Vec::<String>::new(), "sin temporales");
        assert_eq!(almacen.clave_agentes().unwrap(), None);
    }

    #[test]
    fn dos_rehacer_a_la_vez_dejan_el_hash_del_fichero() {
        let entorno = Entorno::nuevo();
        drop(entorno.almacen());
        // Cuatro procesos que rehacen a la vez (cada uno con su conexión y su
        // descriptor del cerrojo, como la ventana y `magi agentes config`).
        std::thread::scope(|ambito| {
            for _ in 0..4 {
                ambito.spawn(|| {
                    let almacen = entorno.almacen();
                    for _ in 0..5 {
                        rehacer(&almacen, &entorno.rutas, claves::generar).unwrap();
                    }
                });
            }
        });
        let almacen = entorno.almacen();
        let fila = almacen.clave_agentes().unwrap().unwrap();
        let leida = leer(&entorno.fichero()).unwrap();
        assert_eq!(fila.clave_hash, claves::hash_de(leida.como_str()));
        assert_eq!(estado(Some(&fila), &entorno.fichero()), EstadoFichero::Bien);
        assert_eq!(entorno.temporales(), Vec::<String>::new(), "sin temporales");
    }

    #[test]
    fn el_cerrojo_no_sigue_un_enlace_plantado() {
        let entorno = Entorno::nuevo();
        let almacen = entorno.almacen();
        let fuera = tempfile::tempdir().unwrap();
        let victima = fuera.path().join("victima");
        fs::write(&victima, b"intacta").unwrap();
        std::os::unix::fs::symlink(&victima, ruta_cerrojo(&entorno.fichero())).unwrap();
        assert!(asegurar(&almacen, &entorno.rutas, claves::generar).is_err());
        assert_eq!(fs::read(&victima).unwrap(), b"intacta");
        assert!(!entorno.fichero().exists());
        assert_eq!(almacen.clave_agentes().unwrap(), None);
    }

    // ---------------------------------------------------------------------- leer

    #[test]
    fn se_lee_una_clave_600_sin_los_espacios_ni_el_salto_de_linea() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join(NOMBRE_FICHERO);
        let clave = clave_buena();
        for contenido in [
            clave.clone(),
            format!("{clave}\n"),
            format!("  {clave}\r\n\n"),
        ] {
            escribir_con(&ruta, contenido.as_bytes(), 0o600);
            assert_eq!(leer(&ruta).unwrap().como_str(), clave);
        }
        // Sin permisos para nadie más, también con 400 y 700.
        for permisos in [0o400, 0o700] {
            escribir_con(&ruta, clave.as_bytes(), permisos);
            assert!(leer(&ruta).is_ok(), "{permisos:o}");
        }
    }

    #[test]
    fn con_permisos_para_el_grupo_u_otros_no_se_usa() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join(NOMBRE_FICHERO);
        for permisos in [0o644, 0o640, 0o604, 0o660, 0o602, 0o620, 0o666] {
            escribir_con(&ruta, clave_buena().as_bytes(), permisos);
            assert_eq!(
                leer(&ruta).unwrap_err(),
                MotivoSinClave::PermisosAbiertos,
                "{permisos:o}"
            );
        }
    }

    #[test]
    fn un_enlace_no_se_sigue_aunque_lleve_a_una_clave_buena() {
        let dir = tempfile::tempdir().unwrap();
        let buena = dir.path().join("buena");
        escribir_con(&buena, clave_buena().as_bytes(), 0o600);
        let ruta = dir.path().join(NOMBRE_FICHERO);
        std::os::unix::fs::symlink(&buena, &ruta).unwrap();
        assert_eq!(leer(&ruta).unwrap_err(), MotivoSinClave::EsEnlace);
        // Ni uno roto.
        let rota = dir.path().join("rota");
        std::os::unix::fs::symlink(dir.path().join("no-existe"), &rota).unwrap();
        assert_eq!(leer(&rota).unwrap_err(), MotivoSinClave::EsEnlace);
    }

    #[test]
    fn lo_que_no_es_un_fichero_normal_no_se_lee() {
        let dir = tempfile::tempdir().unwrap();
        let carpeta = dir.path().join("carpeta");
        fs::create_dir(&carpeta).unwrap();
        fs::set_permissions(&carpeta, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(leer(&carpeta).unwrap_err(), MotivoSinClave::NoEsFichero);
        // Un FIFO no deja la lectura esperando.
        let fifo = dir.path().join("fifo");
        nix::unistd::mkfifo(
            &fifo,
            nix::sys::stat::Mode::S_IRUSR | nix::sys::stat::Mode::S_IWUSR,
        )
        .unwrap();
        assert_eq!(leer(&fifo).unwrap_err(), MotivoSinClave::NoEsFichero);
    }

    #[test]
    fn sin_fichero_es_no_existe() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join(NOMBRE_FICHERO);
        assert_eq!(leer(&ruta).unwrap_err(), MotivoSinClave::NoExiste);
        assert_eq!(
            leer(&dir.path().join("no-hay").join(NOMBRE_FICHERO)).unwrap_err(),
            MotivoSinClave::NoExiste
        );
    }

    #[test]
    fn de_otro_usuario_no_se_usa() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join(NOMBRE_FICHERO);
        escribir_con(&ruta, clave_buena().as_bytes(), 0o600);
        let propio = nix::unistd::geteuid().as_raw();
        assert!(leer_como(&ruta, propio).is_ok());
        assert_eq!(
            leer_como(&ruta, propio.wrapping_add(1)).unwrap_err(),
            MotivoSinClave::DeOtroUsuario
        );
    }

    #[test]
    fn un_fichero_demasiado_grande_no_se_lee() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join(NOMBRE_FICHERO);
        let tope = usize::try_from(TAMANO_MAXIMO).unwrap();
        // Hasta el tope, con espacios alrededor, vale.
        let clave = clave_buena();
        let justo = format!("{clave}{}", "\n".repeat(tope - clave.len()));
        escribir_con(&ruta, justo.as_bytes(), 0o600);
        assert_eq!(leer(&ruta).unwrap().como_str(), clave);
        // Un byte más, no.
        escribir_con(&ruta, format!("{justo}\n").as_bytes(), 0o600);
        assert_eq!(leer(&ruta).unwrap_err(), MotivoSinClave::DemasiadoGrande);
        escribir_con(&ruta, &vec![b'a'; 1 << 20], 0o600);
        assert_eq!(leer(&ruta).unwrap_err(), MotivoSinClave::DemasiadoGrande);
    }

    #[test]
    fn lo_que_no_tiene_formato_de_clave_no_se_usa() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join(NOMBRE_FICHERO);
        let clave = clave_buena();
        for contenido in [
            Vec::new(),
            b"\n".to_vec(),
            b"magi_ag_corta".to_vec(),
            b"una contrasena cualquiera".to_vec(),
            format!("{clave}\n{clave}\n").into_bytes(),
            format!("MAGI_AGENTE_CLAVE={clave}").into_bytes(),
            b"magi_ag_\xff\xfe".to_vec(),
            vec![0xff; 51],
        ] {
            escribir_con(&ruta, &contenido, 0o600);
            assert_eq!(
                leer(&ruta).unwrap_err(),
                MotivoSinClave::SinFormato,
                "{contenido:?}"
            );
        }
    }

    #[test]
    fn un_fichero_que_no_se_puede_abrir_es_ilegible() {
        if nix::unistd::geteuid().is_root() {
            // root lo abre aunque no tenga permiso de lectura.
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join(NOMBRE_FICHERO);
        escribir_con(&ruta, clave_buena().as_bytes(), 0o200);
        assert_eq!(leer(&ruta).unwrap_err(), MotivoSinClave::Ilegible);
    }

    #[test]
    fn la_clave_leida_no_sale_en_el_depurado() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join(NOMBRE_FICHERO);
        escribir_con(&ruta, CLAVE_FIJA.as_bytes(), 0o600);
        let leida = leer(&ruta);
        assert_eq!(leida.as_ref().unwrap().como_str(), CLAVE_FIJA);
        let depurado = format!("{leida:?}");
        assert!(!depurado.contains(CLAVE_FIJA), "{depurado}");
        assert!(!depurado.contains(&CLAVE_FIJA[..claves::LONGITUD_PREFIJO]));
        // Y lo que devuelven crear y rehacer solo lleva el prefijo.
        let escrita = ClaveEscrita {
            prefijo: CLAVE_FIJA[..claves::LONGITUD_PREFIJO].to_string(),
            cambio: CambioClave::Creada,
        };
        assert!(!format!("{escrita:?}").contains(CLAVE_FIJA));
        assert!(!escrita.para_registro().1.contains(CLAVE_FIJA));
    }

    #[test]
    fn cada_motivo_tiene_su_texto_y_ninguno_lleva_el_contenido() {
        let motivos = [
            MotivoSinClave::NoExiste,
            MotivoSinClave::EsEnlace,
            MotivoSinClave::NoEsFichero,
            MotivoSinClave::DeOtroUsuario,
            MotivoSinClave::PermisosAbiertos,
            MotivoSinClave::DemasiadoGrande,
            MotivoSinClave::Ilegible,
            MotivoSinClave::SinFormato,
        ];
        let mut textos: Vec<&str> = motivos.iter().map(|motivo| motivo.texto()).collect();
        for texto in &textos {
            assert!(texto.contains(NOMBRE_FICHERO), "{texto}");
            assert!(!texto.contains(claves::PREFIJO_CLAVE), "{texto}");
        }
        assert!(MotivoSinClave::PermisosAbiertos.texto().contains("600"));
        textos.sort_unstable();
        textos.dedup();
        assert_eq!(textos.len(), motivos.len(), "un texto distinto por motivo");
    }

    // -------------------------------------------------------------------- estado

    #[test]
    fn el_estado_compara_el_fichero_con_la_fila() {
        let entorno = Entorno::nuevo();
        let almacen = entorno.almacen();
        let fichero = entorno.fichero();
        // Sin nada.
        assert_eq!(estado(None, &fichero), EstadoFichero::Falta);

        asegurar(&almacen, &entorno.rutas, claves::generar)
            .unwrap()
            .unwrap();
        let fila = almacen.clave_agentes().unwrap().unwrap();
        assert_eq!(estado(Some(&fila), &fichero), EstadoFichero::Bien);
        // Un fichero con clave y sin fila no coincide.
        assert_eq!(estado(None, &fichero), EstadoFichero::NoCoincide);

        // Abierto a otros: no es seguro, aunque la clave sea la buena.
        fs::set_permissions(&fichero, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(
            estado(Some(&fila), &fichero),
            EstadoFichero::NoSeguro(MotivoSinClave::PermisosAbiertos)
        );
        fs::set_permissions(&fichero, fs::Permissions::from_mode(0o600)).unwrap();

        // Otra clave, con formato: no coincide.
        escribir_con(&fichero, clave_buena().as_bytes(), 0o600);
        assert_eq!(estado(Some(&fila), &fichero), EstadoFichero::NoCoincide);

        // Sin formato: no es seguro usarla.
        escribir_con(&fichero, b"basura", 0o600);
        assert_eq!(
            estado(Some(&fila), &fichero),
            EstadoFichero::NoSeguro(MotivoSinClave::SinFormato)
        );
    }
}
