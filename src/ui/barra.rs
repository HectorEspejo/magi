//! Barra inferior: un aviso del servidor o un mensaje si los hay (tienen
//! prioridad) y, si no, los atajos de la vista.
//!
//! Con vía libre (Fase 18b, §6.3 y §6.5), a la derecha y en todas las vistas,
//! `LIBRE 42m` en rojo (lo que le queda a la que antes acaba; siempre con su
//! texto, también en ASCII) y, si no hay nada más urgente, la línea «LIBRE ·
//! web-01, db-01 · claude · quedan 42 min» (en la Sesión, si el host de un
//! panel visible tiene la vía suspendida, «vía libre suspendida en web-05 ·
//! ^] k»). Antes, por urgencia: el aviso de que una acaba (`[agentes]
//! aviso_libre_min`) y, en la Sesión, el de un resumen FIN DE LA VÍA LIBRE que
//! espera (T164: allí no se abre solo).
//!
//! Los avisos de agentes dicen la tecla que funciona donde se está (Fase 18b,
//! ítem 87): fuera de la Sesión, `F11`; en la Sesión (donde `F11` va al
//! remoto), `prefijo k` si el aviso es del host cuyo panel de agentes abre esa
//! tecla (el de la pestaña, §6.2) y `prefijo a` (la vista Agentes) para los
//! demás. Una petición del host de un panel visible se dice con su clase
//! («⚠ claude pide sudo en web-01 · ^] k», «… en db-01 (otro panel) · ^] k»),
//! nunca con la orden ni la ruta (T140). Todo es texto: nada coge el teclado
//! (T164).
//!
//! Disposición adaptable (Fase 7): cada atajo lleva prioridad (1 = el más
//! importante; los de `[flota.atajos]` los últimos) y se muestran los que
//! caben (`disposicion::atajos_que_caben`), en su orden. Si no caben todos,
//! la barra termina en `? más` (la ayuda los lista todos); si caben y queda
//! sitio, en `? ayuda`.

use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use ratatui::Frame;

use crate::agentes::peticiones::{Comprobacion, EstadoLibre, InfoPeticionAgente, ResumenHostLibre};
use crate::app::agentes::fin_libre;
use crate::app::agentes_panel::{clase_de_peticion, HostDelPanel};
use crate::app::ficha_agentes::texto_de_restante;
use crate::app::{App, PanelFlota};
use crate::archivos::panel::Lado;
use crate::tema::Tema;
use crate::ui::disposicion::{self, prefijo_corto, Atajo, Disposicion};
use crate::ui::Vista;

/// Prioridad de los atajos de `[flota.atajos]`: los primeros en ocultarse.
pub const PRIORIDAD_ATAJOS_FLOTA: u8 = 5;

pub fn dibujar(marco: &mut Frame, area: Rect, app: &App, disp: &mut Disposicion) {
    let tema = &app.tema;
    // El reloj de este pintado, para lo que le queda a la vía libre.
    let ahora = chrono::Utc::now().timestamp();
    // Los indicadores (llavero bloqueado, sincronización y vía libre) reservan
    // su ancho antes de los atajos: si no, se saldrían de la línea y ratatui
    // los recortaría.
    let indicadores = indicadores_de_la_barra(app, ahora);
    let ancho_indicador = indicadores
        .iter()
        .map(|(texto, _)| texto.chars().count() as u16)
        .sum::<u16>()
        + u16::from(!indicadores.is_empty());
    let disponible = area.width.saturating_sub(ancho_indicador);
    let ancho = usize::from(disponible);
    let linea = if let Some(rechazo) = &app.servidor_incompatible {
        // Mientras el servidor siga siendo de otra versión: uno más nuevo no
        // se puede parar desde aquí; uno anterior sin sustituir hay que
        // pararlo a mano.
        let texto = crate::app::servidor_anterior::aviso_barra(rechazo);
        Line::from(Span::styled(
            ajustar(&format!(" {} {texto}", tema.glifos.error), ancho, tema),
            Style::default().fg(tema.paleta.critico),
        ))
    } else if let Some(mensaje) = &app.mensaje {
        let glifo = if mensaje.error {
            format!("{} ", tema.glifos.error)
        } else {
            String::new()
        };
        let color = if mensaje.error {
            tema.paleta.critico
        } else {
            tema.paleta.correcto
        };
        Line::from(Span::styled(
            ajustar(&format!(" {glifo}{}", mensaje.texto), ancho, tema),
            Style::default().fg(color),
        ))
    } else if let Some(variantes) = aviso_peticiones_agentes(app) {
        // Hay peticiones de agentes esperando tu aprobación (Fase 18): se ven
        // desde cualquier vista, también la de Sesión, con los atajos detrás.
        linea_con_atencion(app, disponible, disp, &variantes)
    } else if let Some((variantes, color)) = aviso_resumen_libre(app) {
        // Una vía libre acabó y su resumen espera: a que se deje la Sesión o
        // a que se cierre lo que hay abierto encima.
        linea_con_aviso(app, disponible, disp, &variantes, color)
    } else if let Some(variantes) = aviso_fin_libre(app, ahora) {
        // A una vía libre le quedan `aviso_libre_min` minutos.
        linea_con_atencion(app, disponible, disp, &variantes)
    } else if let Some(variantes) = aviso_atencion(app) {
        // Una sesión persistente pide atención (Fase 16): se ve desde
        // cualquier vista, con los atajos importantes detrás.
        linea_con_atencion(app, disponible, disp, &variantes)
    } else if let Some(info) = app
        .servicios
        .acciones
        .first()
        .filter(|_| app.vista != Vista::Servicios)
    {
        // Acciones de servicio en curso de cualquier ventana (T67): también se
        // ven desde Sesión.
        let texto = format!(
            "{} {} {} en {}",
            tema.glifos.conectando,
            info.accion.texto(),
            info.objetivo.nombre,
            info.host_nombre
        );
        Line::from(Span::styled(
            ajustar(&format!(" {texto}"), ancho, tema),
            Style::default().fg(tema.paleta.acento),
        ))
    } else if let Some(variantes) = linea_libre(app, ahora).filter(|variantes| {
        app.vista != Vista::Agentes && variante_que_cabe(app, disponible, disp, variantes).is_some()
    }) {
        // Hay vía libre y nada más urgente: dónde y hasta cuándo. En la vista
        // Agentes no, porque MODOS ya la pinta en rojo con sus hosts, ni si no
        // cabe junto a los atajos importantes: la barra se queda para ellos (y
        // el indicador).
        linea_con_aviso(app, disponible, disp, &variantes, tema.paleta.critico)
    } else {
        linea_atajos(app, disponible, disp)
    };
    marco.render_widget(
        Paragraph::new(con_indicadores(linea, indicadores, area.width)),
        area,
    );
}

/// Marca «llavero bloqueado» (Fase 17, §6 «Marcas»): algo necesitó el llavero
/// de fichero y estaba cerrado; Ctrl+P lo desbloquea. Solo con el de fichero.
/// La barra se pinta muchas veces por segundo y no hace entrada/salida: lee la
/// marca que la `App` calcula en el tick y cuando algo cambia.
fn indicador_llavero(app: &App) -> Option<(String, ratatui::style::Color)> {
    app.marca_llavero_bloqueado()
        .then(|| (" llavero bloqueado ".to_string(), app.tema.paleta.critico))
}

/// Los indicadores de la derecha de la barra, de izquierda a derecha: la vía
/// libre, la última (la más a la derecha).
fn indicadores_de_la_barra(app: &App, ahora: i64) -> Vec<(String, ratatui::style::Color)> {
    indicador_llavero(app)
        .into_iter()
        .chain(indicador_sincronizacion(app))
        .chain(indicador_libre(app, ahora))
        .collect()
}

// ------------------------------------------------------------ la vía libre

/// Lo que dice la barra de las vías libres abiertas (`agentes.libres`, la
/// última `LibreAgentes`, ya saneada): los hosts y los agentes, sin repetir,
/// y lo que le queda a la que antes acaba.
struct LibresEnLaBarra {
    /// Hosts abiertos (no suspendidos ni cerrándose), en el orden del
    /// servidor.
    abiertos: Vec<String>,
    /// Hosts con la vía suspendida (id y nombre), en el orden del servidor.
    suspendidas: Vec<(i64, String)>,
    /// Hosts que se están cerrando (mirando lo que cambió).
    cerrando: Vec<String>,
    agentes: Vec<String>,
    /// Segundos que le quedan a la que antes acaba (sin contar las que se
    /// cierran); `None` si todas se están cerrando.
    quedan: Option<i64>,
    /// Los hosts que llegaron a su aviso de fin (`aviso_libre_min`), con sus
    /// ids (para la tecla), y lo que le queda a la primera de ellos.
    avisados: Vec<String>,
    avisados_ids: Vec<i64>,
    quedan_aviso: Option<i64>,
}

fn libres_en_la_barra(app: &App, ahora: i64) -> Option<LibresEnLaBarra> {
    let libres = &app.agentes.libres;
    if libres.is_empty() {
        return None;
    }
    let aviso_seg = app
        .config
        .agentes
        .aviso_libre_efectivo()
        .map(|aviso| i64::try_from(aviso.as_secs()).unwrap_or(i64::MAX));
    let mut barra = LibresEnLaBarra {
        abiertos: Vec::new(),
        suspendidas: Vec::new(),
        cerrando: Vec::new(),
        agentes: Vec::new(),
        quedan: None,
        avisados: Vec::new(),
        avisados_ids: Vec::new(),
        quedan_aviso: None,
    };
    let mut vistos = std::collections::HashSet::new();
    for libre in libres {
        for agente in &libre.agentes {
            if !barra.agentes.contains(agente) {
                barra.agentes.push(agente.clone());
            }
        }
        if libre.estado == EstadoLibre::Cerrando {
            if !barra.cerrando.contains(&libre.host) {
                barra.cerrando.push(libre.host.clone());
            }
            continue;
        }
        let quedan = libre.hasta_epoca.saturating_sub(ahora);
        barra.quedan = Some(barra.quedan.map_or(quedan, |antes| antes.min(quedan)));
        // Con `aviso_libre_min = 0` no hay aviso, diga lo que diga el servidor.
        if aviso_seg.is_some_and(|aviso| libre.aviso_fin || quedan <= aviso) {
            barra.quedan_aviso = Some(barra.quedan_aviso.map_or(quedan, |antes| antes.min(quedan)));
            if !barra.avisados.contains(&libre.host) {
                barra.avisados.push(libre.host.clone());
            }
            if !barra.avisados_ids.contains(&libre.host_id) {
                barra.avisados_ids.push(libre.host_id);
            }
        }
        // Un host con vía libre por dos modos cuenta una vez.
        if !vistos.insert(libre.host_id) {
            continue;
        }
        match libre.estado {
            EstadoLibre::Suspendida => barra.suspendidas.push((libre.host_id, libre.host.clone())),
            _ => barra.abiertos.push(libre.host.clone()),
        }
    }
    Some(barra)
}

/// Minutos que quedan, redondeando hacia arriba (lo que se ve no llega a 0
/// mientras quede algo).
fn minutos(segundos: i64) -> u64 {
    u64::try_from(segundos.max(0)).unwrap_or(0).div_ceil(60)
}

/// «LIBRE 42m» a la derecha, en rojo, mientras haya vía libre: lo que le queda
/// a la que antes acaba, o «LIBRE cerrando» si todas se están cerrando. Es
/// texto: también en ASCII (T5).
fn indicador_libre(app: &App, ahora: i64) -> Option<(String, ratatui::style::Color)> {
    let barra = libres_en_la_barra(app, ahora)?;
    let texto = match barra.quedan {
        Some(quedan) => format!(" LIBRE {}m ", minutos(quedan).max(1)),
        None => " LIBRE cerrando ".to_string(),
    };
    Some((texto, app.tema.paleta.critico))
}

/// «web-01, db-01» o, con más de tres, «web-01, db-01, app-01 y 2 más».
fn lista_corta(nombres: &[String]) -> String {
    const VISIBLES: usize = 3;
    if nombres.len() > VISIBLES {
        format!(
            "{} y {} más",
            nombres[..VISIBLES].join(", "),
            nombres.len() - VISIBLES
        )
    } else {
        nombres.join(", ")
    }
}

/// El host cuyo panel de agentes abre ahora `prefijo k` (§6.2,
/// `App::abrir_panel_agentes`): el de la petición de la pestaña si la hay (la
/// del panel enfocado o, si ese no tiene ninguna, la de otro panel visible);
/// si no, el del panel enfocado. `None` fuera de la Sesión, sin pestaña en el
/// panel enfocado o con un escritorio en él (allí `prefijo k` dice que los
/// escritorios no tienen agentes y no abre nada).
fn host_del_prefijo_k(app: &App) -> Option<i64> {
    if app.vista != Vista::Sesion {
        return None;
    }
    let enfocada = app.pestana_enfocada()?;
    if enfocada.escritorio_id.is_some() {
        return None;
    }
    Some(
        app.peticion_de_la_pestana()
            .map_or(enfocada.host_id, |(_, host)| host.host_id),
    )
}

/// ¿Lleva `prefijo k` a lo que dice un aviso de estos hosts? Solo en la Sesión
/// y si el panel que abre es el de uno de ellos.
fn lleva_al_panel(app: &App, hosts: &[i64]) -> bool {
    host_del_prefijo_k(app).is_some_and(|host_id| hosts.contains(&host_id))
}

/// La tecla de un aviso de agentes sobre estos hosts desde donde se está
/// (ítem 87): fuera de la Sesión, `F11`; en la Sesión (donde `F11` va al
/// remoto), `prefijo k` si `prefijo k` abre el panel de uno de ellos y
/// `prefijo a` (la vista Agentes) para los demás (D-54).
fn tecla_de_agentes(app: &App, hosts: &[i64]) -> String {
    if app.vista != Vista::Sesion {
        return "F11".to_string();
    }
    let tecla = if lleva_al_panel(app, hosts) { 'k' } else { 'a' };
    format!("{} {tecla}", prefijo_corto(&app.config.prefijo_escape))
}

/// Los hosts de las pestañas de terminal de los paneles visibles de la Sesión
/// (los escritorios no tienen agentes). Vacío fuera de la Sesión.
fn hosts_de_los_paneles(app: &App) -> Vec<i64> {
    if app.vista != Vista::Sesion {
        return Vec::new();
    }
    app.paneles_visibles()
        .into_iter()
        .filter_map(|(_, indice)| app.pestanas.get(indice))
        .filter(|pestana| pestana.escritorio_id.is_none())
        .map(|pestana| pestana.host_id)
        .collect()
}

/// ¿Tiene el host su vía libre suspendida (§7.4: un host rojo sin marcar o
/// preparado tarde)?
fn via_suspendida(app: &App, host_id: i64) -> bool {
    app.agentes
        .libres
        .iter()
        .any(|libre| libre.host_id == host_id && libre.estado == EstadoLibre::Suspendida)
}

/// La línea «LIBRE · web-01, db-01 · claude · quedan 42 min», de la frase más
/// completa a la más corta, o `None` sin vía libre.
fn linea_libre(app: &App, ahora: i64) -> Option<Vec<String>> {
    let barra = libres_en_la_barra(app, ahora)?;
    if let Some(variantes) = suspendidas_a_la_vista(app, &barra) {
        return Some(adaptadas(app, variantes));
    }
    let punto = app.tema.glifos.punto_medio;
    let variantes = match barra.quedan {
        Some(quedan) => {
            let quedan = format!("quedan {}", texto_de_restante(minutos(quedan)));
            let mut donde = lista_corta(&barra.abiertos);
            let suspendidos = barra.suspendidas.len();
            if suspendidos > 0 {
                let suspendidas = if suspendidos == 1 {
                    "1 suspendida".to_string()
                } else {
                    format!("{suspendidos} suspendidas")
                };
                donde = if donde.is_empty() {
                    suspendidas
                } else {
                    format!("{donde} {punto} {suspendidas}")
                };
            }
            let hosts = barra.abiertos.len() + suspendidos;
            let cuantos = if hosts == 1 {
                "1 host".to_string()
            } else {
                format!("{hosts} hosts")
            };
            let mut variantes = Vec::new();
            if !barra.agentes.is_empty() {
                variantes.push(format!(
                    "LIBRE {punto} {donde} {punto} {} {punto} {quedan}",
                    lista_corta(&barra.agentes)
                ));
            }
            // Sin la variante «LIBRE» a secas: el indicador ya lo dice.
            variantes.extend([
                format!("LIBRE {punto} {donde} {punto} {quedan}"),
                format!("LIBRE {punto} {cuantos} {punto} {quedan}"),
                format!("LIBRE {punto} {quedan}"),
            ]);
            variantes
        }
        None => vec![
            format!(
                "LIBRE {punto} cerrando en {}: mirando lo que cambió",
                lista_corta(&barra.cerrando)
            ),
            format!("LIBRE {punto} cerrando en {}", lista_corta(&barra.cerrando)),
        ],
    };
    Some(adaptadas(app, variantes))
}

/// En la Sesión, la vía libre suspendida del host de un panel visible (ítem
/// 35, §6.2): «vía libre suspendida en web-05 · ^] k» (`a` la acepta en el
/// panel), en lugar de la línea LIBRE. Las de hosts que no se ven siguen en la
/// línea LIBRE como «· 1 suspendida» (D-57). `None` si no hay ninguna.
fn suspendidas_a_la_vista(app: &App, barra: &LibresEnLaBarra) -> Option<Vec<String>> {
    let visibles = hosts_de_los_paneles(app);
    let (ids, nombres): (Vec<i64>, Vec<String>) = barra
        .suspendidas
        .iter()
        .filter(|(host_id, _)| visibles.contains(host_id))
        .cloned()
        .unzip();
    if ids.is_empty() {
        return None;
    }
    let punto = app.tema.glifos.punto_medio;
    let tecla = tecla_de_agentes(app, &ids);
    let en = lista_corta(&nombres);
    Some(vec![
        format!("vía libre suspendida en {en} {punto} {tecla}"),
        format!("suspendida en {en} {punto} {tecla}"),
        format!("LIBRE suspendida {punto} {tecla}"),
        format!("suspendida {punto} {tecla}"),
    ])
}

/// El aviso de que a una vía libre le quedan `aviso_libre_min` minutos (o
/// menos), con la tecla que lleva a renovarla: en la Sesión, `prefijo k` si
/// uno de esos hosts es el del panel de agentes de la pestaña (allí no hay
/// `r`: se ve lo que queda y `m` da otro modo), y si no, `prefijo a` y `r`.
fn aviso_fin_libre(app: &App, ahora: i64) -> Option<Vec<String>> {
    let barra = libres_en_la_barra(app, ahora)?;
    let quedan = texto_de_restante(minutos(barra.quedan_aviso?));
    let punto = app.tema.glifos.punto_medio;
    let tecla = tecla_de_agentes(app, &barra.avisados_ids);
    let renueva = if lleva_al_panel(app, &barra.avisados_ids) {
        String::new()
    } else {
        " y r la renueva".to_string()
    };
    let mut variantes = vec![
        format!(
            "⚠ la vía libre de {} acaba en {quedan} {punto} {tecla}{renueva}",
            lista_corta(&barra.avisados)
        ),
        format!("⚠ la vía libre acaba en {quedan} {punto} {tecla}{renueva}"),
    ];
    if !renueva.is_empty() {
        variantes.push(format!("⚠ la vía libre acaba en {quedan} {punto} {tecla}"));
    }
    variantes.extend([format!("⚠ LIBRE acaba en {quedan}"), format!("⚠ {quedan}")]);
    Some(adaptadas(app, variantes))
}

/// El aviso de los resúmenes de vías libres que esperan: a que se deje la
/// Sesión (T164: «vía libre acabada en web-01 · ⚠ 2 cambios · ^] k», o «^] a»
/// si no es el host del panel de agentes de la pestaña) o a que se cierre lo
/// que hay abierto encima (sin tecla: sale solo). En rojo si algo cambió o
/// sigue vivo. Solo el host y la cuenta (T140). Los que esperan a salir de
/// Archivos (se fue a mirar una ruta desde ellos) no se dicen ahí, ni los
/// hosts ya vistos en el panel de agentes de su pestaña (`vistos_en_panel`):
/// un resumen con todos vistos no se dice.
fn aviso_resumen_libre(app: &App) -> Option<(Vec<String>, ratatui::style::Color)> {
    let pendientes: Vec<&fin_libre::ResumenPendiente> = app
        .agentes
        .resumenes
        .pendientes
        .iter()
        .filter(|pendiente| pendiente.fuera_de != Some(app.vista))
        .filter(|pendiente| !pendiente.visto_entero_en_panel())
        .collect();
    if pendientes.is_empty() {
        return None;
    }
    let tema = &app.tema;
    let punto = tema.glifos.punto_medio;
    let hosts: Vec<&ResumenHostLibre> = pendientes
        .iter()
        .flat_map(|pendiente| pendiente.hosts_sin_ver())
        .collect();
    let ids: Vec<i64> = hosts.iter().map(|host| host.host_id).collect();
    let mut nombres: Vec<String> = Vec::new();
    for host in &hosts {
        if !nombres.contains(&host.host) {
            nombres.push(host.host.clone());
        }
    }
    let cambios: u64 = hosts.iter().map(|host| fin_libre::cambios_de(host)).sum();
    let procesos: u64 = hosts.iter().map(|host| fin_libre::procesos_de(host)).sum();
    let rojo = hosts.iter().any(|host| fin_libre::en_rojo(host));
    let mut estado = Vec::new();
    if cambios > 0 {
        estado.push(if cambios == 1 {
            "1 cambio".to_string()
        } else {
            format!("{cambios} cambios")
        });
    }
    if procesos > 0 {
        estado.push(if procesos == 1 {
            "1 proceso sigue".to_string()
        } else {
            format!("{procesos} procesos siguen")
        });
    }
    // La forma corta, para las barras estrechas: lo primero que haya.
    let estado_corto = estado.first().map(|primero| format!("⚠ {primero}"));
    let estado = if !estado.is_empty() {
        format!("⚠ {}", estado.join(", "))
    } else if hosts.iter().any(|host| {
        matches!(
            host.comprobacion,
            Comprobacion::SinComprobar { .. } | Comprobacion::SinFotoDeAntes
        )
    }) {
        "sin comprobar".to_string()
    } else {
        "sin cambios".to_string()
    };
    // En la Sesión, la tecla que lo enseña (el panel del host de la pestaña) o
    // la que lleva fuera; en otra vista, sale al cerrar lo que hay abierto.
    let tecla = if app.vista == Vista::Sesion {
        format!(" {punto} {}", tecla_de_agentes(app, &ids))
    } else {
        String::new()
    };
    let acabadas = if pendientes.len() == 1 {
        "vía libre acabada".to_string()
    } else {
        format!("{} vías libres acabadas", pendientes.len())
    };
    let corto = estado_corto.unwrap_or_else(|| estado.clone());
    let variantes = vec![
        format!(
            "{acabadas} en {} {punto} {estado}{tecla}",
            lista_corta(&nombres)
        ),
        format!("{acabadas} {punto} {estado}{tecla}"),
        format!("{acabadas} {punto} {corto}{tecla}"),
        format!("LIBRE acabada {punto} {corto}{tecla}"),
        format!("LIBRE acabada{tecla}"),
        "LIBRE acabada".to_string(),
    ];
    let color = if rojo {
        tema.paleta.critico
    } else {
        tema.paleta.acento
    };
    Some((adaptadas(app, variantes), color))
}

/// Las variantes de un aviso, degradadas a ASCII si toca.
fn adaptadas(app: &App, variantes: Vec<String>) -> Vec<String> {
    variantes
        .into_iter()
        .map(|texto| disposicion::adaptar(&texto, app.tema.ascii))
        .collect()
}

/// Pega los indicadores al final de la línea, dejando un hueco si el contenido
/// no la llena.
fn con_indicadores(
    mut linea: Line<'static>,
    indicadores: Vec<(String, ratatui::style::Color)>,
    ancho: u16,
) -> Line<'static> {
    if indicadores.is_empty() {
        return linea;
    }
    let texto_total: usize = indicadores
        .iter()
        .map(|(texto, _)| texto.chars().count())
        .sum();
    let usado = linea.width();
    let hueco = usize::from(ancho).saturating_sub(usado + texto_total);
    if hueco > 0 {
        linea.spans.push(Span::raw(" ".repeat(hueco)));
        for (texto, color) in indicadores {
            linea
                .spans
                .push(Span::styled(texto, Style::default().fg(color)));
        }
    }
    linea
}

/// Indicador de la sincronización en la barra inferior (informe §6.6): signo,
/// texto y color. No aparece si la sincronización está desactivada.
fn indicador_sincronizacion(app: &App) -> Option<(String, ratatui::style::Color)> {
    if !app.config.sincronizacion.activa() {
        return None;
    }
    let tema = &app.tema;
    let estado = &app.sincronizacion;
    let ascii = tema.ascii;
    let (texto, color) = if estado.sincronizando {
        (
            if ascii {
                "sync ...".to_string()
            } else {
                format!("{} …", tema.glifos.tuneles)
            },
            tema.paleta.acento,
        )
    } else {
        match &estado.estado {
            crate::sincronizacion::EstadoPasada::AlDia => {
                if estado.conflictos_pendientes > 0 {
                    (
                        if ascii {
                            format!("sync {}!", estado.conflictos_pendientes)
                        } else if estado.conflictos_pendientes == 1 {
                            format!("{} 1 conflicto", tema.glifos.tuneles)
                        } else {
                            format!(
                                "{} {} conflictos",
                                tema.glifos.tuneles, estado.conflictos_pendientes
                            )
                        },
                        tema.paleta.acento,
                    )
                } else {
                    (
                        if ascii {
                            "sync ok".to_string()
                        } else {
                            format!("{} al día", tema.glifos.tuneles)
                        },
                        tema.paleta.correcto,
                    )
                }
            }
            crate::sincronizacion::EstadoPasada::DecisionPendiente(_) => (
                if ascii {
                    "sync pausa".to_string()
                } else {
                    format!("{} pausa", tema.glifos.tuneles)
                },
                tema.paleta.acento,
            ),
            crate::sincronizacion::EstadoPasada::EsperandoClave(_)
            | crate::sincronizacion::EstadoPasada::SinClave => (
                if ascii {
                    "sync clave".to_string()
                } else {
                    format!("{} clave nueva", tema.glifos.tuneles)
                },
                tema.paleta.critico,
            ),
            crate::sincronizacion::EstadoPasada::Quitado
            | crate::sincronizacion::EstadoPasada::Error(_) => (
                if ascii {
                    "sync error".to_string()
                } else {
                    format!("{} error", tema.glifos.tuneles)
                },
                tema.paleta.critico,
            ),
            crate::sincronizacion::EstadoPasada::SinConfigurar => return None,
        }
    };
    Some((format!(" {texto} "), color))
}

/// Texto de la barra ajustado al ancho, con la marca de recorte. En ASCII los
/// signos tipográficos de los mensajes se degradan.
fn ajustar(texto: &str, ancho: usize, tema: &Tema) -> String {
    let texto = if tema.ascii {
        disposicion::texto_ascii(texto)
    } else {
        texto.to_string()
    };
    disposicion::recortar(&texto, ancho, tema.ascii)
}

/// Línea de atajos de la vista: los que caben por prioridad y `? más` o
/// `? ayuda` al final. El filtro de Túneles que se está escribiendo va
/// siempre, detrás.
fn linea_atajos(app: &App, ancho: u16, disp: &Disposicion) -> Line<'static> {
    let tema = &app.tema;
    let tecla_estilo = Style::default()
        .fg(tema.paleta.acento)
        .add_modifier(Modifier::BOLD);
    let texto_estilo = Style::default().fg(tema.paleta.texto);
    let mut cola: Vec<Span<'static>> = Vec::new();
    if app.vista == Vista::Tuneles && app.filtro_tuneles_activo {
        // Separador, «/ », el texto y el cursor. Si el texto no cabe, se ve
        // su final, que es donde se escribe.
        let cursor = super::tecla(tema, "▏", "|");
        let cabe = usize::from(ancho).saturating_sub(1 + 3 + 2 + 1);
        cola.push(Span::raw("   "));
        cola.push(Span::styled("/ ".to_string(), tecla_estilo));
        cola.push(Span::styled(
            format!(
                "{}{cursor}",
                final_visible(&app.filtro_tuneles, cabe, tema.ascii)
            ),
            texto_estilo,
        ));
    }
    let ancho_cola: u16 = cola.iter().map(|span| span.width() as u16).sum();
    // Un espacio delante de todo y la cola del filtro (con su separador)
    // reservada.
    let disponible = ancho.saturating_sub(1 + ancho_cola);
    let atajos = atajos(app, disp);
    let (visibles, final_ayuda) = if tiene_ayuda(app.vista) {
        let total: u16 = atajos.iter().map(Atajo::ancho).sum();
        if total.saturating_add(Atajo::new("?", "ayuda", 1).ancho()) <= disponible {
            (vec![true; atajos.len()], Some("ayuda"))
        } else if disponible < disposicion::ANCHO_MAS {
            // Ni «? más» cabe (el filtro de Túneles ocupa la barra).
            (vec![false; atajos.len()], None)
        } else {
            // No caben todos con la ayuda: termina en «? más». Si los atajos
            // solos caben, se pide un ancho menor que su total para que
            // `atajos_que_caben` deje sitio a «? más» quitando el menos
            // importante.
            let limite = disponible.min(total.saturating_sub(1));
            let (visibles, _) = disposicion::atajos_que_caben(&atajos, limite);
            (visibles, Some("más"))
        }
    } else {
        // Sin ayuda en la vista, «? más» no tendría adónde llevar.
        (disposicion::atajos_que_caben(&atajos, disponible).0, None)
    };
    let mut spans: Vec<Span<'static>> = vec![Span::raw(" ")];
    let mut pares: Vec<(String, String)> = atajos
        .into_iter()
        .zip(visibles)
        .filter(|(_, visible)| *visible)
        .map(|(atajo, _)| (atajo.tecla.into_owned(), atajo.texto.into_owned()))
        .collect();
    if let Some(texto) = final_ayuda {
        pares.push(("?".to_string(), texto.to_string()));
    }
    for (indice, (tecla, descripcion)) in pares.into_iter().enumerate() {
        if indice > 0 {
            spans.push(Span::raw("  "));
        }
        spans.push(Span::styled(tecla, tecla_estilo));
        spans.push(Span::styled(format!(" {descripcion}"), texto_estilo));
    }
    spans.extend(cola);
    Line::from(spans)
}

/// El aviso de las peticiones de agentes pendientes (Fase 18, §6.1; Fase 18b,
/// §4.4), de la frase más completa a la más corta, o `None` si no hay
/// ninguna. Sale de la última lista del servidor, así que se quita solo cuando
/// ya no hay nada que aprobar. Nunca dice la orden ni la ruta (T140).
///
/// - En la Sesión, si hay una del host de un panel visible
///   (`App::peticion_de_la_pestana`, la del enfocado antes): el agente, la
///   clase y el host, «(otro panel)» si no es el enfocado, y `prefijo k`, que
///   abre su panel: «⚠ 2 peticiones · claude pide sudo en web-01 · ^] k».
/// - Si no (las de hosts que no se ven, o fuera de la Sesión): cuántas son y,
///   de la primera, el agente y el host, con `F11` o, en la Sesión, `prefijo
///   a`: «⚠ 1 petición de agentes · claude en app-01 · ^] a».
///
/// Si el host de la que se dice tiene la vía libre suspendida (ítem 35), la
/// frase más completa lo dice: por eso pide permiso lo que iba a ser libre.
fn aviso_peticiones_agentes(app: &App) -> Option<Vec<String>> {
    let pendientes = app.agentes.pendientes();
    let primera = pendientes.first()?;
    let cuantas = pendientes.len();
    let variantes = match app.peticion_de_la_pestana() {
        Some((info, host)) => aviso_de_la_pestana(app, info, &host, cuantas),
        None => aviso_de_peticiones(app, primera, cuantas),
    };
    Some(adaptadas(app, variantes))
}

/// «⚠ claude pide sudo en db-01 (otro panel) · ^] k» y sus formas cortas,
/// hasta «⚠ 2 · ^] k»: la petición de un host que se ve en la Sesión.
fn aviso_de_la_pestana(
    app: &App,
    info: &InfoPeticionAgente,
    host: &HostDelPanel,
    cuantas: usize,
) -> Vec<String> {
    let aviso = "⚠";
    let punto = app.tema.glifos.punto_medio;
    let tecla = tecla_de_agentes(app, &[info.host_id]);
    let otro = if host.enfocado { "" } else { " (otro panel)" };
    let clase = clase_de_peticion(info).texto();
    let pide = format!("{} pide {clase} en {}{otro}", info.agente, info.host);
    let corta = format!("{clase} en {}{otro}", info.host);
    // Delante, cuántas son si hay más de una.
    let (delante, cuenta) = if cuantas == 1 {
        (String::new(), "1 petición".to_string())
    } else {
        (
            format!("{cuantas} peticiones {punto} "),
            format!("{cuantas} peticiones"),
        )
    };
    let mut variantes = Vec::new();
    if via_suspendida(app, info.host_id) {
        variantes.push(format!(
            "{aviso} {delante}{pide} {punto} vía libre suspendida {punto} {tecla}"
        ));
    }
    variantes.extend([
        format!("{aviso} {delante}{pide} {punto} {tecla}"),
        format!("{aviso} {delante}{corta} {punto} {tecla}"),
        format!("{aviso} {cuenta} {punto} {tecla}"),
        format!("{aviso} {cuantas} {punto} {tecla}"),
        format!("{aviso} {cuantas}"),
    ]);
    variantes
}

/// «⚠ 2 peticiones de agentes · claude en web-01 · F11» (o «· ^] a» en la
/// Sesión) y sus formas cortas: cuántas son y, de la primera, el agente y el
/// host.
fn aviso_de_peticiones(app: &App, primera: &InfoPeticionAgente, cuantas: usize) -> Vec<String> {
    let aviso = "⚠";
    let punto = app.tema.glifos.punto_medio;
    // Ninguna es de un host que `prefijo k` abra (si no, la diría la otra
    // forma): en la Sesión, la vista Agentes.
    let tecla = tecla_de_agentes(app, &[]);
    let (todas, una) = if cuantas == 1 {
        (
            "1 petición de agentes".to_string(),
            "1 petición".to_string(),
        )
    } else {
        (
            format!("{cuantas} peticiones de agentes"),
            format!("{cuantas} peticiones"),
        )
    };
    let quien = format!("{} en {}", primera.agente, primera.host);
    let mut variantes = Vec::new();
    if via_suspendida(app, primera.host_id) {
        variantes.push(format!(
            "{aviso} {todas} {punto} {quien} {punto} vía libre suspendida {punto} {tecla}"
        ));
    }
    variantes.extend([
        format!("{aviso} {todas} {punto} {quien} {punto} {tecla}"),
        format!("{aviso} {todas} {punto} {tecla}"),
        format!("{aviso} {una} {punto} {tecla}"),
        format!("{aviso} {cuantas} {punto} {tecla}"),
        format!("{aviso} {cuantas}"),
    ]);
    variantes
}

/// El aviso de atención de las sesiones persistentes (D335), de la frase más
/// completa a la más corta, o `None` si ninguna lo pide. Sale de la última
/// lista del servidor (`persistentes_con_atencion`), así que se quita solo
/// cuando la sesión deja de pedirla. La que se está mirando en la vista Sesión
/// no cuenta: ya se ve.
fn aviso_atencion(app: &App) -> Option<Vec<String>> {
    let mut atencion = app.persistentes_con_atencion();
    if app.vista == Vista::Sesion {
        if let Some(pestana) = app.pestana_enfocada() {
            if let Some(tmux) = pestana.sesion_persistente() {
                atencion.retain(|sesion| {
                    !(sesion.host_id == pestana.host_id && sesion.nombre == tmux.nombre)
                });
            }
        }
    }
    let marca = super::tecla(&app.tema, "◆", "P");
    let punto = app.tema.glifos.punto_medio;
    let aviso = app.tema.glifos.aviso;
    let variantes = match atencion.as_slice() {
        [] => return None,
        [sesion] => vec![
            format!(
                "{marca} {} pide atención {punto} {}",
                sesion.nombre, sesion.host_nombre
            ),
            format!("{marca} {} pide atención", sesion.nombre),
            format!("{marca} {} {aviso}", sesion.nombre),
            format!("{marca} {aviso}"),
        ],
        varias => vec![
            format!("{marca} {} sesiones piden atención", varias.len()),
            format!("{marca} {} piden atención", varias.len()),
            format!("{marca} {} {aviso}", varias.len()),
            format!("{marca} {aviso}"),
        ],
    };
    Some(
        variantes
            .into_iter()
            .map(|texto| disposicion::adaptar(&texto, app.tema.ascii))
            .collect(),
    )
}

/// La línea de atajos con el aviso de atención delante, en el color de los
/// avisos.
fn linea_con_atencion(
    app: &App,
    ancho: u16,
    disp: &Disposicion,
    variantes: &[String],
) -> Line<'static> {
    linea_con_aviso(app, ancho, disp, variantes, app.tema.paleta.acento)
}

/// La línea de atajos con un aviso delante, en `color`. Se elige la frase más
/// completa que deje sitio a los atajos de prioridad 1 y a `? más`: en una
/// barra estrecha el aviso se acorta antes que quitar un atajo importante.
fn linea_con_aviso(
    app: &App,
    ancho: u16,
    disp: &Disposicion,
    variantes: &[String],
    color: ratatui::style::Color,
) -> Line<'static> {
    let Some(elegida) = variante_que_cabe(app, ancho, disp, variantes).or_else(|| variantes.last())
    else {
        return linea_atajos(app, ancho, disp);
    };
    let usado = 1 + ancho_de(elegida) + 1;
    let resto = ancho.saturating_sub(u16::try_from(usado).unwrap_or(u16::MAX));
    let mut linea = Line::from(vec![
        Span::raw(" "),
        Span::styled(
            elegida.clone(),
            Style::default().fg(color).add_modifier(Modifier::BOLD),
        ),
        Span::raw(" "),
    ]);
    linea.spans.extend(linea_atajos(app, resto, disp).spans);
    linea
}

/// Las columnas que ocupa un texto en pantalla (no sus caracteres: el nombre
/// de un host con caracteres anchos, CJK o emoji, ocupa dos por cada uno).
fn ancho_de(texto: &str) -> usize {
    Span::raw(texto).width()
}

/// La frase más completa de un aviso que deja sitio a los dos primeros atajos
/// de prioridad 1 y a `? más`, que no se tapan nunca; `None` si no cabe
/// ninguna.
fn variante_que_cabe<'a>(
    app: &App,
    ancho: u16,
    disp: &Disposicion,
    variantes: &'a [String],
) -> Option<&'a String> {
    let minimo_atajos: u16 = atajos(app, disp)
        .iter()
        .filter(|atajo| atajo.prioridad <= 1)
        .take(2)
        .map(Atajo::ancho)
        .sum::<u16>()
        .saturating_add(if tiene_ayuda(app.vista) {
            disposicion::ANCHO_MAS
        } else {
            0
        });
    // Un espacio delante, el aviso, un espacio de separación y los atajos.
    variantes
        .iter()
        .find(|texto| 1 + ancho_de(texto) + 1 + usize::from(minimo_atajos) <= usize::from(ancho))
}

/// Los últimos `ancho` caracteres de un texto, con la marca de recorte
/// delante si no cabe entero.
fn final_visible(texto: &str, ancho: usize, ascii: bool) -> String {
    let largo = texto.chars().count();
    if largo <= ancho {
        return texto.to_string();
    }
    if ancho == 0 {
        return String::new();
    }
    let marca = if ascii { "~" } else { "…" };
    let final_: String = texto.chars().skip(largo + 1 - ancho).collect();
    format!("{marca}{final_}")
}

/// ¿La vista abre la ayuda con `?`? En la ficha `?` se escribe y en Sesión va
/// al remoto (allí es `prefijo ?`, anunciado en su barra de estado).
fn tiene_ayuda(vista: Vista) -> bool {
    !matches!(vista, Vista::Ficha | Vista::Sesion)
}

/// Atajos de la vista, en su orden y con su prioridad (sin `?`, que añade la
/// barra al final).
pub fn atajos(app: &App, disp: &Disposicion) -> Vec<Atajo> {
    let tema = &app.tema;
    let intro = super::tecla(tema, "↵", "enter");
    let mover = super::tecla(tema, "↓↑", "j/k");
    let tab = super::tecla(tema, "⇥", "tab");
    let estrecho = disp.estrecho();
    let mut atajos = match app.vista {
        Vista::Archivos => {
            // En estrecho se ve un panel: `Tab` lleva al otro, que se nombra.
            let panel = match app.archivos.as_ref().map(|archivos| archivos.activo) {
                Some(Lado::Remoto) if estrecho => "local",
                Some(Lado::Local) if estrecho => "remoto",
                _ => "panel",
            };
            vec![
                Atajo::new(tab, panel, 1),
                Atajo::new(intro, "abrir", 1),
                Atajo::new("c", "copiar", 1),
                Atajo::new("m", "mover", 2),
                Atajo::new("x", "borrar", 2),
                Atajo::new("E", "editar", 2),
                Atajo::new("S", "sincronizar", 3),
                Atajo::new("p", "permisos", 4),
                Atajo::new("L", "guardadas", 4),
                Atajo::new("r", "renombrar", 3),
                Atajo::new("d", "dir", 3),
                Atajo::new(".", "ocultos", 4),
                Atajo::new("/", "filtrar", 3),
                Atajo::new("g", "ruta", 4),
                Atajo::new("h", "host", 4),
                Atajo::new("t", "cola", 3),
                Atajo::new("q", "volver", 3),
            ]
        }
        Vista::Transferencias => vec![
            Atajo::new(mover, "mover", 4),
            Atajo::new("x", "cancelar", 1),
            Atajo::new("C", "limpiar", 2),
            Atajo::new(intro, "detalle", 1),
            Atajo::new("q", "volver", 2),
        ],
        Vista::Registro => vec![
            Atajo::new(mover, "mover", 4),
            Atajo::new(intro, "detalle", 1),
            Atajo::new("/", "filtrar", 1),
            Atajo::new("t", "tipo", 2),
            Atajo::new("p", "purgar >90 d", 3),
            Atajo::new("x", "exportar", 3),
            Atajo::new("q", "salir", 3),
        ],
        Vista::Identidades => vec![
            Atajo::new(mover, "mover", 4),
            Atajo::new("n", "generar", 1),
            Atajo::new("i", "importar", 2),
            Atajo::new("c", "copiar pública", 1),
            Atajo::new("e", "alias", 3),
            Atajo::new("x", "revocar", 2),
            Atajo::new("s", "reescanear", 3),
            Atajo::new("v", "revocadas", 3),
            Atajo::new("q", "salir", 3),
        ]
        .into_iter()
        // Con la vista baja el detalle está plegado: `↵` lo abre.
        .chain(disp.bajo.then(|| Atajo::new(intro, "detalle", 1)))
        .collect(),
        Vista::Hosts => vec![
            Atajo::new(intro, "conectar", 1),
            Atajo::new(mover, "mover", 4),
            Atajo::new(super::tecla(tema, "→←", "l/h"), "plegar", 3),
            Atajo::new("e", "editar", 2),
            Atajo::new("n", "nuevo", 2),
            Atajo::new("g", "grupo", 3),
            Atajo::new("x", "borrar", 3),
            Atajo::new(tab, "etiquetas", 3),
            Atajo::new("/", "filtrar", 1),
            Atajo::new("!", "snippets", 3),
            Atajo::new("u", "servicios", 4),
            Atajo::new("^p", "paleta", 3),
            Atajo::new("q", "salir", 3),
        ],
        Vista::Flota => {
            let mut atajos = vec![
                Atajo::new(intro, "ssh", 1),
                Atajo::new(mover, "mover", 4),
                Atajo::new("r", "sondear", 1),
            ];
            // En estrecho se ve un panel: `Tab` lleva al otro (no mientras
            // se escribe el filtro, que se queda la tecla).
            if estrecho && !app.filtro_activo {
                let destino = match app.panel_flota {
                    PanelFlota::Lista => "detalle",
                    PanelFlota::Detalle => "lista",
                };
                atajos.push(Atajo::new(tab, destino, 1));
            }
            atajos.extend([
                Atajo::new("R", "todos", 3),
                Atajo::new("a", "auto", 3),
                Atajo::new("e", "editar", 2),
                Atajo::new("/", "filtrar", 2),
                Atajo::new("!", "snippets", 3),
                Atajo::new("u", "servicios", 4),
                Atajo::new("^p", "paleta", 3),
                Atajo::new("q", "salir", 3),
            ]);
            // Atajos de `[flota.atajos]`: tecla y snippet, los últimos.
            for (tecla, snippet) in app.atajos_flota() {
                atajos.push(Atajo::new(
                    tecla.to_string(),
                    crate::snippets::salida::sanear_linea(snippet, 24),
                    PRIORIDAD_ATAJOS_FLOTA,
                ));
            }
            atajos
        }
        Vista::Ficha => {
            let mut atajos = vec![
                Atajo::new(tab, "campo", 2),
                Atajo::new(intro, "desplegable", 3),
                Atajo::new("espacio", "casilla", 3),
                Atajo::new("^s", "guardar", 1),
            ];
            // Probar la conexión es solo para un host SSH (Fase 12).
            if app.ficha.as_ref().is_some_and(|ficha| ficha.tipo.es_ssh()) {
                atajos.push(Atajo::new("^t", "probar conexión", 3));
            }
            atajos.push(Atajo::new("u", "servicios", 3));
            atajos.push(Atajo::new("esc", "descartar", 1));
            atajos
        }
        Vista::Tuneles => {
            let mut atajos = vec![
                Atajo::new(mover, "mover", 4),
                Atajo::new("espacio", "activar/parar", 1),
                Atajo::new("n", "nuevo", 2),
                Atajo::new("e", "editar", 2),
                Atajo::new("x", "borrar", 3),
                Atajo::new("a", "auto", 3),
                Atajo::new("r", "relanzar", 3),
                Atajo::new(intro, "detalle", 1),
                Atajo::new("/", "filtrar", 2),
                Atajo::new("q", "volver", 3),
            ];
            if !app.tuneles_temporales.is_empty() {
                atajos.push(Atajo::new("temporal", "se cierra con su pestaña", 1));
            }
            atajos
        }
        Vista::Snippets => vec![
            Atajo::new(intro, "ejecutar", 1),
            Atajo::new("a", "en todos", 2),
            Atajo::new("p", "en pestaña", 2),
            Atajo::new(
                "n e x",
                format!("nuevo {0} editar {0} borrar", tema.glifos.punto_medio),
                3,
            ),
            Atajo::new("/", "buscar", 1),
            Atajo::new("t", "resultados", 2),
        ]
        .into_iter()
        // Con la vista baja el detalle está plegado: `i` lo abre (`↵` ejecuta).
        .chain(disp.bajo.then(|| Atajo::new("i", "detalle", 2)))
        .collect(),
        Vista::Resultados => vec![
            Atajo::new(tab, "panel", 1),
            Atajo::new(intro, "salida", 1),
            Atajo::new("s", "guardar", 2),
            Atajo::new("r", "repetir", 2),
            Atajo::new("x", "cancelar", 2),
            Atajo::new("C", "limpiar", 3),
            Atajo::new("q", "volver", 2),
        ],
        // Los atajos son los del bloque con el foco (Fase 16).
        Vista::Sesiones => crate::ui::persistentes::atajos_sesiones(app),
        Vista::Sincronizacion => {
            let mut atajos = vec![
                Atajo::new("s", "sincronizar", 1),
                Atajo::new("c", "conflictos", 1),
                Atajo::new("k", "clave", 2),
            ];
            if app.config.sincronizacion.activa() {
                atajos.extend([
                    Atajo::new("x", "quitar equipo", 3),
                    Atajo::new("r", "cambiar clave", 3),
                    Atajo::new("d", "desactivar", 3),
                ]);
            } else {
                atajos.push(Atajo::new("n", "configurar carpeta", 1));
            }
            atajos.push(Atajo::new("q", "volver", 2));
            atajos
        }
        Vista::Conflictos => vec![
            Atajo::new(mover, "mover", 4),
            Atajo::new(intro, "detalle", 1),
            Atajo::new("r", "recuperar", 1),
            Atajo::new("a", "aceptar", 2),
            Atajo::new("d", "descartar", 2),
            Atajo::new("q", "volver", 2),
        ],
        Vista::Servicios => {
            // Solo se ofrecen las acciones que valen en el estado del elemento
            // seleccionado; su tecla, si se pulsa igualmente, explica el motivo.
            let mut atajos = vec![Atajo::new(intro, "detalle", 1), Atajo::new("l", "logs", 1)];
            if let Some(host_id) = app.servicios_host_seleccionado() {
                if app.agentes.retencion(host_id).is_some() {
                    atajos.push(Atajo::new("L", "liberar sudo", 2));
                }
                if let Some(objetivo) = app.servicios_objetivo_seleccionado(host_id) {
                    let permitidas = app.servicios_acciones_ofrecidas(host_id, &objetivo);
                    for accion in [
                        magi_nucleo::servicios::Accion::Arrancar,
                        magi_nucleo::servicios::Accion::Lanzar,
                        magi_nucleo::servicios::Accion::Parar,
                        magi_nucleo::servicios::Accion::Reiniciar,
                        magi_nucleo::servicios::Accion::Recargar,
                    ] {
                        if !permitidas.contains(&accion) {
                            continue;
                        }
                        let (tecla_accion, texto) = match accion {
                            magi_nucleo::servicios::Accion::Arrancar => ("A", "arrancar"),
                            magi_nucleo::servicios::Accion::Lanzar => ("A", "lanzar"),
                            magi_nucleo::servicios::Accion::Parar => ("P", "parar"),
                            magi_nucleo::servicios::Accion::Reiniciar => ("R", "reiniciar"),
                            magi_nucleo::servicios::Accion::Recargar => ("G", "recargar"),
                            _ => continue,
                        };
                        atajos.push(Atajo::new(tecla_accion, texto, 2));
                    }
                    if permitidas.contains(&magi_nucleo::servicios::Accion::Activar) {
                        atajos.push(Atajo::new("H", "activar", 3));
                    } else if permitidas.contains(&magi_nucleo::servicios::Accion::Desactivar) {
                        atajos.push(Atajo::new("H", "desactivar", 3));
                    }
                    if objetivo.tipo == magi_nucleo::servicios::TipoObjetivo::Contenedor {
                        let corre = app
                            .servicios_listado(host_id)
                            .and_then(|listado| {
                                listado
                                    .listado
                                    .contenedores
                                    .iter()
                                    .find(|contenedor| contenedor.nombre == objetivo.nombre)
                            })
                            .is_some_and(|contenedor| contenedor.admite_shell());
                        if corre {
                            atajos.push(Atajo::new("S", "shell", 3));
                        }
                    }
                    if matches!(
                        objetivo.tipo,
                        magi_nucleo::servicios::TipoObjetivo::Unidad
                            | magi_nucleo::servicios::TipoObjetivo::Proyecto
                    ) {
                        atajos.push(Atajo::new("c", "comprobación", 3));
                    }
                }
            }
            atajos.extend([
                Atajo::new(mover, "mover", 4),
                Atajo::new("/", "filtrar", 2),
                Atajo::new("1", "servicios", 3),
                Atajo::new("2", "timers", 3),
                Atajo::new("3", "contenedores", 3),
                Atajo::new("!", "sudo", 3),
                Atajo::new("r", "refrescar", 1),
                Atajo::new("esc", "volver", 2),
            ]);
            if app.servicios_host_seleccionado().is_none() {
                atajos = vec![
                    Atajo::new(intro, "ir al host", 1),
                    Atajo::new("l", "logs", 2),
                    Atajo::new("A", "arrancar", 3),
                    Atajo::new("R", "reiniciar", 3),
                    Atajo::new("r", "sondear todos", 1),
                    Atajo::new(mover, "mover", 4),
                    Atajo::new("esc", "volver", 2),
                ];
            }
            if estrecho {
                atajos.insert(
                    0,
                    Atajo::new(
                        tab,
                        match app.servicios.foco {
                            crate::app::servicios::Foco::Hosts => "lista",
                            crate::app::servicios::Foco::Lista => "hosts",
                        },
                        1,
                    ),
                );
            }
            atajos
        }
        // Los atajos son los del bloque con el foco (Fase 18).
        Vista::Agentes => crate::ui::agentes::atajos(app, disp),
        // La vista Sesión lleva su propia barra de estado.
        Vista::Sesion => vec![],
    };
    if tema.ascii {
        for atajo in &mut atajos {
            atajo.tecla = disposicion::texto_ascii(&atajo.tecla).into();
            atajo.texto = disposicion::texto_ascii(&atajo.texto).into();
        }
    }
    atajos
}

#[cfg(test)]
mod pruebas {
    use super::*;
    use crate::agentes::peticiones::{
        InfoLibreHost, MotivoFin, NecesidadSudo, RecuentosLibre, ResumenLibre, SudoLibre,
    };
    use crate::agentes::protocolo::EstadoPeticion;
    use crate::app::paneles::DisposicionPaneles;
    use crate::app::PestanaUI;

    /// Una ventana de prueba (sin servidor) en la Sesión, con una pestaña por
    /// `(host_id, nombre)` y tantos paneles visibles como pida `disposicion`
    /// (el primero, enfocado).
    fn ventana_en_sesion(
        pestanas: &[(i64, &str)],
        disposicion: DisposicionPaneles,
        tema: Tema,
    ) -> (App, tempfile::TempDir) {
        let temporal = tempfile::Builder::new()
            .prefix("magibarra")
            .tempdir()
            .expect("directorio temporal");
        let raiz = temporal.path().to_path_buf();
        let rutas = crate::config::Rutas {
            datos: raiz.join("datos"),
            config: raiz.join("config"),
            estado: raiz.join("estado"),
            hogar: raiz.join("hogar"),
            runtime: raiz.join("runtime"),
        };
        std::fs::create_dir_all(&rutas.datos).expect("datos");
        let almacen = crate::almacen::abrir(&rutas.base_datos()).expect("almacén");
        let (mut app, _) =
            App::de_prueba(rutas, crate::config::Config::default(), tema, almacen).expect("app");
        app.pestanas = pestanas
            .iter()
            .zip(1u32..)
            .map(|((host_id, nombre), sesion_id)| {
                let mut pestana = PestanaUI::de_prueba(sesion_id);
                pestana.host_id = *host_id;
                pestana.host_nombre = (*nombre).to_string();
                pestana
            })
            .collect();
        app.paneles.disposicion = disposicion;
        app.pestana_activa = Some(0);
        app.sincronizar_paneles();
        app.vista = Vista::Sesion;
        (app, temporal)
    }

    fn peticion(numero: u64, host_id: i64, host: &str, herramienta: &str) -> InfoPeticionAgente {
        InfoPeticionAgente {
            id: crate::protocolo::RANGO_AGENTES + numero,
            agente: "claude".to_string(),
            host_id,
            host: host.to_string(),
            herramienta: herramienta.to_string(),
            modo: "con_aprobacion".to_string(),
            resumen: "apt install -y fail2ban /etc/secreto".to_string(),
            creada_epoca: 0,
            caduca_epoca: 0,
            delibera: false,
            sudo: NecesidadSudo::No,
            estado: EstadoPeticion::Pendiente,
            libre: false,
            sudo_libre: false,
            aviso_arranque: None,
        }
    }

    fn con_sudo(mut info: InfoPeticionAgente) -> InfoPeticionAgente {
        info.sudo = NecesidadSudo::ConClave;
        info
    }

    fn libre(host_id: i64, host: &str, minutos: i64, estado: EstadoLibre) -> InfoLibreHost {
        InfoLibreHost {
            modo_id: 7,
            host_id,
            host: host.to_string(),
            hasta_epoca: chrono::Utc::now().timestamp() + minutos * 60 - 30,
            estado,
            preparado: true,
            aviso_fin: false,
            bloqueo: None,
            sudo: SudoLibre::PidePermiso,
            avisos: Vec::new(),
            recuentos: RecuentosLibre::default(),
            agentes: vec!["claude".to_string()],
            ptrace: false,
        }
    }

    fn host_del_resumen(host_id: i64, host: &str) -> ResumenHostLibre {
        ResumenHostLibre {
            host_id,
            host: host.to_string(),
            recuentos: RecuentosLibre::default(),
            sudo_ventana: false,
            rutas_escritas: vec!["/etc/nginx/nginx.conf".to_string()],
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

    fn resumen(modo_id: i64, hosts: Vec<ResumenHostLibre>) -> ResumenLibre {
        ResumenLibre {
            modo_id,
            desde_epoca: 1_796_550_000,
            hasta_epoca: 1_796_553_600,
            motivo: MotivoFin::Caducado,
            agentes: vec!["claude".to_string()],
            hosts,
            generado_epoca: modo_id,
        }
    }

    /// Ninguna variante dice la orden ni la ruta de una petición (T140).
    fn sin_orden_ni_ruta(variantes: &[String]) {
        for variante in variantes {
            assert!(
                !variante.contains("apt") && !variante.contains("/etc"),
                "{variante}"
            );
        }
    }

    #[test]
    fn la_peticion_del_panel_enfocado_dice_agente_clase_y_host_con_prefijo_k() {
        let (mut app, _temporal) = ventana_en_sesion(
            &[(1, "web-01")],
            DisposicionPaneles::Completa,
            Tema::respaldo(),
        );
        app.agentes.peticiones = vec![con_sudo(peticion(1, 1, "web-01", "ejecutar"))];
        let variantes = aviso_peticiones_agentes(&app).expect("aviso");
        assert_eq!(variantes[0], "⚠ claude pide sudo en web-01 · ^] k");
        assert_eq!(
            variantes.last().map(String::as_str),
            Some("⚠ 1"),
            "{variantes:?}"
        );
        assert!(
            variantes.contains(&"⚠ 1 · ^] k".to_string()),
            "{variantes:?}"
        );
        sin_orden_ni_ruta(&variantes);
        // Con más de una, cuántas delante; la forma corta, «⚠ 2 · ^] k».
        app.agentes
            .peticiones
            .push(peticion(2, 9, "app-01", "escribir_fichero"));
        let variantes = aviso_peticiones_agentes(&app).expect("aviso");
        assert_eq!(
            variantes[0],
            "⚠ 2 peticiones · claude pide sudo en web-01 · ^] k"
        );
        assert!(
            variantes.contains(&"⚠ 2 · ^] k".to_string()),
            "{variantes:?}"
        );
        sin_orden_ni_ruta(&variantes);
    }

    #[test]
    fn la_de_otro_panel_visible_dice_cual_y_prefijo_k() {
        let (mut app, _temporal) = ventana_en_sesion(
            &[(1, "web-01"), (2, "db-01")],
            DisposicionPaneles::LadoALado,
            Tema::respaldo(),
        );
        app.agentes.peticiones = vec![peticion(1, 2, "db-01", "escribir_fichero")];
        let variantes = aviso_peticiones_agentes(&app).expect("aviso");
        assert_eq!(
            variantes[0],
            "⚠ claude pide escribir en db-01 (otro panel) · ^] k"
        );
        sin_orden_ni_ruta(&variantes);
        // La del panel enfocado va antes que la de otro panel.
        app.agentes
            .peticiones
            .push(peticion(2, 1, "web-01", "accion_servicio"));
        let variantes = aviso_peticiones_agentes(&app).expect("aviso");
        assert_eq!(
            variantes[0],
            "⚠ 2 peticiones · claude pide una acción en web-01 · ^] k"
        );
    }

    #[test]
    fn la_de_un_host_que_no_se_ve_dice_prefijo_a_en_la_sesion_y_f11_fuera() {
        let (mut app, _temporal) = ventana_en_sesion(
            &[(1, "web-01")],
            DisposicionPaneles::Completa,
            Tema::respaldo(),
        );
        app.agentes.peticiones = vec![peticion(1, 3, "app-01", "ejecutar")];
        let variantes = aviso_peticiones_agentes(&app).expect("aviso");
        assert_eq!(
            variantes[0],
            "⚠ 1 petición de agentes · claude en app-01 · ^] a"
        );
        sin_orden_ni_ruta(&variantes);
        // Fuera de la Sesión, F11, también para la del host de la pestaña.
        app.agentes
            .peticiones
            .insert(0, peticion(2, 1, "web-01", "ejecutar"));
        app.vista = Vista::Flota;
        let variantes = aviso_peticiones_agentes(&app).expect("aviso");
        assert_eq!(
            variantes[0],
            "⚠ 2 peticiones de agentes · claude en web-01 · F11"
        );
        assert!(variantes.iter().all(|texto| !texto.contains("^]")));
    }

    /// Con un escritorio en el panel enfocado, `prefijo k` no abre nada (los
    /// escritorios no tienen agentes): la petición del otro panel se dice con
    /// `prefijo a`.
    #[test]
    fn con_un_escritorio_enfocado_la_tecla_es_prefijo_a() {
        let (mut app, _temporal) = ventana_en_sesion(
            &[(5, "demo-escritorio"), (2, "db-01")],
            DisposicionPaneles::LadoALado,
            Tema::respaldo(),
        );
        app.pestanas[0].escritorio_id = Some(1);
        app.sincronizar_paneles();
        app.agentes.peticiones = vec![peticion(1, 2, "db-01", "ejecutar")];
        let variantes = aviso_peticiones_agentes(&app).expect("aviso");
        assert_eq!(
            variantes[0],
            "⚠ claude pide una orden en db-01 (otro panel) · ^] a"
        );
    }

    #[test]
    fn en_ascii_el_aviso_no_lleva_glifos() {
        let mut tema = Tema::respaldo();
        tema.ascii = true;
        tema.glifos = crate::tema::Glifos::ascii();
        let (mut app, _temporal) =
            ventana_en_sesion(&[(1, "web-01")], DisposicionPaneles::Completa, tema);
        app.agentes.peticiones = vec![con_sudo(peticion(1, 1, "web-01", "ejecutar"))];
        let variantes = aviso_peticiones_agentes(&app).expect("aviso");
        assert_eq!(variantes[0], "! claude pide sudo en web-01 - ^] k");
        // Las letras con tilde se quedan (como en toda la TUI en ASCII).
        assert!(
            variantes
                .iter()
                .all(|texto| texto.chars().all(|c| c.is_ascii() || c.is_alphabetic())),
            "{variantes:?}"
        );
    }

    /// Ítem 35: con la vía suspendida, la barra dice «vía libre suspendida»,
    /// también cuando el agente ya pidió algo (que queda pendiente).
    #[test]
    fn una_via_suspendida_se_dice_en_la_sesion() {
        let (mut app, _temporal) = ventana_en_sesion(
            &[(1, "web-05")],
            DisposicionPaneles::Completa,
            Tema::respaldo(),
        );
        let ahora = chrono::Utc::now().timestamp();
        app.agentes.libres = vec![
            libre(1, "web-05", 42, EstadoLibre::Suspendida),
            libre(2, "web-01", 42, EstadoLibre::Abierta),
            libre(3, "db-01", 42, EstadoLibre::Suspendida),
        ];
        // Sin peticiones: en lugar de la línea LIBRE, la del host que se ve
        // (db-01 no se ve: no se nombra).
        let variantes = linea_libre(&app, ahora).expect("línea");
        assert_eq!(variantes[0], "vía libre suspendida en web-05 · ^] k");
        assert!(variantes.iter().all(|texto| !texto.contains("db-01")));
        // El agente pide una orden libre y queda pendiente: el aviso lo dice.
        app.agentes.peticiones = vec![peticion(1, 1, "web-05", "ejecutar")];
        let variantes = aviso_peticiones_agentes(&app).expect("aviso");
        assert_eq!(
            variantes[0],
            "⚠ claude pide una orden en web-05 · vía libre suspendida · ^] k"
        );
        assert_eq!(variantes[1], "⚠ claude pide una orden en web-05 · ^] k");
        // Fuera de la Sesión, la línea LIBRE de siempre, con la cuenta.
        app.vista = Vista::Flota;
        let variantes = linea_libre(&app, ahora).expect("línea");
        assert!(
            variantes[0].starts_with("LIBRE · web-01 · 2 suspendidas"),
            "{variantes:?}"
        );
    }

    #[test]
    fn el_aviso_de_fin_dice_prefijo_k_para_el_host_de_la_pestana() {
        let (mut app, _temporal) = ventana_en_sesion(
            &[(1, "web-01")],
            DisposicionPaneles::Completa,
            Tema::respaldo(),
        );
        let ahora = chrono::Utc::now().timestamp();
        app.agentes.libres = vec![libre(1, "web-01", 4, EstadoLibre::Abierta)];
        let variantes = aviso_fin_libre(&app, ahora).expect("aviso");
        assert_eq!(
            variantes[0],
            "⚠ la vía libre de web-01 acaba en 4 min · ^] k"
        );
        // En el panel no hay `r`: no se promete.
        assert!(variantes.iter().all(|texto| !texto.contains("renueva")));
        // La de otro host: la vista Agentes, con su `r`.
        app.agentes.libres = vec![libre(3, "app-01", 4, EstadoLibre::Abierta)];
        let variantes = aviso_fin_libre(&app, ahora).expect("aviso");
        assert_eq!(
            variantes[0],
            "⚠ la vía libre de app-01 acaba en 4 min · ^] a y r la renueva"
        );
        app.vista = Vista::Flota;
        let variantes = aviso_fin_libre(&app, ahora).expect("aviso");
        assert_eq!(
            variantes[0],
            "⚠ la vía libre de app-01 acaba en 4 min · F11 y r la renueva"
        );
    }

    /// Decisión 2 del orquestador: lo visto en el panel de agentes de la
    /// pestaña cuenta como visto; un resumen con todos sus hosts vistos ya no
    /// se dice (ni sale fuera de la Sesión).
    #[test]
    fn el_resumen_dice_prefijo_k_y_deja_de_decir_lo_visto_en_el_panel() {
        let (mut app, _temporal) = ventana_en_sesion(
            &[(1, "web-01")],
            DisposicionPaneles::Completa,
            Tema::respaldo(),
        );
        app.resumen_libre_recibido(&resumen(
            7,
            vec![host_del_resumen(1, "web-01"), host_del_resumen(3, "app-01")],
        ));
        assert!(app.dialogo.is_none(), "en la Sesión no se abre solo");
        let (variantes, _) = aviso_resumen_libre(&app).expect("aviso");
        assert_eq!(
            variantes[0],
            "vía libre acabada en web-01, app-01 · sin cambios · ^] k"
        );
        // Visto web-01 en su panel: queda app-01, con `prefijo a`.
        app.agentes.resumenes.marcar_vistos_en_panel(1);
        let (variantes, _) = aviso_resumen_libre(&app).expect("aviso");
        assert_eq!(
            variantes[0],
            "vía libre acabada en app-01 · sin cambios · ^] a"
        );
        // Visto también app-01 (en otro panel): se olvida y no se dice.
        app.agentes.resumenes.marcar_vistos_en_panel(3);
        assert!(aviso_resumen_libre(&app).is_none());
        assert!(app.agentes.resumenes.pendientes.is_empty());
        app.vista = Vista::Flota;
        app.mostrar_resumenes_pendientes();
        assert!(app.dialogo.is_none(), "un resumen visto no sale fuera");
    }
    /// Lo visto en el panel se conserva si el resumen sale fuera de la Sesión
    /// (con su otro host sin ver) y vuelve a la espera al volver a ella.
    #[test]
    fn lo_visto_en_el_panel_se_conserva_al_salir_y_volver_a_la_sesion() {
        let (mut app, _temporal) = ventana_en_sesion(
            &[(1, "web-01")],
            DisposicionPaneles::Completa,
            Tema::respaldo(),
        );
        app.resumen_libre_recibido(&resumen(
            7,
            vec![host_del_resumen(1, "web-01"), host_del_resumen(3, "app-01")],
        ));
        app.agentes.resumenes.marcar_vistos_en_panel(1);
        // Fuera de la Sesión sale, entero.
        app.vista = Vista::Flota;
        app.mostrar_resumenes_pendientes();
        assert!(app.dialogo.is_some(), "sale fuera de la Sesión");
        assert!(app.agentes.resumenes.pendientes.is_empty());
        // La ventana vuelve a la Sesión: a la espera, con web-01 ya visto.
        app.vista = Vista::Sesion;
        app.mostrar_resumenes_pendientes();
        assert!(app.dialogo.is_none(), "nada encima del terminal");
        let (variantes, _) = aviso_resumen_libre(&app).expect("aviso");
        assert_eq!(
            variantes[0],
            "vía libre acabada en app-01 · sin cambios · ^] a"
        );
    }
}
