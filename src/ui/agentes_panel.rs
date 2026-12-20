//! Pintado del panel de agentes de la pestaña (informe de la Fase 18b, §6.2 y
//! Notas de UX): se pinta encima del terminal, con la cabecera (el modo del
//! host y lo que queda, y el sudo de su vía libre), PENDIENTE con la petición
//! elegida entera (la región de `agentes_aprobacion`, incrustada y registrada
//! como `Lista::Modal`, para que `Ctrl+K` solo apruebe lo pintado entero), el
//! resumen FIN del host si espera, ÚLTIMO y las teclas.
//!
//! Se deriva todo del área en cada pintado (T45): por debajo de
//! `ESTRECHO_PANEL_AGENTES` columnas se ve un bloque cada vez (el de la fila
//! del cursor, `PanelAgentes::bloque_actual`), con «1/3» en su título para
//! decir que hay más. Glifos con su degradado ASCII (`disposicion::adaptar` /
//! `texto_ascii`, el único degradador; `✓` pasa a `ok`, como en PREPARADO) y
//! ningún estado solo por color (T5): `libre` siempre con su texto.
//!
//! Altos: la petición elegida tiene prioridad (lo imprescindible y su región
//! mínima); después, las filas de PENDIENTE (hasta cinco), FIN y ÚLTIMO, lo
//! que quepa; lo que sobra va a la región de la elegida, hasta la que pide.
//! Las filas de un bloque siguen al cursor: la ventana del bloque donde está
//! se registra como `Lista::PanelAgentes` (`inicio` en filas de ese bloque),
//! y el desplazamiento de la región de la elegida, que se mueve con `PgUp`
//! `PgDn` (las flechas eligen fila), se dice en el borde de abajo.
//!
//! Todo lo que llega del agente o del host se sanea al pintar
//! (`agentes_aprobacion::sanear_linea`: un salto de línea sale como `␊` y no
//! finge otra fila) y cada fila se recorta por columnas, no por caracteres.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use ratatui::buffer::CellWidth;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};
use ratatui::Frame;

use crate::agentes::peticiones::{
    Bloqueo, Comprobacion, EstadoLibre, InfoActividadAgente, InfoPeticionAgente, SudoLibre,
};
use crate::agentes::protocolo::EstadoPeticion;
use crate::almacen::agentes::ModoAgente;
use crate::app::agentes::fin_libre::Fila;
use crate::app::agentes_aprobacion::{DialogoAprobacion, FaseAprobacion};
use crate::app::agentes_panel::{
    clase_de_peticion, BloquePanel, CabeceraPanel, ClaveFila, FilaPanel, PanelAgentes, FILAS_ULTIMO,
};
use crate::app::ficha_agentes::texto_de_restante;
use crate::app::persistentes::hace;
use crate::app::App;
use crate::tema::Tema;
use crate::ui::agentes::{fin_libre, glifo_de_estado, palabra_de_estado};
use crate::ui::agentes_aprobacion::{self, sanear_linea, Incrustado};
use crate::ui::centrar;
use crate::ui::dialogos::{atajo, envolver, linea_ascii, medidas};
use crate::ui::disposicion::{
    self, Disposicion, FinPintado, Lista, Minimo, VentanaLista, ANCHO_MAX_DIALOGO,
    MINIMO_PANEL_AGENTES,
};

/// Filas de PENDIENTE que se ven como mucho (con sitio).
const FILAS_PENDIENTE: usize = 5;
/// En estrecho, las filas de PENDIENTE que acompañan a la elegida.
const FILAS_PENDIENTE_ESTRECHO: usize = 3;
/// Filas de FIN que se ven antes de dar más sitio a la región de la elegida.
const FILAS_FIN_BASE: usize = 4;
/// Sangría de la petición elegida bajo PENDIENTE (con sitio).
const SANGRIA_ELEGIDA: u16 = 2;
/// Lo más que se rellena la columna del nombre del host en FIN.
const ANCHO_NOMBRE_FIN: usize = 16;
/// Lo más que se rellena la columna de la herramienta en ÚLTIMO.
const ANCHO_HERRAMIENTA: usize = 16;
/// Columnas que separan lo de la izquierda de una fila de lo que va a la
/// derecha («hace 5 s», «✓ 0»).
const HUECO_DERECHA: usize = 2;

/// Tamaño mínimo del panel (T45).
#[must_use]
pub fn minimo(_panel: &PanelAgentes) -> Minimo {
    Minimo {
        tamano: MINIMO_PANEL_AGENTES,
        exige: "panel de agentes",
    }
}

/// Pinta el panel encima de lo que haya (el terminal de la Sesión).
pub fn dibujar(
    marco: &mut Frame,
    area: Rect,
    app: &App,
    panel: &PanelAgentes,
    disp: &mut Disposicion,
) {
    let datos = DatosPanel::de_la_app(app, panel.host_id);
    pintar_con(marco, area, &app.tema, &datos, panel, disp);
}

// ------------------------------------------------------------------- datos

/// Lo que el panel pinta, sacado de la `App` en cada pintado (nunca se guarda
/// entre pintados) o armado a mano en las pruebas.
#[derive(Debug, Clone, Default)]
pub(crate) struct DatosPanel {
    pub cabecera: CabeceraPanel,
    pub filas: Vec<FilaPanel>,
    /// «caducó · de 13:20 a 14:20» de cada resumen FIN que espera, por modo.
    pub fin_motivo: HashMap<i64, String>,
    /// La hora de armado de cada resumen FIN que espera, por modo: con el
    /// modo, identifica el resumen cuyas filas se pintan (`FinPintado`).
    pub fin_generado: HashMap<i64, i64>,
    /// Los hosts de un resumen FIN que se están comprobando otra vez (`r`):
    /// modo y host.
    pub reintentando: HashSet<(i64, i64)>,
    /// Segundos desde la época (para «hace 5 s» y la edad de la elegida).
    pub ahora: i64,
}

impl DatosPanel {
    fn de_la_app(app: &App, host_id: i64) -> Self {
        let ahora = Instant::now();
        let mut fin_motivo = HashMap::new();
        let mut fin_generado = HashMap::new();
        let mut reintentando = HashSet::new();
        for pendiente in &app.agentes.resumenes.pendientes {
            let resumen = &pendiente.vista.resumen;
            if !resumen.hosts.iter().any(|host| host.host_id == host_id) {
                continue;
            }
            fin_motivo.insert(
                resumen.modo_id,
                fin_libre::motivo_y_horas(resumen, &app.tema),
            );
            fin_generado.insert(resumen.modo_id, resumen.generado_epoca);
            if pendiente.vista.comprobando_otra_vez(host_id, ahora) {
                reintentando.insert((resumen.modo_id, host_id));
            }
        }
        Self {
            cabecera: app.cabecera_panel_agentes(host_id),
            filas: app.filas_del_panel(host_id),
            fin_motivo,
            fin_generado,
            reintentando,
            ahora: chrono::Utc::now().timestamp(),
        }
    }
}

// --------------------------------------------------------------- utilidades

/// Columnas que ocupa un texto en el búfer (las de ratatui).
fn columnas(texto: &str) -> usize {
    Span::raw(texto).width()
}

/// Columnas que ocupa una línea.
fn columnas_de_linea(linea: &Line<'_>) -> usize {
    linea.spans.iter().map(|span| columnas(&span.content)).sum()
}

/// La línea recortada a `ancho` columnas (no caracteres: un ideograma ocupa
/// dos), con `…` (`~` en ASCII) al final si no cabía entera.
fn recortar_linea(linea: Line<'static>, ancho: usize, ascii: bool) -> Line<'static> {
    if columnas_de_linea(&linea) <= ancho {
        return linea;
    }
    let marca = if ascii { "~" } else { "…" };
    let hueco = ancho.saturating_sub(1);
    let mut usado = 0;
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut ultimo_estilo = Style::default();
    'fuera: for span in linea.spans {
        let estilo = span.style;
        ultimo_estilo = estilo;
        let mut trozo = String::new();
        for grafema in span.styled_graphemes(Style::default()) {
            let ancho_grafema = usize::from(grafema.symbol.cell_width());
            if usado + ancho_grafema > hueco {
                if !trozo.is_empty() {
                    spans.push(Span::styled(trozo, estilo));
                }
                break 'fuera;
            }
            usado += ancho_grafema;
            trozo.push_str(grafema.symbol);
        }
        if !trozo.is_empty() {
            spans.push(Span::styled(trozo, estilo));
        }
    }
    if ancho > 0 {
        spans.push(Span::styled(marca.to_string(), ultimo_estilo));
    }
    Line::from(spans)
}

/// Una fila con lo de la izquierda recortado y lo de la derecha pegado al
/// borde (si cabe con su hueco; si no, solo lo de la izquierda).
fn fila_con_derecha(
    izquierda: Line<'static>,
    derecha: Vec<Span<'static>>,
    ancho: usize,
    ascii: bool,
) -> Line<'static> {
    let ancho_derecha: usize = derecha.iter().map(|span| columnas(&span.content)).sum();
    if derecha.is_empty() || ancho_derecha + HUECO_DERECHA + 4 > ancho {
        return recortar_linea(izquierda, ancho, ascii);
    }
    let hueco = ancho - ancho_derecha - HUECO_DERECHA;
    let izquierda = recortar_linea(izquierda, hueco, ascii);
    let relleno = ancho - ancho_derecha - columnas_de_linea(&izquierda);
    let mut spans = izquierda.spans;
    spans.push(Span::raw(" ".repeat(relleno)));
    spans.extend(derecha);
    Line::from(spans)
}

/// La línea en ASCII si el tema lo pide (el único degradador).
fn a_tema(linea: Line<'static>, tema: &Tema) -> Line<'static> {
    if tema.ascii {
        linea_ascii(linea)
    } else {
        linea
    }
}

fn estilo(color: Color) -> Style {
    Style::default().fg(color)
}

fn negrita(color: Color) -> Style {
    Style::default().fg(color).add_modifier(Modifier::BOLD)
}

/// Una regla horizontal de `ancho` columnas (tenue).
fn regla(ancho: usize, tema: &Tema) -> Line<'static> {
    Line::from(Span::styled(
        tema.glifos.linea.repeat(ancho),
        estilo(tema.paleta.inactivo),
    ))
}

/// Toma hasta `cuantas` filas de lo que queda.
fn tomar(resto: &mut usize, cuantas: usize) -> usize {
    let tomadas = cuantas.min(*resto);
    *resto -= tomadas;
    tomadas
}

/// Toma `cuantas` filas solo si caben todas.
fn tomar_entero(resto: &mut usize, cuantas: usize) -> bool {
    if cuantas <= *resto {
        *resto -= cuantas;
        true
    } else {
        false
    }
}

// ------------------------------------------------------------------ cabecera

/// Lo que dice el título a la derecha: el modo del host y lo que le queda
/// («libre · quedan 42 min», «con aprobación · 3 h», «sin modo») y si es la
/// vía libre (en rojo).
fn texto_del_modo(cabecera: &CabeceraPanel, estrecho: bool) -> (String, bool) {
    let Some(modo) = cabecera.modo else {
        return ("sin modo".to_string(), false);
    };
    let queda = cabecera
        .quedan_min
        .map(|minutos| texto_de_restante(u64::try_from(minutos).unwrap_or(0)));
    let texto = match (modo, queda) {
        (ModoAgente::Libre, Some(queda)) if !estrecho => format!("libre · quedan {queda}"),
        (_, Some(queda)) => format!("{} · {queda}", modo.para_persona()),
        (_, None) => modo.para_persona().to_string(),
    };
    (texto, modo == ModoAgente::Libre)
}

/// La vía libre del host está abierta (o cerrándose): el panel va en rojo.
fn con_via_libre(cabecera: &CabeceraPanel) -> bool {
    cabecera.modo == Some(ModoAgente::Libre)
        || cabecera
            .libre
            .as_ref()
            .is_some_and(|libre| libre.estado == EstadoLibre::Abierta)
}

/// Las líneas de la cabecera, con su prioridad (0: no se pierde; las demás,
/// si no caben, de la de número mayor a la menor).
fn lineas_de_cabecera(
    cabecera: &CabeceraPanel,
    host: &str,
    estrecho: bool,
    tema: &Tema,
) -> Vec<(u8, Line<'static>)> {
    let ascii = tema.ascii;
    let mut lineas: Vec<(u8, Line<'static>)> = Vec::new();
    if !cabecera.existe {
        lineas.push((
            0,
            Line::from(Span::styled(
                if estrecho {
                    "ya no está en el inventario".to_string()
                } else {
                    format!("{host} ya no está en el inventario")
                },
                negrita(tema.paleta.critico),
            )),
        ));
    }
    if let Some(retenida) = &cabecera.retenida {
        let desde = crate::ui::agentes::cuando_de_retencion_actual(retenida.desde_epoca);
        let motivo = if retenida.motivo == "ptrace" {
            "ptrace abierto".to_string()
        } else {
            let corto = sanear_linea(retenida.motivo_corto(), ascii);
            if retenida.ptrace {
                format!("{corto} · ptrace abierto")
            } else {
                corto
            }
        };
        let texto = format!("sudo retenido desde {desde} ({motivo})");
        lineas.push((
            0,
            Line::from(Span::styled(texto, negrita(tema.paleta.acento))),
        ));
    }
    if let Some(libre) = &cabecera.libre {
        match libre.estado {
            EstadoLibre::Abierta => {
                let sudo = match (libre.sudo, estrecho) {
                    (SudoLibre::PidePermiso, _) => "sudo: pide permiso",
                    (SudoLibre::Permitido, true) => "sudo: hasta el fin (s)",
                    (SudoLibre::Permitido, false) => {
                        "sudo: hasta que acabe la ventana (s lo olvida)"
                    }
                };
                let mut spans = vec![Span::styled(sudo.to_string(), estilo(tema.paleta.texto))];
                let bloqueo = match libre.bloqueo {
                    Some(Bloqueo::Setpriv) => Some("órdenes libres con sudo bloqueado (setpriv)"),
                    Some(Bloqueo::Python3) => Some("órdenes libres con sudo bloqueado (python3)"),
                    Some(Bloqueo::No) => Some("órdenes libres sin bloqueo de sudo"),
                    None => None,
                };
                if let (Some(bloqueo), false) = (bloqueo, estrecho) {
                    spans.push(Span::styled(
                        format!(" · {bloqueo}"),
                        estilo(tema.paleta.inactivo),
                    ));
                }
                lineas.push((0, Line::from(spans)));
            }
            EstadoLibre::Suspendida => {
                let motivo = libre
                    .avisos
                    .iter()
                    .map(|aviso| sanear_linea(aviso, ascii))
                    .collect::<Vec<_>>()
                    .join(" · ");
                let texto = if estrecho || motivo.is_empty() {
                    "vía libre suspendida (a acepta)".to_string()
                } else {
                    format!("vía libre suspendida: {motivo} (a acepta)")
                };
                lineas.push((
                    0,
                    Line::from(Span::styled(texto, negrita(tema.paleta.critico))),
                ));
            }
            EstadoLibre::Cerrando => {
                lineas.push((
                    1,
                    Line::from(Span::styled(
                        if estrecho {
                            "vía libre cerrando".to_string()
                        } else {
                            "vía libre cerrando: mirando lo que cambió".to_string()
                        },
                        estilo(tema.paleta.acento),
                    )),
                ));
            }
        }
    }
    let unir = |destinos: &[String]| {
        destinos
            .iter()
            .map(|destino| sanear_linea(destino, ascii))
            .collect::<Vec<_>>()
            .join(", ")
    };
    if cabecera.sin_agentes {
        lineas.push((
            0,
            Line::from(Span::styled(
                if estrecho {
                    "no admite agentes".to_string()
                } else {
                    "este host no admite agentes (sin-agentes o no es ssh)".to_string()
                },
                estilo(tema.paleta.inactivo),
            )),
        ));
    } else if cabecera.modo.is_none() {
        lineas.push((
            0,
            Line::from(Span::styled(
                if estrecho {
                    "sin modo: los agentes no lo ven".to_string()
                } else {
                    "sin modo: los agentes no ven este host (m da uno)".to_string()
                },
                estilo(tema.paleta.texto),
            )),
        ));
    } else if cabecera.propios.is_empty() && !cabecera.por.is_empty() {
        lineas.push((
            1,
            Line::from(Span::styled(
                format!("por {}", unir(&cabecera.por)),
                estilo(tema.paleta.inactivo),
            )),
        ));
    } else if !cabecera.tambien.is_empty() {
        lineas.push((
            2,
            Line::from(Span::styled(
                format!("también por {}", unir(&cabecera.tambien)),
                estilo(tema.paleta.inactivo),
            )),
        ));
    }
    lineas
}

// --------------------------------------------------------------------- filas

/// Una fila de PENDIENTE: `▸ claude · sudo · apt install -y fail2ban   hace
/// 5 s`. Dice el agente, la clase y el resumen (saneado: una orden hostil no
/// finge otra fila) y, a la derecha, cuándo se pidió.
fn fila_de_peticion(
    info: &InfoPeticionAgente,
    elegida: bool,
    ahora: i64,
    estrecho: bool,
    ancho: usize,
    tema: &Tema,
) -> Line<'static> {
    let ascii = tema.ascii;
    let texto = if elegida {
        negrita(tema.paleta.texto)
    } else {
        estilo(tema.paleta.texto)
    };
    let marca = if elegida {
        format!("{} ", tema.glifos.seleccion)
    } else {
        "  ".to_string()
    };
    let izquierda = Line::from(vec![
        Span::styled(marca, negrita(tema.paleta.acento)),
        Span::styled(sanear_linea(&info.agente, ascii), texto),
        Span::styled(" · ".to_string(), estilo(tema.paleta.inactivo)),
        Span::styled(
            clase_de_peticion(info).texto().to_string(),
            estilo(tema.paleta.acento),
        ),
        Span::styled(" · ".to_string(), estilo(tema.paleta.inactivo)),
        Span::styled(sanear_linea(&info.resumen, ascii), texto),
    ]);
    let edad = hace(ahora.saturating_sub(info.creada_epoca));
    // En estrecho, «5 s»: el sitio es para el resumen.
    let edad = if estrecho {
        edad.trim_start_matches("hace ").to_string()
    } else {
        edad
    };
    let derecha = vec![Span::styled(edad, estilo(tema.paleta.inactivo))];
    a_tema(fila_con_derecha(izquierda, derecha, ancho, ascii), tema)
}

/// «14:02» en la hora de este equipo.
fn hora_corta(epoca: i64) -> String {
    chrono::DateTime::from_timestamp(epoca, 0)
        .map(|momento| {
            momento
                .with_timezone(&chrono::Local)
                .format("%H:%M")
                .to_string()
        })
        .unwrap_or_else(|| "--:--".to_string())
}

/// Una fila de ÚLTIMO: `  14:02  ejecutar  systemctl status nginx   ✓ 0`, con
/// «libre» (en rojo y con su palabra) si fue por la vía libre y el agente si
/// en el host trabajaron varios.
#[allow(clippy::too_many_arguments)]
fn fila_de_ultimo(
    fila: &InfoActividadAgente,
    elegida: bool,
    ancho_herramienta: usize,
    con_agente: bool,
    estrecho: bool,
    ancho: usize,
    tema: &Tema,
) -> Line<'static> {
    let ascii = tema.ascii;
    let texto = if elegida {
        negrita(tema.paleta.texto)
    } else {
        estilo(tema.paleta.texto)
    };
    let marca = if elegida {
        format!("{} ", tema.glifos.seleccion)
    } else {
        "  ".to_string()
    };
    let herramienta = sanear_linea(&fila.herramienta, ascii);
    // En estrecho, sin hora ni columnas: el sitio es para el objetivo.
    let (relleno, separacion) = if estrecho {
        (0, " ")
    } else {
        (
            ancho_herramienta.saturating_sub(columnas(&herramienta)),
            "  ",
        )
    };
    let mut izquierda = vec![Span::styled(marca, negrita(tema.paleta.acento))];
    if !estrecho {
        izquierda.push(Span::styled(
            format!("{}  ", hora_corta(fila.epoca)),
            estilo(tema.paleta.inactivo),
        ));
    }
    if con_agente {
        izquierda.push(Span::styled(
            format!("{}{separacion}", sanear_linea(&fila.agente, ascii)),
            texto,
        ));
    }
    izquierda.push(Span::styled(
        format!("{herramienta}{}{separacion}", " ".repeat(relleno)),
        estilo(tema.paleta.inactivo),
    ));
    izquierda.push(Span::styled(sanear_linea(&fila.objetivo, ascii), texto));
    let (glifo, color) = glifo_de_estado(fila.estado, tema);
    // En ASCII, `✓` es `ok`, como en PREPARADO (en ACTIVIDAD, `texto_ascii` lo
    // deja en `+`); los demás los degrada `texto_ascii`.
    let glifo = if fila.estado == EstadoPeticion::Hecha {
        crate::ui::tecla(tema, glifo, "ok")
    } else {
        glifo
    };
    let mut derecha = vec![Span::styled(
        format!("{glifo} {}", sanear_linea(&palabra_de_estado(fila), ascii)),
        estilo(color),
    )];
    if fila.libre {
        derecha.push(Span::styled(
            " · libre".to_string(),
            negrita(tema.paleta.critico),
        ));
    }
    a_tema(
        fila_con_derecha(Line::from(izquierda), derecha, ancho, ascii),
        tema,
    )
}

/// Una fila de FIN DE LA VÍA LIBRE del host: la cabecera del host o una de
/// sus filas de detalle (las de la hoja del resumen), en una sola línea.
fn fila_de_fin(
    fila_panel: &FilaPanel,
    elegida: bool,
    datos: &DatosPanel,
    estrecho: bool,
    ancho: usize,
    tema: &Tema,
) -> Line<'static> {
    let FilaPanel::Fin {
        modo_id,
        fila,
        host,
        ..
    } = fila_panel
    else {
        return Line::default();
    };
    let ancho_nombre = if estrecho {
        0
    } else {
        columnas(&sanear_linea(&host.host, tema.ascii)).min(ANCHO_NOMBRE_FIN)
    };
    let linea = match &fila.fila {
        Fila::Host => fin_libre::linea_de_host(
            datos.reintentando.contains(&(*modo_id, host.host_id)),
            host,
            elegida,
            ancho_nombre,
            ancho,
            tema,
        ),
        otra => fin_libre::linea_de_detalle(
            otra,
            elegida,
            if estrecho { 2 } else { ancho_nombre + 2 },
            tema,
        ),
    };
    recortar_linea(a_tema(linea, tema), ancho, tema.ascii)
}

/// El título de un bloque: `PENDIENTE · 1`, en negrita y en su color, con lo
/// de la derecha («caducó · de 13:20 a 14:20») si cabe.
fn titulo_de_bloque(
    titulo: String,
    color: Color,
    derecha: Option<String>,
    ancho: usize,
    tema: &Tema,
) -> Line<'static> {
    let izquierda = Line::from(Span::styled(titulo, negrita(color)));
    let derecha = derecha
        .map(|texto| vec![Span::styled(texto, estilo(tema.paleta.inactivo))])
        .unwrap_or_default();
    a_tema(
        fila_con_derecha(izquierda, derecha, ancho, tema.ascii),
        tema,
    )
}

// --------------------------------------------------------------------- teclas

/// Las teclas que valen ahora, con su prioridad (1: la que más importa), en
/// el orden en que se dicen.
fn atajos_del_panel(
    panel: &PanelAgentes,
    datos: &DatosPanel,
    actual: Option<&FilaPanel>,
    incrustado: &Incrustado,
    estrecho: bool,
) -> Vec<(&'static str, &'static str, u8)> {
    let corto = |largo: &'static str, breve: &'static str| if estrecho { breve } else { largo };
    let cabecera = &datos.cabecera;
    let libre = cabecera.libre.as_ref();
    let mut generales: Vec<(&'static str, &'static str, u8)> = Vec::new();
    if !cabecera.sin_agentes && cabecera.existe {
        generales.push(("m", "modo", 3));
    }
    if libre.is_some_and(|libre| libre.estado != EstadoLibre::Cerrando) {
        generales.push(("t", "terminar", 3));
    }
    if libre.is_some_and(|libre| libre.estado == EstadoLibre::Suspendida) {
        generales.push(("a", "aceptar", 3));
    }
    if cabecera.retenida.is_some() {
        generales.push(("l", corto("liberar sudo", "sudo"), 4));
    }
    if libre.is_some_and(|libre| libre.sudo == SudoLibre::Permitido) {
        generales.push(("s", corto("olvidar sudo", "sudo"), 4));
    }
    let elegir = ("↑↓", "elegir", 3);
    let volver = ("Esc", "volver", 1);
    let mut pares: Vec<(&'static str, &'static str, u8)> = Vec::new();
    // Las teclas son de la elegida si se escribe en ella o si el cursor está
    // en su fila (`Ctrl+K` solo aprueba ahí).
    let de_la_elegida = panel.elegida.as_deref().filter(|elegida| {
        escribe_en(elegida)
            || matches!(actual, Some(FilaPanel::Peticion(info)) if info.id == elegida.peticion)
    });
    match (panel.elegida.as_deref(), de_la_elegida, actual) {
        (Some(elegida), _, _) if elegida.obsoleta.is_some() => {
            pares.push(elegir);
            pares.push(volver);
            return pares;
        }
        (_, Some(elegida), _) => {
            let escribiendo = escribe_en(elegida);
            match elegida.fase {
                FaseAprobacion::Motivo => {
                    return vec![("↵", "rechazar", 1), ("Esc", "no rechazar", 1)];
                }
                FaseAprobacion::Aprobando | FaseAprobacion::Rechazando => {
                    if elegida.espera_vencida() {
                        pares.push(volver);
                    }
                    return pares;
                }
                FaseAprobacion::Revisando => {
                    pares.push(("Ctrl+K", "aprobar", 1));
                    if !escribiendo {
                        pares.push(("x", "rechazar", 1));
                    }
                    if incrustado.desplazamiento.is_some() {
                        pares.push(("PgUp PgDn", corto("desplazar", "mover"), 2));
                    }
                    if elegida.pide_permiso_libre() && !escribiendo {
                        pares.push(("←→", "permiso", 2));
                    }
                    if elegida.sudo.campo_visible() {
                        pares.push((
                            "⇥",
                            if elegida.sudo.foco {
                                "salir"
                            } else {
                                "contraseña"
                            },
                            2,
                        ));
                    }
                }
                FaseAprobacion::PideSudo => {
                    if !elegida.sudo.bloqueado {
                        pares.push(("↵", "deliberar", 1));
                    }
                    if !escribiendo {
                        pares.push(("x", "rechazar", 1));
                    }
                }
                FaseAprobacion::Cargando | FaseAprobacion::Lectura => {}
            }
            pares.push(elegir);
            if escribiendo {
                pares.push(volver);
                return pares;
            }
        }
        (_, None, Some(FilaPanel::Peticion(_))) => {
            pares.push(("↵", corto("verla entera", "verla"), 1));
            pares.push(elegir);
        }
        (
            _,
            None,
            Some(FilaPanel::Fin {
                modo_id,
                fila,
                host,
                ..
            }),
        ) => {
            if fila.ruta().is_some() {
                pares.push(("↵", corto("abrir en Archivos", "abrir"), 1));
            }
            if matches!(host.comprobacion, Comprobacion::SinComprobar { .. })
                && !datos.reintentando.contains(&(*modo_id, host.host_id))
            {
                pares.push(("r", "reintentar", 1));
            }
            pares.push(elegir);
        }
        (_, None, Some(FilaPanel::Ultimo(_))) => {
            pares.push(("↵", "lo que vio", 1));
            pares.push(elegir);
        }
        (_, None, None) => {}
    }
    pares.extend(generales);
    pares.push(volver);
    pares
}

/// ¿Se escribe en la elegida (las teclas son de su campo: la contraseña de sudo
/// o el motivo del rechazo)? Lo mismo que mira el panel al repartir las
/// teclas.
fn escribe_en(elegida: &DialogoAprobacion) -> bool {
    match elegida.fase {
        FaseAprobacion::Motivo => true,
        FaseAprobacion::PideSudo => elegida.sudo.campo_visible(),
        FaseAprobacion::Revisando => elegida.sudo.campo_visible() && elegida.sudo.foco,
        _ => false,
    }
}

/// La línea de teclas: las que caben por prioridad, en su orden, separadas
/// por « · ». En estrecho, si con su texto no caben todas, las de prioridad 1
/// lo conservan y las demás se dicen solo con la tecla; si ni así, solo las
/// teclas («^K · x · m · t · Esc»).
fn linea_de_teclas(
    atajos: &[(&'static str, &'static str, u8)],
    ancho: usize,
    estrecho: bool,
    tema: &Tema,
) -> Line<'static> {
    const SEPARADOR: usize = 3;
    let ascii = tema.ascii;
    let tecla_de = |tecla: &str| {
        let tecla = if estrecho && tecla == "Ctrl+K" {
            "^K"
        } else {
            tecla
        };
        disposicion::adaptar(tecla, ascii)
    };
    let ancho_de = |(tecla, texto): &(String, String)| {
        columnas(tecla)
            + if texto.is_empty() {
                0
            } else {
                1 + columnas(texto)
            }
    };
    // Con texto: todas (0), las de prioridad 1 (1) o ninguna (2).
    let piezas = |escalon: u8| -> Vec<(String, String)> {
        atajos
            .iter()
            .map(|(tecla, texto, prioridad)| {
                let con_texto = escalon == 0 || (escalon == 1 && *prioridad == 1);
                (
                    tecla_de(tecla),
                    if con_texto {
                        disposicion::adaptar(texto, ascii)
                    } else {
                        String::new()
                    },
                )
            })
            .collect()
    };
    let total = |piezas: &[(String, String)]| {
        piezas.iter().map(ancho_de).sum::<usize>() + SEPARADOR * piezas.len().saturating_sub(1)
    };
    let escalones: &[u8] = if estrecho { &[0, 1, 2] } else { &[0] };
    let mut elegidas = piezas(*escalones.last().unwrap_or(&0));
    let mut caben = false;
    for escalon in escalones {
        let candidatas = piezas(*escalon);
        if total(&candidatas) <= ancho {
            elegidas = candidatas;
            caben = true;
            break;
        }
    }
    if !caben {
        // Por prioridad, conservando el orden.
        let mut orden: Vec<usize> = (0..elegidas.len()).collect();
        orden.sort_by_key(|indice| (atajos[*indice].2, *indice));
        let mut visibles = vec![false; elegidas.len()];
        let mut usado = 0;
        for indice in orden {
            let extra = ancho_de(&elegidas[indice]) + if usado == 0 { 0 } else { SEPARADOR };
            if usado + extra <= ancho {
                visibles[indice] = true;
                usado += extra;
            }
        }
        elegidas = elegidas
            .into_iter()
            .zip(visibles)
            .filter_map(|(pieza, visible)| visible.then_some(pieza))
            .collect();
    }
    let punto = disposicion::adaptar(" · ", ascii);
    let mut spans: Vec<Span<'static>> = Vec::new();
    for (indice, (tecla, texto)) in elegidas.into_iter().enumerate() {
        if indice > 0 {
            spans.push(Span::styled(punto.clone(), estilo(tema.paleta.inactivo)));
        }
        spans.push(atajo(&tecla, tema));
        if !texto.is_empty() {
            spans.push(Span::styled(format!(" {texto}"), estilo(tema.paleta.texto)));
        }
    }
    Line::from(spans)
}

// ------------------------------------------------------------------- pintado

/// El reparto vertical de un pintado.
#[derive(Debug, Default)]
struct Alturas {
    teclas: usize,
    regla_teclas: bool,
    /// Índices de las líneas de la cabecera que se pintan.
    cabecera: Vec<usize>,
    titulo_pendiente: bool,
    pendiente: usize,
    regla_antes: bool,
    elegida: usize,
    regla_despues: bool,
    titulo_fin: bool,
    fin: usize,
    titulo_ultimo: bool,
    ultimo: usize,
}

/// Las filas del panel de un bloque.
fn del_bloque(filas: &[FilaPanel], bloque: BloquePanel) -> Vec<(usize, &FilaPanel)> {
    filas
        .iter()
        .enumerate()
        .filter(|(_, fila)| fila.bloque() == bloque)
        .collect()
}

/// Lo que pide cada parte del panel, en filas.
#[derive(Debug, Clone, Default)]
struct Pide {
    /// Las líneas de la cabecera: su prioridad y sus renglones.
    cabecera: Vec<(u8, usize)>,
    /// Filas de cada bloque.
    peticiones: usize,
    fin: usize,
    ultimo: usize,
    /// La elegida (o el «↵ la abre entera»): lo imprescindible y lo que
    /// querría.
    elegida: (usize, usize),
}

/// Reparte el alto del panel. Con sitio: las teclas; la elegida, lo
/// imprescindible; el título de PENDIENTE y lo importante de la cabecera; el
/// bloque del cursor si es FIN o ÚLTIMO; las filas de PENDIENTE (hasta cinco),
/// el resto de la cabecera, FIN y ÚLTIMO; las separaciones; y lo que sobre, a
/// la elegida y luego a FIN. En estrecho, un solo bloque (`visible`): su
/// título y, en PENDIENTE, la elegida antes que la cabecera y sus filas.
fn repartir(
    alto_interior: usize,
    estrecho: bool,
    visible: BloquePanel,
    actual: BloquePanel,
    pide: &Pide,
) -> Alturas {
    let mut resto = alto_interior;
    let mut alto = Alturas {
        teclas: tomar(&mut resto, 1),
        ..Alturas::default()
    };
    let tomar_cabecera = |resto: &mut usize, alto: &mut Alturas, importantes: bool| {
        for (indice, (prioridad, renglones)) in pide.cabecera.iter().enumerate() {
            if (*prioridad == 0) == importantes && tomar_entero(resto, *renglones) {
                alto.cabecera.push(indice);
            }
        }
    };
    if estrecho {
        // Un solo bloque: el del cursor (o el de la elegida).
        let titulo = tomar_entero(&mut resto, 1);
        alto.titulo_pendiente = titulo && visible == BloquePanel::Peticiones;
        alto.titulo_fin = titulo && visible == BloquePanel::Fin;
        alto.titulo_ultimo = titulo && visible == BloquePanel::Ultimo;
        match visible {
            BloquePanel::Peticiones => {
                alto.elegida = tomar(&mut resto, pide.elegida.0);
                tomar_cabecera(&mut resto, &mut alto, true);
                if pide.peticiones > 0 {
                    alto.pendiente = tomar(&mut resto, 1);
                }
                alto.elegida += tomar(&mut resto, pide.elegida.1.saturating_sub(alto.elegida));
                alto.pendiente += tomar(
                    &mut resto,
                    pide.peticiones
                        .min(FILAS_PENDIENTE_ESTRECHO)
                        .saturating_sub(alto.pendiente),
                );
            }
            BloquePanel::Fin => {
                tomar_cabecera(&mut resto, &mut alto, true);
                alto.fin = tomar(&mut resto, pide.fin);
            }
            BloquePanel::Ultimo => {
                tomar_cabecera(&mut resto, &mut alto, true);
                alto.ultimo = tomar(&mut resto, pide.ultimo);
            }
        }
        tomar_cabecera(&mut resto, &mut alto, false);
    } else {
        alto.elegida = tomar(&mut resto, pide.elegida.0);
        alto.titulo_pendiente = tomar_entero(&mut resto, 1);
        tomar_cabecera(&mut resto, &mut alto, true);
        // El bloque del cursor, si es FIN o ÚLTIMO, se ve.
        match actual {
            BloquePanel::Fin if pide.fin > 0 && tomar_entero(&mut resto, 2) => {
                alto.titulo_fin = true;
                alto.fin = 1;
            }
            BloquePanel::Ultimo if pide.ultimo > 0 && tomar_entero(&mut resto, 2) => {
                alto.titulo_ultimo = true;
                alto.ultimo = 1;
            }
            _ => {}
        }
        if pide.peticiones > 0 {
            alto.pendiente = tomar(&mut resto, 1);
        }
        tomar_cabecera(&mut resto, &mut alto, false);
        alto.pendiente += tomar(
            &mut resto,
            pide.peticiones
                .min(FILAS_PENDIENTE)
                .saturating_sub(alto.pendiente),
        );
        if !alto.titulo_fin && pide.fin > 0 && tomar_entero(&mut resto, 2) {
            alto.titulo_fin = true;
            alto.fin = 1;
        }
        if alto.titulo_fin {
            alto.fin += tomar(
                &mut resto,
                pide.fin.min(FILAS_FIN_BASE).saturating_sub(alto.fin),
            );
        }
        // ÚLTIMO, también sin filas («sin actividad»), si hay sitio.
        if !alto.titulo_ultimo && tomar_entero(&mut resto, 2) {
            alto.titulo_ultimo = true;
            alto.ultimo = 1;
        }
        if alto.titulo_ultimo {
            alto.ultimo += tomar(
                &mut resto,
                pide.ultimo.min(FILAS_ULTIMO).saturating_sub(alto.ultimo),
            );
        }
        // Las separaciones, si caben.
        let sigue_algo = alto.titulo_fin || alto.titulo_ultimo;
        if alto.elegida > 0 {
            alto.regla_antes = tomar_entero(&mut resto, 1);
            if sigue_algo {
                alto.regla_despues = tomar_entero(&mut resto, 1);
            }
        }
        alto.regla_teclas = tomar_entero(&mut resto, 1);
        alto.elegida += tomar(&mut resto, pide.elegida.1.saturating_sub(alto.elegida));
        if alto.titulo_fin {
            alto.fin += tomar(&mut resto, pide.fin.saturating_sub(alto.fin));
        }
    }
    alto
}

/// Pinta el panel con los datos dados.
pub(crate) fn pintar_con(
    marco: &mut Frame,
    area: Rect,
    tema: &Tema,
    datos: &DatosPanel,
    panel: &PanelAgentes,
    disp: &mut Disposicion,
) {
    let ascii = tema.ascii;
    let estrecho = disposicion::panel_agentes_estrecho(area.width);
    // Casi toda el área: deja ver una fila del terminal arriba y abajo.
    let recta = centrar(area, ANCHO_MAX_DIALOGO, u16::MAX);
    let (margen, ancho_texto) = medidas(area, ANCHO_MAX_DIALOGO);

    let claves: Vec<ClaveFila> = datos.filas.iter().map(FilaPanel::clave).collect();
    let posicion = panel.cursor.posicion(&claves);
    let actual = datos.filas.get(posicion);
    let bloque_actual = panel.bloque_actual(&datos.filas);
    // Con una petición elegida (también obsoleta, con su «YA NO PENDIENTE»),
    // en estrecho se ve su bloque aunque el cursor no esté en ella.
    let bloque_visible = if panel.elegida.is_some() {
        BloquePanel::Peticiones
    } else {
        bloque_actual
    };
    let peticiones = del_bloque(&datos.filas, BloquePanel::Peticiones);
    let fin = del_bloque(&datos.filas, BloquePanel::Fin);
    let ultimo = del_bloque(&datos.filas, BloquePanel::Ultimo);

    // El marco: en rojo con vía libre o una elegida obsoleta o con el aviso
    // del arranque.
    let elegida = panel.elegida.as_deref();
    let elegida_en_rojo = elegida.is_some_and(|elegida| {
        elegida.obsoleta.is_some()
            || elegida
                .detalle
                .as_deref()
                .is_some_and(|detalle| detalle.aviso_arranque.is_some())
    });
    let (texto_modo, modo_libre) = texto_del_modo(&datos.cabecera, estrecho);
    let rojo = elegida_en_rojo || con_via_libre(&datos.cabecera);
    let color = if rojo {
        tema.paleta.critico
    } else {
        tema.paleta.acento
    };
    let host = sanear_linea(&panel.host, ascii);
    let ancho_titulos = usize::from(recta.width.saturating_sub(4));
    let titulo = disposicion::recortar(
        &disposicion::adaptar(&format!("AGENTES · {host}"), ascii),
        ancho_titulos,
        ascii,
    );
    // Si el modo con lo que queda no cabe junto al título (a 40 columnas,
    // «con aprobación · 8 h»), al menos el modo: la cabecera no lo repite.
    let cabe = |derecha: &str| {
        columnas(&titulo) + 2 + columnas(derecha) + 2 < usize::from(recta.width.saturating_sub(2))
    };
    let mut derecha = disposicion::adaptar(&texto_modo, ascii);
    if !cabe(&derecha) {
        let corto = datos
            .cabecera
            .modo
            .map_or("sin modo", |modo| modo.para_persona());
        derecha = disposicion::adaptar(corto, ascii);
    }
    let mut bloque = Block::default()
        .borders(Borders::ALL)
        .border_set(tema.bordes())
        .border_style(estilo(color))
        .title(Span::styled(format!(" {titulo} "), negrita(color)));
    // « titulo » y « derecha » con al menos una raya entre los dos.
    if cabe(&derecha) {
        bloque = bloque.title(
            Line::from(Span::styled(
                format!(" {derecha} "),
                if modo_libre {
                    negrita(tema.paleta.critico)
                } else {
                    estilo(tema.paleta.texto)
                },
            ))
            .right_aligned(),
        );
    }
    let interior = bloque.inner(recta);
    marco.render_widget(Clear, recta);
    marco.render_widget(bloque, recta);
    if ancho_texto == 0 || interior.height == 0 {
        return;
    }
    let x = interior.x + margen;
    let ancho = ancho_texto;

    // La cabecera, ya partida en renglones.
    let cabecera: Vec<(u8, Vec<Line<'static>>)> =
        lineas_de_cabecera(&datos.cabecera, &host, estrecho, tema)
            .into_iter()
            .map(|(prioridad, linea)| (prioridad, envolver(&a_tema(linea, tema), ancho, 2)))
            .collect();

    // Lo que pide la elegida (lo imprescindible y lo que querría).
    let sangria = if estrecho { 0 } else { SANGRIA_ELEGIDA };
    let ancho_elegida = u16::try_from(ancho)
        .unwrap_or(u16::MAX)
        .saturating_sub(sangria);
    let estrecho_elegida = area.width < agentes_aprobacion::ESTRECHO_APROBACION;
    let (elegida_minima, elegida_deseada) = match elegida {
        Some(elegida) => agentes_aprobacion::medir_incrustado(
            tema,
            elegida,
            ancho_elegida,
            interior.height,
            estrecho_elegida,
            datos.ahora,
        ),
        // Sin elegida con el cursor en una petición: «↵ la abre entera».
        None if matches!(actual, Some(FilaPanel::Peticion(_))) => (1, 1),
        None => (0, 0),
    };

    // --- el reparto del alto
    let pide = Pide {
        cabecera: cabecera
            .iter()
            .map(|(prioridad, renglones)| (*prioridad, renglones.len()))
            .collect(),
        peticiones: peticiones.len(),
        fin: fin.len(),
        ultimo: ultimo.len(),
        elegida: (elegida_minima, elegida_deseada),
    };
    let alto = repartir(
        usize::from(interior.height),
        estrecho,
        bloque_visible,
        bloque_actual,
        &pide,
    );

    // --- el pintado, de arriba abajo
    let limite = interior.y + interior.height;
    let mut y = interior.y;
    let poner = |marco: &mut Frame, linea: Line<'static>, y: &mut u16| {
        if *y < limite {
            marco.render_widget(
                Paragraph::new(vec![linea]),
                Rect::new(x, *y, u16::try_from(ancho).unwrap_or(u16::MAX), 1),
            );
            *y += 1;
        }
    };
    for (indice, (_, renglones)) in cabecera.iter().enumerate() {
        if alto.cabecera.contains(&indice) {
            for renglon in renglones {
                poner(marco, renglon.clone(), &mut y);
            }
        }
    }

    // Cuántos bloques hay (para «1/3» en estrecho).
    let bloques: Vec<BloquePanel> = [
        BloquePanel::Peticiones,
        BloquePanel::Fin,
        BloquePanel::Ultimo,
    ]
    .into_iter()
    .filter(|bloque| match bloque {
        BloquePanel::Peticiones => !peticiones.is_empty() || elegida.is_some(),
        BloquePanel::Fin => !fin.is_empty(),
        BloquePanel::Ultimo => !ultimo.is_empty(),
    })
    .collect();
    let de_cuantos = |bloque: BloquePanel| -> String {
        match bloques.iter().position(|otro| *otro == bloque) {
            Some(indice) if estrecho && bloques.len() > 1 => {
                format!(" · {}/{}", indice + 1, bloques.len())
            }
            _ => String::new(),
        }
    };

    // La ventana de las filas de un bloque: sigue al cursor si está en él (y
    // se registra para las teclas).
    let mut registrada = false;
    let mut ventana = |bloque: BloquePanel,
                       filas: &[(usize, &FilaPanel)],
                       visibles: usize,
                       disp: &mut Disposicion|
     -> usize {
        let local = filas.iter().position(|(indice, _)| *indice == posicion);
        let es_del_cursor = bloque == bloque_actual;
        let ancla = if es_del_cursor {
            panel.cursor.inicio
        } else {
            0
        };
        let inicio = disposicion::ventana(ancla, local.unwrap_or(0), visibles, filas.len());
        if es_del_cursor {
            registrada = true;
            disp.registrar(
                Lista::PanelAgentes,
                VentanaLista {
                    inicio,
                    filas: visibles,
                    total: filas.len(),
                },
            );
        }
        inicio
    };

    let mut incrustado = Incrustado::default();
    let ver_peticiones = !estrecho || bloque_visible == BloquePanel::Peticiones;
    if ver_peticiones {
        if alto.titulo_pendiente {
            let titulo = if peticiones.is_empty() {
                "PENDIENTE · nada que aprobar".to_string()
            } else {
                format!("PENDIENTE · {}", peticiones.len())
            };
            poner(
                marco,
                titulo_de_bloque(
                    format!("{titulo}{}", de_cuantos(BloquePanel::Peticiones)),
                    if peticiones.is_empty() {
                        tema.paleta.inactivo
                    } else {
                        tema.paleta.acento
                    },
                    None,
                    ancho,
                    tema,
                ),
                &mut y,
            );
        }
        let inicio = ventana(BloquePanel::Peticiones, &peticiones, alto.pendiente, disp);
        for (indice, fila) in peticiones.iter().skip(inicio).take(alto.pendiente) {
            if let FilaPanel::Peticion(info) = fila {
                poner(
                    marco,
                    fila_de_peticion(
                        info,
                        *indice == posicion,
                        datos.ahora,
                        estrecho,
                        ancho,
                        tema,
                    ),
                    &mut y,
                );
            }
        }
        if alto.regla_antes {
            poner(marco, regla(ancho, tema), &mut y);
        }
        if alto.elegida > 0 {
            let alto_elegida = u16::try_from(alto.elegida)
                .unwrap_or(u16::MAX)
                .min(limite.saturating_sub(y));
            match elegida {
                Some(elegida) => {
                    let zona = Rect::new(x + sangria, y, ancho_elegida, alto_elegida);
                    incrustado = agentes_aprobacion::pintar_incrustado(
                        marco,
                        zona,
                        tema,
                        elegida,
                        estrecho_elegida,
                        datos.ahora,
                        disp,
                    );
                }
                None => {
                    let mut aviso = Line::from(Span::styled(
                        if estrecho {
                            "↵ la abre entera".to_string()
                        } else {
                            "↵ la abre entera para aprobarla o rechazarla".to_string()
                        },
                        estilo(tema.paleta.inactivo),
                    ));
                    aviso = a_tema(aviso, tema);
                    marco.render_widget(
                        Paragraph::new(vec![aviso]),
                        Rect::new(x + sangria, y, ancho_elegida, alto_elegida.min(1)),
                    );
                }
            }
            y = y.saturating_add(alto_elegida);
        }
        if alto.regla_despues {
            poner(marco, regla(ancho, tema), &mut y);
        }
    }

    if alto.titulo_fin {
        let en_rojo = fin.iter().any(|(_, fila)| match fila {
            FilaPanel::Fin { host, .. } => crate::app::agentes::fin_libre::en_rojo(host),
            _ => false,
        });
        let motivo = fin.first().and_then(|(_, fila)| match fila {
            FilaPanel::Fin { modo_id, .. } => datos.fin_motivo.get(modo_id).cloned(),
            _ => None,
        });
        poner(
            marco,
            titulo_de_bloque(
                format!(
                    "FIN DE LA VÍA LIBRE · {host}{}",
                    de_cuantos(BloquePanel::Fin)
                ),
                if en_rojo {
                    tema.paleta.critico
                } else {
                    tema.paleta.acento
                },
                motivo.filter(|_| !estrecho),
                ancho,
                tema,
            ),
            &mut y,
        );
        let inicio = ventana(BloquePanel::Fin, &fin, alto.fin, disp);
        // Lo que se pinta de cada resumen, para que el panel solo lo dé por
        // visto si llegó a ver todas sus filas.
        let mut pintadas: Vec<FinPintado> = Vec::new();
        for (indice, fila) in fin.iter().skip(inicio).take(alto.fin) {
            let antes = y;
            poner(
                marco,
                fila_de_fin(fila, *indice == posicion, datos, estrecho, ancho, tema),
                &mut y,
            );
            let FilaPanel::Fin {
                modo_id,
                indice: del_host,
                ..
            } = fila
            else {
                continue;
            };
            if y > antes {
                let generado = datos.fin_generado.get(modo_id).copied().unwrap_or(0);
                match pintadas
                    .iter_mut()
                    .find(|otro| otro.modo_id == *modo_id && otro.generado == generado)
                {
                    Some(resumen) => resumen.filas.push(*del_host),
                    None => pintadas.push(FinPintado {
                        modo_id: *modo_id,
                        generado,
                        filas: vec![*del_host],
                    }),
                }
            }
        }
        disp.fin_pintado = pintadas;
    }

    if alto.titulo_ultimo {
        poner(
            marco,
            titulo_de_bloque(
                format!("ÚLTIMO{}", de_cuantos(BloquePanel::Ultimo)),
                tema.paleta.acento,
                None,
                ancho,
                tema,
            ),
            &mut y,
        );
        if ultimo.is_empty() {
            if alto.ultimo > 0 {
                poner(
                    marco,
                    a_tema(
                        Line::from(Span::styled(
                            format!("  sin actividad de agentes en {host}"),
                            estilo(tema.paleta.inactivo),
                        )),
                        tema,
                    ),
                    &mut y,
                );
            }
        } else {
            let actividad: Vec<&InfoActividadAgente> = ultimo
                .iter()
                .filter_map(|(_, fila)| match fila {
                    FilaPanel::Ultimo(info) => Some(info),
                    _ => None,
                })
                .collect();
            let ancho_herramienta = actividad
                .iter()
                .map(|info| columnas(&sanear_linea(&info.herramienta, ascii)))
                .max()
                .unwrap_or(0)
                .min(ANCHO_HERRAMIENTA);
            let con_agente = actividad
                .iter()
                .any(|info| info.agente != actividad[0].agente);
            let inicio = ventana(BloquePanel::Ultimo, &ultimo, alto.ultimo, disp);
            for (indice, fila) in ultimo.iter().skip(inicio).take(alto.ultimo) {
                if let FilaPanel::Ultimo(info) = fila {
                    poner(
                        marco,
                        fila_de_ultimo(
                            info,
                            *indice == posicion,
                            ancho_herramienta,
                            con_agente,
                            estrecho,
                            ancho,
                            tema,
                        ),
                        &mut y,
                    );
                }
            }
        }
    }
    if !registrada {
        // Sin filas en el bloque del cursor: la lista existe, vacía.
        disp.registrar(
            Lista::PanelAgentes,
            VentanaLista {
                inicio: 0,
                filas: 0,
                total: 0,
            },
        );
    }

    // Las teclas, abajo del todo (con su separación, si cabe).
    if alto.teclas > 0 {
        let fila_teclas = limite - 1;
        if alto.regla_teclas && fila_teclas > interior.y {
            let (izquierda, medio, derecha) = if ascii {
                ("+", "-", "+")
            } else {
                ("├", "─", "┤")
            };
            let separador = format!(
                "{izquierda}{}{derecha}",
                medio.repeat(usize::from(recta.width.saturating_sub(2)))
            );
            marco.render_widget(
                Paragraph::new(Line::from(Span::styled(separador, estilo(color)))),
                Rect::new(recta.x, fila_teclas - 1, recta.width, 1),
            );
        }
        let atajos = atajos_del_panel(panel, datos, actual, &incrustado, estrecho);
        marco.render_widget(
            Paragraph::new(vec![linea_de_teclas(&atajos, ancho, estrecho, tema)]),
            Rect::new(x, fila_teclas, u16::try_from(ancho).unwrap_or(u16::MAX), 1),
        );
    }

    // El desplazamiento de la región de la elegida, en el borde de abajo
    // («PgUp PgDn 2/5»: las flechas eligen fila). Si hay que verla hasta el
    // final para aprobarla y aún no se ha visto, lo dice con la tecla del
    // panel, `PgDn` (en el diálogo es `↓`).
    if let Some((inicio, filas, total)) = incrustado.desplazamiento {
        let posiciones = total.saturating_sub(filas) + 1;
        let que = match (incrustado.falta_el_final, estrecho) {
            (true, false) => "baja hasta el final (PgDn)",
            (true, true) => "PgDn hasta el final",
            (false, _) => "PgUp PgDn",
        };
        let texto = format!(" {que} {}/{posiciones} ", inicio + 1);
        let ancho_indicador = u16::try_from(columnas(&texto)).unwrap_or(u16::MAX);
        if ancho_indicador + 4 <= recta.width && recta.height >= 2 {
            marco.render_widget(
                Paragraph::new(Line::from(Span::styled(texto, estilo(color)))),
                Rect::new(
                    recta.x + recta.width - 2 - ancho_indicador,
                    recta.y + recta.height - 1,
                    ancho_indicador,
                    1,
                ),
            );
        }
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::agentes::peticiones::{
        DetallePeticionAgente, InfoLibreHost, NecesidadSudo, RecuentosLibre, ResumenHostLibre,
    };
    use crate::app::agentes::fin_libre::FilaFin;
    use crate::protocolo::RANGO_AGENTES;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    /// 2023-11-14 22:13:20 UTC: fija, para que «hace 5 s» no dependa del reloj.
    const AHORA: i64 = 1_700_000_000;

    fn tema_ascii() -> Tema {
        let mut tema = Tema::respaldo();
        tema.ascii = true;
        tema.glifos = crate::tema::Glifos::ascii();
        tema
    }

    fn peticion(
        id: u64,
        resumen: &str,
        sudo: NecesidadSudo,
        sudo_libre: bool,
    ) -> InfoPeticionAgente {
        InfoPeticionAgente {
            id: RANGO_AGENTES + id,
            agente: "claude".to_string(),
            host_id: 1,
            host: "web-01".to_string(),
            herramienta: "ejecutar".to_string(),
            modo: "libre".to_string(),
            resumen: resumen.to_string(),
            creada_epoca: AHORA - 5,
            caduca_epoca: AHORA + 600,
            delibera: false,
            sudo,
            estado: EstadoPeticion::Pendiente,
            libre: true,
            sudo_libre,
            aviso_arranque: None,
        }
    }

    fn detalle(id: u64, orden: &str) -> DetallePeticionAgente {
        DetallePeticionAgente {
            peticion: RANGO_AGENTES + id,
            agente: "claude".to_string(),
            host_id: 1,
            host: "web-01".to_string(),
            herramienta: "ejecutar".to_string(),
            modo: "libre".to_string(),
            creada_epoca: AHORA - 5,
            caduca_epoca: AHORA + 600,
            sudo: NecesidadSudo::ConClave,
            libre: true,
            sudo_libre: true,
            aviso_arranque: None,
            orden: Some(orden.to_string()),
            plazo_seg: Some(60),
            ruta: None,
            ruta_real: None,
            cabecera: None,
            diff: None,
            bytes_antes: None,
            bytes_despues: None,
            sha256_actual: None,
            objetivo: None,
            accion: None,
            snippet: None,
            comando: None,
            plan: None,
        }
    }

    /// La elegida en revisión, con la contraseña de sudo y las dos opciones
    /// de la vía libre.
    fn elegida(id: u64, orden: &str) -> Box<DialogoAprobacion> {
        let mut dialogo = DialogoAprobacion::de_lectura(detalle(id, orden));
        dialogo.fase = FaseAprobacion::Revisando;
        dialogo.sudo.necesidad = NecesidadSudo::ConClave;
        dialogo.sudo.foco = true;
        Box::new(dialogo)
    }

    fn actividad(id: u64, herramienta: &str, objetivo: &str, libre: bool) -> InfoActividadAgente {
        InfoActividadAgente {
            id: RANGO_AGENTES + id,
            epoca: AHORA - 120,
            agente: "claude".to_string(),
            host: "web-01".to_string(),
            herramienta: herramienta.to_string(),
            objetivo: objetivo.to_string(),
            estado: EstadoPeticion::Hecha,
            duracion_ms: Some(200),
            resumen: "0".to_string(),
            libre,
        }
    }

    fn resumen_de_host(en_rojo: bool) -> ResumenHostLibre {
        ResumenHostLibre {
            host_id: 1,
            host: "web-01".to_string(),
            recuentos: RecuentosLibre {
                ordenes_libres: 3,
                ..RecuentosLibre::default()
            },
            sudo_ventana: false,
            rutas_escritas: Vec::new(),
            acciones: Vec::new(),
            snippets: Vec::new(),
            comprobacion: if en_rojo {
                Comprobacion::ConCambios
            } else {
                Comprobacion::SinCambios
            },
            cambios: Vec::new(),
            cambios_mas: 0,
            procesos: Vec::new(),
            procesos_mas: 0,
            procesos_disponibles: true,
            sin_hash: false,
            sin_mirar: 0,
            grupos_sin_comprobar: Vec::new(),
            en_rojo,
            retenida: false,
            ptrace: crate::agentes::peticiones::Ptrace::Cerrado,
        }
    }

    fn libre(estado: EstadoLibre, sudo: SudoLibre) -> InfoLibreHost {
        InfoLibreHost {
            modo_id: 7,
            host_id: 1,
            host: "web-01".to_string(),
            hasta_epoca: AHORA + 42 * 60,
            estado,
            preparado: true,
            aviso_fin: false,
            bloqueo: Some(Bloqueo::Setpriv),
            sudo,
            avisos: vec!["grupo docker: con vía libre puede ser root".to_string()],
            recuentos: RecuentosLibre::default(),
            agentes: vec!["claude".to_string()],
            ptrace: false,
        }
    }

    /// Un panel con una petición de sudo con vía libre elegida, el resumen FIN
    /// del host y dos filas de ÚLTIMO.
    fn completo() -> (DatosPanel, PanelAgentes) {
        let filas = vec![
            FilaPanel::Peticion(peticion(
                1,
                "apt install -y fail2ban",
                NecesidadSudo::ConClave,
                true,
            )),
            FilaPanel::Fin {
                modo_id: 7,
                indice: 0,
                fila: FilaFin {
                    host: 0,
                    fila: Fila::Host,
                },
                host: resumen_de_host(true),
            },
            FilaPanel::Ultimo(actividad(2, "ejecutar", "systemctl status nginx", true)),
            FilaPanel::Ultimo(actividad(
                3,
                "escribir_fichero",
                "/etc/nginx/conf.d/app.conf",
                false,
            )),
        ];
        let datos = DatosPanel {
            cabecera: CabeceraPanel {
                existe: true,
                modo: Some(ModoAgente::Libre),
                por: vec!["host web-01".to_string()],
                quedan_min: Some(42),
                libre: Some(libre(EstadoLibre::Abierta, SudoLibre::PidePermiso)),
                propios: vec![7],
                tambien: Vec::new(),
                sin_agentes: false,
                retenida: None,
            },
            filas,
            fin_motivo: HashMap::from([(7, "caducó · de 13:20 a 14:20".to_string())]),
            fin_generado: HashMap::from([(7, AHORA)]),
            reintentando: HashSet::new(),
            ahora: AHORA,
        };
        let mut panel = PanelAgentes::nuevo(1, "web-01");
        panel.cursor.id = Some(ClaveFila::Peticion(RANGO_AGENTES + 1));
        panel.elegida = Some(elegida(1, "sudo -- apt install -y fail2ban"));
        (datos, panel)
    }

    /// Pinta y devuelve las filas del búfer como texto y la disposición.
    fn pintar(
        cols: u16,
        filas: u16,
        tema: &Tema,
        datos: &DatosPanel,
        panel: &PanelAgentes,
    ) -> (Vec<String>, Disposicion, ratatui::buffer::Buffer) {
        let mut terminal = Terminal::new(TestBackend::new(cols, filas)).expect("terminal");
        let mut disp = Disposicion::default();
        disp.area = Rect::new(0, 0, cols, filas);
        terminal
            .draw(|marco| {
                pintar_con(marco, marco.area(), tema, datos, panel, &mut disp);
            })
            .expect("pintado");
        let buffer = terminal.backend().buffer().clone();
        let lineas = (0..filas)
            .map(|y| {
                let mut linea = String::new();
                let mut x = 0;
                while x < cols {
                    let simbolo = buffer[(x, y)].symbol();
                    linea.push_str(simbolo);
                    x += simbolo.cell_width().max(1);
                }
                linea
            })
            .collect();
        (lineas, disp, buffer)
    }

    fn contiene(lineas: &[String], texto: &str) -> bool {
        lineas.iter().any(|linea| linea.contains(texto))
    }

    #[test]
    fn a_80x24_se_ve_todo_lo_del_mockup() {
        let (datos, panel) = completo();
        let (lineas, disp, _) = pintar(80, 24, &Tema::respaldo(), &datos, &panel);
        let todo = lineas.join("\n");
        assert!(lineas[1].contains("AGENTES · web-01"), "{todo}");
        assert!(lineas[1].contains("libre · quedan 42 min"), "{todo}");
        assert!(
            contiene(
                &lineas,
                "sudo: pide permiso · órdenes libres con sudo bloqueado (setpriv)"
            ),
            "{todo}"
        );
        assert!(contiene(&lineas, "PENDIENTE · 1"), "{todo}");
        assert!(
            contiene(&lineas, "▸ claude · sudo · apt install -y fail2ban"),
            "{todo}"
        );
        assert!(contiene(&lineas, "hace 5 s"), "{todo}");
        // La elegida, entera: la orden, la contraseña y las dos opciones.
        assert!(
            contiene(&lineas, "sudo -- apt install -y fail2ban"),
            "{todo}"
        );
        assert!(contiene(&lineas, "Contraseña de sudo"), "{todo}");
        assert!(contiene(&lineas, "solo esta orden"), "{todo}");
        assert!(contiene(&lineas, "hasta que acabe la ventana"), "{todo}");
        // FIN y ÚLTIMO.
        assert!(contiene(&lineas, "FIN DE LA VÍA LIBRE · web-01"), "{todo}");
        assert!(contiene(&lineas, "ÚLTIMO"), "{todo}");
        assert!(contiene(&lineas, "systemctl status nginx"), "{todo}");
        assert!(contiene(&lineas, "✓ 0 · libre"), "{todo}");
        // Las teclas, abajo, con su separación.
        assert!(lineas[21].contains("Ctrl+K aprobar"), "{todo}");
        assert!(lineas[21].contains("Esc volver"), "{todo}");
        assert!(lineas[20].starts_with(" ├"), "{todo}");
        // La región de la elegida, registrada como la del diálogo, y la
        // ventana del bloque del cursor.
        let modal = disp.lista(Lista::Modal).expect("la región se registra");
        assert_eq!((modal.inicio, modal.total), (0, 1));
        assert!(modal.filas >= 3);
        let filas = disp
            .lista(Lista::PanelAgentes)
            .expect("las filas se registran");
        assert_eq!((filas.inicio, filas.total), (0, 1));
    }

    #[test]
    fn a_200x60_tiene_el_ancho_de_un_dialogo_y_no_se_desborda() {
        let (datos, panel) = completo();
        let (lineas, disp, _) = pintar(200, 60, &Tema::respaldo(), &datos, &panel);
        let todo = lineas.join("\n");
        // 100 columnas, centrado: el terminal se ve a los lados.
        assert!(lineas[1].starts_with(&" ".repeat(50)), "{todo}");
        assert!(contiene(&lineas, "caducó · de 13:20 a 14:20"), "{todo}");
        assert!(contiene(&lineas, "escribir_fichero"), "{todo}");
        assert!(disp.lista(Lista::Modal).is_some());
        // Deja ver una fila del terminal arriba y abajo.
        assert!(lineas[0].trim().is_empty() && lineas[59].trim().is_empty());
    }

    #[test]
    fn a_40x12_se_ven_la_cabecera_la_elegida_y_las_teclas() {
        let (datos, panel) = completo();
        let (lineas, disp, _) = pintar(40, 12, &Tema::respaldo(), &datos, &panel);
        let todo = lineas.join("\n");
        assert!(lineas[1].contains("AGENTES · web-01"), "{todo}");
        // Estrecho: un bloque cada vez, y dice cuántos hay.
        assert!(contiene(&lineas, "PENDIENTE · 1 · 1/3"), "{todo}");
        assert!(!contiene(&lineas, "ÚLTIMO"), "{todo}");
        assert!(!contiene(&lineas, "FIN DE LA VÍA LIBRE"), "{todo}");
        // La orden, la contraseña y las dos opciones.
        assert!(contiene(&lineas, "apt install -y fail2ban"), "{todo}");
        assert!(contiene(&lineas, "Clave sudo"), "{todo}");
        assert!(contiene(&lineas, "esta orden"), "{todo}");
        // Teclas cortas, en la última fila del panel.
        assert!(lineas[9].contains("^K aprobar"), "{todo}");
        assert!(lineas[9].contains("Esc"), "{todo}");
        assert!(disp.lista(Lista::Modal).is_some(), "{todo}");
        // Nada se sale de su fila.
        for linea in &lineas {
            assert!(columnas(linea) <= 40, "{linea}");
        }
    }

    #[test]
    fn en_estrecho_se_ve_el_bloque_del_cursor() {
        let (datos, mut panel) = completo();
        panel.elegida = None;
        panel.cursor.id = Some(ClaveFila::Ultimo(RANGO_AGENTES + 3));
        let (lineas, disp, _) = pintar(50, 16, &Tema::respaldo(), &datos, &panel);
        let todo = lineas.join("\n");
        assert!(contiene(&lineas, "ÚLTIMO · 3/3"), "{todo}");
        assert!(!contiene(&lineas, "PENDIENTE"), "{todo}");
        assert!(contiene(&lineas, "▸ "), "{todo}");
        // Sin hora ni columnas: el sitio es para el objetivo.
        assert!(
            contiene(&lineas, "▸ escribir_fichero /etc/nginx/conf"),
            "{todo}"
        );
        assert!(contiene(&lineas, "↵ lo que vio"), "{todo}");
        // Sin elegida no se registra la región: Ctrl+K no aprueba nada.
        assert!(disp.lista(Lista::Modal).is_none());
        let ventana = disp.lista(Lista::PanelAgentes).expect("ventana");
        assert_eq!(ventana.total, 2);
        // FIN, con el cursor en él.
        panel.cursor.id = Some(ClaveFila::Fin {
            modo_id: 7,
            indice: 0,
        });
        let (lineas, _, _) = pintar(50, 16, &Tema::respaldo(), &datos, &panel);
        let todo = lineas.join("\n");
        assert!(
            contiene(&lineas, "FIN DE LA VÍA LIBRE · web-01 · 2/3"),
            "{todo}"
        );
        assert!(contiene(&lineas, "⚠"), "{todo}");
    }

    #[test]
    fn en_ascii_no_queda_ningun_glifo_y_libre_sigue_con_su_texto() {
        let (datos, panel) = completo();
        for (cols, filas) in [(40, 12), (80, 24), (200, 60)] {
            let (lineas, _, _) = pintar(cols, filas, &tema_ascii(), &datos, &panel);
            let todo = lineas.join("\n");
            // Las letras con tilde se quedan (`texto_ascii`); nada más.
            assert!(
                todo.chars().all(|c| c.is_ascii() || c.is_alphabetic()),
                "{cols}x{filas}:\n{todo}"
            );
            assert!(todo.contains("libre"), "{cols}x{filas}:\n{todo}");
            assert!(todo.contains("AGENTES - web-01"), "{cols}x{filas}:\n{todo}");
        }
        let (lineas, _, _) = pintar(80, 24, &tema_ascii(), &datos, &panel);
        let todo = lineas.join("\n");
        // ✓ pasa a «ok», ▸ a «>» y · a «-».
        assert!(todo.contains("ok 0 - libre"), "{todo}");
        assert!(todo.contains("> claude - sudo - apt install"), "{todo}");
    }

    #[test]
    fn una_orden_hostil_no_finge_filas_ni_escapes() {
        let (mut datos, mut panel) = completo();
        let hostil = "ls\nPENDIENTE · 9\n\u{1b}[2J\u{202e}x\rFALSA";
        datos.filas[0] = FilaPanel::Peticion(peticion(1, hostil, NecesidadSudo::No, false));
        datos.filas[2] = FilaPanel::Ultimo(actividad(2, "ejecutar\nfalsa", hostil, false));
        // Sin elegida: se ven las filas (la región de una elegida enseña la
        // orden entera, con sus líneas, sangrada como en el diálogo).
        panel.elegida = None;
        for (cols, filas) in [(40, 12), (80, 24), (200, 60)] {
            let (lineas, _, buffer) = pintar(cols, filas, &Tema::respaldo(), &datos, &panel);
            let todo = lineas.join("\n");
            // Ninguna fila empieza con lo que el agente quería fingir.
            for linea in &lineas {
                let sin_bordes = linea.trim_matches(|c: char| c == '│' || c == ' ');
                assert!(
                    !sin_bordes.starts_with("PENDIENTE · 9"),
                    "{cols}x{filas}:\n{todo}"
                );
                assert!(!sin_bordes.starts_with("FALSA"), "{cols}x{filas}:\n{todo}");
            }
            // Ningún carácter de control llega al búfer.
            for celda in buffer.content() {
                assert!(
                    !celda
                        .symbol()
                        .chars()
                        .any(|c| c.is_control() || c == '\u{202e}'),
                    "{cols}x{filas}: {:?}",
                    celda.symbol()
                );
            }
            if cols >= 80 {
                assert!(todo.contains('␊'), "{cols}x{filas}:\n{todo}");
            }
        }
    }

    #[test]
    fn ya_no_pendiente_sale_en_rojo_arriba_de_la_elegida() {
        let (mut datos, mut panel) = completo();
        // La petición ya no está en la lista; la elegida queda obsoleta.
        datos.filas.remove(0);
        datos.cabecera.libre = None;
        datos.cabecera.modo = Some(ModoAgente::ConAprobacion);
        let mut obsoleta = elegida(1, "sudo -- apt install -y fail2ban");
        obsoleta.marcar_obsoleta("la canceló el agente");
        panel.elegida = Some(obsoleta);
        panel.cursor.id = Some(ClaveFila::Peticion(RANGO_AGENTES + 1));
        let (lineas, _, buffer) = pintar(80, 24, &Tema::respaldo(), &datos, &panel);
        let todo = lineas.join("\n");
        let fila = lineas
            .iter()
            .position(|linea| linea.contains("YA NO PENDIENTE · claude · ejecutar"))
            .unwrap_or_else(|| panic!("YA NO PENDIENTE:\n{todo}"));
        assert!(contiene(&lineas, "la canceló el agente"), "{todo}");
        // En rojo, y el marco también.
        let (antes, _) = lineas[fila].split_once("YA NO").expect("YA NO");
        let x = u16::try_from(antes.chars().count()).expect("columna");
        let tema = Tema::respaldo();
        assert_eq!(
            buffer[(x, u16::try_from(fila).expect("fila"))].fg,
            tema.paleta.critico
        );
        assert_eq!(buffer[(10, 1)].fg, tema.paleta.critico, "el borde");
        // Solo se puede elegir otra o volver.
        assert!(contiene(&lineas, "Esc volver"), "{todo}");
        assert!(!contiene(&lineas, "Ctrl+K"), "{todo}");
    }

    #[test]
    fn una_orden_larga_dice_pgdn_y_su_ventana_mide_por_columnas() {
        let (datos, mut panel) = completo();
        let larga = "漢".repeat(400);
        panel.elegida = Some(elegida(1, &larga));
        let (lineas, disp, _) = pintar(80, 24, &Tema::respaldo(), &datos, &panel);
        let todo = lineas.join("\n");
        let modal = disp.lista(Lista::Modal).expect("región");
        // 800 columnas en renglones de 70 - 2 (el canal) = 68 columnas: 12
        // renglones (un ideograma no se parte).
        assert_eq!(modal.total, 800usize.div_ceil(68), "{todo}");
        assert!(modal.inicio + modal.filas < modal.total, "no cabe entera");
        assert!(lineas[22].contains("PgUp PgDn 1/10"), "{todo}");
        assert!(contiene(&lineas, "PgUp PgDn desplazar"), "{todo}");
        // Bajando hasta el final, se ve el último renglón.
        panel.elegida.as_mut().unwrap().desplazamiento = usize::MAX;
        let (_, disp, _) = pintar(80, 24, &Tema::respaldo(), &datos, &panel);
        let modal = disp.lista(Lista::Modal).expect("región");
        assert_eq!(modal.inicio + modal.filas, modal.total);
    }

    #[test]
    fn con_el_aviso_del_arranque_dice_que_baje_hasta_el_final_con_pgdn() {
        use crate::agentes::foto::{Aspectos, CambioFoto, ClaseCambio, Grupo};
        use crate::agentes::peticiones::AvisoArranque;
        let (mut datos, mut panel) = completo();
        datos.cabecera.libre = None;
        datos.cabecera.modo = Some(ModoAgente::ConAprobacion);
        let mut con_aviso = detalle(1, "sudo -- apt install -y fail2ban");
        con_aviso.aviso_arranque = Some(AvisoArranque {
            cambios: (0..12)
                .map(|n| CambioFoto {
                    clase: ClaseCambio::Cambiado,
                    grupo: Grupo::B,
                    ruta: format!("~/.config/cosa-{n}"),
                    aspectos: Aspectos::default(),
                })
                .collect(),
            ..AvisoArranque::default()
        });
        let mut dialogo = DialogoAprobacion::de_lectura(con_aviso);
        dialogo.fase = FaseAprobacion::Revisando;
        panel.elegida = Some(Box::new(dialogo));
        let (lineas, disp, buffer) = pintar(80, 24, &Tema::respaldo(), &datos, &panel);
        let todo = lineas.join("\n");
        assert!(
            lineas[22].contains("baja hasta el final (PgDn) 1/"),
            "{todo}"
        );
        // El marco va en rojo (lo que se aprueba lleva el aviso).
        assert_eq!(buffer[(1, 10)].fg, Tema::respaldo().paleta.critico);
        let modal = disp.lista(Lista::Modal).expect("región");
        assert!(modal.inicio + modal.filas < modal.total);
        // Abajo del todo ya no lo dice.
        panel.elegida.as_mut().expect("elegida").desplazamiento = usize::MAX;
        let (lineas, _, _) = pintar(80, 24, &Tema::respaldo(), &datos, &panel);
        assert!(
            !lineas[22].contains("baja hasta el final"),
            "{}",
            lineas[22]
        );
        assert!(lineas[22].contains("PgUp PgDn"), "{}", lineas[22]);
        // Ni arriba, si ya se vio el final una vez.
        let elegida = panel.elegida.as_mut().expect("elegida");
        elegida.desplazamiento = 0;
        elegida.final_visto = true;
        let (lineas, _, _) = pintar(80, 24, &Tema::respaldo(), &datos, &panel);
        assert!(lineas[22].contains("PgUp PgDn 1/"), "{}", lineas[22]);
        // En estrecho, más corto.
        let elegida = panel.elegida.as_mut().expect("elegida");
        elegida.final_visto = false;
        let (lineas, _, _) = pintar(50, 16, &Tema::respaldo(), &datos, &panel);
        assert!(
            lineas[14].contains("PgDn hasta el final 1/"),
            "{}",
            lineas.join("\n")
        );
    }

    #[test]
    fn sin_peticiones_dice_el_modo_y_lo_ultimo() {
        let (mut datos, mut panel) = completo();
        datos
            .filas
            .retain(|fila| fila.bloque() == BloquePanel::Ultimo);
        datos.cabecera.libre = None;
        datos.cabecera.modo = None;
        datos.cabecera.quedan_min = None;
        panel.elegida = None;
        panel.cursor = Default::default();
        let (lineas, _, _) = pintar(80, 24, &Tema::respaldo(), &datos, &panel);
        let todo = lineas.join("\n");
        assert!(lineas[1].contains("sin modo"), "{todo}");
        assert!(
            contiene(&lineas, "sin modo: los agentes no ven este host (m da uno)"),
            "{todo}"
        );
        assert!(contiene(&lineas, "PENDIENTE · nada que aprobar"), "{todo}");
        assert!(contiene(&lineas, "ÚLTIMO"), "{todo}");
        assert!(!contiene(&lineas, "Ctrl+K"), "{todo}");
        assert!(contiene(&lineas, "m modo"), "{todo}");
        assert!(!contiene(&lineas, "t terminar"), "{todo}");
        // Sin nada de nada.
        datos.filas.clear();
        let (lineas, disp, _) = pintar(80, 24, &Tema::respaldo(), &datos, &panel);
        assert!(contiene(&lineas, "sin actividad de agentes en web-01"));
        assert_eq!(disp.lista(Lista::PanelAgentes).map(|v| v.total), Some(0));
    }

    #[test]
    fn la_via_suspendida_sale_en_rojo_con_a_acepta() {
        let (mut datos, mut panel) = completo();
        datos
            .filas
            .retain(|fila| fila.bloque() != BloquePanel::Peticiones);
        datos.cabecera.modo = Some(ModoAgente::ConAprobacion);
        datos.cabecera.libre = Some(libre(EstadoLibre::Suspendida, SudoLibre::PidePermiso));
        panel.elegida = None;
        panel.cursor = Default::default();
        let (lineas, _, _) = pintar(100, 30, &Tema::respaldo(), &datos, &panel);
        let todo = lineas.join("\n");
        assert!(
            contiene(
                &lineas,
                "vía libre suspendida: grupo docker: con vía libre puede ser root (a acepta)"
            ),
            "{todo}"
        );
        assert!(contiene(&lineas, "a aceptar"), "{todo}");
        assert!(lineas[1].contains("con aprobación · 42 min"), "{todo}");
    }

    #[test]
    fn el_sudo_hasta_el_fin_se_olvida_con_s() {
        let (mut datos, mut panel) = completo();
        datos.cabecera.libre = Some(libre(EstadoLibre::Abierta, SudoLibre::Permitido));
        panel.elegida = None;
        panel.cursor.id = Some(ClaveFila::Ultimo(RANGO_AGENTES + 2));
        let (lineas, _, _) = pintar(100, 30, &Tema::respaldo(), &datos, &panel);
        let todo = lineas.join("\n");
        assert!(
            contiene(&lineas, "sudo: hasta que acabe la ventana (s lo olvida)"),
            "{todo}"
        );
        assert!(contiene(&lineas, "s olvidar sudo"), "{todo}");
        assert!(contiene(&lineas, "t terminar"), "{todo}");
    }

    #[test]
    fn ninguna_medida_rompe_el_pintado() {
        let (datos, panel) = completo();
        for cols in [1u16, 2, 5, 10, 20, 39, 40, 59, 60, 61, 79, 80, 120, 300] {
            for filas in [1u16, 2, 3, 5, 8, 12, 24, 60] {
                for tema in [Tema::respaldo(), tema_ascii()] {
                    let (lineas, _, _) = pintar(cols, filas, &tema, &datos, &panel);
                    assert_eq!(lineas.len(), usize::from(filas));
                }
            }
        }
    }

    #[test]
    fn la_elegida_tiene_prioridad_en_el_reparto_del_alto() {
        let pide = Pide {
            cabecera: vec![(0, 1), (1, 1)],
            peticiones: 3,
            fin: 6,
            ultimo: 2,
            elegida: (6, 14),
        };
        // 40×12 (8 filas por dentro, estrecho): las teclas, el título y la
        // elegida entera; la cabecera y las filas, si queda.
        let alto = repartir(
            8,
            true,
            BloquePanel::Peticiones,
            BloquePanel::Peticiones,
            &pide,
        );
        assert_eq!((alto.teclas, alto.elegida), (1, 6));
        assert!(alto.titulo_pendiente);
        assert_eq!(alto.pendiente, 0);
        assert!(alto.cabecera.is_empty());
        assert!(!alto.titulo_fin && !alto.titulo_ultimo);
        // Con sitio: la elegida llega a lo que pide, PENDIENTE a sus filas y
        // FIN a todas al final.
        let alto = repartir(
            40,
            false,
            BloquePanel::Peticiones,
            BloquePanel::Peticiones,
            &pide,
        );
        assert_eq!(alto.elegida, 14);
        assert_eq!(alto.pendiente, 3);
        assert_eq!(alto.cabecera, vec![0, 1]);
        assert!(alto.titulo_fin && alto.titulo_ultimo);
        assert_eq!((alto.fin, alto.ultimo), (6, 2));
        assert!(alto.regla_antes && alto.regla_despues && alto.regla_teclas);
        // Justo: lo imprescindible de la elegida antes que las filas.
        let alto = repartir(
            12,
            false,
            BloquePanel::Peticiones,
            BloquePanel::Peticiones,
            &pide,
        );
        assert_eq!(alto.elegida, 6);
        let usadas = alto.teclas
            + usize::from(alto.regla_teclas)
            + alto.cabecera.len()
            + usize::from(alto.titulo_pendiente)
            + alto.pendiente
            + usize::from(alto.regla_antes)
            + alto.elegida
            + usize::from(alto.regla_despues)
            + usize::from(alto.titulo_fin)
            + alto.fin
            + usize::from(alto.titulo_ultimo)
            + alto.ultimo;
        assert!(usadas <= 12, "{alto:?}");
        // Con el cursor en FIN, FIN se ve aunque falte sitio para lo demás.
        let pide = Pide {
            elegida: (0, 0),
            ..pide
        };
        let alto = repartir(6, false, BloquePanel::Fin, BloquePanel::Fin, &pide);
        assert!(alto.titulo_fin && alto.fin >= 1, "{alto:?}");
    }

    #[test]
    fn el_texto_de_las_teclas_cabe_y_conserva_el_orden() {
        let tema = Tema::respaldo();
        let atajos = [
            ("Ctrl+K", "aprobar", 1),
            ("x", "rechazar", 1),
            ("m", "modo", 3),
            ("t", "terminar", 3),
            ("Esc", "volver", 1),
        ];
        let linea = linea_de_teclas(&atajos, 80, false, &tema);
        assert_eq!(
            linea.to_string(),
            "Ctrl+K aprobar · x rechazar · m modo · t terminar · Esc volver"
        );
        // Sin sitio, se van las de menos prioridad y el orden se queda.
        let linea = linea_de_teclas(&atajos, 40, false, &tema);
        assert_eq!(
            linea.to_string(),
            "Ctrl+K aprobar · x rechazar · Esc volver"
        );
        // En estrecho, solo las teclas si con texto no caben todas.
        let linea = linea_de_teclas(&atajos, 30, true, &tema);
        assert_eq!(linea.to_string(), "^K · x · m · t · Esc");
    }

    /// C-3 de la revisión de cierre de la 18b: el pintado apunta, por resumen
    /// (su modo y su hora de armado), las filas de FIN que llegaron a
    /// pintarse: con sitio, todas; con poco alto, solo las que caben (el panel
    /// no lo dará por visto); en estrecho, con la petición a la vista,
    /// ninguna; y con el cursor en FIN, las de su ventana.
    #[test]
    fn lo_pintado_del_fin_se_apunta_por_resumen_y_solo_lo_que_cabe() {
        let (mut datos, mut panel) = completo();
        for indice in 1..6 {
            datos.filas.insert(
                1 + indice,
                FilaPanel::Fin {
                    modo_id: 7,
                    indice,
                    fila: FilaFin {
                        host: 0,
                        fila: Fila::Accion(format!("reinició servicio-{indice}")),
                    },
                    host: resumen_de_host(true),
                },
            );
        }
        let todas = FinPintado {
            modo_id: 7,
            generado: AHORA,
            filas: (0..6).collect(),
        };
        // Con sitio, las seis.
        let (lineas, disp, _) = pintar(120, 60, &Tema::respaldo(), &datos, &panel);
        assert_eq!(
            disp.fin_pintado,
            vec![todas.clone()],
            "{}",
            lineas.join("\n")
        );
        // A 80×24, con la elegida entera, el FIN sale con menos filas de las
        // que tiene: se apuntan solo las pintadas.
        let (lineas, disp, _) = pintar(80, 24, &Tema::respaldo(), &datos, &panel);
        let todo = lineas.join("\n");
        assert!(contiene(&lineas, "FIN DE LA VÍA LIBRE"), "{todo}");
        let [pintado] = disp.fin_pintado.as_slice() else {
            panic!("un resumen: {:?}\n{todo}", disp.fin_pintado);
        };
        assert!(
            !pintado.filas.is_empty() && pintado.filas.len() < 6,
            "{pintado:?}\n{todo}"
        );
        for indice in 1..6 {
            assert_eq!(
                contiene(&lineas, &format!("servicio-{indice}")),
                pintado.filas.contains(&indice),
                "fila {indice}: {pintado:?}\n{todo}"
            );
        }
        // A 40×12 (estrecho), con la petición a la vista, ninguna.
        let (_, disp, _) = pintar(40, 12, &Tema::respaldo(), &datos, &panel);
        assert!(disp.fin_pintado.is_empty(), "{:?}", disp.fin_pintado);
        // Con el cursor en FIN (sin elegida), en estrecho se ve su bloque.
        panel.elegida = None;
        panel.cursor.id = Some(ClaveFila::Fin {
            modo_id: 7,
            indice: 5,
        });
        let (lineas, disp, _) = pintar(40, 24, &Tema::respaldo(), &datos, &panel);
        let todo = lineas.join("\n");
        let [pintado] = disp.fin_pintado.as_slice() else {
            panic!("un resumen: {:?}\n{todo}", disp.fin_pintado);
        };
        assert!(pintado.filas.contains(&5), "{pintado:?}\n{todo}");
    }
}
