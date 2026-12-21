//! Pintado de los diálogos de la vista Agentes (informe de la Fase 18b, §6.4 y
//! §6.6): MODO PARA AGENTES (con PREPARADO, la vía libre preparada), ACEPTAR
//! LA VÍA LIBRE, CONFIGURAR UN AGENTE y LO QUE VIO EL AGENTE. FIN DE LA VÍA
//! LIBRE (§6.5) se pinta en `fin_libre.rs`.
//!
//! PREPARADO va al final del cuerpo de MODO PARA AGENTES: lo que se abre con
//! `Ctrl+K` tiene que haberse pintado hasta su última fila (lo apunta
//! `App::sincronizar_agentes`), y cada host dice su clase con glifo, color y
//! texto (T5: nunca solo con el color).
//!
//! Todos son una `Hoja` de `dialogos.rs`: encogen al área, el pie con las
//! teclas queda fijo abajo y el cuerpo se desplaza (siguiendo el foco en los
//! formularios, con `↑ ↓ PgUp PgDn` en los informativos). Por debajo de
//! `ESTRECHO_DIALOGO_AGENTES` columnas los textos de ayuda se acortan. El ASCII
//! lo degrada la propia `Hoja`.

use ratatui::buffer::CellWidth;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::Frame;

use crate::agentes::clave::EstadoFichero;
use crate::agentes::config_claude::ClienteBloque;
use crate::agentes::modos::frase_del_modo;
use crate::agentes::peticiones::ClasePreparado;
use crate::almacen::agentes::ModoAgente;
use crate::app::agentes::dialogos::{
    texto_de_duracion, CampoConfigurar, CampoModo, DestinoFijo, DialogoAgentes, FilaPreparada,
    FormularioConfigurar, FormularioModo, OpcionDestino, Preparacion, VistaAceptar, VistaSalida,
};
use crate::app::App;
use crate::tema::Tema;
use crate::ui::agentes_aprobacion::sanear_linea;
use crate::ui::componentes::casilla;
use crate::ui::dialogos::{medidas, teclas, Hoja};
use crate::ui::disposicion::{
    self, Disposicion, Minimo, ESTRECHO_DIALOGO_AGENTES, MINIMO_DIALOGO_AGENTES,
};

/// Ancho que pide cada diálogo con sitio.
const ANCHO_MODO: u16 = 74;
const ANCHO_ACEPTAR: u16 = 70;
const ANCHO_CONFIGURAR: u16 = 64;
const ANCHO_SALIDA: u16 = 100;
/// Lo más que se rellena la columna del nombre de un host en PREPARADO: uno
/// más largo va entero y su texto, detrás (la línea se parte, nada se recorta).
const ANCHO_NOMBRE_PREPARADO: usize = 20;
/// Ancho de la columna de rótulos de los formularios.
const ROTULO: usize = 10;
/// Destinos visibles a la vez en MODO PARA AGENTES.
const DESTINOS_VISIBLES: usize = 5;
/// Ancho mínimo de la columna del nombre de un destino en la lista (con sitio y
/// en estrecho). La columna crece hasta lo que sobre del área para que los
/// nombres largos se lean enteros; lo que aun así no cabe se recorta sin que
/// dos destinos distintos queden iguales, y la línea fija bajo la lista dice
/// siempre el nombre completo del destino resaltado.
const ANCHO_NOMBRE_DESTINO: usize = 16;
const ANCHO_NOMBRE_DESTINO_ESTRECHO: usize = 12;

/// Mínimo del diálogo abierto.
#[must_use]
pub fn minimo(dialogo: &DialogoAgentes) -> Minimo {
    Minimo {
        tamano: MINIMO_DIALOGO_AGENTES,
        exige: match dialogo {
            DialogoAgentes::Modo(_) => "modo para agentes",
            DialogoAgentes::Aceptar(_) => "aceptar la vía libre",
            DialogoAgentes::Configurar(_) => "configurar un agente",
            DialogoAgentes::Salida(_) => "lo que vio el agente",
            DialogoAgentes::Fin(_) => "fin de la vía libre",
        },
    }
}

/// Pinta el diálogo abierto.
pub fn dibujar_dialogo(
    marco: &mut Frame,
    area: Rect,
    app: &App,
    dialogo: &DialogoAgentes,
    disp: &mut Disposicion,
) {
    let tema = &app.tema;
    let estrecho = area.width < ESTRECHO_DIALOGO_AGENTES;
    let (ancho, hoja) = match dialogo {
        DialogoAgentes::Modo(formulario) => {
            let (_, ancho_texto) = medidas(area, ANCHO_MODO);
            let prefijo = disposicion::prefijo_corto(&app.config.prefijo_escape);
            (
                ANCHO_MODO,
                hoja_modo(formulario, estrecho, ancho_texto, &prefijo, tema),
            )
        }
        DialogoAgentes::Aceptar(vista) => (ANCHO_ACEPTAR, hoja_aceptar(vista, estrecho, tema)),
        DialogoAgentes::Configurar(formulario) => (
            ANCHO_CONFIGURAR,
            hoja_configurar(formulario, estrecho, tema),
        ),
        DialogoAgentes::Salida(vista) => (ANCHO_SALIDA, hoja_salida(vista, estrecho, tema)),
        DialogoAgentes::Fin(vista) => {
            let (_, ancho_texto) = medidas(area, super::fin_libre::ANCHO_FIN);
            (
                super::fin_libre::ANCHO_FIN,
                super::fin_libre::hoja_fin(vista, estrecho, ancho_texto, tema),
            )
        }
    };
    hoja.ancla(app.desplazamiento_modal)
        .pintar(marco, area, ancho, tema, disp);
}

// ------------------------------------------------------------- utilidades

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

fn rotulo(texto: &str, activo: bool, tema: &Tema) -> Span<'static> {
    Span::styled(
        format!("{texto:<ROTULO$}"),
        Style::default().fg(if activo {
            tema.paleta.acento
        } else {
            tema.paleta.inactivo
        }),
    )
}

fn estilo_activo(activo: bool, tema: &Tema) -> Style {
    let base = Style::default().fg(tema.paleta.texto);
    if activo {
        base.fg(tema.paleta.acento).add_modifier(Modifier::BOLD)
    } else {
        base
    }
}

fn en_error(texto: String, tema: &Tema) -> Line<'static> {
    Line::from(Span::styled(
        format!("{} {texto}", tema.glifos.error),
        Style::default()
            .fg(tema.paleta.critico)
            .add_modifier(Modifier::BOLD),
    ))
}

/// «(•)» o «( )»: un botón de opción. En ASCII, la `Hoja` pasa «•» a «*».
fn opcion(marcada: bool) -> &'static str {
    if marcada {
        "(•)"
    } else {
        "( )"
    }
}

/// `[ texto┃ ]` de un campo de una línea.
fn campo(
    campo: &crate::ui::componentes::CampoTexto,
    activo: bool,
    tema: &Tema,
) -> Vec<Span<'static>> {
    vec![
        Span::styled("[ ", Style::default().fg(tema.paleta.acento)),
        campo.span(activo, estilo_activo(activo, tema)),
        Span::styled(" ]", Style::default().fg(tema.paleta.acento)),
    ]
}

// ------------------------------------------------------ MODO PARA AGENTES

/// MODO PARA AGENTES. Con el destino fijo (`m` en el panel de agentes de la
/// pestaña, §6.2), «Destino  web-01 (este host)» en lugar del buscador y la
/// lista, lo que también lo cubre (se cambia en la vista Agentes) y, si el
/// host tiene modo propio, «x quitar el suyo»; `prefijo` es el prefijo de la
/// Sesión en corto (`^]`), para decir cómo se llega a la vista.
fn hoja_modo(
    formulario: &FormularioModo,
    estrecho: bool,
    ancho_texto: usize,
    prefijo: &str,
    tema: &Tema,
) -> Hoja {
    let activo = |campo: CampoModo| formulario.foco == campo;
    let mut cuerpo: Vec<Line<'static>> = Vec::new();
    let mut linea_con_foco = 0;

    // Modo: los tres, de menos a más. La vía libre elegida, en rojo.
    if activo(CampoModo::Modo) {
        linea_con_foco = cuerpo.len();
    }
    let mut modo = vec![rotulo("Modo", activo(CampoModo::Modo), tema)];
    for (indice, posible) in [
        ModoAgente::Mirar,
        ModoAgente::ConAprobacion,
        ModoAgente::Libre,
    ]
    .into_iter()
    .enumerate()
    {
        if indice > 0 {
            modo.push(Span::raw("   "));
        }
        let elegido = formulario.modo == posible;
        let estilo = if elegido && posible == ModoAgente::Libre {
            Style::default()
                .fg(tema.paleta.critico)
                .add_modifier(Modifier::BOLD)
        } else {
            estilo_activo(activo(CampoModo::Modo) && elegido, tema)
        };
        modo.push(Span::styled(
            format!("{} {}", opcion(elegido), posible.para_persona()),
            estilo,
        ));
    }
    cuerpo.push(Line::from(modo));

    // Destinos: el fijo del panel de la pestaña o el buscador y las opciones.
    // El destino resaltado, para la línea fija con su nombre completo.
    let mut resaltado: Option<&OpcionDestino> = None;
    if let Some(fijo) = &formulario.fijo {
        if activo(CampoModo::Destinos) {
            linea_con_foco = cuerpo.len();
        }
        cuerpo.extend(lineas_del_destino_fijo(fijo, estrecho, prefijo, tema));
    } else {
        let visibles = formulario.visibles();
        let marcados = formulario.marcados().len();
        let mut buscador = vec![rotulo("Destinos", activo(CampoModo::Destinos), tema)];
        let buscando = &formulario.busqueda;
        if buscando.texto.is_empty() {
            // Sin nada escrito, el cuadro dice qué se busca (con el cursor delante
            // si es donde se escribe).
            buscador.push(Span::styled(
                "[ ".to_string(),
                Style::default().fg(tema.paleta.acento),
            ));
            if activo(CampoModo::Destinos) {
                buscador.push(Span::styled(
                    "\u{2503}".to_string(),
                    Style::default()
                        .fg(tema.paleta.acento)
                        .add_modifier(Modifier::BOLD),
                ));
            }
            buscador.push(Span::styled(
                if estrecho {
                    "host, grupo o etiqueta"
                } else {
                    "buscar host, grupo o etiqueta"
                }
                .to_string(),
                Style::default().fg(tema.paleta.inactivo),
            ));
            buscador.push(Span::styled(
                " ]".to_string(),
                Style::default().fg(tema.paleta.acento),
            ));
        } else {
            buscador.extend(campo(buscando, activo(CampoModo::Destinos), tema));
        }
        if marcados > 0 {
            buscador.push(Span::styled(
                format!(
                    "  {marcados} {}",
                    if marcados == 1 { "marcado" } else { "marcados" }
                ),
                Style::default().fg(tema.paleta.correcto),
            ));
        }
        if activo(CampoModo::Destinos) {
            linea_con_foco = cuerpo.len();
        }
        cuerpo.push(Line::from(buscador));

        let sangria = if estrecho { 1 } else { ROTULO - 2 };
        let minimo_nombre = if estrecho {
            ANCHO_NOMBRE_DESTINO_ESTRECHO
        } else {
            ANCHO_NOMBRE_DESTINO
        };
        let mut hay_aviso = false;
        if visibles.is_empty() {
            cuerpo.push(Line::from(vec![
                Span::raw(" ".repeat(sangria + 2)),
                Span::styled(
                    if formulario.opciones.len() <= 1 {
                        "no hay hosts ssh en el inventario".to_string()
                    } else {
                        "ningún host, grupo ni etiqueta coincide".to_string()
                    },
                    Style::default().fg(tema.paleta.inactivo),
                ),
            ]));
        } else {
            let resaltada = formulario.cursor.min(visibles.len() - 1);
            resaltado = visibles
                .get(resaltada)
                .and_then(|indice| formulario.opciones.get(*indice));
            // La columna del nombre y los nombres que caben en ella, de todos los
            // destinos visibles (no solo de los de la ventana): así la columna no
            // cambia de ancho ni dos recortes iguales se reparten distinto al
            // desplazar la lista.
            let opciones_visibles: Vec<&OpcionDestino> = visibles
                .iter()
                .filter_map(|indice| formulario.opciones.get(*indice))
                .collect();
            let (ancho_nombre, nombres) = columna_de_nombres(
                &opciones_visibles,
                ancho_texto,
                sangria,
                minimo_nombre,
                tema.ascii,
            );
            let inicio = disposicion::ventana(0, resaltada, DESTINOS_VISIBLES, visibles.len());
            for (posicion, indice) in visibles
                .iter()
                .enumerate()
                .skip(inicio)
                .take(DESTINOS_VISIBLES)
            {
                let Some(destino) = formulario.opciones.get(*indice) else {
                    continue;
                };
                hay_aviso |= destino.aviso;
                let nombre_en_columna = nombres.get(posicion).cloned().unwrap_or_default();
                let es_la_resaltada = posicion == resaltada && activo(CampoModo::Destinos);
                if es_la_resaltada {
                    linea_con_foco = cuerpo.len();
                }
                let marca = if es_la_resaltada {
                    tema.glifos.seleccion
                } else {
                    " "
                };
                let estilo_nombre = estilo_activo(es_la_resaltada, tema);
                let estilo_detalle = if destino.aviso {
                    Style::default().fg(tema.paleta.acento)
                } else {
                    Style::default().fg(tema.paleta.inactivo)
                };
                cuerpo.push(Line::from(vec![
                    Span::raw(" ".repeat(sangria)),
                    Span::styled(marca.to_string(), estilo_nombre),
                    Span::raw(" "),
                    Span::styled(
                        format!(
                            "{} {}",
                            casilla(destino.marcado),
                            rellenar(&nombre_en_columna, ancho_nombre)
                        ),
                        estilo_nombre,
                    ),
                    Span::raw("  "),
                    Span::styled(destino.detalle.clone(), estilo_detalle),
                ]));
            }
            if visibles.len() > DESTINOS_VISIBLES {
                cuerpo.push(Line::from(vec![
                    Span::raw(" ".repeat(sangria + 2)),
                    Span::styled(
                        format!("{}/{} (↑↓)", resaltada + 1, visibles.len()),
                        Style::default().fg(tema.paleta.inactivo),
                    ),
                ]));
            }
            if hay_aviso {
                cuerpo.push(Line::from(vec![
                    Span::raw(" ".repeat(sangria + 2)),
                    Span::styled(
                        "sin-agentes: el agente no verá ese host.".to_string(),
                        Style::default().fg(tema.paleta.acento),
                    ),
                ]));
            }
        }
    }

    // Duración: la de cada modo.
    if activo(CampoModo::Duracion) {
        linea_con_foco = cuerpo.len();
    }
    let mut duracion = vec![rotulo("Duración", activo(CampoModo::Duracion), tema)];
    let elegida = formulario.indice_duracion();
    for (indice, minutos) in formulario.duraciones_min().iter().enumerate() {
        if indice > 0 {
            duracion.push(Span::raw("  "));
        }
        let es_la_elegida = indice == elegida;
        duracion.push(Span::styled(
            format!("{} {}", opcion(es_la_elegida), texto_de_duracion(*minutos)),
            estilo_activo(activo(CampoModo::Duracion) && es_la_elegida, tema),
        ));
    }
    cuerpo.push(Line::from(duracion));

    // Lo que se aprueba en el modo elegido (§7.2).
    cuerpo.push(Line::from(""));
    let frase = if formulario.modo == ModoAgente::Libre {
        Style::default().fg(tema.paleta.critico)
    } else {
        Style::default().fg(tema.paleta.texto)
    };
    cuerpo.push(Line::from(Span::styled(
        frase_del_modo(formulario.modo).to_string(),
        frase,
    )));
    if formulario.modo == ModoAgente::Libre {
        // PREPARADO, al final del cuerpo: lo que se abre se ve hasta su última
        // fila antes de `Ctrl+K`.
        if let Some(linea) = bloque_preparado(formulario, estrecho, tema, &mut cuerpo) {
            linea_con_foco = linea;
        }
    } else {
        cuerpo.push(tenue(
            "Lo que lea sale hacia el proveedor de su modelo.",
            tema,
        ));
    }

    let mut pie = Vec::new();
    if let Some(error) = &formulario.error {
        pie.push(en_error(error.clone(), tema));
    }
    // El nombre completo del destino resaltado (saneado y partido en renglones
    // por columnas por la `Hoja`): dos destinos con el mismo comienzo no se
    // distinguen en la lista, y lo que se marca da acceso a ese host. En
    // PREPARADO cada host ya va con su nombre entero.
    if let Some(destino) = resaltado.filter(|_| !activo(CampoModo::Preparado)) {
        pie.push(linea_del_destino(destino, estrecho, tema));
    }
    let mut pares: Vec<(&str, &str)> = match (&formulario.modo, &formulario.preparacion) {
        (ModoAgente::Libre, Preparacion::Lista(_)) => vec![
            (
                "Ctrl+K",
                if estrecho {
                    "abrir"
                } else {
                    "abrir la vía libre"
                },
            ),
            ("espacio", "marcar"),
            ("⇥", "campo"),
            (
                "↵",
                if estrecho {
                    "preparar"
                } else {
                    "preparar otra vez"
                },
            ),
            ("esc", "cancelar"),
        ],
        (ModoAgente::Libre, _) => vec![
            ("espacio", "marcar"),
            ("⇥", "campo"),
            ("↵", "preparar"),
            ("esc", "cancelar"),
        ],
        _ => vec![
            ("espacio", "marcar"),
            ("⇥", "campo"),
            ("↵", "dar"),
            ("esc", "cancelar"),
        ],
    };
    let mut titulo = "MODO PARA AGENTES".to_string();
    if let Some(fijo) = &formulario.fijo {
        // Los destinos no se marcan (es ese host): `espacio` solo marca en
        // PREPARADO. Con modo propio, `x` lo quita sin dar otro.
        if !matches!(formulario.preparacion, Preparacion::Lista(_))
            || formulario.modo != ModoAgente::Libre
        {
            pares.retain(|(tecla, _)| *tecla != "espacio");
        }
        if !fijo.propios.is_empty() {
            let antes_de_esc = pares.len().saturating_sub(1);
            pares.insert(
                antes_de_esc,
                ("x", if estrecho { "quitar" } else { "quitar el suyo" }),
            );
        }
        titulo = format!(
            "MODO PARA AGENTES {} {}",
            tema.glifos.punto_medio,
            sanear_linea(&fijo.host, tema.ascii)
        );
    }
    pie.push(teclas(&pares, tema));
    Hoja::nueva(titulo, cuerpo, pie)
        .peligro(formulario.modo == ModoAgente::Libre)
        .foco(linea_con_foco)
}

/// Las líneas del destino fijo (MODO PARA AGENTES abierto con `m` desde el
/// panel de la pestaña): el host, que no se cambia; lo que también lo cubre
/// (un grupo, una etiqueta, «todos» o un modo de varios destinos), que se
/// cambia en la vista Agentes; y, si tiene modo propio, que dar este lo
/// sustituye. Los nombres llegan del inventario y se sanean igual.
fn lineas_del_destino_fijo(
    fijo: &DestinoFijo,
    estrecho: bool,
    prefijo: &str,
    tema: &Tema,
) -> Vec<Line<'static>> {
    let ascii = tema.ascii;
    let sangria = " ".repeat(ROTULO);
    let mut lineas = vec![Line::from(vec![
        rotulo("Destino", false, tema),
        Span::styled(
            sanear_linea(&fijo.host, ascii),
            Style::default()
                .fg(tema.paleta.texto)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            " (este host)".to_string(),
            Style::default().fg(tema.paleta.inactivo),
        ),
    ])];
    if !fijo.tambien.is_empty() {
        let tambien = fijo
            .tambien
            .iter()
            .map(|destino| sanear_linea(destino, ascii))
            .collect::<Vec<_>>()
            .join(", ");
        let donde = if estrecho {
            format!("(en la vista Agentes, {prefijo} a)")
        } else {
            format!("(se cambia en la vista Agentes, {prefijo} a)")
        };
        lineas.push(Line::from(vec![
            Span::raw(sangria.clone()),
            Span::styled(
                format!("también lo cubre: {tambien} "),
                Style::default().fg(tema.paleta.acento),
            ),
            Span::styled(donde, Style::default().fg(tema.paleta.inactivo)),
        ]));
    }
    if !fijo.propios.is_empty() {
        lineas.push(Line::from(vec![
            Span::raw(sangria),
            Span::styled(
                if estrecho {
                    "sustituye al suyo (x lo quita)".to_string()
                } else {
                    "Dar este modo sustituye al que tiene; x lo quita sin dar otro.".to_string()
                },
                Style::default().fg(tema.paleta.inactivo),
            ),
        ]));
    }
    lineas
}

// --------------------------------------------------------------- PREPARADO

/// El glifo de una clase de PREPARADO y su color (T5: la clase la dice
/// también el texto de la fila). En ASCII, `ok`, `!`, `-` y `x`.
fn glifo_de_clase(clase: ClasePreparado, tema: &Tema) -> (&'static str, ratatui::style::Color) {
    match clase {
        ClasePreparado::Verde => (crate::ui::tecla(tema, "✓", "ok"), tema.paleta.correcto),
        ClasePreparado::Amarillo => ("⚠", tema.paleta.acento),
        ClasePreparado::Rojo => ("⚠", tema.paleta.critico),
        ClasePreparado::SinRespuesta => ("·", tema.paleta.inactivo),
        ClasePreparado::Verificaciones => ("✕", tema.paleta.inactivo),
    }
}

/// Añade al cuerpo el bloque PREPARADO de la vía libre (§6.4) y devuelve la
/// línea con el foco si lo tiene: cada host con su casilla (sin ella los que
/// tienen verificaciones previas), su clase y lo que dice, con los rojos sin
/// marcar y, delante, la frase de lo que significa dejarlos así.
fn bloque_preparado(
    formulario: &FormularioModo,
    estrecho: bool,
    tema: &Tema,
    cuerpo: &mut Vec<Line<'static>>,
) -> Option<usize> {
    let activo = formulario.foco == CampoModo::Preparado;
    let punto = tema.glifos.punto_medio;
    let cabecera = |extra: String| {
        Line::from(vec![
            Span::styled(
                "PREPARADO".to_string(),
                Style::default()
                    .fg(if activo {
                        tema.paleta.acento
                    } else {
                        tema.paleta.texto
                    })
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(extra, Style::default().fg(tema.paleta.inactivo)),
        ])
    };
    cuerpo.push(Line::from(""));
    let preparado = match &formulario.preparacion {
        Preparacion::Nada => {
            cuerpo.push(cabecera(String::new()));
            cuerpo.push(tenue(
                if estrecho {
                    "↵ la prepara (sin cambiar nada); Ctrl+K la abre."
                } else {
                    "↵ la prepara en estos hosts sin cambiar nada en ellos; Ctrl+K la abre."
                },
                tema,
            ));
            return None;
        }
        Preparacion::Preparando { hosts, .. } => {
            let linea = cuerpo.len();
            cuerpo.push(cabecera(format!(
                " {punto} preparando {}…",
                if hosts.len() == 1 {
                    "1 host".to_string()
                } else {
                    format!("{} hosts", hosts.len())
                }
            )));
            cuerpo.push(tenue(
                "Mira cada host sin cambiar nada: root, sudo y si se puede bloquear.",
                tema,
            ));
            return activo.then_some(linea);
        }
        Preparacion::Lista(preparado) => preparado,
    };
    let cabecera_linea = cuerpo.len();
    if preparado.filas.is_empty() {
        cuerpo.push(cabecera(String::new()));
        cuerpo.push(tenue(
            "Ningún host ahora: los que entren se preparan en su primera acción.",
            tema,
        ));
        return activo.then_some(cabecera_linea);
    }
    let marcados = preparado.filas.iter().filter(|fila| fila.marcado).count();
    cuerpo.push(cabecera(format!(
        " {punto} {} {punto} {marcados} {}",
        if preparado.filas.len() == 1 {
            "1 host".to_string()
        } else {
            format!("{} hosts", preparado.filas.len())
        },
        if marcados == 1 { "marcado" } else { "marcados" }
    )));
    // Lo que significa dejar un rojo sin marcar, antes de las filas (que van
    // las últimas).
    if preparado
        .filas
        .iter()
        .any(|fila| fila.host.clase == ClasePreparado::Rojo)
    {
        cuerpo.push(Line::from(Span::styled(
            if estrecho {
                "Un rojo sin marcar queda suspendido («con aprobación»).".to_string()
            } else {
                "Un host en rojo sin marcar queda suspendido («con aprobación») hasta que lo \
                 aceptes (a en MODOS)."
                    .to_string()
            },
            Style::default().fg(tema.paleta.critico),
        )));
    }
    let ancho_nombre = preparado
        .filas
        .iter()
        .map(|fila| columnas(&sanear_linea(&fila.host.host, tema.ascii)))
        .max()
        .unwrap_or(0)
        .min(if estrecho {
            ANCHO_NOMBRE_DESTINO_ESTRECHO
        } else {
            ANCHO_NOMBRE_PREPARADO
        });
    let cursor = formulario
        .cursor_preparado
        .min(preparado.filas.len().saturating_sub(1));
    let mut con_foco = None;
    for (indice, fila) in preparado.filas.iter().enumerate() {
        let resaltada = activo && indice == cursor;
        if resaltada {
            con_foco = Some(cuerpo.len());
        }
        cuerpo.push(fila_preparada(fila, resaltada, ancho_nombre, tema));
    }
    con_foco.or_else(|| activo.then_some(cabecera_linea))
}

/// Una fila de PREPARADO: `▸ [x] ✓ web-01   sudo bloqueado (setpriv) · …`.
fn fila_preparada(
    fila: &FilaPreparada,
    resaltada: bool,
    ancho_nombre: usize,
    tema: &Tema,
) -> Line<'static> {
    let (glifo, color) = glifo_de_clase(fila.host.clase, tema);
    let negrita = |estilo: Style| {
        if resaltada {
            estilo.add_modifier(Modifier::BOLD)
        } else {
            estilo
        }
    };
    let casilla_o_hueco = if fila.tiene_casilla() {
        casilla(fila.marcado)
    } else {
        "   "
    };
    let nombre = sanear_linea(&fila.host.host, tema.ascii);
    let color_texto = match fila.host.clase {
        ClasePreparado::Rojo => tema.paleta.critico,
        ClasePreparado::Amarillo => tema.paleta.acento,
        ClasePreparado::Verde => tema.paleta.texto,
        ClasePreparado::SinRespuesta | ClasePreparado::Verificaciones => tema.paleta.inactivo,
    };
    // La marca de la fila resaltada va sola en el primer tramo (dos columnas,
    // acabadas en blanco), como los blancos de las demás: al partir la fila,
    // la `Hoja` sangra lo que sigue lo mismo en todas.
    let marca = if resaltada {
        tema.glifos.seleccion
    } else {
        " "
    };
    let spans = vec![
        Span::styled(
            format!("{marca} "),
            negrita(Style::default().fg(tema.paleta.acento)),
        ),
        Span::styled(
            format!("{casilla_o_hueco} {glifo} "),
            negrita(Style::default().fg(color)),
        ),
        Span::styled(
            rellenar(&nombre, ancho_nombre),
            negrita(Style::default().fg(color)),
        ),
        Span::raw("  "),
        Span::styled(
            sanear_linea(&fila.host.texto, tema.ascii),
            negrita(Style::default().fg(color_texto)),
        ),
    ];
    Line::from(spans)
}

// ---------------------------------------------------- ACEPTAR LA VÍA LIBRE

fn hoja_aceptar(vista: &VistaAceptar, estrecho: bool, tema: &Tema) -> Hoja {
    let ascii = tema.ascii;
    let mut cuerpo: Vec<Line<'static>> = Vec::new();
    let Some(host) = vista.actual() else {
        return Hoja::nueva(
            "ACEPTAR LA VÍA LIBRE",
            vec![tenue("No queda ningún host suspendido.", tema)],
            vec![teclas(&[("esc", "cerrar")], tema)],
        );
    };
    let nombre = sanear_linea(&host.host, ascii);
    let mut linea_host = vec![
        rotulo("Host", false, tema),
        Span::styled(
            nombre.clone(),
            Style::default()
                .fg(tema.paleta.critico)
                .add_modifier(Modifier::BOLD),
        ),
    ];
    if vista.hosts.len() > 1 {
        linea_host.push(Span::styled(
            format!("  {} de {}", vista.elegido + 1, vista.hosts.len()),
            Style::default().fg(tema.paleta.inactivo),
        ));
    }
    cuerpo.push(Line::from(linea_host));
    cuerpo.push(Line::from(vec![
        rotulo("Vía libre", false, tema),
        Span::styled(
            sanear_linea(&vista.destinos, ascii),
            Style::default().fg(tema.paleta.texto),
        ),
    ]));
    cuerpo.push(Line::from(""));
    cuerpo.push(Line::from(Span::styled(
        "Está suspendida («con aprobación») porque:".to_string(),
        Style::default().fg(tema.paleta.acento),
    )));
    if host.avisos.is_empty() {
        cuerpo.push(tenue("(el servidor no dijo por qué)", tema));
    }
    for aviso in &host.avisos {
        cuerpo.push(Line::from(Span::styled(
            format!("⚠ {}", sanear_linea(aviso, ascii)),
            Style::default()
                .fg(tema.paleta.critico)
                .add_modifier(Modifier::BOLD),
        )));
    }
    cuerpo.push(Line::from(""));
    cuerpo.push(normal(
        format!(
            "Si la aceptas, el agente puede hacer en {nombre} todo lo que puede tu usuario sin \
             pedir permiso (salvo sudo, que va por MAGI) hasta que acabe la vía libre."
        ),
        tema,
    ));
    let mut pares: Vec<(&str, &str)> = vec![("Ctrl+K", "aceptar")];
    if vista.hosts.len() > 1 {
        pares.push(("←→", if estrecho { "otro" } else { "otro host" }));
    }
    pares.push(("↑↓", "desplazar"));
    pares.push(("esc", "cerrar"));
    Hoja::nueva("ACEPTAR LA VÍA LIBRE", cuerpo, vec![teclas(&pares, tema)]).peligro(true)
}

// ------------------------------------------------- CONFIGURAR UN AGENTE

/// Lo que se dice del fichero de la clave si no está bien (en rojo): sin él,
/// `magi mcp` no se conecta.
fn aviso_del_fichero(fichero: &EstadoFichero) -> Option<String> {
    match fichero {
        EstadoFichero::Bien => None,
        EstadoFichero::Falta => Some("Falta agentes.clave: R, en la vista, la rehace.".to_string()),
        EstadoFichero::NoSeguro(motivo) => {
            Some(format!("{}: R, en la vista, la rehace.", motivo.texto()))
        }
        EstadoFichero::NoCoincide => {
            Some("agentes.clave no es la clave guardada: R, en la vista, la rehace.".to_string())
        }
    }
}

fn hoja_configurar(formulario: &FormularioConfigurar, estrecho: bool, tema: &Tema) -> Hoja {
    let activo = |campo: CampoConfigurar| formulario.foco == campo;
    let mut cuerpo: Vec<Line<'static>> = Vec::new();
    let mut linea_con_foco = 0;

    // Para: el cliente.
    if activo(CampoConfigurar::Para) {
        linea_con_foco = cuerpo.len();
    }
    let mut para = vec![rotulo("Para", activo(CampoConfigurar::Para), tema)];
    for (indice, (cliente, texto)) in [
        (ClienteBloque::Claude, "Claude Code"),
        (
            ClienteBloque::Generico,
            if estrecho {
                "otro MCP"
            } else {
                "otro cliente MCP"
            },
        ),
    ]
    .into_iter()
    .enumerate()
    {
        if indice > 0 {
            para.push(Span::raw("   "));
        }
        let elegido = formulario.para == cliente;
        para.push(Span::styled(
            format!("{} {texto}", opcion(elegido)),
            estilo_activo(activo(CampoConfigurar::Para) && elegido, tema),
        ));
    }
    cuerpo.push(Line::from(para));

    // Nombre, con el que verá MAGI si no es el mismo.
    if activo(CampoConfigurar::Nombre) {
        linea_con_foco = cuerpo.len();
    }
    let mut nombre = vec![rotulo("Nombre", activo(CampoConfigurar::Nombre), tema)];
    nombre.extend(campo(
        &formulario.nombre,
        activo(CampoConfigurar::Nombre),
        tema,
    ));
    cuerpo.push(Line::from(nombre));
    let efectivo = formulario.nombre_efectivo();
    if efectivo != formulario.nombre.texto {
        cuerpo.push(Line::from(vec![
            Span::raw(" ".repeat(ROTULO)),
            Span::styled(
                format!("se verá como «{efectivo}»"),
                Style::default().fg(tema.paleta.inactivo),
            ),
        ]));
    }

    // La clave, solo por su prefijo.
    cuerpo.push(Line::from(vec![
        rotulo("Clave", false, tema),
        Span::styled(
            format!("{}…", formulario.prefijo),
            Style::default()
                .fg(tema.paleta.texto)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            if estrecho {
                " (la de todos)".to_string()
            } else {
                " (la de todos tus agentes)".to_string()
            },
            Style::default().fg(tema.paleta.inactivo),
        ),
    ]));
    if let Some(aviso) = aviso_del_fichero(&formulario.fichero) {
        cuerpo.push(en_error(aviso, tema));
    }

    cuerpo.push(Line::from(""));
    match formulario.para {
        ClienteBloque::Claude => {
            cuerpo.push(normal(
                "c copia la orden claude mcp add y los ajustes del sandbox.",
                tema,
            ));
            cuerpo.push(tenue(
                "En Linux la clave no va en el bloque: magi mcp la lee de tu carpeta de MAGI, \
                 que el sandbox no deja leer.",
                tema,
            ));
        }
        ClienteBloque::Generico => {
            cuerpo.push(normal(
                "c copia el bloque mcpServers para tu cliente MCP.",
                tema,
            ));
            cuerpo.push(tenue(
                "Aísla al agente: que no pueda leer ~/.ssh ni la carpeta de MAGI.",
                tema,
            ));
        }
    }
    if !estrecho {
        cuerpo.push(tenue(
            "Sin un modo vigente (m), el agente se conecta pero no ve ningún host.",
            tema,
        ));
    }

    let mut pie = Vec::new();
    if let Some(error) = &formulario.error {
        pie.push(en_error(error.clone(), tema));
    }
    // En el nombre, `c` se escribe: allí copia `↵`.
    let copiar = if activo(CampoConfigurar::Nombre) {
        ("↵", "copiar")
    } else {
        ("c", "copiar")
    };
    pie.push(teclas(&[copiar, ("⇥", "campo"), ("esc", "cerrar")], tema));
    Hoja::nueva("CONFIGURAR UN AGENTE", cuerpo, pie).foco(linea_con_foco)
}

// ----------------------------------------- los nombres de los destinos

/// Las columnas que ocupa un texto en el búfer de ratatui.
fn columnas(texto: &str) -> usize {
    Span::raw(texto).width()
}

/// Los símbolos de un texto con las columnas de cada uno (los de ancho 0, que
/// ratatui no pinta, se saltan).
fn simbolos(texto: &str) -> Vec<(String, usize)> {
    Span::raw(texto)
        .styled_graphemes(Style::default())
        .map(|grafema| {
            (
                grafema.symbol.to_string(),
                usize::from(grafema.symbol.cell_width()),
            )
        })
        .filter(|(_, ancho)| *ancho > 0)
        .collect()
}

/// La marca de recorte.
fn marca_de_recorte(ascii: bool) -> &'static str {
    if ascii {
        "~"
    } else {
        "…"
    }
}

/// Los primeros símbolos de `texto` que caben en `ancho` columnas.
fn cabeza(texto: &str, ancho: usize) -> String {
    let mut usado = 0;
    let mut salida = String::new();
    for (simbolo, columnas) in simbolos(texto) {
        if usado + columnas > ancho {
            break;
        }
        usado += columnas;
        salida.push_str(&simbolo);
    }
    salida
}

/// Los últimos símbolos de `texto` que caben en `ancho` columnas.
fn cola(texto: &str, ancho: usize) -> String {
    let mut usado = 0;
    let mut salida: Vec<String> = Vec::new();
    for (simbolo, columnas) in simbolos(texto).into_iter().rev() {
        if usado + columnas > ancho {
            break;
        }
        usado += columnas;
        salida.push(simbolo);
    }
    salida.reverse();
    salida.concat()
}

/// Cómo se recorta un nombre que no cabe en su columna.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Recorte {
    /// `produccion-we…`: lo normal.
    Final,
    /// `produc…eu-01`: conserva el principio y el final.
    Medio,
    /// `…ccion-web-eu-01`: conserva solo el final, donde suelen estar los
    /// números que distinguen a los hermanos.
    Cola,
}

/// El nombre en `ancho` columnas, con `…` (`~` en ASCII) si no cabe.
fn recortar_nombre(nombre: &str, ancho: usize, recorte: Recorte, ascii: bool) -> String {
    if columnas(nombre) <= ancho {
        return nombre.to_string();
    }
    let marca = marca_de_recorte(ascii);
    // Con tan poco sitio solo cabe el principio.
    if ancho < 4 || recorte == Recorte::Final {
        return format!("{}{marca}", cabeza(nombre, ancho.saturating_sub(1)));
    }
    let quedan = ancho - 1;
    match recorte {
        Recorte::Medio => {
            let delante = quedan - quedan / 2;
            let detras = quedan / 2;
            format!("{}{marca}{}", cabeza(nombre, delante), cola(nombre, detras))
        }
        _ => format!("{marca}{}", cola(nombre, quedan)),
    }
}

/// El texto relleno con blancos hasta `ancho` columnas.
fn rellenar(texto: &str, ancho: usize) -> String {
    format!(
        "{texto}{}",
        " ".repeat(ancho.saturating_sub(columnas(texto)))
    )
}

/// El ancho de la columna de nombres y el texto de cada nombre en ella.
///
/// La columna parte del mínimo de siempre y crece hasta lo que sobra del área
/// (descontado lo fijo de la fila y el detalle más largo) sin pasar de lo que
/// pide el nombre más largo. Lo que aun así no cabe se recorta, y si dos
/// destinos distintos quedaran con el mismo texto, esos se recortan por el
/// medio y, si siguen iguales, por el principio, para que se vean distintos.
fn columna_de_nombres(
    opciones: &[&OpcionDestino],
    ancho_texto: usize,
    sangria: usize,
    minimo: usize,
    ascii: bool,
) -> (usize, Vec<String>) {
    let completos: Vec<String> = opciones
        .iter()
        .map(|opcion| sanear_linea(&opcion.nombre, ascii))
        .collect();
    let mayor_nombre = completos
        .iter()
        .map(|nombre| columnas(nombre))
        .max()
        .unwrap_or(0);
    let mayor_detalle = opciones
        .iter()
        .map(|opcion| columnas(&sanear_linea(&opcion.detalle, ascii)))
        .max()
        .unwrap_or(0);
    // Una fila es: sangría, marca, blanco, casilla (3), blanco, la columna,
    // dos blancos y el detalle.
    let sobrante = ancho_texto.saturating_sub(sangria + 8 + mayor_detalle);
    let ancho = mayor_nombre.min(sobrante).max(minimo);
    let mut nombres: Vec<String> = completos
        .iter()
        .map(|nombre| recortar_nombre(nombre, ancho, Recorte::Final, ascii))
        .collect();
    for recorte in [Recorte::Medio, Recorte::Cola] {
        // Los que comparten texto con otro nombre distinto.
        let chocan: Vec<usize> = (0..nombres.len())
            .filter(|&i| {
                (0..nombres.len())
                    .any(|j| j != i && nombres[i] == nombres[j] && completos[i] != completos[j])
            })
            .collect();
        if chocan.is_empty() {
            break;
        }
        for i in chocan {
            nombres[i] = recortar_nombre(&completos[i], ancho, recorte, ascii);
        }
    }
    (ancho, nombres)
}

/// La línea fija bajo la lista: el destino resaltado con su casilla, su nombre
/// completo (saneado) y lo que es (en estrecho, solo la clase: «host», «grupo»
/// o «etiqueta»; el detalle entero ya está en la fila de la lista).
fn linea_del_destino(destino: &OpcionDestino, estrecho: bool, tema: &Tema) -> Line<'static> {
    let detalle = if estrecho {
        destino
            .detalle
            .split(" · ")
            .next()
            .unwrap_or(&destino.detalle)
    } else {
        &destino.detalle
    };
    Line::from(vec![
        Span::styled("Destino  ", Style::default().fg(tema.paleta.inactivo)),
        Span::styled(
            format!(
                "{} {}",
                casilla(destino.marcado),
                sanear_linea(&destino.nombre, tema.ascii)
            ),
            Style::default()
                .fg(tema.paleta.texto)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!("  {}", sanear_linea(detalle, tema.ascii)),
            Style::default().fg(tema.paleta.inactivo),
        ),
    ])
}

// ------------------------------------------------- lo que vio el agente

fn hoja_salida(vista: &VistaSalida, estrecho: bool, tema: &Tema) -> Hoja {
    let mut cuerpo = vec![
        Line::from(Span::styled(
            vista.cabecera.clone(),
            Style::default()
                .fg(tema.paleta.acento)
                .add_modifier(Modifier::BOLD),
        )),
        tenue(vista.objetivo.clone(), tema),
        Line::from(""),
    ];
    match &vista.texto {
        Some(texto) => {
            if texto.is_empty() {
                cuerpo.push(tenue("(sin salida)", tema));
            }
            for linea in texto.lines() {
                cuerpo.push(normal(linea.to_string(), tema));
            }
            let mut notas = Vec::new();
            if vista.truncado {
                notas.push("recortada: se ve el principio y el final".to_string());
            }
            if vista.tapados > 0 {
                notas.push(format!(
                    "{} {} tapado{}",
                    vista.tapados,
                    if vista.tapados == 1 {
                        "secreto"
                    } else {
                        "secretos"
                    },
                    if vista.tapados == 1 { "" } else { "s" }
                ));
            }
            if !notas.is_empty() {
                cuerpo.push(Line::from(""));
                cuerpo.push(tenue(notas.join(" · "), tema));
            }
        }
        None if vista.en_curso => {
            cuerpo.push(tenue(
                "Sigue en curso: la salida estará cuando termine.",
                tema,
            ));
        }
        None => {
            cuerpo.push(tenue("La salida ya no está en memoria.", tema));
            if !estrecho {
                cuerpo.push(tenue(
                    "El servidor guarda lo que vio cada agente una hora (las últimas 200 \
                     peticiones) y nunca lo escribe en disco.",
                    tema,
                ));
            }
        }
    }
    let pie = vec![teclas(
        &if estrecho {
            vec![("↑↓", "desplazar"), ("esc", "cerrar")]
        } else {
            vec![("↑↓ PgUp PgDn", "desplazar"), ("esc", "cerrar")]
        },
        tema,
    )];
    Hoja::nueva("LO QUE VIO EL AGENTE", cuerpo, pie)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::almacen::agentes::DestinoModo;

    fn opcion(id: i64, nombre: &str, detalle: &str) -> OpcionDestino {
        OpcionDestino {
            destino: DestinoModo::Host(id),
            nombre: nombre.to_string(),
            detalle: detalle.to_string(),
            aviso: false,
            marcado: false,
        }
    }

    #[test]
    fn un_nombre_recortado_nunca_pasa_de_su_ancho_y_dice_que_se_recorto() {
        for nombre in [
            "produccion-web-eu-01",
            "漢字漢字漢字漢字漢字漢字",
            "a-b",
            "e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}e\u{301}",
        ] {
            for ancho in 0..24 {
                for recorte in [Recorte::Final, Recorte::Medio, Recorte::Cola] {
                    let recortado = recortar_nombre(nombre, ancho, recorte, false);
                    assert!(
                        columnas(&recortado) <= ancho.max(1),
                        "{nombre:?} a {ancho} ({recorte:?}): {recortado:?}"
                    );
                    if columnas(nombre) <= ancho {
                        assert_eq!(recortado, nombre);
                    } else if ancho > 0 {
                        assert!(
                            recortado.contains('…'),
                            "{nombre:?} a {ancho} ({recorte:?}): {recortado:?}"
                        );
                    }
                }
            }
        }
        // En ASCII la marca es `~`.
        let ascii = recortar_nombre("produccion-web-eu-01", 12, Recorte::Medio, true);
        assert!(ascii.contains('~') && ascii.is_ascii(), "{ascii}");
        assert_eq!(columnas(&ascii), 12);
        // Los tres recortes de un mismo nombre a 12 columnas.
        assert_eq!(
            recortar_nombre("produccion-web-eu-01", 12, Recorte::Final, false),
            "produccion-…"
        );
        assert_eq!(
            recortar_nombre("produccion-web-eu-01", 12, Recorte::Medio, false),
            "produc…eu-01"
        );
        assert_eq!(
            recortar_nombre("produccion-web-eu-01", 12, Recorte::Cola, false),
            "…n-web-eu-01"
        );
    }

    #[test]
    fn la_columna_parte_del_minimo_de_siempre_y_crece_con_el_sitio() {
        let cortas = [opcion(1, "web-01", "host"), opcion(2, "db-01", "host")];
        let cortas: Vec<&OpcionDestino> = cortas.iter().collect();
        // Nombres cortos: el ancho de siempre, sea cual sea el área.
        for ancho_texto in [30, 68, 190] {
            let (ancho, nombres) = columna_de_nombres(&cortas, ancho_texto, 9, 16, false);
            assert_eq!(ancho, 16, "{ancho_texto}");
            assert_eq!(nombres, ["web-01", "db-01"]);
        }
        // Nombres largos: crece hasta el nombre más largo si el área lo permite...
        let largas = [
            opcion(1, "produccion-web-eu-01", "host"),
            opcion(2, "produccion-web-eu-02", "host"),
        ];
        let largas: Vec<&OpcionDestino> = largas.iter().collect();
        let (ancho, nombres) = columna_de_nombres(&largas, 68, 9, 16, false);
        assert_eq!(ancho, 20);
        assert_eq!(nombres, ["produccion-web-eu-01", "produccion-web-eu-02"]);
        // ...y si el área no da, se queda en lo que sobra (40 menos la sangría, lo
        // fijo de la fila y el detalle), sin pasar de ello ni bajar del mínimo.
        let (ancho, _) = columna_de_nombres(&largas, 40, 9, 16, false);
        assert_eq!(ancho, 19);
        let (ancho, _) = columna_de_nombres(&largas, 30, 9, 16, false);
        assert_eq!(ancho, 16);
    }

    #[test]
    fn dos_nombres_distintos_nunca_salen_iguales_en_la_columna() {
        // Cada juego difiere por el final, por el medio o por la cabeza.
        let juegos: &[&[&str]] = &[
            &["produccion-web-eu-01", "produccion-web-eu-02"],
            &["produccion-web-eu-01", "produccion-db--eu-01"],
            &["01-produccion-web-eu", "02-produccion-web-eu"],
            &[
                "produccion-web-eu-01",
                "produccion-web-us-01",
                "produccion-web-eu-02",
            ],
        ];
        for juego in juegos {
            let opciones: Vec<OpcionDestino> = juego
                .iter()
                .enumerate()
                .map(|(i, nombre)| opcion(i as i64, nombre, "host"))
                .collect();
            let referencias: Vec<&OpcionDestino> = opciones.iter().collect();
            for ancho_texto in [30, 34, 46, 68] {
                let (ancho, nombres) = columna_de_nombres(&referencias, ancho_texto, 9, 12, false);
                for (i, a) in nombres.iter().enumerate() {
                    assert!(columnas(a) <= ancho, "{juego:?}: {a:?} pasa de {ancho}");
                    for b in &nombres[i + 1..] {
                        assert_ne!(a, b, "{juego:?} a {ancho_texto}: iguales");
                    }
                }
            }
        }
        // Los iguales de verdad (el mismo nombre dos veces) no se desambiguan.
        let iguales = [opcion(1, "web-01", "host"), opcion(2, "web-01", "grupo")];
        let referencias: Vec<&OpcionDestino> = iguales.iter().collect();
        let (_, nombres) = columna_de_nombres(&referencias, 68, 9, 16, false);
        assert_eq!(nombres, ["web-01", "web-01"]);
    }

    #[test]
    fn el_nombre_se_sanea_antes_de_pintarlo() {
        let sucia = [opcion(1, "web\u{1b}[2J-01\u{202e}", "host")];
        let referencias: Vec<&OpcionDestino> = sucia.iter().collect();
        let (_, nombres) = columna_de_nombres(&referencias, 68, 9, 16, false);
        assert!(
            !nombres[0]
                .chars()
                .any(|c| c.is_control() || c == '\u{202e}'),
            "{:?}",
            nombres[0]
        );
        let linea = linea_del_destino(&sucia[0], false, &Tema::respaldo());
        let texto: String = linea.spans.iter().map(|s| s.content.as_ref()).collect();
        assert!(
            !texto.chars().any(|c| c.is_control() || c == '\u{202e}'),
            "{texto:?}"
        );
        assert!(texto.contains("[ ] web"), "{texto}");
    }

    // --------------------------------------- MODO PARA AGENTES, destino fijo

    use crate::agentes::peticiones::HostPreparado;
    use crate::app::agentes::dialogos::{FilaPreparada, Preparado};
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    fn fijo(propios: Vec<i64>, tambien: &[&str]) -> DestinoFijo {
        DestinoFijo {
            host_id: 1,
            host: "web-01".to_string(),
            propios,
            tambien: tambien.iter().map(|texto| (*texto).to_string()).collect(),
        }
    }

    fn formulario_fijo(fijo: DestinoFijo) -> FormularioModo {
        let mut formulario = FormularioModo::nuevo(&[], &[], &[], 8, 60);
        formulario.fijo = Some(fijo);
        formulario.foco = CampoModo::Modo;
        formulario
    }

    /// Pinta la hoja de MODO PARA AGENTES y devuelve sus filas como texto.
    fn pintar_modo(formulario: &FormularioModo, cols: u16, filas: u16, tema: &Tema) -> String {
        let mut terminal = Terminal::new(TestBackend::new(cols, filas)).expect("terminal");
        let area = Rect::new(0, 0, cols, filas);
        let estrecho = cols < ESTRECHO_DIALOGO_AGENTES;
        let (_, ancho_texto) = medidas(area, ANCHO_MODO);
        let mut disp = Disposicion::default();
        terminal
            .draw(|marco| {
                hoja_modo(formulario, estrecho, ancho_texto, "^]", tema)
                    .pintar(marco, area, ANCHO_MODO, tema, &mut disp);
            })
            .expect("pintado");
        let buffer = terminal.backend().buffer().clone();
        (0..filas)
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
            .collect::<Vec<_>>()
            .join("\n")
    }

    #[test]
    fn con_el_destino_fijo_no_hay_buscador_y_dice_lo_que_tambien_lo_cubre() {
        let formulario = formulario_fijo(fijo(vec![7], &["grupo produccion", "etiqueta web"]));
        let texto = pintar_modo(&formulario, 100, 30, &Tema::respaldo());
        assert!(texto.contains("MODO PARA AGENTES · web-01"), "{texto}");
        assert!(texto.contains("Destino   web-01 (este host)"), "{texto}");
        // Se parte en renglones (la `Hoja`), pero lo dice entero.
        assert!(
            texto.contains("también lo cubre: grupo produccion, etiqueta web (se"),
            "{texto}"
        );
        assert!(texto.contains("vista Agentes, ^] a)"), "{texto}");
        assert!(texto.contains("sustituye al que tiene"), "{texto}");
        assert!(!texto.contains("buscar host, grupo o etiqueta"), "{texto}");
        // Las teclas: `x` quita el suyo; los destinos no se marcan.
        assert!(texto.contains("x quitar el suyo"), "{texto}");
        assert!(!texto.contains("espacio marcar"), "{texto}");
        assert!(texto.contains("↵ dar"), "{texto}");
        // Sin modo propio, sin `x`; sin más destinos, sin «también».
        let formulario = formulario_fijo(fijo(Vec::new(), &[]));
        let texto = pintar_modo(&formulario, 100, 30, &Tema::respaldo());
        assert!(!texto.contains("x quitar"), "{texto}");
        assert!(!texto.contains("también lo cubre"), "{texto}");
        assert!(!texto.contains("sustituye"), "{texto}");
    }

    #[test]
    fn con_el_destino_fijo_y_la_via_libre_preparada_espacio_marca_preparado() {
        let mut formulario = formulario_fijo(fijo(vec![7], &[]));
        formulario.modo = ModoAgente::Libre;
        let texto = pintar_modo(&formulario, 100, 30, &Tema::respaldo());
        assert!(!texto.contains("espacio marcar"), "sin preparar: {texto}");
        assert!(texto.contains("↵ preparar"), "{texto}");
        formulario.preparacion = Preparacion::Lista(Preparado {
            destinos: vec![crate::almacen::agentes::DestinoModo::Host(1)],
            filas: vec![FilaPreparada {
                host: HostPreparado {
                    host_id: 1,
                    host: "web-01".to_string(),
                    clase: ClasePreparado::Verde,
                    texto: "sudo bloqueado (setpriv) · sudo pide contraseña".to_string(),
                    alcanzable: true,
                    root: false,
                    bloqueo: None,
                    sudo_sin_clave: false,
                    grupos_root: Vec::new(),
                    verificaciones: false,
                    foto_posible: true,
                    error: None,
                    ptrace: crate::agentes::peticiones::Ptrace::Cerrado,
                },
                marcado: true,
                llega_por: None,
            }],
            en: std::time::Instant::now(),
            visto: false,
        });
        let texto = pintar_modo(&formulario, 100, 30, &Tema::respaldo());
        assert!(texto.contains("PREPARADO"), "{texto}");
        assert!(texto.contains("✓ web-01"), "{texto}");
        assert!(texto.contains("Ctrl+K abrir la vía libre"), "{texto}");
        assert!(texto.contains("espacio marcar"), "{texto}");
        assert!(texto.contains("x quitar el suyo"), "{texto}");
    }

    #[test]
    fn el_destino_fijo_se_sanea_y_cabe_en_estrecho_y_en_ascii() {
        let mut hostil = fijo(vec![7], &["grupo\nfalso \u{1b}[2J"]);
        hostil.host = "web\u{202e}-01\nDestino x".to_string();
        let formulario = formulario_fijo(hostil);
        let texto = pintar_modo(&formulario, 100, 30, &Tema::respaldo());
        assert!(
            !texto.contains('\u{202e}') && !texto.contains('\u{1b}'),
            "{texto}"
        );
        assert!(
            texto.contains("web\u{fffd}-01␊Destino x (este host)"),
            "{texto}"
        );
        assert!(texto.contains("grupo␊falso ␛[2J"), "{texto}");
        // A 40 columnas, el texto corto y la tecla corta.
        let formulario = formulario_fijo(fijo(vec![7], &["grupo produccion"]));
        let texto = pintar_modo(&formulario, 40, 12, &Tema::respaldo());
        assert!(texto.contains("x quitar"), "{texto}");
        // En ASCII, sin glifos.
        let mut ascii = Tema::respaldo();
        ascii.ascii = true;
        ascii.glifos = crate::tema::Glifos::ascii();
        let texto = pintar_modo(&formulario, 100, 30, &ascii);
        assert!(texto.contains("MODO PARA AGENTES - web-01"), "{texto}");
        assert!(
            texto.chars().all(|c| c.is_ascii() || c.is_alphabetic()),
            "{texto}"
        );
    }
}
