//! Pintado de la vista Agentes (informe de la Fase 18, §6.1; de la 18b, §6.3):
//! las peticiones que esperan tu aprobación, los modos para agentes, los
//! agentes conectados y la actividad en vivo.
//!
//! Disposición adaptable (Fase 7, T45), derivada del área en cada pintado:
//!
//! - con `ESTRECHO_AGENTES` columnas o más, los cuatro bloques a la vez:
//!   PETICIONES arriba (siempre visible, aunque esté vacía), MODOS con
//!   CONECTADOS al lado y ACTIVIDAD debajo, con lo que sobre;
//! - por debajo, un bloque cada vez: `Tab` pasa al siguiente y la cabecera dice
//!   cuál es (`⇥ 2/4`). La barra global sigue diciendo «⚠ 2 · F11» en todas las
//!   vistas;
//! - las columnas secundarias de cada tabla se ocultan por prioridad.
//!
//! Las vías libres (y lo que hicieron) salen en rojo y siempre con su texto,
//! también en ASCII (T5). Todo lo que llega del servidor se pinta ya saneado
//! (`app::agentes::limpiar`) y los glifos pasan por `disposicion::adaptar`, el
//! único degradador ASCII.

mod dialogos;
pub(crate) mod fin_libre;

pub use dialogos::{dibujar_dialogo, minimo};

use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::Frame;

use crate::agentes::clave::EstadoFichero;
use crate::agentes::peticiones::{
    motivo_retencion_largo, EstadoLibre, InfoActividadAgente, InfoAgenteConectado, InfoLibreHost,
    InfoPeticionAgente, InfoRetencionSudo, SudoLibre,
};
use crate::agentes::protocolo::EstadoPeticion;
use crate::almacen::agentes::{ModoAgente, ModoDado};
use crate::app::agentes::{texto_de_cliente, texto_de_destinos, texto_de_fecha, BloqueAgentes};
use crate::app::ficha_agentes::texto_de_restante;
use crate::app::persistentes::hace;
use crate::app::App;
use crate::tema::Tema;
use crate::ui::disposicion::{
    self, Atajo, Columna, Disposicion, Lista, VentanaLista, ESTRECHO_AGENTES,
};
use crate::ui::hosts::{anchos_tabla, celdas};
use crate::ui::persistentes::cabecera_de_bloque;

/// Lo que ocupa delante de cada fila: la marca de selección, el glifo y un
/// espacio.
const PREFIJO: u16 = 3;
/// Filas que pide cada bloque antes de repartir lo que sobra a la actividad.
const FILAS_PETICIONES: usize = 5;
const FILAS_MODOS: usize = 6;
/// Lo mínimo de la actividad en la disposición de los cuatro bloques
/// (cabecera y tres filas) y de los otros (cabecera y una fila).
const ALTO_MINIMO_ACTIVIDAD: u16 = 4;
const ALTO_MINIMO_BLOQUE: u16 = 2;

/// Una columna de plantilla: su definición y el ancho máximo al que crece según
/// lo que haya en ella (el de `Columna` es el mínimo).
type PlantillaColumna = (Columna, u16);

const PLANTILLA_PETICIONES: [PlantillaColumna; 5] = [
    (Columna::fija(5, 1), 12),
    (Columna::fija(6, 1), 14),
    (Columna::fija(7, 2), 16),
    (Columna::flexible(12, 1), 0),
    (Columna::fija(9, 2), 9),
];

/// El modo, los destinos, lo que queda y, en las vías libres de las que el
/// servidor ha dicho algo (`LibreAgentes`), su sudo y cuántos hosts tiene
/// suspendidos (o si se está cerrando). Las dos últimas se ocultan si ninguna
/// fila las usa y, sin sitio, primero la de los suspendidos (la línea del modo
/// elegido lo dice entero).
const PLANTILLA_MODOS: [PlantillaColumna; 5] = [
    (Columna::fija(5, 1), 14),
    (Columna::flexible(8, 1), 0),
    (Columna::fija(5, 1), 11),
    (Columna::fija(18, 2), 18),
    (Columna::fija(8, 2), 14),
];

const PLANTILLA_CONECTADOS: [PlantillaColumna; 5] = [
    (Columna::fija(6, 1), 32),
    (Columna::fija(3, 3), 3),
    (Columna::fija(11, 2), 17),
    (Columna::fija(8, 1), 14),
    (Columna::fija(7, 4), 10),
];

const PLANTILLA_ACTIVIDAD: [PlantillaColumna; 8] = [
    (Columna::fija(8, 4).desde(60), 8),
    (Columna::fija(5, 3), 12),
    (Columna::fija(6, 2), 14),
    (Columna::fija(7, 3), 16),
    (Columna::flexible(10, 1), 0),
    (Columna::fija(8, 1), 16),
    (Columna::fija(5, 2), 5),
    (Columna::fija(7, 5).desde(110), 7),
];

/// Las columnas de una tabla con lo que hay en sus filas: las fijas ocupan lo
/// que mide su celda más larga, entre su mínimo y su tope; una columna que está
/// vacía en todas las filas se oculta.
fn ajustar_columnas(
    plantilla: &[PlantillaColumna],
    filas: &[Vec<(String, Style)>],
) -> Vec<Columna> {
    plantilla
        .iter()
        .enumerate()
        .map(|(indice, (columna, tope))| {
            let mas_larga = filas
                .iter()
                .filter_map(|fila| fila.get(indice))
                .map(|(texto, _)| texto.chars().count())
                .max()
                .unwrap_or(0);
            if mas_larga == 0 && columna.prioridad > 1 {
                return Columna {
                    desde: u16::MAX,
                    ..*columna
                };
            }
            if columna.flexible {
                return *columna;
            }
            let ancho = u16::try_from(mas_larga)
                .unwrap_or(u16::MAX)
                .clamp(columna.ancho, (*tope).max(columna.ancho));
            Columna { ancho, ..*columna }
        })
        .collect()
}

/// Una fila lista para pintar: lo que va delante y sus celdas.
type FilaTabla = (Vec<Span<'static>>, Vec<(String, Style)>);

/// Reparte el ancho entre las columnas de las filas y las pinta.
fn lineas_de(
    filas: Vec<FilaTabla>,
    plantilla: &[PlantillaColumna],
    ancho: u16,
    encoge: usize,
    tema: &Tema,
) -> Vec<Line<'static>> {
    let celdas_de_cada_fila: Vec<Vec<(String, Style)>> =
        filas.iter().map(|(_, celdas)| celdas.clone()).collect();
    let columnas = ajustar_columnas(plantilla, &celdas_de_cada_fila);
    let anchos = anchos_tabla(ancho, &columnas, encoge);
    filas
        .into_iter()
        .map(|(prefijo, celdas_de_la_fila)| {
            let mut spans = prefijo;
            spans.extend(celdas(celdas_de_la_fila, &anchos, tema.ascii));
            Line::from(spans)
        })
        .collect()
}

pub fn dibujar(marco: &mut Frame, area: Rect, app: &App, disp: &mut Disposicion) {
    let tema = &app.tema;
    let titulo = format!(" MAGI {} AGENTES ", tema.glifos.punto_medio);
    let bloque = Block::default()
        .borders(Borders::ALL)
        .border_set(tema.bordes())
        .title(Span::styled(
            titulo,
            Style::default()
                .fg(tema.paleta.acento)
                .add_modifier(Modifier::BOLD),
        ));
    let interior = bloque.inner(area);
    marco.render_widget(bloque, area);
    if interior.height == 0 || interior.width < 4 {
        return;
    }
    let ahora = Ahora::de_ahora();
    if area.width < ESTRECHO_AGENTES {
        dibujar_un_bloque(marco, interior, app, disp, &ahora);
    } else {
        dibujar_cuatro_bloques(marco, interior, app, disp, &ahora);
    }
}

/// El reloj de un pintado: la fecha de las comparaciones y la época de las
/// antigüedades.
pub(crate) struct Ahora {
    texto: String,
    epoca: i64,
}

impl Ahora {
    pub(crate) fn de_ahora() -> Self {
        Self {
            texto: crate::modelo::fecha_ahora(),
            epoca: chrono::Utc::now().timestamp(),
        }
    }
}

/// Un bloque cada vez, el que tiene el foco.
fn dibujar_un_bloque(
    marco: &mut Frame,
    area: Rect,
    app: &App,
    disp: &mut Disposicion,
    ahora: &Ahora,
) {
    match app.agentes.bloque {
        BloqueAgentes::Peticiones => bloque_peticiones(marco, area, app, disp, ahora, true),
        BloqueAgentes::Modos => bloque_modos(marco, area, app, disp, ahora, true),
        BloqueAgentes::Conectados => bloque_conectados(marco, area, app, disp, ahora, true),
        BloqueAgentes::Actividad => bloque_actividad(marco, area, app, disp, true),
    }
}

/// Peticiones, modos con los conectados al lado y actividad, apilados.
fn dibujar_cuatro_bloques(
    marco: &mut Frame,
    area: Rect,
    app: &App,
    disp: &mut Disposicion,
    ahora: &Ahora,
) {
    // MODOS a la izquierda (con algo más de sitio: sus destinos son lo que
    // más se lee) y CONECTADOS a la derecha.
    let izquierda = (area.width * 58 / 100)
        .max(40)
        .min(area.width.saturating_sub(30));
    let derecha = area.width.saturating_sub(izquierda + 1);
    let peticiones = app.agentes.peticiones_visibles().len();
    let modos = filas_de_modos(app, izquierda, ahora);
    let conectados = filas_de_conectados(app, derecha);
    let (alto_peticiones, alto_medio) =
        repartir_alto(area.height, peticiones, modos.max(conectados));
    let alto_actividad = area.height.saturating_sub(alto_peticiones + alto_medio);
    let peticiones_area = Rect::new(area.x, area.y, area.width, alto_peticiones);
    let medio = Rect::new(area.x, area.y + alto_peticiones, area.width, alto_medio);
    let actividad_area = Rect::new(
        area.x,
        area.y + alto_peticiones + alto_medio,
        area.width,
        alto_actividad,
    );
    bloque_peticiones(marco, peticiones_area, app, disp, ahora, false);

    let modos_area = Rect::new(medio.x, medio.y, izquierda, medio.height);
    let separador_area = Rect::new(medio.x + izquierda, medio.y, 1, medio.height);
    let conectados_area = Rect::new(medio.x + izquierda + 1, medio.y, derecha, medio.height);
    bloque_modos(marco, modos_area, app, disp, ahora, false);
    separador_vertical(marco, separador_area, &app.tema);
    bloque_conectados(marco, conectados_area, app, disp, ahora, false);

    bloque_actividad(marco, actividad_area, app, disp, false);
}

/// Las filas que pide MODOS con `ancho` columnas: las de la lista (y, con el
/// foco en el bloque, las de la línea con el modo elegido entero) o las de su
/// texto de vacío, partido.
fn filas_de_modos(app: &App, ancho: u16, ahora: &Ahora) -> usize {
    let visibles = app
        .agentes
        .modos_visibles(&app.hosts, &app.grupos, &ahora.texto);
    let retenciones = app.agentes.retenciones_visibles();
    let total = visibles.len() + retenciones.len();
    if total == 0 {
        return partir_vacio(texto_vacio_modos(app), ancho).len();
    }
    let linea = if app.agentes.bloque == BloqueAgentes::Modos {
        let ids = app.agentes.ids_modos(&app.hosts, &app.grupos, &ahora.texto);
        let elegida = app.agentes.cursor_modos.posicion(&ids);
        if let Some(modo) = visibles.get(elegida) {
            lineas_del_modo_elegido(app, modo, ancho, ahora).len()
        } else {
            retenciones
                .get(elegida.saturating_sub(visibles.len()))
                .map_or(0, |retencion| {
                    lineas_de_retencion_elegida(app, retencion, ancho).len()
                })
        }
    } else {
        0
    };
    total + linea
}

/// Las filas que pide CONECTADOS con `ancho` columnas: el aviso de la clave, si
/// lo hay, y las de la lista o las de su texto de vacío, partidos.
fn filas_de_conectados(app: &App, ancho: u16) -> usize {
    let aviso = aviso_de_clave(app).map_or(0, |aviso| partir_vacio(&aviso, ancho).len());
    let visibles = app.agentes.conectados_visibles().len();
    let lista = if visibles > 0 {
        visibles
    } else {
        partir_vacio(texto_vacio_conectados(app), ancho).len()
    };
    aviso + lista
}

/// El alto de PETICIONES y del bloque del medio (MODOS y CONECTADOS),
/// cabecera incluida: lo que piden, y lo que haga falta menos para que a la
/// actividad le queden su cabecera y tres filas.
fn repartir_alto(total: u16, peticiones: usize, medio: usize) -> (u16, u16) {
    let pide = |filas: usize, tope: usize| 1 + u16::try_from(filas.clamp(1, tope)).unwrap_or(1);
    let mut alto_peticiones = pide(peticiones, FILAS_PETICIONES);
    let mut alto_medio = pide(medio, FILAS_MODOS);
    while alto_peticiones + alto_medio + ALTO_MINIMO_ACTIVIDAD > total {
        if alto_medio > ALTO_MINIMO_BLOQUE {
            alto_medio -= 1;
        } else if alto_peticiones > ALTO_MINIMO_BLOQUE {
            alto_peticiones -= 1;
        } else {
            break;
        }
    }
    (alto_peticiones, alto_medio)
}

fn separador_vertical(marco: &mut Frame, area: Rect, tema: &Tema) {
    if area.width == 0 || area.height == 0 {
        return;
    }
    let lineas: Vec<Line<'static>> = (0..area.height)
        .map(|_| {
            Line::from(Span::styled(
                tema.glifos.separador.to_string(),
                Style::default().fg(tema.paleta.inactivo),
            ))
        })
        .collect();
    marco.render_widget(Paragraph::new(lineas), area);
}

// ---------------------------------------------------------------- utilidades

fn adaptar(texto: &str, tema: &Tema) -> String {
    disposicion::adaptar(texto, tema.ascii)
}

fn tenue(tema: &Tema) -> Style {
    Style::default().fg(tema.paleta.inactivo)
}

/// El título de un bloque con su filtro, si lo hay o se está escribiendo.
fn titulo_con_filtro(titulo: String, app: &App, bloque: BloqueAgentes) -> String {
    let filtro = &app.agentes.filtros[bloque.indice()];
    let escribiendo = app.agentes.filtrando && app.agentes.bloque == bloque;
    if filtro.is_empty() && !escribiendo {
        return titulo;
    }
    let cursor = if escribiendo {
        super::tecla(&app.tema, "▏", "|")
    } else {
        ""
    };
    format!("{titulo}   / {filtro}{cursor}")
}

/// La cabecera de un bloque; en una vista de un solo bloque dice en cuál de
/// los cuatro está.
fn cabecera(
    titulo: String,
    derecha: Option<(String, Color)>,
    bloque: BloqueAgentes,
    area: Rect,
    app: &App,
    solo: bool,
) -> Line<'static> {
    let tema = &app.tema;
    let derecha = if solo {
        Some((
            format!(
                "{} {}/{}",
                tema.glifos.tab,
                bloque.indice() + 1,
                BloqueAgentes::TODOS.len()
            ),
            tema.paleta.inactivo,
        ))
    } else {
        derecha
    };
    let enfocado = app.agentes.bloque == bloque;
    cabecera_de_bloque(&titulo, derecha, area.width, enfocado, tema)
}

/// Las filas de una lista bajo su cabecera: la ventana que deja a la vista la
/// elegida, registrada para las teclas de página.
#[allow(clippy::too_many_arguments)]
fn pintar_filas(
    marco: &mut Frame,
    area: Rect,
    filas: Vec<Line<'static>>,
    elegida: usize,
    ancla: usize,
    lista: Lista,
    disp: &mut Disposicion,
) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let visibles = usize::from(area.height);
    let inicio = disposicion::ventana(ancla, elegida, visibles, filas.len());
    disp.registrar(
        lista,
        VentanaLista {
            inicio,
            filas: visibles,
            total: filas.len(),
        },
    );
    let lineas: Vec<Line<'static>> = filas.into_iter().skip(inicio).take(visibles).collect();
    marco.render_widget(Paragraph::new(lineas), area);
}

/// Una lista vacía: se registra sin filas y se pinta su texto.
fn lista_vacia(
    marco: &mut Frame,
    area: Rect,
    lineas: Vec<Line<'static>>,
    lista: Lista,
    disp: &mut Disposicion,
) {
    disp.registrar(
        lista,
        VentanaLista {
            inicio: 0,
            filas: usize::from(area.height),
            total: 0,
        },
    );
    if area.height > 0 {
        marco.render_widget(Paragraph::new(lineas), area);
    }
}

/// Un texto suelto de un bloque (el de vacío o un aviso) partido por palabras
/// en renglones del ancho del bloque, con sangría de dos.
fn partir_vacio(texto: &str, ancho: u16) -> Vec<String> {
    crate::ui::snippets::partir(texto, usize::from(ancho).saturating_sub(2))
}

/// Un texto suelto de un bloque, partido y con su estilo: cabe entero si el
/// bloque tiene las filas (las pide al repartir el alto).
fn lineas_sueltas(texto: &str, area: Rect, estilo: Style, tema: &Tema) -> Vec<Line<'static>> {
    partir_vacio(&adaptar(texto, tema), area.width)
        .into_iter()
        .map(|renglon| Line::from(Span::styled(format!("  {renglon}"), estilo)))
        .collect()
}

/// Las líneas tenues de un bloque vacío.
fn vacio(texto: &str, area: Rect, tema: &Tema) -> Vec<Line<'static>> {
    lineas_sueltas(texto, area, tenue(tema), tema)
}

fn marca_de_seleccion(elegida: bool, tema: &Tema) -> &'static str {
    if elegida {
        tema.glifos.seleccion
    } else {
        " "
    }
}

fn estilo_fila(elegida: bool, tema: &Tema) -> Style {
    let base = Style::default().fg(tema.paleta.texto);
    if elegida {
        base.add_modifier(Modifier::BOLD)
    } else {
        base
    }
}

/// Reparte un bloque en su cabecera y el resto.
fn partir_cabecera(area: Rect) -> (Rect, Rect) {
    let cabecera = Rect::new(area.x, area.y, area.width, area.height.min(1));
    let resto = Rect::new(
        area.x,
        area.y + cabecera.height,
        area.width,
        area.height.saturating_sub(cabecera.height),
    );
    (cabecera, resto)
}

fn servidor_vivo(app: &App) -> bool {
    app.servidor_de_agentes_vivo()
}

/// La derecha de una cabecera cuando no hay servidor: lo dice en rojo.
fn sin_servidor_a_la_derecha(app: &App) -> Option<(String, Color)> {
    (!servidor_vivo(app)).then(|| {
        (
            "sin conexión con el servidor".to_string(),
            app.tema.paleta.critico,
        )
    })
}

// --------------------------------------------------------------- PETICIONES

fn bloque_peticiones(
    marco: &mut Frame,
    area: Rect,
    app: &App,
    disp: &mut Disposicion,
    ahora: &Ahora,
    solo: bool,
) {
    if area.height == 0 {
        return;
    }
    let tema = &app.tema;
    let punto = tema.glifos.punto_medio;
    let (zona_cabecera, zona_filas) = partir_cabecera(area);
    let pendientes = app.agentes.pendientes().len();
    let titulo = titulo_con_filtro(
        format!("PETICIONES {punto} {pendientes}"),
        app,
        BloqueAgentes::Peticiones,
    );
    marco.render_widget(
        Paragraph::new(cabecera(
            titulo,
            sin_servidor_a_la_derecha(app),
            BloqueAgentes::Peticiones,
            zona_cabecera,
            app,
            solo,
        )),
        zona_cabecera,
    );
    let visibles = app.agentes.peticiones_visibles();
    if visibles.is_empty() {
        let texto = if !servidor_vivo(app) {
            "sin conexión con el servidor de sesiones: no se sabe de peticiones"
        } else if pendientes > 0 {
            "ninguna coincide con el filtro"
        } else {
            "sin peticiones"
        };
        lista_vacia(
            marco,
            zona_filas,
            vacio(texto, zona_filas, tema),
            Lista::AgentesPeticiones,
            disp,
        );
        return;
    }
    let ids: Vec<u64> = visibles.iter().map(|p| p.id).collect();
    let elegida = app.agentes.cursor_peticiones.posicion(&ids);
    let ancho = zona_filas.width.saturating_sub(PREFIJO);
    let filas: Vec<FilaTabla> = visibles
        .iter()
        .enumerate()
        .map(|(indice, peticion)| fila_de_peticion(app, peticion, indice == elegida, ahora))
        .collect();
    pintar_filas(
        marco,
        zona_filas,
        lineas_de(filas, &PLANTILLA_PETICIONES, ancho, 3, tema),
        elegida,
        app.agentes.cursor_peticiones.inicio,
        Lista::AgentesPeticiones,
        disp,
    );
}

fn fila_de_peticion(
    app: &App,
    peticion: &InfoPeticionAgente,
    elegida: bool,
    ahora: &Ahora,
) -> FilaTabla {
    let tema = &app.tema;
    let texto = estilo_fila(elegida, tema);
    let prefijo = vec![
        Span::styled(marca_de_seleccion(elegida, tema).to_string(), texto),
        Span::styled(
            adaptar("⚠", tema),
            Style::default()
                .fg(tema.paleta.acento)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
    ];
    let edad = hace(ahora.epoca - peticion.creada_epoca);
    (
        prefijo,
        vec![
            (peticion.agente.clone(), texto),
            (peticion.host.clone(), texto),
            (peticion.herramienta.clone(), tenue(tema)),
            (peticion.resumen.clone(), texto),
            (edad, tenue(tema)),
        ],
    )
}

// -------------------------------------------------------------------- MODOS

fn bloque_modos(
    marco: &mut Frame,
    area: Rect,
    app: &App,
    disp: &mut Disposicion,
    ahora: &Ahora,
    solo: bool,
) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let tema = &app.tema;
    let punto = tema.glifos.punto_medio;
    let (zona_cabecera, zona_filas) = partir_cabecera(area);
    let visibles = app
        .agentes
        .modos_visibles(&app.hosts, &app.grupos, &ahora.texto);
    let retenciones = app.agentes.retenciones_visibles();
    let total = visibles.len() + retenciones.len();
    let vigentes = app.agentes.modos_vigentes(&ahora.texto);
    let titulo = titulo_con_filtro(
        format!("MODOS {punto} {vigentes}"),
        app,
        BloqueAgentes::Modos,
    );
    marco.render_widget(
        Paragraph::new(cabecera(
            titulo,
            None,
            BloqueAgentes::Modos,
            zona_cabecera,
            app,
            solo,
        )),
        zona_cabecera,
    );
    if total == 0 {
        lista_vacia(
            marco,
            zona_filas,
            vacio(texto_vacio_modos(app), zona_filas, tema),
            Lista::AgentesModos,
            disp,
        );
        return;
    }
    let ids = app.agentes.ids_modos(&app.hosts, &app.grupos, &ahora.texto);
    let elegida = app.agentes.cursor_modos.posicion(&ids);
    // Con el foco en MODOS, bajo la lista y siempre a la vista, el modo
    // elegido entero: en la fila los destinos se recortan, y `r` y `x` actúan
    // sobre él. La lista conserva al menos una fila.
    let mut zona_lista = zona_filas;
    if app.agentes.bloque == BloqueAgentes::Modos && zona_filas.height > 1 {
        let lineas = if let Some(modo) = visibles.get(elegida) {
            Some(lineas_del_modo_elegido(app, modo, zona_filas.width, ahora))
        } else {
            retenciones
                .get(elegida.saturating_sub(visibles.len()))
                .map(|retencion| lineas_de_retencion_elegida(app, retencion, zona_filas.width))
        };
        if let Some(lineas) = lineas {
            let alto = u16::try_from(lineas.len())
                .unwrap_or(u16::MAX)
                .min(zona_filas.height - 1);
            // Justo debajo de la última fila (o del hueco que deja la lista
            // si no caben todas).
            let filas_lista = u16::try_from(total)
                .unwrap_or(u16::MAX)
                .clamp(1, zona_filas.height - alto);
            zona_lista.height = filas_lista;
            let zona_linea = Rect::new(
                zona_filas.x,
                zona_filas.y + filas_lista,
                zona_filas.width,
                alto,
            );
            marco.render_widget(Paragraph::new(lineas), zona_linea);
        }
    }
    let ancho = zona_lista.width.saturating_sub(PREFIJO);
    let filas: Vec<FilaTabla> = visibles
        .iter()
        .enumerate()
        .map(|(indice, modo)| fila_de_modo(app, modo, indice == elegida, ahora))
        .chain(retenciones.iter().enumerate().map(|(indice, retencion)| {
            fila_de_retencion(app, retencion, visibles.len() + indice == elegida, ahora)
        }))
        .collect();
    pintar_filas(
        marco,
        zona_lista,
        lineas_de(filas, &PLANTILLA_MODOS, ancho, 1, tema),
        elegida,
        app.agentes.cursor_modos.inicio,
        Lista::AgentesModos,
        disp,
    );
}

/// El modo entero, como lo dice la línea bajo MODOS: «mirar · grupo
/// produccion-eu, etiqueta web · hasta 21:10». La vía libre dice lo que le
/// queda («quedan 42 min»), como en su fila.
fn texto_del_modo_entero(app: &App, modo: &ModoDado, ahora: &Ahora) -> String {
    let punto = app.tema.glifos.punto_medio;
    let cuando = if modo.empieza_en_futuro(&ahora.texto) {
        "no vale: empieza en el futuro".to_string()
    } else if !modo.vigente(&ahora.texto) {
        "caducado".to_string()
    } else if modo.modo == ModoAgente::Libre {
        format!("quedan {}", texto_de_caducidad(modo, ahora))
    } else {
        format!("hasta {}", texto_de_caducidad(modo, ahora))
    };
    format!(
        "{} {punto} {} {punto} {cuando}",
        modo.modo.para_persona(),
        texto_de_destinos(&modo.destinos, &app.hosts, &app.grupos)
    )
}

/// La línea fija bajo MODOS con el modo elegido entero, partida en renglones
/// por columnas (nada se recorta: las continuaciones van sangradas).
fn lineas_del_modo_elegido(
    app: &App,
    modo: &ModoDado,
    ancho: u16,
    ahora: &Ahora,
) -> Vec<Line<'static>> {
    let tema = &app.tema;
    let estilo = if !modo.vigente(&ahora.texto) {
        tenue(tema)
    } else if modo.modo == ModoAgente::Libre {
        Style::default().fg(tema.paleta.critico)
    } else {
        Style::default().fg(tema.paleta.texto)
    };
    let linea = Line::from(vec![
        Span::styled(format!("  {} ", tema.glifos.seleccion), tenue(tema)),
        Span::styled(
            adaptar(&texto_del_modo_entero(app, modo, ahora), tema),
            estilo.add_modifier(Modifier::BOLD),
        ),
    ]);
    let mut lineas = crate::ui::dialogos::envolver(&linea, usize::from(ancho), 4);
    // De una vía libre vigente, cada host con lo que dice el servidor: su
    // sudo (`s` lo olvida) y, si está suspendido, por qué (`a` lo acepta).
    if modo.modo == ModoAgente::Libre && modo.vigente(&ahora.texto) {
        for libre in app.agentes.libres_del_modo(modo.id) {
            let linea = Line::from(vec![
                Span::raw("    "),
                Span::styled(
                    adaptar(&texto_del_host_libre(libre, tema), tema),
                    Style::default().fg(tema.paleta.critico),
                ),
            ]);
            lineas.extend(crate::ui::dialogos::envolver(&linea, usize::from(ancho), 6));
        }
    }
    lineas
}

/// Cuándo empezó una retención, en la forma corta de la vista.
pub(crate) fn cuando_de_retencion(epoca: i64, ahora: &Ahora) -> String {
    let Some(fecha) = chrono::DateTime::from_timestamp(epoca, 0) else {
        return "?".to_string();
    };
    let local = fecha.with_timezone(&chrono::Local);
    let ahora_local = chrono::DateTime::from_timestamp(ahora.epoca, 0)
        .map(|fecha| fecha.with_timezone(&chrono::Local));
    if let Some(ahora_local) = ahora_local {
        if local.date_naive() == ahora_local.date_naive() {
            return local.format("%H:%M").to_string();
        }
        if ahora_local
            .date_naive()
            .pred_opt()
            .is_some_and(|ayer| local.date_naive() == ayer)
        {
            return format!("ayer {}", local.format("%H:%M"));
        }
    }
    local.format("%d/%m %H:%M").to_string()
}

/// La hora de una retención respecto al reloj de este equipo (para el panel).
pub(crate) fn cuando_de_retencion_actual(epoca: i64) -> String {
    cuando_de_retencion(epoca, &Ahora::de_ahora())
}

/// La línea fija bajo MODOS cuando la elegida es un host con sudo retenido.
fn lineas_de_retencion_elegida(
    app: &App,
    retencion: &InfoRetencionSudo,
    ancho: u16,
) -> Vec<Line<'static>> {
    let tema = &app.tema;
    let ahora = Ahora::de_ahora();
    let cuando = cuando_de_retencion(retencion.desde_epoca, &ahora);
    let texto = format!(
        "sudo retenido · {} · desde {} · {} · l liberar",
        retencion.host,
        cuando,
        motivo_retencion_largo(&retencion.motivo)
    );
    let linea = Line::from(vec![
        Span::styled(format!("  {} ", tema.glifos.seleccion), tenue(tema)),
        Span::styled(
            adaptar(&texto, tema),
            Style::default()
                .fg(tema.paleta.acento)
                .add_modifier(Modifier::BOLD),
        ),
    ]);
    crate::ui::dialogos::envolver(&linea, usize::from(ancho), 4)
}

fn fila_de_retencion(
    app: &App,
    retencion: &InfoRetencionSudo,
    elegida: bool,
    ahora: &Ahora,
) -> FilaTabla {
    let tema = &app.tema;
    let base = Style::default().fg(tema.paleta.acento);
    let base = if elegida {
        base.add_modifier(Modifier::BOLD)
    } else {
        base
    };
    let prefijo = vec![
        Span::styled(marca_de_seleccion(elegida, tema).to_string(), base),
        Span::styled(adaptar("⚠", tema), Style::default().fg(tema.paleta.acento)),
        Span::raw(" "),
    ];
    let cuando = cuando_de_retencion(retencion.desde_epoca, ahora);
    (
        prefijo,
        vec![
            ("sudo retenido".to_string(), base),
            (retencion.host.clone(), base),
            (cuando, tenue(tema)),
            (retencion.motivo_corto().to_string(), base),
            (
                if retencion.ptrace && retencion.motivo != "ptrace" {
                    "ptrace abierto".to_string()
                } else {
                    String::new()
                },
                base,
            ),
        ],
    )
}

/// Lo que se dice de un host de una vía libre bajo MODOS: «web-01 · sudo:
/// hasta el fin (s lo olvida)» o «web-05 · suspendida: grupo docker: … (a la
/// acepta)».
fn texto_del_host_libre(libre: &InfoLibreHost, tema: &Tema) -> String {
    let punto = tema.glifos.punto_medio;
    let estado = match libre.estado {
        EstadoLibre::Abierta => match libre.sudo {
            SudoLibre::Permitido => "sudo: hasta el fin (s lo olvida)".to_string(),
            SudoLibre::PidePermiso => "sudo: pide permiso".to_string(),
        },
        EstadoLibre::Suspendida => {
            let motivo = libre.avisos.join(&format!(" {punto} "));
            if motivo.is_empty() {
                "suspendida (a la acepta)".to_string()
            } else {
                format!("suspendida: {motivo} (a la acepta)")
            }
        }
        EstadoLibre::Cerrando => "cerrando: mirando lo que cambió".to_string(),
    };
    format!("{} {punto} {estado}", libre.host)
}

/// Las columnas de una vía libre en su fila de MODOS: su sudo («sudo: hasta
/// el fin» si algún host lo tiene, «sudo: pide permiso» si no) y cuántos hosts
/// tiene suspendidos (o «cerrando»). Vacías si el servidor no ha dicho nada de
/// ella: no se afirma lo que no se sabe.
fn columnas_de_la_via_libre(app: &App, modo: &ModoDado, ahora: &Ahora) -> (String, String) {
    if modo.modo != ModoAgente::Libre || !modo.vigente(&ahora.texto) {
        return (String::new(), String::new());
    }
    let hosts = app.agentes.libres_del_modo(modo.id);
    if hosts.is_empty() {
        return (String::new(), String::new());
    }
    let sudo = if hosts.iter().any(|libre| libre.sudo == SudoLibre::Permitido) {
        "sudo: hasta el fin"
    } else {
        "sudo: pide permiso"
    };
    let suspendidas = hosts
        .iter()
        .filter(|libre| libre.estado == EstadoLibre::Suspendida)
        .count();
    let estado = if hosts
        .iter()
        .any(|libre| libre.estado == EstadoLibre::Cerrando)
    {
        "cerrando".to_string()
    } else {
        match suspendidas {
            0 => String::new(),
            1 => "1 suspendida".to_string(),
            n => format!("{n} suspendidas"),
        }
    };
    (sudo.to_string(), estado)
}

/// Lo que dice MODOS sin filas.
fn texto_vacio_modos(app: &App) -> &'static str {
    if app.agentes.modos.iter().any(|modo| !modo.esta_quitado()) {
        "ningún modo coincide con el filtro"
    } else {
        "sin modos: los agentes no ven ningún host (m da uno)"
    }
}

/// Hasta cuándo vale un modo vigente: lo que le queda en la vía libre («42
/// min»: dura poco y se mira el reloj) y la hora en los demás («21:10», o «01/01
/// 18:00» si es otro día); «caducado» si ya no vale.
fn texto_de_caducidad(modo: &ModoDado, ahora: &Ahora) -> String {
    if modo.empieza_en_futuro(&ahora.texto) {
        return "no vale: empieza en el futuro".to_string();
    }
    if !modo.vigente(&ahora.texto) {
        return "caducado".to_string();
    }
    if modo.modo == ModoAgente::Libre {
        let restante = chrono::DateTime::parse_from_rfc3339(&modo.caduca_en)
            .ok()
            .map(|caduca| caduca.timestamp() - ahora.epoca)
            .unwrap_or(0);
        let minutos = u64::try_from(restante).unwrap_or(0).div_ceil(60);
        return texto_de_restante(minutos);
    }
    texto_de_fecha(&modo.caduca_en).unwrap_or_else(|| "?".to_string())
}

fn fila_de_modo(app: &App, modo: &ModoDado, elegida: bool, ahora: &Ahora) -> FilaTabla {
    let tema = &app.tema;
    let vigente = modo.vigente(&ahora.texto);
    // La vía libre, en rojo (y siempre con su nombre: el color no es lo único
    // que lo dice).
    let base = if !vigente {
        tenue(tema)
    } else if modo.modo == ModoAgente::Libre {
        Style::default().fg(tema.paleta.critico)
    } else {
        Style::default().fg(tema.paleta.texto)
    };
    let base = if elegida {
        base.add_modifier(Modifier::BOLD)
    } else {
        base
    };
    let (glifo, color) = if !vigente {
        (tema.glifos.desconectado, tema.paleta.inactivo)
    } else if modo.modo == ModoAgente::Libre {
        (tema.glifos.conectado, tema.paleta.critico)
    } else {
        (tema.glifos.conectado, tema.paleta.correcto)
    };
    let prefijo = vec![
        Span::styled(marca_de_seleccion(elegida, tema).to_string(), base),
        Span::styled(glifo.to_string(), Style::default().fg(color)),
        Span::raw(" "),
    ];
    let (sudo, estado) = columnas_de_la_via_libre(app, modo, ahora);
    (
        prefijo,
        vec![
            (modo.modo.para_persona().to_string(), base),
            (
                texto_de_destinos(&modo.destinos, &app.hosts, &app.grupos),
                base,
            ),
            (
                texto_de_caducidad(modo, ahora),
                if vigente { tenue(tema) } else { base },
            ),
            (sudo, base),
            (estado, base),
        ],
    )
}

// --------------------------------------------------------------- CONECTADOS

/// Lo que hay que decir de `agentes.clave` si no está bien (el servidor no lo
/// lee nunca, pero sin él `magi mcp` no se conecta).
fn aviso_de_clave(app: &App) -> Option<String> {
    match app.agentes.fichero.as_ref()? {
        EstadoFichero::Bien => None,
        EstadoFichero::Falta => Some("falta agentes.clave: R la rehace".to_string()),
        EstadoFichero::NoSeguro(motivo) => Some(format!("{}: R la rehace", motivo.texto())),
        EstadoFichero::NoCoincide => {
            Some("agentes.clave no es la clave guardada: R la rehace".to_string())
        }
    }
}

/// Lo que dice CONECTADOS sin filas.
fn texto_vacio_conectados(app: &App) -> &'static str {
    if app.agentes.clave.is_none() {
        "Sin clave: pulsa c para configurar un agente"
    } else if !servidor_vivo(app) {
        "sin conexión con el servidor de sesiones"
    } else if !app.agentes.conectados.is_empty() {
        "ninguno coincide con el filtro"
    } else {
        "ningún agente conectado: c configura uno"
    }
}

fn bloque_conectados(
    marco: &mut Frame,
    area: Rect,
    app: &App,
    disp: &mut Disposicion,
    ahora: &Ahora,
    solo: bool,
) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let tema = &app.tema;
    let punto = tema.glifos.punto_medio;
    let (zona_cabecera, mut zona_filas) = partir_cabecera(area);
    let visibles = app.agentes.conectados_visibles();
    let titulo = titulo_con_filtro(
        format!("CONECTADOS {punto} {}", app.agentes.conectados.len()),
        app,
        BloqueAgentes::Conectados,
    );
    // A la derecha, la clave por su prefijo (o que no hay servidor); sin
    // sitio para «clave», el prefijo solo, que ya dice lo que es.
    let derecha = sin_servidor_a_la_derecha(app).or_else(|| {
        app.agentes.clave.as_ref().map(|clave| {
            let largo = format!("clave {}", clave.clave_prefijo);
            let cabe = titulo.chars().count() + largo.chars().count() + 5
                <= usize::from(zona_cabecera.width);
            (
                if cabe {
                    largo
                } else {
                    clave.clave_prefijo.clone()
                },
                tema.paleta.inactivo,
            )
        })
    });
    marco.render_widget(
        Paragraph::new(cabecera(
            titulo,
            derecha,
            BloqueAgentes::Conectados,
            zona_cabecera,
            app,
            solo,
        )),
        zona_cabecera,
    );
    // Lo que falla en `agentes.clave`, encima de la lista y en rojo.
    if let Some(aviso) = aviso_de_clave(app) {
        let lineas = lineas_sueltas(
            &format!("{} {aviso}", tema.glifos.error),
            zona_filas,
            Style::default().fg(tema.paleta.critico),
            tema,
        );
        let alto = u16::try_from(lineas.len())
            .unwrap_or(u16::MAX)
            .min(zona_filas.height);
        if alto > 0 {
            let zona_aviso = Rect::new(zona_filas.x, zona_filas.y, zona_filas.width, alto);
            marco.render_widget(Paragraph::new(lineas), zona_aviso);
            zona_filas = Rect::new(
                zona_filas.x,
                zona_filas.y + alto,
                zona_filas.width,
                zona_filas.height - alto,
            );
        }
    }
    if visibles.is_empty() {
        let texto = texto_vacio_conectados(app);
        let lineas = if app.agentes.clave.is_none() {
            lineas_sueltas(
                texto,
                zona_filas,
                Style::default().fg(tema.paleta.acento),
                tema,
            )
        } else {
            vacio(texto, zona_filas, tema)
        };
        lista_vacia(marco, zona_filas, lineas, Lista::AgentesConectados, disp);
        return;
    }
    let ids: Vec<u32> = visibles.iter().map(|c| c.puerta_id).collect();
    let elegida = app.agentes.cursor_conectados.posicion(&ids);
    let ancho = zona_filas.width.saturating_sub(PREFIJO);
    let filas: Vec<FilaTabla> = visibles
        .iter()
        .enumerate()
        .map(|(indice, conectado)| fila_de_conectado(app, conectado, indice == elegida, ahora))
        .collect();
    pintar_filas(
        marco,
        zona_filas,
        lineas_de(filas, &PLANTILLA_CONECTADOS, ancho, 2, tema),
        elegida,
        app.agentes.cursor_conectados.inicio,
        Lista::AgentesConectados,
        disp,
    );
}

/// «14:02:11» o, si es de otro día, «07/12 14:02».
fn desde_cuando(epoca: i64) -> String {
    chrono::DateTime::from_timestamp(epoca, 0)
        .map(|momento| {
            let local = momento.with_timezone(&chrono::Local);
            if local.date_naive() == chrono::Local::now().date_naive() {
                local.format("%H:%M").to_string()
            } else {
                local.format("%d/%m %H:%M").to_string()
            }
        })
        .unwrap_or_default()
}

fn fila_de_conectado(
    app: &App,
    conectado: &InfoAgenteConectado,
    elegida: bool,
    ahora: &Ahora,
) -> FilaTabla {
    let tema = &app.tema;
    let texto = estilo_fila(elegida, tema);
    let ultima = conectado.ultima_llamada_epoca.map_or_else(
        || "sin llamadas".to_string(),
        |epoca| hace(ahora.epoca - epoca),
    );
    let vivas = match conectado.peticiones_vivas {
        0 => String::new(),
        1 => "1 viva".to_string(),
        n => format!("{n} vivas"),
    };
    let prefijo = vec![
        Span::styled(marca_de_seleccion(elegida, tema).to_string(), texto),
        Span::styled(
            tema.glifos.conectado.to_string(),
            Style::default().fg(tema.paleta.correcto),
        ),
        Span::raw(" "),
    ];
    (
        prefijo,
        vec![
            (conectado.nombre.clone(), texto),
            (texto_de_cliente(conectado.cliente).to_string(), tenue(tema)),
            (
                format!("desde {}", desde_cuando(conectado.desde_epoca)),
                tenue(tema),
            ),
            (ultima, tenue(tema)),
            (vivas, Style::default().fg(tema.paleta.acento)),
        ],
    )
}

// --------------------------------------------------------------- ACTIVIDAD

fn bloque_actividad(marco: &mut Frame, area: Rect, app: &App, disp: &mut Disposicion, solo: bool) {
    if area.height == 0 || area.width == 0 {
        return;
    }
    let tema = &app.tema;
    let (zona_cabecera, zona_filas) = partir_cabecera(area);
    let visibles = app.agentes.actividad_visible();
    let titulo = titulo_con_filtro(
        format!(
            "ACTIVIDAD {} {}",
            tema.glifos.punto_medio,
            app.agentes.actividad.len()
        ),
        app,
        BloqueAgentes::Actividad,
    );
    marco.render_widget(
        Paragraph::new(cabecera(
            titulo,
            sin_servidor_a_la_derecha(app),
            BloqueAgentes::Actividad,
            zona_cabecera,
            app,
            solo,
        )),
        zona_cabecera,
    );
    if visibles.is_empty() {
        let texto = if !app.agentes.actividad.is_empty() {
            "nada coincide con el filtro"
        } else if !servidor_vivo(app) {
            "sin conexión con el servidor de sesiones"
        } else {
            "sin actividad: lo que hagan los agentes sale aquí"
        };
        lista_vacia(
            marco,
            zona_filas,
            vacio(texto, zona_filas, tema),
            Lista::AgentesActividad,
            disp,
        );
        return;
    }
    let ids: Vec<u64> = visibles.iter().map(|a| a.id).collect();
    let elegida = app.agentes.cursor_actividad.posicion(&ids);
    let ancho = zona_filas.width.saturating_sub(2);
    let filas: Vec<FilaTabla> = visibles
        .iter()
        .enumerate()
        .map(|(indice, fila)| fila_de_actividad(app, fila, indice == elegida))
        .collect();
    pintar_filas(
        marco,
        zona_filas,
        lineas_de(filas, &PLANTILLA_ACTIVIDAD, ancho, 4, tema),
        elegida,
        app.agentes.cursor_actividad.inicio,
        Lista::AgentesActividad,
        disp,
    );
}

/// El glifo de un estado y su color, para ACTIVIDAD (aquí) y para ÚLTIMO (el
/// panel de agentes de la pestaña). En ASCII, `texto_ascii` degrada `✓` a `+`;
/// el panel dice `ok`, como PREPARADO.
pub(crate) fn glifo_de_estado(estado: EstadoPeticion, tema: &Tema) -> (&'static str, Color) {
    match estado {
        EstadoPeticion::Hecha => ("✓", tema.paleta.correcto),
        EstadoPeticion::Pendiente => ("⚠", tema.paleta.acento),
        EstadoPeticion::EnCurso => ("…", tema.paleta.acento),
        EstadoPeticion::Denegada
        | EstadoPeticion::Rechazada
        | EstadoPeticion::Caducada
        | EstadoPeticion::Cancelada
        | EstadoPeticion::Cortada
        | EstadoPeticion::Fallida => ("✕", tema.paleta.critico),
    }
}

/// Lo que dice una fila de ACTIVIDAD (o de ÚLTIMO, en el panel de agentes de la
/// pestaña) de su estado: lo que mandó el servidor («0», «3,1 KiB»…) y, si no
/// mandó nada, la palabra del estado.
pub(crate) fn palabra_de_estado(fila: &InfoActividadAgente) -> String {
    let palabra = match fila.estado {
        EstadoPeticion::Hecha => "hecha",
        EstadoPeticion::Pendiente => "pendiente",
        EstadoPeticion::EnCurso => "en curso",
        EstadoPeticion::Denegada => "denegada",
        EstadoPeticion::Rechazada => "rechazada",
        EstadoPeticion::Caducada => "caducada",
        EstadoPeticion::Cancelada => "cancelada",
        EstadoPeticion::Cortada => "cortada",
        EstadoPeticion::Fallida => "fallida",
    };
    let resumen = fila.resumen.trim();
    match fila.estado {
        // Estas dos palabras ya lo dicen todo.
        EstadoPeticion::Pendiente | EstadoPeticion::EnCurso => palabra.to_string(),
        _ if resumen.is_empty() => palabra.to_string(),
        _ => resumen.to_string(),
    }
}

/// «0,2 s», «12,4 s» o «3 min».
#[must_use]
pub fn duracion_corta(milisegundos: u64) -> String {
    if milisegundos < 1000 {
        return format!("{milisegundos} ms");
    }
    let segundos = milisegundos as f64 / 1000.0;
    if segundos < 60.0 {
        return format!("{segundos:.1} s").replace('.', ",");
    }
    format!("{} min", milisegundos / 60_000)
}

/// «14:02:11» en la hora de este equipo.
fn hora_de(epoca: i64) -> String {
    chrono::DateTime::from_timestamp(epoca, 0)
        .map(|momento| {
            momento
                .with_timezone(&chrono::Local)
                .format("%H:%M:%S")
                .to_string()
        })
        .unwrap_or_default()
}

fn fila_de_actividad(app: &App, fila: &InfoActividadAgente, elegida: bool) -> FilaTabla {
    let tema = &app.tema;
    let texto = estilo_fila(elegida, tema);
    let (glifo, color) = glifo_de_estado(fila.estado, tema);
    let estado = adaptar(&format!("{glifo} {}", palabra_de_estado(fila)), tema);
    let duracion = fila.duracion_ms.map(duracion_corta).unwrap_or_default();
    let prefijo = vec![
        Span::styled(marca_de_seleccion(elegida, tema).to_string(), texto),
        Span::raw(" "),
    ];
    (
        prefijo,
        vec![
            (hora_de(fila.epoca), tenue(tema)),
            (fila.agente.clone(), texto),
            (fila.host.clone(), texto),
            (fila.herramienta.clone(), tenue(tema)),
            (fila.objetivo.clone(), texto),
            (estado, Style::default().fg(color)),
            // Lo hecho por la vía libre, marcado (en rojo y con su palabra).
            (
                if fila.libre {
                    "libre".to_string()
                } else {
                    String::new()
                },
                Style::default().fg(tema.paleta.critico),
            ),
            (duracion, tenue(tema)),
        ],
    )
}

// ------------------------------------------------------------------ atajos

/// Los atajos de la barra según el bloque con el foco (sin `?`, que añade la
/// barra al final). `X` va siempre: es el freno de emergencia.
pub fn atajos(app: &App, disp: &Disposicion) -> Vec<Atajo> {
    let tema = &app.tema;
    let intro = super::tecla(tema, "↵", "enter");
    let mover = super::tecla(tema, "↓↑", "j/k");
    let tab = super::tecla(tema, "⇥", "tab");
    let mut atajos = Vec::new();
    if app.agentes.filtrando {
        return vec![
            Atajo::new(intro, "aceptar el filtro", 1),
            Atajo::new("esc", "quitarlo", 1),
        ];
    }
    // Con un solo bloque a la vista, `Tab` lleva al siguiente.
    if disp.area.width < ESTRECHO_AGENTES {
        atajos.push(Atajo::new(tab, "bloque", 1));
    }
    match app.agentes.bloque {
        BloqueAgentes::Peticiones => atajos.extend([
            Atajo::new(intro, "revisar", 1),
            Atajo::new("m", "modo", 2),
            Atajo::new("c", "configurar", 2),
        ]),
        BloqueAgentes::Modos => {
            atajos.extend([
                Atajo::new("m", "modo", 1),
                Atajo::new("r", "renovar", 1),
                Atajo::new("x", "quitar", 1),
            ]);
            // De la vía libre elegida, lo que se puede hacer con sus hosts.
            let ahora = crate::modelo::fecha_ahora();
            if let Some(modo) = app
                .agentes
                .modo_actual(&app.hosts, &app.grupos, &ahora)
                .filter(|modo| modo.modo == ModoAgente::Libre && modo.vigente(&ahora))
            {
                let hosts = app.agentes.libres_del_modo(modo.id);
                if hosts
                    .iter()
                    .any(|libre| libre.estado == EstadoLibre::Suspendida)
                {
                    atajos.push(Atajo::new("a", "aceptar", 1));
                }
                if hosts.iter().any(|libre| libre.sudo == SudoLibre::Permitido) {
                    atajos.push(Atajo::new("s", "olvidar sudo", 1));
                }
            }
            if !app.agentes.retenciones_visibles().is_empty() {
                atajos.push(Atajo::new("l", "liberar sudo", 3));
            }
            atajos.push(Atajo::new("c", "configurar", 3));
        }
        BloqueAgentes::Conectados => atajos.extend([
            Atajo::new("c", "configurar", 1),
            Atajo::new("R", "rehacer clave", 2),
            Atajo::new("m", "modo", 2),
        ]),
        BloqueAgentes::Actividad => atajos.extend([
            Atajo::new(intro, "lo que vio", 1),
            Atajo::new("m", "modo", 3),
            Atajo::new("c", "configurar", 3),
        ]),
    }
    atajos.extend([
        Atajo::new("X", "cortar", 1),
        Atajo::new("/", "filtrar", 3),
        Atajo::new(mover, "mover", 4),
        Atajo::new("q", "volver", 3),
    ]);
    atajos
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn la_duracion_se_dice_corta_y_con_coma() {
        assert_eq!(duracion_corta(5), "5 ms");
        assert_eq!(duracion_corta(200), "200 ms");
        assert_eq!(duracion_corta(1_400), "1,4 s");
        assert_eq!(duracion_corta(59_999), "60,0 s");
        assert_eq!(duracion_corta(60_000), "1 min");
        assert_eq!(duracion_corta(185_000), "3 min");
    }

    #[test]
    fn el_reparto_de_alto_deja_siempre_su_sitio_a_la_actividad() {
        // Con 8 filas o más caben las tres cabeceras y lo mínimo de cada bloque
        // (la pantalla más baja, 40×12, deja 9).
        for total in 8..=60u16 {
            for peticiones in [0, 1, 3, 50] {
                for medio in [0, 1, 4, 50] {
                    let (alto_peticiones, alto_medio) = repartir_alto(total, peticiones, medio);
                    assert!(alto_peticiones >= ALTO_MINIMO_BLOQUE, "{total}");
                    assert!(alto_medio >= ALTO_MINIMO_BLOQUE, "{total}");
                    assert!(
                        alto_peticiones + alto_medio + ALTO_MINIMO_ACTIVIDAD <= total,
                        "{total} {peticiones} {medio}: {alto_peticiones}+{alto_medio}"
                    );
                }
            }
        }
        // Con sitio de sobra, cada uno pide lo suyo.
        assert_eq!(repartir_alto(60, 2, 2), (3, 3));
        // Hasta cinco peticiones y seis modos, aunque haya más.
        assert_eq!(repartir_alto(60, 50, 50), (1 + 5, 1 + 6));
    }

    #[test]
    fn las_columnas_crecen_con_lo_que_hay_y_la_vacia_se_oculta() {
        let estilo = Style::default();
        let filas = vec![
            vec![
                ("claude".to_string(), estilo),
                (String::new(), estilo),
                ("x".repeat(40), estilo),
            ],
            vec![
                ("opencode".to_string(), estilo),
                (String::new(), estilo),
                ("y".to_string(), estilo),
            ],
        ];
        let plantilla: [PlantillaColumna; 3] = [
            (Columna::fija(5, 1), 12),
            (Columna::fija(5, 3), 5),
            (Columna::fija(3, 1), 10),
        ];
        let columnas = ajustar_columnas(&plantilla, &filas);
        assert_eq!(columnas[0].ancho, 8, "la celda más larga");
        assert_eq!(columnas[1].desde, u16::MAX, "vacía: se oculta");
        assert_eq!(columnas[2].ancho, 10, "con su tope");
    }
}
