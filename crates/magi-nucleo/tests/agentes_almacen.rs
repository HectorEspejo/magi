//! Pruebas del almacén de la puerta para agentes (Fase 18b): la migración 13
//! (quita AGENTES, PERMISOS_AGENTE y PERMISO_DESTINOS y crea CLAVE_AGENTES,
//! MODOS_AGENTES y MODO_DESTINOS, anotando `agentes_migrados`), la clave, los
//! modos con sus destinos, las duraciones, renovar, quitar y cortar, las
//! cascadas al borrar un host o un grupo, la lectura tolerante de las tres
//! tablas (filas que escribió otro proceso o una base tocada a mano), los
//! envoltorios de `Almacen` y los tipos nuevos del registro.
//!
//! Todo va contra un almacén en memoria o una base temporal (la de los avisos
//! del log, los bloqueos entre conexiones y la migración); no se abre ninguna
//! conexión de red. Los datos son de ejemplo: hosts `web-01`, `db-01` y
//! `demo-*`, direcciones `192.0.2.x` y el usuario `usuario`. Las pruebas de la
//! Fase 18 de este fichero (fichas, niveles y permisos) se quitaron con sus
//! tablas: están en el historial de git por si sirven de plantilla.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier, Mutex};
use std::time::{Duration, Instant};

use rusqlite::params;

use magi_nucleo::almacen::agentes::{
    self, CambioClave, CorteModos, DestinoModo, ModoAgente, ModoDado, DURACIONES_LIBRE_MIN,
    ETIQUETA_MAX_CARACTERES, ETIQUETA_SIN_AGENTES, MODO_MAX_HORAS, MODO_MIN_HORAS,
    QUITADO_POR_CORTE, QUITADO_POR_USUARIO,
};
use magi_nucleo::almacen::migraciones::{
    self, comprobar_version_en_disco, ESQUEMA_AGENTES_F18, MIGRACIONES, VERSION_BD,
};
use magi_nucleo::almacen::Almacen;
use magi_nucleo::escritorio::TipoHost;
use magi_nucleo::modelo::{DatosHost, Origen};
use magi_nucleo::registro::{self, ResultadoRegistro};
use magi_nucleo::rutas::Equipo;

// ------------------------------------------------------------------ utilidades

/// Un instante fijo: los modos de estas pruebas se miden contra él.
const AHORA: &str = "2026-12-05T10:00:00+01:00";
/// `AHORA` más ocho horas (la duración por defecto de *mirar* y *con
/// aprobación*).
const OCHO_HORAS_DESPUES: &str = "2026-12-05T18:00:00+01:00";
/// Huellas (SHA-256 en hexadecimal) de ejemplo; no son de ninguna clave real.
const HASH: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const HASH_OTRO: &str = "2222222222222222222222222222222222222222222222222222222222222222";
const PREFIJO: &str = "magi_ag_AbCd";
const PREFIJO_OTRO: &str = "magi_ag_EfGh";

fn almacen() -> Almacen {
    Almacen::abrir_en_memoria().expect("almacén en memoria")
}

fn equipo() -> Equipo {
    Equipo::nuevo("pruebas", "linux")
}

/// Una base en un fichero temporal, abierta por el camino real.
fn base_en_fichero() -> (tempfile::TempDir, PathBuf, Almacen) {
    let directorio = tempfile::tempdir().unwrap();
    let ruta = directorio.path().join("magi.db");
    let almacen = Almacen::abrir(&ruta, &equipo(), "0.0.0").unwrap();
    (directorio, ruta, almacen)
}

/// Otra conexión a la misma base (otro proceso, a efectos de bloqueos).
fn otra_conexion(ruta: &Path) -> Almacen {
    Almacen::abrir(ruta, &equipo(), "0.0.0").unwrap()
}

fn crear_host(almacen: &Almacen, nombre: &str) -> i64 {
    crear_host_con(almacen, nombre, None, &[])
}

fn crear_host_con(
    almacen: &Almacen,
    nombre: &str,
    grupo_id: Option<i64>,
    etiquetas: &[&str],
) -> i64 {
    almacen
        .crear_host(
            &DatosHost {
                nombre: nombre.to_string(),
                direccion: "192.0.2.10".to_string(),
                usuario: Some("usuario".to_string()),
                grupo_id,
                etiquetas: etiquetas.iter().map(|e| (*e).to_string()).collect(),
                ..DatosHost::default()
            },
            Origen::Manual,
        )
        .expect("host ssh")
}

/// Un host de otro tipo que `ssh` (escritorio remoto). voxl necesita un salto.
fn crear_host_de_tipo(almacen: &Almacen, nombre: &str, tipo: TipoHost, salto: Option<i64>) -> i64 {
    almacen
        .crear_host(
            &DatosHost {
                nombre: nombre.to_string(),
                direccion: "192.0.2.30".to_string(),
                puerto: match tipo {
                    TipoHost::Rdp => 3389,
                    TipoHost::Vnc => 5900,
                    _ => 8080,
                },
                usuario: (tipo == TipoHost::Rdp).then(|| "usuario".to_string()),
                tipo,
                salto_host_id: salto,
                ..DatosHost::default()
            },
            Origen::Manual,
        )
        .unwrap_or_else(|error| panic!("host {tipo:?}: {error:#}"))
}

fn contar(almacen: &Almacen, tabla: &str) -> i64 {
    almacen
        .conexion()
        .query_row(&format!("SELECT COUNT(*) FROM {tabla}"), [], |fila| {
            fila.get(0)
        })
        .unwrap()
}

fn sql(almacen: &Almacen, orden: &str) {
    almacen
        .conexion()
        .execute_batch(orden)
        .unwrap_or_else(|error| panic!("{orden}: {error}"));
}

fn user_version(almacen: &Almacen) -> i64 {
    almacen
        .conexion()
        .query_row("PRAGMA user_version", [], |fila| fila.get(0))
        .unwrap()
}

/// ¿Cuántas veces hay una tabla o un índice con ese nombre?
fn en_el_esquema(almacen: &Almacen, tipo: &str, nombre: &str) -> i64 {
    almacen
        .conexion()
        .query_row(
            "SELECT COUNT(*) FROM sqlite_master WHERE type = ?1 AND name = ?2",
            [tipo, nombre],
            |fila| fila.get(0),
        )
        .unwrap()
}

fn existe_tabla(almacen: &Almacen, nombre: &str) -> bool {
    en_el_esquema(almacen, "table", nombre) > 0
}

const TABLAS_18B: [&str; 3] = ["CLAVE_AGENTES", "MODOS_AGENTES", "MODO_DESTINOS"];
const TABLAS_F18: [&str; 3] = ["AGENTES", "PERMISOS_AGENTE", "PERMISO_DESTINOS"];
const INDICES_18B: [&str; 6] = [
    "idx_modo_destinos_modo",
    "idx_modo_destinos_host",
    "idx_modo_destinos_host_unico",
    "idx_modo_destinos_grupo_unico",
    "idx_modo_destinos_etiqueta_unico",
    "idx_modo_destinos_todos_unico",
];

/// La base tiene las tablas e índices de la 18b, una vez cada uno, y ninguna
/// de la Fase 18.
fn comprobar_esquema_18b(almacen: &Almacen, contexto: &str) {
    for tabla in TABLAS_18B {
        assert_eq!(
            en_el_esquema(almacen, "table", tabla),
            1,
            "{contexto}: {tabla}"
        );
    }
    for indice in INDICES_18B {
        assert_eq!(
            en_el_esquema(almacen, "index", indice),
            1,
            "{contexto}: {indice}"
        );
    }
    for tabla in TABLAS_F18 {
        assert!(
            !existe_tabla(almacen, tabla),
            "{contexto}: {tabla} es de la Fase 18 y la quita la migración 13"
        );
    }
}

/// Las filas `agentes_migrados` de REGISTRO: (detalle, resultado, host_id).
fn agentes_migrados(almacen: &Almacen) -> Vec<(String, String, Option<i64>)> {
    let mut consulta = almacen
        .conexion()
        .prepare(
            "SELECT detalle, resultado, host_id FROM REGISTRO WHERE tipo = 'agentes_migrados' \
             ORDER BY id",
        )
        .unwrap();
    consulta
        .query_map([], |fila| Ok((fila.get(0)?, fila.get(1)?, fila.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<Vec<_>>>()
        .unwrap()
}

/// Deja una base en la versión 12 de verdad: sin las tablas de la migración 13
/// y con las de la Fase 18, vacías. El almacén sigue abierto (en 12 hasta que
/// se vuelva a abrir).
fn dejar_en_la_doce(almacen: &Almacen) {
    dejar_en_la_doce_sin_tablas(almacen);
    sql(almacen, ESQUEMA_AGENTES_F18);
}

/// Una base en 12 sin las tablas de agentes de ninguna de las dos fases (tocada
/// a mano o a medio deshacer).
fn dejar_en_la_doce_sin_tablas(almacen: &Almacen) {
    sql(
        almacen,
        "DROP TABLE MODO_DESTINOS; DROP TABLE MODOS_AGENTES; DROP TABLE CLAVE_AGENTES;
         DROP TABLE IF EXISTS CLAVES_MOVIL;
         ALTER TABLE HOSTS DROP COLUMN clave_movil_id;
         ALTER TABLE EQUIPOS DROP COLUMN ajustes_json;
         ALTER TABLE EQUIPOS DROP COLUMN aviso_push_json;
         ALTER TABLE SESIONES_PERSISTENTES DROP COLUMN usada_en;",
    );
    almacen
        .conexion()
        .pragma_update(None, "user_version", 12)
        .unwrap();
}

/// Siembra, en una base en 12, dos fichas y tres permisos de la Fase 18 con SQL
/// a mano (las funciones de la Fase 18 no se usan: se retiran con el sprint).
/// Una ficha retirada y un permiso retirado también cuentan.
fn sembrar_fichas_y_permisos(almacen: &Almacen, host: i64) {
    sql(
        almacen,
        &format!(
            "INSERT INTO AGENTES (nombre, nota, clave_hash, clave_prefijo, clave_cambiada_en, \
             creado_en, retirado_en) VALUES \
             ('claude', '', '{HASH}', '{PREFIJO}', '{AHORA}', '{AHORA}', NULL), \
             ('viejo', '', '{HASH_OTRO}', '{PREFIJO_OTRO}', '{AHORA}', '{AHORA}', '{AHORA}'); \
             INSERT INTO PERMISOS_AGENTE (agente_id, nivel, sensibles, creado_en, caduca_en, \
             renovado_en, retirado_en, retirado_por) VALUES \
             (1, 'mirar', 0, '{AHORA}', '{OCHO_HORAS_DESPUES}', NULL, NULL, NULL), \
             (1, 'shell', 1, '{AHORA}', '{OCHO_HORAS_DESPUES}', NULL, NULL, NULL), \
             (2, 'operar', 0, '{AHORA}', '{OCHO_HORAS_DESPUES}', NULL, '{AHORA}', 'usuario'); \
             INSERT INTO PERMISO_DESTINOS (permiso_id, host_id, grupo_id, etiqueta) VALUES \
             (1, {host}, NULL, NULL), (2, NULL, NULL, 'produccion'), (3, {host}, NULL, NULL);"
        ),
    );
}

/// Da un modo en `AHORA`.
fn dar(almacen: &Almacen, modo: ModoAgente, destinos: &[DestinoModo], minutos: u32) -> i64 {
    agentes::dar_modo(almacen.conexion(), modo, destinos, minutos, AHORA)
        .unwrap_or_else(|error| panic!("{modo:?} {destinos:?} {minutos}: {error:#}"))
}

fn modo(almacen: &Almacen, id: i64) -> ModoDado {
    agentes::obtener_modo(almacen.conexion(), id)
        .unwrap()
        .unwrap_or_else(|| panic!("el modo {id} existe y se lee"))
}

fn ids(modos: &[ModoDado]) -> Vec<i64> {
    modos.iter().map(|modo| modo.id).collect()
}

fn vigentes(almacen: &Almacen, ahora: &str) -> Vec<i64> {
    ids(&agentes::modos_vigentes(almacen.conexion(), ahora).unwrap())
}

fn listados(almacen: &Almacen, incluir_quitados: bool) -> Vec<i64> {
    ids(&agentes::listar_modos(almacen.conexion(), incluir_quitados).unwrap())
}

/// La fila de un modo tal cual está en la base, sin pasar por el módulo.
fn fila_cruda(almacen: &Almacen, id: i64) -> Vec<Option<String>> {
    almacen
        .conexion()
        .query_row(
            "SELECT modo, creado_en, caduca_en, renovado_en, quitado_en, quitado_por \
             FROM MODOS_AGENTES WHERE id = ?1",
            [id],
            |fila| {
                (0..6)
                    .map(|columna| {
                        let valor: rusqlite::types::Value = fila.get(columna)?;
                        Ok(match valor {
                            rusqlite::types::Value::Null => None,
                            otro => Some(format!("{otro:?}")),
                        })
                    })
                    .collect()
            },
        )
        .unwrap()
}

// Inserciones a mano: lo que dejaría otro proceso o una base tocada.

/// Los valores de una fila buena de MODOS_AGENTES, como literales SQL.
const MODO_BUENO: [(&str, &str); 6] = [
    ("modo", "'mirar'"),
    ("creado_en", "'2026-12-05T10:00:00+01:00'"),
    ("caduca_en", "'2026-12-05T18:00:00+01:00'"),
    ("renovado_en", "NULL"),
    ("quitado_en", "NULL"),
    ("quitado_por", "NULL"),
];

/// Una fila de MODOS_AGENTES con las columnas dadas cambiadas (literales SQL).
fn modo_con(almacen: &Almacen, cambios: &[(&str, &str)]) -> i64 {
    let (columnas, valores): (Vec<&str>, Vec<String>) = MODO_BUENO
        .iter()
        .map(|(columna, bueno)| {
            let valor = cambios
                .iter()
                .find(|(cambiada, _)| cambiada == columna)
                .map_or(*bueno, |(_, valor)| *valor);
            (*columna, valor.to_string())
        })
        .unzip();
    sql(
        almacen,
        &format!(
            "INSERT INTO MODOS_AGENTES ({}) VALUES ({})",
            columnas.join(", "),
            valores.join(", ")
        ),
    );
    almacen.conexion().last_insert_rowid()
}

/// Los valores de un destino vacío de MODO_DESTINOS, como literales SQL.
const DESTINO_VACIO: [(&str, &str); 4] = [
    ("host_id", "NULL"),
    ("grupo_id", "NULL"),
    ("etiqueta", "NULL"),
    ("todos", "0"),
];

/// Un destino de MODO_DESTINOS con las columnas dadas (literales SQL), sin
/// comprobar las claves ajenas: lo que dejaría una base tocada a mano.
fn destino_con(almacen: &Almacen, modo_id: i64, cambios: &[(&str, &str)]) -> i64 {
    let (columnas, valores): (Vec<&str>, Vec<String>) = DESTINO_VACIO
        .iter()
        .map(|(columna, vacio)| {
            let valor = cambios
                .iter()
                .find(|(cambiada, _)| cambiada == columna)
                .map_or(*vacio, |(_, valor)| *valor);
            (*columna, valor.to_string())
        })
        .unzip();
    sql(
        almacen,
        &format!(
            "PRAGMA foreign_keys = OFF; \
             INSERT INTO MODO_DESTINOS (modo_id, {}) VALUES ({modo_id}, {}); \
             PRAGMA foreign_keys = ON;",
            columnas.join(", "),
            valores.join(", ")
        ),
    );
    almacen.conexion().last_insert_rowid()
}

/// Los valores de una fila buena de CLAVE_AGENTES, como literales SQL.
const CLAVE_BUENA: [(&str, &str); 5] = [
    ("id", "1"),
    (
        "clave_hash",
        "'1111111111111111111111111111111111111111111111111111111111111111'",
    ),
    ("clave_prefijo", "'magi_ag_AbCd'"),
    ("creada_en", "'2026-12-05T10:00:00+01:00'"),
    ("cambiada_en", "'2026-12-05T10:00:00+01:00'"),
];

/// Sustituye la fila de CLAVE_AGENTES por una con las columnas dadas cambiadas.
fn clave_con(almacen: &Almacen, cambios: &[(&str, &str)]) {
    let (columnas, valores): (Vec<&str>, Vec<String>) = CLAVE_BUENA
        .iter()
        .map(|(columna, buena)| {
            let valor = cambios
                .iter()
                .find(|(cambiada, _)| cambiada == columna)
                .map_or(*buena, |(_, valor)| *valor);
            (*columna, valor.to_string())
        })
        .unzip();
    sql(
        almacen,
        &format!(
            "DELETE FROM CLAVE_AGENTES; INSERT INTO CLAVE_AGENTES ({}) VALUES ({});",
            columnas.join(", "),
            valores.join(", ")
        ),
    );
}

/// Las tres tablas sin restricciones ni tipos (columnas sin afinidad): lo que
/// dejaría otro proceso que las creara a su manera. Admiten NULL y cualquier
/// tipo en cualquier columna.
fn relajar_esquema(almacen: &Almacen) {
    sql(
        almacen,
        "PRAGMA foreign_keys = OFF;
         DROP TABLE MODO_DESTINOS; DROP TABLE MODOS_AGENTES; DROP TABLE CLAVE_AGENTES;
         CREATE TABLE CLAVE_AGENTES (id INTEGER PRIMARY KEY, clave_hash, clave_prefijo,
             creada_en, cambiada_en);
         CREATE TABLE MODOS_AGENTES (id INTEGER PRIMARY KEY AUTOINCREMENT, modo, creado_en,
             caduca_en, renovado_en, quitado_en, quitado_por);
         CREATE TABLE MODO_DESTINOS (id INTEGER PRIMARY KEY AUTOINCREMENT, modo_id INTEGER,
             host_id, grupo_id, etiqueta, todos);
         CREATE INDEX idx_modo_destinos_modo ON MODO_DESTINOS(modo_id);
         PRAGMA foreign_keys = ON;",
    );
}

/// Las columnas que cambia una fila hecha a mano: (columna, literal SQL).
type Cambios<'a> = Vec<(&'a str, &'a str)>;

/// Una fila de MODO_DESTINOS leída tal cual: host, grupo, etiqueta y `todos`.
type FilaDestino = (Option<i64>, Option<i64>, Option<String>, i64);

/// Los dos modos de estropear un texto con el SQL: UTF-8 inválido y un BLOB.
const TEXTOS_ROTOS: [&str; 2] = ["CAST(x'ff61' AS TEXT)", "x'00ff'"];

// --------------------------------------------------------------- captura del log

/// Suscriptor mínimo que guarda los mensajes de nivel `warn`: el núcleo no
/// depende de `tracing-subscriber`, y para contar avisos basta esto.
#[derive(Clone, Default)]
struct AvisosCapturados(Arc<Mutex<Vec<String>>>);

#[derive(Default)]
struct MensajeDelEvento(String);

impl tracing::field::Visit for MensajeDelEvento {
    fn record_debug(&mut self, campo: &tracing::field::Field, valor: &dyn std::fmt::Debug) {
        if campo.name() == "message" {
            self.0 = format!("{valor:?}");
        }
    }
}

impl tracing::Subscriber for AvisosCapturados {
    fn enabled(&self, _: &tracing::Metadata<'_>) -> bool {
        true
    }

    fn new_span(&self, _: &tracing::span::Attributes<'_>) -> tracing::span::Id {
        tracing::span::Id::from_u64(1)
    }

    fn record(&self, _: &tracing::span::Id, _: &tracing::span::Record<'_>) {}

    fn record_follows_from(&self, _: &tracing::span::Id, _: &tracing::span::Id) {}

    fn event(&self, evento: &tracing::Event<'_>) {
        if *evento.metadata().level() != tracing::Level::WARN {
            return;
        }
        let mut mensaje = MensajeDelEvento::default();
        evento.record(&mut mensaje);
        self.0.lock().unwrap().push(mensaje.0);
    }

    fn enter(&self, _: &tracing::span::Id) {}

    fn exit(&self, _: &tracing::span::Id) {}
}

/// Ejecuta `cuerpo` con un suscriptor propio (solo de este hilo) y devuelve
/// los avisos que dejó.
fn con_avisos<T>(cuerpo: impl FnOnce() -> T) -> (T, Vec<String>) {
    let captura = AvisosCapturados::default();
    let resultado = tracing::subscriber::with_default(captura.clone(), cuerpo);
    let avisos = captura.0.lock().unwrap().clone();
    (resultado, avisos)
}

// ================================================================== migración

#[test]
fn una_base_nueva_nace_en_la_trece_con_las_tablas_de_la_fase_18b() {
    let (_directorio, _ruta, almacen) = base_en_fichero();
    assert_eq!(user_version(&almacen), VERSION_BD);
    comprobar_esquema_18b(&almacen, "base nueva");
    for tabla in TABLAS_18B {
        assert_eq!(contar(&almacen, tabla), 0, "{tabla} nace vacía");
    }
    assert!(
        agentes_migrados(&almacen).is_empty(),
        "una base nueva no tenía nada que retirar"
    );
    assert!(almacen.clave_agentes().unwrap().is_none());
    assert!(almacen.listar_modos_agentes().unwrap().is_empty());
    // También en memoria (la de las pruebas y la del móvil sin fichero).
    let en_memoria = almacen_en_memoria_comprobado();
    assert_eq!(user_version(&en_memoria), VERSION_BD);
}

fn almacen_en_memoria_comprobado() -> Almacen {
    let almacen = almacen();
    comprobar_esquema_18b(&almacen, "en memoria");
    almacen
}

/// `VERSION_BD` cuenta las migraciones SQL de la lista y las de Rust (de la 7 a
/// la 13): las dos cosas tienen que cuadrar con lo que escribe la migración.
/// Una base en 14 (la que escribiría la versión siguiente) no se abre ni se
/// toca.
#[test]
fn la_version_de_esquema_es_la_trece_y_una_base_en_la_catorce_no_se_abre() {
    assert_eq!(VERSION_BD, 16);
    assert_eq!(VERSION_BD, MIGRACIONES.len() as i64 + 10);

    let (directorio, ruta, almacen) = base_en_fichero();
    assert_eq!(user_version(&almacen), VERSION_BD);
    almacen.cerrar().unwrap();
    comprobar_version_en_disco(&ruta).expect("la versión actual se abre");

    let futura = directorio.path().join("futura.db");
    {
        let conexion = rusqlite::Connection::open(&futura).unwrap();
        conexion
            .execute_batch(
                "CREATE TABLE MARCA (valor TEXT); INSERT INTO MARCA VALUES ('intacta'); \
                 PRAGMA user_version = 17;",
            )
            .unwrap();
    }
    let antes = std::fs::read(&futura).unwrap();
    let error = comprobar_version_en_disco(&futura).unwrap_err();
    assert!(
        error.to_string().contains("versión más nueva de MAGI"),
        "{error}"
    );
    let Err(error) = Almacen::abrir(&futura, &equipo(), "0.0.0") else {
        panic!("una base en la 14 no se abre");
    };
    assert!(format!("{error:#}").contains("actualiza MAGI"), "{error:#}");
    assert_eq!(
        std::fs::read(&futura).unwrap(),
        antes,
        "el fichero queda intacto"
    );
}

#[test]
fn una_base_en_la_doce_sin_fichas_pasa_a_la_trece_sin_anotar_nada() {
    let (_directorio, ruta, almacen) = base_en_fichero();
    dejar_en_la_doce(&almacen);
    assert!(existe_tabla(&almacen, "AGENTES"));
    assert!(!existe_tabla(&almacen, "CLAVE_AGENTES"));
    almacen.cerrar().unwrap();

    let almacen = otra_conexion(&ruta);
    assert_eq!(user_version(&almacen), VERSION_BD);
    comprobar_esquema_18b(&almacen, "desde una 12 vacía");
    assert!(
        agentes_migrados(&almacen).is_empty(),
        "no había fichas ni permisos"
    );
}

/// Una base en 12 sin las tablas de la Fase 18 (tocada a mano o a medio
/// deshacer) no puede quedarse sin abrir en cada arranque: el recuento da cero
/// y la migración sigue.
#[test]
fn una_base_en_la_doce_sin_las_tablas_de_la_fase_18_pasa_a_la_trece() {
    let (_directorio, ruta, almacen) = base_en_fichero();
    let host = crear_host(&almacen, "web-01");
    dejar_en_la_doce_sin_tablas(&almacen);
    for tabla in TABLAS_F18.iter().chain(TABLAS_18B.iter()) {
        assert!(
            !existe_tabla(&almacen, tabla),
            "el escenario no tiene {tabla}"
        );
    }
    almacen.cerrar().unwrap();

    let almacen = otra_conexion(&ruta);
    assert_eq!(user_version(&almacen), VERSION_BD);
    comprobar_esquema_18b(&almacen, "desde una 12 sin tablas");
    assert!(agentes_migrados(&almacen).is_empty());
    assert_eq!(almacen.obtener_host(host).unwrap().nombre, "web-01");
    // Y la base sirve: se puede dar un modo.
    dar(&almacen, ModoAgente::Mirar, &[DestinoModo::Host(host)], 60);
    almacen.cerrar().unwrap();
    assert_eq!(user_version(&otra_conexion(&ruta)), VERSION_BD);
}

/// Desde una base de la 1.6 (user_version 11): la 12 crea las tablas de la
/// Fase 18, vacías, y la 13 las quita sin anotar nada.
#[test]
fn una_base_en_la_once_pasa_por_la_doce_y_llega_a_la_trece() {
    let (_directorio, ruta, almacen) = base_en_fichero();
    let host = crear_host(&almacen, "web-01");
    dejar_en_la_doce_sin_tablas(&almacen);
    almacen
        .conexion()
        .pragma_update(None, "user_version", 11)
        .unwrap();
    almacen.cerrar().unwrap();

    let almacen = otra_conexion(&ruta);
    assert_eq!(user_version(&almacen), VERSION_BD);
    comprobar_esquema_18b(&almacen, "desde la 11");
    assert!(agentes_migrados(&almacen).is_empty());
    assert_eq!(almacen.obtener_host(host).unwrap().nombre, "web-01");
}

/// AC: Dada una `magi.db` en `user_version` 12 con dos fichas y tres permisos,
/// cuando se abre con la 18b, entonces queda en 13 sin esas tablas y REGISTRO
/// dice que se retiraron dos fichas y tres permisos.
#[test]
fn una_base_en_la_doce_con_dos_fichas_y_tres_permisos_anota_que_se_retiraron() {
    let (_directorio, ruta, almacen) = base_en_fichero();
    let host = crear_host(&almacen, "web-01");
    dejar_en_la_doce(&almacen);
    sembrar_fichas_y_permisos(&almacen, host);
    assert_eq!(contar(&almacen, "AGENTES"), 2);
    assert_eq!(contar(&almacen, "PERMISOS_AGENTE"), 3);
    assert_eq!(contar(&almacen, "PERMISO_DESTINOS"), 3);
    almacen.cerrar().unwrap();

    let almacen = otra_conexion(&ruta);
    assert_eq!(user_version(&almacen), VERSION_BD);
    comprobar_esquema_18b(&almacen, "AC");
    assert_eq!(
        agentes_migrados(&almacen),
        vec![(
            "migración 13: se retiraron 2 fichas y 3 permisos de agentes de la Fase 18".to_string(),
            "ok".to_string(),
            None
        )]
    );
    // La fila es como cualquier otra de REGISTRO: con fecha, sin identidad y
    // sin nada de lo que había en las fichas (ni nombres, ni prefijos, ni
    // huellas).
    let (fecha, identidad, detalle): (String, Option<i64>, String) = almacen
        .conexion()
        .query_row(
            "SELECT fecha, identidad_id, detalle FROM REGISTRO WHERE tipo = 'agentes_migrados'",
            [],
            |fila| Ok((fila.get(0)?, fila.get(1)?, fila.get(2)?)),
        )
        .unwrap();
    assert!(
        chrono::DateTime::parse_from_rfc3339(&fecha).is_ok(),
        "{fecha}"
    );
    assert_eq!(identidad, None);
    for dato in ["claude", "viejo", PREFIJO, PREFIJO_OTRO, HASH, HASH_OTRO] {
        assert!(
            !detalle.contains(dato),
            "el detalle lleva «{dato}»: {detalle}"
        );
    }
    // Las tablas nuevas nacen vacías: nada de la Fase 18 pasa a ser un modo ni
    // una clave (hay que configurar el agente otra vez).
    for tabla in TABLAS_18B {
        assert_eq!(contar(&almacen, tabla), 0, "{tabla}");
    }
    // El inventario no se toca: el host sigue ahí.
    assert_eq!(almacen.obtener_host(host).unwrap().nombre, "web-01");

    // Es idempotente: volver a abrir no anota otra vez ni cambia nada.
    almacen.cerrar().unwrap();
    let otra_vez = otra_conexion(&ruta);
    assert_eq!(user_version(&otra_vez), VERSION_BD);
    assert_eq!(agentes_migrados(&otra_vez).len(), 1);
}

/// Basta con fichas o con permisos para anotar; los permisos se cuentan todos,
/// también los que apuntan a fichas o hosts que no existen (filas que dejó una
/// base sin `foreign_keys`): quitar sus tablas no tropieza con ellas.
#[test]
fn solo_fichas_o_solo_permisos_tambien_se_anotan_y_las_referencias_rotas_no_estorban() {
    // Solo una ficha (retirada).
    let (_directorio, ruta, almacen) = base_en_fichero();
    dejar_en_la_doce(&almacen);
    sql(
        &almacen,
        &format!(
            "INSERT INTO AGENTES (nombre, clave_hash, clave_prefijo, clave_cambiada_en, \
             creado_en, retirado_en) VALUES ('claude', '{HASH}', '{PREFIJO}', '{AHORA}', \
             '{AHORA}', '{AHORA}');"
        ),
    );
    almacen.cerrar().unwrap();
    let almacen = otra_conexion(&ruta);
    assert_eq!(user_version(&almacen), VERSION_BD);
    assert_eq!(
        agentes_migrados(&almacen),
        vec![(
            "migración 13: se retiraron 1 ficha y 0 permisos de agentes de la Fase 18".to_string(),
            "ok".to_string(),
            None
        )]
    );

    // Solo permisos, de una ficha que no existe y con un destino a un host que
    // tampoco existe.
    let (_directorio, ruta, almacen) = base_en_fichero();
    dejar_en_la_doce(&almacen);
    sql(
        &almacen,
        &format!(
            "PRAGMA foreign_keys = OFF; \
             INSERT INTO PERMISOS_AGENTE (agente_id, nivel, sensibles, creado_en, caduca_en) \
             VALUES (7, 'mirar', 0, '{AHORA}', '{AHORA}'), (8, 'raro', 9, 'x', 'y'); \
             INSERT INTO PERMISO_DESTINOS (permiso_id, host_id) VALUES (1, 999); \
             PRAGMA foreign_keys = ON;"
        ),
    );
    almacen.cerrar().unwrap();
    let almacen = otra_conexion(&ruta);
    assert_eq!(user_version(&almacen), VERSION_BD);
    comprobar_esquema_18b(&almacen, "referencias rotas");
    assert_eq!(
        agentes_migrados(&almacen),
        vec![(
            "migración 13: se retiraron 0 fichas y 2 permisos de agentes de la Fase 18".to_string(),
            "ok".to_string(),
            None
        )]
    );
}

/// El recuento, el cambio de tablas, la anotación y la versión van en la misma
/// transacción: si REGISTRO no se puede escribir, la base se queda en 12 con
/// sus fichas y sus permisos, y la siguiente apertura lo hace todo.
#[test]
fn si_la_anotacion_falla_la_base_se_queda_en_la_doce_entera() {
    let (_directorio, ruta, almacen) = base_en_fichero();
    let host = crear_host(&almacen, "web-01");
    dejar_en_la_doce(&almacen);
    sembrar_fichas_y_permisos(&almacen, host);
    sql(
        &almacen,
        "CREATE TRIGGER registro_cerrado BEFORE INSERT ON REGISTRO \
         BEGIN SELECT RAISE(ABORT, 'registro cerrado'); END;",
    );
    almacen.cerrar().unwrap();

    let Err(error) = Almacen::abrir(&ruta, &equipo(), "0.0.0") else {
        panic!("sin poder anotar, la migración no se aplica");
    };
    assert!(format!("{error:#}").contains("REGISTRO"), "{error:#}");
    {
        let conexion = rusqlite::Connection::open(&ruta).unwrap();
        let version: i64 = conexion
            .query_row("PRAGMA user_version", [], |fila| fila.get(0))
            .unwrap();
        assert_eq!(version, 12, "nada a medias");
        let cuantas = |tabla: &str| -> i64 {
            conexion
                .query_row(&format!("SELECT COUNT(*) FROM {tabla}"), [], |fila| {
                    fila.get(0)
                })
                .unwrap()
        };
        assert_eq!(cuantas("AGENTES"), 2);
        assert_eq!(cuantas("PERMISOS_AGENTE"), 3);
        assert_eq!(cuantas("PERMISO_DESTINOS"), 3);
        let nuevas: i64 = conexion
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' \
                 AND name IN ('CLAVE_AGENTES', 'MODOS_AGENTES', 'MODO_DESTINOS')",
                [],
                |fila| fila.get(0),
            )
            .unwrap();
        assert_eq!(nuevas, 0, "las tablas nuevas tampoco se quedan");
        conexion
            .execute_batch("DROP TRIGGER registro_cerrado;")
            .unwrap();
    }

    let almacen = otra_conexion(&ruta);
    assert_eq!(user_version(&almacen), VERSION_BD);
    comprobar_esquema_18b(&almacen, "tras el reintento");
    assert_eq!(agentes_migrados(&almacen).len(), 1);
}

/// La 13 es idempotente (`IF EXISTS` e `IF NOT EXISTS`): si se aplica sobre una
/// base que ya tiene sus tablas (una 13 con `user_version` vuelta a 12 a mano),
/// no falla ni vacía la clave ni los modos que hubiera.
#[test]
fn volver_a_aplicar_la_trece_no_falla_ni_vacia_lo_que_ya_hay() {
    let (_directorio, ruta, almacen) = base_en_fichero();
    let host = crear_host(&almacen, "web-01");
    agentes::fijar_clave(almacen.conexion(), HASH, PREFIJO, AHORA).unwrap();
    let id = dar(
        &almacen,
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(host), DestinoModo::Todos],
        8 * 60,
    );
    sql(
        &almacen,
        "DROP TABLE IF EXISTS CLAVES_MOVIL;
         ALTER TABLE HOSTS DROP COLUMN clave_movil_id;
         ALTER TABLE EQUIPOS DROP COLUMN ajustes_json;
         ALTER TABLE EQUIPOS DROP COLUMN aviso_push_json;
         ALTER TABLE SESIONES_PERSISTENTES DROP COLUMN usada_en;",
    );
    almacen
        .conexion()
        .pragma_update(None, "user_version", 12)
        .unwrap();
    almacen.cerrar().unwrap();

    let almacen = otra_conexion(&ruta);
    assert_eq!(user_version(&almacen), VERSION_BD);
    comprobar_esquema_18b(&almacen, "otra vez");
    assert!(agentes_migrados(&almacen).is_empty());
    assert_eq!(
        agentes::leer_clave(almacen.conexion())
            .unwrap()
            .unwrap()
            .clave_hash,
        HASH
    );
    assert_eq!(
        modo(&almacen, id).destinos,
        vec![DestinoModo::Host(host), DestinoModo::Todos]
    );
}

/// Como la 12: varios procesos que abren a la vez una base en 12 (la ventana y
/// el servidor, tras actualizar) migran una sola vez, anotan una sola fila y
/// dejan cada tabla y cada índice una sola vez.
#[test]
fn abrir_a_la_vez_una_base_en_la_doce_migra_y_anota_una_sola_vez() {
    for ronda in 0..20 {
        let (_directorio, ruta, almacen) = base_en_fichero();
        let host = crear_host(&almacen, "web-01");
        dejar_en_la_doce(&almacen);
        sembrar_fichas_y_permisos(&almacen, host);
        almacen.cerrar().unwrap();

        let barrera = Arc::new(Barrier::new(4));
        let hilos: Vec<_> = (0..4)
            .map(|_| {
                let ruta = ruta.clone();
                let barrera = Arc::clone(&barrera);
                std::thread::spawn(move || {
                    barrera.wait();
                    Almacen::abrir(&ruta, &equipo(), "0.0.0").map(|almacen| almacen.cerrar())
                })
            })
            .collect();
        for hilo in hilos {
            hilo.join()
                .unwrap()
                .unwrap_or_else(|error| panic!("ronda {ronda}: una apertura falló: {error:#}"))
                .unwrap();
        }
        let almacen = otra_conexion(&ruta);
        assert_eq!(user_version(&almacen), VERSION_BD, "ronda {ronda}");
        assert_eq!(agentes_migrados(&almacen).len(), 1, "ronda {ronda}");
        comprobar_esquema_18b(&almacen, &format!("ronda {ronda}"));
    }
}

/// Lo que avisa el manejador de espera de la prueba siguiente: que la
/// migración ya espera el bloqueo de escritura.
static MIGRACION_ESPERA: AtomicBool = AtomicBool::new(false);

/// Manejador de `SQLITE_BUSY` de la conexión que migra: avisa de que espera y
/// reintenta, como `busy_timeout` (hasta unos 10 s).
fn avisar_que_la_migracion_espera(intentos: i32) -> bool {
    MIGRACION_ESPERA.store(true, Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(5));
    intentos < 2_000
}

/// Regresión: si una versión más nueva de MAGI sube la base a 14 mientras esta
/// espera el bloqueo para migrar (ya comprobada la versión), la relectura de
/// dentro de la transacción la rechaza con el error de siempre y no toca nada:
/// un binario que conoce la 13 no trabaja sobre una base 14. Con dos
/// conexiones: la «nueva» tiene el bloqueo de escritura con la 14 sin
/// confirmar (la que migra no la ve al comprobar) y la confirma en cuanto la
/// que migra se pone a esperar. Desde la 12 (lo para la migración 13) y desde
/// la 11 (lo para la 12).
#[test]
fn una_base_que_pasa_a_la_catorce_mientras_se_espera_para_migrar_no_se_abre() {
    for desde in [12, 11] {
        let (_directorio, ruta, almacen) = base_en_fichero();
        let host = crear_host(&almacen, "web-01");
        if desde == 12 {
            dejar_en_la_doce(&almacen);
            sembrar_fichas_y_permisos(&almacen, host);
        } else {
            dejar_en_la_doce_sin_tablas(&almacen);
            almacen
                .conexion()
                .pragma_update(None, "user_version", desde)
                .unwrap();
        }
        almacen.cerrar().unwrap();

        let nueva = rusqlite::Connection::open(&ruta).unwrap();
        nueva
            .execute_batch("BEGIN IMMEDIATE; PRAGMA user_version = 17;")
            .unwrap();
        MIGRACION_ESPERA.store(false, Ordering::SeqCst);
        let mut la_que_migra = rusqlite::Connection::open(&ruta).unwrap();
        la_que_migra
            .busy_handler(Some(avisar_que_la_migracion_espera))
            .unwrap();
        let migracion = std::thread::spawn(move || {
            migraciones::aplicar(&mut la_que_migra, &equipo(), "0.0.0").map(|_| ())
        });
        let inicio = Instant::now();
        while !MIGRACION_ESPERA.load(Ordering::SeqCst) {
            assert!(
                inicio.elapsed() < Duration::from_secs(10),
                "desde la {desde}: la migración no llegó a esperar el bloqueo"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        nueva.execute_batch("COMMIT;").unwrap();

        let error = migracion
            .join()
            .unwrap()
            .expect_err("una base que ya está en la 14 no se migra ni se abre");
        assert!(
            format!("{error:#}").contains("versión más nueva de MAGI"),
            "desde la {desde}: {error:#}"
        );
        // Intacta: en la 14, sin las tablas de la 13 (ni, desde la 11, las de
        // la 12) y sin anotar nada.
        let conexion = rusqlite::Connection::open(&ruta).unwrap();
        let valor = |consulta: &str| -> i64 {
            conexion
                .query_row(consulta, [], |fila| fila.get(0))
                .unwrap_or_else(|error| panic!("{consulta}: {error}"))
        };
        assert_eq!(valor("PRAGMA user_version"), 17, "desde la {desde}");
        let tablas = |nombres: [&str; 3]| -> i64 {
            valor(&format!(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name IN ('{}')",
                nombres.join("', '")
            ))
        };
        assert_eq!(tablas(TABLAS_18B), 0, "desde la {desde}");
        if desde == 12 {
            assert_eq!(valor("SELECT COUNT(*) FROM AGENTES"), 2);
            assert_eq!(valor("SELECT COUNT(*) FROM PERMISOS_AGENTE"), 3);
        } else {
            assert_eq!(tablas(TABLAS_F18), 0, "desde la 11");
        }
        assert_eq!(
            valor("SELECT COUNT(*) FROM REGISTRO WHERE tipo = 'agentes_migrados'"),
            0,
            "desde la {desde}"
        );
    }
}

// ====================================================================== clave

#[test]
fn la_clave_se_crea_y_se_rehace_conservando_cuando_se_creo() {
    let almacen = almacen();
    let conexion = almacen.conexion();
    assert!(agentes::leer_clave(conexion).unwrap().is_none());

    assert_eq!(
        agentes::fijar_clave(conexion, HASH, PREFIJO, AHORA).unwrap(),
        CambioClave::Creada
    );
    let clave = agentes::leer_clave(conexion).unwrap().expect("hay clave");
    assert_eq!(clave.clave_hash, HASH);
    assert_eq!(clave.clave_prefijo, PREFIJO);
    assert_eq!(clave.creada_en, AHORA);
    assert_eq!(clave.cambiada_en, AHORA);

    // Rehacer: misma fila, huella y prefijo nuevos, `cambiada_en` nueva y
    // `creada_en` la de la primera. Una fecha en UTC se guarda con su desfase.
    let despues = "2026-12-06T09:00:00Z";
    assert_eq!(
        agentes::fijar_clave(conexion, HASH_OTRO, PREFIJO_OTRO, despues).unwrap(),
        CambioClave::Cambiada
    );
    let clave = agentes::leer_clave(conexion).unwrap().expect("hay clave");
    assert_eq!(clave.clave_hash, HASH_OTRO);
    assert_eq!(clave.clave_prefijo, PREFIJO_OTRO);
    assert_eq!(clave.creada_en, AHORA, "creada_en es la de la primera");
    assert_eq!(clave.cambiada_en, "2026-12-06T09:00:00+00:00");

    // Rehacer otra vez (aunque sea con la misma huella) sigue siendo un cambio.
    let mas_tarde = "2026-12-07T09:00:00+01:00";
    assert_eq!(
        agentes::fijar_clave(conexion, HASH_OTRO, PREFIJO_OTRO, mas_tarde).unwrap(),
        CambioClave::Cambiada
    );
    let clave = agentes::leer_clave(conexion).unwrap().unwrap();
    assert_eq!(clave.creada_en, AHORA);
    assert_eq!(clave.cambiada_en, mas_tarde);
    assert_eq!(contar(&almacen, "CLAVE_AGENTES"), 1, "una sola fila");
    let id: i64 = conexion
        .query_row("SELECT id FROM CLAVE_AGENTES", [], |fila| fila.get(0))
        .unwrap();
    assert_eq!(id, 1);
}

/// La huella es un SHA-256 en hexadecimal minúscula y el prefijo, los 12
/// primeros caracteres de la clave: lo demás no se guarda y el error no repite
/// lo recibido (podría ser la clave entera).
#[test]
fn una_huella_o_un_prefijo_mal_formados_no_se_guardan_y_el_error_no_los_repite() {
    let almacen = almacen();
    let conexion = almacen.conexion();
    let clave_entera = "magi_ag_AbCdEfGhIjKlMnOpQrStUvWxYz0123456789-_AbCd";
    let malas_huellas = [
        String::new(),
        "no-es-un-sha".to_string(),
        "A".repeat(64),
        "a".repeat(63),
        "a".repeat(65),
        "g".repeat(64),
        format!("{} ", "a".repeat(63)),
        clave_entera.to_string(),
    ];
    for mala in &malas_huellas {
        let error = agentes::fijar_clave(conexion, mala, PREFIJO, AHORA).unwrap_err();
        let texto = format!("{error:#}");
        assert!(texto.contains("SHA-256"), "{mala:?}: {texto}");
        if !mala.is_empty() {
            assert!(!texto.contains(mala.as_str()), "repite {mala:?}: {texto}");
        }
    }
    for malo in [
        "",
        "magi_ag_",
        "magi_ag_abc",
        "magi_ag_abcde",
        "otro_ag_AbCd",
        "magi_ag_ab d",
        "magi_ag_ñññ",
        clave_entera,
    ] {
        let error = agentes::fijar_clave(conexion, HASH, malo, AHORA).unwrap_err();
        let texto = format!("{error:#}");
        assert!(texto.contains("prefijo"), "{malo:?}: {texto}");
        if malo.len() > "magi_ag_".len() {
            assert!(!texto.contains(malo), "repite {malo:?}: {texto}");
        }
    }
    for reloj in ["", "ayer", "2026-12-05", "2026-13-45T00:00:00+01:00"] {
        assert!(
            agentes::fijar_clave(conexion, HASH, PREFIJO, reloj).is_err(),
            "{reloj:?}"
        );
    }
    assert_eq!(contar(&almacen, "CLAVE_AGENTES"), 0);

    // Con una clave guardada, un intento malo no la toca.
    agentes::fijar_clave(conexion, HASH, PREFIJO, AHORA).unwrap();
    assert!(agentes::fijar_clave(conexion, "malo", PREFIJO_OTRO, AHORA).is_err());
    assert!(agentes::fijar_clave(conexion, HASH_OTRO, "malo", AHORA).is_err());
    let clave = agentes::leer_clave(conexion).unwrap().unwrap();
    assert_eq!(
        (clave.clave_hash.as_str(), clave.clave_prefijo.as_str()),
        (HASH, PREFIJO)
    );
}

/// Una fila de CLAVE_AGENTES que no se entiende cuenta como «sin clave» (falla
/// cerrado: ninguna clave casa con ella) y se sustituye al fijar otra. Su
/// `creada_en` solo se conserva si es una fecha que se sabe leer.
#[test]
fn una_fila_de_la_clave_rota_cuenta_como_sin_clave_y_se_sustituye() {
    let mal_hash = "'ROTA'";
    let rotas: Vec<(&str, Cambios<'_>, bool)> = vec![
        // (qué, cambios, ¿se conserva creada_en al rehacer?)
        (
            "huella que no es un SHA-256",
            vec![("clave_hash", mal_hash)],
            true,
        ),
        (
            "huella en mayúsculas",
            vec![(
                "clave_hash",
                "'AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA'",
            )],
            true,
        ),
        ("prefijo corto", vec![("clave_prefijo", "'magi_ag_'")], true),
        (
            "prefijo de otro",
            vec![("clave_prefijo", "'otro_ag_AbCd'")],
            true,
        ),
        ("creada_en vacía", vec![("creada_en", "''")], false),
        (
            "cambiada_en en blanco",
            vec![("cambiada_en", "'   '")],
            true,
        ),
        ("huella en un BLOB", vec![("clave_hash", "x'00ff'")], true),
        (
            "huella con UTF-8 inválido",
            vec![("clave_hash", "CAST(x'ff61' AS TEXT)")],
            true,
        ),
        (
            "prefijo en un BLOB",
            vec![("clave_prefijo", "x'00ff'")],
            true,
        ),
        (
            "creada_en en un BLOB",
            vec![("creada_en", "x'00ff'")],
            false,
        ),
        (
            "creada_en con UTF-8 inválido",
            vec![("creada_en", "CAST(x'ff61' AS TEXT)")],
            false,
        ),
        (
            "cambiada_en con UTF-8 inválido",
            vec![("cambiada_en", "CAST(x'ff61' AS TEXT)")],
            true,
        ),
    ];
    for (que, cambios, conserva) in rotas {
        let almacen = almacen();
        clave_con(&almacen, &cambios);
        assert!(
            agentes::leer_clave(almacen.conexion())
                .unwrap_or_else(|error| panic!("{que}: {error:#}"))
                .is_none(),
            "{que}: una fila rota no es una clave"
        );
        assert!(almacen.clave_agentes().unwrap().is_none(), "{que}");

        let despues = "2026-12-06T09:00:00+01:00";
        assert_eq!(
            agentes::fijar_clave(almacen.conexion(), HASH_OTRO, PREFIJO_OTRO, despues).unwrap(),
            CambioClave::Cambiada,
            "{que}: había fila"
        );
        let clave = agentes::leer_clave(almacen.conexion())
            .unwrap()
            .unwrap_or_else(|| panic!("{que}: rehacer la deja legible"));
        assert_eq!(clave.clave_hash, HASH_OTRO, "{que}");
        assert_eq!(clave.cambiada_en, despues, "{que}");
        let creada = if conserva { AHORA } else { despues };
        assert_eq!(clave.creada_en, creada, "{que}");
        assert_eq!(contar(&almacen, "CLAVE_AGENTES"), 1, "{que}");
    }

    // Una `creada_en` que es texto pero no una fecha no se conserva: la vista
    // diría «creada el ayer».
    let almacen = almacen();
    clave_con(&almacen, &[("creada_en", "'ayer'")]);
    agentes::fijar_clave(almacen.conexion(), HASH_OTRO, PREFIJO_OTRO, AHORA).unwrap();
    assert_eq!(
        agentes::leer_clave(almacen.conexion())
            .unwrap()
            .unwrap()
            .creada_en,
        AHORA
    );
}

/// Sin las restricciones del esquema (otro proceso que creó la tabla a su
/// manera), un NULL donde no se espera tampoco tira la lectura.
#[test]
fn una_clave_con_nulos_o_tipos_raros_sin_restricciones_es_sin_clave() {
    for columna in ["clave_hash", "clave_prefijo", "creada_en", "cambiada_en"] {
        for valor in ["NULL", "42", "4.5"] {
            let almacen = almacen();
            relajar_esquema(&almacen);
            clave_con(&almacen, &[(columna, valor)]);
            assert!(
                agentes::leer_clave(almacen.conexion())
                    .unwrap_or_else(|error| panic!("{columna}={valor}: {error:#}"))
                    .is_none(),
                "{columna}={valor}"
            );
            agentes::fijar_clave(almacen.conexion(), HASH, PREFIJO, AHORA)
                .unwrap_or_else(|error| panic!("{columna}={valor}: {error:#}"));
            assert!(
                agentes::leer_clave(almacen.conexion()).unwrap().is_some(),
                "{columna}={valor}: rehacer la deja legible"
            );
        }
    }
}

#[test]
fn una_clave_rota_avisa_una_sola_vez_sin_sus_datos_y_otra_vez_si_se_vuelve_a_romper() {
    let (_directorio, _ruta, almacen) = base_en_fichero();
    let huella_rota = "huella-que-no-debe-salir-al-log";
    clave_con(&almacen, &[("clave_hash", &format!("'{huella_rota}'"))]);

    let (clave, avisos) = con_avisos(|| agentes::leer_clave(almacen.conexion()).unwrap());
    assert!(clave.is_none());
    assert_eq!(avisos.len(), 1, "una fila rota, un aviso: {avisos:?}");
    assert!(avisos[0].contains("CLAVE_AGENTES") || avisos[0].contains("agentes"));
    assert!(!avisos[0].contains(huella_rota), "{}", avisos[0]);
    assert!(!avisos[0].contains(PREFIJO), "{}", avisos[0]);
    let (_, avisos) = con_avisos(|| {
        agentes::leer_clave(almacen.conexion()).unwrap();
        almacen.clave_agentes().unwrap()
    });
    assert!(
        avisos.is_empty(),
        "la misma fila no vuelve a avisar: {avisos:?}"
    );

    // Arreglada, se lee sin avisar; rota otra vez, avisa otra vez.
    clave_con(&almacen, &[]);
    let (clave, avisos) = con_avisos(|| agentes::leer_clave(almacen.conexion()).unwrap());
    assert!(clave.is_some());
    assert!(avisos.is_empty(), "{avisos:?}");
    clave_con(&almacen, &[("creada_en", "''")]);
    let (clave, avisos) = con_avisos(|| agentes::leer_clave(almacen.conexion()).unwrap());
    assert!(clave.is_none());
    assert_eq!(avisos.len(), 1, "se rompió otra vez: {avisos:?}");
}

/// Dos ventanas (o la ventana y `magi agentes config --rehacer`) que fijan la
/// clave a la vez: una sola fila, con la huella y el prefijo de la misma
/// llamada, y una sola de las dos la creó.
#[test]
fn fijar_la_clave_a_la_vez_desde_dos_conexiones_deja_una_sola_fila_coherente() {
    let (_directorio, ruta, almacen) = base_en_fichero();
    for ronda in 0..20 {
        sql(&almacen, "DELETE FROM CLAVE_AGENTES;");
        let barrera = Arc::new(Barrier::new(2));
        let hilos: Vec<_> = [(HASH, PREFIJO), (HASH_OTRO, PREFIJO_OTRO)]
            .into_iter()
            .map(|(huella, prefijo)| {
                let otra = otra_conexion(&ruta);
                let barrera = Arc::clone(&barrera);
                std::thread::spawn(move || {
                    barrera.wait();
                    agentes::fijar_clave(otra.conexion(), huella, prefijo, AHORA).unwrap()
                })
            })
            .collect();
        let mut cambios: Vec<CambioClave> = hilos.into_iter().map(|h| h.join().unwrap()).collect();
        cambios.sort_by_key(|cambio| *cambio == CambioClave::Cambiada);
        assert_eq!(
            cambios,
            vec![CambioClave::Creada, CambioClave::Cambiada],
            "ronda {ronda}"
        );
        assert_eq!(contar(&almacen, "CLAVE_AGENTES"), 1, "ronda {ronda}");
        let clave = agentes::leer_clave(almacen.conexion()).unwrap().unwrap();
        assert!(
            [(HASH, PREFIJO), (HASH_OTRO, PREFIJO_OTRO)]
                .contains(&(clave.clave_hash.as_str(), clave.clave_prefijo.as_str())),
            "ronda {ronda}: huella y prefijo de llamadas distintas"
        );
    }
}

#[test]
fn el_debug_de_la_clave_leida_no_lleva_la_huella() {
    let almacen = almacen();
    agentes::fijar_clave(almacen.conexion(), HASH, PREFIJO, AHORA).unwrap();
    let clave = agentes::leer_clave(almacen.conexion()).unwrap();
    let texto = format!("{clave:?}");
    assert!(!texto.contains(HASH), "{texto}");
    assert!(texto.contains(PREFIJO), "{texto}");
}

// ================================================================ modos y destinos

#[test]
fn un_modo_guarda_sus_destinos_de_las_cuatro_clases_en_orden() {
    let almacen = almacen();
    let grupo = almacen.crear_grupo("produccion").unwrap();
    let web = crear_host_con(&almacen, "web-01", Some(grupo), &["prod"]);
    let id = dar(
        &almacen,
        ModoAgente::ConAprobacion,
        &[
            DestinoModo::Etiqueta("  Prod ".to_string()),
            DestinoModo::Host(web),
            DestinoModo::Todos,
            DestinoModo::Grupo(grupo),
        ],
        8 * 60,
    );
    let leido = modo(&almacen, id);
    assert_eq!(
        leido,
        ModoDado {
            id,
            modo: ModoAgente::ConAprobacion,
            creado_en: AHORA.to_string(),
            caduca_en: OCHO_HORAS_DESPUES.to_string(),
            renovado_en: None,
            quitado_en: None,
            quitado_por: None,
            destinos: vec![
                DestinoModo::Etiqueta("prod".to_string()),
                DestinoModo::Host(web),
                DestinoModo::Todos,
                DestinoModo::Grupo(grupo),
            ],
        }
    );
    assert!(leido.vigente(AHORA));
    assert!(!leido.esta_quitado());
    // En la base, una fila por destino con un solo campo rellenado y la
    // etiqueta ya normalizada.
    let filas: Vec<FilaDestino> = almacen
        .conexion()
        .prepare(
            "SELECT host_id, grupo_id, etiqueta, todos FROM MODO_DESTINOS WHERE modo_id = ?1 \
             ORDER BY id",
        )
        .unwrap()
        .query_map([id], |fila| {
            Ok((fila.get(0)?, fila.get(1)?, fila.get(2)?, fila.get(3)?))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(
        filas,
        vec![
            (None, None, Some("prod".to_string()), 0),
            (Some(web), None, None, 0),
            (None, None, None, 1),
            (None, Some(grupo), None, 0),
        ]
    );
    // Las tres lecturas dicen lo mismo.
    assert_eq!(
        agentes::listar_modos(almacen.conexion(), false).unwrap(),
        vec![leido.clone()]
    );
    assert_eq!(
        agentes::modos_vigentes(almacen.conexion(), AHORA).unwrap(),
        vec![leido]
    );
}

#[test]
fn los_destinos_repetidos_se_quitan_y_las_etiquetas_se_comparan_normalizadas() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    let grupo = almacen.crear_grupo("produccion").unwrap();
    let id = dar(
        &almacen,
        ModoAgente::Mirar,
        &[
            DestinoModo::Host(web),
            DestinoModo::Etiqueta("Prod".to_string()),
            DestinoModo::Host(web),
            DestinoModo::Grupo(grupo),
            DestinoModo::Etiqueta("prod".to_string()),
            DestinoModo::Etiqueta(" PROD\t".to_string()),
            DestinoModo::Todos,
            DestinoModo::Grupo(grupo),
            DestinoModo::Todos,
        ],
        60,
    );
    assert_eq!(
        modo(&almacen, id).destinos,
        vec![
            DestinoModo::Host(web),
            DestinoModo::Etiqueta("prod".to_string()),
            DestinoModo::Grupo(grupo),
            DestinoModo::Todos,
        ]
    );
    assert_eq!(contar(&almacen, "MODO_DESTINOS"), 4);
}

/// Un modo con un destino que no vale no se guarda, ni a medias: ni el modo ni
/// sus destinos buenos.
#[test]
fn un_destino_que_no_vale_no_guarda_nada() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    let grupo = almacen.crear_grupo("produccion").unwrap();
    let rdp = crear_host_de_tipo(&almacen, "win-01", TipoHost::Rdp, None);
    let vnc = crear_host_de_tipo(&almacen, "vnc-01", TipoHost::Vnc, None);
    let voxl = crear_host_de_tipo(&almacen, "voxl-01", TipoHost::Voxl, Some(web));
    let enorme = "x".repeat(ETIQUETA_MAX_CARACTERES + 1);
    let casos: Vec<(ModoAgente, Vec<DestinoModo>, &str)> = vec![
        (ModoAgente::Mirar, vec![], "al menos un destino"),
        (ModoAgente::Libre, vec![], "al menos un destino"),
        (ModoAgente::Mirar, vec![DestinoModo::Host(rdp)], "ssh"),
        (ModoAgente::Mirar, vec![DestinoModo::Host(vnc)], "ssh"),
        (
            ModoAgente::ConAprobacion,
            vec![DestinoModo::Host(voxl)],
            "ssh",
        ),
        (
            ModoAgente::Libre,
            vec![DestinoModo::Host(web), DestinoModo::Host(rdp)],
            "ssh",
        ),
        (
            ModoAgente::Mirar,
            vec![DestinoModo::Host(web), DestinoModo::Host(9_999)],
            "ya no existe",
        ),
        (
            ModoAgente::Mirar,
            vec![DestinoModo::Grupo(grupo), DestinoModo::Grupo(9_999)],
            "ese grupo ya no existe",
        ),
        (
            ModoAgente::Mirar,
            vec![DestinoModo::Etiqueta(ETIQUETA_SIN_AGENTES.to_string())],
            "saca a los hosts",
        ),
        (
            ModoAgente::Libre,
            vec![
                DestinoModo::Host(web),
                DestinoModo::Etiqueta(" SIN-Agentes\t".to_string()),
            ],
            "saca a los hosts",
        ),
        (
            ModoAgente::Mirar,
            vec![DestinoModo::Etiqueta(enorme)],
            "255",
        ),
        (
            ModoAgente::Mirar,
            vec![DestinoModo::Etiqueta("   ".to_string())],
            "vacía",
        ),
        (ModoAgente::Libre, vec![DestinoModo::Todos], "vía libre"),
        (
            ModoAgente::Libre,
            vec![DestinoModo::Host(web), DestinoModo::Todos],
            "vía libre",
        ),
    ];
    for (modo, destinos, esperado) in casos {
        let minutos = if modo == ModoAgente::Libre { 60 } else { 480 };
        let error = agentes::dar_modo(almacen.conexion(), modo, &destinos, minutos, AHORA)
            .expect_err(&format!("{modo:?} {destinos:?}"));
        assert!(
            format!("{error:#}").contains(esperado),
            "{modo:?} {destinos:?}: {error:#}"
        );
    }
    assert_eq!(contar(&almacen, "MODOS_AGENTES"), 0);
    assert_eq!(contar(&almacen, "MODO_DESTINOS"), 0);
}

#[test]
fn una_etiqueta_de_destino_admite_255_caracteres_no_bytes() {
    let almacen = almacen();
    for (etiqueta, vale) in [
        ("x".repeat(ETIQUETA_MAX_CARACTERES), true),
        ("ñ".repeat(ETIQUETA_MAX_CARACTERES), true),
        ("ñ".repeat(ETIQUETA_MAX_CARACTERES + 1), false),
        // Se cuenta después de recortar.
        (format!("  {}  ", "x".repeat(ETIQUETA_MAX_CARACTERES)), true),
    ] {
        let resultado = agentes::dar_modo(
            almacen.conexion(),
            ModoAgente::Mirar,
            &[DestinoModo::Etiqueta(etiqueta.clone())],
            60,
            AHORA,
        );
        assert_eq!(resultado.is_ok(), vale, "{} caracteres", etiqueta.len());
        if let Ok(id) = resultado {
            assert_eq!(
                modo(&almacen, id).destinos,
                vec![DestinoModo::Etiqueta(etiqueta.trim().to_string())]
            );
        }
    }
}

/// Una etiqueta de destino va por su nombre: no tiene que existir todavía (los
/// hosts que la lleven después entran), y un texto de ataque es solo texto.
#[test]
fn una_etiqueta_sin_hosts_vale_y_un_texto_de_ataque_es_solo_texto() {
    let almacen = almacen();
    let ataque = "x'); DROP TABLE HOSTS; --";
    let id = dar(
        &almacen,
        ModoAgente::Mirar,
        &[
            DestinoModo::Etiqueta("nadie-la-lleva".to_string()),
            DestinoModo::Etiqueta(ataque.to_string()),
        ],
        60,
    );
    assert_eq!(
        modo(&almacen, id).destinos,
        vec![
            DestinoModo::Etiqueta("nadie-la-lleva".to_string()),
            DestinoModo::Etiqueta(ataque.to_lowercase()),
        ]
    );
    assert!(existe_tabla(&almacen, "HOSTS"));
    assert_eq!(contar(&almacen, "ETIQUETAS"), 0, "no crea etiquetas");
}

/// «Todos los hosts» vale para *mirar* y *con aprobación*, nunca para la vía
/// libre, que sí admite hosts, grupos y etiquetas.
#[test]
fn todos_vale_para_mirar_y_con_aprobacion_pero_no_para_libre() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    let grupo = almacen.crear_grupo("produccion").unwrap();
    for modo_dado in [ModoAgente::Mirar, ModoAgente::ConAprobacion] {
        let id = dar(&almacen, modo_dado, &[DestinoModo::Todos], 60);
        assert_eq!(modo(&almacen, id).destinos, vec![DestinoModo::Todos]);
    }
    let libre = dar(
        &almacen,
        ModoAgente::Libre,
        &[
            DestinoModo::Host(web),
            DestinoModo::Grupo(grupo),
            DestinoModo::Etiqueta("prod".to_string()),
        ],
        60,
    );
    assert_eq!(modo(&almacen, libre).modo, ModoAgente::Libre);
    assert_eq!(modo(&almacen, libre).destinos.len(), 3);
    assert!(agentes::dar_modo(
        almacen.conexion(),
        ModoAgente::Libre,
        &[DestinoModo::Todos],
        60,
        AHORA
    )
    .is_err());
}

/// Los índices únicos parciales impiden repetir un destino en el mismo modo
/// aunque se escriba a mano; el mismo destino en otro modo sí vale.
#[test]
fn los_indices_unicos_impiden_repetir_un_destino_en_el_mismo_modo() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    let grupo = almacen.crear_grupo("produccion").unwrap();
    let uno = dar(
        &almacen,
        ModoAgente::Mirar,
        &[
            DestinoModo::Host(web),
            DestinoModo::Grupo(grupo),
            DestinoModo::Etiqueta("prod".to_string()),
            DestinoModo::Todos,
        ],
        60,
    );
    for (columnas, valores) in [
        ("host_id, todos", format!("{web}, 0")),
        ("grupo_id, todos", format!("{grupo}, 0")),
        ("etiqueta, todos", "'prod', 0".to_string()),
        ("todos", "1".to_string()),
    ] {
        let repetido = almacen.conexion().execute(
            &format!("INSERT INTO MODO_DESTINOS (modo_id, {columnas}) VALUES ({uno}, {valores})"),
            [],
        );
        assert!(repetido.is_err(), "{columnas} repetido en el mismo modo");
    }
    let otro = dar(
        &almacen,
        ModoAgente::ConAprobacion,
        &[
            DestinoModo::Host(web),
            DestinoModo::Grupo(grupo),
            DestinoModo::Etiqueta("prod".to_string()),
            DestinoModo::Todos,
        ],
        60,
    );
    assert_eq!(modo(&almacen, otro).destinos.len(), 4);
    // Los campos vacíos no chocan entre sí: dos destinos de clases distintas
    // dejan muchos NULL en las mismas columnas.
    assert_eq!(contar(&almacen, "MODO_DESTINOS"), 8);
}

#[test]
fn dar_un_modo_con_un_reloj_roto_o_al_final_del_calendario_no_guarda_nada() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    for reloj in ["", "ahora", "2026-12-05", "2026-13-45T00:00:00+01:00"] {
        assert!(
            agentes::dar_modo(
                almacen.conexion(),
                ModoAgente::Mirar,
                &[DestinoModo::Host(web)],
                60,
                reloj
            )
            .is_err(),
            "{reloj:?}"
        );
    }
    // Una caducidad más allá del año 9999 no se podría leer: es un error al
    // darlo, no un modo que nace ilegible.
    let error = agentes::dar_modo(
        almacen.conexion(),
        ModoAgente::Mirar,
        &[DestinoModo::Host(web)],
        60,
        "9999-12-31T23:30:00+00:00",
    )
    .unwrap_err();
    assert!(format!("{error:#}").contains("fuera de rango"), "{error:#}");
    assert_eq!(contar(&almacen, "MODOS_AGENTES"), 0);
    assert_eq!(contar(&almacen, "MODO_DESTINOS"), 0);
    // Hasta donde se sabe leer, sí.
    let id = agentes::dar_modo(
        almacen.conexion(),
        ModoAgente::Libre,
        &[DestinoModo::Host(web)],
        15,
        "9999-12-31T23:30:00+00:00",
    )
    .unwrap();
    assert_eq!(modo(&almacen, id).caduca_en, "9999-12-31T23:45:00+00:00");
}

/// Dar un modo a un host mientras otra conexión lo borra: o el modo no se da
/// («ya no existe») o se da y su destino cae con el host. Nunca queda un
/// destino que apunte a un host que no existe.
#[test]
fn dar_un_modo_y_borrar_su_host_a_la_vez_no_deja_destinos_colgando() {
    let (_directorio, ruta, almacen) = base_en_fichero();
    for ronda in 0..20 {
        let host = crear_host(&almacen, &format!("demo-{ronda}"));
        let (para_dar, para_borrar) = (otra_conexion(&ruta), otra_conexion(&ruta));
        let barrera = Arc::new(Barrier::new(2));
        let dador = {
            let barrera = Arc::clone(&barrera);
            std::thread::spawn(move || {
                barrera.wait();
                agentes::dar_modo(
                    para_dar.conexion(),
                    ModoAgente::Mirar,
                    &[DestinoModo::Host(host)],
                    60,
                    AHORA,
                )
            })
        };
        let borrador = {
            let barrera = Arc::clone(&barrera);
            std::thread::spawn(move || {
                barrera.wait();
                para_borrar.borrar_host(host).unwrap();
            })
        };
        let dado = dador.join().unwrap();
        borrador.join().unwrap();
        match dado {
            Ok(id) => assert!(
                modo(&almacen, id).destinos.is_empty(),
                "ronda {ronda}: el destino cae con el host"
            ),
            Err(error) => assert!(
                format!("{error:#}").contains("ya no existe"),
                "ronda {ronda}: {error:#}"
            ),
        }
        let colgando: i64 = almacen
            .conexion()
            .query_row(
                "SELECT COUNT(*) FROM MODO_DESTINOS WHERE host_id IS NOT NULL \
                 AND host_id NOT IN (SELECT id FROM HOSTS)",
                [],
                |fila| fila.get(0),
            )
            .unwrap();
        assert_eq!(colgando, 0, "ronda {ronda}");
    }
}

// ================================================================== duraciones

#[test]
fn mirar_y_con_aprobacion_duran_horas_enteras_de_1_a_168() {
    assert_eq!((MODO_MIN_HORAS, MODO_MAX_HORAS), (1, 168));
    for modo_dado in [ModoAgente::Mirar, ModoAgente::ConAprobacion] {
        for horas in MODO_MIN_HORAS..=MODO_MAX_HORAS {
            agentes::validar_duracion(modo_dado, horas * 60)
                .unwrap_or_else(|error| panic!("{modo_dado:?} {horas} h: {error:#}"));
        }
        for mala in [
            0,
            1,
            15,
            30,
            59,
            61,
            90,
            240 + 15,
            10_079,
            10_081,
            10_140,
            u32::MAX,
        ] {
            let error = agentes::validar_duracion(modo_dado, mala)
                .expect_err(&format!("{modo_dado:?} {mala}"));
            let texto = format!("{error:#}");
            assert!(
                texto.contains(modo_dado.para_persona()) && texto.contains("168"),
                "{texto}"
            );
        }
    }
}

#[test]
fn la_via_libre_dura_15_60_o_240_minutos() {
    assert_eq!(DURACIONES_LIBRE_MIN, [15, 60, 240]);
    for buena in DURACIONES_LIBRE_MIN {
        agentes::validar_duracion(ModoAgente::Libre, buena).unwrap();
    }
    for mala in [
        0, 1, 14, 16, 30, 45, 59, 61, 120, 180, 239, 241, 480, 1_440, 10_080,
    ] {
        let error =
            agentes::validar_duracion(ModoAgente::Libre, mala).expect_err(&mala.to_string());
        assert!(
            format!("{error:#}").contains("15 minutos, 1 hora o 4 horas"),
            "{error:#}"
        );
    }
}

/// La caducidad es `ahora` más la duración elegida, con el desfase de `ahora`:
/// 1 h, 8 h, 24 h y 7 días para *mirar* y *con aprobación*; 15 min, 1 h y 4 h
/// para la vía libre.
#[test]
fn la_caducidad_es_ahora_mas_la_duracion_elegida() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    for (modo_dado, minutos, caduca) in [
        (ModoAgente::Mirar, 60, "2026-12-05T11:00:00+01:00"),
        (ModoAgente::Mirar, 8 * 60, OCHO_HORAS_DESPUES),
        (
            ModoAgente::ConAprobacion,
            24 * 60,
            "2026-12-06T10:00:00+01:00",
        ),
        (
            ModoAgente::ConAprobacion,
            7 * 24 * 60,
            "2026-12-12T10:00:00+01:00",
        ),
        (ModoAgente::Libre, 15, "2026-12-05T10:15:00+01:00"),
        (ModoAgente::Libre, 60, "2026-12-05T11:00:00+01:00"),
        (ModoAgente::Libre, 240, "2026-12-05T14:00:00+01:00"),
    ] {
        let id = dar(&almacen, modo_dado, &[DestinoModo::Host(web)], minutos);
        let leido = modo(&almacen, id);
        assert_eq!(leido.caduca_en, caduca, "{modo_dado:?} {minutos}");
        assert_eq!(leido.creado_en, AHORA);
        // Vale hasta el instante de la caducidad, que ya no autoriza.
        let antes = chrono::DateTime::parse_from_rfc3339(caduca).unwrap()
            - chrono::TimeDelta::try_seconds(1).unwrap();
        assert!(
            leido.vigente(&antes.to_rfc3339()),
            "{modo_dado:?} {minutos}"
        );
        assert!(!leido.vigente(caduca), "{modo_dado:?} {minutos}");
    }
}

/// Nada se renueva solo: leer un modo, muchas veces y con su caducidad ya
/// pasada, no cambia su fila. Un caducado deja de ser vigente, pero se sigue
/// listando (se puede renovar o quitar).
#[test]
fn nada_se_renueva_solo() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    let id = dar(
        &almacen,
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(web)],
        60,
    );
    let antes = fila_cruda(&almacen, id);
    for ahora in [
        AHORA,
        "2026-12-05T10:59:59+01:00",
        "2026-12-05T11:00:00+01:00",
        "2026-12-06T10:00:00+01:00",
    ] {
        agentes::modos_vigentes(almacen.conexion(), ahora).unwrap();
        agentes::listar_modos(almacen.conexion(), true).unwrap();
        agentes::obtener_modo(almacen.conexion(), id).unwrap();
    }
    assert_eq!(fila_cruda(&almacen, id), antes, "leer no toca la fila");
    assert_eq!(vigentes(&almacen, "2026-12-05T10:59:59+01:00"), vec![id]);
    assert!(vigentes(&almacen, "2026-12-05T11:00:00+01:00").is_empty());
    assert!(vigentes(&almacen, "2026-12-06T10:00:00+01:00").is_empty());
    assert_eq!(listados(&almacen, false), vec![id], "un caducado se lista");
    let caducado = modo(&almacen, id);
    assert_eq!(caducado.renovado_en, None);
    assert!(!caducado.esta_quitado());
}

/// Las fechas se comparan como instantes, no como cadenas: en el cambio de hora
/// de octubre, «01:40+01:00» es posterior a «02:30+02:00».
#[test]
fn la_caducidad_se_compara_como_instante_tambien_al_cambiar_la_hora() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    let id = agentes::dar_modo(
        almacen.conexion(),
        ModoAgente::Mirar,
        &[DestinoModo::Host(web)],
        60,
        "2026-10-25T01:30:00+02:00",
    )
    .unwrap();
    assert_eq!(modo(&almacen, id).caduca_en, "2026-10-25T02:30:00+02:00");
    // 01:20+01:00 son las 00:20 UTC: aún vale.
    assert_eq!(vigentes(&almacen, "2026-10-25T01:20:00+01:00"), vec![id]);
    // 01:40+01:00 son las 00:40 UTC: ya no, aunque como texto sea «menor».
    assert!(vigentes(&almacen, "2026-10-25T01:40:00+01:00").is_empty());
    assert_eq!(
        agentes::cortar_modos(almacen.conexion(), "2026-10-25T01:40:00+01:00").unwrap(),
        CorteModos::default(),
        "el corte tampoco lo ve vigente"
    );
}

// ==================================================================== renovar

/// Renovar cuenta desde ahora con la duración elegida, no desde la caducidad
/// anterior: puede alargar o acortar. `creado_en` no cambia.
#[test]
fn renovar_cuenta_desde_ahora_con_la_duracion_elegida() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    let conexion = almacen.conexion();
    let id = dar(
        &almacen,
        ModoAgente::Mirar,
        &[DestinoModo::Host(web)],
        8 * 60,
    );

    // A las 11:00, por 1 h: caduca a las 12:00 (antes caducaba a las 18:00).
    let once = "2026-12-05T11:00:00+01:00";
    assert!(agentes::renovar_modo(conexion, id, 60, once).unwrap());
    let leido = modo(&almacen, id);
    assert_eq!(leido.caduca_en, "2026-12-05T12:00:00+01:00");
    assert_eq!(leido.renovado_en.as_deref(), Some(once));
    assert_eq!(leido.creado_en, AHORA);
    assert_eq!(leido.destinos, vec![DestinoModo::Host(web)]);

    // A las 11:30, por 24 h, con el reloj en UTC.
    assert!(agentes::renovar_modo(conexion, id, 24 * 60, "2026-12-05T10:30:00Z").unwrap());
    let leido = modo(&almacen, id);
    assert_eq!(leido.caduca_en, "2026-12-06T10:30:00+00:00");
    assert_eq!(
        leido.renovado_en.as_deref(),
        Some("2026-12-05T10:30:00+00:00")
    );

    // La vía libre, con sus duraciones.
    let libre = dar(&almacen, ModoAgente::Libre, &[DestinoModo::Host(web)], 15);
    assert!(agentes::renovar_modo(conexion, libre, 240, "2026-12-05T10:10:00+01:00").unwrap());
    assert_eq!(modo(&almacen, libre).caduca_en, "2026-12-05T14:10:00+01:00");
}

#[test]
fn renovar_un_caducado_lo_deja_vigente_desde_ahora() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    let id = dar(
        &almacen,
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(web)],
        60,
    );
    let mas_tarde = "2026-12-05T15:00:00+01:00";
    assert!(vigentes(&almacen, mas_tarde).is_empty());
    assert!(agentes::renovar_modo(almacen.conexion(), id, 8 * 60, mas_tarde).unwrap());
    assert_eq!(modo(&almacen, id).caduca_en, "2026-12-05T23:00:00+01:00");
    assert_eq!(vigentes(&almacen, mas_tarde), vec![id]);
}

/// Regresión: una vía libre caducada no se renueva (se abre otra, preparada y
/// con `Ctrl+K`, informe §7.12). Lo decide el almacén, con el `ahora` de su
/// transacción, no solo la vista: da `false`, como un quitado, y la fila no
/// cambia. Hasta el último segundo sí se renueva.
#[test]
fn una_via_libre_caducada_no_se_renueva() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    let conexion = almacen.conexion();
    let libre = dar(&almacen, ModoAgente::Libre, &[DestinoModo::Host(web)], 15);
    let antes = fila_cruda(&almacen, libre);
    for tarde in [
        // El instante exacto de la caducidad ya no es vigente.
        "2026-12-05T10:15:00+01:00",
        "2026-12-05T09:15:00Z",
        "2026-12-06T10:00:00+01:00",
    ] {
        assert!(
            !agentes::renovar_modo(conexion, libre, 60, tarde).unwrap(),
            "{tarde}"
        );
        assert_eq!(fila_cruda(&almacen, libre), antes, "{tarde}");
        assert!(vigentes(&almacen, tarde).is_empty(), "{tarde}");
    }
    let justo = "2026-12-05T10:14:59+01:00";
    assert!(agentes::renovar_modo(conexion, libre, 60, justo).unwrap());
    assert_eq!(modo(&almacen, libre).caduca_en, "2026-12-05T11:14:59+01:00");

    // El envoltorio de `Almacen`, con el reloj real: una vía libre de hace años
    // tampoco se renueva.
    let antigua = agentes::dar_modo(
        conexion,
        ModoAgente::Libre,
        &[DestinoModo::Host(web)],
        15,
        "2020-01-01T10:00:00+01:00",
    )
    .unwrap();
    let antes = fila_cruda(&almacen, antigua);
    assert!(!almacen.renovar_modo_agentes(antigua, 15).unwrap());
    assert_eq!(fila_cruda(&almacen, antigua), antes);
}

/// La duración de una renovación se valida con el modo de la fila: a la vía
/// libre no se le dan 8 h ni a *mirar* 15 min. Si no vale, la fila no cambia.
#[test]
fn la_duracion_de_una_renovacion_se_valida_con_el_modo_de_la_fila() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    let mirar = dar(&almacen, ModoAgente::Mirar, &[DestinoModo::Host(web)], 60);
    let libre = dar(&almacen, ModoAgente::Libre, &[DestinoModo::Host(web)], 60);
    for (id, minutos) in [
        (libre, 8 * 60),
        (libre, 0),
        (libre, 30),
        (mirar, 15),
        (mirar, 90),
        (mirar, 10_140),
    ] {
        let antes = fila_cruda(&almacen, id);
        assert!(
            agentes::renovar_modo(almacen.conexion(), id, minutos, AHORA).is_err(),
            "{id} {minutos}"
        );
        assert_eq!(fila_cruda(&almacen, id), antes, "{id} {minutos}");
    }
}

/// Un modo quitado no se renueva (no vuelve: se da otro); uno que no existe o
/// cuya fila no se entiende, tampoco. Ninguno cambia.
#[test]
fn un_modo_quitado_inexistente_o_ilegible_no_se_renueva() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    let conexion = almacen.conexion();
    let por_usuario = dar(&almacen, ModoAgente::Mirar, &[DestinoModo::Host(web)], 60);
    let por_corte = dar(&almacen, ModoAgente::Libre, &[DestinoModo::Host(web)], 60);
    agentes::quitar_modo(conexion, por_usuario, QUITADO_POR_USUARIO, AHORA).unwrap();
    agentes::cortar_modos(conexion, AHORA).unwrap();
    let ilegibles = [
        modo_con(&almacen, &[("modo", "'shell'")]),
        modo_con(&almacen, &[("caduca_en", "'mañana'")]),
        modo_con(&almacen, &[("creado_en", "''")]),
        modo_con(&almacen, &[("quitado_por", "'usuario'")]),
        modo_con(&almacen, &[("quitado_en", "''")]),
        modo_con(&almacen, &[("caduca_en", "x'00ff'")]),
    ];
    for id in [por_usuario, por_corte]
        .into_iter()
        .chain(ilegibles)
        .chain([9_999])
    {
        let antes = (id != 9_999).then(|| fila_cruda(&almacen, id));
        assert!(
            !agentes::renovar_modo(conexion, id, 60, "2026-12-05T11:00:00+01:00").unwrap(),
            "{id}"
        );
        if let Some(antes) = antes {
            assert_eq!(fila_cruda(&almacen, id), antes, "{id}");
        }
    }
    assert!(vigentes(&almacen, "2026-12-05T11:00:00+01:00").is_empty());
}

#[test]
fn renovar_con_un_reloj_roto_es_un_error_y_no_toca_nada() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    let id = dar(&almacen, ModoAgente::Mirar, &[DestinoModo::Host(web)], 60);
    let antes = fila_cruda(&almacen, id);
    for reloj in ["", "luego", "2026-12-05", "9999-12-31T23:30:00+00:00"] {
        assert!(
            agentes::renovar_modo(almacen.conexion(), id, 60, reloj).is_err(),
            "{reloj:?}"
        );
    }
    assert_eq!(fila_cruda(&almacen, id), antes);
}

/// Renovar en una ventana y quitar en otra, a la vez: quitar gana siempre al
/// final (no vuelve), y la renovación queda anotada si y solo si se hizo.
#[test]
fn renovar_y_quitar_a_la_vez_no_deja_estados_imposibles() {
    let (_directorio, ruta, almacen) = base_en_fichero();
    let web = crear_host(&almacen, "web-01");
    for ronda in 0..20 {
        let id = dar(
            &almacen,
            ModoAgente::ConAprobacion,
            &[DestinoModo::Host(web)],
            60,
        );
        let (para_renovar, para_quitar) = (otra_conexion(&ruta), otra_conexion(&ruta));
        let barrera = Arc::new(Barrier::new(2));
        let renovador = {
            let barrera = Arc::clone(&barrera);
            std::thread::spawn(move || {
                barrera.wait();
                agentes::renovar_modo(para_renovar.conexion(), id, 8 * 60, AHORA).unwrap()
            })
        };
        let quitador = {
            let barrera = Arc::clone(&barrera);
            std::thread::spawn(move || {
                barrera.wait();
                agentes::quitar_modo(
                    para_quitar.conexion(),
                    id,
                    QUITADO_POR_USUARIO,
                    "2026-12-05T10:00:01+01:00",
                )
                .unwrap()
            })
        };
        let (renovado, quitado) = (renovador.join().unwrap(), quitador.join().unwrap());
        assert!(quitado, "ronda {ronda}: quitar siempre gana al final");
        let leido = modo(&almacen, id);
        assert!(leido.esta_quitado(), "ronda {ronda}: un quitado no vuelve");
        assert_eq!(leido.quitado_por.as_deref(), Some(QUITADO_POR_USUARIO));
        assert_eq!(
            leido.renovado_en.is_some(),
            renovado,
            "ronda {ronda}: la renovación se anota si y solo si se hizo"
        );
        assert!(!leido.vigente(AHORA), "ronda {ronda}");
        assert!(!agentes::renovar_modo(almacen.conexion(), id, 60, AHORA).unwrap());
    }
}

// ===================================================================== quitar

/// Quitar es final: el modo deja de autorizar, se lista solo con los quitados,
/// conserva sus destinos (los modos y sus destinos no se borran) y la fecha
/// de la primera vez.
#[test]
fn quitar_un_modo_es_final_y_conserva_la_primera_vez() {
    let almacen = almacen();
    let conexion = almacen.conexion();
    let web = crear_host(&almacen, "web-01");
    let id = dar(
        &almacen,
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(web), DestinoModo::Todos],
        8 * 60,
    );
    let otro = dar(&almacen, ModoAgente::Mirar, &[DestinoModo::Host(web)], 60);
    let media = "2026-12-05T10:30:00+01:00";
    assert!(agentes::quitar_modo(conexion, id, QUITADO_POR_USUARIO, media).unwrap());
    let quitado = modo(&almacen, id);
    assert!(quitado.esta_quitado());
    assert_eq!(quitado.quitado_en.as_deref(), Some(media));
    assert_eq!(quitado.quitado_por.as_deref(), Some(QUITADO_POR_USUARIO));
    assert_eq!(
        quitado.caduca_en, OCHO_HORAS_DESPUES,
        "la caducidad no cambia"
    );
    assert_eq!(
        quitado.destinos,
        vec![DestinoModo::Host(web), DestinoModo::Todos],
        "los destinos se conservan"
    );
    assert!(!quitado.vigente(media));
    assert_eq!(vigentes(&almacen, media), vec![otro]);
    assert_eq!(listados(&almacen, false), vec![otro]);
    assert_eq!(listados(&almacen, true), vec![id, otro]);

    // Otra vez no hace nada, ni por un corte: queda la primera.
    assert!(!agentes::quitar_modo(
        conexion,
        id,
        QUITADO_POR_USUARIO,
        "2026-12-05T12:00:00+01:00"
    )
    .unwrap());
    assert!(
        !agentes::quitar_modo(conexion, id, QUITADO_POR_CORTE, "2026-12-05T12:00:00+01:00")
            .unwrap()
    );
    assert_eq!(modo(&almacen, id), quitado);

    // No vuelve: renovarlo no hace nada; se da otro, con otro id.
    assert!(!agentes::renovar_modo(conexion, id, 60, media).unwrap());
    let nuevo = dar(
        &almacen,
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(web)],
        60,
    );
    assert!(nuevo > otro);
    assert!(modo(&almacen, id).esta_quitado());
}

#[test]
fn quitar_un_caducado_vale_y_uno_que_no_existe_no() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    let id = dar(&almacen, ModoAgente::Libre, &[DestinoModo::Host(web)], 15);
    let tarde = "2026-12-05T20:00:00+01:00";
    assert!(agentes::quitar_modo(almacen.conexion(), id, QUITADO_POR_USUARIO, tarde).unwrap());
    assert_eq!(modo(&almacen, id).quitado_en.as_deref(), Some(tarde));
    assert!(!agentes::quitar_modo(almacen.conexion(), 9_999, QUITADO_POR_USUARIO, tarde).unwrap());
}

/// Solo lo quitan el usuario o un corte; cualquier otro valor, o un reloj que no
/// se entiende, es un error y no cambia nada.
#[test]
fn quitar_solo_lo_hacen_el_usuario_o_un_corte() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    let id = dar(&almacen, ModoAgente::Mirar, &[DestinoModo::Host(web)], 60);
    let antes = fila_cruda(&almacen, id);
    for por in ["", "Usuario", "agente", "servidor", "corte "] {
        let error = agentes::quitar_modo(almacen.conexion(), id, por, AHORA).unwrap_err();
        assert!(
            format!("{error:#}").contains("usuario"),
            "{por:?}: {error:#}"
        );
    }
    for reloj in ["", "ya", "2026-12-05"] {
        assert!(agentes::quitar_modo(almacen.conexion(), id, QUITADO_POR_USUARIO, reloj).is_err());
    }
    assert_eq!(fila_cruda(&almacen, id), antes);
    // El corte también puede quitar uno suelto.
    assert!(agentes::quitar_modo(almacen.conexion(), id, QUITADO_POR_CORTE, AHORA).unwrap());
    assert_eq!(
        modo(&almacen, id).quitado_por.as_deref(),
        Some(QUITADO_POR_CORTE)
    );
}

// ===================================================================== cortar

/// El corte (`X` o `magi agentes cortar`) quita los vigentes con «corte», dice
/// cuántos eran vías libres y devuelve cuáles quitó, como estaban y con sus
/// destinos (para anotar un `modo_agentes_quitado` por cada uno). Los caducados
/// y los ya quitados no se tocan ni se devuelven.
#[test]
fn cortar_quita_los_vigentes_con_corte_y_cuenta_las_vias_libres() {
    let almacen = almacen();
    let conexion = almacen.conexion();
    let web = crear_host(&almacen, "web-01");
    let destino = [DestinoModo::Host(web)];
    let mirar = dar(&almacen, ModoAgente::Mirar, &destino, 8 * 60);
    let aprobacion = dar(
        &almacen,
        ModoAgente::ConAprobacion,
        &[DestinoModo::Todos],
        60,
    );
    let libre_1 = dar(&almacen, ModoAgente::Libre, &destino, 60);
    let libre_2 = dar(&almacen, ModoAgente::Libre, &destino, 240);
    let libre_caducado = dar(&almacen, ModoAgente::Libre, &destino, 15);
    let ya_quitado = dar(&almacen, ModoAgente::Mirar, &destino, 60);
    agentes::quitar_modo(conexion, ya_quitado, QUITADO_POR_USUARIO, AHORA).unwrap();
    let quitado_antes = modo(&almacen, ya_quitado);
    let caducado_antes = modo(&almacen, libre_caducado);
    let vigentes_antes: Vec<ModoDado> = [mirar, aprobacion, libre_1, libre_2]
        .into_iter()
        .map(|id| modo(&almacen, id))
        .collect();
    assert_eq!(
        vigentes_antes[1].destinos,
        vec![DestinoModo::Todos],
        "con sus destinos"
    );

    let corte = "2026-12-05T10:30:00+01:00";
    assert_eq!(
        agentes::cortar_modos(conexion, corte).unwrap(),
        CorteModos {
            modos: 4,
            libres: 2,
            quitados: vigentes_antes,
        }
    );
    for id in [mirar, aprobacion, libre_1, libre_2] {
        let cortado = modo(&almacen, id);
        assert_eq!(
            cortado.quitado_por.as_deref(),
            Some(QUITADO_POR_CORTE),
            "{id}"
        );
        assert_eq!(cortado.quitado_en.as_deref(), Some(corte), "{id}");
    }
    assert_eq!(
        modo(&almacen, libre_caducado),
        caducado_antes,
        "un caducado no se toca"
    );
    assert_eq!(
        modo(&almacen, ya_quitado),
        quitado_antes,
        "ni uno ya quitado"
    );
    assert!(vigentes(&almacen, corte).is_empty());
    assert_eq!(
        agentes::cortar_modos(conexion, corte).unwrap(),
        CorteModos::default(),
        "un segundo corte no encuentra nada"
    );
}

#[test]
fn cortar_sin_modos_no_quita_nada_y_un_reloj_roto_es_un_error() {
    let almacen = almacen();
    assert_eq!(
        agentes::cortar_modos(almacen.conexion(), AHORA).unwrap(),
        CorteModos::default()
    );
    let web = crear_host(&almacen, "web-01");
    let id = dar(&almacen, ModoAgente::Mirar, &[DestinoModo::Host(web)], 60);
    for reloj in ["", "ya", "2026-12-05"] {
        assert!(
            agentes::cortar_modos(almacen.conexion(), reloj).is_err(),
            "{reloj:?}"
        );
    }
    assert!(!modo(&almacen, id).esta_quitado());
    // En el instante exacto de su caducidad ya no es vigente: no se corta.
    assert_eq!(
        agentes::cortar_modos(almacen.conexion(), "2026-12-05T11:00:00+01:00").unwrap(),
        CorteModos::default()
    );
}

/// Las filas rotas no tiran el corte. Quitar siempre es del lado seguro: un
/// modo que no se entiende pero con una caducidad válida y futura se quita
/// (cuenta como modo, no como vía libre); una caducidad que no se entiende no
/// cuenta como vigente.
#[test]
fn el_corte_no_se_cae_por_filas_rotas() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    let libre = dar(&almacen, ModoAgente::Libre, &[DestinoModo::Host(web)], 60);
    let raro = modo_con(&almacen, &[("modo", "'shell'")]);
    let modo_en_blob = modo_con(&almacen, &[("modo", "x'00ff'")]);
    let sin_fecha = modo_con(&almacen, &[("caduca_en", "'mañana'")]);
    let fecha_en_blob = modo_con(&almacen, &[("caduca_en", "x'00ff'")]);
    let libre_antes = modo(&almacen, libre);

    // Las rotas se quitan y cuentan, pero no van en `quitados`: no se sabe qué
    // eran.
    assert_eq!(
        agentes::cortar_modos(almacen.conexion(), AHORA).unwrap(),
        CorteModos {
            modos: 3,
            libres: 1,
            quitados: vec![libre_antes],
        }
    );
    assert!(modo(&almacen, libre).esta_quitado());
    for id in [raro, modo_en_blob] {
        let quitado: Option<String> = almacen
            .conexion()
            .query_row(
                "SELECT quitado_por FROM MODOS_AGENTES WHERE id = ?1",
                [id],
                |fila| fila.get(0),
            )
            .unwrap();
        assert_eq!(quitado.as_deref(), Some(QUITADO_POR_CORTE), "{id}");
    }
    for id in [sin_fecha, fecha_en_blob] {
        assert_eq!(fila_cruda(&almacen, id)[4], None, "{id}: no se toca");
    }
}

// =================================================================== cascadas

/// Al borrar un host cae su destino (en cascada); el modo sigue con los demás
/// y, si se queda sin ninguno, sigue existiendo pero no cubre nada.
#[test]
fn al_borrar_un_host_su_destino_cae_y_el_modo_sigue_con_los_demas() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    let db = crear_host(&almacen, "db-01");
    let varios = dar(
        &almacen,
        ModoAgente::ConAprobacion,
        &[
            DestinoModo::Host(web),
            DestinoModo::Host(db),
            DestinoModo::Etiqueta("prod".to_string()),
        ],
        8 * 60,
    );
    let solo_web = dar(&almacen, ModoAgente::Libre, &[DestinoModo::Host(web)], 60);

    almacen.borrar_host(web).unwrap();
    assert_eq!(
        modo(&almacen, varios).destinos,
        vec![
            DestinoModo::Host(db),
            DestinoModo::Etiqueta("prod".to_string())
        ]
    );
    let sin_destinos = modo(&almacen, solo_web);
    assert!(sin_destinos.destinos.is_empty(), "no cubre nada");
    assert!(!sin_destinos.esta_quitado(), "pero sigue existiendo");
    assert_eq!(vigentes(&almacen, AHORA), vec![varios, solo_web]);
    assert_eq!(
        contar(&almacen, "MODOS_AGENTES"),
        2,
        "los modos no se borran"
    );

    almacen.borrar_host(db).unwrap();
    assert_eq!(
        modo(&almacen, varios).destinos,
        vec![DestinoModo::Etiqueta("prod".to_string())]
    );
    assert_eq!(contar(&almacen, "MODO_DESTINOS"), 1);
}

/// Al borrar un grupo cae su destino; sus hosts pasan a «sin grupo» y no
/// pierden los destinos que los nombran a ellos.
#[test]
fn al_borrar_un_grupo_su_destino_cae_y_sus_hosts_conservan_los_suyos() {
    let almacen = almacen();
    let grupo = almacen.crear_grupo("produccion").unwrap();
    let otro_grupo = almacen.crear_grupo("pruebas").unwrap();
    let web = crear_host_con(&almacen, "web-01", Some(grupo), &[]);
    let por_grupo = dar(
        &almacen,
        ModoAgente::Mirar,
        &[DestinoModo::Grupo(grupo), DestinoModo::Grupo(otro_grupo)],
        60,
    );
    let por_host = dar(
        &almacen,
        ModoAgente::ConAprobacion,
        &[DestinoModo::Host(web)],
        60,
    );

    almacen.borrar_grupo(grupo).unwrap();
    assert_eq!(
        modo(&almacen, por_grupo).destinos,
        vec![DestinoModo::Grupo(otro_grupo)]
    );
    assert_eq!(
        modo(&almacen, por_host).destinos,
        vec![DestinoModo::Host(web)]
    );
    assert_eq!(almacen.obtener_host(web).unwrap().grupo_id, None);

    almacen.borrar_grupo(otro_grupo).unwrap();
    assert!(modo(&almacen, por_grupo).destinos.is_empty());
}

/// Una etiqueta de destino va por su nombre: sobrevive a quedarse sin hosts y a
/// que la etiqueta desaparezca del inventario.
#[test]
fn una_etiqueta_de_destino_sobrevive_a_quedarse_sin_hosts() {
    let almacen = almacen();
    let web = crear_host_con(&almacen, "web-01", None, &["produccion"]);
    let id = dar(
        &almacen,
        ModoAgente::Mirar,
        &[DestinoModo::Etiqueta("produccion".to_string())],
        60,
    );
    almacen.borrar_host(web).unwrap();
    let existe_etiqueta: i64 = almacen
        .conexion()
        .query_row(
            "SELECT COUNT(*) FROM ETIQUETAS WHERE nombre = 'produccion'",
            [],
            |fila| fila.get(0),
        )
        .unwrap();
    assert_eq!(existe_etiqueta, 0, "el inventario ya no la tiene");
    assert_eq!(
        modo(&almacen, id).destinos,
        vec![DestinoModo::Etiqueta("produccion".to_string())]
    );
}

// ========================================================== lectura tolerante

/// Un modo que no se entiende se salta: no se lista, no se obtiene y nunca es
/// vigente, aunque tenga «todos» o un host por destino y una caducidad futura.
/// También uno cuyas fechas de creación o renovación no son fechas, o cuya
/// caducidad pasa de lo que dura su modo contado desde la última de las dos
/// (168 h *mirar* y *con aprobación*, 4 h la vía libre, con un minuto de
/// margen): sería un modo sin fin. Las filas buenas siguen.
#[test]
fn los_modos_ilegibles_se_saltan_y_nunca_conceden_nada() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    let bueno = dar(
        &almacen,
        ModoAgente::Mirar,
        &[DestinoModo::Host(web)],
        8 * 60,
    );
    let quitado_bueno = dar(&almacen, ModoAgente::Mirar, &[DestinoModo::Host(web)], 60);
    agentes::quitar_modo(almacen.conexion(), quitado_bueno, QUITADO_POR_CORTE, AHORA).unwrap();
    let quitado_en = format!("'{AHORA}'");
    let rotos: Vec<(&str, Cambios<'_>)> = vec![
        ("modo vacío", vec![("modo", "''")]),
        ("modo en mayúsculas", vec![("modo", "'Mirar'")]),
        ("modo de la Fase 18", vec![("modo", "'shell'")]),
        ("modo con espacio", vec![("modo", "'libre '")]),
        (
            "con aprobación escrito para la persona",
            vec![("modo", "'con aprobación'")],
        ),
        (
            "creado_en vacía",
            vec![("modo", "'libre'"), ("creado_en", "''")],
        ),
        ("caduca_en vacía", vec![("caduca_en", "''")]),
        (
            "caduca_en que no es fecha",
            vec![("modo", "'libre'"), ("caduca_en", "'mañana'")],
        ),
        (
            "caduca_en sin desfase",
            vec![("caduca_en", "'2026-12-05T18:00:00'")],
        ),
        ("renovado_en vacía", vec![("renovado_en", "' '")]),
        (
            "quitado_en vacía",
            vec![("quitado_en", "''"), ("quitado_por", "'usuario'")],
        ),
        ("quitado sin quién", vec![("quitado_en", &quitado_en)]),
        ("quién sin quitado", vec![("quitado_por", "'usuario'")]),
        (
            "quitado por otro",
            vec![("quitado_en", &quitado_en), ("quitado_por", "'agente'")],
        ),
        ("creado_en que no es fecha", vec![("creado_en", "'ayer'")]),
        (
            "creado_en sin desfase",
            vec![
                ("modo", "'libre'"),
                ("creado_en", "'2026-12-05T10:00:00'"),
                ("caduca_en", "'2026-12-05T11:00:00+01:00'"),
            ],
        ),
        (
            "renovado_en que no es fecha",
            vec![("renovado_en", "'luego'")],
        ),
        (
            "con aprobación hasta el año 9999",
            vec![
                ("modo", "'con_aprobacion'"),
                ("caduca_en", "'9999-12-31T23:59:59+00:00'"),
            ],
        ),
        (
            "mirar más de 168 h y un minuto",
            vec![("caduca_en", "'2026-12-12T10:01:01+01:00'")],
        ),
        (
            "libre a un año",
            vec![
                ("modo", "'libre'"),
                ("caduca_en", "'2027-12-05T10:00:00+01:00'"),
            ],
        ),
        (
            "libre más de 4 h y un minuto",
            vec![
                ("modo", "'libre'"),
                ("caduca_en", "'2026-12-05T14:01:01+01:00'"),
            ],
        ),
        (
            "libre más de 4 h desde su renovación",
            vec![
                ("modo", "'libre'"),
                ("renovado_en", "'2026-12-05T11:00:00+01:00'"),
                ("caduca_en", "'2026-12-05T15:01:01+01:00'"),
            ],
        ),
        (
            "libre renovado antes de crearse: cuenta desde la renovación",
            vec![
                ("modo", "'libre'"),
                ("creado_en", "'2026-12-05T12:00:00+01:00'"),
                ("renovado_en", "'2026-12-05T10:00:00+01:00'"),
                ("caduca_en", "'2026-12-05T15:00:00+01:00'"),
            ],
        ),
    ];
    let mut ids_rotos = Vec::new();
    for (que, cambios) in &rotos {
        let id = modo_con(&almacen, cambios);
        // Con «todos» y con el host: si se leyera, cubriría toda la flota (o,
        // la vía libre, que no admite «todos», el host).
        destino_con(&almacen, id, &[("todos", "1")]);
        destino_con(&almacen, id, &[("host_id", &web.to_string())]);
        ids_rotos.push((que, id));
    }

    assert_eq!(listados(&almacen, true), vec![bueno, quitado_bueno]);
    assert_eq!(listados(&almacen, false), vec![bueno]);
    for ahora in [
        AHORA,
        "2026-12-05T14:00:30+01:00",
        "2026-12-05T17:00:00+01:00",
        "2027-01-01T00:00:00+01:00",
        "9000-01-01T00:00:00+00:00",
    ] {
        let vigentes_ahora = vigentes(&almacen, ahora);
        assert!(
            vigentes_ahora.iter().all(|id| *id == bueno),
            "{ahora}: {vigentes_ahora:?}"
        );
    }
    for (que, id) in ids_rotos {
        assert!(
            agentes::obtener_modo(almacen.conexion(), id)
                .unwrap()
                .is_none(),
            "{que}"
        );
    }
    // Ni la vista ni el servidor se caen por ellas, y el corte tampoco.
    agentes::cortar_modos(almacen.conexion(), AHORA).unwrap();
}

/// La duración máxima se cuenta desde la última vez que se dio o se renovó, con
/// un minuto de margen y comparando instantes (con cualquier desfase): lo que
/// cae dentro se lee y concede. Una caducidad que pasa avisa una sola vez, sin
/// sus fechas.
#[test]
fn una_caducidad_en_el_limite_de_su_modo_se_lee_y_la_que_pasa_avisa_una_vez() {
    let (_directorio, _ruta, almacen) = base_en_fichero();
    let web = crear_host(&almacen, "web-01");
    let en_el_limite: Vec<i64> = [
        // 168 h y el minuto de margen.
        vec![("caduca_en", "'2026-12-12T10:01:00+01:00'")],
        vec![
            ("modo", "'con_aprobacion'"),
            ("caduca_en", "'2026-12-12T10:00:00+01:00'"),
        ],
        // 4 h y el minuto de margen; y 4 h escritas en UTC.
        vec![
            ("modo", "'libre'"),
            ("caduca_en", "'2026-12-05T14:01:00+01:00'"),
        ],
        vec![("modo", "'libre'"), ("caduca_en", "'2026-12-05T13:00:00Z'")],
        // Renovados: cuentan desde la renovación, aunque desde la creación
        // pasen.
        vec![
            ("modo", "'libre'"),
            ("renovado_en", "'2026-12-05T13:00:00+01:00'"),
            ("caduca_en", "'2026-12-05T17:00:00+01:00'"),
        ],
        vec![
            ("renovado_en", "'2026-12-11T10:00:00+01:00'"),
            ("caduca_en", "'2026-12-18T10:00:00+01:00'"),
        ],
    ]
    .iter()
    .map(|cambios| {
        let id = modo_con(&almacen, cambios);
        destino_con(&almacen, id, &[("host_id", &web.to_string())]);
        id
    })
    .collect();

    let (lista, avisos) = con_avisos(|| agentes::listar_modos(almacen.conexion(), true).unwrap());
    assert_eq!(ids(&lista), en_el_limite);
    assert!(avisos.is_empty(), "{avisos:?}");
    assert_eq!(vigentes(&almacen, "2026-12-05T12:59:59Z"), en_el_limite);

    let pasa = modo_con(
        &almacen,
        &[
            ("modo", "'libre'"),
            ("caduca_en", "'2026-12-05T14:01:01+01:00'"),
        ],
    );
    destino_con(&almacen, pasa, &[("host_id", &web.to_string())]);
    let (lista, avisos) = con_avisos(|| agentes::listar_modos(almacen.conexion(), true).unwrap());
    assert_eq!(ids(&lista), en_el_limite);
    assert_eq!(avisos.len(), 1, "{avisos:?}");
    assert!(avisos[0].contains("duración máxima"), "{}", avisos[0]);
    assert!(
        !avisos[0].contains("14:01:01"),
        "el aviso no lleva sus fechas: {}",
        avisos[0]
    );
    let (_, avisos) = con_avisos(|| {
        agentes::modos_vigentes(almacen.conexion(), AHORA).unwrap();
        agentes::obtener_modo(almacen.conexion(), pasa).unwrap()
    });
    assert!(avisos.is_empty(), "avisa una sola vez: {avisos:?}");
    assert!(agentes::obtener_modo(almacen.conexion(), pasa)
        .unwrap()
        .is_none());
    assert!(!vigentes(&almacen, AHORA).contains(&pasa));
}

/// Un texto que no es UTF-8 o un BLOB en cualquier columna de un modo lo hace
/// ilegible sin tirar las lecturas.
#[test]
fn un_texto_invalido_o_de_otro_tipo_en_un_modo_no_tira_las_lecturas() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    let bueno = dar(&almacen, ModoAgente::Libre, &[DestinoModo::Host(web)], 60);
    let mut rotos = Vec::new();
    for columna in [
        "modo",
        "creado_en",
        "caduca_en",
        "renovado_en",
        "quitado_en",
        "quitado_por",
    ] {
        for roto in TEXTOS_ROTOS {
            let id = modo_con(&almacen, &[(columna, roto)]);
            destino_con(&almacen, id, &[("host_id", &web.to_string())]);
            rotos.push((columna, roto, id));
        }
    }
    let todos = agentes::listar_modos(almacen.conexion(), true)
        .expect("una fila rota no puede hacer fallar el listado entero");
    assert_eq!(ids(&todos), vec![bueno]);
    assert_eq!(
        vigentes(&almacen, AHORA),
        vec![bueno],
        "ni los vigentes: es lo que lee el servidor en cada petición"
    );
    for (columna, roto, id) in rotos {
        assert!(
            agentes::obtener_modo(almacen.conexion(), id)
                .unwrap_or_else(|error| panic!("{columna} {roto}: {error:#}"))
                .is_none(),
            "{columna} {roto}"
        );
    }
}

/// Sin las restricciones del esquema, un NULL o un número donde va un texto (y
/// al revés) se salta igual.
#[test]
fn un_null_o_un_tipo_cambiado_sin_restricciones_no_tira_las_lecturas() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    relajar_esquema(&almacen);
    let bueno = dar(&almacen, ModoAgente::Mirar, &[DestinoModo::Host(web)], 60);
    for (columna, valor) in [
        ("modo", "NULL"),
        ("modo", "1"),
        ("creado_en", "NULL"),
        ("caduca_en", "NULL"),
        ("caduca_en", "20261205"),
        ("quitado_por", "0"),
    ] {
        let id = modo_con(&almacen, &[(columna, valor)]);
        destino_con(&almacen, id, &[("todos", "1")]);
    }
    // Destinos del modo bueno con tipos cambiados: se saltan y queda el bueno.
    for cambios in [
        vec![("todos", "NULL")],
        vec![("todos", "'1'")],
        vec![("todos", "1.0")],
        vec![("host_id", &format!("'{web}'") as &str)],
        vec![("grupo_id", "'produccion'")],
        vec![("etiqueta", "42"), ("todos", "0")],
    ] {
        destino_con(&almacen, bueno, &cambios);
    }
    let leidos = agentes::listar_modos(almacen.conexion(), true).unwrap();
    assert_eq!(ids(&leidos), vec![bueno]);
    assert_eq!(leidos[0].destinos, vec![DestinoModo::Host(web)]);
    assert_eq!(vigentes(&almacen, AHORA), vec![bueno]);
}

/// Un destino que no se entiende se salta y el modo conserva los buenos: un
/// `todos` que no es 0 ni 1, dos campos rellenos a la vez, ninguno, una
/// etiqueta que no vale como destino o un texto roto. «Todos» en un modo libre
/// (la base tocada a mano) también se salta: la vía libre nunca cubre toda la
/// flota. Una etiqueta en mayúsculas se lee normalizada.
#[test]
fn los_destinos_ilegibles_se_saltan_y_el_modo_conserva_los_buenos() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    let db = crear_host(&almacen, "db-01");
    let grupo = almacen.crear_grupo("produccion").unwrap();
    let (web_t, grupo_t) = (web.to_string(), grupo.to_string());
    let enorme = format!("'{}'", "x".repeat(ETIQUETA_MAX_CARACTERES + 1));
    let rotos: Vec<Cambios<'_>> = vec![
        vec![("todos", "2")],
        vec![("todos", "-1")],
        vec![("todos", "'sí'")],
        vec![("todos", "x'01'")],
        vec![("host_id", &web_t), ("grupo_id", &grupo_t)],
        vec![("host_id", &web_t), ("etiqueta", "'prod'")],
        vec![("grupo_id", &grupo_t), ("etiqueta", "'prod'")],
        vec![("host_id", &web_t), ("todos", "1")],
        vec![("etiqueta", "'prod'"), ("todos", "1")],
        vec![("grupo_id", &grupo_t), ("todos", "1")],
        vec![],
        vec![("etiqueta", "''")],
        vec![("etiqueta", "'   '")],
        vec![("etiqueta", "'sin-agentes'")],
        vec![("etiqueta", "' SIN-AGENTES '")],
        vec![("etiqueta", &enorme)],
        vec![("etiqueta", "x'00ff'")],
        vec![("etiqueta", "CAST(x'ff61' AS TEXT)")],
        vec![("host_id", "'abc'")],
        vec![("grupo_id", "x'01'")],
    ];
    // Cada destino roto, en su propio modo (los índices únicos no dejan dos
    // filas con `todos` distinto de 0 en el mismo), junto a dos buenos.
    let buenos = vec![
        DestinoModo::Host(db),
        DestinoModo::Etiqueta("base".to_string()),
    ];
    let mut modos = Vec::new();
    for cambios in &rotos {
        let id = dar(&almacen, ModoAgente::ConAprobacion, &buenos, 60);
        destino_con(&almacen, id, cambios);
        assert_eq!(modo(&almacen, id).destinos, buenos, "{cambios:?}");
        modos.push(id);
    }
    assert_eq!(
        vigentes(&almacen, AHORA),
        modos,
        "los modos siguen vigentes"
    );

    // Una etiqueta en mayúsculas y con espacios se lee normalizada, y si dice
    // lo mismo que otra del modo, no se repite.
    let id = dar(
        &almacen,
        ModoAgente::Mirar,
        &[DestinoModo::Etiqueta("prod".to_string())],
        60,
    );
    destino_con(&almacen, id, &[("etiqueta", "' PROD '")]);
    destino_con(&almacen, id, &[("etiqueta", "'Base'")]);
    assert_eq!(
        modo(&almacen, id).destinos,
        vec![
            DestinoModo::Etiqueta("prod".to_string()),
            DestinoModo::Etiqueta("base".to_string())
        ]
    );

    // «Todos» en un modo libre no cuenta; sus otros destinos, sí.
    let libre = dar(&almacen, ModoAgente::Libre, &[DestinoModo::Host(web)], 60);
    destino_con(&almacen, libre, &[("todos", "1")]);
    assert_eq!(modo(&almacen, libre).destinos, vec![DestinoModo::Host(web)]);
    // Un modo libre cuyo único destino es «todos» no cubre nada.
    let solo_todos = modo_con(
        &almacen,
        &[
            ("modo", "'libre'"),
            ("caduca_en", "'2026-12-05T11:00:00+01:00'"),
        ],
    );
    destino_con(&almacen, solo_todos, &[("todos", "1")]);
    assert!(modo(&almacen, solo_todos).destinos.is_empty());
}

/// Cada fila ilegible avisa en el log una sola vez mientras siga rota (no en
/// cada petición del servidor) y sin sus datos.
#[test]
fn una_fila_ilegible_avisa_una_sola_vez_y_sin_sus_datos() {
    let (_directorio, _ruta, almacen) = base_en_fichero();
    let web = crear_host(&almacen, "web-01");
    let bueno = dar(
        &almacen,
        ModoAgente::Mirar,
        &[DestinoModo::Host(web)],
        8 * 60,
    );
    let secreto_modo = "modo-secreto-raro";
    let secreta_etiqueta = "etiqueta-secreta";
    let roto = modo_con(&almacen, &[("modo", &format!("'{secreto_modo}'"))]);
    destino_con(&almacen, roto, &[("todos", "1")]);
    destino_con(
        &almacen,
        bueno,
        &[
            ("etiqueta", &format!("'{secreta_etiqueta}'")),
            ("todos", "1"),
        ],
    );

    let (lista, avisos) = con_avisos(|| agentes::listar_modos(almacen.conexion(), true).unwrap());
    assert_eq!(ids(&lista), vec![bueno]);
    assert_eq!(
        avisos.len(),
        2,
        "un modo roto y un destino roto: {avisos:?}"
    );
    assert!(avisos
        .iter()
        .any(|aviso| aviso.contains("MODOS_AGENTES") || aviso.contains("se salta")));
    for aviso in &avisos {
        for dato in [secreto_modo, secreta_etiqueta] {
            assert!(!aviso.contains(dato), "el aviso filtra «{dato}»: {aviso}");
        }
    }
    // Ni otra vez, ni por otro camino (lo que lee el servidor en cada petición).
    let (_, avisos) = con_avisos(|| {
        agentes::listar_modos(almacen.conexion(), false).unwrap();
        agentes::modos_vigentes(almacen.conexion(), AHORA).unwrap();
        agentes::obtener_modo(almacen.conexion(), bueno).unwrap();
        agentes::obtener_modo(almacen.conexion(), roto).unwrap()
    });
    assert!(
        avisos.is_empty(),
        "las mismas filas no vuelven a avisar: {avisos:?}"
    );

    // En memoria no hay ruta con la que recordar: avisa en cada lectura.
    let (_, avisos) = con_avisos(|| {
        let otra = Almacen::abrir_en_memoria().unwrap();
        modo_con(&otra, &[("modo", &format!("'{secreto_modo}'"))]);
        agentes::listar_modos(otra.conexion(), true).unwrap();
        agentes::listar_modos(otra.conexion(), true).unwrap()
    });
    assert_eq!(avisos.len(), 2, "sin ruta no se recuerda: {avisos:?}");
    assert!(avisos.iter().all(|aviso| !aviso.contains(secreto_modo)));
}

#[test]
fn una_fila_que_se_arregla_y_se_vuelve_a_romper_avisa_otra_vez() {
    let (_directorio, _ruta, almacen) = base_en_fichero();
    let web = crear_host(&almacen, "web-01");
    let id = modo_con(&almacen, &[("modo", "'shell'")]);
    let destino = destino_con(
        &almacen,
        id,
        &[("host_id", &web.to_string()), ("todos", "2")],
    );
    let leer = || con_avisos(|| agentes::listar_modos(almacen.conexion(), true).unwrap());

    let (lista, avisos) = leer();
    assert!(lista.is_empty());
    assert_eq!(
        avisos.len(),
        1,
        "el destino de un modo ilegible no se lee: {avisos:?}"
    );

    sql(
        &almacen,
        &format!("UPDATE MODOS_AGENTES SET modo = 'mirar' WHERE id = {id}"),
    );
    let (lista, avisos) = leer();
    assert_eq!(ids(&lista), vec![id]);
    assert!(lista[0].destinos.is_empty());
    assert_eq!(
        avisos.len(),
        1,
        "ahora sí se lee su destino, roto: {avisos:?}"
    );

    sql(
        &almacen,
        &format!("UPDATE MODO_DESTINOS SET todos = 0 WHERE id = {destino}"),
    );
    let (lista, avisos) = leer();
    assert_eq!(lista[0].destinos, vec![DestinoModo::Host(web)]);
    assert!(avisos.is_empty(), "{avisos:?}");

    sql(
        &almacen,
        &format!(
            "UPDATE MODOS_AGENTES SET modo = 'shell' WHERE id = {id}; \
             UPDATE MODO_DESTINOS SET todos = 2 WHERE id = {destino};"
        ),
    );
    let (lista, avisos) = leer();
    assert!(lista.is_empty());
    assert_eq!(
        avisos.len(),
        1,
        "se rompió otra vez: avisa otra vez: {avisos:?}"
    );
    sql(
        &almacen,
        &format!("UPDATE MODOS_AGENTES SET modo = 'mirar' WHERE id = {id}"),
    );
    let (_, avisos) = leer();
    assert_eq!(avisos.len(), 1, "y su destino también: {avisos:?}");
}

/// Mete `cuantos` modos con un modo desconocido.
fn modos_rotos(almacen: &Almacen, cuantos: usize) {
    let transaccion = almacen.conexion().unchecked_transaction().unwrap();
    for _ in 0..cuantos {
        transaccion
            .execute(
                "INSERT INTO MODOS_AGENTES (modo, creado_en, caduca_en) VALUES ('raro', ?1, ?2)",
                params![AHORA, OCHO_HORAS_DESPUES],
            )
            .unwrap();
    }
    transaccion.commit().unwrap();
}

#[test]
fn con_demasiadas_filas_ilegibles_hay_un_solo_aviso_por_lectura() {
    let (_directorio, _ruta, almacen) = base_en_fichero();
    modos_rotos(&almacen, 600);

    let (leidos, primera) = con_avisos(|| agentes::listar_modos(almacen.conexion(), true).unwrap());
    assert!(leidos.is_empty());
    assert!(
        primera.len() <= 300,
        "600 filas rotas no son 600 avisos: {}",
        primera.len()
    );
    let (_, segunda) = con_avisos(|| agentes::listar_modos(almacen.conexion(), true).unwrap());
    assert_eq!(
        segunda.len(),
        1,
        "pasado el tope, un aviso por lectura con el recuento: {segunda:?}"
    );
    assert!(segunda[0].contains("MODOS_AGENTES"), "{}", segunda[0]);
    let (_, tercera) = con_avisos(|| agentes::modos_vigentes(almacen.conexion(), AHORA).unwrap());
    assert_eq!(tercera.len(), 1, "{tercera:?}");
}

#[test]
fn en_una_base_en_memoria_las_filas_rotas_tampoco_inundan_el_log() {
    let almacen = almacen();
    modos_rotos(&almacen, 600);
    for _ in 0..2 {
        let (_, avisos) =
            con_avisos(|| agentes::modos_vigentes(almacen.conexion(), AHORA).unwrap());
        assert!(avisos.len() <= 300, "{} avisos", avisos.len());
        assert!(!avisos.is_empty());
    }
}

// ================================================================= rendimiento

/// Mete `cuantos` modos caducados, con dos destinos cada uno, de golpe.
fn muchos_caducados(almacen: &Almacen, host: i64, cuantos: usize) {
    let transaccion = almacen.conexion().unchecked_transaction().unwrap();
    for numero in 0..cuantos {
        transaccion
            .execute(
                "INSERT INTO MODOS_AGENTES (modo, creado_en, caduca_en) \
                 VALUES ('mirar', '2026-11-01T10:00:00+01:00', '2026-11-01T18:00:00+01:00')",
                [],
            )
            .unwrap();
        let modo_id = transaccion.last_insert_rowid();
        transaccion
            .execute(
                "INSERT INTO MODO_DESTINOS (modo_id, host_id) VALUES (?1, ?2)",
                [modo_id, host],
            )
            .unwrap();
        transaccion
            .execute(
                "INSERT INTO MODO_DESTINOS (modo_id, etiqueta) VALUES (?1, ?2)",
                params![modo_id, format!("etiqueta-{numero}")],
            )
            .unwrap();
    }
    transaccion.commit().unwrap();
}

/// Los caducados no se borran nunca: el servidor, que lee los vigentes en cada
/// petición, no puede cargar los destinos de miles de ellos.
#[test]
fn los_vigentes_no_cargan_los_destinos_de_miles_de_caducados() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    muchos_caducados(&almacen, web, 3_000);
    let vigente = dar(
        &almacen,
        ModoAgente::Mirar,
        &[DestinoModo::Host(web)],
        8 * 60,
    );

    let desde = Instant::now();
    let leidos = agentes::modos_vigentes(almacen.conexion(), AHORA).unwrap();
    let tardo = desde.elapsed();
    assert_eq!(ids(&leidos), vec![vigente]);
    assert_eq!(leidos[0].destinos, vec![DestinoModo::Host(web)]);
    assert!(
        tardo.as_millis() < 500,
        "una petición de agente no puede tardar {tardo:?} con 3000 caducados"
    );

    // Listarlos todos (la vista) con sus destinos tampoco es un barrido por modo.
    let desde = Instant::now();
    let todos = agentes::listar_modos(almacen.conexion(), false).unwrap();
    let tardo = desde.elapsed();
    assert_eq!(todos.len(), 3_001);
    assert!(todos.iter().all(|modo| !modo.destinos.is_empty()));
    assert!(tardo.as_millis() < 1_000, "listar tardó {tardo:?}");
}

#[test]
fn los_destinos_de_un_modo_se_buscan_por_indice() {
    let almacen = almacen();
    let plan: Vec<String> = almacen
        .conexion()
        .prepare(
            "EXPLAIN QUERY PLAN SELECT id, host_id, grupo_id, etiqueta, todos FROM MODO_DESTINOS \
             WHERE modo_id = 1 ORDER BY id",
        )
        .unwrap()
        .query_map([], |fila| fila.get::<_, String>(3))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let plan = plan.join(" | ");
    assert!(
        plan.contains("idx_modo_destinos_modo") && !plan.contains("SCAN"),
        "la búsqueda por modo usa su índice: {plan}"
    );
}

// ================================================================= envoltorios

#[test]
fn los_envoltorios_del_almacen_hacen_el_flujo_completo_con_el_reloj_real() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    assert!(almacen.clave_agentes().unwrap().is_none());
    assert_eq!(
        almacen.fijar_clave_agentes(HASH, PREFIJO).unwrap(),
        CambioClave::Creada
    );
    assert_eq!(
        almacen
            .fijar_clave_agentes(HASH_OTRO, PREFIJO_OTRO)
            .unwrap(),
        CambioClave::Cambiada
    );
    let clave = almacen.clave_agentes().unwrap().unwrap();
    assert_eq!(clave.clave_prefijo, PREFIJO_OTRO);
    // Las fechas escritas por el reloj real son legibles por el propio módulo.
    assert!(chrono::DateTime::parse_from_rfc3339(&clave.creada_en).is_ok());
    assert!(almacen.fijar_clave_agentes("mala", PREFIJO).is_err());

    let id = almacen
        .dar_modo_agentes(ModoAgente::ConAprobacion, &[DestinoModo::Host(web)], 60)
        .unwrap();
    assert!(almacen
        .dar_modo_agentes(ModoAgente::Libre, &[DestinoModo::Todos], 60)
        .is_err());
    assert_eq!(ids(&almacen.modos_vigentes_agentes().unwrap()), vec![id]);
    let dado = almacen.obtener_modo_agentes(id).unwrap().unwrap();
    let (creado, caduca) = (
        chrono::DateTime::parse_from_rfc3339(&dado.creado_en).unwrap(),
        chrono::DateTime::parse_from_rfc3339(&dado.caduca_en).unwrap(),
    );
    assert_eq!(caduca - creado, chrono::TimeDelta::try_hours(1).unwrap());

    assert!(almacen.renovar_modo_agentes(id, 8 * 60).unwrap());
    let renovado = almacen.obtener_modo_agentes(id).unwrap().unwrap();
    assert!(renovado.renovado_en.is_some());
    assert!(almacen.renovar_modo_agentes(id, 15).is_err());

    // Un caducado se lista (para renovarlo o quitarlo) pero no es vigente.
    let caducado = modo_con(&almacen, &[("caduca_en", "'2026-01-01T00:00:00+01:00'")]);
    assert_eq!(
        ids(&almacen.listar_modos_agentes().unwrap()),
        vec![id, caducado]
    );
    assert_eq!(ids(&almacen.modos_vigentes_agentes().unwrap()), vec![id]);

    assert!(almacen.quitar_modo_agentes(id).unwrap());
    assert!(!almacen.quitar_modo_agentes(id).unwrap());
    assert!(!almacen.renovar_modo_agentes(id, 60).unwrap());
    assert_eq!(
        ids(&almacen.listar_modos_agentes().unwrap()),
        vec![caducado]
    );
    let quitado = almacen.obtener_modo_agentes(id).unwrap().unwrap();
    assert_eq!(quitado.quitado_por.as_deref(), Some(QUITADO_POR_USUARIO));
    assert!(chrono::DateTime::parse_from_rfc3339(&quitado.quitado_en.unwrap()).is_ok());
    assert!(almacen.obtener_modo_agentes(9_999).unwrap().is_none());

    let libre = almacen
        .dar_modo_agentes(ModoAgente::Libre, &[DestinoModo::Host(web)], 15)
        .unwrap();
    let libre_antes = almacen.obtener_modo_agentes(libre).unwrap().unwrap();
    assert_eq!(
        almacen.cortar_modos_agentes().unwrap(),
        CorteModos {
            modos: 1,
            libres: 1,
            quitados: vec![libre_antes],
        }
    );
    assert_eq!(
        almacen
            .obtener_modo_agentes(libre)
            .unwrap()
            .unwrap()
            .quitado_por
            .as_deref(),
        Some(QUITADO_POR_CORTE)
    );
    assert!(almacen.modos_vigentes_agentes().unwrap().is_empty());
}

// ==================================================================== registro

#[test]
fn el_registro_admite_los_ocho_tipos_de_la_fase_18b() {
    assert_eq!(
        registro::TIPOS.len(),
        78,
        "los tipos de las fases anteriores, los ocho de la 18b, uno de la 18c y los dos de la 26"
    );
    let nuevos = [
        (registro::CLAVE_AGENTES_CREADA, "clave_agentes_creada"),
        (registro::CLAVE_AGENTES_CAMBIADA, "clave_agentes_cambiada"),
        (registro::MODO_AGENTES_DADO, "modo_agentes_dado"),
        (registro::MODO_AGENTES_RENOVADO, "modo_agentes_renovado"),
        (registro::MODO_AGENTES_QUITADO, "modo_agentes_quitado"),
        (registro::AGENTES_MIGRADOS, "agentes_migrados"),
        (registro::AGENTE_LIBRE_FOTO, "agente_libre_foto"),
        (registro::AGENTE_LIBRE_CERRADO, "agente_libre_cerrado"),
    ];
    let almacen = almacen();
    for (constante, texto) in nuevos {
        assert_eq!(constante, texto);
        assert!(registro::TIPOS.contains(&constante), "{texto}");
        registro::anotar(
            almacen.conexion(),
            constante,
            None,
            None,
            "clave magi_ag_AbCd",
            ResultadoRegistro::Ok,
        )
        .unwrap_or_else(|error| panic!("{texto}: {error:#}"));
    }
    assert_eq!(contar(&almacen, "REGISTRO"), 8);
}

#[test]
fn el_modulo_del_almacen_no_escribe_en_el_registro() {
    let almacen = almacen();
    let conexion = almacen.conexion();
    let web = crear_host(&almacen, "web-01");
    agentes::fijar_clave(conexion, HASH, PREFIJO, AHORA).unwrap();
    agentes::fijar_clave(conexion, HASH_OTRO, PREFIJO_OTRO, AHORA).unwrap();
    let id = dar(&almacen, ModoAgente::Mirar, &[DestinoModo::Host(web)], 60);
    agentes::renovar_modo(conexion, id, 120, AHORA).unwrap();
    agentes::quitar_modo(conexion, id, QUITADO_POR_USUARIO, AHORA).unwrap();
    dar(&almacen, ModoAgente::Libre, &[DestinoModo::Host(web)], 60);
    agentes::cortar_modos(conexion, AHORA).unwrap();
    assert_eq!(
        contar(&almacen, "REGISTRO"),
        0,
        "lo anotan el cliente y el servidor, cuando el efecto ya se ha producido"
    );
}
