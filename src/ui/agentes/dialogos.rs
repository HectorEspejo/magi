//! Pintado de los diálogos de la vista Agentes (informe de la Fase 18, §6.2 y
//! §6.3): NUEVO AGENTE, la clave que se enseña una sola vez, DAR PERMISO y LO
//! QUE VIO EL AGENTE.
//!
//! Todos son una `Hoja` de `dialogos.rs`: encogen al área, el pie con las
//! teclas queda fijo abajo y el cuerpo se desplaza (siguiendo el foco en los
//! formularios, con `↑ ↓ PgUp PgDn` en los informativos). Por debajo de
//! `ESTRECHO_DIALOGO_AGENTES` columnas los textos de ayuda se acortan. El ASCII
//! lo degrada la propia `Hoja`.

use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::Frame;

use crate::almacen::agentes::NivelAgente;
use crate::app::agentes::dialogos::{
    texto_de_duracion, CampoNuevo, CampoPermiso, ClaveNueva, DialogoAgentes, FormularioNuevo,
    FormularioPermiso, VistaSalida,
};
use crate::app::App;
use crate::tema::Tema;
use crate::ui::componentes::casilla;
use crate::ui::dialogos::{teclas, Hoja};
use crate::ui::disposicion::{
    self, Disposicion, Minimo, ESTRECHO_DIALOGO_AGENTES, MINIMO_DIALOGO_AGENTES,
};

/// Ancho que pide cada diálogo con sitio.
const ANCHO_NUEVO: u16 = 64;
const ANCHO_CLAVE: u16 = 64;
const ANCHO_PERMISO: u16 = 74;
const ANCHO_SALIDA: u16 = 100;
/// Ancho de la columna de rótulos de los formularios.
const ROTULO: usize = 11;
/// Destinos visibles a la vez en DAR PERMISO.
const DESTINOS_VISIBLES: usize = 5;
/// Ancho del nombre de un destino en la lista (con sitio y en estrecho).
const ANCHO_NOMBRE_DESTINO: usize = 16;
const ANCHO_NOMBRE_DESTINO_ESTRECHO: usize = 12;

/// Mínimo del diálogo abierto.
#[must_use]
pub fn minimo(dialogo: &DialogoAgentes) -> Minimo {
    Minimo {
        tamano: MINIMO_DIALOGO_AGENTES,
        exige: match dialogo {
            DialogoAgentes::Nuevo(_) => "nuevo agente",
            DialogoAgentes::Clave(_) => "clave del agente",
            DialogoAgentes::Permiso(_) => "dar permiso",
            DialogoAgentes::Salida(_) => "lo que vio el agente",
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
        DialogoAgentes::Nuevo(formulario) => (ANCHO_NUEVO, hoja_nuevo(formulario, estrecho, tema)),
        DialogoAgentes::Clave(clave) => (ANCHO_CLAVE, hoja_clave(clave, estrecho, tema)),
        DialogoAgentes::Permiso(formulario) => {
            (ANCHO_PERMISO, hoja_permiso(formulario, estrecho, tema))
        }
        DialogoAgentes::Salida(vista) => (ANCHO_SALIDA, hoja_salida(vista, estrecho, tema)),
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

// ----------------------------------------------------------- NUEVO AGENTE

fn hoja_nuevo(formulario: &FormularioNuevo, estrecho: bool, tema: &Tema) -> Hoja {
    let activo = |campo: CampoNuevo| formulario.foco == campo;
    let mut cuerpo = Vec::new();
    let mut linea_con_foco = 0;
    for (indice, (etiqueta, texto, clase)) in [
        ("Nombre", &formulario.nombre, CampoNuevo::Nombre),
        ("Nota", &formulario.nota, CampoNuevo::Nota),
    ]
    .into_iter()
    .enumerate()
    {
        if activo(clase) {
            linea_con_foco = indicador_de_linea(indice);
        }
        let mut spans = vec![rotulo(etiqueta, activo(clase), tema)];
        spans.extend(campo(texto, activo(clase), tema));
        cuerpo.push(Line::from(spans));
    }
    cuerpo.push(Line::from(""));
    if estrecho {
        cuerpo.push(tenue("a-z, 0-9 y guiones (32 como mucho).", tema));
        cuerpo.push(tenue("Después, su clave: una sola vez.", tema));
    } else {
        cuerpo.push(tenue(
            "Nombre: minúsculas, cifras y guiones, hasta 32 caracteres. La nota es opcional.",
            tema,
        ));
        cuerpo.push(tenue(
            "Al crearlo se enseña su clave, una sola vez: sin permisos todavía.",
            tema,
        ));
    }
    let mut pie = Vec::new();
    if let Some(error) = &formulario.error {
        pie.push(en_error(error.clone(), tema));
    }
    pie.push(teclas(
        &if estrecho {
            vec![("↵", "crear"), ("⇥", "campo"), ("esc", "cancelar")]
        } else {
            vec![
                ("↵", "crear"),
                ("⇥", "siguiente campo"),
                ("esc", "cancelar"),
            ]
        },
        tema,
    ));
    Hoja::nueva("NUEVO AGENTE", cuerpo, pie).foco(linea_con_foco)
}

/// La línea del cuerpo de un campo (los campos van uno por línea desde la 0).
fn indicador_de_linea(indice: usize) -> usize {
    indice
}

// ----------------------------------------------------------- la clave

fn hoja_clave(clave: &ClaveNueva, estrecho: bool, tema: &Tema) -> Hoja {
    let punto = tema.glifos.punto_medio;
    let mut cuerpo = vec![Line::from(vec![
        rotulo("Agente", false, tema),
        Span::styled(
            clave.nombre.clone(),
            Style::default()
                .fg(tema.paleta.texto)
                .add_modifier(Modifier::BOLD),
        ),
    ])];
    cuerpo.push(Line::from(""));
    cuerpo.push(normal(
        if clave.rehecha {
            "Clave nueva (la anterior ya no vale; solo se enseña ahora):"
        } else {
            "Clave (solo se enseña ahora):"
        },
        tema,
    ));
    // La clave entera, en una sola línea que la `Hoja` parte si no cabe.
    cuerpo.push(Line::from(Span::styled(
        (*clave.clave).clone(),
        Style::default()
            .fg(tema.paleta.acento)
            .add_modifier(Modifier::BOLD),
    )));
    cuerpo.push(Line::from(""));
    if estrecho {
        cuerpo.push(normal("c  copiar para Claude Code", tema));
        cuerpo.push(normal("g  copiar el genérico", tema));
    } else {
        cuerpo.push(normal(
            "c  copiar el bloque de Claude Code (orden y sandbox)",
            tema,
        ));
        cuerpo.push(normal("g  copiar el bloque genérico (mcpServers)", tema));
    }
    cuerpo.push(Line::from(""));
    cuerpo.push(tenue(
        if clave.rehecha {
            "Sus permisos siguen como estaban."
        } else {
            "Sin permisos todavía: dáselos con p en la vista."
        },
        tema,
    ));
    cuerpo.push(tenue(
        "Lo que el agente lea de tus hosts sale hacia el proveedor de su modelo.",
        tema,
    ));
    let pie = vec![teclas(
        &if estrecho {
            vec![("c", "Claude"), ("g", "genérico"), ("esc", "cerrar")]
        } else {
            vec![
                ("c", "Claude Code"),
                ("g", "genérico"),
                ("esc", "cerrar (no vuelve)"),
            ]
        },
        tema,
    )];
    let _ = punto;
    Hoja::nueva(
        if clave.rehecha {
            "CLAVE NUEVA"
        } else {
            "NUEVO AGENTE"
        },
        cuerpo,
        pie,
    )
}

// ------------------------------------------------------------ DAR PERMISO

fn hoja_permiso(formulario: &FormularioPermiso, estrecho: bool, tema: &Tema) -> Hoja {
    let activo = |campo: CampoPermiso| formulario.foco == campo;
    let mut cuerpo: Vec<Line<'static>> = Vec::new();
    let mut linea_con_foco = 0;

    // Nivel.
    if activo(CampoPermiso::Nivel) {
        linea_con_foco = cuerpo.len();
    }
    let mut nivel = vec![rotulo("Nivel", activo(CampoPermiso::Nivel), tema)];
    for (indice, posible) in [NivelAgente::Mirar, NivelAgente::Operar, NivelAgente::Shell]
        .into_iter()
        .enumerate()
    {
        if indice > 0 {
            nivel.push(Span::raw("   "));
        }
        nivel.push(Span::styled(
            format!(
                "{} {}",
                opcion(formulario.nivel == posible),
                posible.como_texto()
            ),
            estilo_activo(
                activo(CampoPermiso::Nivel) && formulario.nivel == posible,
                tema,
            ),
        ));
    }
    cuerpo.push(Line::from(nivel));

    // Destinos: el buscador y las opciones.
    let visibles = formulario.visibles();
    let marcados = formulario.marcados().len();
    let mut buscador = vec![rotulo("Destinos", activo(CampoPermiso::Destinos), tema)];
    let buscando = &formulario.busqueda;
    if buscando.texto.is_empty() {
        // Sin nada escrito, el cuadro dice qué se busca (con el cursor delante
        // si es donde se escribe).
        buscador.push(Span::styled(
            "[ ".to_string(),
            Style::default().fg(tema.paleta.acento),
        ));
        if activo(CampoPermiso::Destinos) {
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
        buscador.extend(campo(buscando, activo(CampoPermiso::Destinos), tema));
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
    if activo(CampoPermiso::Destinos) {
        linea_con_foco = cuerpo.len();
    }
    cuerpo.push(Line::from(buscador));

    let sangria = if estrecho { 1 } else { ROTULO - 2 };
    let ancho_nombre = if estrecho {
        ANCHO_NOMBRE_DESTINO_ESTRECHO
    } else {
        ANCHO_NOMBRE_DESTINO
    };
    let mut hay_aviso = false;
    if visibles.is_empty() {
        cuerpo.push(Line::from(vec![
            Span::raw(" ".repeat(sangria + 2)),
            Span::styled(
                if formulario.opciones.is_empty() {
                    "no hay hosts ssh en el inventario".to_string()
                } else {
                    "ningún host, grupo ni etiqueta coincide".to_string()
                },
                Style::default().fg(tema.paleta.inactivo),
            ),
        ]));
    } else {
        let resaltada = formulario.cursor.min(visibles.len() - 1);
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
            let es_la_resaltada = posicion == resaltada && activo(CampoPermiso::Destinos);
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
                        disposicion::columna(&destino.nombre, ancho_nombre, tema.ascii)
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

    // Duración.
    if activo(CampoPermiso::Duracion) {
        linea_con_foco = cuerpo.len();
    }
    let mut duracion = vec![rotulo("Duración", activo(CampoPermiso::Duracion), tema)];
    for (indice, horas) in formulario.duraciones.iter().enumerate() {
        if indice > 0 {
            duracion.push(Span::raw("  "));
        }
        let elegida = indice == formulario.duracion;
        duracion.push(Span::styled(
            format!("{} {}", opcion(elegida), texto_de_duracion(*horas)),
            estilo_activo(activo(CampoPermiso::Duracion) && elegida, tema),
        ));
    }
    cuerpo.push(Line::from(duracion));

    // Sensibles.
    if activo(CampoPermiso::Sensibles) {
        linea_con_foco = cuerpo.len();
    }
    cuerpo.push(Line::from(vec![
        rotulo("Sensibles", activo(CampoPermiso::Sensibles), tema),
        Span::styled(
            format!(
                "{} {}",
                casilla(formulario.sensibles),
                if estrecho {
                    "puede leer .env*, *.pem, *.key…"
                } else {
                    "puede leer .env*, *.pem, *.key, id_*…"
                }
            ),
            estilo_activo(activo(CampoPermiso::Sensibles), tema),
        ),
    ]));

    cuerpo.push(Line::from(""));
    cuerpo.push(tenue(
        match formulario.nivel {
            NivelAgente::Mirar => {
                "mirar: solo lee ficheros, logs, servicios y estado, y órdenes de lectura. \
                 No cambia nada en el host."
            }
            NivelAgente::Operar => {
                "operar: escribir ficheros, acciones de servicio y snippets críticos piden \
                 tu aprobación; las órdenes libres no se permiten."
            }
            NivelAgente::Shell => {
                "shell: órdenes libres, cada una con tu aprobación: puede hacer todo lo \
                 que puedas tú en el host."
            }
        },
        tema,
    ));
    cuerpo.push(tenue(
        "Lo que lea sale hacia el proveedor de su modelo.",
        tema,
    ));

    let mut pie = Vec::new();
    if let Some(error) = &formulario.error {
        pie.push(en_error(error.clone(), tema));
    }
    pie.push(teclas(
        &[
            ("espacio", "marcar"),
            ("⇥", "campo"),
            ("↵", "dar"),
            ("esc", "cancelar"),
        ],
        tema,
    ));
    Hoja::nueva(format!("DAR PERMISO A {}", formulario.agente), cuerpo, pie).foco(linea_con_foco)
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
