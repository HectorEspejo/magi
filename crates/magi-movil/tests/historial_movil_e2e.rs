//! Historial del móvil (Fase 25): búsqueda por texto o expresión regular,
//! selección y copia uniendo líneas envueltas, guardado por descriptor y
//! anotación `historial_guardado` en REGISTRO sin el contenido.

mod comun;

use std::io::Write as _;
use std::os::unix::io::AsRawFd as _;

use magi_movil::estado::HistorialActivo;
use magi_nucleo::terminal::historial::LineaHistorial;
use magi_nucleo::terminal::tramos::{Color, Tramo};

use comun::PruebaNucleo;

fn linea(texto: &str, envuelta: bool) -> LineaHistorial {
    LineaHistorial {
        tramos: vec![Tramo {
            texto: texto.to_string(),
            primer_plano: Color::Predeterminado,
            fondo: Color::Predeterminado,
            negrita: false,
            cursiva: false,
            subrayado: false,
            inverso: false,
        }],
        envuelta,
    }
}

fn preparar(prueba: &PruebaNucleo, lineas: Vec<LineaHistorial>, alterna: bool) {
    *prueba.estado().historial_activo.lock().expect("historial") = Some(HistorialActivo {
        sesion: 7,
        lineas,
        alterna,
        seleccion: None,
    });
}

#[test]
#[allow(clippy::too_many_lines)]
fn busca_selecciona_copia_guarda_y_anota_sin_el_contenido() {
    let prueba = PruebaNucleo::nueva(&[]);
    let mut prueba = prueba;
    prueba.arrancar();
    let estado = prueba.estado();
    preparar(
        &prueba,
        vec![
            linea("uno ", false),
            linea("dos", false),
            linea("tres", true),
            linea("cuatro", false),
        ],
        false,
    );

    // Búsqueda por texto y por expresión; la inválida se dice.
    let encontrada =
        magi_movil::gestor::historial_buscar(estado, "dos", false, true).expect("buscando texto");
    assert!(encontrada.error.is_none(), "{encontrada:?}");
    assert_eq!(encontrada.coincidencias.len(), 1);
    assert_eq!(encontrada.coincidencias[0].linea, 1);
    let regex = magi_movil::gestor::historial_buscar(estado, "un.|tres", true, true)
        .expect("buscando regex");
    assert!(!regex.coincidencias.is_empty(), "{regex:?}");
    let mala = magi_movil::gestor::historial_buscar(estado, "[", true, true)
        .expect("buscando regex inválida");
    assert!(mala.error.is_some(), "{mala:?}");
    assert!(mala.coincidencias.is_empty());

    // Selección desde la palabra «dos» hasta el final de la línea.
    magi_movil::gestor::historial_seleccionar(
        estado,
        magi_movil::api::SeleccionHistorial {
            linea: 1,
            columna: 0,
        },
        magi_movil::api::SeleccionHistorial {
            linea: 2,
            columna: 99,
        },
    )
    .expect("seleccionando");
    let copia = magi_movil::gestor::historial_copiar(estado).expect("copiando");
    assert!(!copia.demasiado);
    assert_eq!(copia.texto.as_deref(), Some("dos\ntres"));

    // Guardar en un fichero nuevo por descriptor: escribe la captura y el
    // registro anota el guardado sin el contenido.
    let temporal = tempfile::tempdir().expect("directorio temporal");
    let ruta = temporal.path().join("historial.txt");
    let mut fichero = std::fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&ruta)
        .expect("creando el fichero");
    let fd = fichero.as_raw_fd();
    let bytes = magi_movil::gestor::historial_guardar(estado, fd as u64).expect("guardando");
    fichero.flush().expect("volcando");
    drop(fichero);
    let guardado = std::fs::read_to_string(&ruta).expect("leyendo lo guardado");
    assert_eq!(bytes, guardado.len() as u64);
    assert!(guardado.contains("uno\n"), "{guardado:?}");
    assert!(guardado.contains("dos"), "{guardado:?}");
    assert!(guardado.contains("tres"), "{guardado:?}");
    assert!(guardado.contains("cuatro"), "{guardado:?}");

    let fin = std::time::Instant::now() + std::time::Duration::from_secs(2);
    let mut detalles = Vec::new();
    while std::time::Instant::now() < fin {
        detalles = magi_movil::estado::con_almacen(estado, |almacen| {
            let mut sentencia = almacen
                .conexion()
                .prepare("SELECT detalle FROM REGISTRO WHERE tipo = 'historial_guardado'")
                .expect("preparando REGISTRO");
            sentencia
                .query_map([], |fila| fila.get::<_, String>(0))
                .expect("consultando REGISTRO")
                .flatten()
                .collect::<Vec<String>>()
        })
        .expect("hilo escritor");
        if !detalles.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    assert!(!detalles.is_empty(), "falta historial_guardado en REGISTRO");
    assert!(detalles[0].contains("historial guardado"), "{detalles:?}");
    assert!(
        !detalles[0].contains("dos") && !detalles[0].contains("cuatro"),
        "el contenido no va al registro: {detalles:?}"
    );
}
