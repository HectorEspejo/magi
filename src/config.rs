use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::ficheros::escribir_atomico;

pub use magi_nucleo::configuracion::SeccionSincronizacion;
pub use magi_nucleo::rutas::Rutas;

/// Rutas de este equipo: el núcleo no lee el entorno, así que las descubre
/// aquí la crate directories.
pub fn descubrir_rutas() -> Result<Rutas> {
    // En Termux, siempre del entorno (`$HOME`, `XDG_*`, `$TMPDIR`, `$PREFIX`)
    // y nunca del uid: bionic no sabe dónde está el home de Termux (D383).
    if crate::termux::es_termux() {
        return rutas_de_termux(&crate::termux::EntornoTermux::del_proceso());
    }
    let dirs = directories::ProjectDirs::from("org", "4d3", "magi")
        .context("no se pudo determinar el directorio de datos del usuario")?;
    let hogar = directories::BaseDirs::new()
        .context("no se pudo determinar el directorio personal")?
        .home_dir()
        .to_path_buf();
    Ok(Rutas::nuevas(
        dirs.data_dir().to_path_buf(),
        dirs.config_dir().to_path_buf(),
        dirs.state_dir()
            .unwrap_or_else(|| dirs.data_dir())
            .to_path_buf(),
        hogar,
        runtime_del_usuario(),
    ))
}

/// Las rutas de Termux a partir de un entorno dado (el del proceso en
/// producción, uno de mentira en las pruebas). Si falta algo, el error lleva
/// la instrucción.
#[doc(hidden)]
pub fn rutas_de_termux(entorno: &crate::termux::EntornoTermux) -> Result<Rutas> {
    let rutas = crate::termux::rutas::calcular(entorno)
        .map_err(|error| anyhow::anyhow!("rutas de Termux: {error}"))?;
    Ok(Rutas::nuevas(
        rutas.datos,
        rutas.config,
        rutas.estado,
        rutas.hogar,
        rutas.runtime,
    ))
}

/// Plataforma de este equipo: los valores que entiende el formato de
/// sincronización. En Termux es `android`, el valor que el núcleo ya conoce
/// por la app (nada en el núcleo decide por él).
pub fn plataforma_actual() -> &'static str {
    if crate::termux::es_termux() {
        return "android";
    }
    match std::env::consts::OS {
        "linux" => "linux",
        "macos" => "macos",
        "android" => "android",
        _ => "linux",
    }
}

/// Nombre por defecto de este equipo: el hostname, o «magi» si no se puede
/// leer. Nunca es vacío: el nombre viaja en el fichero. En Termux el nombre
/// del sistema es `localhost` y no sirve: sale del modelo del móvil
/// (`termux-<modelo>`).
pub fn nombre_actual() -> String {
    if crate::termux::es_termux() {
        let modelo = crate::termux::Propiedades::del_sistema()
            .modelo()
            .unwrap_or_default();
        return crate::termux::nombre_equipo(&modelo);
    }
    match nix::unistd::gethostname() {
        Ok(nombre) => {
            let texto = nombre.to_string_lossy().trim().to_string();
            let texto = texto.split('.').next().unwrap_or(&texto).trim().to_string();
            if texto.is_empty() {
                "magi".to_string()
            } else {
                texto
            }
        }
        Err(_) => "magi".to_string(),
    }
}

/// Directorio de ejecución para el proceso real, según el sistema (Linux y
/// macOS).
fn runtime_del_usuario() -> std::path::PathBuf {
    // Termux no pasa por aquí: `descubrir_rutas` calcula su directorio de
    // ejecución con `termux::rutas` (no hay `/tmp`).
    if cfg!(target_os = "macos") {
        let dirs = directories::ProjectDirs::from("org", "4d3", "magi");
        if let Some(dirs) = dirs {
            return dirs.cache_dir().join("magi");
        }
        return std::env::temp_dir().join("magi");
    }
    if let Ok(ruta) = std::env::var("XDG_RUNTIME_DIR") {
        if !ruta.is_empty() {
            return std::path::PathBuf::from(ruta).join("magi");
        }
    }
    let uid = nix::unistd::Uid::current().as_raw();
    std::path::PathBuf::from("/tmp").join(format!("magi-{uid}"))
}

pub const PREFIJO_POR_DEFECTO: &str = "Ctrl+]";

/// Sección `[flota]` de `config.toml`.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SeccionFlota {
    /// Segundos entre auto-refrescos; 0 = desactivado y mínimo 15.
    pub auto_refresco_seg: u64,
    pub umbrales: crate::flota::estado::Umbrales,
    /// `[flota.atajos]`: tecla (una letra) → nombre de snippet, sobre el host
    /// seleccionado en Flota.
    pub atajos: std::collections::BTreeMap<String, String>,
}

/// Teclas que ya usa la vista Flota: un atajo no puede quitárselas.
pub const TECLAS_DE_FLOTA: &[char] = &[
    's', 'j', 'k', 'r', 'R', '/', 'e', 'a', '?', 'q', '!',
    // Nueva sesión persistente (Fase 16).
    'N',
];

/// Valida `[flota.atajos]` contra las teclas de Flota y los snippets que
/// existen. Devuelve los atajos válidos (tecla, snippet) y un aviso por cada
/// uno que se ignora.
pub fn validar_atajos(
    atajos: &std::collections::BTreeMap<String, String>,
    snippets: &[String],
) -> (Vec<(char, String)>, Vec<String>) {
    let mut validos = Vec::new();
    let mut avisos = Vec::new();
    for (tecla, snippet) in atajos {
        let mut caracteres = tecla.chars();
        let (Some(caracter), None) = (caracteres.next(), caracteres.next()) else {
            avisos.push(format!("atajo «{tecla}» ignorado: debe ser una sola tecla"));
            continue;
        };
        if caracter.is_control() || caracter.is_whitespace() {
            avisos.push(format!("atajo «{tecla}» ignorado: no es una tecla válida"));
            continue;
        }
        if TECLAS_DE_FLOTA.contains(&caracter) {
            avisos.push(format!("atajo «{tecla}» ignorado: Flota ya usa esa tecla"));
            continue;
        }
        if !snippets.iter().any(|nombre| nombre == snippet) {
            avisos.push(format!(
                "atajo «{tecla}» ignorado: no existe el snippet «{snippet}»"
            ));
            continue;
        }
        validos.push((caracter, snippet.clone()));
    }
    (validos, avisos)
}

/// Sección `[deliberacion]` de `config.toml` (deliberación MAGI, Fase 6).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SeccionDeliberacion {
    /// BALTHASAR-2: antigüedad máxima del último backup.
    pub backup_horas: u64,
    /// MELCHIOR-1: antigüedad máxima del último sondeo antes de sondear.
    pub salud_max_min: u64,
    /// Plazo de cada comprobación, medido desde el inicio.
    pub limite_seg: u64,
    /// Caracteres mínimos del motivo de un forzado.
    pub motivo_min: usize,
}

impl Default for SeccionDeliberacion {
    fn default() -> Self {
        Self {
            backup_horas: 24,
            salud_max_min: 5,
            limite_seg: 2,
            motivo_min: 10,
        }
    }
}

/// Sección `[terminal]` de `config.toml`: comando para lanzar una ventana
/// nueva con MAGI y los ajustes de la vista Sesión (Fase 15).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SeccionTerminal {
    /// Ejemplo: «alacritty -e magi» (Linux) o «open -a Terminal magi» (macOS).
    pub comando: String,
    /// Líneas de historial por pestaña (0-100 000; 0 = sin historial).
    pub historial_lineas: u64,
    /// Tope de memoria del historial de una pestaña, en MiB (8-512). Manda
    /// sobre las líneas.
    pub historial_mib: u64,
    /// Usos del ratón propios de MAGI: rueda en el historial, clic para
    /// elegir panel y arrastre en el modo historial. El ratón del remoto se
    /// reenvía siempre que lo pida.
    pub raton: bool,
    /// Pedir al terminal exterior la desambiguación del teclado de kitty si la
    /// admite (para distinguir Mayús+Intro).
    pub teclado_mejorado: bool,
    /// Avisar al pegar varias líneas en un remoto sin pegado entre corchetes.
    pub avisar_pegado: bool,
    /// Programa que abre un enlace, sin shell; recibe la URL como único
    /// argumento.
    pub abrir_enlaces: String,
    /// Minutos que se reintenta la reconexión automática antes de rendirse
    /// (1-120).
    pub reconexion_max_min: u64,
}

impl Default for SeccionTerminal {
    fn default() -> Self {
        Self {
            comando: comando_terminal_por_defecto().to_string(),
            historial_lineas: 10_000,
            historial_mib: 64,
            raton: false,
            teclado_mejorado: true,
            avisar_pegado: true,
            abrir_enlaces: abrir_enlaces_por_defecto().to_string(),
            reconexion_max_min: 15,
        }
    }
}

fn abrir_enlaces_por_defecto() -> &'static str {
    abrir_enlaces_por_defecto_para(crate::termux::es_termux())
}

/// Lo que abre un enlace por defecto: en Termux, `termux-open-url` (Fase 17,
/// §5.3); en el escritorio, `open` en macOS y `xdg-open` en lo demás. Separada
/// para probar la rama de Termux sin depender del proceso.
#[doc(hidden)]
pub fn abrir_enlaces_por_defecto_para(termux: bool) -> &'static str {
    if termux {
        "termux-open-url"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    }
}

impl SeccionTerminal {
    /// Avisos por valores fuera de rango: no impiden arrancar, se acotan donde
    /// se usan y MAGI lo dice al arrancar (D261).
    #[must_use]
    pub fn validar(&self) -> Vec<String> {
        let mut avisos = Vec::new();
        if self.historial_lineas > 100_000 {
            avisos.push("[terminal] historial_lineas debe estar entre 0 y 100000".to_string());
        }
        if !(8..=512).contains(&self.historial_mib) {
            avisos.push("[terminal] historial_mib debe estar entre 8 y 512".to_string());
        }
        if !(1..=120).contains(&self.reconexion_max_min) {
            avisos.push("[terminal] reconexion_max_min debe estar entre 1 y 120".to_string());
        }
        if self.abrir_enlaces.trim().is_empty() {
            avisos.push("[terminal] abrir_enlaces no puede estar vacío".to_string());
        }
        avisos
    }

    /// Líneas de historial acotadas a su rango.
    #[must_use]
    pub fn historial_lineas_efectivo(&self) -> usize {
        self.historial_lineas.min(100_000) as usize
    }

    /// MiB de historial acotados a su rango.
    #[must_use]
    pub fn historial_mib_efectivo(&self) -> u64 {
        self.historial_mib.clamp(8, 512)
    }

    /// Minutos de reconexión acotados a su rango.
    #[must_use]
    pub fn reconexion_max_min_efectivo(&self) -> u64 {
        self.reconexion_max_min.clamp(1, 120)
    }
}

/// Cuándo sale el aviso del escritorio por una petición de agente (Fase 18).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AvisoEscritorioAgentes {
    /// Solo si no hay ninguna ventana de MAGI abierta (lo normal).
    #[default]
    SinVentana,
    /// Siempre, aunque haya ventana.
    Siempre,
    /// Nunca.
    Nunca,
}

/// Sección `[agentes]` de `config.toml`: la puerta para agentes de IA
/// (Fase 18, informe §5.6; Fase 18b, §5.6: modos y vía libre).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SeccionAgentes {
    /// Duración marcada al dar o renovar *mirar* o *con aprobación* (1-168 h).
    /// Sustituye a `permiso_horas` de la F18, sin alias.
    pub modo_horas: u64,
    /// Duración marcada al abrir la vía libre: 15, 60 o 240 min.
    pub libre_min: u64,
    /// Aviso en la barra antes de que acabe una vía libre (0-30 min; 0, sin
    /// aviso).
    pub aviso_libre_min: u64,
    /// Cuánto espera una petición pendiente antes de caducar (1-60 min).
    pub espera_aprobacion_min: u64,
    /// Cuándo sale el aviso del escritorio.
    pub aviso_escritorio: AvisoEscritorioAgentes,
    /// Operaciones a la vez por clave: todos los agentes juntos (1-8).
    pub simultaneas: u64,
    /// Plazo por defecto de `ejecutar` (5-600 s).
    pub plazo_orden_seg: u64,
    /// Tope de cada salida: 16 KiB del principio y el resto del final
    /// (16-1024 KiB).
    pub tope_salida_kib: u64,
    /// Tope por llamada de `leer_fichero` (16-1024 KiB).
    pub tope_lectura_kib: u64,
    /// `permiso_horas` de la F18, si el `config.toml` aún lo trae: no se usa
    /// (no es un alias de `modo_horas`), solo se avisa de que ya no existe. No
    /// se escribe nunca.
    #[serde(rename = "permiso_horas", skip_serializing)]
    pub permiso_horas_obsoleto: Option<toml::Value>,
}

impl Default for SeccionAgentes {
    fn default() -> Self {
        Self {
            modo_horas: 8,
            libre_min: 60,
            aviso_libre_min: 5,
            espera_aprobacion_min: 10,
            aviso_escritorio: AvisoEscritorioAgentes::SinVentana,
            simultaneas: 4,
            plazo_orden_seg: 60,
            tope_salida_kib: 64,
            tope_lectura_kib: 256,
            permiso_horas_obsoleto: None,
        }
    }
}

impl SeccionAgentes {
    /// Avisos por valores fuera de rango: no impiden arrancar, se acotan donde
    /// se usan y MAGI lo dice al arrancar.
    #[must_use]
    pub fn validar(&self) -> Vec<String> {
        let mut avisos = Vec::new();
        if self.permiso_horas_obsoleto.is_some() {
            avisos.push("[agentes] permiso_horas ya no existe: usa modo_horas".to_string());
        }
        if !(1..=168).contains(&self.modo_horas) {
            avisos.push("[agentes] modo_horas debe estar entre 1 y 168".to_string());
        }
        if !DURACIONES_LIBRE_MIN.contains(&self.libre_min) {
            avisos.push(format!(
                "[agentes] libre_min debe ser 15, 60 o 240: se usa {}",
                self.libre_min_efectivo()
            ));
        }
        if self.aviso_libre_min > 30 {
            avisos.push("[agentes] aviso_libre_min debe estar entre 0 y 30".to_string());
        }
        if !(1..=60).contains(&self.espera_aprobacion_min) {
            avisos.push("[agentes] espera_aprobacion_min debe estar entre 1 y 60".to_string());
        }
        if !(1..=8).contains(&self.simultaneas) {
            avisos.push("[agentes] simultaneas debe estar entre 1 y 8".to_string());
        }
        if !(5..=600).contains(&self.plazo_orden_seg) {
            avisos.push("[agentes] plazo_orden_seg debe estar entre 5 y 600".to_string());
        }
        if !(16..=1024).contains(&self.tope_salida_kib) {
            avisos.push("[agentes] tope_salida_kib debe estar entre 16 y 1024".to_string());
        }
        if !(16..=1024).contains(&self.tope_lectura_kib) {
            avisos.push("[agentes] tope_lectura_kib debe estar entre 16 y 1024".to_string());
        }
        avisos
    }

    /// Horas marcadas al dar o renovar *mirar* o *con aprobación*, acotadas a su
    /// rango.
    #[must_use]
    pub fn modo_horas_efectivo(&self) -> u32 {
        u32::try_from(self.modo_horas.clamp(1, 168)).unwrap_or(8)
    }

    /// Minutos marcados al abrir la vía libre: el de 15, 60 o 240 más cercano
    /// (con un empate, el menor).
    #[must_use]
    pub fn libre_min_efectivo(&self) -> u32 {
        let mut mejor = DURACIONES_LIBRE_MIN[0];
        for duracion in DURACIONES_LIBRE_MIN {
            if self.libre_min.abs_diff(duracion) < self.libre_min.abs_diff(mejor) {
                mejor = duracion;
            }
        }
        u32::try_from(mejor).unwrap_or(60)
    }

    /// El aviso antes de que acabe una vía libre, acotado a 30 min; `None` con
    /// 0 (sin aviso).
    #[must_use]
    pub fn aviso_libre_efectivo(&self) -> Option<Duration> {
        let minutos = self.aviso_libre_min.min(30);
        (minutos > 0).then(|| Duration::from_secs(minutos * 60))
    }

    /// Minutos que espera una petición pendiente, acotados a su rango.
    #[must_use]
    pub fn espera_aprobacion_efectiva(&self) -> Duration {
        Duration::from_secs(self.espera_aprobacion_min.clamp(1, 60) * 60)
    }

    /// Operaciones simultáneas por clave, acotadas a su rango.
    #[must_use]
    pub fn simultaneas_efectivo(&self) -> usize {
        self.simultaneas.clamp(1, 8) as usize
    }

    /// Plazo por defecto de `ejecutar`, acotado a su rango.
    #[must_use]
    pub fn plazo_orden_efectivo(&self) -> Duration {
        Duration::from_secs(self.plazo_orden_seg.clamp(5, 600))
    }

    /// Tope de cada salida en KiB, acotado a su rango.
    #[must_use]
    pub fn tope_salida_kib_efectivo(&self) -> usize {
        self.tope_salida_kib.clamp(16, 1024) as usize
    }

    /// Tope por llamada de `leer_fichero` en KiB, acotado a su rango.
    #[must_use]
    pub fn tope_lectura_kib_efectivo(&self) -> usize {
        self.tope_lectura_kib.clamp(16, 1024) as usize
    }
}

/// Las duraciones de la vía libre que valen en `libre_min` (las de
/// `almacen::agentes::DURACIONES_LIBRE_MIN`).
const DURACIONES_LIBRE_MIN: [u64; 3] = [15, 60, 240];

/// Sección `[persistentes]` de `config.toml`: el vigilante y la lista de
/// sesiones persistentes (Fase 16, §5.3).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SeccionPersistentes {
    /// Cada cuánto comprueba el servidor las fichas, con alguna ventana
    /// conectada (30-600 s).
    pub vigilar_seg: u64,
    /// Refresco de la lista con el bloque «Persistentes» a la vista (10-300 s).
    pub refresco_seg: u64,
    /// Días sin actividad para marcar una sesión como «antigua» (1-365).
    pub antigua_dias: u64,
    /// Líneas de la vista previa de una sesión (5-100).
    pub vista_previa_lineas: u64,
    /// Solo pruebas: periodo del vigilante en milisegundos, por debajo del
    /// mínimo de `vigilar_seg`. No se lee ni se escribe en `config.toml`; con 0
    /// (lo normal) manda `vigilar_seg`.
    #[serde(skip)]
    #[doc(hidden)]
    pub vigilar_ms_pruebas: u64,
}

impl Default for SeccionPersistentes {
    fn default() -> Self {
        Self {
            vigilar_seg: 60,
            refresco_seg: 30,
            antigua_dias: 7,
            vista_previa_lineas: 20,
            vigilar_ms_pruebas: 0,
        }
    }
}

impl SeccionPersistentes {
    /// Avisos por valores fuera de rango: no impiden arrancar, se acotan donde
    /// se usan y MAGI lo dice al arrancar (D261).
    #[must_use]
    pub fn validar(&self) -> Vec<String> {
        let mut avisos = Vec::new();
        if !(30..=600).contains(&self.vigilar_seg) {
            avisos.push("[persistentes] vigilar_seg debe estar entre 30 y 600".to_string());
        }
        if !(10..=300).contains(&self.refresco_seg) {
            avisos.push("[persistentes] refresco_seg debe estar entre 10 y 300".to_string());
        }
        if !(1..=365).contains(&self.antigua_dias) {
            avisos.push("[persistentes] antigua_dias debe estar entre 1 y 365".to_string());
        }
        if !(5..=100).contains(&self.vista_previa_lineas) {
            avisos.push("[persistentes] vista_previa_lineas debe estar entre 5 y 100".to_string());
        }
        avisos
    }

    /// Segundos entre comprobaciones del vigilante, acotados a su rango.
    #[must_use]
    pub fn vigilar_seg_efectivo(&self) -> u64 {
        self.vigilar_seg.clamp(30, 600)
    }

    /// Lo que espera el vigilante entre comprobaciones: `vigilar_seg` acotado
    /// o, solo en las pruebas, `vigilar_ms_pruebas`.
    #[must_use]
    pub fn periodo_vigilante(&self) -> Duration {
        if self.vigilar_ms_pruebas > 0 {
            Duration::from_millis(self.vigilar_ms_pruebas)
        } else {
            Duration::from_secs(self.vigilar_seg_efectivo())
        }
    }

    /// Segundos de refresco de la lista, acotados a su rango.
    #[must_use]
    pub fn refresco_seg_efectivo(&self) -> u64 {
        self.refresco_seg.clamp(10, 300)
    }

    /// Días sin actividad para «antigua», acotados a su rango.
    #[must_use]
    pub fn antigua_dias_efectivo(&self) -> u64 {
        self.antigua_dias.clamp(1, 365)
    }

    /// Líneas de la vista previa, acotadas a su rango.
    #[must_use]
    pub fn vista_previa_lineas_efectivo(&self) -> usize {
        self.vista_previa_lineas.clamp(5, 100) as usize
    }
}

fn comando_terminal_por_defecto() -> &'static str {
    if cfg!(target_os = "macos") {
        "open -a Terminal magi"
    } else {
        "alacritty -e magi"
    }
}

/// Sección `[archivos]` de `config.toml` (vista Archivos, F4).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SeccionArchivos {
    /// Globs que disparan el aviso antes de subir; vacío desactiva el aviso
    /// (la barra lo indica al abrir Archivos).
    pub avisar: Vec<String>,
    /// Mostrar los ficheros que empiezan por punto al abrir un panel.
    pub mostrar_ocultos: bool,
    /// Visor de ficheros; vacío usa `$PAGER` y, si no hay, `less`.
    pub pager: String,
    /// Editor de `E` (programa y argumentos, sin shell); vacío usa `$VISUAL`,
    /// `$EDITOR`, `nvim` y `vi`, por ese orden.
    pub editor: String,
    /// Exclusiones por defecto de una sincronización, con sintaxis de
    /// gitignore. Lo excluido no se crea, no se actualiza y nunca se borra.
    pub excluir: Vec<String>,
    /// Por encima de este tamaño, `E` pide confirmación antes de bajar el
    /// fichero.
    pub editar_max_mb: u64,
}

/// Exclusiones por defecto de `[archivos] excluir`. El `.magiignore` va
/// también: no se sincroniza salvo que se quite de la lista (§7.2, decisión
/// de Hector).
pub const EXCLUIR_POR_DEFECTO: [&str; 6] = [
    ".git/",
    "target/",
    "node_modules/",
    "__pycache__/",
    ".DS_Store",
    ".magiignore",
];

impl Default for SeccionArchivos {
    fn default() -> Self {
        Self {
            avisar: crate::archivos::sensibles::AVISO_POR_DEFECTO
                .iter()
                .map(|patron| patron.to_string())
                .collect(),
            mostrar_ocultos: false,
            pager: String::new(),
            editor: String::new(),
            excluir: EXCLUIR_POR_DEFECTO
                .iter()
                .map(|patron| patron.to_string())
                .collect(),
            editar_max_mb: 10,
        }
    }
}

/// Visor de ficheros de la vista Archivos: `[archivos] pager`, luego `$PAGER`
/// y, si no hay ninguno, `less`.
pub fn pager_por_defecto(seccion: &SeccionArchivos) -> String {
    if !seccion.pager.trim().is_empty() {
        return seccion.pager.trim().to_string();
    }
    match std::env::var("PAGER") {
        Ok(valor) if !valor.trim().is_empty() => valor.trim().to_string(),
        _ => "less".to_string(),
    }
}

/// Sección `[servidor]` de `config.toml`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SeccionServidor {
    /// Segundos sin clientes ni sesiones antes de que el servidor se apague.
    pub gracia_apagado_seg: u64,
}

impl Default for SeccionServidor {
    fn default() -> Self {
        Self {
            gracia_apagado_seg: 10,
        }
    }
}

/// Sección `[escritorio]` de `config.toml` (Fase 12).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SeccionEscritorio {
    /// `auto` o una orden con `{url}`, por ejemplo `brave --app={url}`.
    pub navegador: String,
    /// Segundos sin visor antes de cerrar una sesión de escritorio (10-3600).
    pub gracia_seg: u64,
    /// Puerto del servidor del visor (0 = libre, o entre 1024 y 65535).
    pub puerto_visor: u16,
    /// Distribución que se anuncia a Windows: `auto` (sale de `LANG`) o una
    /// distribución como `es-ES`.
    pub distribucion_teclado: String,
    /// Ofrecer AVC420 a Windows; `false` fuerza los rectángulos. Hoy MAGI no
    /// anuncia el canal EGFX (ver la desviación 15 del informe de la Fase 12),
    /// así que la opción queda preparada y RDP va siempre por rectángulos.
    pub h264: bool,
}

impl Default for SeccionEscritorio {
    fn default() -> Self {
        Self {
            navegador: "auto".to_string(),
            gracia_seg: 60,
            puerto_visor: 0,
            distribucion_teclado: "auto".to_string(),
            h264: true,
        }
    }
}

impl SeccionEscritorio {
    /// Valida la sección y devuelve un aviso legible por cada problema (§5.4).
    pub fn validar(&self) -> Vec<String> {
        let mut avisos = Vec::new();
        let navegador = self.navegador.trim();
        if navegador.is_empty() {
            avisos.push(
                "[escritorio] navegador está vacío: usa auto o una orden con {url}".to_string(),
            );
        } else if navegador != "auto" && !navegador.contains("{url}") {
            avisos.push("[escritorio] navegador no lleva {url}: no se sabrá qué abrir".to_string());
        }
        if !(10..=3600).contains(&self.gracia_seg) {
            avisos.push("[escritorio] gracia_seg debe estar entre 10 y 3600 segundos".to_string());
        }
        if self.puerto_visor != 0 && self.puerto_visor < 1024 {
            avisos.push(
                "[escritorio] puerto_visor debe ser 0 (libre) o un puerto desde 1024".to_string(),
            );
        }
        if crate::escritorio::validar_teclado(&self.distribucion_teclado).is_err() {
            avisos.push(
                "[escritorio] distribucion_teclado debe ser auto o algo como es-ES".to_string(),
            );
        }
        avisos
    }

    /// Distribución efectiva: la de la configuración o, si es `auto`, la que
    /// salga de `LANG`.
    pub fn distribucion_efectiva(&self) -> String {
        if self.distribucion_teclado == "auto" {
            crate::escritorio::distribucion_desde_lang(std::env::var("LANG").ok().as_deref())
        } else {
            self.distribucion_teclado.clone()
        }
    }
}

/// Sección `[servicios]` de `config.toml` (Fase 13, §5.3).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct SeccionServicios {
    /// Segundos entre refrescos de la vista abierta (5-300; `0` = solo al
    /// entrar y con `r`).
    pub refresco_seg: u64,
    /// Espera máxima al estado final de una acción (5-300).
    pub espera_seg: u64,
    /// Tamaño del anillo del panel de logs (1 000-100 000).
    pub lineas_log: usize,
    /// Líneas anteriores al abrir los logs (0-5 000).
    pub lineas_iniciales: u32,
    /// Motores de contenedores, por orden de preferencia (§7.12: con los dos,
    /// se usa el primero). Vacío = sin contenedores.
    pub contenedores: Vec<String>,
    /// Unidades críticas: las que pueden cortar la conexión con el host
    /// (§7.9). Admiten patrones con `*`.
    pub criticas: Vec<String>,
    /// Minutos sin uso tras los que se olvida la contraseña de sudo
    /// (0-15; `0` = pedirla siempre).
    pub sudo_memoria_min: u64,
}

impl Default for SeccionServicios {
    fn default() -> Self {
        Self {
            refresco_seg: magi_nucleo::servicios::limites::REFRESCO_POR_DEFECTO_SEG,
            espera_seg: magi_nucleo::servicios::limites::ESPERA_POR_DEFECTO_SEG,
            lineas_log: magi_nucleo::servicios::limites::LINEAS_LOG_POR_DEFECTO,
            lineas_iniciales: magi_nucleo::servicios::limites::LINEAS_INICIALES_POR_DEFECTO,
            contenedores: magi_nucleo::servicios::limites::MOTORES_POR_DEFECTO
                .iter()
                .map(|motor| motor.to_string())
                .collect(),
            criticas: magi_nucleo::servicios::limites::CRITICAS_POR_DEFECTO
                .iter()
                .map(|unidad| unidad.to_string())
                .collect(),
            sudo_memoria_min: magi_nucleo::servicios::limites::SUDO_MEMORIA_MIN_POR_DEFECTO,
        }
    }
}

impl SeccionServicios {
    /// Valida la sección y devuelve un aviso legible por cada problema (§5.3).
    pub fn validar(&self) -> Vec<String> {
        let mut avisos = Vec::new();
        if !(5..=300).contains(&self.refresco_seg) && self.refresco_seg != 0 {
            avisos.push(
                "[servicios] refresco_seg debe estar entre 5 y 300 segundos (0 = sin refresco)"
                    .to_string(),
            );
        }
        if !(5..=300).contains(&self.espera_seg) {
            avisos.push("[servicios] espera_seg debe estar entre 5 y 300 segundos".to_string());
        }
        if !(1_000..=100_000).contains(&self.lineas_log) {
            avisos.push("[servicios] lineas_log debe estar entre 1000 y 100000".to_string());
        }
        if self.lineas_iniciales > 5_000 {
            avisos.push("[servicios] lineas_iniciales no puede pasar de 5000".to_string());
        }
        let mut vistos = std::collections::BTreeSet::new();
        for motor in &self.contenedores {
            if !matches!(motor.as_str(), "docker" | "podman") {
                avisos.push(format!(
                    "[servicios] contenedores solo admite docker o podman, no «{motor}»"
                ));
            } else if !vistos.insert(motor.clone()) {
                avisos.push(format!("[servicios] contenedores repite «{motor}»"));
            }
        }
        avisos.extend(magi_nucleo::servicios::orden::validar_criticas(
            &self.criticas,
        ));
        if self.sudo_memoria_min > 15 {
            avisos.push("[servicios] sudo_memoria_min debe estar entre 0 y 15 minutos".to_string());
        }
        avisos
    }

    /// Motores efectivos, en el orden de preferencia configurado.
    pub fn motores(&self) -> Vec<magi_nucleo::servicios::MotorNombre> {
        self.contenedores
            .iter()
            .filter_map(|motor| magi_nucleo::servicios::MotorNombre::desde_texto(motor))
            .collect()
    }

    /// Segundos de refresco efectivos (0 = sin refresco).
    pub fn refresco_efectivo(&self) -> u64 {
        self.refresco_seg
    }
}

/// Contenido de `~/.config/magi/config.toml`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Prefijo de escape de la vista Sesión, p. ej. «Ctrl+]».
    pub prefijo_escape: String,
    /// Regenerar `magi_config` al guardar una ficha.
    pub exportar_al_guardar: bool,
    /// `auto`, `fijo` o la ruta a un tema de Alacritty.
    pub tema: String,
    /// Forzar el modo degradado ASCII.
    pub terminal_ascii: bool,
    /// Sondeo de flota: auto-refresco y umbrales.
    pub flota: SeccionFlota,
    /// Ventana nueva de terminal: `[terminal] comando`.
    pub terminal: SeccionTerminal,
    /// Servidor de sesiones: `[servidor] gracia_apagado_seg`.
    pub servidor: SeccionServidor,
    /// Vista Archivos: `[archivos] avisar`, `mostrar_ocultos`, `pager`.
    pub archivos: SeccionArchivos,
    /// Deliberación MAGI: `[deliberacion]` plazos y mínimos.
    pub deliberacion: SeccionDeliberacion,
    /// Sincronización del inventario: `[sincronizacion]` carpeta y umbrales.
    pub sincronizacion: SeccionSincronizacion,
    /// Escritorio remoto: `[escritorio]` navegador, gracia y visor.
    pub escritorio: SeccionEscritorio,
    /// Servicios, contenedores y logs: `[servicios]` (Fase 13).
    pub servicios: SeccionServicios,
    /// Sesiones persistentes: `[persistentes]` vigilante, refresco, «antigua»
    /// y vista previa (Fase 16).
    pub persistentes: SeccionPersistentes,
    /// Puerta para agentes de IA: `[agentes]` permisos, esperas y topes
    /// (Fase 18).
    pub agentes: SeccionAgentes,
    /// Termux: `[termux]` wake lock, avisos de Android, plazo de las órdenes y
    /// sondeo de la carpeta de sincronización (Fase 17). Fuera de Termux se
    /// ignora sin avisar y, si es la de siempre, ni se escribe.
    #[serde(skip_serializing_if = "SeccionTermux::omitir")]
    pub termux: SeccionTermux,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            prefijo_escape: PREFIJO_POR_DEFECTO.to_string(),
            exportar_al_guardar: true,
            tema: "auto".to_string(),
            terminal_ascii: false,
            flota: SeccionFlota::default(),
            terminal: SeccionTerminal::default(),
            servidor: SeccionServidor::default(),
            archivos: SeccionArchivos::default(),
            deliberacion: SeccionDeliberacion::default(),
            sincronizacion: SeccionSincronizacion::default(),
            escritorio: SeccionEscritorio::default(),
            servicios: SeccionServicios::default(),
            persistentes: SeccionPersistentes::default(),
            agentes: SeccionAgentes::default(),
            termux: SeccionTermux::default(),
        }
    }
}

/// `[termux]` (Fase 17, §5.3): solo cuenta en Termux.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SeccionTermux {
    /// `auto`: el servidor toma el wake lock mientras tiene trabajo y 30 s
    /// después; `nunca`: no lo toca.
    pub wake_lock: String,
    /// Avisos de Android con Termux:API cuando una sesión o pestaña pide
    /// atención sin nadie mirando.
    pub avisos: bool,
    /// Plazo de cada orden de Termux (2-30 s).
    pub api_plazo_seg: u64,
    /// Cada cuánto se mira la carpeta de sincronización con MAGI abierto
    /// (10-600 s), en vez de `notify`.
    pub sincronizacion_sondeo_seg: u64,
}

impl Default for SeccionTermux {
    fn default() -> Self {
        Self {
            wake_lock: "auto".to_string(),
            avisos: true,
            api_plazo_seg: 5,
            sincronizacion_sondeo_seg: 30,
        }
    }
}

impl SeccionTermux {
    /// `skip_serializing_if` de `[termux]`: en Linux y macOS, con los valores
    /// de siempre, la sección no aparece en `config.toml`; si alguien la
    /// escribió (un `config.toml` compartido con su móvil), se conserva. En
    /// Termux se escribe siempre, para que se vea qué se puede ajustar.
    #[must_use]
    pub fn omitir(&self) -> bool {
        self.omitir_para(crate::termux::es_termux())
    }

    fn omitir_para(&self, termux: bool) -> bool {
        !termux && *self == Self::default()
    }

    /// Avisos por valores fuera de rango: no impiden arrancar, se acotan donde
    /// se usan y MAGI lo dice al arrancar (D261). Fuera de Termux, `[termux]`
    /// se ignora sin avisar.
    #[must_use]
    pub fn validar(&self) -> Vec<String> {
        self.validar_para(crate::termux::es_termux())
    }

    fn validar_para(&self, termux: bool) -> Vec<String> {
        let mut avisos = Vec::new();
        if !termux {
            return avisos;
        }
        if !matches!(self.wake_lock.trim(), "auto" | "nunca") {
            avisos.push("[termux] wake_lock debe ser \"auto\" o \"nunca\"".to_string());
        }
        if !(2..=30).contains(&self.api_plazo_seg) {
            avisos.push("[termux] api_plazo_seg debe estar entre 2 y 30".to_string());
        }
        if !(10..=600).contains(&self.sincronizacion_sondeo_seg) {
            avisos.push("[termux] sincronizacion_sondeo_seg debe estar entre 10 y 600".to_string());
        }
        avisos
    }

    /// ¿El servidor gestiona el wake lock? Todo lo que no sea `nunca` es
    /// `auto` (el aviso ya lo dijo al arrancar).
    #[must_use]
    pub fn wake_lock_auto(&self) -> bool {
        self.wake_lock.trim() != "nunca"
    }

    /// Plazo de cada orden de Termux, acotado a su rango.
    #[must_use]
    pub fn api_plazo(&self) -> Duration {
        Duration::from_secs(self.api_plazo_seg.clamp(2, 30))
    }

    /// Cada cuánto se sondea la carpeta de sincronización, acotado a su rango.
    #[must_use]
    pub fn sincronizacion_sondeo(&self) -> Duration {
        Duration::from_secs(self.sincronizacion_sondeo_seg.clamp(10, 600))
    }
}

impl Config {
    /// Carga la configuración; si no existe la crea con los valores por
    /// defecto. Devuelve un aviso legible si el fichero no se pudo leer.
    pub fn cargar(ruta: &Path) -> (Self, Option<String>) {
        match fs::read_to_string(ruta) {
            Ok(texto) => match toml::from_str::<Config>(&texto) {
                Ok(config) => {
                    // Los valores de [servicios], [terminal] y [persistentes]
                    // fuera de rango no impiden arrancar: se usan acotados
                    // donde se leen y se avisa aquí.
                    let mut avisos = config.servicios.validar();
                    avisos.extend(config.terminal.validar());
                    avisos.extend(config.persistentes.validar());
                    avisos.extend(config.agentes.validar());
                    avisos.extend(config.termux.validar());
                    let aviso = (!avisos.is_empty()).then(|| avisos.join(" · "));
                    (config, aviso)
                }
                Err(error) => (
                    Config::default(),
                    Some(format!("config.toml no válido: {error}")),
                ),
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                let config = Config::default();
                let aviso = match config.guardar(ruta) {
                    Ok(()) => None,
                    Err(error) => Some(format!("no se pudo crear config.toml: {error}")),
                };
                (config, aviso)
            }
            Err(error) => (
                Config::default(),
                Some(format!("no se pudo leer config.toml: {error}")),
            ),
        }
    }

    pub fn guardar(&self, ruta: &Path) -> Result<()> {
        let texto = toml::to_string_pretty(self).context("serializando config.toml")?;
        escribir_atomico(ruta, texto.as_bytes(), 0o600)
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn las_secciones_de_la_fase_6_se_leen_y_tienen_defectos() {
        let config: Config = toml::from_str(
            r#"
[flota.atajos]
u = "uptime"
N = "reiniciar nginx"

[deliberacion]
backup_horas = 48
"#,
        )
        .unwrap();
        assert_eq!(
            config.flota.atajos.get("u").map(String::as_str),
            Some("uptime")
        );
        assert_eq!(config.deliberacion.backup_horas, 48);
        assert_eq!(config.deliberacion.salud_max_min, 5);
        assert_eq!(config.deliberacion.limite_seg, 2);
        assert_eq!(config.deliberacion.motivo_min, 10);
        let vacia = Config::default();
        assert!(vacia.flota.atajos.is_empty());
    }

    /// Fase 8: `[archivos] editor`, `excluir` y `editar_max_mb`, con sus
    /// valores por defecto si faltan (un `config.toml` anterior no los trae).
    #[test]
    fn las_claves_de_archivos_de_la_fase_8_se_leen_y_tienen_defectos() {
        let config: Config = toml::from_str(
            r#"
[archivos]
editor = "hx"
excluir = ["*.log"]
editar_max_mb = 3
"#,
        )
        .unwrap();
        assert_eq!(config.archivos.editor, "hx");
        assert_eq!(config.archivos.excluir, vec!["*.log".to_string()]);
        assert_eq!(config.archivos.editar_max_mb, 3);
        let anterior: Config = toml::from_str("[archivos]\npager = \"less\"\n").unwrap();
        assert_eq!(anterior.archivos.editor, "");
        assert_eq!(anterior.archivos.editar_max_mb, 10);
        assert_eq!(
            anterior.archivos.excluir,
            vec![
                ".git/",
                "target/",
                "node_modules/",
                "__pycache__/",
                ".DS_Store",
                ".magiignore"
            ]
        );
    }

    #[test]
    fn los_atajos_invalidos_se_ignoran_con_aviso() {
        let atajos: std::collections::BTreeMap<String, String> = [
            ("u", "uptime"),
            ("r", "uptime"),
            ("xy", "uptime"),
            ("m", "reiniciar nginx"),
            ("N", "uptime"),
            ("z", "no existe"),
        ]
        .into_iter()
        .map(|(tecla, snippet)| (tecla.to_string(), snippet.to_string()))
        .collect();
        let (validos, avisos) = validar_atajos(
            &atajos,
            &["uptime".to_string(), "reiniciar nginx".to_string()],
        );
        assert_eq!(
            validos,
            vec![
                ('m', "reiniciar nginx".to_string()),
                ('u', "uptime".to_string())
            ]
        );
        // `N` (nueva sesión persistente) es de Flota desde la Fase 16.
        assert_eq!(avisos.len(), 4, "{avisos:?}");
        assert!(avisos.iter().any(|aviso| aviso.contains("Flota ya usa")));
        assert!(avisos.iter().any(|aviso| aviso.contains("una sola tecla")));
        assert!(avisos.iter().any(|aviso| aviso.contains("no existe")));
    }

    /// Fase 13: [servicios] se lee con sus valores por defecto y se valida
    /// con avisos claros; un config.toml anterior no trae la sección.
    #[test]
    fn las_claves_de_servicios_de_la_fase_13_se_leen_y_se_validan() {
        let config: Config = toml::from_str(
            r#"
[servicios]
refresco_seg = 20
espera_seg = 45
lineas_log = 20000
lineas_iniciales = 500
contenedores = ["podman"]
criticas = ["sshd.service", "wg-quick@*.service"]
sudo_memoria_min = 10
"#,
        )
        .unwrap();
        assert_eq!(config.servicios.refresco_seg, 20);
        assert_eq!(config.servicios.espera_seg, 45);
        assert_eq!(config.servicios.lineas_log, 20_000);
        assert_eq!(config.servicios.lineas_iniciales, 500);
        assert_eq!(
            config.servicios.motores(),
            vec![magi_nucleo::servicios::MotorNombre::Podman]
        );
        assert_eq!(config.servicios.sudo_memoria_min, 10);
        assert!(
            config.servicios.validar().is_empty(),
            "los valores son válidos"
        );

        let anterior: Config = toml::from_str("[archivos]\npager = \"less\"\n").unwrap();
        let defecto = SeccionServicios::default();
        assert_eq!(anterior.servicios.refresco_seg, defecto.refresco_seg);
        assert_eq!(anterior.servicios.espera_seg, 30);
        assert_eq!(anterior.servicios.lineas_log, 10_000);
        assert_eq!(anterior.servicios.lineas_iniciales, 200);
        assert_eq!(anterior.servicios.sudo_memoria_min, 5);
        assert_eq!(
            anterior.servicios.contenedores,
            vec!["docker".to_string(), "podman".to_string()]
        );
        assert!(anterior
            .servicios
            .criticas
            .iter()
            .any(|unidad| unidad == "sshd.service"));
        assert!(anterior.servicios.validar().is_empty());

        let malo: Config = toml::from_str(
            r#"
[servicios]
refresco_seg = 1
espera_seg = 1000
lineas_log = 10
lineas_iniciales = 9000
contenedores = ["docker", "docker", "lxc"]
criticas = ["ssh d.service"]
sudo_memoria_min = 99
"#,
        )
        .unwrap();
        let avisos = malo.servicios.validar();
        assert!(avisos.iter().any(|aviso| aviso.contains("refresco_seg")));
        assert!(avisos.iter().any(|aviso| aviso.contains("espera_seg")));
        assert!(avisos.iter().any(|aviso| aviso.contains("lineas_log")));
        assert!(avisos
            .iter()
            .any(|aviso| aviso.contains("lineas_iniciales")));
        assert!(avisos.iter().any(|aviso| aviso.contains("docker")));
        assert!(avisos.iter().any(|aviso| aviso.contains("criticas")));
        assert!(avisos
            .iter()
            .any(|aviso| aviso.contains("sudo_memoria_min")));
        assert_eq!(avisos.len(), 8, "{avisos:?}");
    }

    /// Fase 16: [persistentes] se lee con sus valores por defecto, se acota
    /// donde se usa y se avisa de lo que está fuera de rango (D261); un
    /// config.toml anterior no trae la sección y sigue valiendo.
    #[test]
    fn las_claves_de_persistentes_de_la_fase_16_se_leen_se_acotan_y_se_avisa() {
        let anterior: Config = toml::from_str("[archivos]\npager = \"less\"\n").unwrap();
        assert_eq!(anterior.persistentes.vigilar_seg, 60);
        assert_eq!(anterior.persistentes.refresco_seg, 30);
        assert_eq!(anterior.persistentes.antigua_dias, 7);
        assert_eq!(anterior.persistentes.vista_previa_lineas, 20);
        assert!(anterior.persistentes.validar().is_empty());
        assert_eq!(anterior.persistentes.vigilar_seg_efectivo(), 60);
        assert_eq!(anterior.persistentes.vista_previa_lineas_efectivo(), 20);

        let valida: Config = toml::from_str(
            r#"
[persistentes]
vigilar_seg = 30
refresco_seg = 300
antigua_dias = 365
vista_previa_lineas = 5
"#,
        )
        .unwrap();
        assert!(
            valida.persistentes.validar().is_empty(),
            "los límites valen"
        );
        assert_eq!(valida.persistentes.vigilar_seg_efectivo(), 30);
        assert_eq!(valida.persistentes.refresco_seg_efectivo(), 300);
        assert_eq!(valida.persistentes.antigua_dias_efectivo(), 365);
        assert_eq!(valida.persistentes.vista_previa_lineas_efectivo(), 5);

        let parcial: Config = toml::from_str("[persistentes]\nantigua_dias = 30\n").unwrap();
        assert_eq!(parcial.persistentes.antigua_dias, 30);
        assert_eq!(
            parcial.persistentes.vigilar_seg, 60,
            "lo que falta, por defecto"
        );

        let bajo: Config = toml::from_str(
            r#"
[persistentes]
vigilar_seg = 1
refresco_seg = 1
antigua_dias = 0
vista_previa_lineas = 1
"#,
        )
        .unwrap();
        let avisos = bajo.persistentes.validar();
        for clave in [
            "vigilar_seg",
            "refresco_seg",
            "antigua_dias",
            "vista_previa_lineas",
        ] {
            assert!(
                avisos.iter().any(|aviso| aviso.contains(clave)),
                "falta el aviso de {clave}: {avisos:?}"
            );
        }
        assert_eq!(avisos.len(), 4, "{avisos:?}");
        assert_eq!(bajo.persistentes.vigilar_seg_efectivo(), 30);
        assert_eq!(bajo.persistentes.refresco_seg_efectivo(), 10);
        assert_eq!(bajo.persistentes.antigua_dias_efectivo(), 1);
        assert_eq!(bajo.persistentes.vista_previa_lineas_efectivo(), 5);

        let alto: Config = toml::from_str(
            r#"
[persistentes]
vigilar_seg = 99999
refresco_seg = 99999
antigua_dias = 99999
vista_previa_lineas = 99999
"#,
        )
        .unwrap();
        assert_eq!(alto.persistentes.validar().len(), 4);
        assert_eq!(alto.persistentes.vigilar_seg_efectivo(), 600);
        assert_eq!(alto.persistentes.refresco_seg_efectivo(), 300);
        assert_eq!(alto.persistentes.antigua_dias_efectivo(), 365);
        assert_eq!(alto.persistentes.vista_previa_lineas_efectivo(), 100);
    }

    /// Un valor fuera de rango de [persistentes] no impide cargar la
    /// configuración: se devuelve entera, con el aviso de arranque.
    #[test]
    fn cargar_con_persistentes_fuera_de_rango_avisa_y_no_impide_arrancar() {
        let directorio = tempfile::tempdir().unwrap();
        let ruta = directorio.path().join("config.toml");
        std::fs::write(&ruta, "[persistentes]\nvigilar_seg = 5\nantigua_dias = 3\n").unwrap();
        let (config, aviso) = Config::cargar(&ruta);
        assert_eq!(config.persistentes.antigua_dias, 3, "lo válido se respeta");
        assert_eq!(config.persistentes.vigilar_seg_efectivo(), 30);
        let aviso = aviso.expect("avisa del valor fuera de rango");
        assert!(aviso.contains("[persistentes] vigilar_seg"), "{aviso}");
        assert!(!aviso.contains("antigua_dias"), "{aviso}");
    }

    /// La sección nueva se escribe en un config.toml recién creado y se vuelve
    /// a leer igual, sin avisos.
    #[test]
    fn el_config_toml_nuevo_lleva_la_seccion_persistentes_y_se_relee_sin_avisos() {
        let directorio = tempfile::tempdir().unwrap();
        let ruta = directorio.path().join("config.toml");
        let (creada, aviso) = Config::cargar(&ruta);
        assert_eq!(aviso, None);
        let texto = std::fs::read_to_string(&ruta).unwrap();
        assert!(texto.contains("[persistentes]"), "{texto}");
        assert!(texto.contains("vigilar_seg = 60"), "{texto}");
        let (leida, aviso) = Config::cargar(&ruta);
        assert_eq!(aviso, None);
        assert_eq!(
            leida.persistentes.refresco_seg,
            creada.persistentes.refresco_seg
        );
        assert_eq!(leida.persistentes.vista_previa_lineas, 20);
    }

    /// `[agentes]` (Fase 18, §5.6, y 18b, §5.6): valores por defecto, rangos,
    /// acotado donde se usa y aviso de lo que está fuera de rango; un config.toml
    /// anterior no trae la sección y sigue valiendo.
    #[test]
    fn las_claves_de_agentes_se_leen_se_acotan_y_se_avisa() {
        let anterior: Config = toml::from_str("[archivos]\npager = \"less\"\n").unwrap();
        assert_eq!(anterior.agentes.modo_horas, 8);
        assert_eq!(anterior.agentes.libre_min, 60);
        assert_eq!(anterior.agentes.aviso_libre_min, 5);
        assert_eq!(anterior.agentes.espera_aprobacion_min, 10);
        assert_eq!(
            anterior.agentes.aviso_escritorio,
            AvisoEscritorioAgentes::SinVentana
        );
        assert_eq!(anterior.agentes.simultaneas, 4);
        assert_eq!(anterior.agentes.plazo_orden_seg, 60);
        assert_eq!(anterior.agentes.tope_salida_kib, 64);
        assert_eq!(anterior.agentes.tope_lectura_kib, 256);
        assert!(anterior.agentes.validar().is_empty());
        assert_eq!(anterior.agentes.modo_horas_efectivo(), 8);
        assert_eq!(anterior.agentes.libre_min_efectivo(), 60);
        assert_eq!(
            anterior.agentes.aviso_libre_efectivo(),
            Some(Duration::from_secs(300))
        );
        assert_eq!(
            anterior.agentes.espera_aprobacion_efectiva(),
            Duration::from_secs(600)
        );
        assert_eq!(
            anterior.agentes.plazo_orden_efectivo(),
            Duration::from_secs(60)
        );
        assert_eq!(anterior.agentes.tope_salida_kib_efectivo(), 64);

        let limites: Config = toml::from_str(
            r#"
[agentes]
modo_horas = 168
libre_min = 240
aviso_libre_min = 0
espera_aprobacion_min = 1
aviso_escritorio = "nunca"
simultaneas = 8
plazo_orden_seg = 5
tope_salida_kib = 1024
tope_lectura_kib = 16
"#,
        )
        .unwrap();
        assert!(limites.agentes.validar().is_empty(), "los límites valen");
        assert_eq!(
            limites.agentes.aviso_escritorio,
            AvisoEscritorioAgentes::Nunca
        );
        assert_eq!(limites.agentes.modo_horas_efectivo(), 168);
        assert_eq!(limites.agentes.libre_min_efectivo(), 240);
        assert_eq!(limites.agentes.aviso_libre_efectivo(), None, "0: sin aviso");
        assert_eq!(limites.agentes.simultaneas_efectivo(), 8);
        assert_eq!(limites.agentes.tope_lectura_kib_efectivo(), 16);

        let siempre: Config =
            toml::from_str("[agentes]\naviso_escritorio = \"siempre\"\n").unwrap();
        assert_eq!(
            siempre.agentes.aviso_escritorio,
            AvisoEscritorioAgentes::Siempre
        );
        assert_eq!(siempre.agentes.modo_horas, 8, "lo que falta, por defecto");

        let bajo: Config = toml::from_str(
            r#"
[agentes]
modo_horas = 0
libre_min = 0
espera_aprobacion_min = 0
simultaneas = 0
plazo_orden_seg = 1
tope_salida_kib = 1
tope_lectura_kib = 1
"#,
        )
        .unwrap();
        let avisos = bajo.agentes.validar();
        for clave in [
            "modo_horas",
            "libre_min",
            "espera_aprobacion_min",
            "simultaneas",
            "plazo_orden_seg",
            "tope_salida_kib",
            "tope_lectura_kib",
        ] {
            assert!(
                avisos.iter().any(|aviso| aviso.contains(clave)),
                "falta el aviso de {clave}: {avisos:?}"
            );
        }
        assert_eq!(avisos.len(), 7, "{avisos:?}");
        assert_eq!(bajo.agentes.modo_horas_efectivo(), 1);
        assert_eq!(bajo.agentes.libre_min_efectivo(), 15);
        assert_eq!(bajo.agentes.simultaneas_efectivo(), 1);
        assert_eq!(bajo.agentes.plazo_orden_efectivo(), Duration::from_secs(5));
        assert_eq!(bajo.agentes.tope_salida_kib_efectivo(), 16);

        let alto: Config = toml::from_str(
            r#"
[agentes]
modo_horas = 99999
libre_min = 99999
aviso_libre_min = 99999
espera_aprobacion_min = 99999
simultaneas = 99999
plazo_orden_seg = 99999
tope_salida_kib = 99999
tope_lectura_kib = 99999
"#,
        )
        .unwrap();
        assert_eq!(alto.agentes.validar().len(), 8);
        assert_eq!(alto.agentes.modo_horas_efectivo(), 168);
        assert_eq!(alto.agentes.libre_min_efectivo(), 240);
        assert_eq!(
            alto.agentes.aviso_libre_efectivo(),
            Some(Duration::from_secs(30 * 60))
        );
        assert_eq!(
            alto.agentes.espera_aprobacion_efectiva(),
            Duration::from_secs(3600)
        );
        assert_eq!(alto.agentes.simultaneas_efectivo(), 8);
        assert_eq!(
            alto.agentes.plazo_orden_efectivo(),
            Duration::from_secs(600)
        );
        assert_eq!(alto.agentes.tope_salida_kib_efectivo(), 1024);
        assert_eq!(alto.agentes.tope_lectura_kib_efectivo(), 1024);

        let invalido = toml::from_str::<Config>("[agentes]\naviso_escritorio = \"a_veces\"\n");
        assert!(
            invalido.is_err(),
            "un valor de enumeración desconocido no se acepta"
        );
    }

    /// `libre_min` fuera de 15, 60 o 240 se acota al más cercano, con aviso.
    #[test]
    fn libre_min_fuera_de_sus_valores_se_acota_al_mas_cercano() {
        for (dado, efectivo) in [
            (1, 15),
            (15, 15),
            (37, 15),
            (38, 60),
            (90, 60),
            (150, 60),
            (151, 240),
            (1000, 240),
        ] {
            let seccion = SeccionAgentes {
                libre_min: dado,
                ..SeccionAgentes::default()
            };
            assert_eq!(seccion.libre_min_efectivo(), efectivo, "{dado}");
            let avisa = seccion
                .validar()
                .iter()
                .any(|aviso| aviso.contains("libre_min"));
            assert_eq!(avisa, ![15, 60, 240].contains(&dado), "{dado}");
        }
    }

    /// `permiso_horas` de la F18 ya no existe: no es un alias de `modo_horas`,
    /// se ignora y se avisa; tampoco se vuelve a escribir.
    #[test]
    fn permiso_horas_se_ignora_con_un_aviso() {
        let viejo: Config = toml::from_str("[agentes]\npermiso_horas = 12\n").unwrap();
        assert_eq!(viejo.agentes.modo_horas, 8, "sin alias");
        let avisos = viejo.agentes.validar();
        assert_eq!(
            avisos,
            vec!["[agentes] permiso_horas ya no existe: usa modo_horas".to_string()]
        );
        let texto = toml::to_string_pretty(&viejo).unwrap();
        assert!(!texto.contains("permiso_horas"), "{texto}");
        assert!(texto.contains("modo_horas = 8"), "{texto}");
    }

    /// Un valor fuera de rango de [agentes] no impide cargar la configuración:
    /// se devuelve entera, con el aviso de arranque.
    #[test]
    fn cargar_con_agentes_fuera_de_rango_avisa_y_no_impide_arrancar() {
        let directorio = tempfile::tempdir().unwrap();
        let ruta = directorio.path().join("config.toml");
        std::fs::write(&ruta, "[agentes]\nsimultaneas = 99\nmodo_horas = 12\n").unwrap();
        let (config, aviso) = Config::cargar(&ruta);
        assert_eq!(config.agentes.modo_horas, 12, "lo válido se respeta");
        assert_eq!(config.agentes.simultaneas_efectivo(), 8);
        let aviso = aviso.expect("avisa del valor fuera de rango");
        assert!(aviso.contains("[agentes] simultaneas"), "{aviso}");
        assert!(!aviso.contains("modo_horas"), "{aviso}");
    }

    /// La sección nueva se escribe en un config.toml recién creado y se vuelve
    /// a leer igual, sin avisos.
    #[test]
    fn el_config_toml_nuevo_lleva_la_seccion_agentes_y_se_relee_sin_avisos() {
        let directorio = tempfile::tempdir().unwrap();
        let ruta = directorio.path().join("config.toml");
        let (creada, aviso) = Config::cargar(&ruta);
        assert_eq!(aviso, None);
        let texto = std::fs::read_to_string(&ruta).unwrap();
        assert!(texto.contains("[agentes]"), "{texto}");
        assert!(texto.contains("modo_horas = 8"), "{texto}");
        assert!(texto.contains("libre_min = 60"), "{texto}");
        assert!(texto.contains("aviso_libre_min = 5"), "{texto}");
        assert!(!texto.contains("permiso_horas"), "{texto}");
        assert!(
            texto.contains("aviso_escritorio = \"sin_ventana\""),
            "{texto}"
        );
        let (leida, aviso) = Config::cargar(&ruta);
        assert_eq!(aviso, None);
        assert_eq!(
            leida.agentes.tope_lectura_kib,
            creada.agentes.tope_lectura_kib
        );
        assert_eq!(
            leida.agentes.aviso_escritorio,
            AvisoEscritorioAgentes::SinVentana
        );
    }

    /// `[terminal] abrir_enlaces` por defecto (Fase 17, §5.3): `termux-open-url`
    /// en Termux y, en el escritorio, lo de siempre.
    #[test]
    fn abrir_enlaces_por_defecto_es_termux_open_url_solo_en_termux() {
        assert_eq!(abrir_enlaces_por_defecto_para(true), "termux-open-url");
        let escritorio = abrir_enlaces_por_defecto_para(false);
        assert_eq!(
            escritorio,
            if cfg!(target_os = "macos") {
                "open"
            } else {
                "xdg-open"
            }
        );
        // El valor por defecto es el de la plataforma de este proceso (también
        // si las pruebas se repiten con `MAGI_PLATAFORMA=termux`).
        assert_eq!(
            SeccionTerminal::default().abrir_enlaces,
            abrir_enlaces_por_defecto_para(crate::termux::es_termux())
        );
    }

    /// `[termux]` (Fase 17): valores por defecto, rangos acotados y avisos
    /// solo en Termux.
    #[test]
    fn la_seccion_termux_tiene_sus_defectos_y_se_acota_donde_se_usa() {
        let termux = SeccionTermux::default();
        assert_eq!(termux.wake_lock, "auto");
        assert!(termux.avisos);
        assert!(termux.wake_lock_auto());
        assert_eq!(termux.api_plazo(), Duration::from_secs(5));
        assert_eq!(termux.sincronizacion_sondeo(), Duration::from_secs(30));
        assert!(termux.validar_para(true).is_empty());

        let fuera = SeccionTermux {
            wake_lock: "nunca".to_string(),
            avisos: false,
            api_plazo_seg: 1,
            sincronizacion_sondeo_seg: 9_000,
        };
        assert!(!fuera.wake_lock_auto());
        assert_eq!(fuera.api_plazo(), Duration::from_secs(2));
        assert_eq!(fuera.sincronizacion_sondeo(), Duration::from_secs(600));
        let avisos = fuera.validar_para(true);
        assert_eq!(avisos.len(), 2, "{avisos:?}");
        assert!(avisos[0].contains("api_plazo_seg"), "{avisos:?}");
        assert!(
            avisos[1].contains("sincronizacion_sondeo_seg"),
            "{avisos:?}"
        );
        // Un valor de wake_lock que no existe se toma por `auto` y se dice.
        let raro = SeccionTermux {
            wake_lock: "siempre".to_string(),
            ..SeccionTermux::default()
        };
        assert!(raro.wake_lock_auto());
        assert!(raro.validar_para(true)[0].contains("wake_lock"));
        // Fuera de Termux no se avisa de nada.
        assert!(fuera.validar_para(false).is_empty());
        assert!(raro.validar_para(false).is_empty());
    }

    /// Fuera de Termux la sección no aparece en `config.toml` mientras sea la
    /// de siempre, pero una escrita a mano se conserva al guardar.
    #[test]
    fn la_seccion_termux_no_se_escribe_en_linux_salvo_que_se_haya_tocado() {
        let predeterminada = Config::default();
        assert!(predeterminada.termux.omitir_para(false));
        assert!(!predeterminada.termux.omitir_para(true));
        let texto = toml::to_string_pretty(&predeterminada).unwrap();
        assert!(!texto.contains("[termux]"), "{texto}");

        let directorio = tempfile::tempdir().unwrap();
        let ruta = directorio.path().join("config.toml");
        std::fs::write(&ruta, "[termux]\navisos = false\nwake_lock = \"nunca\"\n").unwrap();
        let (config, aviso) = Config::cargar(&ruta);
        assert_eq!(aviso, None, "fuera de Termux no se avisa");
        assert!(!config.termux.avisos);
        assert!(!config.termux.omitir_para(false), "tocada: se conserva");
        config.guardar(&ruta).unwrap();
        let texto = std::fs::read_to_string(&ruta).unwrap();
        assert!(texto.contains("[termux]"), "{texto}");
        assert!(texto.contains("avisos = false"), "{texto}");
    }
}
