//! Pintado de los diálogos de aprobación de las peticiones de agente (informe
//! de la Fase 18, §6.4 y §6.5): la orden entera, la escritura con su diff, la
//! acción de servicio y el snippet con su comando resuelto, más la contraseña de
//! sudo, el motivo del rechazo y los estados de espera.
//!
//! Se deriva todo del área en cada pintado (T45):
//!
//! - ancho de 80 o más: cabecera en dos columnas y teclas completas;
//! - por debajo (`ESTRECHO_APROBACION`): cabecera en una línea, teclas cortas y
//!   las líneas menos importantes se pierden antes de quitar sitio a lo que se
//!   aprueba (cada línea lleva su prioridad);
//! - a 40×12 caben la cabecera, unas pocas líneas de la orden o del diff, la
//!   contraseña de sudo si hace falta y las teclas.
//!
//! La orden, el diff y el comando se pintan **virtualizados**: solo las líneas
//! que se ven (un diff puede pasar de un megabyte). Cada línea larga se parte en
//! renglones sin perder nada (`↪` marca la continuación), de modo que lo que se
//! aprueba se ve entero con el desplazamiento. Todo lo que llega del agente o
//! del host se sanea al pintar: los caracteres de control y los de dirección o
//! ancho cero (que pueden disfrazar una orden) se enseñan como un símbolo, nunca
//! se mandan a la terminal.
//!
//! La ventana de desplazamiento se registra como `Lista::Modal` con `filas` = las
//! líneas que se ven al final, de modo que las teclas calculan el máximo como
//! `total - filas` (`App::desplazar_aprobacion`).

use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Clear, Paragraph};
use ratatui::Frame;

use crate::agentes::peticiones::{DetallePeticionAgente, NecesidadSudo};
use crate::app::agentes_aprobacion::{
    DialogoAprobacion, FaseAprobacion, MOTIVO_MAXIMO, PLAZO_RESPUESTA,
};
use crate::app::App;
use crate::tema::Tema;
use crate::ui::centrar;
use crate::ui::dialogos::{envolver, indicador, linea_ascii, medidas, teclas};
use crate::ui::disposicion::{
    self, Disposicion, Lista, Minimo, Tamano, VentanaLista, ANCHO_MAX_DIALOGO,
};

/// Ancho deseado del diálogo (encoge al área).
const ANCHO: u16 = ANCHO_MAX_DIALOGO;
/// Por debajo de este ancho, el modo estrecho (T45).
pub const ESTRECHO_APROBACION: u16 = 80;
/// Filas mínimas de la orden o el diff.
const REGION_MINIMA: usize = 3;
/// Alto desde el que hay márgenes y líneas de separación.
const ALTO_CON_MARGENES: usize = 16;
const ALTO_CON_REGLAS: usize = 14;
/// Columnas del margen izquierdo de la orden y el diff (`↪` marca la
/// continuación de una línea partida).
const CANAL: usize = 2;
/// Tope de caracteres de un dato suelto (agente, ruta, host...) al pintarlo.
const TOPE_DATO: usize = 300;

/// Tamaño mínimo del diálogo de aprobación (T45).
pub fn minimo(_dialogo: &DialogoAprobacion) -> Minimo {
    Minimo {
        tamano: Tamano {
            cols: 40,
            filas: 12,
        },
        exige: "aprobación de agente",
    }
}

pub fn dibujar(
    marco: &mut Frame,
    area: Rect,
    app: &App,
    dialogo: &DialogoAprobacion,
    disp: &mut Disposicion,
) {
    let tema = &app.tema;
    let estrecho = area.width < ESTRECHO_APROBACION;
    let ahora = chrono::Utc::now().timestamp();
    let plano = plano(dialogo, tema, estrecho, ahora);
    pintar(marco, area, tema, plano, disp);
}

// ------------------------------------------------------------------ saneado

/// Un texto que llega del agente o del host, listo para pintar: los caracteres
/// de control salen como su símbolo (`␛`), los de dirección y ancho cero como
/// `�` y el tabulador, como cuatro espacios. En ASCII, sin glifos Unicode.
pub fn sanear_linea(texto: &str, ascii: bool) -> String {
    let mut limpio = String::with_capacity(texto.len());
    for caracter in texto.chars() {
        match caracter {
            '\t' => limpio.push_str("    "),
            c if u32::from(c) < 0x20 => {
                limpio.push(char::from_u32(0x2400 + u32::from(c)).unwrap_or('\u{fffd}'));
            }
            '\u{7f}' => limpio.push('\u{2421}'),
            '\u{80}'..='\u{9f}'
            | '\u{061c}'
            | '\u{180e}'
            | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{2064}'
            | '\u{2066}'..='\u{2069}'
            | '\u{feff}' => limpio.push('\u{fffd}'),
            otro => limpio.push(otro),
        }
    }
    if ascii {
        disposicion::texto_ascii(&limpio)
    } else {
        limpio
    }
}

/// Un dato suelto saneado y acotado a una línea.
fn dato(texto: &str, ascii: bool) -> String {
    let acotado: String = texto.chars().take(TOPE_DATO).collect();
    let mut limpio = sanear_linea(&acotado, ascii);
    if texto.chars().count() > TOPE_DATO {
        limpio.push_str(if ascii { "~" } else { "…" });
    }
    limpio
}

/// Renglones que ocupa una línea (ya saneada) en `ancho` columnas de texto.
fn renglones_de(linea_saneada: &str, ancho: usize) -> usize {
    let largo = linea_saneada.chars().count();
    largo.div_ceil(ancho.max(1)).max(1)
}

/// Parte una línea saneada en trozos de `ancho` caracteres.
fn trocear(linea: &str, ancho: usize) -> Vec<String> {
    let ancho = ancho.max(1);
    let caracteres: Vec<char> = linea.chars().collect();
    if caracteres.is_empty() {
        return vec![String::new()];
    }
    caracteres
        .chunks(ancho)
        .map(|trozo| trozo.iter().collect())
        .collect()
}

// -------------------------------------------------------------------- plano

/// Qué se desplaza.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Clase {
    Orden,
    Diff,
    Comando,
}

/// La orden, el diff o el comando, con lo que hace falta para pintarlo.
struct Region<'a> {
    etiqueta: Option<Line<'static>>,
    texto: &'a str,
    clase: Clase,
    total: usize,
    inicio: usize,
}

/// Una línea con su prioridad: cuando no cabe todo, se pierden primero las de
/// número mayor. Las de prioridad 0 nunca se pierden.
type LineaConPrioridad = (u8, Line<'static>);

struct Plano<'a> {
    titulo: String,
    peligro: bool,
    cabecera: Vec<LineaConPrioridad>,
    region: Option<Region<'a>>,
    pie: Vec<LineaConPrioridad>,
}

fn tenue(texto: impl Into<String>, tema: &Tema) -> Line<'static> {
    Line::from(Span::styled(
        texto.into(),
        Style::default().fg(tema.paleta.inactivo),
    ))
}

fn normal(texto: impl Into<String>, tema: &Tema) -> Line<'static> {
    Line::from(Span::styled(
        texto.into(),
        Style::default().fg(tema.paleta.texto),
    ))
}

fn en_acento(texto: impl Into<String>, tema: &Tema) -> Line<'static> {
    Line::from(Span::styled(
        texto.into(),
        Style::default()
            .fg(tema.paleta.acento)
            .add_modifier(Modifier::BOLD),
    ))
}

fn en_critico(texto: impl Into<String>, tema: &Tema) -> Line<'static> {
    Line::from(Span::styled(
        texto.into(),
        Style::default()
            .fg(tema.paleta.critico)
            .add_modifier(Modifier::BOLD),
    ))
}

fn en_correcto(texto: impl Into<String>, tema: &Tema) -> Line<'static> {
    Line::from(Span::styled(
        texto.into(),
        Style::default().fg(tema.paleta.correcto),
    ))
}

/// `etiqueta valor` con la etiqueta tenue y el valor normal.
fn par(etiqueta: &str, valor: &str, tema: &Tema) -> Vec<Span<'static>> {
    vec![
        Span::styled(
            format!("{etiqueta:<8}"),
            Style::default().fg(tema.paleta.inactivo),
        ),
        Span::styled(valor.to_string(), Style::default().fg(tema.paleta.texto)),
    ]
}

/// Dos pares en dos columnas (`Host   web-01      Nivel  shell`).
fn dos_columnas(
    (etiqueta_a, valor_a): (&str, &str),
    (etiqueta_b, valor_b): (&str, &str),
    columna: usize,
    tema: &Tema,
) -> Line<'static> {
    let mut spans = par(etiqueta_a, valor_a, tema);
    let largo: usize = 8 + valor_a.chars().count();
    if largo < columna {
        spans.push(Span::raw(" ".repeat(columna - largo)));
    } else {
        spans.push(Span::raw("   "));
    }
    spans.extend(par(etiqueta_b, valor_b, tema));
    Line::from(spans)
}

/// «hace 40 s» / «hace 3 min», sin segundos pasado el primer minuto.
fn hace(segundos: i64) -> String {
    match segundos {
        s if s < 60 => "hace menos de 1 min".to_string(),
        s if s < 3600 => format!("hace {} min", s / 60),
        s => format!("hace {} h", s / 3600),
    }
}

/// «caduca en 9 min» / «caducada».
fn caduca(segundos: i64) -> String {
    match segundos {
        s if s <= 0 => "caducada".to_string(),
        s if s < 60 => "caduca en menos de 1 min".to_string(),
        s => format!("caduca en {} min", s / 60),
    }
}

/// Bytes en la unidad que toque, con coma decimal (`1,2 KiB`).
fn tamano(bytes: u64) -> String {
    const KIB: u64 = 1024;
    const MIB: u64 = 1024 * 1024;
    let con_coma = |valor: f64| format!("{valor:.1}").replace('.', ",");
    if bytes < KIB {
        format!("{bytes} B")
    } else if bytes < MIB {
        format!("{} KiB", con_coma(bytes as f64 / KIB as f64))
    } else {
        format!("{} MiB", con_coma(bytes as f64 / MIB as f64))
    }
}

/// `4f9c…e21a` de un SHA-256 largo.
fn abreviar_suma(suma: &str, ascii: bool) -> String {
    let suma = dato(suma, ascii);
    let caracteres: Vec<char> = suma.chars().collect();
    if caracteres.len() <= 12 {
        return suma;
    }
    let inicio: String = caracteres[..4].iter().collect();
    let fin: String = caracteres[caracteres.len() - 4..].iter().collect();
    format!("{inicio}{}{fin}", if ascii { "~" } else { "…" })
}

/// Los datos de un detalle que se enseñan en cada forma de diálogo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Forma {
    Orden,
    Escritura,
    Snippet,
    Servicio,
    Otra,
}

fn forma_de(detalle: &DetallePeticionAgente) -> Forma {
    if detalle.orden.is_some() {
        Forma::Orden
    } else if detalle.ruta.is_some() || detalle.diff.is_some() {
        Forma::Escritura
    } else if detalle.snippet.is_some() || detalle.comando.is_some() {
        Forma::Snippet
    } else if detalle.objetivo.is_some() || detalle.accion.is_some() {
        Forma::Servicio
    } else {
        Forma::Otra
    }
}

fn texto_de_sudo(necesidad: NecesidadSudo) -> &'static str {
    match necesidad {
        NecesidadSudo::No => "no",
        NecesidadSudo::SinClave => "sí · sudo -n vale",
        NecesidadSudo::ConClave => "sí · pide contraseña",
    }
}

/// La cabecera de cada forma de diálogo.
fn cabecera_de(
    detalle: &DetallePeticionAgente,
    forma: Forma,
    estrecho: bool,
    tema: &Tema,
) -> Vec<LineaConPrioridad> {
    let ascii = tema.ascii;
    let host = dato(&detalle.host, ascii);
    let nivel = dato(&detalle.nivel, ascii);
    let sudo = texto_de_sudo(detalle.sudo);
    let punto = tema.glifos.punto_medio;
    let mut lineas: Vec<LineaConPrioridad> = Vec::new();
    match forma {
        Forma::Orden => {
            let plazo = detalle
                .plazo_seg
                .map_or_else(|| "—".to_string(), |segundos| format!("{segundos} s"));
            let plazo = if ascii {
                plazo.replace('—', "-")
            } else {
                plazo
            };
            if estrecho {
                lineas.push((
                    0,
                    normal(
                        format!(
                            "{host} {punto} {nivel} {punto} sudo {} {punto} {plazo}",
                            if detalle.sudo == NecesidadSudo::No {
                                "no"
                            } else {
                                "sí"
                            }
                        ),
                        tema,
                    ),
                ));
            } else {
                lineas.push((
                    0,
                    dos_columnas(("Host", &host), ("Nivel", &nivel), 36, tema),
                ));
                lineas.push((0, dos_columnas(("sudo", sudo), ("Plazo", &plazo), 36, tema)));
            }
        }
        Forma::Escritura => {
            let ruta = detalle.ruta.as_deref().map(|ruta| dato(ruta, ascii));
            lineas.push((
                0,
                Line::from(vec![
                    Span::styled(format!("{host}:"), Style::default().fg(tema.paleta.acento)),
                    Span::styled(
                        ruta.unwrap_or_default(),
                        Style::default()
                            .fg(tema.paleta.texto)
                            .add_modifier(Modifier::BOLD),
                    ),
                ]),
            ));
            if let Some(cabecera) = &detalle.cabecera {
                lineas.push((1, normal(dato(cabecera, ascii), tema)));
            }
            let antes = detalle
                .bytes_antes
                .map_or_else(|| "nuevo".to_string(), tamano);
            let despues = detalle.bytes_despues.map_or_else(String::new, tamano);
            let flecha = if ascii { "->" } else { "→" };
            lineas.push((
                1,
                normal(
                    if estrecho {
                        format!("{antes} {flecha} {despues} {punto} {nivel}")
                    } else {
                        format!("{antes} {flecha} {despues} {punto} nivel {nivel}")
                    },
                    tema,
                ),
            ));
            if let Some(suma) = &detalle.sha256_actual {
                lineas.push((
                    3,
                    tenue(
                        format!("SHA-256 actual {}", abreviar_suma(suma, ascii)),
                        tema,
                    ),
                ));
            }
        }
        Forma::Snippet | Forma::Servicio | Forma::Otra => {
            if estrecho {
                lineas.push((0, normal(format!("{host} {punto} {nivel}"), tema)));
            } else {
                lineas.push((
                    0,
                    dos_columnas(("Host", &host), ("Nivel", &nivel), 36, tema),
                ));
            }
            match forma {
                Forma::Snippet => {
                    if let Some(nombre) = &detalle.snippet {
                        lineas.push((0, Line::from(par("Snippet", &dato(nombre, ascii), tema))));
                    }
                }
                Forma::Servicio => {
                    if let Some(accion) = &detalle.accion {
                        lineas.push((0, Line::from(par("Acción", &dato(accion, ascii), tema))));
                    }
                    if let Some(objetivo) = &detalle.objetivo {
                        lineas.push((0, Line::from(par("Sobre", &dato(objetivo, ascii), tema))));
                    }
                }
                _ => lineas.push((1, tenue("(sin más detalle)", tema))),
            }
        }
    }
    lineas
}

/// La orden, el diff o el comando, con su etiqueta.
fn region_de<'a>(
    dialogo: &'a DialogoAprobacion,
    detalle: &'a DetallePeticionAgente,
    forma: Forma,
    tema: &Tema,
) -> Option<Region<'a>> {
    let (texto, clase, etiqueta) = match forma {
        Forma::Orden => (detalle.orden.as_deref()?, Clase::Orden, "Orden:"),
        Forma::Escritura => (
            detalle.diff.as_deref().unwrap_or(""),
            Clase::Diff,
            "Cambios:",
        ),
        Forma::Snippet => (detalle.comando.as_deref()?, Clase::Comando, "Comando:"),
        Forma::Servicio | Forma::Otra => return None,
    };
    Some(Region {
        etiqueta: Some(en_acento(etiqueta, tema)),
        texto,
        clase,
        total: dialogo.lineas,
        inicio: dialogo.desplazamiento,
    })
}

/// `[ ••••┃ ]` de un campo enmascarado.
fn campo_secreto(dialogo: &DialogoAprobacion, activo: bool, tema: &Tema) -> Vec<Span<'static>> {
    let marca = if tema.ascii { '*' } else { '•' };
    let cursor = if tema.ascii { '|' } else { '\u{2503}' };
    let largo = dialogo.sudo.campo.longitud();
    let mut texto = String::new();
    for indice in 0..largo {
        if activo && indice == dialogo.sudo.campo.cursor() {
            texto.push(cursor);
        }
        texto.push(marca);
    }
    if activo && dialogo.sudo.campo.cursor() >= largo {
        texto.push(cursor);
    }
    let guias = Style::default().fg(tema.paleta.acento);
    vec![
        Span::styled("[ ", guias),
        Span::styled(texto, Style::default().fg(tema.paleta.texto)),
        Span::styled(" ]", guias),
    ]
}

/// Las líneas del pie sobre la contraseña de sudo.
fn pie_de_sudo(
    dialogo: &DialogoAprobacion,
    detalle: &DetallePeticionAgente,
    estrecho: bool,
    tema: &Tema,
) -> Vec<LineaConPrioridad> {
    let sudo = &dialogo.sudo;
    let mut lineas: Vec<LineaConPrioridad> = Vec::new();
    let marca = if tema.ascii { "+" } else { "✓" };
    match detalle.sudo {
        NecesidadSudo::No => {}
        NecesidadSudo::SinClave => {
            lineas.push((
                2,
                tenue(
                    format!(
                        "sudo -n vale en {}: no hace falta contraseña.",
                        dato(&detalle.host, tema.ascii)
                    ),
                    tema,
                ),
            ));
        }
        NecesidadSudo::ConClave => {
            if sudo.comprobando() {
                lineas.push((0, en_acento("sudo  comprobando la contraseña…", tema)));
            } else if sudo.comprobada() {
                lineas.push((
                    1,
                    en_correcto(format!("sudo  {marca} contraseña comprobada"), tema),
                ));
            } else if sudo.en_memoria {
                lineas.push((
                    1,
                    en_correcto(format!("sudo  {marca} contraseña en memoria"), tema),
                ));
            } else if !sudo.bloqueado {
                let etiqueta = if estrecho {
                    "Clave sudo "
                } else {
                    "Contraseña de sudo  "
                };
                let mut spans = vec![Span::styled(
                    etiqueta,
                    if sudo.foco {
                        Style::default()
                            .fg(tema.paleta.acento)
                            .add_modifier(Modifier::BOLD)
                    } else {
                        Style::default().fg(tema.paleta.inactivo)
                    },
                )];
                spans.extend(campo_secreto(dialogo, sudo.foco, tema));
                if !estrecho {
                    spans.push(Span::styled(
                        "  (no la verá el agente)",
                        Style::default().fg(tema.paleta.inactivo),
                    ));
                }
                lineas.push((0, Line::from(spans)));
            }
            if let Some(error) = &sudo.error {
                lineas.push((0, en_critico(dato(error, tema.ascii), tema)));
            }
        }
    }
    lineas
}

/// «Pedida hace 40 s · caduca en 9 min».
fn linea_de_edad(detalle: &DetallePeticionAgente, ahora: i64, tema: &Tema) -> LineaConPrioridad {
    (
        3,
        tenue(
            format!(
                "Pedida {} {} {}",
                hace(ahora.saturating_sub(detalle.creada_epoca)),
                tema.glifos.punto_medio,
                caduca(detalle.caduca_epoca.saturating_sub(ahora))
            ),
            tema,
        ),
    )
}

fn plano<'a>(dialogo: &'a DialogoAprobacion, tema: &Tema, estrecho: bool, ahora: i64) -> Plano<'a> {
    let ascii = tema.ascii;
    let Some(detalle) = dialogo.detalle.as_deref() else {
        // Esperando el detalle.
        return Plano {
            titulo: "APROBAR · petición de agente".to_string(),
            peligro: false,
            cabecera: vec![(0, tenue("leyendo la petición…", tema))],
            region: None,
            pie: vec![(0, teclas(&[("Esc", "cerrar")], tema))],
        };
    };
    let forma = forma_de(detalle);
    let punto = tema.glifos.punto_medio;
    let verbo = if dialogo.fase == FaseAprobacion::Lectura {
        "DETALLE"
    } else {
        "APROBAR"
    };
    let titulo = format!(
        "{verbo} {punto} {} {punto} {}",
        dato(&detalle.agente, ascii),
        dato(&detalle.herramienta, ascii)
    );
    let mut cabecera = cabecera_de(detalle, forma, estrecho, tema);
    let mut region = region_de(dialogo, detalle, forma, tema);
    let mut pie: Vec<LineaConPrioridad> = Vec::new();
    match dialogo.fase {
        FaseAprobacion::Cargando => {}
        FaseAprobacion::Revisando => {
            pie.extend(pie_de_sudo(dialogo, detalle, estrecho, tema));
            pie.push(linea_de_edad(detalle, ahora, tema));
            let mut pares: Vec<(&str, &str)> = vec![("Ctrl+K", "aprobar")];
            pares.push(if estrecho {
                ("x", "rechazar")
            } else {
                ("x", "rechazar con motivo")
            });
            if region.is_some() {
                pares.push(if estrecho {
                    ("↑↓", "mover")
                } else {
                    ("↑↓ PgUp PgDn", "desplazar")
                });
            }
            if dialogo.sudo.campo_visible() {
                pares.push(if dialogo.sudo.foco {
                    ("↵", "comprobar")
                } else {
                    ("Tab", "contraseña")
                });
            }
            pares.push(if estrecho {
                ("Esc", "luego")
            } else {
                ("Esc", "más tarde")
            });
            pie.push((0, teclas(&pares, tema)));
        }
        FaseAprobacion::Motivo => {
            // Solo la cabecera mínima y el campo del motivo.
            cabecera.retain(|(prioridad, _)| *prioridad == 0);
            region = None;
            let largo = dialogo.motivo.texto.chars().count();
            let mut spans = vec![Span::styled(
                "Motivo ",
                Style::default()
                    .fg(tema.paleta.acento)
                    .add_modifier(Modifier::BOLD),
            )];
            let guias = Style::default().fg(tema.paleta.acento);
            spans.push(Span::styled("[ ", guias));
            spans.push(
                dialogo
                    .motivo
                    .span(true, Style::default().fg(tema.paleta.texto)),
            );
            spans.push(Span::styled(" ]", guias));
            pie.push((
                1,
                normal(
                    "El agente recibe el motivo tal cual (opcional): «usa reload, no restart».",
                    tema,
                ),
            ));
            pie.push((0, Line::from(spans)));
            pie.push((2, tenue(format!("{largo}/{MOTIVO_MAXIMO}"), tema)));
            pie.push((
                0,
                teclas(
                    if estrecho {
                        &[("↵", "rechazar"), ("Esc", "volver")]
                    } else {
                        &[("↵", "rechazar"), ("Esc", "volver sin rechazar")]
                    },
                    tema,
                ),
            ));
        }
        FaseAprobacion::PideSudo => {
            region = None;
            cabecera.retain(|(prioridad, _)| *prioridad <= 1);
            pie.push((
                1,
                normal(
                    format!(
                        "Esta petición delibera (MAGI) y antes hace falta la contraseña de sudo de {}.",
                        dato(&detalle.host, ascii)
                    ),
                    tema,
                ),
            ));
            pie.extend(pie_de_sudo(dialogo, detalle, estrecho, tema));
            pie.push(linea_de_edad(detalle, ahora, tema));
            pie.push((
                0,
                teclas(
                    if estrecho {
                        &[("↵", "comprobar"), ("Esc", "luego")]
                    } else {
                        &[("↵", "comprobar y deliberar"), ("Esc", "más tarde")]
                    },
                    tema,
                ),
            ));
        }
        FaseAprobacion::Aprobando | FaseAprobacion::Rechazando => {
            let texto = if dialogo.fase == FaseAprobacion::Aprobando {
                "aprobando… esperando al servidor"
            } else {
                "rechazando… esperando al servidor"
            };
            pie.push((0, en_acento(texto, tema)));
            let mut pares: Vec<(&str, &str)> = Vec::new();
            if region.is_some() {
                pares.push(("↑↓", "mover"));
            }
            if dialogo.espera_vencida() {
                pares.push(("Esc", "cerrar"));
            } else {
                // No se puede soltar una resolución que ya salió.
                pie.push((
                    2,
                    tenue(
                        format!(
                            "Si no contesta en {} s, Esc cierra.",
                            PLAZO_RESPUESTA.as_secs()
                        ),
                        tema,
                    ),
                ));
            }
            if !pares.is_empty() {
                pie.push((0, teclas(&pares, tema)));
            }
        }
        FaseAprobacion::Lectura => {
            pie.push((
                0,
                teclas(
                    if estrecho {
                        &[("↑↓", "mover"), ("Esc", "volver")]
                    } else {
                        &[
                            ("↑↓ PgUp PgDn", "desplazar"),
                            ("Esc", "volver a la deliberación"),
                        ]
                    },
                    tema,
                ),
            ));
        }
    }
    Plano {
        titulo,
        peligro: false,
        cabecera,
        region,
        pie,
    }
}

// ------------------------------------------------------------------ pintado

/// La línea de la región en su estilo (el diff, en colores).
fn estilo_de(linea: &str, clase: Clase, tema: &Tema) -> Style {
    let color = match clase {
        Clase::Orden | Clase::Comando => tema.paleta.texto,
        Clase::Diff => {
            if linea.starts_with("+++") || linea.starts_with("---") {
                tema.paleta.inactivo
            } else if linea.starts_with("@@") {
                tema.paleta.acento
            } else if linea.starts_with('+') {
                tema.paleta.correcto
            } else if linea.starts_with('-') {
                tema.paleta.critico
            } else {
                tema.paleta.texto
            }
        }
    };
    Style::default().fg(color)
}

/// El inicio más alto al que se puede bajar: el que deja a la vista hasta la
/// última línea, contando los renglones de las líneas partidas.
fn inicio_maximo(texto: &str, total: usize, filas: usize, ancho: usize, ascii: bool) -> usize {
    let mut acumulado = 0;
    let mut visibles = 0;
    for linea in texto.lines().rev() {
        let renglones = renglones_de(&sanear_linea(linea, ascii), ancho);
        if acumulado + renglones > filas {
            break;
        }
        acumulado += renglones;
        visibles += 1;
    }
    total.saturating_sub(visibles.max(1))
}

/// Renglones que pide el texto desde su primera línea, sin pasar de `tope` (para
/// dimensionar el diálogo: solo mira las líneas que hagan falta).
fn filas_previstas(texto: &str, ancho: usize, tope: usize, ascii: bool) -> usize {
    let mut filas = 0;
    for linea in texto.lines() {
        filas += renglones_de(&sanear_linea(linea, ascii), ancho);
        if filas >= tope {
            return tope;
        }
    }
    filas
}

/// Pinta las líneas visibles desde `inicio`: renglones hasta llenar `filas`.
fn renglones_visibles(
    texto: &str,
    clase: Clase,
    inicio: usize,
    filas: usize,
    ancho: usize,
    tema: &Tema,
) -> Vec<Line<'static>> {
    let ascii = tema.ascii;
    let hueco = ancho.saturating_sub(CANAL).max(1);
    let marca = if ascii { ">" } else { "↪" };
    let mut renglones: Vec<Line<'static>> = Vec::with_capacity(filas);
    for linea in texto.lines().skip(inicio) {
        if renglones.len() >= filas {
            break;
        }
        let estilo = estilo_de(linea, clase, tema);
        let saneada = sanear_linea(linea, ascii);
        for (indice, trozo) in trocear(&saneada, hueco).into_iter().enumerate() {
            if renglones.len() >= filas {
                break;
            }
            let canal = if indice == 0 {
                Span::raw("  ")
            } else {
                Span::styled(
                    format!("{marca} "),
                    Style::default().fg(tema.paleta.inactivo),
                )
            };
            renglones.push(Line::from(vec![canal, Span::styled(trozo, estilo)]));
        }
    }
    renglones
}

/// Parte las líneas con prioridad en renglones del ancho del texto.
fn envueltas(
    lineas: Vec<LineaConPrioridad>,
    ancho: usize,
    ascii: bool,
) -> Vec<(u8, Vec<Line<'static>>)> {
    lineas
        .into_iter()
        .map(|(prioridad, linea)| {
            let linea = if ascii { linea_ascii(linea) } else { linea };
            (prioridad, envolver(&linea, ancho, 0))
        })
        .collect()
}

fn renglones_totales(lineas: &[(u8, Vec<Line<'static>>)]) -> usize {
    lineas.iter().map(|(_, renglones)| renglones.len()).sum()
}

/// Quita la línea menos importante (la de número mayor; a igualdad, la última
/// del pie y luego de la cabecera). Devuelve si quitó alguna.
fn quitar_la_menos_importante(
    cabecera: &mut Vec<(u8, Vec<Line<'static>>)>,
    pie: &mut Vec<(u8, Vec<Line<'static>>)>,
) -> bool {
    let mayor = |lineas: &[(u8, Vec<Line<'static>>)]| {
        lineas
            .iter()
            .enumerate()
            .filter(|(_, (prioridad, _))| *prioridad > 0)
            .max_by_key(|(indice, (prioridad, _))| (*prioridad, *indice))
            .map(|(indice, (prioridad, _))| (*prioridad, indice))
    };
    match (mayor(cabecera), mayor(pie)) {
        (None, None) => false,
        (Some((_, indice)), None) => {
            cabecera.remove(indice);
            true
        }
        (None, Some((_, indice))) => {
            pie.remove(indice);
            true
        }
        (Some((en_cabecera, indice_c)), Some((en_pie, indice_p))) => {
            if en_pie >= en_cabecera {
                pie.remove(indice_p);
            } else {
                cabecera.remove(indice_c);
            }
            true
        }
    }
}

fn regla(ancho: usize, tema: &Tema) -> Line<'static> {
    Line::from(Span::styled(
        tema.glifos.linea.repeat(ancho),
        Style::default().fg(tema.paleta.inactivo),
    ))
}

fn pintar(marco: &mut Frame, area: Rect, tema: &Tema, plano: Plano<'_>, disp: &mut Disposicion) {
    let ascii = tema.ascii;
    let (margen, ancho_texto) = medidas(area, ANCHO);
    let mut cabecera = envueltas(plano.cabecera, ancho_texto, ascii);
    let mut pie = envueltas(plano.pie, ancho_texto, ascii);
    let region = plano.region;
    let interior_maximo = usize::from(area.height.saturating_sub(4)).max(1);
    let margen_vertical = usize::from(interior_maximo >= ALTO_CON_MARGENES);
    let con_reglas = region.is_some() && interior_maximo >= ALTO_CON_REGLAS;
    let reglas = if con_reglas { 2 } else { 0 };
    let etiqueta = usize::from(region.as_ref().is_some_and(|r| r.etiqueta.is_some()));
    let usable_maximo = interior_maximo.saturating_sub(2 * margen_vertical);
    // Se pierde lo menos importante hasta que quepa la región mínima.
    let region_minima = if region.is_some() { REGION_MINIMA } else { 0 };
    let mut con_etiqueta = etiqueta;
    loop {
        let fijas = renglones_totales(&cabecera) + renglones_totales(&pie) + con_etiqueta + reglas;
        if fijas + region_minima <= usable_maximo {
            break;
        }
        if quitar_la_menos_importante(&mut cabecera, &mut pie) {
            continue;
        }
        if con_etiqueta > 0 {
            con_etiqueta = 0;
            continue;
        }
        break;
    }
    let fijas = renglones_totales(&cabecera) + renglones_totales(&pie) + con_etiqueta + reglas;
    // Alto deseado: lo fijo más lo que pida el texto (hasta el área).
    let region_deseada = region.as_ref().map_or(0, |r| {
        filas_previstas(
            r.texto,
            ancho_texto.saturating_sub(CANAL),
            usable_maximo,
            ascii,
        )
        .max(REGION_MINIMA)
    });
    let deseado = 2 + 2 * margen_vertical + fijas + region_deseada;
    let recta = centrar(area, ANCHO, u16::try_from(deseado).unwrap_or(u16::MAX));
    let alto_interior = usize::from(recta.height.saturating_sub(2));
    let usable = alto_interior.saturating_sub(2 * margen_vertical);
    let filas_region = usable.saturating_sub(fijas);

    let color = if plano.peligro {
        tema.paleta.critico
    } else {
        tema.paleta.acento
    };
    let titulo = disposicion::recortar(
        &disposicion::adaptar(&plano.titulo, ascii),
        usize::from(recta.width.saturating_sub(4)),
        ascii,
    );
    let mut bloque = Block::default()
        .borders(Borders::ALL)
        .border_set(tema.bordes())
        .border_style(Style::default().fg(color))
        .title(Span::styled(
            format!(" {titulo} "),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ));

    // La región: su ventana de desplazamiento y lo que se ve.
    let mut renglones_region: Vec<Line<'static>> = Vec::new();
    if let Some(region) = &region {
        if filas_region > 0 {
            let maximo = inicio_maximo(
                region.texto,
                region.total,
                filas_region,
                ancho_texto.saturating_sub(CANAL),
                ascii,
            );
            let inicio = region.inicio.min(maximo);
            let visibles_al_final = region.total.saturating_sub(maximo).max(1);
            disp.registrar(
                Lista::Modal,
                VentanaLista {
                    inicio,
                    filas: visibles_al_final,
                    total: region.total,
                },
            );
            if region.total == 0 {
                renglones_region.push(tenue("  (sin cambios)", tema));
            } else {
                renglones_region = renglones_visibles(
                    region.texto,
                    region.clase,
                    inicio,
                    filas_region,
                    ancho_texto,
                    tema,
                );
            }
            if maximo > 0 {
                bloque = bloque.title_bottom(
                    Line::from(Span::styled(
                        indicador(inicio, visibles_al_final, region.total, ascii),
                        Style::default().fg(color),
                    ))
                    .right_aligned(),
                );
            }
        }
    }

    let interior = bloque.inner(recta);
    marco.render_widget(Clear, recta);
    marco.render_widget(bloque, recta);
    if ancho_texto == 0 || usable == 0 {
        return;
    }
    let x = interior.x + margen;
    let ancho = ancho_texto as u16;
    let mut y = interior.y + margen_vertical as u16;
    let limite = interior.y + interior.height;
    let poner = |marco: &mut Frame, lineas: Vec<Line<'static>>, y: &mut u16| {
        for linea in lineas {
            if *y >= limite {
                return;
            }
            marco.render_widget(Paragraph::new(vec![linea]), Rect::new(x, *y, ancho, 1));
            *y += 1;
        }
    };
    for (_, renglones) in cabecera {
        poner(marco, renglones, &mut y);
    }
    if region.is_some() && filas_region > 0 {
        if con_reglas {
            poner(marco, vec![regla(ancho_texto, tema)], &mut y);
        }
        if con_etiqueta > 0 {
            if let Some(etiqueta) = region.as_ref().and_then(|r| r.etiqueta.clone()) {
                poner(marco, vec![etiqueta], &mut y);
            }
        }
        // El hueco de la región se reserva entero (el pie queda abajo).
        let desde = y;
        poner(marco, renglones_region, &mut y);
        y = desde + filas_region.min(usize::from(u16::MAX)) as u16;
        if con_reglas {
            poner(marco, vec![regla(ancho_texto, tema)], &mut y);
        }
    }
    for (_, renglones) in pie {
        poner(marco, renglones, &mut y);
    }
}

#[cfg(test)]
mod pruebas {
    use super::*;

    #[test]
    fn lo_que_llega_del_agente_se_sanea_antes_de_pintarlo() {
        let sucio = "ls\u{1b}[31m\r\n\u{202e}gnp.exe\u{7f}\u{85}\tfin";
        let limpio = sanear_linea(sucio, false);
        assert!(!limpio.chars().any(|c| c.is_control()), "{limpio:?}");
        assert!(limpio.contains('␛'), "el escape se ve: {limpio:?}");
        assert!(limpio.contains('␍'));
        assert!(!limpio.contains('\u{202e}'), "la dirección se retira");
        assert!(limpio.contains("    fin"), "el tabulador pasa a espacios");
        // En ASCII no queda nada fuera de ASCII.
        assert!(sanear_linea(sucio, true).is_ascii());
    }

    #[test]
    fn los_renglones_cuentan_lo_que_se_pinta() {
        assert_eq!(renglones_de("", 10), 1);
        assert_eq!(renglones_de("1234567890", 10), 1);
        assert_eq!(renglones_de("12345678901", 10), 2);
        assert_eq!(trocear("abcdefg", 3), vec!["abc", "def", "g"]);
        assert_eq!(trocear("", 3), vec![String::new()]);
    }

    #[test]
    fn el_inicio_maximo_deja_a_la_vista_la_ultima_linea() {
        let texto = (0..10)
            .map(|n| format!("linea {n}"))
            .collect::<Vec<_>>()
            .join("\n");
        // Cabe todo: no se baja.
        assert_eq!(inicio_maximo(&texto, 10, 12, 40, false), 0);
        // 4 filas: la última línea se ve con las tres anteriores.
        assert_eq!(inicio_maximo(&texto, 10, 4, 40, false), 6);
        // Con líneas largas (cada una ocupa dos renglones), caben dos.
        let larga = (0..10)
            .map(|n| format!("{n}{}", "x".repeat(15)))
            .collect::<Vec<_>>()
            .join("\n");
        assert_eq!(inicio_maximo(&larga, 10, 4, 10, false), 8);
    }

    #[test]
    fn el_alto_previsto_cuenta_los_renglones_y_no_pasa_del_tope() {
        let texto = format!("corta\n{}\ncorta", "x".repeat(25));
        assert_eq!(filas_previstas(&texto, 10, 100, false), 1 + 3 + 1);
        assert_eq!(filas_previstas(&texto, 10, 3, false), 3);
        assert_eq!(filas_previstas("", 10, 3, false), 0);
        // Un texto enorme no se recorre entero.
        let enorme = "linea\n".repeat(1_000_000);
        assert_eq!(filas_previstas(&enorme, 10, 20, false), 20);
    }

    #[test]
    fn las_medidas_se_enseñan_en_lenguaje_corriente() {
        assert_eq!(tamano(512), "512 B");
        assert_eq!(tamano(1229), "1,2 KiB");
        assert_eq!(tamano(3 * 1024 * 1024), "3,0 MiB");
        assert_eq!(hace(5), "hace menos de 1 min");
        assert_eq!(hace(150), "hace 2 min");
        assert_eq!(caduca(560), "caduca en 9 min");
        assert_eq!(caduca(-3), "caducada");
        assert_eq!(abreviar_suma(&"4f9c".repeat(16), false).chars().count(), 9);
        assert_eq!(abreviar_suma("abc", false), "abc");
    }
}
