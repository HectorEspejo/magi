use std::fs;
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;

use anyhow::{Context, Result};

/// Escritura atómica (temporal en el mismo directorio + rename) con permisos
/// explícitos. Crea los directorios padre si faltan. Si algo falla después de
/// crear el temporal, el temporal se borra: nunca queda basura junto al
/// destino.
pub fn escribir_atomico(ruta: &Path, contenido: &[u8], modo: u32) -> Result<()> {
    escribir_atomico_con(ruta, contenido, modo, false, ajustar_permisos).map(|_| ())
}

/// Como [`escribir_atomico`], pero tolera que el sistema de ficheros no admita
/// `chmod` (almacenamiento compartido de Android, FAT, SAF): si el `chmod`
/// falla, la escritura sigue y se devuelve `true`. Misma atomicidad y misma
/// limpieza del temporal; cualquier otro fallo sigue siendo un error.
pub fn escribir_atomico_tolerante(ruta: &Path, contenido: &[u8], modo: u32) -> Result<bool> {
    escribir_atomico_con(ruta, contenido, modo, true, ajustar_permisos)
}

/// El `chmod` de verdad: lo que usan todas las escrituras atómicas. Es público
/// solo para que quien inyecta otro (las pruebas de una escritura que no puede
/// aplicar permisos) pueda pasar el de siempre en las demás capas.
#[doc(hidden)]
pub fn ajustar_permisos(ruta: &Path, modo: u32) -> std::io::Result<()> {
    fs::set_permissions(ruta, fs::Permissions::from_mode(modo))
}

/// Borra el temporal al salir de ámbito salvo que se desarme: así todas las
/// ramas de error (escritura, sincronización, permisos, renombrado) limpian
/// igual y ninguna se olvida.
struct TemporalPendiente<'a> {
    ruta: &'a Path,
    armado: bool,
}

impl Drop for TemporalPendiente<'_> {
    fn drop(&mut self) {
        if self.armado {
            let _ = fs::remove_file(self.ruta);
        }
    }
}

/// Cuerpo común. Devuelve `true` si el `chmod` falló y se ignoró (solo en modo
/// tolerante). `ajustar` es el `chmod`, inyectable para probar esa rama: en
/// Linux no hay forma de que un `chmod` sobre un fichero propio falle sin un
/// sistema de ficheros como el almacenamiento compartido de Android, así que
/// las pruebas de las capas de arriba lo inyectan (superficie de pruebas).
#[doc(hidden)]
pub fn escribir_atomico_con(
    ruta: &Path,
    contenido: &[u8],
    modo: u32,
    tolerante: bool,
    ajustar: impl Fn(&Path, u32) -> std::io::Result<()>,
) -> Result<bool> {
    let directorio = ruta
        .parent()
        .with_context(|| format!("la ruta {} no tiene directorio padre", ruta.display()))?;
    fs::create_dir_all(directorio).with_context(|| format!("creando {}", directorio.display()))?;
    let nombre = ruta
        .file_name()
        .and_then(|n| n.to_str())
        .context("nombre de fichero no válido")?;
    // Temporal único y creado con create_new: un enlace simbólico preparado
    // en el nombre del temporal no se sigue (create_new falla) y dos procesos
    // no se pisan. En la carpeta de sincronización esto importa: la carpeta la
    // comparte otro programa y el atacante no necesita la clave para plantar
    // un enlace.
    let marca = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duracion| duracion.as_nanos())
        .unwrap_or(0);
    let temporal = directorio.join(format!(".{nombre}.{}.{marca}.tmp", std::process::id()));
    let mut fichero = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(modo)
        .open(&temporal)
        .with_context(|| format!("creando {}", temporal.display()))?;
    // Desde aquí el temporal existe: la guarda lo borra si algo falla.
    let mut pendiente = TemporalPendiente {
        ruta: &temporal,
        armado: true,
    };
    fichero
        .write_all(contenido)
        .with_context(|| format!("escribiendo {}", temporal.display()))?;
    fichero
        .sync_all()
        .with_context(|| format!("sincronizando {}", temporal.display()))?;
    drop(fichero);
    let mut permisos_ignorados = false;
    if let Err(error) = ajustar(&temporal, modo) {
        if tolerante {
            permisos_ignorados = true;
        } else {
            return Err(error)
                .with_context(|| format!("ajustando permisos de {}", temporal.display()));
        }
    }
    fs::rename(&temporal, ruta)
        .with_context(|| format!("renombrando {} → {}", temporal.display(), ruta.display()))?;
    pendiente.armado = false;
    if let Ok(dir) = fs::File::open(directorio) {
        let _ = dir.sync_all();
    }
    Ok(permisos_ignorados)
}

/// Un temporal ya escrito junto a su destino, a la espera de colocarse (Fase
/// 18b, la clave de agentes): primero se escribe el temporal, después se hace lo
/// que tenga que ir en medio (la transacción de `CLAVE_AGENTES`) y solo si eso
/// sale bien se renombra encima del destino. Si no se coloca, al soltarlo se
/// borra: nunca queda un temporal a medias ni un destino con un contenido que
/// no casa con lo demás.
#[derive(Debug)]
pub struct TemporalPreparado {
    /// El temporal, en el mismo directorio que el destino.
    temporal: std::path::PathBuf,
    /// Dónde se coloca.
    destino: std::path::PathBuf,
    /// El directorio de los dos, para sincronizarlo tras el `rename`.
    directorio: std::path::PathBuf,
    /// Ya se colocó: al soltarlo no se borra nada.
    colocado: bool,
}

/// Distingue los temporales que un mismo proceso crea en el mismo nanosegundo
/// (dos hilos que preparan a la vez): sin él, el segundo `create_new` fallaría.
static TEMPORALES_PREPARADOS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// Escribe `contenido` en un temporal nuevo junto a `ruta`, con `modo`, sin
/// tocar `ruta` todavía. El temporal se crea con `create_new` (un enlace
/// plantado en su nombre no se sigue), se le fija `modo` sobre el descriptor
/// (la umask solo podría quitar bits) y se sincroniza antes de devolverlo. Si
/// algo falla después de crearlo, se borra. Crea los directorios padre si
/// faltan, como [`escribir_atomico`].
pub fn preparar_temporal(ruta: &Path, contenido: &[u8], modo: u32) -> Result<TemporalPreparado> {
    let directorio = ruta
        .parent()
        .with_context(|| format!("la ruta {} no tiene directorio padre", ruta.display()))?;
    fs::create_dir_all(directorio).with_context(|| format!("creando {}", directorio.display()))?;
    let nombre = ruta
        .file_name()
        .and_then(|n| n.to_str())
        .context("nombre de fichero no válido")?;
    let marca = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duracion| duracion.as_nanos())
        .unwrap_or(0);
    let orden = TEMPORALES_PREPARADOS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let temporal = directorio.join(format!(
        ".{nombre}.{}.{marca}.{orden}.tmp",
        std::process::id()
    ));
    let mut fichero = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(modo)
        .open(&temporal)
        .with_context(|| format!("creando {}", temporal.display()))?;
    // Desde aquí el temporal existe: si algo falla, al soltar `preparado` se
    // borra.
    let preparado = TemporalPreparado {
        temporal,
        destino: ruta.to_path_buf(),
        directorio: directorio.to_path_buf(),
        colocado: false,
    };
    fichero
        .set_permissions(fs::Permissions::from_mode(modo))
        .with_context(|| format!("ajustando permisos de {}", preparado.temporal.display()))?;
    fichero
        .write_all(contenido)
        .with_context(|| format!("escribiendo {}", preparado.temporal.display()))?;
    fichero
        .sync_all()
        .with_context(|| format!("sincronizando {}", preparado.temporal.display()))?;
    Ok(preparado)
}

impl TemporalPreparado {
    /// Renombra el temporal encima del destino y sincroniza el directorio. Si
    /// el `rename` falla, el temporal se borra y el destino queda como estaba.
    /// La sincronización del directorio es la de [`escribir_atomico`]: si
    /// falla, el `rename` ya está hecho y no se dice que no.
    pub fn colocar(mut self) -> Result<()> {
        fs::rename(&self.temporal, &self.destino).with_context(|| {
            format!(
                "renombrando {} → {}",
                self.temporal.display(),
                self.destino.display()
            )
        })?;
        self.colocado = true;
        if let Ok(directorio) = fs::File::open(&self.directorio) {
            let _ = directorio.sync_all();
        }
        Ok(())
    }
}

impl Drop for TemporalPreparado {
    fn drop(&mut self) {
        if !self.colocado {
            let _ = fs::remove_file(&self.temporal);
        }
    }
}

/// Ajusta los permisos de un fichero existente.
pub fn asegurar_permisos(ruta: &Path, modo: u32) -> Result<()> {
    if ruta.exists() {
        fs::set_permissions(ruta, fs::Permissions::from_mode(modo))
            .with_context(|| format!("ajustando permisos de {}", ruta.display()))?;
    }
    Ok(())
}

/// Copia de seguridad de un fichero con sufijo de fecha. Devuelve la ruta de
/// la copia si se creó.
pub fn copia_con_fecha(ruta: &Path) -> Result<Option<std::path::PathBuf>> {
    if !ruta.exists() {
        return Ok(None);
    }
    let marca = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
    let nombre = ruta
        .file_name()
        .and_then(|n| n.to_str())
        .context("nombre de fichero no válido")?;
    // Dos copias en el mismo segundo no se pisan: se añade un sufijo.
    let mut copia = ruta.with_file_name(format!("{nombre}.bak-{marca}"));
    let mut sufijo = 2u32;
    while copia.exists() {
        copia = ruta.with_file_name(format!("{nombre}.bak-{marca}-{sufijo}"));
        sufijo += 1;
    }
    fs::copy(ruta, &copia)
        .with_context(|| format!("copiando {} → {}", ruta.display(), copia.display()))?;
    Ok(Some(copia))
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    /// Nombres del directorio, para comprobar que no queda ningún temporal.
    fn nombres(directorio: &Path) -> Vec<String> {
        let mut nombres: Vec<String> = fs::read_dir(directorio)
            .unwrap()
            .map(|entrada| entrada.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        nombres.sort();
        nombres
    }

    #[test]
    fn escribe_con_permisos_y_sin_dejar_temporales() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join("a").join("dato.bin");
        escribir_atomico(&ruta, b"uno", 0o600).unwrap();
        assert_eq!(fs::read(&ruta).unwrap(), b"uno");
        assert_eq!(fs::metadata(&ruta).unwrap().mode() & 0o777, 0o600);
        // Sobrescribir reemplaza el contenido y tampoco deja nada.
        escribir_atomico(&ruta, b"dos", 0o600).unwrap();
        assert_eq!(fs::read(&ruta).unwrap(), b"dos");
        assert_eq!(nombres(&dir.path().join("a")), vec!["dato.bin"]);
    }

    #[test]
    fn si_el_rename_falla_no_queda_el_temporal() {
        let dir = tempfile::tempdir().unwrap();
        // El destino es un directorio: rename(fichero, directorio) falla.
        let destino = dir.path().join("destino");
        fs::create_dir(&destino).unwrap();
        let error = escribir_atomico(&destino, b"contenido", 0o600).unwrap_err();
        assert!(
            format!("{error:#}").contains("renombrando"),
            "el error dice qué falló: {error:#}"
        );
        assert_eq!(nombres(dir.path()), vec!["destino"], "sin temporales");
        assert!(destino.is_dir(), "el destino no se toca");
    }

    #[test]
    fn si_el_chmod_falla_se_borra_el_temporal_y_no_se_publica() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join("dato.bin");
        let error = escribir_atomico_con(&ruta, b"x", 0o600, false, |_, _| {
            Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
        })
        .unwrap_err();
        assert!(format!("{error:#}").contains("ajustando permisos"));
        assert!(nombres(dir.path()).is_empty(), "ni destino ni temporal");
    }

    #[test]
    fn el_modo_tolerante_ignora_el_chmod_y_lo_dice() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join("dato.bin");
        let ignorado = escribir_atomico_con(&ruta, b"x", 0o600, true, |_, _| {
            Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied))
        })
        .unwrap();
        assert!(ignorado, "el chmod falló y se ignoró");
        assert_eq!(fs::read(&ruta).unwrap(), b"x");
        assert_eq!(nombres(dir.path()), vec!["dato.bin"], "sin temporales");
    }

    #[test]
    fn tolerante_con_chmod_correcto_devuelve_false() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join("dato.bin");
        assert!(!escribir_atomico_tolerante(&ruta, b"a", 0o600).unwrap());
        assert_eq!(fs::metadata(&ruta).unwrap().mode() & 0o777, 0o600);
    }

    /// Los temporales que quedan en `directorio` (empiezan por punto y acaban
    /// en `.tmp`).
    fn temporales(directorio: &Path) -> Vec<String> {
        nombres(directorio)
            .into_iter()
            .filter(|nombre| nombre.starts_with('.') && nombre.ends_with(".tmp"))
            .collect()
    }

    #[test]
    fn el_temporal_preparado_no_toca_el_destino_hasta_colocarlo() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join("agentes.clave");
        fs::write(&ruta, b"vieja").unwrap();
        let preparado = preparar_temporal(&ruta, b"nueva", 0o600).unwrap();
        // El temporal ya está escrito, con su modo, junto al destino.
        let en_espera = temporales(dir.path());
        assert_eq!(en_espera.len(), 1, "{en_espera:?}");
        let temporal = dir.path().join(&en_espera[0]);
        assert_eq!(temporal, preparado.temporal);
        assert_eq!(fs::read(&temporal).unwrap(), b"nueva");
        assert_eq!(fs::metadata(&temporal).unwrap().mode() & 0o777, 0o600);
        assert_eq!(fs::read(&ruta).unwrap(), b"vieja", "el destino no se toca");

        preparado.colocar().unwrap();
        assert_eq!(fs::read(&ruta).unwrap(), b"nueva");
        assert_eq!(fs::metadata(&ruta).unwrap().mode() & 0o777, 0o600);
        assert_eq!(nombres(dir.path()), vec!["agentes.clave"], "sin temporales");
    }

    #[test]
    fn el_temporal_que_no_se_coloca_se_borra_al_soltarlo() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join("dato.bin");
        fs::write(&ruta, b"vieja").unwrap();
        let preparado = preparar_temporal(&ruta, b"nueva", 0o600).unwrap();
        assert_eq!(temporales(dir.path()).len(), 1);
        drop(preparado);
        assert_eq!(nombres(dir.path()), vec!["dato.bin"], "sin temporales");
        assert_eq!(fs::read(&ruta).unwrap(), b"vieja", "el destino no se toca");

        // Sin destino previo tampoco queda nada.
        let otra = dir.path().join("otra.bin");
        drop(preparar_temporal(&otra, b"x", 0o600).unwrap());
        assert_eq!(nombres(dir.path()), vec!["dato.bin"]);
    }

    #[test]
    fn si_colocar_falla_se_borra_el_temporal_y_el_destino_sigue_igual() {
        let dir = tempfile::tempdir().unwrap();
        // El destino es un directorio con algo dentro: rename(fichero,
        // directorio) falla.
        let destino = dir.path().join("destino");
        fs::create_dir(&destino).unwrap();
        fs::write(destino.join("dentro"), b"x").unwrap();
        let preparado = preparar_temporal(&destino, b"contenido", 0o600).unwrap();
        let error = preparado.colocar().unwrap_err();
        assert!(
            format!("{error:#}").contains("renombrando"),
            "el error dice qué falló: {error:#}"
        );
        assert_eq!(nombres(dir.path()), vec!["destino"], "sin temporales");
        assert_eq!(nombres(&destino), vec!["dentro"], "el destino no se toca");
    }

    #[test]
    fn preparar_crea_la_carpeta_y_aplica_el_modo_pedido() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join("a").join("b").join("dato.bin");
        let preparado = preparar_temporal(&ruta, b"x", 0o640).unwrap();
        preparado.colocar().unwrap();
        assert_eq!(fs::metadata(&ruta).unwrap().mode() & 0o777, 0o640);
        assert_eq!(nombres(&dir.path().join("a").join("b")), vec!["dato.bin"]);
    }

    #[test]
    fn dos_temporales_del_mismo_destino_no_chocan() {
        let dir = tempfile::tempdir().unwrap();
        let ruta = dir.path().join("dato.bin");
        // Muchos a la vez y desde varios hilos: cada uno tiene su nombre.
        let preparados: Vec<TemporalPreparado> = std::thread::scope(|ambito| {
            let hilos: Vec<_> = (0..8)
                .map(|n| {
                    let ruta = &ruta;
                    ambito.spawn(move || preparar_temporal(ruta, &[n], 0o600).unwrap())
                })
                .collect();
            hilos.into_iter().map(|hilo| hilo.join().unwrap()).collect()
        });
        assert_eq!(temporales(dir.path()).len(), 8);
        // Se coloca uno y los demás se sueltan: queda el colocado y nada más.
        let mut preparados = preparados.into_iter();
        let primero = preparados.next().unwrap();
        let contenido = fs::read(&primero.temporal).unwrap();
        primero.colocar().unwrap();
        drop(preparados);
        assert_eq!(nombres(dir.path()), vec!["dato.bin"]);
        assert_eq!(fs::read(&ruta).unwrap(), contenido);
    }

    #[test]
    fn un_temporal_no_sigue_un_enlace_plantado_en_la_carpeta() {
        let dir = tempfile::tempdir().unwrap();
        let fuera = tempfile::tempdir().unwrap();
        let victima = fuera.path().join("victima");
        fs::write(&victima, b"intacta").unwrap();
        // El destino es un enlace: se sustituye el enlace, nunca se escribe en
        // lo que apunta.
        let ruta = dir.path().join("dato.bin");
        std::os::unix::fs::symlink(&victima, &ruta).unwrap();
        preparar_temporal(&ruta, b"nueva", 0o600)
            .unwrap()
            .colocar()
            .unwrap();
        assert_eq!(fs::read(&victima).unwrap(), b"intacta");
        assert!(!fs::symlink_metadata(&ruta)
            .unwrap()
            .file_type()
            .is_symlink());
        assert_eq!(fs::read(&ruta).unwrap(), b"nueva");
    }

    #[test]
    fn tolerante_tambien_limpia_si_el_rename_falla() {
        let dir = tempfile::tempdir().unwrap();
        let destino = dir.path().join("destino");
        fs::create_dir(&destino).unwrap();
        assert!(escribir_atomico_tolerante(&destino, b"c", 0o600).is_err());
        assert_eq!(nombres(dir.path()), vec!["destino"]);
    }
}
