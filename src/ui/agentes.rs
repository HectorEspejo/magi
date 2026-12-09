//! Pintado de la vista Agentes (informe de la Fase 18, §6.1): las peticiones
//! que esperan tu aprobación, las fichas con los permisos del agente elegido y
//! la actividad en vivo.
//!
//! Disposición adaptable (Fase 7, T45), derivada del área en cada pintado:
//!
//! - con `ESTRECHO_AGENTES` columnas o más, los tres bloques a la vez:
//!   PETICIONES arriba (siempre visible, aunque esté vacía), AGENTES con sus
//!   PERMISOS al lado y ACTIVIDAD debajo, con lo que sobre;
//! - por debajo, un bloque cada vez: `Tab` pasa al siguiente y la cabecera dice
//!   cuál es (`⇥ 2/4`). La barra global sigue diciendo «⚠ 2 · F11» en todas las
//!   vistas;
//! - las columnas secundarias de cada tabla se ocultan por prioridad.
//!
//! Todo lo que llega del servidor se pinta ya saneado (`app::agentes::limpiar`)
//! y los glifos pasan por `disposicion::adaptar`, el único degradador ASCII.

mod dialogos;

pub use dialogos::{dibujar_dialogo, minimo};

use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Paragraph};
use ratatui::Frame;

use crate::agentes::peticiones::{InfoActividadAgente, InfoPeticionAgente};
use crate::agentes::protocolo::EstadoPeticion;
use crate::almacen::agentes::{Agente, DestinoPermiso, PermisoAgente};
use crate::app::agentes::{texto_de_fecha, BloqueAgentes};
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
/// Delante de una fila de permisos: la marca de selección y un espacio.
const PREFIJO_PERMISOS: u16 = 2;
/// Filas que pide cada bloque antes de repartir lo que sobra a la actividad.
const FILAS_PETICIONES: usize = 5;
const FILAS_AGENTES: usize = 6;
/// Lo mínimo de la actividad en la disposición de tres bloques (cabecera y
/// tres filas) y de los otros dos (cabecera y una fila).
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

const PLANTILLA_AGENTES: [PlantillaColumna; 5] = [
    (Columna::fija(6, 1), 32),
    (Columna::fija(12, 1), 12),
    (Columna::fija(6, 2), 6),
    (Columna::fija(12, 3), 12),
    (Columna::flexible(10, 4), 0),
];

const PLANTILLA_PERMISOS: [PlantillaColumna; 4] = [
    (Columna::fija(6, 1), 6),
    (Columna::flexible(8, 1), 0),
    (Columna::fija(5, 3), 5),
    (Columna::fija(8, 1), 17),
];

const PLANTILLA_ACTIVIDAD: [PlantillaColumna; 7] = [
    (Columna::fija(8, 4).desde(60), 8),
    (Columna::fija(5, 3), 12),
    (Columna::fija(6, 2), 14),
    (Columna::fija(7, 3), 16),
    (Columna::flexible(10, 1), 0),
    (Columna::fija(8, 1), 16),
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
        dibujar_tres_bloques(marco, interior, app, disp, &ahora);
    }
}

/// El reloj de un pintado: la fecha de las comparaciones y la época de las
/// antigüedades.
struct Ahora {
    texto: String,
    epoca: i64,
}

impl Ahora {
    fn de_ahora() -> Self {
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
        BloqueAgentes::Agentes => bloque_fichas(marco, area, app, disp, ahora, true),
        BloqueAgentes::Permisos => bloque_permisos(marco, area, app, disp, ahora, true),
        BloqueAgentes::Actividad => bloque_actividad(marco, area, app, disp, true),
    }
}

/// Peticiones, agentes con sus permisos y actividad, apilados.
fn dibujar_tres_bloques(
    marco: &mut Frame,
    area: Rect,
    app: &App,
    disp: &mut Disposicion,
    ahora: &Ahora,
) {
    let peticiones = app.agentes.peticiones_visibles().len();
    let fichas = app.agentes.fichas_visibles().len();
    let permisos = app.agentes.permisos_visibles(&ahora.texto).len();
    let (alto_peticiones, alto_agentes) =
        repartir_alto(area.height, peticiones, fichas.max(permisos));
    let alto_actividad = area.height.saturating_sub(alto_peticiones + alto_agentes);
    let peticiones_area = Rect::new(area.x, area.y, area.width, alto_peticiones);
    let agentes_area = Rect::new(area.x, area.y + alto_peticiones, area.width, alto_agentes);
    let actividad_area = Rect::new(
        area.x,
        area.y + alto_peticiones + alto_agentes,
        area.width,
        alto_actividad,
    );
    bloque_peticiones(marco, peticiones_area, app, disp, ahora, false);

    // AGENTES a la izquierda y los PERMISOS del elegido a la derecha.
    let izquierda = (area.width * 45 / 100)
        .max(36)
        .min(area.width.saturating_sub(30));
    let derecha = area.width.saturating_sub(izquierda + 1);
    let fichas_area = Rect::new(
        agentes_area.x,
        agentes_area.y,
        izquierda,
        agentes_area.height,
    );
    let separador_area = Rect::new(
        agentes_area.x + izquierda,
        agentes_area.y,
        1,
        agentes_area.height,
    );
    let permisos_area = Rect::new(
        agentes_area.x + izquierda + 1,
        agentes_area.y,
        derecha,
        agentes_area.height,
    );
    bloque_fichas(marco, fichas_area, app, disp, ahora, false);
    separador_vertical(marco, separador_area, &app.tema);
    bloque_permisos(marco, permisos_area, app, disp, ahora, false);

    bloque_actividad(marco, actividad_area, app, disp, false);
}

/// El alto de PETICIONES y de AGENTES (cabecera incluida): lo que piden, y lo
/// que haga falta menos para que a la actividad le queden su cabecera y tres
/// filas.
fn repartir_alto(total: u16, peticiones: usize, agentes: usize) -> (u16, u16) {
    let pide = |filas: usize, tope: usize| 1 + u16::try_from(filas.clamp(1, tope)).unwrap_or(1);
    let mut alto_peticiones = pide(peticiones, FILAS_PETICIONES);
    let mut alto_agentes = pide(agentes, FILAS_AGENTES);
    while alto_peticiones + alto_agentes + ALTO_MINIMO_ACTIVIDAD > total {
        if alto_agentes > ALTO_MINIMO_BLOQUE {
            alto_agentes -= 1;
        } else if alto_peticiones > ALTO_MINIMO_BLOQUE {
            alto_peticiones -= 1;
        } else {
            break;
        }
    }
    (alto_peticiones, alto_agentes)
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

/// Una línea de texto tenue para un bloque vacío (con sangría de dos).
fn vacio(texto: &str, area: Rect, tema: &Tema) -> Line<'static> {
    Line::from(Span::styled(
        format!(
            "  {}",
            disposicion::recortar(
                &adaptar(texto, tema),
                usize::from(area.width).saturating_sub(2),
                tema.ascii
            )
        ),
        tenue(tema),
    ))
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
    let derecha = (!servidor_vivo(app)).then(|| {
        (
            "sin conexión con el servidor".to_string(),
            tema.paleta.critico,
        )
    });
    marco.render_widget(
        Paragraph::new(cabecera(
            titulo,
            derecha,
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
        disp.registrar(
            Lista::AgentesPeticiones,
            VentanaLista {
                inicio: 0,
                filas: usize::from(zona_filas.height),
                total: 0,
            },
        );
        if zona_filas.height > 0 {
            marco.render_widget(Paragraph::new(vacio(texto, zona_filas, tema)), zona_filas);
        }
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

fn servidor_vivo(app: &App) -> bool {
    app.servidor_de_agentes_vivo()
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

// ----------------------------------------------------------------- AGENTES

fn bloque_fichas(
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
    let visibles = app.agentes.fichas_visibles();
    let activas = app
        .agentes
        .fichas
        .iter()
        .filter(|ficha| !ficha.esta_retirada())
        .count();
    let mut titulo = format!("AGENTES {punto} {activas}");
    let retiradas = app.agentes.fichas_retiradas();
    if retiradas > 0 {
        titulo.push_str(&format!(
            " {punto} {retiradas} {}",
            if retiradas == 1 {
                "retirada"
            } else {
                "retiradas"
            }
        ));
    }
    let titulo = titulo_con_filtro(titulo, app, BloqueAgentes::Agentes);
    marco.render_widget(
        Paragraph::new(cabecera(
            titulo,
            None,
            BloqueAgentes::Agentes,
            zona_cabecera,
            app,
            solo,
        )),
        zona_cabecera,
    );
    if visibles.is_empty() {
        let texto = if activas > 0 {
            "ningún agente coincide con el filtro"
        } else {
            "sin agentes: n crea uno y te da su clave"
        };
        disp.registrar(
            Lista::AgentesFichas,
            VentanaLista {
                inicio: 0,
                filas: usize::from(zona_filas.height),
                total: 0,
            },
        );
        if zona_filas.height > 0 {
            marco.render_widget(Paragraph::new(vacio(texto, zona_filas, tema)), zona_filas);
        }
        return;
    }
    let ids: Vec<i64> = visibles.iter().map(|f| f.id).collect();
    let elegida = app.agentes.cursor_fichas.posicion(&ids);
    let ancho = zona_filas.width.saturating_sub(PREFIJO);
    let filas: Vec<FilaTabla> = visibles
        .iter()
        .enumerate()
        .map(|(indice, ficha)| fila_de_ficha(app, ficha, indice == elegida, ahora))
        .collect();
    pintar_filas(
        marco,
        zona_filas,
        lineas_de(filas, &PLANTILLA_AGENTES, ancho, 0, tema),
        elegida,
        app.agentes.cursor_fichas.inicio,
        Lista::AgentesFichas,
        disp,
    );
}

fn fila_de_ficha(app: &App, ficha: &Agente, elegida: bool, ahora: &Ahora) -> FilaTabla {
    let tema = &app.tema;
    let texto = estilo_fila(elegida, tema);
    let vigentes = app.agentes.vigentes_de(ficha.id, &ahora.texto);
    let (glifo, color) = if vigentes > 0 {
        (tema.glifos.conectado, tema.paleta.correcto)
    } else {
        (tema.glifos.desconectado, tema.paleta.inactivo)
    };
    let permisos = match vigentes {
        0 => "sin permisos".to_string(),
        1 => "1 permiso".to_string(),
        n => format!("{n} permisos"),
    };
    let actividad = app
        .agentes
        .ultima_actividad_de(&ficha.nombre)
        .map(|epoca| compacto(&hace(ahora.epoca - epoca)))
        .unwrap_or_else(|| "—".to_string());
    let prefijo = vec![
        Span::styled(marca_de_seleccion(elegida, tema).to_string(), texto),
        Span::styled(glifo.to_string(), Style::default().fg(color)),
        Span::raw(" "),
    ];
    (
        prefijo,
        vec![
            (ficha.nombre.clone(), texto),
            (permisos, if vigentes > 0 { texto } else { tenue(tema) }),
            (adaptar(&actividad, tema), tenue(tema)),
            (ficha.clave_prefijo.clone(), tenue(tema)),
            (ficha.nota.clone(), tenue(tema)),
        ],
    )
}

/// «hace 20 s» sin el «hace»: «20 s».
fn compacto(texto: &str) -> String {
    texto.strip_prefix("hace ").unwrap_or(texto).to_string()
}

// ---------------------------------------------------------------- PERMISOS

fn bloque_permisos(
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
    let (zona_cabecera, zona_filas) = partir_cabecera(area);
    let ficha = app.agentes.ficha_actual();
    let titulo = match ficha {
        Some(ficha) => format!("PERMISOS DE {}", ficha.nombre),
        None => "PERMISOS".to_string(),
    };
    marco.render_widget(
        Paragraph::new(cabecera(
            titulo,
            None,
            BloqueAgentes::Permisos,
            zona_cabecera,
            app,
            solo,
        )),
        zona_cabecera,
    );
    let permisos = app.agentes.permisos_visibles(&ahora.texto);
    if permisos.is_empty() {
        let texto = if ficha.is_some() {
            "sin permisos: p da uno"
        } else {
            "elige un agente"
        };
        disp.registrar(
            Lista::AgentesPermisos,
            VentanaLista {
                inicio: 0,
                filas: usize::from(zona_filas.height),
                total: 0,
            },
        );
        if zona_filas.height > 0 {
            marco.render_widget(Paragraph::new(vacio(texto, zona_filas, tema)), zona_filas);
        }
        return;
    }
    let ids: Vec<i64> = permisos.iter().map(|p| p.id).collect();
    let elegida = app.agentes.cursor_permisos.posicion(&ids);
    let ancho = zona_filas.width.saturating_sub(PREFIJO_PERMISOS);
    let filas: Vec<FilaTabla> = permisos
        .iter()
        .enumerate()
        .map(|(indice, permiso)| fila_de_permiso(app, permiso, indice == elegida, ahora))
        .collect();
    pintar_filas(
        marco,
        zona_filas,
        lineas_de(filas, &PLANTILLA_PERMISOS, ancho, 1, tema),
        elegida,
        app.agentes.cursor_permisos.inicio,
        Lista::AgentesPermisos,
        disp,
    );
}

/// Los destinos de un permiso en una fila: «web-01, grupo produccion, etiq.
/// staging». Sin destinos (se borró el host o el grupo), «sin destinos».
fn destinos_en_fila(app: &App, destinos: &[DestinoPermiso]) -> String {
    if destinos.is_empty() {
        return "sin destinos".to_string();
    }
    destinos
        .iter()
        .map(|destino| match destino {
            DestinoPermiso::Host(id) => app
                .hosts
                .iter()
                .find(|host| host.id == *id)
                .map_or_else(|| format!("host #{id}"), |host| host.nombre.clone()),
            DestinoPermiso::Grupo(id) => {
                app.grupos.iter().find(|grupo| grupo.id == *id).map_or_else(
                    || format!("grupo #{id}"),
                    |grupo| format!("grupo {}", grupo.nombre),
                )
            }
            DestinoPermiso::Etiqueta(etiqueta) => format!("etiq. {etiqueta}"),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn fila_de_permiso(app: &App, permiso: &PermisoAgente, elegida: bool, ahora: &Ahora) -> FilaTabla {
    let tema = &app.tema;
    let vigente = permiso.vigente(&ahora.texto);
    let base = if vigente {
        estilo_fila(elegida, tema)
    } else {
        tenue(tema).add_modifier(if elegida {
            Modifier::BOLD
        } else {
            Modifier::empty()
        })
    };
    let caduca = if vigente {
        texto_de_fecha(&permiso.caduca_en)
            .map(|fecha| format!("hasta {fecha}"))
            .unwrap_or_else(|| "hasta ?".to_string())
    } else {
        "caducado".to_string()
    };
    let prefijo = vec![
        Span::styled(marca_de_seleccion(elegida, tema).to_string(), base),
        Span::raw(" "),
    ];
    (
        prefijo,
        vec![
            (permiso.nivel.como_texto().to_string(), base),
            (destinos_en_fila(app, &permiso.destinos), base),
            (
                if permiso.sensibles {
                    "sens.".to_string()
                } else {
                    String::new()
                },
                Style::default().fg(tema.paleta.acento),
            ),
            (caduca, if vigente { tenue(tema) } else { base }),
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
    let derecha = (!servidor_vivo(app)).then(|| {
        (
            "sin conexión con el servidor".to_string(),
            tema.paleta.critico,
        )
    });
    marco.render_widget(
        Paragraph::new(cabecera(
            titulo,
            derecha,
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
        disp.registrar(
            Lista::AgentesActividad,
            VentanaLista {
                inicio: 0,
                filas: usize::from(zona_filas.height),
                total: 0,
            },
        );
        if zona_filas.height > 0 {
            marco.render_widget(Paragraph::new(vacio(texto, zona_filas, tema)), zona_filas);
        }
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

/// El glifo de un estado y su color.
fn glifo_de_estado(estado: EstadoPeticion, tema: &Tema) -> (&'static str, Color) {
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

/// Lo que dice la fila de su estado: lo que mandó el servidor y, si no mandó
/// nada, la palabra del estado.
fn palabra_de_estado(fila: &InfoActividadAgente) -> String {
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
            Atajo::new("n", "nuevo", 2),
            Atajo::new("p", "permiso", 2),
        ]),
        BloqueAgentes::Agentes => atajos.extend([
            Atajo::new("n", "nuevo", 1),
            Atajo::new("p", "permiso", 1),
            Atajo::new("R", "rehacer clave", 2),
            Atajo::new("D", "retirar", 3),
            Atajo::new(intro, "permisos", 3),
        ]),
        BloqueAgentes::Permisos => atajos.extend([
            Atajo::new("r", "renovar", 1),
            Atajo::new("x", "retirar", 1),
            Atajo::new("p", "permiso", 2),
            Atajo::new("n", "nuevo", 3),
        ]),
        BloqueAgentes::Actividad => atajos.extend([
            Atajo::new(intro, "lo que vio", 1),
            Atajo::new("n", "nuevo", 3),
            Atajo::new("p", "permiso", 3),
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
                for agentes in [0, 1, 4, 50] {
                    let (alto_peticiones, alto_agentes) = repartir_alto(total, peticiones, agentes);
                    assert!(alto_peticiones >= ALTO_MINIMO_BLOQUE, "{total}");
                    assert!(alto_agentes >= ALTO_MINIMO_BLOQUE, "{total}");
                    assert!(
                        alto_peticiones + alto_agentes + ALTO_MINIMO_ACTIVIDAD <= total,
                        "{total} {peticiones} {agentes}: {alto_peticiones}+{alto_agentes}"
                    );
                }
            }
        }
        // Con sitio de sobra, cada uno pide lo suyo.
        assert_eq!(repartir_alto(60, 2, 2), (3, 3));
        // Hasta cinco peticiones y seis agentes, aunque haya más.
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
