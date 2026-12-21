//! Pintado del diálogo SUDO RETENIDO (Fase 18c): la ventana se deriva del
//! área en cada pintado; el cuerpo se envuelve por columnas y se desplaza, y el
//! pie de teclas queda fijo abajo. La ventana visible se registra como
//! `Lista::Modal` para que `Ctrl+K` sepa si se pintó hasta el final.

use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, Paragraph, Wrap};
use ratatui::Frame;

use crate::agentes::peticiones::motivo_retencion_largo;
use crate::app::agentes_retencion::{DialogoRetencion, FaseRetencion};
use crate::app::App;
use crate::tema::Tema;
use crate::ui::agentes_aprobacion::sanear_linea;
use crate::ui::centrar;
use crate::ui::dialogos::envolver;
use crate::ui::disposicion::{Lista, Minimo, Tamano, VentanaLista};

const ANCHO: u16 = 78;

pub fn minimo(_dialogo: &DialogoRetencion) -> Minimo {
    Minimo {
        tamano: Tamano::new(40, 12),
        exige: "SUDO RETENIDO",
    }
}

fn envolver_texto(texto: &str, ancho: usize, tema: &Tema, estilo: Style) -> Vec<Line<'static>> {
    let linea = Line::from(Span::styled(sanear_linea(texto, tema.ascii), estilo));
    envolver(&linea, ancho.max(1), 0)
}

pub fn dibujar(
    marco: &mut Frame,
    area: Rect,
    app: &App,
    dialogo: &DialogoRetencion,
    disp: &mut crate::ui::disposicion::Disposicion,
) {
    let tema = &app.tema;
    let ancho = ANCHO
        .min(area.width.saturating_sub(2))
        .max(area.width.min(10));
    let interior_ancho = usize::from(ancho.saturating_sub(2)).max(1);
    let acento = Style::default().fg(tema.paleta.acento);
    let texto = Style::default().fg(tema.paleta.texto);
    let tenue = Style::default().fg(tema.paleta.inactivo);
    let critico = Style::default().fg(tema.paleta.critico);
    let mut cuerpo: Vec<Line<'static>> = Vec::new();
    if dialogo.fase == FaseRetencion::Pidiendo && dialogo.lineas.is_empty() {
        cuerpo.extend(envolver_texto(
            &format!("Mirando {} con una foto rápida…", dialogo.host),
            interior_ancho,
            tema,
            tenue,
        ));
    } else {
        cuerpo.extend(envolver_texto(
            &format!(
                "La contraseña de sudo no sale hacia {} sin que lo veas: {}.",
                dialogo.host,
                motivo_retencion_largo(&dialogo.motivo)
            ),
            interior_ancho,
            tema,
            texto,
        ));
        cuerpo.push(Line::from(""));
        if let Some(aviso) = &dialogo.aviso {
            cuerpo.extend(envolver_texto(aviso, interior_ancho, tema, critico));
            cuerpo.push(Line::from(""));
        }
        if dialogo.sin_respuesta
            && !dialogo
                .lineas
                .iter()
                .any(|linea| linea.starts_with("No se pudo mirar"))
        {
            cuerpo.extend(envolver_texto(
                &format!(
                    "No se pudo mirar {} ahora: si liberas, lo haces sin saber qué cambió",
                    dialogo.host
                ),
                interior_ancho,
                tema,
                acento,
            ));
        }
        for linea in &dialogo.lineas {
            let estilo = if linea.starts_with("⚠") || linea.contains("ptrace abierto") {
                acento
            } else if linea == "PROCESOS VIVOS DESDE LA VÍA LIBRE" {
                Style::default()
                    .fg(tema.paleta.acento)
                    .add_modifier(Modifier::BOLD)
            } else {
                texto
            };
            cuerpo.extend(envolver_texto(linea, interior_ancho, tema, estilo));
        }
        cuerpo.push(Line::from(""));
        cuerpo.extend(envolver_texto(
            &format!(
                "Si liberas, la contraseña vuelve a salir hacia {} como siempre.",
                dialogo.host
            ),
            interior_ancho,
            tema,
            tenue,
        ));
    }
    let pie_texto = match dialogo.fase {
        FaseRetencion::Pidiendo => format!(" {} cancelar", crate::ui::tecla(tema, "esc", "esc")),
        FaseRetencion::Liberando => format!(
            " liberando… · {} cancelar",
            crate::ui::tecla(tema, "esc", "esc")
        ),
        FaseRetencion::Mostrando => format!(
            " {} liberar (cuando lo hayas visto entero) · ↑↓ mover · esc cerrar",
            crate::ui::tecla(tema, "^K", "^K")
        ),
    };
    let mut pie = Vec::new();
    if let Some(pista) = &dialogo.pista {
        pie.extend(envolver_texto(pista, interior_ancho, tema, acento));
    }
    pie.extend(envolver_texto(&pie_texto, interior_ancho, tema, tenue));
    if pie.is_empty() {
        pie.push(Line::from(""));
    }
    let alto_deseado = cuerpo.len().saturating_add(pie.len()).saturating_add(2);
    let alto = u16::try_from(alto_deseado)
        .unwrap_or(u16::MAX)
        .min(area.height.saturating_sub(2))
        .max(area.height.min(3));
    let zona = centrar(area, ancho, alto);
    marco.render_widget(Clear, zona);
    let titulo = format!(
        "SUDO RETENIDO {} {}",
        tema.glifos.punto_medio,
        sanear_linea(&dialogo.host, tema.ascii)
    );
    let bloque = crate::ui::bloque(&titulo, tema);
    let interior = bloque.inner(zona);
    marco.render_widget(bloque, zona);
    let alto_interior = usize::from(interior.height);
    let alto_pie = pie.len().min(alto_interior);
    let alto_cuerpo = alto_interior.saturating_sub(alto_pie);
    let maximo = cuerpo.len().saturating_sub(alto_cuerpo);
    let inicio = dialogo.desplazamiento.min(maximo);
    disp.registrar(
        Lista::Modal,
        VentanaLista {
            inicio,
            filas: alto_cuerpo.max(1),
            total: cuerpo.len(),
        },
    );
    let visibles: Vec<Line> = cuerpo.into_iter().skip(inicio).take(alto_cuerpo).collect();
    if alto_cuerpo > 0 {
        marco.render_widget(
            Paragraph::new(visibles).wrap(Wrap { trim: false }),
            Rect {
                height: u16::try_from(alto_cuerpo).unwrap_or(u16::MAX),
                ..interior
            },
        );
    }
    if alto_pie > 0 {
        let y = interior.y + u16::try_from(alto_cuerpo).unwrap_or(u16::MAX);
        let zona_pie = Rect {
            y,
            height: u16::try_from(alto_pie).unwrap_or(u16::MAX),
            ..interior
        };
        marco.render_widget(Paragraph::new(pie).wrap(Wrap { trim: false }), zona_pie);
    }
}
