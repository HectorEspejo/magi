//! Pintado de FIN DE LA VÍA LIBRE (informe de la Fase 18b, §6.5): una cabecera
//! por host (lo que hizo y lo que se comprobó) y, debajo, sus rutas escritas,
//! acciones, snippets, cambios de la foto y procesos que siguen. En rojo si algo
//! cambió o sigue vivo, y cada cosa dice lo que es con texto (T5: nunca solo con
//! el color); el ASCII lo degrada la `Hoja`.
//!
//! El cuerpo sigue al cursor (una fila por línea, la primera es el motivo y las
//! horas); por debajo de `ESTRECHO_DIALOGO_AGENTES` columnas los nombres de los
//! hosts no llevan columna y el pie se acorta.

use std::time::Instant;

use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

use crate::agentes::foto::{Aspectos, ClaseCambio, Grupo};
use crate::agentes::peticiones::{Comprobacion, MotivoFin, ResumenHostLibre, ResumenLibre};
use crate::app::agentes::fin_libre::{self, Fila, FilaFin, VistaFin};
use crate::app::agentes::texto_de_fecha;
use crate::tema::Tema;
use crate::ui::agentes_aprobacion::sanear_linea;
use crate::ui::dialogos::{teclas, Hoja};

/// Ancho que pide con sitio.
pub(super) const ANCHO_FIN: u16 = 90;
/// Lo más que se rellena la columna del nombre de un host: uno más largo va
/// entero y su resumen, detrás.
const ANCHO_NOMBRE: usize = 16;
/// Ancho de las etiquetas de las filas («escribió», «⚠ cambiado»…).
const ETIQUETA: usize = 9;
/// Agentes que se nombran en el título.
const AGENTES_EN_TITULO: usize = 3;

/// Columnas que ocupa un texto en pantalla.
fn columnas(texto: &str) -> usize {
    Span::raw(texto).width()
}

/// «caducó», «se cortó»…: por qué acabó.
fn texto_del_motivo(motivo: MotivoFin) -> &'static str {
    match motivo {
        MotivoFin::Caducado => "caducó",
        MotivoFin::Quitado => "se quitó",
        MotivoFin::Cortado => "se cortó",
        MotivoFin::Descubierto => "el host dejó de estar cubierto",
        MotivoFin::Arranque => "acabó con el servidor parado: se comprobó al arrancar",
    }
}

/// La hora de una época del servidor, como el resto de la vista («14:20», o
/// «07/12 14:20» si no es hoy).
pub(crate) fn hora(epoca: i64) -> String {
    chrono::DateTime::from_timestamp(epoca, 0)
        .and_then(|instante| texto_de_fecha(&instante.to_rfc3339()))
        .unwrap_or_else(|| "?".to_string())
}

fn plural(cantidad: u64, singular: &str, plural: &str) -> String {
    if cantidad == 1 {
        format!("1 {singular}")
    } else {
        format!("{cantidad} {plural}")
    }
}

/// Lo que hizo el agente en el host: «14 órdenes · 2 escrituras · 1 acción ·
/// sudo hasta el fin». Las lecturas no se cuentan (sin nada más, el resumen
/// dice «solo lectura»).
fn partes_de_recuentos(host: &ResumenHostLibre) -> Vec<String> {
    let recuentos = &host.recuentos;
    let mut partes = Vec::new();
    let ordenes = u64::from(recuentos.ordenes) + u64::from(recuentos.ordenes_libres);
    if ordenes > 0 {
        partes.push(plural(ordenes, "orden", "órdenes"));
    }
    for (cantidad, singular, varios) in [
        (recuentos.escrituras, "escritura", "escrituras"),
        (recuentos.acciones, "acción", "acciones"),
        (recuentos.snippets, "snippet", "snippets"),
    ] {
        if cantidad > 0 {
            partes.push(plural(u64::from(cantidad), singular, varios));
        }
    }
    match (recuentos.sudo, host.sudo_ventana) {
        (0, false) => {}
        (0, true) => partes.push("sudo hasta el fin".to_string()),
        (veces, false) => partes.push(format!("{veces} con sudo")),
        (veces, true) => partes.push(format!("{veces} con sudo (hasta el fin)")),
    }
    partes
}

/// Lo que se comprobó del host, con su color.
fn texto_de_comprobacion(
    host: &ResumenHostLibre,
    reintentando: bool,
    tema: &Tema,
) -> (String, Color) {
    match &host.comprobacion {
        Comprobacion::Nada => ("nada".to_string(), tema.paleta.inactivo),
        Comprobacion::SoloLectura => ("solo lectura".to_string(), tema.paleta.texto),
        Comprobacion::SinCambios => ("sin cambios".to_string(), tema.paleta.correcto),
        Comprobacion::ConCambios => (
            format!(
                "⚠ {}",
                plural(fin_libre::cambios_de(host), "cambio", "cambios")
            ),
            tema.paleta.critico,
        ),
        Comprobacion::SinComprobar { .. } if reintentando => {
            ("comprobando otra vez…".to_string(), tema.paleta.acento)
        }
        Comprobacion::SinComprobar { motivo } => (
            format!("sin comprobar: {motivo} (r reintenta)"),
            tema.paleta.acento,
        ),
        Comprobacion::SinFotoDeAntes => (
            "sin foto de antes: no se pudo comparar".to_string(),
            tema.paleta.acento,
        ),
        Comprobacion::Reintentando => (
            "sin respuesta: se reintenta al minuto".to_string(),
            tema.paleta.acento,
        ),
    }
}

/// «nuevo», «cambiado» o «borrado».
fn texto_de_clase(clase: ClaseCambio) -> &'static str {
    match clase {
        ClaseCambio::Nuevo => "nuevo",
        ClaseCambio::Cambiado => "cambiado",
        ClaseCambio::Borrado => "borrado",
    }
}

/// « (contenido)» o « (tamaño, fecha)»: en qué cambió una entrada cambiada.
fn texto_de_aspectos(aspectos: Aspectos) -> String {
    let partes: Vec<&str> = [
        (aspectos.tipo, "tipo"),
        (aspectos.contenido, "contenido"),
        (aspectos.tamano, "tamaño"),
        (aspectos.fecha, "fecha"),
    ]
    .into_iter()
    .filter_map(|(si, texto)| si.then_some(texto))
    .collect();
    if partes.is_empty() {
        String::new()
    } else {
        format!(" ({})", partes.join(", "))
    }
}

/// El nombre de un grupo de la foto, para decir que no se comprobó.
fn nombre_de_grupo(grupo: Grupo) -> &'static str {
    match grupo {
        Grupo::A => "accesos",
        Grupo::B => "arranque del shell",
        Grupo::C => "tareas del usuario",
        Grupo::D => "sistema",
        Grupo::E => "lo de sudo",
    }
}

/// «claude», «claude, cli» o «claude, cli, otro y 2 más».
fn texto_de_agentes(agentes: &[String]) -> String {
    if agentes.len() > AGENTES_EN_TITULO {
        format!(
            "{} y {} más",
            agentes[..AGENTES_EN_TITULO].join(", "),
            agentes.len() - AGENTES_EN_TITULO
        )
    } else {
        agentes.join(", ")
    }
}

/// Una fila pintada: el margen con la marca de la elegida, la sangría y sus
/// trozos, en negrita si es la elegida.
fn linea_de(
    elegida: bool,
    sangria: usize,
    trozos: Vec<(String, Style)>,
    tema: &Tema,
) -> Line<'static> {
    let marca = if elegida {
        format!("{} ", tema.glifos.seleccion)
    } else {
        "  ".to_string()
    };
    let mut spans = vec![Span::styled(
        format!("{marca}{}", " ".repeat(sangria)),
        Style::default().fg(tema.paleta.acento),
    )];
    for (texto, estilo) in trozos {
        let estilo = if elegida {
            estilo.add_modifier(Modifier::BOLD)
        } else {
            estilo
        };
        spans.push(Span::styled(texto, estilo));
    }
    Line::from(spans)
}

/// La cabecera de un host: su nombre (en rojo si algo cambió o sigue vivo) y,
/// detrás, lo que hizo y lo que se comprobó (`reintentando`: se está
/// comprobando otra vez con `r`). Si cabe en un renglón de `ancho_texto`, con
/// el nombre en su columna; si no, seguido («web-01 · 14 órdenes · …»), para
/// que la hoja lo parta entre palabras y no deje el nombre solo en su renglón
/// (parte antes por los espacios dobles). La usan también el panel de agentes
/// de la pestaña (`ui::agentes_panel`).
pub(crate) fn linea_de_host(
    reintentando: bool,
    host: &ResumenHostLibre,
    elegida: bool,
    ancho_nombre: usize,
    ancho_texto: usize,
    tema: &Tema,
) -> Line<'static> {
    let ascii = tema.ascii;
    let rojo = fin_libre::en_rojo(host);
    let nombre = sanear_linea(&host.host, ascii);
    let estilo_nombre = Style::default()
        .fg(if rojo {
            tema.paleta.critico
        } else {
            tema.paleta.texto
        })
        .add_modifier(Modifier::BOLD);
    let punto = tema.glifos.punto_medio;
    let normal = Style::default().fg(tema.paleta.texto);
    let mut trozos: Vec<(String, Style)> = Vec::new();
    let recuentos = partes_de_recuentos(host);
    let lectura = matches!(
        host.comprobacion,
        Comprobacion::Nada | Comprobacion::SoloLectura
    );
    if !recuentos.is_empty() && !lectura {
        trozos.push((
            format!("{} {punto} ", recuentos.join(&format!(" {punto} "))),
            normal,
        ));
    }
    let (comprobado, color) = texto_de_comprobacion(host, reintentando, tema);
    trozos.push((sanear_linea(&comprobado, ascii), Style::default().fg(color)));
    // Lo que sigue vivo se dice también arriba si no hubo cambios.
    let procesos = fin_libre::procesos_de(host);
    if procesos > 0 && host.comprobacion != Comprobacion::ConCambios {
        trozos.push((
            format!(
                " {punto} ⚠ {}",
                plural(procesos, "proceso sigue", "procesos siguen")
            ),
            Style::default().fg(tema.paleta.critico),
        ));
    }
    if host.retenida {
        let texto = if host.ptrace.es_abierto() {
            "sudo retenido (ptrace abierto; ciérralo con kernel.yama.ptrace_scope=1)".to_string()
        } else {
            "sudo retenido".to_string()
        };
        trozos.push((
            format!(" {punto} ⚠ {texto}"),
            Style::default().fg(tema.paleta.acento),
        ));
    }
    // Margen (2), la columna del nombre, dos espacios y lo demás.
    let resumen: usize = trozos.iter().map(|(texto, _)| columnas(texto)).sum();
    let en_columna = ancho_nombre.max(columnas(&nombre));
    let cabecera = if 2 + en_columna + 2 + resumen <= ancho_texto {
        let relleno = ancho_nombre.saturating_sub(columnas(&nombre));
        format!("{nombre}{}  ", " ".repeat(relleno))
    } else {
        format!("{nombre} {punto} ")
    };
    trozos.insert(0, (cabecera, estilo_nombre));
    linea_de(elegida, 0, trozos, tema)
}

/// Una fila de detalle de un host (todo lo que no es su cabecera). La usa
/// también el panel de agentes de la pestaña.
pub(crate) fn linea_de_detalle(
    fila: &Fila,
    elegida: bool,
    sangria: usize,
    tema: &Tema,
) -> Line<'static> {
    let ascii = tema.ascii;
    let rojo = Style::default().fg(tema.paleta.critico);
    let normal = Style::default().fg(tema.paleta.texto);
    let tenue = Style::default().fg(tema.paleta.inactivo);
    let acento = Style::default().fg(tema.paleta.acento);
    let etiqueta = |texto: &str| format!("{texto:<ETIQUETA$} ");
    let trozos: Vec<(String, Style)> = match fila {
        Fila::Host => Vec::new(),
        Fila::Escrita { ruta, primera } => vec![
            (etiqueta(if *primera { "escribió" } else { "" }), tenue),
            (sanear_linea(ruta, ascii), normal),
        ],
        Fila::EscritasMas { total } => vec![(
            format!("{}y más: {total} escrituras en total", etiqueta("")),
            tenue,
        )],
        Fila::Accion(texto) => vec![
            (etiqueta("acción"), tenue),
            (sanear_linea(texto, ascii), normal),
        ],
        Fila::Snippet(texto) => vec![
            (etiqueta("snippet"), tenue),
            (sanear_linea(texto, ascii), normal),
        ],
        Fila::Cambio(cambio) => vec![(
            format!(
                "⚠ {:<8} {}{}",
                texto_de_clase(cambio.clase),
                sanear_linea(&cambio.ruta, ascii),
                if cambio.clase == ClaseCambio::Cambiado {
                    texto_de_aspectos(cambio.aspectos)
                } else {
                    String::new()
                }
            ),
            rojo,
        )],
        Fila::CambiosMas(mas) => vec![(
            format!("⚠ y {} más", plural(u64::from(*mas), "cambio", "cambios")),
            rojo,
        )],
        Fila::Proceso(proceso) => vec![(
            format!(
                "⚠ {:<8} {} {}{}",
                "sigue",
                proceso.pid,
                sanear_linea(&proceso.argumentos, ascii),
                proceso
                    .inicio_epoca
                    .map(|inicio| format!(" ({})", hora(inicio)))
                    .unwrap_or_default()
            ),
            rojo,
        )],
        Fila::ProcesosMas(mas) => vec![(
            format!("⚠ y {} más", plural(u64::from(*mas), "proceso", "procesos")),
            rojo,
        )],
        Fila::SinProcesos => vec![(
            "no se pudo ver qué procesos siguen (el host no da su hora de inicio)".to_string(),
            tenue,
        )],
        Fila::SinHash => vec![(
            "sin sha256sum ni shasum: comparado solo por tamaño y fecha".to_string(),
            tenue,
        )],
        Fila::SinMirar(cuantas) => vec![(
            format!(
                "{} sin mirar (de más o ilegibles)",
                plural(u64::from(*cuantas), "entrada", "entradas")
            ),
            tenue,
        )],
        Fila::GruposSinComprobar(grupos) => vec![(
            format!(
                "sin comprobar: {}",
                grupos
                    .iter()
                    .map(|grupo| nombre_de_grupo(*grupo))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            acento,
        )],
    };
    linea_de(elegida, sangria, trozos, tema)
}

/// «caducó · de 13:20 a 14:20»: por qué acabó una vía libre y cuándo (la
/// primera línea de la hoja y, en el panel de la pestaña, lo que acompaña al
/// título de FIN).
pub(crate) fn motivo_y_horas(resumen: &ResumenLibre, tema: &Tema) -> String {
    format!(
        "{} {} de {} a {}",
        texto_del_motivo(resumen.motivo),
        tema.glifos.punto_medio,
        hora(resumen.desde_epoca),
        hora(resumen.hasta_epoca)
    )
}

/// La hoja de FIN DE LA VÍA LIBRE; `ancho_texto` es el de su cuerpo.
pub(super) fn hoja_fin(vista: &VistaFin, estrecho: bool, ancho_texto: usize, tema: &Tema) -> Hoja {
    let ascii = tema.ascii;
    let resumen = &vista.resumen;
    let titulo = if resumen.agentes.is_empty() {
        "FIN DE LA VÍA LIBRE".to_string()
    } else {
        format!(
            "FIN DE LA VÍA LIBRE {} {}",
            tema.glifos.punto_medio,
            sanear_linea(&texto_de_agentes(&resumen.agentes), ascii)
        )
    };
    let mut cuerpo = vec![Line::from(Span::styled(
        motivo_y_horas(resumen, tema),
        Style::default().fg(tema.paleta.inactivo),
    ))];
    if resumen.hosts.is_empty() {
        cuerpo.push(Line::from(Span::styled(
            "La vía libre no llegó a abrirse en ningún host.".to_string(),
            Style::default().fg(tema.paleta.inactivo),
        )));
    }
    // La columna del nombre: el más largo, hasta el tope; en estrecho, sin
    // columna (el resumen va detrás del nombre y el detalle, con sangría
    // corta).
    let ancho_nombre = if estrecho {
        0
    } else {
        resumen
            .hosts
            .iter()
            .map(|host| columnas(&sanear_linea(&host.host, ascii)))
            .max()
            .unwrap_or(0)
            .min(ANCHO_NOMBRE)
    };
    let sangria = if estrecho { 2 } else { ancho_nombre + 2 };
    for (indice, FilaFin { host, fila }) in vista.filas.iter().enumerate() {
        let elegida = indice == vista.cursor;
        let Some(datos) = resumen.hosts.get(*host) else {
            continue;
        };
        cuerpo.push(match fila {
            Fila::Host => linea_de_host(
                vista.comprobando_otra_vez(datos.host_id, Instant::now()),
                datos,
                elegida,
                ancho_nombre,
                ancho_texto,
                tema,
            ),
            otra => linea_de_detalle(otra, elegida, sangria, tema),
        });
    }
    let mut pares: Vec<(&str, &str)> = Vec::new();
    if vista.actual().and_then(FilaFin::ruta).is_some() {
        pares.push((
            "↵",
            if estrecho {
                "archivos"
            } else {
                "abrir en Archivos"
            },
        ));
    }
    if vista.se_puede_reintentar() {
        pares.push(("r", "reintentar"));
    }
    if !estrecho {
        pares.push(("↑↓", "elegir"));
    }
    pares.push(("esc", "cerrar"));
    Hoja::nueva(titulo, cuerpo, vec![teclas(&pares, tema)])
        .peligro(vista.en_rojo())
        // La primera línea del cuerpo es el motivo: la fila elegida va detrás.
        .foco(1 + vista.cursor)
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::agentes::peticiones::RecuentosLibre;

    fn host(recuentos: RecuentosLibre, sudo_ventana: bool) -> ResumenHostLibre {
        ResumenHostLibre {
            host_id: 1,
            host: "web-01".to_string(),
            recuentos,
            sudo_ventana,
            rutas_escritas: Vec::new(),
            acciones: Vec::new(),
            snippets: Vec::new(),
            comprobacion: Comprobacion::SinCambios,
            cambios: Vec::new(),
            cambios_mas: 0,
            procesos: Vec::new(),
            procesos_mas: 0,
            procesos_disponibles: true,
            sin_hash: false,
            sin_mirar: 0,
            grupos_sin_comprobar: Vec::new(),
            en_rojo: false,
            retenida: false,
            ptrace: crate::agentes::peticiones::Ptrace::Cerrado,
        }
    }

    #[test]
    fn los_recuentos_dicen_lo_que_hizo_en_singular_y_plural() {
        let recuentos = RecuentosLibre {
            lecturas: 9,
            ordenes: 2,
            ordenes_libres: 12,
            escrituras: 2,
            acciones: 1,
            snippets: 0,
            sudo: 0,
        };
        assert_eq!(
            partes_de_recuentos(&host(recuentos, true)),
            [
                "14 órdenes",
                "2 escrituras",
                "1 acción",
                "sudo hasta el fin"
            ]
        );
        let una = RecuentosLibre {
            ordenes_libres: 1,
            snippets: 3,
            sudo: 2,
            ..RecuentosLibre::default()
        };
        assert_eq!(
            partes_de_recuentos(&host(una, false)),
            ["1 orden", "3 snippets", "2 con sudo"]
        );
        // Solo lecturas: nada que contar arriba.
        let lectura = RecuentosLibre {
            lecturas: 4,
            ..RecuentosLibre::default()
        };
        assert!(partes_de_recuentos(&host(lectura, false)).is_empty());
    }

    #[test]
    fn los_aspectos_de_un_cambio_y_los_agentes_del_titulo() {
        assert_eq!(texto_de_aspectos(Aspectos::default()), "");
        assert_eq!(
            texto_de_aspectos(Aspectos {
                contenido: true,
                fecha: true,
                ..Aspectos::default()
            }),
            " (contenido, fecha)"
        );
        let agentes: Vec<String> = ["claude", "cli", "otro", "más", "aún"]
            .iter()
            .map(|nombre| (*nombre).to_string())
            .collect();
        assert_eq!(texto_de_agentes(&agentes[..2]), "claude, cli");
        assert_eq!(texto_de_agentes(&agentes), "claude, cli, otro y 2 más");
    }
}
