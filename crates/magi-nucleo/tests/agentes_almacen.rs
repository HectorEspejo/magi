//! Pruebas del almacén de la puerta para agentes (Fase 18, sprint 1): la
//! migración 12 (AGENTES, PERMISOS_AGENTE y PERMISO_DESTINOS), las fichas, los
//! permisos con sus destinos, el corte, la cascada al borrar un host o un grupo,
//! la lectura tolerante de filas que escribió otro proceso y los tipos nuevos
//! del registro.
//!
//! Todo va contra un almacén en memoria (o una base temporal para los avisos
//! del log); no se abre ninguna conexión de red. Los datos son de ejemplo:
//! hosts `web-01` y `demo-*`, direcciones `192.0.2.x` y el usuario `usuario`.

use std::sync::{Arc, Barrier, Mutex};
use std::time::Instant;

use magi_nucleo::almacen::agentes::{
    self, DestinoPermiso, NivelAgente, PermisoAgente, DURACION_MAX_HORAS, NOTA_MAX_CARACTERES,
};
use magi_nucleo::almacen::Almacen;
use magi_nucleo::escritorio::TipoHost;
use magi_nucleo::modelo::{DatosHost, Origen};
use magi_nucleo::registro::{self, ResultadoRegistro};
use magi_nucleo::rutas::Equipo;

// ------------------------------------------------------------------ utilidades

/// Un instante fijo: los permisos de estas pruebas se miden contra él.
const AHORA: &str = "2026-12-05T10:00:00+01:00";
/// Huella (SHA-256 en hexadecimal) de ejemplo; no es de ninguna clave real.
const HASH: &str = "1111111111111111111111111111111111111111111111111111111111111111";
const HASH_OTRO: &str = "2222222222222222222222222222222222222222222222222222222222222222";
const PREFIJO: &str = "magi_ag_AbCd";
const PREFIJO_OTRO: &str = "magi_ag_EfGh";

fn almacen() -> Almacen {
    Almacen::abrir_en_memoria().expect("almacén en memoria")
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

/// Una huella de ejemplo distinta por número (dos fichas no pueden compartirla).
fn huella_numero(numero: usize) -> String {
    format!("{:02x}", 0x30 + numero % 0x40).repeat(32)
}

/// Crea una ficha. La primera lleva `HASH`; las siguientes, cada una la suya
/// (la huella de una clave no se comparte entre fichas).
fn agente(almacen: &Almacen, nombre: &str) -> i64 {
    let existentes = usize::try_from(contar(almacen, "AGENTES")).unwrap();
    let hash = if existentes == 0 {
        HASH.to_string()
    } else {
        huella_numero(existentes)
    };
    agentes::crear_agente(almacen.conexion(), nombre, "", &hash, PREFIJO, AHORA).expect("agente")
}

fn contar(almacen: &Almacen, tabla: &str) -> i64 {
    almacen
        .conexion()
        .query_row(&format!("SELECT COUNT(*) FROM {tabla}"), [], |fila| {
            fila.get(0)
        })
        .unwrap()
}

/// Da un permiso de `mirar` por `horas` a un host, en el instante `ahora`.
fn permiso_a_host(almacen: &Almacen, agente_id: i64, host_id: i64, horas: u32, ahora: &str) -> i64 {
    agentes::dar_permiso(
        almacen.conexion(),
        agente_id,
        NivelAgente::Mirar,
        false,
        &[DestinoPermiso::Host(host_id)],
        horas,
        ahora,
    )
    .expect("permiso")
}

fn permiso(almacen: &Almacen, id: i64) -> PermisoAgente {
    agentes::obtener_permiso(almacen.conexion(), id)
        .unwrap()
        .expect("el permiso existe")
}

// Inserciones a mano: lo que dejaría otro proceso (o una base tocada).

fn agente_crudo(
    almacen: &Almacen,
    nombre: &str,
    nota: &str,
    hash: &str,
    prefijo: &str,
    fechas: (&str, &str),
    retirado: Option<&str>,
) -> i64 {
    almacen
        .conexion()
        .execute(
            "INSERT INTO AGENTES (nombre, nota, clave_hash, clave_prefijo, clave_cambiada_en, \
             creado_en, retirado_en) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            rusqlite::params![nombre, nota, hash, prefijo, fechas.0, fechas.1, retirado],
        )
        .expect("agente crudo");
    almacen.conexion().last_insert_rowid()
}

#[allow(clippy::too_many_arguments)]
fn permiso_crudo(
    almacen: &Almacen,
    agente_id: i64,
    nivel: &dyn rusqlite::ToSql,
    sensibles: &dyn rusqlite::ToSql,
    creado: &str,
    caduca: &str,
    renovado: Option<&str>,
    retirado: Option<&str>,
) -> i64 {
    almacen
        .conexion()
        .execute(
            "INSERT INTO PERMISOS_AGENTE (agente_id, nivel, sensibles, creado_en, caduca_en, \
             renovado_en, retirado_en, retirado_por) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, NULL)",
            rusqlite::params![agente_id, nivel, sensibles, creado, caduca, renovado, retirado],
        )
        .expect("permiso crudo");
    almacen.conexion().last_insert_rowid()
}

fn destino_crudo(
    almacen: &Almacen,
    permiso_id: i64,
    host_id: Option<i64>,
    grupo_id: Option<i64>,
    etiqueta: Option<&str>,
) -> rusqlite::Result<usize> {
    almacen.conexion().execute(
        "INSERT INTO PERMISO_DESTINOS (permiso_id, host_id, grupo_id, etiqueta) \
         VALUES (?1, ?2, ?3, ?4)",
        rusqlite::params![permiso_id, host_id, grupo_id, etiqueta],
    )
}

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

// ------------------------------------------------------------- fichas de agente

#[test]
fn un_nombre_invalido_no_crea_ficha_y_no_hay_pánico() {
    let almacen = almacen();
    let largo = "a".repeat(33);
    let enorme = "a".repeat(1_000_000);
    for malo in [
        "",
        " ",
        "Claude",
        "con espacio",
        "con_guion_bajo",
        "-empieza-por-guion",
        "ñu",
        "日本語",
        "🙂",
        "a\n",
        "a\0b",
        "../etc",
        "a'; DROP TABLE AGENTES;--",
        largo.as_str(),
        enorme.as_str(),
    ] {
        let error = agentes::crear_agente(almacen.conexion(), malo, "", HASH, PREFIJO, AHORA)
            .expect_err(&format!(
                "{:?} no debería valer",
                malo.chars().take(20).collect::<String>()
            ));
        assert!(
            error.to_string().contains("nombre"),
            "el error habla del nombre: {error}"
        );
    }
    assert_eq!(contar(&almacen, "AGENTES"), 0);
    // Los límites que sí valen.
    for (numero, bueno) in ["a", "0", "claude-code", "a-", &"b".repeat(32)]
        .into_iter()
        .enumerate()
    {
        agentes::crear_agente(
            almacen.conexion(),
            bueno,
            "",
            &huella_numero(numero),
            PREFIJO,
            AHORA,
        )
        .unwrap_or_else(|error| panic!("{bueno}: {error:#}"));
    }
    assert_eq!(contar(&almacen, "AGENTES"), 5);
}

#[test]
fn la_nota_admite_hasta_200_caracteres_y_se_recorta() {
    let almacen = almacen();
    let id = agentes::crear_agente(
        almacen.conexion(),
        "con-nota",
        "  revisar los logs de web-01  ",
        HASH,
        PREFIJO,
        AHORA,
    )
    .unwrap();
    let ficha = agentes::obtener_agente(almacen.conexion(), id)
        .unwrap()
        .unwrap();
    assert_eq!(ficha.nota, "revisar los logs de web-01");

    let en_el_limite = "ñ".repeat(NOTA_MAX_CARACTERES);
    agentes::crear_agente(
        almacen.conexion(),
        "limite",
        &en_el_limite,
        HASH_OTRO,
        PREFIJO,
        AHORA,
    )
    .unwrap();
    for pasada in ["ñ".repeat(NOTA_MAX_CARACTERES + 1), "x".repeat(1_000_000)] {
        assert!(
            agentes::crear_agente(almacen.conexion(), "larga", &pasada, HASH, PREFIJO, AHORA)
                .is_err()
        );
    }
    assert!(agentes::agente_por_nombre(almacen.conexion(), "larga")
        .unwrap()
        .is_none());
}

#[test]
fn crear_una_ficha_guarda_la_huella_el_prefijo_y_las_fechas() {
    let almacen = almacen();
    let id = agentes::crear_agente(
        almacen.conexion(),
        "claude",
        "para revisar",
        HASH,
        PREFIJO,
        AHORA,
    )
    .unwrap();
    let ficha = agentes::obtener_agente(almacen.conexion(), id)
        .unwrap()
        .unwrap();
    assert_eq!(ficha.id, id);
    assert_eq!(ficha.nombre, "claude");
    assert_eq!(ficha.nota, "para revisar");
    assert_eq!(ficha.clave_hash, HASH);
    assert_eq!(ficha.clave_prefijo, PREFIJO);
    assert_eq!(ficha.creado_en, AHORA);
    assert_eq!(ficha.clave_cambiada_en, AHORA);
    assert_eq!(ficha.retirado_en, None);
    assert!(!ficha.esta_retirada());
    assert_eq!(
        agentes::agente_por_nombre(almacen.conexion(), "claude")
            .unwrap()
            .unwrap(),
        ficha
    );
    // El nombre es exacto: ni mayúsculas ni espacios.
    for otro in ["CLAUDE", " claude", "claude ", "clau", ""] {
        assert!(
            agentes::agente_por_nombre(almacen.conexion(), otro)
                .unwrap()
                .is_none(),
            "{otro:?}"
        );
    }
    assert!(agentes::obtener_agente(almacen.conexion(), id + 100)
        .unwrap()
        .is_none());
}

#[test]
fn una_ficha_sin_huella_ni_prefijo_o_con_un_reloj_roto_no_se_crea() {
    let almacen = almacen();
    for (hash, prefijo, ahora) in [
        ("", PREFIJO, AHORA),
        (HASH, "", AHORA),
        ("   ", PREFIJO, AHORA),
        (HASH, "  ", AHORA),
        (HASH, PREFIJO, ""),
        (HASH, PREFIJO, "ayer por la tarde"),
        (HASH, PREFIJO, "2026-02-30T10:00:00+01:00"),
    ] {
        assert!(
            agentes::crear_agente(almacen.conexion(), "claude", "", hash, prefijo, ahora).is_err(),
            "{hash:?} {prefijo:?} {ahora:?}"
        );
    }
    assert_eq!(contar(&almacen, "AGENTES"), 0);
}

#[test]
fn el_nombre_de_una_ficha_existente_o_retirada_no_se_reutiliza() {
    let almacen = almacen();
    let id = agente(&almacen, "claude");
    let error = agentes::crear_agente(
        almacen.conexion(),
        "claude",
        "",
        HASH_OTRO,
        PREFIJO_OTRO,
        AHORA,
    )
    .unwrap_err();
    assert!(
        error.to_string().contains("ya existe un agente"),
        "mensaje claro en castellano: {error}"
    );
    // La ficha original no se tocó.
    assert_eq!(
        agentes::obtener_agente(almacen.conexion(), id)
            .unwrap()
            .unwrap()
            .clave_hash,
        HASH
    );

    assert!(agentes::retirar_agente(almacen.conexion(), id, AHORA).unwrap());
    let error = agentes::crear_agente(
        almacen.conexion(),
        "claude",
        "",
        HASH_OTRO,
        PREFIJO_OTRO,
        AHORA,
    )
    .unwrap_err();
    let mensaje = error.to_string();
    assert!(
        mensaje.contains("retirada") && mensaje.contains("no se reutiliza"),
        "dice que es de una ficha retirada: {mensaje}"
    );
    assert_eq!(contar(&almacen, "AGENTES"), 1);
    // Otro nombre sí.
    agente(&almacen, "claude-2");
    assert_eq!(contar(&almacen, "AGENTES"), 2);
}

#[test]
fn rehacer_la_clave_sustituye_la_huella_y_el_prefijo_y_nada_mas() {
    let almacen = almacen();
    let id =
        agentes::crear_agente(almacen.conexion(), "claude", "nota", HASH, PREFIJO, AHORA).unwrap();
    let despues = "2026-12-06T09:30:00+01:00";
    assert!(
        agentes::cambiar_clave(almacen.conexion(), id, HASH_OTRO, PREFIJO_OTRO, despues).unwrap()
    );
    let ficha = agentes::obtener_agente(almacen.conexion(), id)
        .unwrap()
        .unwrap();
    assert_eq!(ficha.clave_hash, HASH_OTRO, "la anterior deja de valer");
    assert_eq!(ficha.clave_prefijo, PREFIJO_OTRO);
    assert_eq!(ficha.clave_cambiada_en, despues);
    assert_eq!(ficha.creado_en, AHORA, "la creación no cambia");
    assert_eq!(ficha.nombre, "claude");
    assert_eq!(ficha.nota, "nota");
    assert_eq!(ficha.retirado_en, None);

    // Una ficha que no existe, una huella vacía y un reloj roto no cambian nada.
    assert!(!agentes::cambiar_clave(almacen.conexion(), id + 50, HASH, PREFIJO, despues).unwrap());
    assert!(agentes::cambiar_clave(almacen.conexion(), id, "", PREFIJO, despues).is_err());
    assert!(agentes::cambiar_clave(almacen.conexion(), id, HASH, "", despues).is_err());
    assert!(agentes::cambiar_clave(almacen.conexion(), id, HASH, PREFIJO, "nunca").is_err());
    assert_eq!(
        agentes::obtener_agente(almacen.conexion(), id)
            .unwrap()
            .unwrap(),
        ficha
    );
}

#[test]
fn una_ficha_retirada_es_final_sin_permisos_ni_cambio_de_clave() {
    let almacen = almacen();
    let host = crear_host(&almacen, "web-01");
    let id = agente(&almacen, "claude");
    let permiso_id = permiso_a_host(&almacen, id, host, 8, AHORA);

    let retirada = "2026-12-05T11:00:00+01:00";
    assert!(agentes::retirar_agente(almacen.conexion(), id, retirada).unwrap());
    let ficha = agentes::obtener_agente(almacen.conexion(), id)
        .unwrap()
        .unwrap();
    assert_eq!(ficha.retirado_en.as_deref(), Some(retirada));
    assert!(ficha.esta_retirada());

    // Retirarla otra vez no hace nada (y no cambia la fecha).
    assert!(!agentes::retirar_agente(almacen.conexion(), id, "2026-12-09T00:00:00+01:00").unwrap());
    assert_eq!(
        agentes::obtener_agente(almacen.conexion(), id)
            .unwrap()
            .unwrap()
            .retirado_en
            .as_deref(),
        Some(retirada)
    );
    // Una ficha que no existe tampoco.
    assert!(!agentes::retirar_agente(almacen.conexion(), id + 50, AHORA).unwrap());

    // Sin cambio de clave.
    assert!(
        !agentes::cambiar_clave(almacen.conexion(), id, HASH_OTRO, PREFIJO_OTRO, retirada).unwrap()
    );
    let ficha = agentes::obtener_agente(almacen.conexion(), id)
        .unwrap()
        .unwrap();
    assert_eq!(ficha.clave_hash, HASH);
    assert_eq!(ficha.clave_prefijo, PREFIJO);

    // Sin permisos nuevos.
    let error = agentes::dar_permiso(
        almacen.conexion(),
        id,
        NivelAgente::Mirar,
        false,
        &[DestinoPermiso::Host(host)],
        1,
        retirada,
    )
    .unwrap_err();
    assert!(error.to_string().contains("retirada"), "{error}");
    // Ni renovar el que tenía.
    assert!(!agentes::renovar_permiso(almacen.conexion(), permiso_id, 8, retirada).unwrap());
    assert_eq!(contar(&almacen, "PERMISOS_AGENTE"), 1);

    // La ficha sigue listada (las retiradas se ven) y nadie la borra.
    let todas = agentes::listar_agentes(almacen.conexion()).unwrap();
    assert_eq!(todas.len(), 1);
    assert!(todas[0].esta_retirada());
    let borrado = almacen
        .conexion()
        .execute("DELETE FROM AGENTES WHERE id = ?1", [id]);
    assert!(
        borrado.is_err(),
        "con permisos colgando, la base no deja borrar la ficha"
    );
}

#[test]
fn listar_agentes_trae_todas_por_id_retiradas_incluidas() {
    let almacen = almacen();
    let a = agente(&almacen, "alfa");
    let b = agente(&almacen, "beta");
    let c = agente(&almacen, "gamma");
    agentes::retirar_agente(almacen.conexion(), b, AHORA).unwrap();
    let lista = agentes::listar_agentes(almacen.conexion()).unwrap();
    assert_eq!(
        lista.iter().map(|ficha| ficha.id).collect::<Vec<_>>(),
        vec![a, b, c]
    );
    assert_eq!(
        lista
            .iter()
            .map(|ficha| ficha.esta_retirada())
            .collect::<Vec<_>>(),
        vec![false, true, false]
    );
}

// ----------------------------------------------------------------------- permisos

#[test]
fn un_permiso_con_varios_destinos_se_guarda_entero_y_en_orden() {
    let almacen = almacen();
    let host = crear_host(&almacen, "web-01");
    let grupo = almacen.crear_grupo("produccion").unwrap();
    let id = agente(&almacen, "claude");
    let permiso_id = agentes::dar_permiso(
        almacen.conexion(),
        id,
        NivelAgente::Operar,
        true,
        &[
            DestinoPermiso::Host(host),
            DestinoPermiso::Grupo(grupo),
            DestinoPermiso::Etiqueta("  Prod ".to_string()),
        ],
        8,
        AHORA,
    )
    .unwrap();
    let guardado = permiso(&almacen, permiso_id);
    assert_eq!(guardado.id, permiso_id);
    assert_eq!(guardado.agente_id, id);
    assert_eq!(guardado.nivel, NivelAgente::Operar);
    assert!(guardado.sensibles);
    assert_eq!(guardado.creado_en, AHORA);
    assert_eq!(guardado.caduca_en, "2026-12-05T18:00:00+01:00");
    assert_eq!(guardado.renovado_en, None);
    assert_eq!(guardado.retirado_en, None);
    assert_eq!(guardado.retirado_por, None);
    assert_eq!(
        guardado.destinos,
        vec![
            DestinoPermiso::Host(host),
            DestinoPermiso::Grupo(grupo),
            DestinoPermiso::Etiqueta("prod".to_string()),
        ]
    );
    assert!(guardado.vigente(AHORA));
    assert!(!guardado.esta_retirado());
    assert_eq!(
        agentes::listar_permisos(almacen.conexion(), id).unwrap(),
        vec![guardado.clone()]
    );
    // Las filas están donde toca: tres destinos, cada uno con un solo campo.
    assert_eq!(contar(&almacen, "PERMISO_DESTINOS"), 3);
    let con_un_campo: i64 = almacen
        .conexion()
        .query_row(
            "SELECT COUNT(*) FROM PERMISO_DESTINOS WHERE
               (host_id IS NOT NULL) + (grupo_id IS NOT NULL) + (etiqueta IS NOT NULL) = 1",
            [],
            |fila| fila.get(0),
        )
        .unwrap();
    assert_eq!(con_un_campo, 3);
}

#[test]
fn los_tres_niveles_y_sensibles_van_y_vienen() {
    let almacen = almacen();
    let host = crear_host(&almacen, "web-01");
    let id = agente(&almacen, "claude");
    for (nivel, sensibles) in [
        (NivelAgente::Mirar, false),
        (NivelAgente::Operar, true),
        (NivelAgente::Shell, false),
    ] {
        let permiso_id = agentes::dar_permiso(
            almacen.conexion(),
            id,
            nivel,
            sensibles,
            &[DestinoPermiso::Host(host)],
            1,
            AHORA,
        )
        .unwrap();
        let leido = permiso(&almacen, permiso_id);
        assert_eq!(leido.nivel, nivel);
        assert_eq!(leido.sensibles, sensibles);
    }
    let todos = agentes::listar_permisos(almacen.conexion(), id).unwrap();
    assert_eq!(
        todos.iter().map(|p| p.nivel.rango()).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
    // El nivel efectivo es el mayor.
    assert_eq!(
        todos.iter().map(|p| p.nivel).max(),
        Some(NivelAgente::Shell)
    );
}

#[test]
fn dar_un_permiso_repetido_o_mal_formado_se_normaliza_o_se_rechaza_entero() {
    let almacen = almacen();
    let host = crear_host(&almacen, "web-01");
    let id = agente(&almacen, "claude");

    // Los destinos repetidos (también por mayúsculas) se juntan.
    let permiso_id = agentes::dar_permiso(
        almacen.conexion(),
        id,
        NivelAgente::Mirar,
        false,
        &[
            DestinoPermiso::Host(host),
            DestinoPermiso::Host(host),
            DestinoPermiso::Etiqueta("PROD".to_string()),
            DestinoPermiso::Etiqueta(" prod".to_string()),
        ],
        1,
        AHORA,
    )
    .unwrap();
    assert_eq!(
        permiso(&almacen, permiso_id).destinos,
        vec![
            DestinoPermiso::Host(host),
            DestinoPermiso::Etiqueta("prod".to_string()),
        ]
    );
    assert_eq!(contar(&almacen, "PERMISO_DESTINOS"), 2);

    // Lo que no vale no deja nada a medias: ni permiso ni destinos.
    let permisos_antes = contar(&almacen, "PERMISOS_AGENTE");
    let destinos_antes = contar(&almacen, "PERMISO_DESTINOS");
    let enorme = "x".repeat(1_000_000);
    let casos: Vec<(&str, Vec<DestinoPermiso>, u32)> = vec![
        ("sin destinos", vec![], 1),
        ("host que no existe", vec![DestinoPermiso::Host(9_999)], 1),
        (
            "el bueno y uno que no existe",
            vec![DestinoPermiso::Host(host), DestinoPermiso::Host(9_999)],
            1,
        ),
        ("grupo que no existe", vec![DestinoPermiso::Grupo(9_999)], 1),
        ("host negativo", vec![DestinoPermiso::Host(-1)], 1),
        (
            "etiqueta vacía",
            vec![DestinoPermiso::Etiqueta("   ".to_string())],
            1,
        ),
        (
            "el bueno y una etiqueta vacía",
            vec![
                DestinoPermiso::Host(host),
                DestinoPermiso::Etiqueta(String::new()),
            ],
            1,
        ),
        ("etiqueta enorme", vec![DestinoPermiso::Etiqueta(enorme)], 1),
        ("duración cero", vec![DestinoPermiso::Host(host)], 0),
        (
            "duración pasada",
            vec![DestinoPermiso::Host(host)],
            DURACION_MAX_HORAS + 1,
        ),
        (
            "duración enorme",
            vec![DestinoPermiso::Host(host)],
            u32::MAX,
        ),
    ];
    for (motivo, destinos, horas) in casos {
        let resultado = agentes::dar_permiso(
            almacen.conexion(),
            id,
            NivelAgente::Mirar,
            false,
            &destinos,
            horas,
            AHORA,
        );
        assert!(resultado.is_err(), "{motivo}");
    }
    // Un agente que no existe, y un reloj roto.
    for (agente_id, ahora) in [(id + 99, AHORA), (id, "cuando sea"), (id, "")] {
        assert!(agentes::dar_permiso(
            almacen.conexion(),
            agente_id,
            NivelAgente::Mirar,
            false,
            &[DestinoPermiso::Host(host)],
            1,
            ahora,
        )
        .is_err());
    }
    assert_eq!(contar(&almacen, "PERMISOS_AGENTE"), permisos_antes);
    assert_eq!(contar(&almacen, "PERMISO_DESTINOS"), destinos_antes);

    // Los límites de la duración sí valen.
    for horas in [1, 8, 24, DURACION_MAX_HORAS] {
        permiso_a_host(&almacen, id, host, horas, AHORA);
    }
}

#[test]
fn un_permiso_caducado_no_es_vigente_pero_se_sigue_listando() {
    let almacen = almacen();
    let host = crear_host(&almacen, "web-01");
    let id = agente(&almacen, "claude");
    let permiso_id = permiso_a_host(&almacen, id, host, 1, AHORA);
    let vigentes = |ahora: &str| agentes::permisos_vigentes(almacen.conexion(), id, ahora).unwrap();

    assert_eq!(vigentes(AHORA).len(), 1);
    assert_eq!(vigentes("2026-12-05T10:59:59+01:00").len(), 1);
    // La caducidad exacta ya no autoriza (`caduca_en > ahora`).
    assert!(vigentes("2026-12-05T11:00:00+01:00").is_empty());
    assert!(vigentes("2026-12-05T11:00:01+01:00").is_empty());
    assert!(vigentes("2027-01-01T00:00:00+01:00").is_empty());
    // Un permiso que se da en el futuro cuenta como vigente desde antes: no hay
    // fecha de inicio, solo de caducidad.
    assert_eq!(vigentes("2026-01-01T00:00:00+01:00").len(), 1);

    // Se compara el instante, no el texto: las 10:00 UTC son las 11:00 en
    // +01:00 (la caducidad), y un minuto antes todavía vale.
    assert!(vigentes("2026-12-05T10:00:00Z").is_empty());
    assert_eq!(vigentes("2026-12-05T09:59:00Z").len(), 1);

    // Sigue en la lista completa, caducado: la vista lo enseña.
    let todos = agentes::listar_permisos(almacen.conexion(), id).unwrap();
    assert_eq!(todos.len(), 1);
    assert!(!todos[0].vigente("2026-12-05T12:00:00+01:00"));
    assert!(!todos[0].esta_retirado());
    assert_eq!(todos[0].id, permiso_id);

    // Un reloj roto es un error, no «ningún permiso».
    assert!(agentes::permisos_vigentes(almacen.conexion(), id, "mañana").is_err());
    assert!(agentes::permisos_vigentes(almacen.conexion(), id, "").is_err());
}

#[test]
fn un_cambio_de_hora_no_engana_la_comparacion_de_fechas() {
    let almacen = almacen();
    let host = crear_host(&almacen, "web-01");
    let id = agente(&almacen, "claude");
    // El 25 oct 2026 se retrasa el reloj en Europa: las 02:30+02:00 (00:30 UTC)
    // más una hora caducan a las 03:30+02:00 (01:30 UTC).
    permiso_a_host(&almacen, id, host, 1, "2026-10-25T02:30:00+02:00");
    // 02:40+01:00 son las 01:40 UTC: ya caducó, aunque «02:40» < «03:30» como
    // texto.
    assert!(
        agentes::permisos_vigentes(almacen.conexion(), id, "2026-10-25T02:40:00+01:00")
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        agentes::permisos_vigentes(almacen.conexion(), id, "2026-10-25T02:50:00+02:00")
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn renovar_un_caducado_lo_deja_vigente_y_anota_la_renovacion() {
    let almacen = almacen();
    let host = crear_host(&almacen, "web-01");
    let id = agente(&almacen, "claude");
    let permiso_id = permiso_a_host(&almacen, id, host, 1, "2026-12-05T07:00:00+01:00");
    assert!(
        agentes::permisos_vigentes(almacen.conexion(), id, AHORA)
            .unwrap()
            .is_empty(),
        "caducó a las 08:00"
    );

    assert!(agentes::renovar_permiso(almacen.conexion(), permiso_id, 8, AHORA).unwrap());
    let renovado = permiso(&almacen, permiso_id);
    assert_eq!(renovado.caduca_en, "2026-12-05T18:00:00+01:00");
    assert_eq!(renovado.renovado_en.as_deref(), Some(AHORA));
    assert_eq!(renovado.creado_en, "2026-12-05T07:00:00+01:00");
    assert_eq!(renovado.retirado_en, None);
    assert!(renovado.vigente(AHORA));
    assert_eq!(
        agentes::permisos_vigentes(almacen.conexion(), id, AHORA)
            .unwrap()
            .len(),
        1
    );
    // Lo demás no cambia.
    assert_eq!(renovado.nivel, NivelAgente::Mirar);
    assert_eq!(renovado.destinos, vec![DestinoPermiso::Host(host)]);

    // Renovar es «ahora + duración», no «caducidad + duración»: se puede acortar.
    assert!(agentes::renovar_permiso(almacen.conexion(), permiso_id, 1, AHORA).unwrap());
    assert_eq!(
        permiso(&almacen, permiso_id).caduca_en,
        "2026-12-05T11:00:00+01:00"
    );

    // Lo que no vale no toca nada.
    let antes = permiso(&almacen, permiso_id);
    for horas in [0, DURACION_MAX_HORAS + 1, u32::MAX] {
        assert!(agentes::renovar_permiso(almacen.conexion(), permiso_id, horas, AHORA).is_err());
    }
    assert!(agentes::renovar_permiso(almacen.conexion(), permiso_id, 8, "nunca").is_err());
    assert!(!agentes::renovar_permiso(almacen.conexion(), permiso_id + 50, 8, AHORA).unwrap());
    assert_eq!(permiso(&almacen, permiso_id), antes);
}

#[test]
fn retirar_un_permiso_es_final_y_no_se_renueva() {
    let almacen = almacen();
    let host = crear_host(&almacen, "web-01");
    let id = agente(&almacen, "claude");
    let permiso_id = permiso_a_host(&almacen, id, host, 8, AHORA);
    let otro = permiso_a_host(&almacen, id, host, 8, AHORA);

    let retirado_en = "2026-12-05T10:30:00+01:00";
    assert!(
        agentes::retirar_permiso(almacen.conexion(), permiso_id, "usuario", retirado_en).unwrap()
    );
    let leido = permiso(&almacen, permiso_id);
    assert_eq!(leido.retirado_en.as_deref(), Some(retirado_en));
    assert_eq!(leido.retirado_por.as_deref(), Some("usuario"));
    assert!(leido.esta_retirado());
    assert!(
        !leido.vigente(AHORA),
        "retirado no autoriza aunque no caduque"
    );
    // El otro sigue.
    assert_eq!(
        agentes::permisos_vigentes(almacen.conexion(), id, AHORA)
            .unwrap()
            .iter()
            .map(|p| p.id)
            .collect::<Vec<_>>(),
        vec![otro]
    );

    // Final: no se vuelve a retirar (ni cambia quién ni cuándo) ni se renueva.
    assert!(!agentes::retirar_permiso(
        almacen.conexion(),
        permiso_id,
        "corte",
        "2026-12-06T00:00:00+01:00"
    )
    .unwrap());
    assert!(!agentes::renovar_permiso(almacen.conexion(), permiso_id, 24, AHORA).unwrap());
    let despues = permiso(&almacen, permiso_id);
    assert_eq!(despues, leido);
    assert_eq!(despues.renovado_en, None);

    // «por» solo vale «usuario» o «corte»; un permiso que no existe es `false`.
    for malo in ["", "root", "Usuario", "CORTE", "usuario ", "x"] {
        assert!(
            agentes::retirar_permiso(almacen.conexion(), otro, malo, AHORA).is_err(),
            "{malo:?}"
        );
    }
    assert!(!permiso(&almacen, otro).esta_retirado());
    assert!(!agentes::retirar_permiso(almacen.conexion(), otro + 99, "usuario", AHORA).unwrap());
    assert!(agentes::retirar_permiso(almacen.conexion(), otro, "usuario", "ya mismo").is_err());
    assert!(!permiso(&almacen, otro).esta_retirado());
}

#[test]
fn cortar_retira_los_vigentes_con_corte_y_cuenta_solo_esos() {
    let almacen = almacen();
    let host = crear_host(&almacen, "web-01");
    let a = agente(&almacen, "alfa");
    let b = agente(&almacen, "beta");
    let vigente_a = permiso_a_host(&almacen, a, host, 8, AHORA);
    let vigente_b = permiso_a_host(&almacen, b, host, 24, AHORA);
    // Caducó a las 08:00.
    let caducado = permiso_a_host(&almacen, a, host, 1, "2026-12-05T07:00:00+01:00");
    // Ya lo retiró el usuario.
    let retirado = permiso_a_host(&almacen, b, host, 8, AHORA);
    let por_el_usuario = "2026-12-05T09:30:00+01:00";
    agentes::retirar_permiso(almacen.conexion(), retirado, "usuario", por_el_usuario).unwrap();

    let corte = "2026-12-05T10:15:00+01:00";
    assert_eq!(
        agentes::cortar_permisos(almacen.conexion(), corte).unwrap(),
        2
    );
    for id in [vigente_a, vigente_b] {
        let cortado = permiso(&almacen, id);
        assert_eq!(cortado.retirado_por.as_deref(), Some("corte"));
        assert_eq!(cortado.retirado_en.as_deref(), Some(corte));
        assert!(!cortado.vigente(AHORA));
    }
    // El caducado no se toca: ya no autorizaba nada.
    let intacto = permiso(&almacen, caducado);
    assert_eq!(intacto.retirado_en, None);
    assert_eq!(intacto.retirado_por, None);
    // El que retiró el usuario conserva quién y cuándo.
    let del_usuario = permiso(&almacen, retirado);
    assert_eq!(del_usuario.retirado_por.as_deref(), Some("usuario"));
    assert_eq!(del_usuario.retirado_en.as_deref(), Some(por_el_usuario));
    // Ya no queda ninguno vigente.
    for agente_id in [a, b] {
        assert!(
            agentes::permisos_vigentes(almacen.conexion(), agente_id, AHORA)
                .unwrap()
                .is_empty()
        );
    }
    // Cortar otra vez no encuentra nada, y con un reloj roto es un error que
    // no retira nada.
    assert_eq!(
        agentes::cortar_permisos(almacen.conexion(), corte).unwrap(),
        0
    );
    let nuevo = permiso_a_host(&almacen, a, host, 8, AHORA);
    assert!(agentes::cortar_permisos(almacen.conexion(), "algún día").is_err());
    assert!(permiso(&almacen, nuevo).vigente(AHORA));
    assert_eq!(
        agentes::cortar_permisos(almacen.conexion(), AHORA).unwrap(),
        1
    );
}

#[test]
fn cortar_sin_ningun_permiso_cuenta_cero() {
    let almacen = almacen();
    assert_eq!(
        agentes::cortar_permisos(almacen.conexion(), AHORA).unwrap(),
        0
    );
    agente(&almacen, "claude");
    assert_eq!(
        agentes::cortar_permisos(almacen.conexion(), AHORA).unwrap(),
        0
    );
}

// ------------------------------------------------- cascada, etiquetas y unicidad

#[test]
fn al_borrar_un_host_su_destino_cae_y_el_permiso_sigue_existiendo() {
    let almacen = almacen();
    let web = crear_host(&almacen, "web-01");
    let demo = crear_host(&almacen, "demo-01");
    let id = agente(&almacen, "claude");
    let con_varios = agentes::dar_permiso(
        almacen.conexion(),
        id,
        NivelAgente::Mirar,
        false,
        &[
            DestinoPermiso::Host(web),
            DestinoPermiso::Host(demo),
            DestinoPermiso::Etiqueta("prod".to_string()),
        ],
        8,
        AHORA,
    )
    .unwrap();
    let solo_web = permiso_a_host(&almacen, id, web, 8, AHORA);

    almacen.borrar_host(web).unwrap();
    assert_eq!(
        permiso(&almacen, con_varios).destinos,
        vec![
            DestinoPermiso::Host(demo),
            DestinoPermiso::Etiqueta("prod".to_string()),
        ]
    );
    // El que solo tenía ese host se queda «sin destinos»: existe, está vigente
    // y no cubre nada.
    let sin_destinos = permiso(&almacen, solo_web);
    assert!(sin_destinos.destinos.is_empty());
    assert!(sin_destinos.vigente(AHORA));
    assert_eq!(
        agentes::listar_permisos(almacen.conexion(), id)
            .unwrap()
            .len(),
        2
    );
    assert_eq!(contar(&almacen, "PERMISO_DESTINOS"), 2);

    almacen.borrar_host(demo).unwrap();
    assert_eq!(
        permiso(&almacen, con_varios).destinos,
        vec![DestinoPermiso::Etiqueta("prod".to_string())]
    );
}

#[test]
fn al_borrar_un_grupo_su_destino_cae_y_el_permiso_sigue_existiendo() {
    let almacen = almacen();
    let grupo = almacen.crear_grupo("produccion").unwrap();
    let otro_grupo = almacen.crear_grupo("staging").unwrap();
    crear_host_con(&almacen, "web-01", Some(grupo), &[]);
    let id = agente(&almacen, "claude");
    let solo_grupo = agentes::dar_permiso(
        almacen.conexion(),
        id,
        NivelAgente::Operar,
        false,
        &[DestinoPermiso::Grupo(grupo)],
        8,
        AHORA,
    )
    .unwrap();
    let dos_grupos = agentes::dar_permiso(
        almacen.conexion(),
        id,
        NivelAgente::Mirar,
        false,
        &[
            DestinoPermiso::Grupo(grupo),
            DestinoPermiso::Grupo(otro_grupo),
        ],
        8,
        AHORA,
    )
    .unwrap();

    almacen.borrar_grupo(grupo).unwrap();
    assert!(permiso(&almacen, solo_grupo).destinos.is_empty());
    assert_eq!(
        permiso(&almacen, dos_grupos).destinos,
        vec![DestinoPermiso::Grupo(otro_grupo)]
    );
    assert_eq!(contar(&almacen, "PERMISOS_AGENTE"), 2);
    assert_eq!(contar(&almacen, "PERMISO_DESTINOS"), 1);
}

#[test]
fn la_etiqueta_se_guarda_normalizada_y_sobrevive_a_quedarse_sin_hosts() {
    let almacen = almacen();
    let host = crear_host_con(&almacen, "web-01", None, &["prod"]);
    let id = agente(&almacen, "claude");
    let permiso_id = agentes::dar_permiso(
        almacen.conexion(),
        id,
        NivelAgente::Mirar,
        false,
        &[
            DestinoPermiso::Etiqueta("  PROD\t".to_string()),
            DestinoPermiso::Etiqueta("Ñandú".to_string()),
        ],
        8,
        AHORA,
    )
    .unwrap();
    // Guardada en minúsculas y recortada, tal cual la comparan los hosts.
    let guardadas: Vec<String> = almacen
        .conexion()
        .prepare("SELECT etiqueta FROM PERMISO_DESTINOS ORDER BY id")
        .unwrap()
        .query_map([], |fila| fila.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(guardadas, vec!["prod", "ñandú"]);

    // El host pierde la etiqueta y la etiqueta deja de existir en el inventario
    // (se limpian las huérfanas): el destino por nombre sigue ahí.
    almacen
        .actualizar_host(
            host,
            &DatosHost {
                nombre: "web-01".to_string(),
                direccion: "192.0.2.10".to_string(),
                usuario: Some("usuario".to_string()),
                etiquetas: Vec::new(),
                ..DatosHost::default()
            },
        )
        .unwrap();
    assert!(almacen
        .listar_etiquetas()
        .unwrap()
        .iter()
        .all(|etiqueta| etiqueta.nombre != "prod"));
    assert_eq!(
        permiso(&almacen, permiso_id).destinos,
        vec![
            DestinoPermiso::Etiqueta("prod".to_string()),
            DestinoPermiso::Etiqueta("ñandú".to_string()),
        ]
    );
    // Y también si el host se borra.
    almacen.borrar_host(host).unwrap();
    assert_eq!(permiso(&almacen, permiso_id).destinos.len(), 2);
}

#[test]
fn un_texto_de_ataque_en_una_etiqueta_es_solo_texto() {
    let almacen = almacen();
    let id = agente(&almacen, "claude");
    let ataque = "x'); DROP TABLE AGENTES; --";
    let permiso_id = agentes::dar_permiso(
        almacen.conexion(),
        id,
        NivelAgente::Mirar,
        false,
        &[DestinoPermiso::Etiqueta(ataque.to_string())],
        1,
        AHORA,
    )
    .unwrap();
    assert_eq!(
        permiso(&almacen, permiso_id).destinos,
        vec![DestinoPermiso::Etiqueta(ataque.to_lowercase())]
    );
    assert_eq!(contar(&almacen, "AGENTES"), 1, "la tabla sigue ahí");
}

#[test]
fn los_indices_unicos_impiden_repetir_un_destino_pero_no_los_campos_nulos() {
    let almacen = almacen();
    let host = crear_host(&almacen, "web-01");
    let grupo = almacen.crear_grupo("produccion").unwrap();
    let id = agente(&almacen, "claude");
    let permiso_id = permiso_a_host(&almacen, id, host, 1, AHORA);
    // Otro permiso, sin destinos todavía.
    let otro_permiso = permiso_crudo(
        &almacen,
        id,
        &"mirar",
        &0,
        AHORA,
        "2026-12-05T11:00:00+01:00",
        None,
        None,
    );

    // El host ya está en el permiso: repetirlo choca.
    assert!(destino_crudo(&almacen, permiso_id, Some(host), None, None).is_err());
    // El mismo destino en otro permiso es otra cosa.
    assert!(destino_crudo(&almacen, otro_permiso, Some(host), None, None).is_ok());
    assert_eq!(contar(&almacen, "PERMISO_DESTINOS"), 2);
    // Grupo y etiqueta: la primera vez entran, la segunda chocan.
    assert!(destino_crudo(&almacen, permiso_id, None, Some(grupo), None).is_ok());
    assert!(destino_crudo(&almacen, permiso_id, None, Some(grupo), None).is_err());
    assert!(destino_crudo(&almacen, permiso_id, None, None, Some("prod")).is_ok());
    assert!(destino_crudo(&almacen, permiso_id, None, None, Some("prod")).is_err());
    // Los NULL no cuentan como repetidos: varios destinos de otro tipo conviven.
    assert!(destino_crudo(&almacen, permiso_id, None, None, Some("staging")).is_ok());
}

#[test]
fn no_se_puede_borrar_una_ficha_con_permisos() {
    let almacen = almacen();
    let host = crear_host(&almacen, "web-01");
    let id = agente(&almacen, "claude");
    permiso_a_host(&almacen, id, host, 1, AHORA);
    assert!(almacen
        .conexion()
        .execute("DELETE FROM AGENTES WHERE id = ?1", [id])
        .is_err());
    assert_eq!(contar(&almacen, "AGENTES"), 1);
}

#[test]
fn los_permisos_de_otro_agente_no_se_mezclan() {
    let almacen = almacen();
    let host = crear_host(&almacen, "web-01");
    let a = agente(&almacen, "alfa");
    let b = agente(&almacen, "beta");
    let de_a = permiso_a_host(&almacen, a, host, 8, AHORA);
    let de_b = permiso_a_host(&almacen, b, host, 8, AHORA);
    assert_eq!(
        agentes::listar_permisos(almacen.conexion(), a)
            .unwrap()
            .iter()
            .map(|p| p.id)
            .collect::<Vec<_>>(),
        vec![de_a]
    );
    assert_eq!(
        agentes::permisos_vigentes(almacen.conexion(), b, AHORA)
            .unwrap()
            .iter()
            .map(|p| p.id)
            .collect::<Vec<_>>(),
        vec![de_b]
    );
    assert!(agentes::listar_permisos(almacen.conexion(), 9_999)
        .unwrap()
        .is_empty());
    assert!(agentes::obtener_permiso(almacen.conexion(), 9_999)
        .unwrap()
        .is_none());
}

// ----------------------------------------------------------- lectura tolerante

#[test]
fn las_fichas_ilegibles_se_saltan_sin_panico_y_sin_dejar_sin_listar_a_las_demas() {
    let almacen = almacen();
    let buena = agente(&almacen, "buena");
    let fechas = ("2026-12-05T10:00:00+01:00", "2026-12-05T10:00:00+01:00");
    let malas = [
        // El nombre no cumple el formato.
        agente_crudo(&almacen, "Mal Nombre", "", HASH, PREFIJO, fechas, None),
        agente_crudo(&almacen, "", "", HASH, PREFIJO, fechas, None),
        agente_crudo(&almacen, &"z".repeat(100), "", HASH, PREFIJO, fechas, None),
        // Sin huella o sin prefijo: no podría autenticar a nadie.
        agente_crudo(&almacen, "sin-huella", "", "", PREFIJO, fechas, None),
        agente_crudo(&almacen, "sin-prefijo", "", HASH, "  ", fechas, None),
        // Fechas vacías.
        agente_crudo(
            &almacen,
            "sin-fecha",
            "",
            HASH,
            PREFIJO,
            ("", fechas.1),
            None,
        ),
        agente_crudo(
            &almacen,
            "sin-alta",
            "",
            HASH,
            PREFIJO,
            (fechas.0, ""),
            None,
        ),
        // Retirada con la fecha vacía: no se sabe si vale, así que no se usa.
        agente_crudo(
            &almacen,
            "retirada-rota",
            "",
            HASH,
            PREFIJO,
            fechas,
            Some(""),
        ),
    ];
    // Una columna con otro tipo (un blob donde va el texto).
    almacen
        .conexion()
        .execute(
            "INSERT INTO AGENTES (nombre, nota, clave_hash, clave_prefijo, clave_cambiada_en, \
             creado_en) VALUES ('blob', '', x'00ff', 'magi_ag_xxxx', ?1, ?1)",
            [AHORA],
        )
        .unwrap();
    let blob = almacen.conexion().last_insert_rowid();

    let lista = agentes::listar_agentes(almacen.conexion()).unwrap();
    assert_eq!(
        lista.iter().map(|ficha| ficha.id).collect::<Vec<_>>(),
        vec![buena],
        "solo la buena"
    );
    for id in malas.iter().copied().chain([blob]) {
        assert!(
            agentes::obtener_agente(almacen.conexion(), id)
                .unwrap()
                .is_none(),
            "la ficha {id} es ilegible"
        );
    }
    assert!(agentes::agente_por_nombre(almacen.conexion(), "sin-huella")
        .unwrap()
        .is_none());
    // Y se puede seguir trabajando con la buena.
    assert!(
        agentes::cambiar_clave(almacen.conexion(), buena, HASH_OTRO, PREFIJO_OTRO, AHORA).unwrap()
    );
}

#[test]
fn una_nota_demasiado_larga_en_la_base_se_recorta_y_no_tira_la_ficha() {
    let almacen = almacen();
    let fechas = (AHORA, AHORA);
    let id = agente_crudo(
        &almacen,
        "nota-larga",
        &"ñ".repeat(NOTA_MAX_CARACTERES * 5),
        HASH,
        PREFIJO,
        fechas,
        None,
    );
    let ficha = agentes::obtener_agente(almacen.conexion(), id)
        .unwrap()
        .expect("la ficha se lee");
    assert_eq!(ficha.nota.chars().count(), NOTA_MAX_CARACTERES);
}

#[test]
fn los_permisos_ilegibles_se_saltan_y_los_buenos_siguen() {
    let almacen = almacen();
    let host = crear_host(&almacen, "web-01");
    let id = agente(&almacen, "claude");
    let bueno = permiso_a_host(&almacen, id, host, 8, AHORA);
    let caduca = "2026-12-05T18:00:00+01:00";

    let ilegibles = [
        // Nivel desconocido (también «root», «MIRAR» y vacío).
        permiso_crudo(&almacen, id, &"root", &0, AHORA, caduca, None, None),
        permiso_crudo(&almacen, id, &"MIRAR", &0, AHORA, caduca, None, None),
        permiso_crudo(&almacen, id, &"", &0, AHORA, caduca, None, None),
        // «sensibles» que no es 0 ni 1.
        permiso_crudo(&almacen, id, &"mirar", &7, AHORA, caduca, None, None),
        permiso_crudo(&almacen, id, &"mirar", &-1, AHORA, caduca, None, None),
        permiso_crudo(&almacen, id, &"mirar", &"si", AHORA, caduca, None, None),
        // Fechas vacías o que no son fechas.
        permiso_crudo(&almacen, id, &"mirar", &0, "", caduca, None, None),
        permiso_crudo(&almacen, id, &"mirar", &0, AHORA, "", None, None),
        permiso_crudo(&almacen, id, &"mirar", &0, AHORA, "mañana", None, None),
        permiso_crudo(&almacen, id, &"mirar", &0, AHORA, caduca, Some(""), None),
        permiso_crudo(&almacen, id, &"mirar", &0, AHORA, caduca, None, Some("")),
    ];
    // Un nivel que no es texto.
    almacen
        .conexion()
        .execute(
            "INSERT INTO PERMISOS_AGENTE (agente_id, nivel, sensibles, creado_en, caduca_en) \
             VALUES (?1, x'6d6972617200', 0, ?2, ?3)",
            rusqlite::params![id, AHORA, caduca],
        )
        .unwrap();
    let blob = almacen.conexion().last_insert_rowid();

    let todos = agentes::listar_permisos(almacen.conexion(), id).unwrap();
    assert_eq!(
        todos.iter().map(|p| p.id).collect::<Vec<_>>(),
        vec![bueno],
        "solo el bueno"
    );
    let vigentes = agentes::permisos_vigentes(almacen.conexion(), id, AHORA).unwrap();
    assert_eq!(vigentes.len(), 1);
    for ilegible in ilegibles.iter().copied().chain([blob]) {
        assert!(agentes::obtener_permiso(almacen.conexion(), ilegible)
            .unwrap()
            .is_none());
    }
    // Se puede seguir operando con el bueno.
    assert!(agentes::renovar_permiso(almacen.conexion(), bueno, 24, AHORA).unwrap());
    assert!(agentes::retirar_permiso(almacen.conexion(), bueno, "usuario", AHORA).unwrap());
}

#[test]
fn los_destinos_ilegibles_se_saltan_y_el_permiso_conserva_los_buenos() {
    let almacen = almacen();
    let host = crear_host(&almacen, "web-01");
    let demo_1 = crear_host(&almacen, "demo-01");
    let demo_2 = crear_host(&almacen, "demo-02");
    let demo_3 = crear_host(&almacen, "demo-03");
    let grupo = almacen.crear_grupo("produccion").unwrap();
    let otro_grupo = almacen.crear_grupo("staging").unwrap();
    let id = agente(&almacen, "claude");
    let permiso_id = permiso_a_host(&almacen, id, host, 8, AHORA);

    // Una etiqueta sin normalizar, escrita a mano: se lee normalizada. Repetida
    // por mayúsculas, sale una sola vez.
    destino_crudo(&almacen, permiso_id, None, None, Some(" Web ")).unwrap();
    destino_crudo(&almacen, permiso_id, None, None, Some("WEB")).unwrap();
    // Un host y una etiqueta a la vez; un host y un grupo; los tres; ninguno;
    // etiqueta vacía; etiqueta de solo espacios.
    destino_crudo(&almacen, permiso_id, Some(demo_1), None, Some("prod")).unwrap();
    destino_crudo(&almacen, permiso_id, Some(demo_2), Some(grupo), None).unwrap();
    destino_crudo(
        &almacen,
        permiso_id,
        Some(demo_3),
        Some(otro_grupo),
        Some("todo"),
    )
    .unwrap();
    destino_crudo(&almacen, permiso_id, None, None, None).unwrap();
    destino_crudo(&almacen, permiso_id, None, None, Some("")).unwrap();
    destino_crudo(&almacen, permiso_id, None, None, Some("   ")).unwrap();
    // Lo que deja otro proceso con las claves ajenas apagadas: un id de host
    // que no es un número (ilegible) y uno que ya no existe (se lee tal cual:
    // no cubrirá a ningún host).
    almacen
        .conexion()
        .execute_batch("PRAGMA foreign_keys = OFF;")
        .unwrap();
    almacen
        .conexion()
        .execute(
            "INSERT INTO PERMISO_DESTINOS (permiso_id, host_id) VALUES (?1, 'no-es-un-id')",
            [permiso_id],
        )
        .unwrap();
    destino_crudo(&almacen, permiso_id, Some(9_999), None, None).unwrap();
    almacen
        .conexion()
        .execute_batch("PRAGMA foreign_keys = ON;")
        .unwrap();

    let leido = permiso(&almacen, permiso_id);
    assert_eq!(
        leido.destinos,
        vec![
            DestinoPermiso::Host(host),
            DestinoPermiso::Etiqueta("web".to_string()),
            DestinoPermiso::Host(9_999),
        ]
    );
    // El permiso entero se sigue pudiendo listar y usar.
    assert_eq!(
        agentes::permisos_vigentes(almacen.conexion(), id, AHORA)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn un_permiso_ilegible_no_arrastra_a_los_demas_de_su_agente() {
    let almacen = almacen();
    let host = crear_host(&almacen, "web-01");
    let a = agente(&almacen, "alfa");
    let b = agente(&almacen, "beta");
    let de_a = permiso_a_host(&almacen, a, host, 8, AHORA);
    permiso_crudo(
        &almacen,
        b,
        &"admin",
        &0,
        AHORA,
        "2026-12-05T18:00:00+01:00",
        None,
        None,
    );
    let de_b = permiso_a_host(&almacen, b, host, 8, AHORA);
    assert_eq!(
        agentes::listar_permisos(almacen.conexion(), a)
            .unwrap()
            .iter()
            .map(|p| p.id)
            .collect::<Vec<_>>(),
        vec![de_a]
    );
    assert_eq!(
        agentes::listar_permisos(almacen.conexion(), b)
            .unwrap()
            .iter()
            .map(|p| p.id)
            .collect::<Vec<_>>(),
        vec![de_b]
    );
}

#[test]
fn el_corte_retira_los_vigentes_aunque_haya_filas_rotas_en_la_tabla() {
    let almacen = almacen();
    let host = crear_host(&almacen, "web-01");
    let id = agente(&almacen, "claude");
    let bueno = permiso_a_host(&almacen, id, host, 8, AHORA);
    // Una caducidad que no es fecha (no cuenta) y un nivel desconocido con una
    // caducidad válida (cuenta: cortar es del lado seguro).
    permiso_crudo(&almacen, id, &"mirar", &0, AHORA, "mañana", None, None);
    permiso_crudo(
        &almacen,
        id,
        &"root",
        &0,
        AHORA,
        "2026-12-05T18:00:00+01:00",
        None,
        None,
    );
    // Una caducidad guardada como número.
    almacen
        .conexion()
        .execute(
            "INSERT INTO PERMISOS_AGENTE (agente_id, nivel, sensibles, creado_en, caduca_en) \
             VALUES (?1, 'mirar', 0, ?2, x'00')",
            rusqlite::params![id, AHORA],
        )
        .unwrap();
    let cortados = agentes::cortar_permisos(almacen.conexion(), AHORA).unwrap();
    assert_eq!(cortados, 2, "el bueno y el de nivel raro con fecha válida");
    assert!(permiso(&almacen, bueno).esta_retirado());
}

#[test]
fn una_fila_ilegible_avisa_una_sola_vez_y_sin_datos_de_la_fila() {
    let directorio = tempfile::tempdir().unwrap();
    let ruta = directorio.path().join("magi.db");
    let almacen = Almacen::abrir(&ruta, &Equipo::nuevo("pruebas", "linux"), "0.0.0").unwrap();
    let host = crear_host(&almacen, "web-01");
    let id = agente(&almacen, "claude");
    permiso_a_host(&almacen, id, host, 8, AHORA);
    // Datos que no deben aparecer nunca en el log.
    let secreto_hash = "hash-que-no-debe-salir-al-log";
    let secreto_nota = "nota-privada-que-no-debe-salir";
    agente_crudo(
        &almacen,
        "Nombre Roto",
        secreto_nota,
        secreto_hash,
        PREFIJO,
        (AHORA, AHORA),
        None,
    );
    permiso_crudo(
        &almacen,
        id,
        &"nivel-secreto-raro",
        &0,
        AHORA,
        "2026-12-05T18:00:00+01:00",
        None,
        None,
    );
    let permiso_roto = almacen.conexion().last_insert_rowid();
    destino_crudo(&almacen, permiso_roto, None, None, None).unwrap();

    let (lista, avisos) = con_avisos(|| agentes::listar_agentes(almacen.conexion()).unwrap());
    assert_eq!(lista.len(), 1);
    assert_eq!(avisos.len(), 1, "una ficha rota, un aviso: {avisos:?}");
    let (_, avisos) = con_avisos(|| agentes::listar_agentes(almacen.conexion()).unwrap());
    assert!(
        avisos.is_empty(),
        "la misma fila no vuelve a avisar: {avisos:?}"
    );

    let (permisos, avisos) =
        con_avisos(|| agentes::listar_permisos(almacen.conexion(), id).unwrap());
    assert_eq!(permisos.len(), 1);
    assert_eq!(avisos.len(), 1, "un permiso roto, un aviso: {avisos:?}");
    let (_, avisos) = con_avisos(|| {
        agentes::listar_permisos(almacen.conexion(), id).unwrap();
        agentes::permisos_vigentes(almacen.conexion(), id, AHORA).unwrap()
    });
    assert!(avisos.is_empty(), "{avisos:?}");

    // El destino roto cuelga de un permiso ilegible, que no se lee: no avisa
    // por su cuenta. Uno que sí se lee y tiene un destino roto, sí, una vez.
    let permiso_bueno = permiso_a_host(&almacen, id, host, 8, AHORA);
    destino_crudo(&almacen, permiso_bueno, None, None, Some("  ")).unwrap();
    let (_, avisos) = con_avisos(|| agentes::obtener_permiso(almacen.conexion(), permiso_bueno));
    assert_eq!(avisos.len(), 1, "{avisos:?}");
    let (_, avisos) = con_avisos(|| agentes::obtener_permiso(almacen.conexion(), permiso_bueno));
    assert!(avisos.is_empty(), "{avisos:?}");

    // Nada de lo que hay en las filas llegó al log.
    let todos = [
        secreto_hash,
        secreto_nota,
        "Nombre Roto",
        "nivel-secreto-raro",
    ];
    let (_, avisos) = con_avisos(|| {
        // Una base distinta (en memoria) avisa siempre: se ve el texto entero.
        let otra = Almacen::abrir_en_memoria().unwrap();
        agente_crudo(
            &otra,
            "Nombre Roto",
            secreto_nota,
            secreto_hash,
            PREFIJO,
            (AHORA, AHORA),
            None,
        );
        agentes::listar_agentes(otra.conexion()).unwrap();
        agentes::listar_agentes(otra.conexion()).unwrap()
    });
    assert_eq!(avisos.len(), 2, "sin ruta no se recuerda: avisa cada vez");
    for aviso in &avisos {
        for secreto in todos {
            assert!(
                !aviso.contains(secreto),
                "el aviso filtra «{secreto}»: {aviso}"
            );
        }
    }
}

#[test]
fn una_ficha_que_se_arregla_y_se_vuelve_a_romper_avisa_otra_vez() {
    let directorio = tempfile::tempdir().unwrap();
    let ruta = directorio.path().join("magi.db");
    let almacen = Almacen::abrir(&ruta, &Equipo::nuevo("pruebas", "linux"), "0.0.0").unwrap();
    let id = agente_crudo(&almacen, "Roto", "", HASH, PREFIJO, (AHORA, AHORA), None);
    let (_, avisos) = con_avisos(|| agentes::listar_agentes(almacen.conexion()).unwrap());
    assert_eq!(avisos.len(), 1);
    almacen
        .conexion()
        .execute(
            "UPDATE AGENTES SET nombre = 'arreglado' WHERE id = ?1",
            [id],
        )
        .unwrap();
    let (lista, avisos) = con_avisos(|| agentes::listar_agentes(almacen.conexion()).unwrap());
    assert_eq!(lista.len(), 1);
    assert!(avisos.is_empty());
    almacen
        .conexion()
        .execute("UPDATE AGENTES SET nombre = 'Roto' WHERE id = ?1", [id])
        .unwrap();
    let (lista, avisos) = con_avisos(|| agentes::listar_agentes(almacen.conexion()).unwrap());
    assert!(lista.is_empty());
    assert_eq!(avisos.len(), 1, "se rompió otra vez: avisa otra vez");
}

// ---------------------------------------------------------------- envoltorios

#[test]
fn los_envoltorios_del_almacen_hacen_el_flujo_completo_con_el_reloj_real() {
    let almacen = almacen();
    let host = crear_host(&almacen, "web-01");
    let id = almacen
        .crear_agente("claude", "revisión", HASH, PREFIJO)
        .unwrap();
    assert_eq!(almacen.listar_agentes().unwrap().len(), 1);
    assert_eq!(
        almacen.obtener_agente(id).unwrap().unwrap().nombre,
        "claude"
    );
    assert_eq!(almacen.agente_por_nombre("claude").unwrap().unwrap().id, id);
    assert!(almacen.crear_agente("claude", "", HASH, PREFIJO).is_err());

    let uno = almacen
        .dar_permiso_agente(
            id,
            NivelAgente::Operar,
            false,
            &[DestinoPermiso::Host(host)],
            8,
        )
        .unwrap();
    let dos = almacen
        .dar_permiso_agente(
            id,
            NivelAgente::Mirar,
            true,
            &[DestinoPermiso::Etiqueta("Prod".to_string())],
            1,
        )
        .unwrap();
    assert_eq!(almacen.listar_permisos_agente(id).unwrap().len(), 2);
    assert_eq!(almacen.permisos_vigentes_agente(id).unwrap().len(), 2);
    assert_eq!(
        almacen.obtener_permiso_agente(uno).unwrap().unwrap().id,
        uno
    );

    assert!(almacen.renovar_permiso_agente(dos, 24).unwrap());
    assert!(almacen.retirar_permiso_agente(uno).unwrap());
    assert_eq!(
        almacen
            .obtener_permiso_agente(uno)
            .unwrap()
            .unwrap()
            .retirado_por
            .as_deref(),
        Some("usuario")
    );
    assert_eq!(almacen.cortar_permisos_agentes().unwrap(), 1);
    assert!(almacen.permisos_vigentes_agente(id).unwrap().is_empty());

    assert!(almacen
        .cambiar_clave_agente(id, HASH_OTRO, PREFIJO_OTRO)
        .unwrap());
    assert!(almacen.retirar_agente(id).unwrap());
    assert!(!almacen.cambiar_clave_agente(id, HASH, PREFIJO).unwrap());
    assert!(!almacen.retirar_agente(id).unwrap());
    // Las fechas escritas por el reloj real son legibles por el propio módulo.
    let ficha = almacen.obtener_agente(id).unwrap().unwrap();
    assert!(chrono::DateTime::parse_from_rfc3339(&ficha.clave_cambiada_en).is_ok());
    assert!(chrono::DateTime::parse_from_rfc3339(&ficha.retirado_en.unwrap()).is_ok());
}

// -------------------------------------------------------------------- registro

#[test]
fn el_registro_admite_los_nueve_tipos_de_agentes() {
    assert_eq!(
        registro::TIPOS.len(),
        65,
        "56 de antes y los nueve de la Fase 18"
    );
    let nuevos = [
        (registro::AGENTE_CREADO, "agente_creado"),
        (registro::AGENTE_CLAVE_CAMBIADA, "agente_clave_cambiada"),
        (registro::AGENTE_RETIRADO, "agente_retirado"),
        (registro::PERMISO_AGENTE_DADO, "permiso_agente_dado"),
        (registro::PERMISO_AGENTE_RENOVADO, "permiso_agente_renovado"),
        (registro::PERMISO_AGENTE_RETIRADO, "permiso_agente_retirado"),
        (registro::AGENTES_CORTADOS, "agentes_cortados"),
        (registro::AGENTE_ACCION, "agente_accion"),
        (registro::AGENTE_CLAVE_RECHAZADA, "agente_clave_rechazada"),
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
            "claude · magi_ag_AbCd",
            ResultadoRegistro::Ok,
        )
        .unwrap_or_else(|error| panic!("{texto}: {error:#}"));
    }
    assert_eq!(contar(&almacen, "REGISTRO"), 9);
    // Un tipo que no está en la lista sigue rechazándose.
    assert!(registro::anotar(
        almacen.conexion(),
        "agente_inventado",
        None,
        None,
        "",
        ResultadoRegistro::Ok
    )
    .is_err());
    assert_eq!(contar(&almacen, "REGISTRO"), 9);
}

#[test]
fn el_modulo_del_almacen_no_escribe_en_el_registro() {
    let almacen = almacen();
    let host = crear_host(&almacen, "web-01");
    let id = agente(&almacen, "claude");
    let permiso_id = permiso_a_host(&almacen, id, host, 8, AHORA);
    agentes::renovar_permiso(almacen.conexion(), permiso_id, 8, AHORA).unwrap();
    agentes::retirar_permiso(almacen.conexion(), permiso_id, "usuario", AHORA).unwrap();
    agentes::cortar_permisos(almacen.conexion(), AHORA).unwrap();
    agentes::cambiar_clave(almacen.conexion(), id, HASH_OTRO, PREFIJO_OTRO, AHORA).unwrap();
    agentes::retirar_agente(almacen.conexion(), id, AHORA).unwrap();
    assert_eq!(
        contar(&almacen, "REGISTRO"),
        0,
        "lo anotan el cliente y el servidor, cuando el efecto ya se ha producido"
    );
}

// ===================================================================================
// Revisión adversarial de la Fase 18: una prueba de regresión por hallazgo.
// ===================================================================================

fn equipo() -> Equipo {
    Equipo::nuevo("pruebas", "linux")
}

/// Una base en un fichero temporal, abierta por el camino real.
fn base_en_fichero() -> (tempfile::TempDir, std::path::PathBuf, Almacen) {
    let directorio = tempfile::tempdir().unwrap();
    let ruta = directorio.path().join("magi.db");
    let almacen = Almacen::abrir(&ruta, &equipo(), "0.0.0").unwrap();
    (directorio, ruta, almacen)
}

/// Otra conexión a la misma base (otro proceso, a efectos de bloqueos).
fn otra_conexion(ruta: &std::path::Path) -> Almacen {
    Almacen::abrir(ruta, &equipo(), "0.0.0").unwrap()
}

fn sql(almacen: &Almacen, orden: &str) {
    almacen
        .conexion()
        .execute_batch(orden)
        .unwrap_or_else(|error| panic!("{orden}: {error}"));
}

/// Un host de otro tipo que `ssh` (escritorio remoto).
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

// ------------------------------------------------ 1. migración con dos aperturas

#[test]
fn abrir_a_la_vez_una_base_de_la_version_once_migra_una_sola_vez() {
    for ronda in 0..40 {
        let directorio = tempfile::tempdir().unwrap();
        let ruta = directorio.path().join("magi.db");
        {
            let almacen = Almacen::abrir(&ruta, &equipo(), "0.0.0").unwrap();
            // Una base de la 1.6: sin las tablas de la migración 12.
            sql(
                &almacen,
                "DROP TABLE PERMISO_DESTINOS; DROP TABLE PERMISOS_AGENTE; DROP TABLE AGENTES;",
            );
            almacen
                .conexion()
                .pragma_update(None, "user_version", 11)
                .unwrap();
            almacen.cerrar().unwrap();
        }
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
        let almacen = Almacen::abrir(&ruta, &equipo(), "0.0.0").unwrap();
        let version: i64 = almacen
            .conexion()
            .query_row("PRAGMA user_version", [], |fila| fila.get(0))
            .unwrap();
        assert_eq!(version, 12, "ronda {ronda}");
        for (nombre, tipo) in [
            ("AGENTES", "table"),
            ("PERMISOS_AGENTE", "table"),
            ("PERMISO_DESTINOS", "table"),
            ("idx_permiso_destinos_permiso", "index"),
        ] {
            let cuantas: i64 = almacen
                .conexion()
                .query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE name = ?1 AND type = ?2",
                    [nombre, tipo],
                    |fila| fila.get(0),
                )
                .unwrap();
            assert_eq!(cuantas, 1, "ronda {ronda}: {nombre} una sola vez");
        }
    }
}

// ------------------------------------------------ 2. texto inválido en una fila

/// Los valores de una fila buena de AGENTES, como literales SQL.
const AGENTE_BUENO: [(&str, &str); 7] = [
    ("nombre", "'roto'"),
    ("nota", "''"),
    (
        "clave_hash",
        "'1111111111111111111111111111111111111111111111111111111111111111'",
    ),
    ("clave_prefijo", "'magi_ag_AbCd'"),
    ("clave_cambiada_en", "'2026-12-05T10:00:00+01:00'"),
    ("creado_en", "'2026-12-05T10:00:00+01:00'"),
    ("retirado_en", "NULL"),
];

/// Una fila de AGENTES con una columna estropeada (con el literal SQL dado).
fn agente_estropeado(almacen: &Almacen, numero: usize, columna: &str, valor: &str) -> i64 {
    let valores: Vec<String> = AGENTE_BUENO
        .iter()
        .map(|(nombre, bueno)| {
            if *nombre == columna {
                valor.to_string()
            } else if *nombre == "nombre" {
                format!("'roto-{numero}'")
            } else {
                (*bueno).to_string()
            }
        })
        .collect();
    sql(
        almacen,
        &format!(
            "INSERT INTO AGENTES (nombre, nota, clave_hash, clave_prefijo, clave_cambiada_en, \
             creado_en, retirado_en) VALUES ({})",
            valores.join(", ")
        ),
    );
    almacen.conexion().last_insert_rowid()
}

const PERMISO_BUENO: [(&str, &str); 8] = [
    ("nivel", "'mirar'"),
    ("sensibles", "0"),
    ("creado_en", "'2026-12-05T10:00:00+01:00'"),
    ("caduca_en", "'2026-12-05T18:00:00+01:00'"),
    ("renovado_en", "NULL"),
    ("retirado_en", "NULL"),
    ("retirado_por", "NULL"),
    ("agente_id", "?"),
];

fn permiso_estropeado(almacen: &Almacen, agente_id: i64, columna: &str, valor: &str) -> i64 {
    let (nombres, valores): (Vec<&str>, Vec<String>) = PERMISO_BUENO
        .iter()
        .map(|(nombre, bueno)| {
            let valor = if *nombre == columna {
                valor.to_string()
            } else if *nombre == "agente_id" {
                agente_id.to_string()
            } else {
                (*bueno).to_string()
            };
            (*nombre, valor)
        })
        .unzip();
    sql(
        almacen,
        &format!(
            "INSERT INTO PERMISOS_AGENTE ({}) VALUES ({})",
            nombres.join(", "),
            valores.join(", ")
        ),
    );
    almacen.conexion().last_insert_rowid()
}

/// Los dos modos de estropear un texto con el SQL: UTF-8 inválido y un BLOB.
const TEXTOS_ROTOS: [&str; 2] = ["CAST(x'ff61' AS TEXT)", "x'00ff'"];

#[test]
fn un_texto_invalido_en_una_ficha_rota_no_tira_las_lecturas() {
    let almacen = almacen();
    let buena = agente(&almacen, "buena");
    let mut rotas = Vec::new();
    let mut numero = 0;
    for columna in [
        "nombre",
        "nota",
        "clave_hash",
        "clave_prefijo",
        "clave_cambiada_en",
        "creado_en",
        "retirado_en",
    ] {
        for roto in TEXTOS_ROTOS {
            numero += 1;
            // El nombre roto no puede ser único por su número: va tal cual y se
            // repite como mucho una vez por forma de romperlo.
            let id = if columna == "nombre" {
                sql(
                    &almacen,
                    &format!(
                        "INSERT INTO AGENTES (nombre, nota, clave_hash, clave_prefijo, \
                         clave_cambiada_en, creado_en) VALUES ({roto}, '', 'a', 'magi_ag_AbCd', \
                         '{AHORA}', '{AHORA}')"
                    ),
                );
                almacen.conexion().last_insert_rowid()
            } else {
                agente_estropeado(&almacen, numero, columna, roto)
            };
            rotas.push((columna, roto, id));
        }
    }

    let lista = agentes::listar_agentes(almacen.conexion())
        .expect("una fila rota no puede hacer fallar el listado entero");
    assert_eq!(
        lista.iter().map(|ficha| ficha.id).collect::<Vec<_>>(),
        vec![buena],
        "solo queda la buena"
    );
    for (columna, roto, id) in rotas {
        assert!(
            agentes::obtener_agente(almacen.conexion(), id)
                .unwrap_or_else(|error| panic!("{columna} {roto}: {error:#}"))
                .is_none(),
            "{columna} {roto}: la ficha {id} es ilegible"
        );
    }
    assert!(agentes::agente_por_nombre(almacen.conexion(), "buena")
        .unwrap()
        .is_some());
}

#[test]
fn un_texto_invalido_en_un_permiso_roto_no_tira_las_lecturas() {
    let almacen = almacen();
    let host = crear_host(&almacen, "web-01");
    let id = agente(&almacen, "claude");
    let bueno = permiso_a_host(&almacen, id, host, 8, AHORA);
    let mut rotos = Vec::new();
    for columna in [
        "nivel",
        "creado_en",
        "caduca_en",
        "renovado_en",
        "retirado_en",
        "retirado_por",
    ] {
        for roto in TEXTOS_ROTOS {
            rotos.push((
                columna,
                roto,
                permiso_estropeado(&almacen, id, columna, roto),
            ));
        }
    }

    let todos = agentes::listar_permisos(almacen.conexion(), id)
        .expect("una fila rota no puede hacer fallar el listado entero");
    assert_eq!(todos.iter().map(|p| p.id).collect::<Vec<_>>(), vec![bueno]);
    let vigentes = agentes::permisos_vigentes(almacen.conexion(), id, AHORA)
        .expect("ni las vigentes: es lo que lee el servidor en cada petición");
    assert_eq!(
        vigentes.iter().map(|p| p.id).collect::<Vec<_>>(),
        vec![bueno]
    );
    for (columna, roto, permiso_id) in rotos {
        assert!(
            agentes::obtener_permiso(almacen.conexion(), permiso_id)
                .unwrap_or_else(|error| panic!("{columna} {roto}: {error:#}"))
                .is_none(),
            "{columna} {roto}: el permiso {permiso_id} es ilegible"
        );
    }
    // El corte tampoco se cae por ellas.
    assert!(agentes::cortar_permisos(almacen.conexion(), AHORA).is_ok());
}

#[test]
fn un_texto_invalido_en_un_destino_se_salta_y_el_permiso_conserva_los_buenos() {
    let almacen = almacen();
    let host = crear_host(&almacen, "web-01");
    let id = agente(&almacen, "claude");
    let permiso_id = permiso_a_host(&almacen, id, host, 8, AHORA);
    for roto in TEXTOS_ROTOS {
        sql(
            &almacen,
            &format!(
                "INSERT INTO PERMISO_DESTINOS (permiso_id, etiqueta) VALUES ({permiso_id}, {roto})"
            ),
        );
    }
    let leido = agentes::obtener_permiso(almacen.conexion(), permiso_id)
        .expect("un destino roto no hace fallar la lectura")
        .expect("el permiso se lee");
    assert_eq!(leido.destinos, vec![DestinoPermiso::Host(host)]);
    assert_eq!(
        agentes::permisos_vigentes(almacen.conexion(), id, AHORA)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn un_null_donde_no_se_espera_se_salta_y_no_tira_las_lecturas() {
    // Una base que otro proceso dejó sin los NOT NULL del esquema.
    let almacen = almacen();
    sql(
        &almacen,
        "PRAGMA foreign_keys = OFF;
         DROP TABLE PERMISO_DESTINOS; DROP TABLE PERMISOS_AGENTE; DROP TABLE AGENTES;
         CREATE TABLE AGENTES (id INTEGER PRIMARY KEY AUTOINCREMENT, nombre TEXT, nota TEXT,
             clave_hash TEXT, clave_prefijo TEXT, clave_cambiada_en TEXT, creado_en TEXT,
             retirado_en TEXT);
         CREATE TABLE PERMISOS_AGENTE (id INTEGER PRIMARY KEY AUTOINCREMENT, agente_id INTEGER,
             nivel TEXT, sensibles INTEGER, creado_en TEXT, caduca_en TEXT, renovado_en TEXT,
             retirado_en TEXT, retirado_por TEXT);
         CREATE TABLE PERMISO_DESTINOS (id INTEGER PRIMARY KEY AUTOINCREMENT, permiso_id INTEGER,
             host_id INTEGER, grupo_id INTEGER, etiqueta TEXT);",
    );
    let buena = agente(&almacen, "buena");
    for (numero, columna) in [
        "nombre",
        "nota",
        "clave_hash",
        "clave_prefijo",
        "clave_cambiada_en",
        "creado_en",
    ]
    .into_iter()
    .enumerate()
    {
        agente_estropeado(&almacen, numero, columna, "NULL");
    }
    let host = crear_host(&almacen, "web-01");
    let bueno = permiso_a_host(&almacen, buena, host, 8, AHORA);
    for columna in ["nivel", "sensibles", "creado_en", "caduca_en"] {
        permiso_estropeado(&almacen, buena, columna, "NULL");
    }
    sql(
        &almacen,
        &format!("INSERT INTO PERMISO_DESTINOS (permiso_id) VALUES ({bueno})"),
    );

    assert_eq!(
        agentes::listar_agentes(almacen.conexion())
            .unwrap()
            .iter()
            .map(|ficha| ficha.id)
            .collect::<Vec<_>>(),
        vec![buena]
    );
    assert_eq!(
        agentes::listar_permisos(almacen.conexion(), buena)
            .unwrap()
            .iter()
            .map(|p| p.id)
            .collect::<Vec<_>>(),
        vec![bueno]
    );
    assert_eq!(
        agentes::permisos_vigentes(almacen.conexion(), buena, AHORA)
            .unwrap()
            .iter()
            .map(|p| p.id)
            .collect::<Vec<_>>(),
        vec![bueno]
    );
    assert_eq!(
        permiso(&almacen, bueno).destinos,
        vec![DestinoPermiso::Host(host)]
    );
}

// ---------------------------------------------------- 3. la nota y sus caracteres

#[test]
fn la_nota_con_caracteres_de_control_o_de_formato_peligrosos_se_rechaza() {
    let almacen = almacen();
    for mala in [
        "\x1b[2J",
        "borra la pantalla \x1b[2J y sigue",
        "\x1b]52;c;SGVsbG8=\x07",
        "\x1b]52;c;SGVsbG8=\x1b\\",
        "dos\nlíneas",
        "dos\r\nlíneas",
        "con\ttabulador",
        "con\0nulo",
        "campana\x07",
        "borrado\x7f",
        "c1\u{85}siguiente",
        "csi de 8 bits\u{9b}2J",
        "derecha a izquierda \u{202e}gpj.exe",
        "aislado \u{2066}x\u{2069}",
        "marca \u{200e}ltr",
        "separador \u{2028}de línea",
        "separador \u{2029}de párrafo",
        "ancho cero\u{200b}escondido",
        "unión\u{2060}invisible",
        "orden de bytes\u{feff}",
        "etiqueta \u{e0041}\u{e0042}",
    ] {
        let error =
            agentes::crear_agente(almacen.conexion(), "con-nota", mala, HASH, PREFIJO, AHORA)
                .expect_err(&format!("{mala:?} no debería valer"));
        assert!(
            error.to_string().contains("nota"),
            "el error habla de la nota: {error}"
        );
        assert!(agentes::validar_nota(mala).is_err(), "{mala:?}");
    }
    assert_eq!(contar(&almacen, "AGENTES"), 0);
    // Lo que sí vale: texto corriente con acentos, eñes, comillas y emojis.
    for buena in [
        "",
        "revisar los logs de web-01",
        "Niño con ñ, acentos áéíóú y «comillas» — raya",
        "日本語 y 🙂",
        "con (paréntesis) [corchetes] {llaves} y 100%",
    ] {
        assert!(agentes::validar_nota(buena).is_ok(), "{buena:?}");
    }
    agentes::crear_agente(
        almacen.conexion(),
        "con-nota",
        "Niño con ñ y 🙂",
        HASH,
        PREFIJO,
        AHORA,
    )
    .unwrap();
}

#[test]
fn una_nota_con_secuencias_de_escape_en_la_base_se_lee_sin_ellas() {
    let almacen = almacen();
    let sucia = "a\x1b[2Jb\x1b]52;c;SGVsbG8=\x07c\u{202e}d\u{200b}e\nf\0g";
    let id = agente_crudo(
        &almacen,
        "sucia",
        sucia,
        HASH,
        PREFIJO,
        (AHORA, AHORA),
        None,
    );
    let ficha = agentes::obtener_agente(almacen.conexion(), id)
        .unwrap()
        .expect("la ficha se lee: la nota es decorativa");
    assert!(
        agentes::validar_nota(&ficha.nota).is_ok(),
        "lo leído ya no lleva nada peligroso: {:?}",
        ficha.nota
    );
    assert!(
        !ficha.nota.chars().any(|c| c.is_control()),
        "{:?}",
        ficha.nota
    );
    assert!(ficha.nota.contains('a') && ficha.nota.contains('g'));
    assert_eq!(
        agentes::listar_agentes(almacen.conexion()).unwrap()[0].nota,
        ficha.nota
    );
}

// ------------------------------------ 4. retirar la ficha retira sus permisos

#[test]
fn retirar_una_ficha_retira_sus_permisos_vigentes_y_solo_esos() {
    let almacen = almacen();
    let host = crear_host(&almacen, "web-01");
    let a = agente(&almacen, "alfa");
    let b = agente(&almacen, "beta");
    let vigente_1 = permiso_a_host(&almacen, a, host, 8, AHORA);
    let vigente_2 = permiso_a_host(&almacen, a, host, 24, AHORA);
    // Ya caducó a las 08:00: no se toca.
    let caducado = permiso_a_host(&almacen, a, host, 1, "2026-12-05T07:00:00+01:00");
    // Lo cortó antes un corte: conserva quién y cuándo.
    let cortado = permiso_a_host(&almacen, a, host, 8, AHORA);
    let corte = "2026-12-05T09:45:00+01:00";
    agentes::retirar_permiso(almacen.conexion(), cortado, "corte", corte).unwrap();
    // De otro agente: no se toca.
    let de_b = permiso_a_host(&almacen, b, host, 8, AHORA);

    let retirada = "2026-12-05T10:30:00+01:00";
    assert!(agentes::retirar_agente(almacen.conexion(), a, retirada).unwrap());

    for id in [vigente_1, vigente_2] {
        let retirado = permiso(&almacen, id);
        assert_eq!(retirado.retirado_en.as_deref(), Some(retirada));
        assert_eq!(retirado.retirado_por.as_deref(), Some("usuario"));
        assert!(!retirado.vigente(AHORA));
    }
    assert!(
        agentes::permisos_vigentes(almacen.conexion(), a, AHORA)
            .unwrap()
            .is_empty(),
        "una ficha retirada no deja permisos vigentes colgando"
    );
    let intacto = permiso(&almacen, caducado);
    assert_eq!((intacto.retirado_en, intacto.retirado_por), (None, None));
    let del_corte = permiso(&almacen, cortado);
    assert_eq!(del_corte.retirado_en.as_deref(), Some(corte));
    assert_eq!(del_corte.retirado_por.as_deref(), Some("corte"));
    assert!(permiso(&almacen, de_b).vigente(AHORA));
    assert_eq!(
        agentes::permisos_vigentes(almacen.conexion(), b, AHORA)
            .unwrap()
            .len(),
        1
    );

    // Retirarla otra vez no cambia nada (ni la fecha de los permisos).
    assert!(!agentes::retirar_agente(almacen.conexion(), a, "2026-12-09T00:00:00+01:00").unwrap());
    assert_eq!(
        permiso(&almacen, vigente_1).retirado_en.as_deref(),
        Some(retirada)
    );
    // Un reloj roto ni retira la ficha ni toca sus permisos.
    let c = agente(&almacen, "gamma");
    let de_c = permiso_a_host(&almacen, c, host, 8, AHORA);
    assert!(agentes::retirar_agente(almacen.conexion(), c, "cuando sea").is_err());
    assert!(!agentes::obtener_agente(almacen.conexion(), c)
        .unwrap()
        .unwrap()
        .esta_retirada());
    assert!(permiso(&almacen, de_c).vigente(AHORA));
}

#[test]
fn dar_un_permiso_y_retirar_la_ficha_a_la_vez_no_deja_un_permiso_vigente_colgando() {
    let (_directorio, ruta, almacen) = base_en_fichero();
    let host = crear_host(&almacen, "web-01");
    for ronda in 0..25 {
        let id = agente(&almacen, &format!("agente-{ronda}"));
        let otra = otra_conexion(&ruta);
        let barrera = Arc::new(Barrier::new(2));
        let hilo = {
            let barrera = Arc::clone(&barrera);
            std::thread::spawn(move || {
                barrera.wait();
                // Da permisos hasta que la ficha se retira (entonces falla).
                let mut dados = 0;
                for _ in 0..500 {
                    let dado = agentes::dar_permiso(
                        otra.conexion(),
                        id,
                        NivelAgente::Mirar,
                        false,
                        &[DestinoPermiso::Host(host)],
                        8,
                        AHORA,
                    );
                    match dado {
                        Ok(_) => dados += 1,
                        Err(error) => {
                            assert!(error.to_string().contains("retirada"), "{error:#}");
                            break;
                        }
                    }
                }
                dados
            })
        };
        barrera.wait();
        assert!(agentes::retirar_agente(almacen.conexion(), id, AHORA).unwrap());
        hilo.join().unwrap();
        let colgando: i64 = almacen
            .conexion()
            .query_row(
                "SELECT COUNT(*) FROM PERMISOS_AGENTE WHERE agente_id = ?1 AND retirado_en IS NULL",
                [id],
                |fila| fila.get(0),
            )
            .unwrap();
        assert_eq!(colgando, 0, "ronda {ronda}: quedó un permiso sin retirar");
        assert!(agentes::permisos_vigentes(almacen.conexion(), id, AHORA)
            .unwrap()
            .is_empty());
    }
}

// ----------------------------------------------------- 5. rendimiento con caducados

/// Mete `cuantos` permisos caducados, con dos destinos cada uno, de golpe.
fn muchos_caducados(almacen: &Almacen, agente_id: i64, host: i64, cuantos: usize) {
    let transaccion = almacen.conexion().unchecked_transaction().unwrap();
    for numero in 0..cuantos {
        transaccion
            .execute(
                "INSERT INTO PERMISOS_AGENTE (agente_id, nivel, sensibles, creado_en, caduca_en) \
                 VALUES (?1, 'mirar', 0, '2026-11-01T10:00:00+01:00', '2026-11-01T18:00:00+01:00')",
                [agente_id],
            )
            .unwrap();
        let permiso_id = transaccion.last_insert_rowid();
        transaccion
            .execute(
                "INSERT INTO PERMISO_DESTINOS (permiso_id, host_id) VALUES (?1, ?2)",
                [permiso_id, host],
            )
            .unwrap();
        transaccion
            .execute(
                "INSERT INTO PERMISO_DESTINOS (permiso_id, etiqueta) VALUES (?1, ?2)",
                rusqlite::params![permiso_id, format!("etiqueta-{numero}")],
            )
            .unwrap();
    }
    transaccion.commit().unwrap();
}

#[test]
fn las_vigentes_no_cargan_los_destinos_de_miles_de_permisos_caducados() {
    let almacen = almacen();
    let host = crear_host(&almacen, "web-01");
    let id = agente(&almacen, "claude");
    muchos_caducados(&almacen, id, host, 3_000);
    let vigente = permiso_a_host(&almacen, id, host, 8, AHORA);

    let desde = Instant::now();
    let vigentes = agentes::permisos_vigentes(almacen.conexion(), id, AHORA).unwrap();
    let tardo = desde.elapsed();
    assert_eq!(
        vigentes.iter().map(|p| p.id).collect::<Vec<_>>(),
        vec![vigente]
    );
    assert_eq!(vigentes[0].destinos, vec![DestinoPermiso::Host(host)]);
    assert!(
        tardo.as_millis() < 500,
        "una petición de agente no puede tardar {tardo:?} con 3000 caducados"
    );

    // Listarlos todos (la vista) con sus destinos tampoco es un barrido por permiso.
    let desde = Instant::now();
    let todos = agentes::listar_permisos(almacen.conexion(), id).unwrap();
    let tardo = desde.elapsed();
    assert_eq!(todos.len(), 3_001);
    assert!(todos.iter().all(|p| !p.destinos.is_empty()));
    assert!(tardo.as_millis() < 1_000, "listar tardó {tardo:?}");
}

#[test]
fn los_destinos_de_un_permiso_se_buscan_por_indice() {
    let almacen = almacen();
    let plan: Vec<String> = almacen
        .conexion()
        .prepare(
            "EXPLAIN QUERY PLAN SELECT id, host_id, grupo_id, etiqueta FROM PERMISO_DESTINOS \
             WHERE permiso_id = 1 ORDER BY id",
        )
        .unwrap()
        .query_map([], |fila| fila.get::<_, String>(3))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let plan = plan.join(" | ");
    assert!(
        plan.contains("idx_permiso_destinos_permiso") && !plan.contains("SCAN"),
        "la búsqueda por permiso usa su índice: {plan}"
    );
}

// ------------------------------------------------ 6. Debug no imprime la huella

#[test]
fn el_debug_de_una_ficha_no_imprime_la_huella_de_la_clave() {
    let almacen = almacen();
    let id = agente(&almacen, "claude");
    let ficha = agentes::obtener_agente(almacen.conexion(), id)
        .unwrap()
        .unwrap();
    for texto in [format!("{ficha:?}"), format!("{ficha:#?}")] {
        assert!(!texto.contains(HASH), "la huella sale en el Debug: {texto}");
        assert!(texto.contains("claude"));
        assert!(texto.contains(PREFIJO), "el prefijo sí puede: {texto}");
    }
    // Dentro de otro tipo con `Debug` derivado tampoco.
    let en_una_lista = format!("{:?}", vec![Some(ficha)]);
    assert!(!en_una_lista.contains(HASH), "{en_una_lista}");
}

// ----------------------------------------------- 7. huella y prefijo de la clave

#[test]
fn solo_se_guarda_una_huella_sha256_y_un_prefijo_de_doce_caracteres() {
    let almacen = almacen();
    let clave_entera = format!("magi_ag_{}", "A".repeat(43));
    let hash_en_mayusculas = "ABCDEF".repeat(10) + "ABCD";
    let malos_hash = [
        String::new(),
        "   ".to_string(),
        "1".repeat(63),
        "1".repeat(65),
        format!("{} ", "1".repeat(63)),
        format!(" {}", "1".repeat(63)),
        format!("{}g", "1".repeat(63)),
        format!("{}\n", "1".repeat(63)),
        hash_en_mayusculas,
        clave_entera.clone(),
        "ñ".repeat(64),
    ];
    for malo in &malos_hash {
        assert!(
            agentes::crear_agente(almacen.conexion(), "claude", "", malo, PREFIJO, AHORA).is_err(),
            "hash {malo:?}"
        );
    }
    let malos_prefijo = [
        String::new(),
        "magi_ag_".to_string(),
        "magi_ag_AbC".to_string(),
        "magi_ag_AbCde".to_string(),
        "otro_ag_AbCd".to_string(),
        "MAGI_AG_AbCd".to_string(),
        " magi_ag_AbC".to_string(),
        "magi_ag_AbC\n".to_string(),
        "magi_ag_Ab\x1b[".to_string(),
        "magi_ag_ñññ".to_string(),
        clave_entera,
    ];
    for malo in &malos_prefijo {
        assert!(
            agentes::crear_agente(almacen.conexion(), "claude", "", HASH, malo, AHORA).is_err(),
            "prefijo {malo:?}"
        );
    }
    assert_eq!(contar(&almacen, "AGENTES"), 0, "no se guardó nada");

    // Lo mismo al rehacer la clave: la ficha queda como estaba.
    let id = agente(&almacen, "claude");
    for malo in &malos_hash {
        assert!(
            agentes::cambiar_clave(almacen.conexion(), id, malo, PREFIJO_OTRO, AHORA).is_err(),
            "hash {malo:?}"
        );
    }
    for malo in &malos_prefijo {
        assert!(
            agentes::cambiar_clave(almacen.conexion(), id, HASH_OTRO, malo, AHORA).is_err(),
            "prefijo {malo:?}"
        );
    }
    let ficha = agentes::obtener_agente(almacen.conexion(), id)
        .unwrap()
        .unwrap();
    assert_eq!(
        (ficha.clave_hash.as_str(), ficha.clave_prefijo.as_str()),
        (HASH, PREFIJO)
    );

    // Lo que vale: 64 hexadecimales en minúscula y el prefijo con su alfabeto.
    let hash_real = "0123456789abcdef".repeat(4);
    assert!(
        agentes::cambiar_clave(almacen.conexion(), id, &hash_real, "magi_ag_a-_9", AHORA).unwrap()
    );
    // Una ficha que no existe sigue siendo `false`, no un error.
    assert!(
        !agentes::cambiar_clave(almacen.conexion(), id + 9, &hash_real, PREFIJO, AHORA).unwrap()
    );
}

// ----------------------------------------- 8. un solo aviso cuando son demasiadas

/// Mete `cuantos` permisos con un nivel desconocido.
fn permisos_rotos(almacen: &Almacen, agente_id: i64, cuantos: usize) {
    let transaccion = almacen.conexion().unchecked_transaction().unwrap();
    for _ in 0..cuantos {
        transaccion
            .execute(
                "INSERT INTO PERMISOS_AGENTE (agente_id, nivel, sensibles, creado_en, caduca_en) \
                 VALUES (?1, 'nivel-raro', 0, ?2, '2026-12-05T18:00:00+01:00')",
                rusqlite::params![agente_id, AHORA],
            )
            .unwrap();
    }
    transaccion.commit().unwrap();
}

#[test]
fn con_demasiadas_filas_ilegibles_hay_un_solo_aviso_por_lectura() {
    let (_directorio, _ruta, almacen) = base_en_fichero();
    let id = agente(&almacen, "claude");
    permisos_rotos(&almacen, id, 600);

    let (leidos, primera) =
        con_avisos(|| agentes::listar_permisos(almacen.conexion(), id).unwrap());
    assert!(leidos.is_empty());
    assert!(
        primera.len() <= 300,
        "600 filas rotas no son 600 avisos: {}",
        primera.len()
    );
    let (_, segunda) = con_avisos(|| agentes::listar_permisos(almacen.conexion(), id).unwrap());
    assert_eq!(
        segunda.len(),
        1,
        "pasado el tope, un aviso por lectura con el recuento: {segunda:?}"
    );
    assert!(segunda[0].contains("PERMISOS_AGENTE"), "{}", segunda[0]);
    let (_, tercera) =
        con_avisos(|| agentes::permisos_vigentes(almacen.conexion(), id, AHORA).unwrap());
    assert_eq!(tercera.len(), 1, "{tercera:?}");
}

#[test]
fn en_una_base_en_memoria_las_filas_rotas_tampoco_inundan_el_log() {
    let almacen = almacen();
    let id = agente(&almacen, "claude");
    permisos_rotos(&almacen, id, 600);
    for _ in 0..2 {
        let (_, avisos) = con_avisos(|| agentes::listar_permisos(almacen.conexion(), id).unwrap());
        assert!(avisos.len() <= 300, "{} avisos", avisos.len());
        assert!(!avisos.is_empty());
    }
}

// ------------------------------- 9. destinos que no pueden cubrir ningún host

#[test]
fn un_destino_host_que_no_es_ssh_se_rechaza() {
    let almacen = almacen();
    let id = agente(&almacen, "claude");
    let ssh = crear_host(&almacen, "web-01");
    let rdp = crear_host_de_tipo(&almacen, "win-01", TipoHost::Rdp, None);
    let vnc = crear_host_de_tipo(&almacen, "vnc-01", TipoHost::Vnc, None);
    let voxl = crear_host_de_tipo(&almacen, "voxl-01", TipoHost::Voxl, Some(ssh));
    for (nombre, escritorio) in [("rdp", rdp), ("vnc", vnc), ("voxl", voxl)] {
        for destinos in [
            vec![DestinoPermiso::Host(escritorio)],
            // Con uno bueno al lado, el permiso entero se rechaza.
            vec![DestinoPermiso::Host(ssh), DestinoPermiso::Host(escritorio)],
        ] {
            let error = agentes::dar_permiso(
                almacen.conexion(),
                id,
                NivelAgente::Mirar,
                false,
                &destinos,
                1,
                AHORA,
            )
            .expect_err(nombre);
            assert!(error.to_string().contains("ssh"), "{nombre}: {error}");
        }
    }
    assert_eq!(contar(&almacen, "PERMISOS_AGENTE"), 0);
    assert_eq!(contar(&almacen, "PERMISO_DESTINOS"), 0);
    // El ssh sí; y un grupo con un escritorio dentro también (no cubrirá ese host,
    // pero el permiso es del grupo).
    permiso_a_host(&almacen, id, ssh, 1, AHORA);
    let grupo = almacen.crear_grupo("mezcla").unwrap();
    agentes::dar_permiso(
        almacen.conexion(),
        id,
        NivelAgente::Mirar,
        false,
        &[DestinoPermiso::Grupo(grupo)],
        1,
        AHORA,
    )
    .unwrap();
}

#[test]
fn la_etiqueta_sin_agentes_no_puede_ser_un_destino() {
    let almacen = almacen();
    let id = agente(&almacen, "claude");
    let host = crear_host(&almacen, "web-01");
    for etiqueta in ["sin-agentes", "SIN-AGENTES", " Sin-Agentes \t"] {
        for destinos in [
            vec![DestinoPermiso::Etiqueta(etiqueta.to_string())],
            vec![
                DestinoPermiso::Host(host),
                DestinoPermiso::Etiqueta(etiqueta.to_string()),
            ],
        ] {
            let error = agentes::dar_permiso(
                almacen.conexion(),
                id,
                NivelAgente::Mirar,
                false,
                &destinos,
                1,
                AHORA,
            )
            .expect_err(etiqueta);
            assert!(
                error
                    .to_string()
                    .contains("saca a los hosts de todo permiso"),
                "{etiqueta:?}: {error}"
            );
        }
    }
    assert_eq!(contar(&almacen, "PERMISOS_AGENTE"), 0);
    // Parecidas, sí.
    for parecida in ["sin-agente", "sinagentes", "sin-agentes-no", "con-agentes"] {
        agentes::dar_permiso(
            almacen.conexion(),
            id,
            NivelAgente::Mirar,
            false,
            &[DestinoPermiso::Etiqueta(parecida.to_string())],
            1,
            AHORA,
        )
        .unwrap_or_else(|error| panic!("{parecida}: {error:#}"));
    }
}

#[test]
fn una_etiqueta_del_inventario_de_hasta_255_caracteres_vale_como_destino() {
    let almacen = almacen();
    let id = agente(&almacen, "claude");
    // El inventario no pone tope a sus etiquetas: un permiso tiene que poder
    // apuntar a cualquiera de ellas.
    for etiqueta in ["e".repeat(255), "Ñ".repeat(255)] {
        let permiso_id = agentes::dar_permiso(
            almacen.conexion(),
            id,
            NivelAgente::Mirar,
            false,
            &[DestinoPermiso::Etiqueta(etiqueta.clone())],
            1,
            AHORA,
        )
        .unwrap_or_else(|error| panic!("{} caracteres: {error:#}", etiqueta.chars().count()));
        assert_eq!(
            permiso(&almacen, permiso_id).destinos,
            vec![DestinoPermiso::Etiqueta(etiqueta.to_lowercase())]
        );
    }
    for pasada in ["e".repeat(256), "Ñ".repeat(256)] {
        assert!(agentes::dar_permiso(
            almacen.conexion(),
            id,
            NivelAgente::Mirar,
            false,
            &[DestinoPermiso::Etiqueta(pasada)],
            1,
            AHORA,
        )
        .is_err());
    }
    assert_eq!(agentes::ETIQUETA_MAX_CARACTERES, 255);
}

// --------------------------------------------- 10. concurrencia entre conexiones

#[test]
fn crear_a_la_vez_el_mismo_nombre_solo_lo_consigue_una_conexion() {
    let (_directorio, ruta, _almacen) = base_en_fichero();
    for ronda in 0..15 {
        let nombre = format!("agente-{ronda}");
        let conexiones: Vec<Almacen> = (0..4).map(|_| otra_conexion(&ruta)).collect();
        let barrera = Arc::new(Barrier::new(conexiones.len()));
        let hilos: Vec<_> = conexiones
            .into_iter()
            .map(|conexion| {
                let barrera = Arc::clone(&barrera);
                let nombre = nombre.clone();
                std::thread::spawn(move || {
                    barrera.wait();
                    agentes::crear_agente(
                        conexion.conexion(),
                        &nombre,
                        "",
                        &huella_numero(ronda),
                        PREFIJO,
                        AHORA,
                    )
                })
            })
            .collect();
        let resultados: Vec<_> = hilos.into_iter().map(|hilo| hilo.join().unwrap()).collect();
        assert_eq!(
            resultados.iter().filter(|r| r.is_ok()).count(),
            1,
            "ronda {ronda}: una sola gana: {resultados:?}"
        );
        for perdedor in resultados.iter().filter_map(|r| r.as_ref().err()) {
            assert!(
                perdedor.to_string().contains("ya existe un agente"),
                "{perdedor:#}"
            );
        }
    }
    let lectura = otra_conexion(&ruta);
    assert_eq!(contar(&lectura, "AGENTES"), 15);
}

#[test]
fn renovar_y_retirar_a_la_vez_un_permiso_no_deja_estados_imposibles() {
    let (_directorio, ruta, almacen) = base_en_fichero();
    let host = crear_host(&almacen, "web-01");
    let id = agente(&almacen, "claude");
    for ronda in 0..40 {
        let permiso_id = permiso_a_host(&almacen, id, host, 1, AHORA);
        let (para_renovar, para_retirar) = (otra_conexion(&ruta), otra_conexion(&ruta));
        let barrera = Arc::new(Barrier::new(2));
        let renovador = {
            let barrera = Arc::clone(&barrera);
            std::thread::spawn(move || {
                barrera.wait();
                agentes::renovar_permiso(para_renovar.conexion(), permiso_id, 8, AHORA).unwrap()
            })
        };
        let retirador = {
            let barrera = Arc::clone(&barrera);
            std::thread::spawn(move || {
                barrera.wait();
                agentes::retirar_permiso(
                    para_retirar.conexion(),
                    permiso_id,
                    "usuario",
                    "2026-12-05T10:00:01+01:00",
                )
                .unwrap()
            })
        };
        let (renovado, retirado) = (renovador.join().unwrap(), retirador.join().unwrap());
        assert!(retirado, "ronda {ronda}: retirar siempre gana al final");
        let leido = permiso(&almacen, permiso_id);
        assert!(
            leido.esta_retirado(),
            "ronda {ronda}: un retirado no vuelve"
        );
        assert_eq!(leido.retirado_por.as_deref(), Some("usuario"));
        assert_eq!(
            leido.renovado_en.is_some(),
            renovado,
            "ronda {ronda}: se anota la renovación si y solo si se hizo"
        );
        assert!(!leido.vigente(AHORA), "ronda {ronda}");
        assert!(!agentes::renovar_permiso(almacen.conexion(), permiso_id, 8, AHORA).unwrap());
    }
}

// ------------------------------- 11. una huella no se comparte entre fichas

/// `AGENTES.clave_hash` no es `UNIQUE` (sin migración nueva): lo exigen
/// `crear_agente` y `cambiar_clave`, porque la puerta busca la ficha por huella
/// y dos fichas con la misma confundirían sus identidades.
#[test]
fn dos_fichas_no_pueden_tener_la_misma_huella() {
    let almacen = almacen();
    let primera = agente(&almacen, "claude");
    let error = agentes::crear_agente(almacen.conexion(), "otro", "", HASH, PREFIJO_OTRO, AHORA)
        .expect_err("la huella ya es de claude");
    let mensaje = format!("{error:#}");
    assert!(
        mensaje.contains("ya es de otra ficha"),
        "error claro en castellano: {mensaje}"
    );
    assert!(
        !mensaje.contains(HASH),
        "el error no imprime la huella: {mensaje}"
    );
    // No se creó nada y la ficha original sigue como estaba.
    assert_eq!(contar(&almacen, "AGENTES"), 1);
    assert!(agentes::agente_por_nombre(almacen.conexion(), "otro")
        .unwrap()
        .is_none());
    assert_eq!(
        agentes::obtener_agente(almacen.conexion(), primera)
            .unwrap()
            .unwrap()
            .clave_hash,
        HASH
    );
    // Con otra huella sí.
    agentes::crear_agente(
        almacen.conexion(),
        "otro",
        "",
        HASH_OTRO,
        PREFIJO_OTRO,
        AHORA,
    )
    .unwrap();
}

#[test]
fn rehacer_una_clave_con_la_huella_de_otra_ficha_se_rechaza_sin_tocar_nada() {
    let almacen = almacen();
    let claude = agente(&almacen, "claude");
    let otro = agente(&almacen, "otro");
    let huella_de_otro = agentes::obtener_agente(almacen.conexion(), otro)
        .unwrap()
        .unwrap()
        .clave_hash;

    let error = agentes::cambiar_clave(
        almacen.conexion(),
        claude,
        &huella_de_otro,
        PREFIJO_OTRO,
        AHORA,
    )
    .expect_err("esa huella ya es de otra ficha");
    let mensaje = format!("{error:#}");
    assert!(mensaje.contains("ya es de otra ficha"), "{mensaje}");
    assert!(!mensaje.contains(&huella_de_otro), "{mensaje}");
    // Ninguna de las dos fichas cambió.
    let leida = |id| {
        agentes::obtener_agente(almacen.conexion(), id)
            .unwrap()
            .unwrap()
    };
    assert_eq!(leida(claude).clave_hash, HASH);
    assert_eq!(leida(claude).clave_prefijo, PREFIJO);
    assert_eq!(leida(otro).clave_hash, huella_de_otro);

    // La suya de siempre (rehacer con la misma huella) y una nueva sí valen.
    assert!(agentes::cambiar_clave(almacen.conexion(), claude, HASH, PREFIJO, AHORA).unwrap());
    assert!(
        agentes::cambiar_clave(almacen.conexion(), claude, HASH_OTRO, PREFIJO_OTRO, AHORA).unwrap()
    );
    assert_eq!(leida(claude).clave_hash, HASH_OTRO);
}

#[test]
fn la_huella_de_una_ficha_retirada_tampoco_se_reutiliza() {
    // Si la retirada y la activa compartieran huella, la puerta (que busca la
    // primera) daría `agente_retirado` a la activa.
    let almacen = almacen();
    let vieja = agente(&almacen, "vieja");
    assert!(agentes::retirar_agente(almacen.conexion(), vieja, AHORA).unwrap());
    assert!(
        agentes::crear_agente(almacen.conexion(), "nueva", "", HASH, PREFIJO_OTRO, AHORA).is_err()
    );
    let activa = agentes::crear_agente(
        almacen.conexion(),
        "nueva",
        "",
        HASH_OTRO,
        PREFIJO_OTRO,
        AHORA,
    )
    .unwrap();
    let error = agentes::cambiar_clave(almacen.conexion(), activa, HASH, PREFIJO, AHORA)
        .expect_err("la huella es de una ficha retirada");
    assert!(format!("{error:#}").contains("ya es de otra ficha"));
    // Por el almacén (lo que usa la TUI), igual.
    assert!(almacen.crear_agente("tercera", "", HASH, PREFIJO).is_err());
    assert!(almacen.cambiar_clave_agente(activa, HASH, PREFIJO).is_err());
    // Una ficha que no existe sigue siendo `false`, no un error, aunque la huella
    // sea ya de otra.
    assert!(
        !agentes::cambiar_clave(almacen.conexion(), activa + 99, HASH, PREFIJO, AHORA).unwrap()
    );
}

#[test]
fn crear_a_la_vez_dos_fichas_con_la_misma_huella_solo_lo_consigue_una() {
    let (_directorio, ruta, _almacen) = base_en_fichero();
    for ronda in 0..10 {
        let conexiones: Vec<Almacen> = (0..4).map(|_| otra_conexion(&ruta)).collect();
        let barrera = Arc::new(Barrier::new(conexiones.len()));
        let hilos: Vec<_> = conexiones
            .into_iter()
            .enumerate()
            .map(|(numero, conexion)| {
                let barrera = Arc::clone(&barrera);
                std::thread::spawn(move || {
                    barrera.wait();
                    agentes::crear_agente(
                        conexion.conexion(),
                        &format!("agente-{ronda}-{numero}"),
                        "",
                        &huella_numero(100 + ronda),
                        PREFIJO,
                        AHORA,
                    )
                })
            })
            .collect();
        let resultados: Vec<_> = hilos.into_iter().map(|hilo| hilo.join().unwrap()).collect();
        assert_eq!(
            resultados.iter().filter(|r| r.is_ok()).count(),
            1,
            "ronda {ronda}: una sola gana: {resultados:?}"
        );
    }
}
