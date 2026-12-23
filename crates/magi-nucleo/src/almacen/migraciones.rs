use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Context as _, Result};
use rusqlite::{params, Connection};
use uuid::Uuid;

use crate::sincronizacion::formato::NAMESPACE_IDENTIDADES;

use super::versiones;

/// Migraciones numeradas y aplicadas por `PRAGMA user_version`. Nunca se
/// modifica una migración ya publicada: se añade otra al final.
pub const MIGRACIONES: &[&str] = &[
    MIGRACION_1_INICIAL,
    MIGRACION_2_FLOTA,
    MIGRACION_3_ARCHIVOS,
    MIGRACION_4_TUNELES,
    MIGRACION_5_SNIPPETS,
    MIGRACION_6_SINCRONIZACIONES,
];

/// Versión de esquema que conoce este binario (las migraciones SQL de la lista,
/// más la 7, que necesita Rust para rellenar uuid, versión y vector, la 8 de
/// los escritorios remotos, la 9 de los servicios de la Fase 13, la 10 del
/// terminal de la Fase 15, la 11 de las sesiones persistentes de la Fase 16,
/// la 12 de los agentes de IA de la Fase 18, la 13 de la clave y los modos de
/// la Fase 18b, la 14 de las marcas de sudo de la Fase 25 y la 15 de las
/// claves del móvil y los ajustes publicados de la Fase 26 y la 16 de los
/// avisos con la app cerrada y `usada_en` de la Fase 27).
pub const VERSION_BD: i64 = MIGRACIONES.len() as i64 + 10;

/// Rechaza una base de datos creada por una versión más nueva de MAGI: las
/// migraciones solo van hacia delante y el fichero no se toca. Se llama antes
/// de activar WAL o ajustar permisos, para no modificarlo siquiera.
pub fn comprobar_version(conexion: &Connection) -> Result<()> {
    let version: i64 = conexion.query_row("PRAGMA user_version", [], |fila| fila.get(0))?;
    rechazar_si_es_mas_nueva(version)
}

/// El error de una `user_version` mayor que la que conoce este binario: el
/// mismo en todas las comprobaciones.
fn rechazar_si_es_mas_nueva(version: i64) -> Result<()> {
    if version > VERSION_BD {
        anyhow::bail!("esta base de datos es de una versión más nueva de MAGI; actualiza MAGI");
    }
    Ok(())
}

/// Ruta del WAL que acompaña a una base de datos SQLite (`magi.db` →
/// `magi.db-wal`).
fn ruta_wal(ruta: &Path) -> PathBuf {
    let mut texto = ruta.as_os_str().to_os_string();
    texto.push("-wal");
    PathBuf::from(texto)
}

/// ¿Hay un WAL pendiente de recuperar? Un WAL vacío no cuenta.
fn wal_pendiente(ruta: &Path) -> bool {
    std::fs::metadata(ruta_wal(ruta))
        .map(|metadatos| metadatos.is_file() && metadatos.len() > 0)
        .unwrap_or(false)
}

/// Versión leída de la cabecera SQLite (campo `user_version`, bytes 60..64).
/// Solo es fiable cuando no hay WAL pendiente: hasta el checkpoint, la
/// cabecera principal puede ser antigua. Un fichero corto (base de datos
/// nueva o incompleta) cuenta como versión 0 para que la abra el flujo normal.
fn version_de_cabecera(ruta: &Path) -> Result<i64> {
    let mut fichero = std::fs::File::open(ruta)
        .with_context(|| format!("abriendo la cabecera de {}", ruta.display()))?;
    let mut cabecera = [0u8; 100];
    let leidos = fichero
        .read(&mut cabecera)
        .with_context(|| format!("leyendo la cabecera de {}", ruta.display()))?;
    if leidos < 64 {
        return Ok(0);
    }
    let version = i32::from_be_bytes([cabecera[60], cabecera[61], cabecera[62], cabecera[63]]);
    Ok(i64::from(version))
}

/// Versión real de una base de datos con WAL pendiente: se copia el par
/// db+wal a un directorio temporal y se deja que SQLite recupere y lea la
/// copia, sin tocar el original (abrir el original en lectura/escritura
/// aplicaría el WAL y modificaría el fichero antes de poder rechazarlo).
fn version_de_una_copia(ruta: &Path) -> Result<i64> {
    // El reloj puede repetir los nanosegundos entre dos hilos de la misma
    // prueba (los tests corren en paralelo): un contador asegura el nombre.
    static CONTADOR: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let marca = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duracion| duracion.as_nanos())
        .unwrap_or(0);
    let unico = CONTADOR.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let temporal = std::env::temp_dir().join(format!(
        "magi-version-{}-{marca}-{unico}",
        std::process::id()
    ));
    std::fs::create_dir(&temporal)
        .with_context(|| format!("creando el directorio temporal {}", temporal.display()))?;
    let resultado = (|| -> Result<i64> {
        let copia = temporal.join("magi.db");
        std::fs::copy(ruta, &copia).with_context(|| format!("copiando {}", ruta.display()))?;
        match std::fs::copy(ruta_wal(ruta), ruta_wal(&copia)) {
            Ok(_) => {}
            // Otro proceso (el servidor, otra ventana) hizo el checkpoint y borró el
            // WAL entre que se vio y se copió: ya está todo en el fichero principal,
            // cuya cabecera, ahora sí, es la versión.
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return version_de_cabecera(ruta);
            }
            Err(error) => {
                return Err(error).with_context(|| "copiando el WAL de la base de datos");
            }
        }
        let conexion = Connection::open(&copia)
            .with_context(|| format!("abriendo la copia temporal {}", copia.display()))?;
        let version: i64 = conexion.query_row("PRAGMA user_version", [], |fila| fila.get(0))?;
        Ok(version)
    })();
    let _ = std::fs::remove_dir_all(&temporal);
    resultado
}

/// Comprueba la versión de una base de datos **sin abrirla en lectura/
/// escritura**: sin WAL pendiente basta la cabecera; con WAL pendiente se
/// comprueba una copia temporal. Es la primera comprobación de `Almacen::abrir`,
/// antes de permisos, WAL o migraciones.
pub fn comprobar_version_en_disco(ruta: &Path) -> Result<()> {
    if !ruta.exists() {
        return Ok(());
    }
    let version = if wal_pendiente(ruta) {
        version_de_una_copia(ruta)?
    } else {
        version_de_cabecera(ruta)?
    };
    rechazar_si_es_mas_nueva(version)
}

const MIGRACION_1_INICIAL: &str = r#"
CREATE TABLE GRUPOS (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    nombre    TEXT    NOT NULL UNIQUE,
    orden     INTEGER NOT NULL DEFAULT 0,
    plegado   INTEGER NOT NULL DEFAULT 0,
    creado_en TEXT    NOT NULL
);

CREATE TABLE HOSTS (
    id                 INTEGER PRIMARY KEY AUTOINCREMENT,
    nombre             TEXT    NOT NULL UNIQUE,
    grupo_id           INTEGER REFERENCES GRUPOS(id) ON DELETE SET NULL,
    direccion          TEXT    NOT NULL,
    puerto             INTEGER NOT NULL DEFAULT 22,
    usuario            TEXT,
    identidad_ref      TEXT,
    salto_host_id      INTEGER REFERENCES HOSTS(id) ON DELETE SET NULL,
    multiplexar        INTEGER NOT NULL DEFAULT 0,
    keepalive_seg      INTEGER,
    opciones_extra     TEXT    NOT NULL DEFAULT '',
    origen             TEXT    NOT NULL DEFAULT 'manual',
    ultimo_estado      TEXT,
    ultima_conexion_en TEXT,
    creado_en          TEXT    NOT NULL,
    actualizado_en     TEXT    NOT NULL
);

CREATE TABLE ETIQUETAS (
    id     INTEGER PRIMARY KEY AUTOINCREMENT,
    nombre TEXT    NOT NULL UNIQUE
);

CREATE TABLE HOST_ETIQUETAS (
    host_id     INTEGER NOT NULL REFERENCES HOSTS(id) ON DELETE CASCADE,
    etiqueta_id INTEGER NOT NULL REFERENCES ETIQUETAS(id) ON DELETE CASCADE,
    PRIMARY KEY (host_id, etiqueta_id)
);

CREATE INDEX idx_hosts_grupo ON HOSTS(grupo_id);
CREATE INDEX idx_hosts_salto ON HOSTS(salto_host_id);
CREATE INDEX idx_host_etiquetas_etiqueta ON HOST_ETIQUETAS(etiqueta_id);
"#;

const MIGRACION_2_FLOTA: &str = r#"
ALTER TABLE HOSTS ADD COLUMN servicios TEXT NOT NULL DEFAULT '';

CREATE TABLE SONDEOS (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    host_id           INTEGER NOT NULL REFERENCES HOSTS(id) ON DELETE CASCADE,
    fecha             TEXT    NOT NULL,
    resultado         TEXT    NOT NULL,
    error             TEXT,
    nucleos           INTEGER,
    carga_1m          REAL,
    carga_5m          REAL,
    carga_15m         REAL,
    mem_total_kb      INTEGER,
    mem_disponible_kb INTEGER,
    disco_total_kb    INTEGER,
    disco_usado_kb    INTEGER,
    red_rx_bytes      INTEGER,
    red_tx_bytes      INTEGER,
    uptime_seg        INTEGER,
    servicios_json    TEXT,
    duracion_ms       INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IDENTIDADES (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    alias         TEXT    NOT NULL UNIQUE,
    tipo          TEXT    NOT NULL,
    huella        TEXT    NOT NULL UNIQUE,
    origen        TEXT    NOT NULL,
    ruta          TEXT,
    comentario    TEXT,
    anadida_en    TEXT    NOT NULL,
    ultimo_uso_en TEXT,
    revocada_en   TEXT
);

CREATE TABLE REGISTRO (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    fecha        TEXT    NOT NULL,
    tipo         TEXT    NOT NULL,
    host_id      INTEGER REFERENCES HOSTS(id) ON DELETE SET NULL,
    identidad_id INTEGER REFERENCES IDENTIDADES(id) ON DELETE SET NULL,
    detalle      TEXT    NOT NULL DEFAULT '',
    resultado    TEXT    NOT NULL
);

CREATE INDEX idx_sondeos_host ON SONDEOS(host_id, id DESC);
CREATE INDEX idx_registro_fecha ON REGISTRO(fecha DESC);
CREATE INDEX idx_registro_tipo ON REGISTRO(tipo);
"#;

/// Fase 4: últimos directorios de la vista Archivos, por host. Nulos mientras
/// no se haya navegado con ese host (el remoto nulo es el directorio de inicio
/// del usuario remoto).
const MIGRACION_3_ARCHIVOS: &str = r#"
ALTER TABLE HOSTS ADD COLUMN sftp_dir_local TEXT;
ALTER TABLE HOSTS ADD COLUMN sftp_dir_remoto TEXT;
"#;

/// Fase 5: túneles SSH. El nombre es único por host; `tipo` se valida en
/// código, no con `CHECK`. El estado en vivo no se persiste: vive en el
/// servidor de sesiones.
const MIGRACION_4_TUNELES: &str = r#"
CREATE TABLE TUNELES (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    host_id        INTEGER NOT NULL REFERENCES HOSTS(id) ON DELETE CASCADE,
    nombre         TEXT    NOT NULL,
    tipo           TEXT    NOT NULL,
    escucha        TEXT    NOT NULL,
    destino        TEXT,
    automatico     INTEGER NOT NULL DEFAULT 0,
    creado_en      TEXT    NOT NULL,
    actualizado_en TEXT    NOT NULL,
    UNIQUE(host_id, nombre)
);

CREATE INDEX idx_tuneles_host ON TUNELES(host_id);
"#;

/// Fase 6: snippets, verificaciones previas por host y deliberaciones MAGI.
/// Los destinos van por nombre de etiqueta (un snippet sobrevive a que la
/// etiqueta se quede sin hosts) o por host suelto (en cascada). Exactamente
/// uno de los dos se valida en código; los índices únicos parciales solo
/// impiden repetir un destino. Sin `CHECK` sobre enumeraciones.
const MIGRACION_5_SNIPPETS: &str = r#"
CREATE TABLE SNIPPETS (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    nombre         TEXT    NOT NULL UNIQUE,
    comando        TEXT    NOT NULL,
    descripcion    TEXT    NOT NULL DEFAULT '',
    etiquetas      TEXT    NOT NULL DEFAULT '',
    critico        INTEGER NOT NULL DEFAULT 0,
    timeout_seg    INTEGER NOT NULL DEFAULT 60,
    parar_al_fallo INTEGER NOT NULL DEFAULT 0,
    usado_veces    INTEGER NOT NULL DEFAULT 0,
    ultimo_uso_en  TEXT,
    creado_en      TEXT    NOT NULL,
    actualizado_en TEXT    NOT NULL
);

CREATE TABLE SNIPPET_DESTINOS (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    snippet_id INTEGER NOT NULL REFERENCES SNIPPETS(id) ON DELETE CASCADE,
    etiqueta   TEXT,
    host_id    INTEGER REFERENCES HOSTS(id) ON DELETE CASCADE
);

CREATE INDEX idx_snippet_destinos_snippet ON SNIPPET_DESTINOS(snippet_id);
CREATE INDEX idx_snippet_destinos_host ON SNIPPET_DESTINOS(host_id);
CREATE UNIQUE INDEX idx_snippet_destinos_etiqueta
    ON SNIPPET_DESTINOS(snippet_id, etiqueta) WHERE etiqueta IS NOT NULL;
CREATE UNIQUE INDEX idx_snippet_destinos_host_unico
    ON SNIPPET_DESTINOS(snippet_id, host_id) WHERE host_id IS NOT NULL;

CREATE TABLE VERIFICACIONES_HOST (
    host_id        INTEGER PRIMARY KEY REFERENCES HOSTS(id) ON DELETE CASCADE,
    salud          INTEGER NOT NULL DEFAULT 0,
    backup         INTEGER NOT NULL DEFAULT 0,
    backup_ruta    TEXT,
    backup_patron  TEXT,
    tests          INTEGER NOT NULL DEFAULT 0,
    tests_comando  TEXT,
    actualizado_en TEXT    NOT NULL
);

CREATE TABLE DELIBERACIONES (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    fecha               TEXT    NOT NULL,
    snippet_id          INTEGER REFERENCES SNIPPETS(id) ON DELETE SET NULL,
    accion              TEXT    NOT NULL,
    hosts_json          TEXT    NOT NULL,
    comprobaciones_json TEXT    NOT NULL,
    resultado           TEXT    NOT NULL,
    bloqueada           INTEGER NOT NULL DEFAULT 0,
    motivo              TEXT,
    usuario             TEXT    NOT NULL,
    ejecucion_resultado TEXT
);

CREATE INDEX idx_deliberaciones_fecha ON DELIBERACIONES(fecha);

ALTER TABLE HOSTS ADD COLUMN snippet_al_conectar_id INTEGER
    REFERENCES SNIPPETS(id) ON DELETE SET NULL;
"#;

/// Fase 8: sincronizaciones de directorio guardadas por host. El nombre es
/// único por host; `direccion` (`subida` | `bajada`) y `ultimo_resultado`
/// (`ok` | `parcial` | `error` | `cancelada`) se validan en código, no con
/// `CHECK`. `exclusiones` son patrones de gitignore, uno por línea.
/// `ultima_ejecucion_en` la escribe el cliente al lanzar y `ultimo_resultado`
/// el servidor al terminar.
const MIGRACION_6_SINCRONIZACIONES: &str = r#"
CREATE TABLE SINCRONIZACIONES_DIR (
    id                  INTEGER PRIMARY KEY AUTOINCREMENT,
    host_id             INTEGER NOT NULL REFERENCES HOSTS(id) ON DELETE CASCADE,
    nombre              TEXT    NOT NULL,
    ruta_local          TEXT    NOT NULL,
    ruta_remota         TEXT    NOT NULL,
    direccion           TEXT    NOT NULL,
    borrar              INTEGER NOT NULL DEFAULT 0,
    exclusiones         TEXT    NOT NULL DEFAULT '',
    ultima_ejecucion_en TEXT,
    ultimo_resultado    TEXT,
    creado_en           TEXT    NOT NULL,
    actualizado_en      TEXT    NOT NULL,
    UNIQUE(host_id, nombre)
);

CREATE INDEX idx_sincronizaciones_dir_host ON SINCRONIZACIONES_DIR(host_id);
"#;

/// Fase 10: sincronización cifrada del inventario. Las columnas uuid, version
/// y vector se añaden sin NOT NULL porque SQLite no permite añadir una columna
/// NOT NULL sin reconstruir la tabla; el código y la importación garantizan
/// que ninguna fila queda sin ellas. El uuid de las identidades es
/// determinista (UUIDv5 de la huella) y lo rellena migracion_7.
const MIGRACION_7_ESQUEMA: &str = r#"
ALTER TABLE GRUPOS ADD COLUMN uuid TEXT;
ALTER TABLE GRUPOS ADD COLUMN version TEXT;
ALTER TABLE GRUPOS ADD COLUMN vector TEXT;

ALTER TABLE HOSTS ADD COLUMN uuid TEXT;
ALTER TABLE HOSTS ADD COLUMN version TEXT;
ALTER TABLE HOSTS ADD COLUMN vector TEXT;

ALTER TABLE IDENTIDADES ADD COLUMN uuid TEXT;
ALTER TABLE IDENTIDADES ADD COLUMN version TEXT;
ALTER TABLE IDENTIDADES ADD COLUMN vector TEXT;

ALTER TABLE TUNELES ADD COLUMN uuid TEXT;
ALTER TABLE TUNELES ADD COLUMN version TEXT;
ALTER TABLE TUNELES ADD COLUMN vector TEXT;

ALTER TABLE SNIPPETS ADD COLUMN uuid TEXT;
ALTER TABLE SNIPPETS ADD COLUMN version TEXT;
ALTER TABLE SNIPPETS ADD COLUMN vector TEXT;

ALTER TABLE SINCRONIZACIONES_DIR ADD COLUMN uuid TEXT;
ALTER TABLE SINCRONIZACIONES_DIR ADD COLUMN version TEXT;
ALTER TABLE SINCRONIZACIONES_DIR ADD COLUMN vector TEXT;

CREATE UNIQUE INDEX idx_grupos_uuid ON GRUPOS(uuid);
CREATE UNIQUE INDEX idx_hosts_uuid ON HOSTS(uuid);
CREATE UNIQUE INDEX idx_identidades_uuid ON IDENTIDADES(uuid);
CREATE UNIQUE INDEX idx_tuneles_uuid ON TUNELES(uuid);
CREATE UNIQUE INDEX idx_snippets_uuid ON SNIPPETS(uuid);
CREATE UNIQUE INDEX idx_sincronizaciones_dir_uuid ON SINCRONIZACIONES_DIR(uuid);

CREATE TABLE EQUIPOS (
    id                    INTEGER PRIMARY KEY AUTOINCREMENT,
    uuid                  TEXT    NOT NULL UNIQUE,
    nombre                TEXT    NOT NULL,
    plataforma            TEXT    NOT NULL,
    es_este               INTEGER NOT NULL DEFAULT 0,
    app_version           TEXT,
    ultimo_fichero_en     TEXT,
    ultima_importacion_en TEXT,
    hash_ultimo_fichero   TEXT,
    estado                TEXT    NOT NULL,
    quitado_en            TEXT,
    reloj_ms              INTEGER
);

CREATE INDEX idx_equipos_es_este ON EQUIPOS(es_este);

CREATE TABLE LAPIDAS (
    uuid       TEXT PRIMARY KEY,
    tipo       TEXT NOT NULL,
    nombre     TEXT NOT NULL,
    version    TEXT NOT NULL,
    vector     TEXT NOT NULL,
    borrado_en TEXT NOT NULL
);

CREATE INDEX idx_lapidas_tipo ON LAPIDAS(tipo);

CREATE TABLE CONFLICTOS (
    id                     INTEGER PRIMARY KEY AUTOINCREMENT,
    tipo                   TEXT NOT NULL,
    elemento_tipo          TEXT NOT NULL,
    uuid                   TEXT NOT NULL,
    nombre                 TEXT NOT NULL,
    version_perdedora_json TEXT,
    version_ganadora       TEXT,
    equipo_ganador         TEXT,
    detectado_en           TEXT NOT NULL,
    resuelto_en            TEXT,
    resolucion             TEXT
);

CREATE INDEX idx_conflictos_pendientes ON CONFLICTOS(resuelto_en);
CREATE INDEX idx_conflictos_uuid ON CONFLICTOS(uuid);
"#;

/// Fase 12: escritorios remotos. HOSTS gana el tipo (fijo al crear el host),
/// el dominio de Windows, las opciones del escritorio en JSON y la huella del
/// certificado RDP aceptado (propia del equipo: no viaja). Todo lo anterior
/// queda como tipo ssh; no hay tablas nuevas.
const MIGRACION_8_ESCRITORIOS: &str = r#"
ALTER TABLE HOSTS ADD COLUMN tipo TEXT NOT NULL DEFAULT 'ssh';
ALTER TABLE HOSTS ADD COLUMN escritorio_dominio TEXT;
ALTER TABLE HOSTS ADD COLUMN escritorio_opciones TEXT;
ALTER TABLE HOSTS ADD COLUMN huella_escritorio TEXT;
"#;

/// Fase 13: servicios, contenedores y logs. Tabla COMPROBACIONES_SERVICIO
/// (comprobaciones propias, que viajan con el inventario) y columna
/// `SONDEOS.fallos_json` (fallos del sondeo ampliado; no viaja).
const MIGRACION_9_SERVICIOS: &str = r#"
CREATE TABLE COMPROBACIONES_SERVICIO (
    id             INTEGER PRIMARY KEY AUTOINCREMENT,
    host_id        INTEGER NOT NULL REFERENCES HOSTS(id) ON DELETE CASCADE,
    objetivo_tipo  TEXT    NOT NULL,
    objetivo       TEXT    NOT NULL,
    comando        TEXT    NOT NULL,
    actualizado_en TEXT    NOT NULL,
    uuid           TEXT,
    version        TEXT,
    vector         TEXT,
    UNIQUE(host_id, objetivo_tipo, objetivo)
);

CREATE INDEX idx_comprobaciones_servicio_host ON COMPROBACIONES_SERVICIO(host_id);

ALTER TABLE SONDEOS ADD COLUMN fallos_json TEXT;
"#;

/// Fase 15: terminal, segunda vuelta. Tres columnas propias del equipo en
/// HOSTS (reconexión automática, sesión persistente con tmux y permiso del
/// portapapeles del remoto). No viajan y no suben la versión del host.
const MIGRACION_10_TERMINAL: &str = r#"
ALTER TABLE HOSTS ADD COLUMN reconectar INTEGER NOT NULL DEFAULT 1;
ALTER TABLE HOSTS ADD COLUMN tmux_persistente INTEGER NOT NULL DEFAULT 0;
ALTER TABLE HOSTS ADD COLUMN portapapeles_remoto INTEGER NOT NULL DEFAULT 0;
"#;

/// Fase 16: sesiones persistentes. La columna `HOSTS.sesiones_persistentes`
/// viaja con el inventario y sustituye a `tmux_persistente` (que queda
/// obsoleta y a 0), y SESIONES_PERSISTENTES guarda las fichas, que también
/// viajan. El valor de `tmux_persistente` se copia en Rust al abrir (por el
/// camino que sube la versión del host), no aquí. Sin `CHECK` sobre
/// `origen`: se valida en código.
const MIGRACION_11_SESIONES: &str = r#"
ALTER TABLE HOSTS ADD COLUMN sesiones_persistentes INTEGER NOT NULL DEFAULT 0;

CREATE TABLE SESIONES_PERSISTENTES (
    id               INTEGER PRIMARY KEY AUTOINCREMENT,
    host_id          INTEGER NOT NULL REFERENCES HOSTS(id) ON DELETE CASCADE,
    nombre           TEXT    NOT NULL,
    carpeta          TEXT,
    comando          TEXT,
    comando_reanudar TEXT,
    nota             TEXT,
    origen           TEXT    NOT NULL,
    creada_por       TEXT    NOT NULL,
    creada_en        TEXT    NOT NULL,
    actualizado_en   TEXT    NOT NULL,
    uuid             TEXT,
    version          TEXT,
    vector           TEXT,
    UNIQUE(host_id, nombre)
);

CREATE INDEX idx_sesiones_persistentes_host ON SESIONES_PERSISTENTES(host_id);
CREATE UNIQUE INDEX idx_sesiones_persistentes_uuid ON SESIONES_PERSISTENTES(uuid);
"#;

/// Fase 18: agentes de IA. Tres tablas propias del equipo: no viajan con la
/// sincronización, no llevan `uuid`, `version` ni `vector` y solo las escribe el
/// cliente (el servidor las lee, validando cada fila). La clave de un agente no
/// se guarda en ningún sitio: solo su SHA-256 y su prefijo.
///
/// Las fichas de agente no se borran (baja lógica con `retirado_en`), así que
/// `PERMISOS_AGENTE.agente_id` no lleva cascada. Los destinos de un permiso son
/// exactamente uno de tres (host, grupo o etiqueta por su nombre), validado en
/// código como los de SNIPPET_DESTINOS; los índices únicos parciales impiden
/// repetir un destino, y `idx_permiso_destinos_permiso` sirve a la lectura de los
/// destinos de un permiso (los únicos son parciales y no la cubren). Sin `CHECK`
/// sobre `nivel` ni `retirado_por`: se validan en código.
///
/// Es idempotente (`IF NOT EXISTS`) y `aplicar` la ejecuta dentro de una
/// transacción `IMMEDIATE` que vuelve a leer `user_version`: dos procesos que
/// abren a la vez una base de la 1.6 (la ventana y el servidor, tras actualizar)
/// no se pisan.
const MIGRACION_12_AGENTES: &str = r#"
CREATE TABLE IF NOT EXISTS AGENTES (
    id                INTEGER PRIMARY KEY AUTOINCREMENT,
    nombre            TEXT    NOT NULL UNIQUE,
    nota              TEXT    NOT NULL DEFAULT '',
    clave_hash        TEXT    NOT NULL,
    clave_prefijo     TEXT    NOT NULL,
    clave_cambiada_en TEXT    NOT NULL,
    creado_en         TEXT    NOT NULL,
    retirado_en       TEXT
);

CREATE TABLE IF NOT EXISTS PERMISOS_AGENTE (
    id           INTEGER PRIMARY KEY AUTOINCREMENT,
    agente_id    INTEGER NOT NULL REFERENCES AGENTES(id),
    nivel        TEXT    NOT NULL,
    sensibles    INTEGER NOT NULL DEFAULT 0,
    creado_en    TEXT    NOT NULL,
    caduca_en    TEXT    NOT NULL,
    renovado_en  TEXT,
    retirado_en  TEXT,
    retirado_por TEXT
);

CREATE INDEX IF NOT EXISTS idx_permisos_agente_agente ON PERMISOS_AGENTE(agente_id);

CREATE TABLE IF NOT EXISTS PERMISO_DESTINOS (
    id         INTEGER PRIMARY KEY AUTOINCREMENT,
    permiso_id INTEGER NOT NULL REFERENCES PERMISOS_AGENTE(id) ON DELETE CASCADE,
    host_id    INTEGER REFERENCES HOSTS(id) ON DELETE CASCADE,
    grupo_id   INTEGER REFERENCES GRUPOS(id) ON DELETE CASCADE,
    etiqueta   TEXT
);

CREATE INDEX IF NOT EXISTS idx_permiso_destinos_permiso ON PERMISO_DESTINOS(permiso_id);
CREATE INDEX IF NOT EXISTS idx_permiso_destinos_host ON PERMISO_DESTINOS(host_id);
CREATE UNIQUE INDEX IF NOT EXISTS idx_permiso_destinos_host_unico
    ON PERMISO_DESTINOS(permiso_id, host_id) WHERE host_id IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS idx_permiso_destinos_grupo_unico
    ON PERMISO_DESTINOS(permiso_id, grupo_id) WHERE grupo_id IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS idx_permiso_destinos_etiqueta_unico
    ON PERMISO_DESTINOS(permiso_id, etiqueta) WHERE etiqueta IS NOT NULL;
"#;

/// El esquema de agentes de la Fase 18 (migración 12), para que las pruebas
/// monten una base real en la versión 12 con fichas y permisos y comprueben lo
/// que hace con ella la migración 13. No es para nada más.
#[doc(hidden)]
pub const ESQUEMA_AGENTES_F18: &str = MIGRACION_12_AGENTES;

/// Fase 18b: una clave para todos los agentes y modos en lugar de fichas y
/// permisos. Quita las tres tablas de la Fase 18 (la 1.7.0 no ha salido: solo
/// las bases de desarrollo tienen fichas y permisos, y REGISTRO anota cuántos
/// se retiraron) y crea otras tres, también propias del equipo: no viajan con
/// la sincronización, no llevan `uuid`, `version` ni `vector` y solo las
/// escribe el cliente (el servidor las lee, validando cada fila).
///
/// Las hijas se quitan antes que `AGENTES`: con `foreign_keys` activo, quitar
/// una tabla borra antes sus filas, y `PERMISOS_AGENTE.agente_id` no lleva
/// cascada. CLAVE_AGENTES tiene una fila como mucho (`id = 1`). Los destinos de
/// un modo son exactamente uno de cuatro (host, grupo, etiqueta por su nombre o
/// `todos = 1`), validado en código; los índices únicos parciales impiden
/// repetir un destino en el mismo modo (también «todos») e
/// `idx_modo_destinos_modo` sirve a la lectura de los destinos de un modo (los
/// únicos son parciales y no la cubren). Sin `CHECK` sobre `modo`, `todos` ni
/// `quitado_por`: se validan en código.
///
/// Es idempotente (`IF EXISTS` e `IF NOT EXISTS`) y `aplicar` la ejecuta, como
/// la 12, dentro de una transacción `IMMEDIATE` que vuelve a leer
/// `user_version`.
const MIGRACION_13_AGENTES: &str = r#"
DROP TABLE IF EXISTS PERMISO_DESTINOS;
DROP TABLE IF EXISTS PERMISOS_AGENTE;
DROP TABLE IF EXISTS AGENTES;

CREATE TABLE IF NOT EXISTS CLAVE_AGENTES (
    id            INTEGER PRIMARY KEY CHECK (id = 1),
    clave_hash    TEXT    NOT NULL,
    clave_prefijo TEXT    NOT NULL,
    creada_en     TEXT    NOT NULL,
    cambiada_en   TEXT    NOT NULL
);

CREATE TABLE IF NOT EXISTS MODOS_AGENTES (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    modo        TEXT    NOT NULL,
    creado_en   TEXT    NOT NULL,
    caduca_en   TEXT    NOT NULL,
    renovado_en TEXT,
    quitado_en  TEXT,
    quitado_por TEXT
);

CREATE TABLE IF NOT EXISTS MODO_DESTINOS (
    id       INTEGER PRIMARY KEY AUTOINCREMENT,
    modo_id  INTEGER NOT NULL REFERENCES MODOS_AGENTES(id) ON DELETE CASCADE,
    host_id  INTEGER REFERENCES HOSTS(id) ON DELETE CASCADE,
    grupo_id INTEGER REFERENCES GRUPOS(id) ON DELETE CASCADE,
    etiqueta TEXT,
    todos    INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS idx_modo_destinos_modo ON MODO_DESTINOS(modo_id);
CREATE INDEX IF NOT EXISTS idx_modo_destinos_host ON MODO_DESTINOS(host_id);
CREATE UNIQUE INDEX IF NOT EXISTS idx_modo_destinos_host_unico
    ON MODO_DESTINOS(modo_id, host_id) WHERE host_id IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS idx_modo_destinos_grupo_unico
    ON MODO_DESTINOS(modo_id, grupo_id) WHERE grupo_id IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS idx_modo_destinos_etiqueta_unico
    ON MODO_DESTINOS(modo_id, etiqueta) WHERE etiqueta IS NOT NULL;
CREATE UNIQUE INDEX IF NOT EXISTS idx_modo_destinos_todos_unico
    ON MODO_DESTINOS(modo_id) WHERE todos <> 0;
"#;

/// Fase 25: marcas de sudo de los demás equipos. El equipo que puso la marca y
/// el host caen en cascada. Única por (equipo, host, tipo). `tipo` se valida en
/// código (`via_libre` o `retenida`), nunca con `CHECK`.
const MIGRACION_14_MARCAS_SUDO: &str = r#"
CREATE TABLE IF NOT EXISTS MARCAS_SUDO (
    id          INTEGER PRIMARY KEY AUTOINCREMENT,
    equipo_id   INTEGER NOT NULL REFERENCES EQUIPOS(id) ON DELETE CASCADE,
    host_id     INTEGER NOT NULL REFERENCES HOSTS(id) ON DELETE CASCADE,
    tipo        TEXT    NOT NULL,
    motivo      TEXT    NOT NULL DEFAULT '',
    desde       INTEGER NOT NULL DEFAULT 0,
    ptrace      INTEGER NOT NULL DEFAULT 0,
    recibida_en INTEGER NOT NULL DEFAULT 0,
    UNIQUE (equipo_id, host_id, tipo)
);

CREATE INDEX IF NOT EXISTS idx_marcas_sudo_host ON MARCAS_SUDO(host_id);
CREATE INDEX IF NOT EXISTS idx_marcas_sudo_equipo ON MARCAS_SUDO(equipo_id);
"#;

/// Fase 26: claves del móvil (propias del equipo; el escritorio deja la tabla
/// vacía), la clave elegida por host (propia del móvil, no viaja, SET NULL) y
/// los ajustes de deliberación del último fichero bueno de cada equipo. Sin
/// `CHECK` sobre las enumeraciones: se validan en código.
const MIGRACION_15_CLAVES_MOVIL: &str = r#"
CREATE TABLE IF NOT EXISTS CLAVES_MOVIL (
    id            INTEGER PRIMARY KEY AUTOINCREMENT,
    alias         TEXT    NOT NULL UNIQUE,
    nombre        TEXT    NOT NULL UNIQUE,
    tipo          TEXT    NOT NULL,
    bits          INTEGER,
    origen        TEXT    NOT NULL,
    publica       TEXT    NOT NULL,
    huella        TEXT    NOT NULL UNIQUE,
    seguridad     TEXT    NOT NULL DEFAULT 'tee',
    por_defecto   INTEGER NOT NULL DEFAULT 0,
    creada_en     INTEGER NOT NULL,
    ultimo_uso_en INTEGER,
    invalidada_en INTEGER
);

ALTER TABLE HOSTS ADD COLUMN clave_movil_id INTEGER REFERENCES CLAVES_MOVIL(id) ON DELETE SET NULL;
ALTER TABLE EQUIPOS ADD COLUMN ajustes_json TEXT;
"#;

/// Fase 27: dirección de avisos publicada por cada equipo (JSON `{direccion,
/// desde}`; la del propio móvil en su fila `es_este`) y la última vez que este
/// equipo se enganchó a una ficha (propia del equipo, no viaja).
const MIGRACION_16_AVISOS: &str = r#"
ALTER TABLE EQUIPOS ADD COLUMN aviso_push_json TEXT;
ALTER TABLE SESIONES_PERSISTENTES ADD COLUMN usada_en INTEGER;
"#;

/// Rellena la migración 7: crea la fila de este equipo y da uuid, versión y
/// vector a todo lo que ya existía. En las identidades el uuid es UUIDv5 de la
/// huella; en el resto, un v4 nuevo. Se ejecuta dentro de la transacción de
/// `aplicar`.
fn migracion_7(
    conexion: &Connection,
    equipo: &crate::rutas::Equipo,
    app_version: &str,
) -> Result<()> {
    conexion.execute_batch(MIGRACION_7_ESQUEMA)?;
    let ahora = versiones::ms_ahora();
    let equipo_uuid = Uuid::new_v4().to_string();
    conexion.execute(
        "INSERT INTO EQUIPOS (uuid, nombre, plataforma, es_este, app_version, estado, reloj_ms)
         VALUES (?1, ?2, ?3, 1, ?4, 'este', ?5)",
        params![
            equipo_uuid,
            equipo.nombre.clone(),
            equipo.plataforma.clone(),
            app_version,
            ahora,
        ],
    )?;
    let version = versiones::formatear_version(ahora, &equipo_uuid);
    let vector = format!("{{\"{equipo_uuid}\":{ahora}}}");
    for tabla in [
        "GRUPOS",
        "HOSTS",
        "IDENTIDADES",
        "TUNELES",
        "SNIPPETS",
        "SINCRONIZACIONES_DIR",
    ] {
        let ids: Vec<i64> = {
            let mut sentencia = conexion.prepare(&format!("SELECT id FROM {tabla} ORDER BY id"))?;
            let filas = sentencia.query_map([], |fila| fila.get(0))?;
            filas.collect::<rusqlite::Result<Vec<i64>>>()?
        };
        for id in ids {
            let uuid = if tabla == "IDENTIDADES" {
                let huella: String = conexion.query_row(
                    "SELECT huella FROM IDENTIDADES WHERE id = ?1",
                    params![id],
                    |fila| fila.get(0),
                )?;
                Uuid::new_v5(&NAMESPACE_IDENTIDADES, huella.as_bytes()).to_string()
            } else {
                Uuid::new_v4().to_string()
            };
            conexion.execute(
                &format!("UPDATE {tabla} SET uuid = ?1, version = ?2, vector = ?3 WHERE id = ?4"),
                params![uuid, version, vector, id],
            )?;
        }
    }
    Ok(())
}

/// Lo que hicieron las migraciones al abrir la base de datos, para avisar al
/// usuario una sola vez.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ResultadoMigracion {
    /// Hosts cuya marca `tmux_persistente` (Fase 15) pasó a
    /// `sesiones_persistentes` (Fase 16). Solo es distinto de cero en la
    /// apertura que aplica la migración 11: las siguientes la encuentran ya
    /// aplicada y no cambian nada.
    pub hosts_con_marca_migrada: usize,
}

/// Paso en Rust de la migración 11 (D327): cada host `ssh` con
/// `tmux_persistente = 1` pasa a `sesiones_persistentes = 1` por el camino
/// que sube la versión del host (así la marca viaja a los demás equipos; un
/// `UPDATE` en el SQL de la migración no la subiría: el fallo de R84) y
/// `tmux_persistente` vuelve a 0, que ya nadie escribe. Se ejecuta dentro de
/// la transacción que sube `user_version` a 11, así que o se aplica todo o
/// nada, y no se repite. Devuelve cuántos hosts migró.
///
/// Un host que no es `ssh` no puede tener sesiones persistentes: solo se le
/// apaga la marca antigua y no cuenta.
fn migracion_11_marca(conexion: &Connection) -> Result<usize> {
    let marcados: Vec<(i64, String)> = {
        let mut sentencia = conexion
            .prepare("SELECT id, tipo FROM HOSTS WHERE tmux_persistente <> 0 ORDER BY id")?;
        let filas = sentencia.query_map([], |fila| Ok((fila.get(0)?, fila.get(1)?)))?;
        filas.collect::<rusqlite::Result<Vec<_>>>()?
    };
    let mut migrados = 0;
    for (id, tipo) in marcados {
        if tipo == "ssh" {
            conexion.execute(
                "UPDATE HOSTS SET sesiones_persistentes = 1, tmux_persistente = 0 WHERE id = ?1",
                params![id],
            )?;
            // La columna acaba de nacer con 0, así que lo que viaja del host
            // cambia siempre: se sube la versión sin comparar antes y después.
            // Comparar con `datos_de` leería y validaría el resto de la fila
            // (puerto, keepalive, opciones del escritorio…) y una fila
            // corrupta haría fallar la migración entera, dejando la base sin
            // poder abrirse en cada arranque.
            versiones::subir(conexion, versiones::Tabla::Hosts, id)?;
            migrados += 1;
        } else {
            conexion.execute(
                "UPDATE HOSTS SET tmux_persistente = 0 WHERE id = ?1",
                params![id],
            )?;
        }
    }
    Ok(migrados)
}

/// Cuántas fichas y cuántos permisos de agentes de la Fase 18 hay, todos
/// (también los retirados y los caducados), antes de que la migración 13 quite
/// sus tablas. Una tabla que no existe cuenta cero: una base en 12 sin ellas
/// (tocada a mano o a medio deshacer) no puede quedarse sin abrir en cada
/// arranque.
fn migracion_13_recuento(conexion: &Connection) -> Result<(i64, i64)> {
    let filas = |tabla: &str| -> Result<i64> {
        let existe: i64 = conexion.query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
            params![tabla],
            |fila| fila.get(0),
        )?;
        if existe == 0 {
            return Ok(0);
        }
        // El nombre es una constante del código, nunca texto de fuera.
        Ok(
            conexion.query_row(&format!("SELECT COUNT(*) FROM {tabla}"), [], |fila| {
                fila.get(0)
            })?,
        )
    };
    Ok((filas("AGENTES")?, filas("PERMISOS_AGENTE")?))
}

/// El detalle de `agentes_migrados`: cuántas fichas y cuántos permisos de la
/// Fase 18 se retiraron. Solo los recuentos: ni nombres ni prefijos.
fn detalle_agentes_migrados(fichas: i64, permisos: i64) -> String {
    let fichas = if fichas == 1 {
        "1 ficha".to_string()
    } else {
        format!("{fichas} fichas")
    };
    let permisos = if permisos == 1 {
        "1 permiso".to_string()
    } else {
        format!("{permisos} permisos")
    };
    format!("migración 13: se retiraron {fichas} y {permisos} de agentes de la Fase 18")
}

pub fn aplicar(
    conexion: &mut Connection,
    equipo: &crate::rutas::Equipo,
    app_version: &str,
) -> Result<ResultadoMigracion> {
    comprobar_version(conexion)?;
    let mut resultado = ResultadoMigracion::default();
    let version: i64 = conexion.query_row("PRAGMA user_version", [], |fila| fila.get(0))?;
    for (indice, sql) in MIGRACIONES.iter().enumerate() {
        let numero = indice as i64 + 1;
        if version >= numero {
            continue;
        }
        let transaccion = conexion.transaction()?;
        transaccion.execute_batch(sql)?;
        transaccion.pragma_update(None, "user_version", numero)?;
        transaccion.commit()?;
    }
    if version < 7 {
        let transaccion = conexion.transaction()?;
        migracion_7(&transaccion, equipo, app_version)?;
        transaccion.pragma_update(None, "user_version", 7)?;
        transaccion.commit()?;
    }
    if version < 8 {
        let transaccion = conexion.transaction()?;
        transaccion.execute_batch(MIGRACION_8_ESCRITORIOS)?;
        transaccion.pragma_update(None, "user_version", 8)?;
        transaccion.commit()?;
    }
    if version < 9 {
        let transaccion = conexion.transaction()?;
        transaccion.execute_batch(MIGRACION_9_SERVICIOS)?;
        transaccion.pragma_update(None, "user_version", 9)?;
        transaccion.commit()?;
    }
    if version < 10 {
        let transaccion = conexion.transaction()?;
        transaccion.execute_batch(MIGRACION_10_TERMINAL)?;
        transaccion.pragma_update(None, "user_version", 10)?;
        transaccion.commit()?;
    }
    if version < 11 {
        let transaccion = conexion.transaction()?;
        transaccion.execute_batch(MIGRACION_11_SESIONES)?;
        resultado.hosts_con_marca_migrada = migracion_11_marca(&transaccion)?;
        transaccion.pragma_update(None, "user_version", 11)?;
        transaccion.commit()?;
    }
    if version < 12 {
        // `IMMEDIATE` toma el bloqueo de escritura antes de mirar nada: si otro
        // proceso ya migró mientras esperábamos, `user_version` lo dice aquí
        // dentro (la lectura de arriba es de antes de esperar) y no se repite.
        // Si quien migró es una versión más nueva de MAGI, la base ya no es
        // de este binario: se sale sin tocar nada (la transacción se deshace).
        let transaccion =
            conexion.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let actual: i64 = transaccion.query_row("PRAGMA user_version", [], |fila| fila.get(0))?;
        rechazar_si_es_mas_nueva(actual)?;
        if actual < 12 {
            transaccion.execute_batch(MIGRACION_12_AGENTES)?;
            transaccion.pragma_update(None, "user_version", 12)?;
        }
        transaccion.commit()?;
    }
    if version < 13 {
        // Como la 12: el bloqueo de escritura antes de mirar, y `user_version`
        // releída dentro (y rechazada si es más nueva). El recuento, el cambio
        // de tablas, la anotación en REGISTRO (por `registro::anotar`, en la
        // misma transacción: si algo falla, no queda nada a medias) y la
        // versión van juntos.
        let transaccion =
            conexion.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let actual: i64 = transaccion.query_row("PRAGMA user_version", [], |fila| fila.get(0))?;
        rechazar_si_es_mas_nueva(actual)?;
        if actual < 13 {
            let (fichas, permisos) = migracion_13_recuento(&transaccion)?;
            transaccion.execute_batch(MIGRACION_13_AGENTES)?;
            if fichas + permisos > 0 {
                crate::registro::anotar(
                    &transaccion,
                    crate::registro::AGENTES_MIGRADOS,
                    None,
                    None,
                    &detalle_agentes_migrados(fichas, permisos),
                    crate::registro::ResultadoRegistro::Ok,
                )?;
            }
            transaccion.pragma_update(None, "user_version", 13)?;
        }
        transaccion.commit()?;
    }
    if version < 14 {
        let transaccion =
            conexion.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let actual: i64 = transaccion.query_row("PRAGMA user_version", [], |fila| fila.get(0))?;
        rechazar_si_es_mas_nueva(actual)?;
        if actual < 14 {
            transaccion.execute_batch(MIGRACION_14_MARCAS_SUDO)?;
            transaccion.pragma_update(None, "user_version", 14)?;
        }
        transaccion.commit()?;
    }
    if version < 15 {
        let transaccion =
            conexion.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let actual: i64 = transaccion.query_row("PRAGMA user_version", [], |fila| fila.get(0))?;
        rechazar_si_es_mas_nueva(actual)?;
        if actual < 15 {
            transaccion.execute_batch(MIGRACION_15_CLAVES_MOVIL)?;
            transaccion.pragma_update(None, "user_version", 15)?;
        }
        transaccion.commit()?;
    }
    if version < 16 {
        let transaccion =
            conexion.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let actual: i64 = transaccion.query_row("PRAGMA user_version", [], |fila| fila.get(0))?;
        rechazar_si_es_mas_nueva(actual)?;
        if actual < 16 {
            transaccion.execute_batch(MIGRACION_16_AVISOS)?;
            transaccion.pragma_update(None, "user_version", 16)?;
        }
        transaccion.commit()?;
    }
    Ok(resultado)
}

#[cfg(test)]
mod pruebas_de_la_trece {
    use super::*;

    #[test]
    fn el_detalle_de_agentes_migrados_cuenta_fichas_y_permisos_en_singular_y_plural() {
        assert_eq!(
            detalle_agentes_migrados(2, 3),
            "migración 13: se retiraron 2 fichas y 3 permisos de agentes de la Fase 18"
        );
        assert_eq!(
            detalle_agentes_migrados(1, 1),
            "migración 13: se retiraron 1 ficha y 1 permiso de agentes de la Fase 18"
        );
        assert_eq!(
            detalle_agentes_migrados(1, 0),
            "migración 13: se retiraron 1 ficha y 0 permisos de agentes de la Fase 18"
        );
    }

    #[test]
    fn el_recuento_de_una_base_sin_las_tablas_de_la_doce_es_cero() {
        let conexion = Connection::open_in_memory().unwrap();
        assert_eq!(migracion_13_recuento(&conexion).unwrap(), (0, 0));
        conexion.execute_batch(ESQUEMA_AGENTES_F18).unwrap();
        assert_eq!(migracion_13_recuento(&conexion).unwrap(), (0, 0));
        conexion
            .execute_batch(
                "INSERT INTO AGENTES (nombre, clave_hash, clave_prefijo, clave_cambiada_en, \
                 creado_en, retirado_en) VALUES ('a', 'x', 'y', 'f', 'f', 'f'); \
                 INSERT INTO PERMISOS_AGENTE (agente_id, nivel, creado_en, caduca_en) \
                 VALUES (1, 'mirar', 'f', 'f'), (1, 'raro', 'f', 'f');",
            )
            .unwrap();
        // Cuenta todas las filas, también las retiradas o ilegibles.
        assert_eq!(migracion_13_recuento(&conexion).unwrap(), (1, 2));
    }
}

#[cfg(test)]
mod pruebas_del_wal {
    use super::*;

    /// Regresión: si el `-wal` desaparece entre que se ve y se copia (otro proceso
    /// hizo el checkpoint), la versión se lee del fichero principal en lugar de
    /// fallar con «No such file or directory». Era lo que hacía fallar a dos
    /// `magi agentes cortar` a la vez con el servidor vivo.
    #[test]
    fn un_wal_que_ya_no_existe_no_impide_leer_la_version() {
        let carpeta = tempfile::tempdir().unwrap();
        let ruta = carpeta.path().join("magi.db");
        {
            let conexion = Connection::open(&ruta).unwrap();
            conexion.execute_batch("PRAGMA user_version = 11;").unwrap();
        }
        assert!(
            !ruta_wal(&ruta).exists(),
            "la prueba parte de una base sin -wal"
        );

        assert_eq!(version_de_una_copia(&ruta).unwrap(), 11);
    }
}
