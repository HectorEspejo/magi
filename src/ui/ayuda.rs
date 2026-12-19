//! Ayuda `?` de cada vista. Encoge al área como un diálogo más (Fase 7): la
//! columna de teclas se estrecha, las descripciones largas continúan
//! sangradas y, si no cabe todo, se desplaza con ↑ ↓ PgUp PgDn desde
//! `App::desplazamiento_ayuda` (registrada como `Lista::Ayuda`).

use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::Frame;

use crate::app::App;
use crate::ui::dialogos::{self, Hoja};
use crate::ui::disposicion::{Disposicion, Lista};
use crate::ui::Vista;

/// Ancho deseado de la ayuda.
const ANCHO_AYUDA: u16 = 62;
/// Columna de teclas con sitio de sobra.
const COLUMNA_TECLAS: usize = 16;

/// La línea que recuerda, solo en Termux, cómo dar F1…F10 sin la fila de
/// teclas: Volumen arriba + 1…9 (F1…F9) y + 0 (F10).
pub const TECLAS_DE_FUNCION_EN_TERMUX: (&str, &str) =
    ("Volumen arriba", "+ 1…9 (F1…F9) y + 0 (F10)");

pub fn dibujar(marco: &mut Frame, area: Rect, app: &App, disp: &mut Disposicion) {
    let tema = &app.tema;
    let (titulo, mut atajos) = atajos_de(app);
    // Solo en Termux (Fase 17): las teclas de función sin la fila de teclas de
    // Termux, con el teclado del móvil. Fuera de Termux la ayuda es la de siempre.
    if app.termux.activo {
        atajos.push(TECLAS_DE_FUNCION_EN_TERMUX);
    }
    // Común a todas las vistas: los diálogos y la propia ayuda se desplazan.
    atajos.push(("↑↓ PgUp PgDn", "desplazar diálogos y esta ayuda"));
    let (_, ancho_texto) = dialogos::medidas(area, ANCHO_AYUDA);
    let teclas: Vec<String> = atajos
        .iter()
        .map(|(tecla, _)| dialogos::texto_de(tecla, tema.ascii))
        .collect();
    // La columna de teclas se estrecha con la ayuda y nunca pasa de la mitad.
    let mas_larga = teclas
        .iter()
        .map(|tecla| tecla.chars().count())
        .max()
        .unwrap_or(0);
    let columna = (mas_larga + 2)
        .min(COLUMNA_TECLAS)
        .min(ancho_texto / 2)
        .max(1);
    let mut cuerpo = Vec::new();
    for (tecla, (_, descripcion)) in teclas.iter().zip(&atajos) {
        let tecla = if tecla.chars().count() < columna {
            format!("{tecla:<columna$}")
        } else {
            format!("{tecla} ")
        };
        let linea = Line::from(vec![
            Span::styled(
                tecla,
                Style::default()
                    .fg(tema.paleta.acento)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                dialogos::texto_de(descripcion, tema.ascii),
                Style::default().fg(tema.paleta.texto),
            ),
        ]);
        cuerpo.extend(dialogos::envolver(&linea, ancho_texto, columna));
    }
    let pie = vec![Line::from(Span::styled(
        "esc o ? para cerrar",
        Style::default().fg(tema.paleta.inactivo),
    ))];
    Hoja::nueva(titulo, cuerpo, pie)
        .lista(Lista::Ayuda)
        .ancla(app.desplazamiento_ayuda)
        .pintar(marco, area, ANCHO_AYUDA, tema, disp);
}

/// Título y atajos de la ayuda de la vista actual (o de la deliberación).
fn atajos_de(app: &App) -> (&'static str, Vec<(&'static str, &'static str)>) {
    if app.deliberacion.is_some() {
        (
            "AYUDA · DELIBERACIÓN MAGI",
            vec![
                ("ctrl+k", "ejecutar (solo con consenso o forzada)"),
                ("↵", "no ejecuta nunca"),
                ("f", "forzar si está bloqueada (motivo ≥ mínimo)"),
                ("↑ ↓", "recorrer hosts si no caben"),
                ("esc", "cancelar (o salir del campo motivo)"),
                ("MELCHIOR-1", "salud: último sondeo NOMINAL reciente"),
                ("BALTHASAR-2", "backup: fichero reciente en la ruta"),
                ("CASPER-3", "tests: comando local en verde"),
            ],
        )
    } else {
        match app.vista {
            Vista::Archivos => (
                "AYUDA · ARCHIVOS",
                vec![
                    ("⇥", "cambiar de panel (local ⇄ remoto)"),
                    ("↑ ↓ / j k", "mover la selección"),
                    ("PgUp PgDn", "página arriba / abajo"),
                    ("Home End", "primero / último"),
                    ("↵", "entrar en un directorio o ver un fichero"),
                    ("⌫ / -", "subir al directorio padre"),
                    ("espacio", "marcar o desmarcar y bajar"),
                    ("a / A", "marcar todo / desmarcar"),
                    ("c", "copiar al otro panel"),
                    ("m", "mover al otro panel"),
                    ("x", "borrar (sin papelera, con confirmación)"),
                    (
                        "E",
                        "editar el fichero con tu editor (remoto: baja, edita y sube)",
                    ),
                    ("p", "permisos de los marcados (rwx, octal, recursivo)"),
                    ("S", "sincronizar este directorio con el del otro panel"),
                    ("L", "sincronizaciones guardadas del host"),
                    ("r", "renombrar"),
                    ("d", "crear directorio"),
                    (".", "mostrar u ocultar los ocultos"),
                    ("/", "filtrar por nombre en el panel activo"),
                    ("R", "refrescar los dos paneles"),
                    ("g", "ir a una ruta"),
                    ("i", "detalle de la entrada"),
                    ("h", "cambiar de host"),
                    ("t", "cola de transferencias"),
                    ("esc", "limpiar filtro o marcas; después volver"),
                    ("q", "volver (la cola sigue en el servidor)"),
                ],
            ),
            Vista::Transferencias => (
                "AYUDA · TRANSFERENCIAS",
                vec![
                    ("↑ ↓ / j k", "mover la selección"),
                    ("x", "cancelar la seleccionada"),
                    ("C", "limpiar las terminadas"),
                    ("↵", "detalle de la transferencia"),
                    ("q", "volver a Archivos"),
                ],
            ),
            Vista::Hosts => (
                "AYUDA · HOSTS",
                vec![
                    ("↑ ↓ / j k", "mover la selección"),
                    ("← → / h l", "plegar o desplegar el grupo"),
                    ("↵", "conectar con el host"),
                    ("e", "editar la ficha"),
                    ("n", "nuevo host"),
                    ("N", "nueva sesión persistente en este host"),
                    ("g", "menú de grupos"),
                    ("x", "borrar host"),
                    ("⇥", "alternar usuario·puerto / etiquetas"),
                    ("/", "filtro incremental"),
                    ("!", "snippets que apuntan al host"),
                    ("I", "importar ~/.ssh/config"),
                    ("E", "exportar magi_config"),
                    ("F2 / F3", "ir a Hosts / a la sesión"),
                    ("^p", "paleta de comandos"),
                    ("q", "volver o salir"),
                ],
            ),
            Vista::Ficha => (
                "AYUDA · FICHA",
                vec![
                    ("⇥ / ⇧⇥", "campo siguiente / anterior"),
                    ("↵", "abrir desplegable"),
                    ("espacio", "marcar o desmarcar casilla"),
                    ("^s", "guardar"),
                    ("^t", "probar la conexión"),
                    ("esc", "descartar (confirma si hay cambios)"),
                ],
            ),
            Vista::Sesion => (
                "AYUDA · SESIÓN",
                vec![
                    ("cualquier tecla", "se envía al panel enfocado"),
                    ("^] 1-9", "pestaña en el panel enfocado"),
                    ("^] n / p", "pestaña siguiente / anterior"),
                    ("^] ←↑→↓", "cambiar de panel"),
                    ("^] espacio", "siguiente disposición de paneles"),
                    ("^] z", "ampliar el panel enfocado y volver"),
                    (
                        "^] [",
                        "modo historial del panel (en una sesión persistente, el de tmux)",
                    ),
                    ("^] /", "modo historial con la búsqueda abierta"),
                    ("^] o", "enlaces de lo visible"),
                    ("^] E", "escritura en varios: activar o parar"),
                    ("^] P", "permitir el portapapeles a este host"),
                    ("^] N", "nueva sesión persistente en el host de la pestaña"),
                    ("^] ,", "renombrar la pestaña"),
                    ("^] < / >", "mover la pestaña de sitio"),
                    ("^] l", "lista de sesiones"),
                    (
                        "^] a",
                        "agentes de IA: peticiones, modos y actividad (F11 en otras vistas)",
                    ),
                    (
                        "^] k",
                        "panel de agentes del host: aprobar, modo, terminar la vía libre, olvidar sudo",
                    ),
                    ("^] c", "nueva sesión (paleta de hosts)"),
                    ("^] x", "cerrar la pestaña (confirma)"),
                    ("^] r", "reconectar la pestaña caída (una soltada pregunta antes)"),
                    ("^] w", "ventana nueva de terminal"),
                    ("^] q / esc", "volver a la vista anterior"),
                    ("^] ^]", "enviar el prefijo literal"),
                    ("shift+repág", "modo historial (solo pantalla principal)"),
                    (
                        "historial",
                        "↑↓ j k · / buscar · n N · v V · y copiar · w guardar · o enlaces · q",
                    ),
                    ("enlaces", "a-z elige · ↵ abre · c copia · t túnel temporal"),
                    (
                        "◆ persistente",
                        "pestaña de una sesión de tmux del host (en ASCII, P): sigue viva al cerrar MAGI",
                    ),
                    (
                        "soltada",
                        "otro equipo se enganchó a la sesión: ↵ volver (la suelta allí) · c compartir · x cerrar",
                    ),
                    ("ratón", "con el ratón capturado, Mayús+arrastre selecciona"),
                ],
            ),
            Vista::Sesiones => (
                "AYUDA · SESIONES",
                vec![
                    ("⇥", "pasar de «Persistentes» a «Pestañas» y volver"),
                    ("↑ ↓ / j k", "mover la selección"),
                    (
                        "Persistentes",
                        "fichas de todos los hosts y sus sesiones sin ficha (◆, en ASCII P):",
                    ),
                    (
                        "↵",
                        "engancharse, soltando a los demás (en una terminada, reabrirla)",
                    ),
                    ("c", "engancharse compartiendo, sin soltar a nadie"),
                    ("v", "vista previa de las últimas líneas (↵ engancharse · r refrescar · esc)"),
                    ("n", "nueva sesión persistente"),
                    ("e", "editar la ficha (carpeta, comando, reanudar y nota)"),
                    (",", "renombrar, en el host y en la ficha"),
                    ("T", "terminar la sesión en el host (confirma)"),
                    ("x", "borrar la ficha: la sesión sigue en el host (confirma)"),
                    ("a", "añadir a la lista una sesión sin ficha"),
                    ("C", "borrar las fichas terminadas (confirma)"),
                    ("r", "refrescar el estado de los hosts"),
                    ("/", "filtrar por nombre, host o título"),
                    ("Pestañas", "las sesiones abiertas en el servidor:"),
                    ("↵", "adjuntar y entrar en la pestaña"),
                    ("n", "nueva sesión (paleta de hosts)"),
                    ("t", "comprobar el host de la pestaña: sus sesiones salen en «Persistentes»"),
                    ("r", "reconectar la sesión caída (una soltada pregunta antes)"),
                    ("x", "cerrar la sesión (confirma)"),
                    ("S", "apagar el servidor (confirma)"),
                    ("F3", "pestaña activa o lista"),
                    ("q", "volver"),
                    ("^] N", "(en una pestaña) nueva sesión persistente"),
                    (
                        "!",
                        "una sesión pide atención cuando tocó la campana de tmux; el aviso sale en la barra de cualquier vista",
                    ),
                    (
                        "Claude Code",
                        "para que avise, su canal de avisos debe ser la campana del terminal (preferredNotifChannel = terminal_bell)",
                    ),
                    (
                        "secretos",
                        // Lo de los equipos solo es cierto con la sincronización
                        // configurada (D370).
                        if app.config.sincronizacion.activa() {
                            "no pongas secretos en el comando de una sesión: la ficha viaja, cifrada, a tus equipos"
                        } else {
                            "no pongas secretos en el comando de una sesión: queda guardado en la ficha"
                        },
                    ),
                    (
                        "tmux en tmux",
                        "si el shell del host ya arranca tmux por su cuenta (.bashrc, .zprofile…), la sesión llevaría tmux dentro de tmux: haz que solo arranque con $TMUX vacío",
                    ),
                ],
            ),
            Vista::Registro => (
                "AYUDA · REGISTRO",
                vec![
                    ("↑ ↓ / j k", "mover la selección"),
                    ("↵", "ver el detalle completo"),
                    ("/", "filtrar por tipo, host o detalle"),
                    ("t", "ciclar el filtro por tipo"),
                    ("p", "purgar entradas de más de 90 días"),
                    ("x", "exportar a CSV o JSON"),
                    ("esc", "limpiar el filtro"),
                    ("F7", "volver al registro"),
                ],
            ),
            Vista::Identidades => (
                "AYUDA · IDENTIDADES",
                vec![
                    ("↑ ↓ / j k", "mover la selección"),
                    ("↵", "detalle"),
                    ("n", "generar una clave nueva"),
                    ("i", "importar una clave de fichero"),
                    ("c", "copiar la clave pública"),
                    ("e", "editar el alias"),
                    ("x", "revocar o reactivar"),
                    ("s", "reescanear ~/.ssh y el agente"),
                    ("v", "mostrar u ocultar revocadas"),
                ],
            ),
            Vista::Tuneles => (
                "AYUDA · TÚNELES",
                vec![
                    ("↑ ↓ / j k", "mover la selección"),
                    ("PgUp PgDn", "página arriba / abajo"),
                    ("Home End", "primero / último"),
                    ("espacio", "activar, parar o descartar el caído"),
                    ("r", "relanzar el túnel caído"),
                    ("n", "nuevo túnel"),
                    ("e", "editar (para el túnel si estaba activo)"),
                    ("x", "borrar el túnel (confirma)"),
                    ("a", "marcar o desmarcar automático"),
                    ("↵", "detalle del túnel"),
                    ("temporales", "los de los enlaces: se cierran con su pestaña y no se gestionan desde aquí"),
                    ("/", "filtrar por host, nombre o destino"),
                    ("esc", "limpiar el filtro; después volver"),
                    ("q", "volver"),
                    ("F6", "volver a Túneles"),
                ],
            ),
            Vista::Snippets => (
                "AYUDA · SNIPPETS",
                vec![
                    ("↑ ↓ / j k", "mover la selección"),
                    ("↵", "ejecutar: hosts, variables y parar al fallo"),
                    ("a", "ejecutar en todos los destinos"),
                    ("p", "abrir en pestaña (una por host)"),
                    ("n", "nuevo snippet"),
                    ("e", "editar"),
                    ("x", "borrar (confirma)"),
                    ("/", "filtrar por nombre, comando o etiqueta"),
                    ("t", "ir a Resultados"),
                    ("i", "detalle (vista baja)"),
                    ("q", "volver"),
                ],
            ),
            Vista::Resultados => (
                "AYUDA · RESULTADOS",
                vec![
                    ("↑ ↓ / j k", "mover la selección"),
                    ("⇥", "cambiar de panel (ejecuciones ⇄ hosts)"),
                    (
                        "↵",
                        "ver la salida del host (stdout y stderr); en vista baja, solo así",
                    ),
                    ("s", "guardar la salida en un fichero"),
                    ("x", "cancelar la ejecución (confirma)"),
                    ("r", "repetir con los mismos hosts y variables"),
                    ("C", "limpiar las terminadas"),
                    ("q / esc", "cerrar la salida o volver a Snippets"),
                ],
            ),
            Vista::Sincronizacion => (
                "AYUDA · SINCRONIZACIÓN",
                vec![
                    ("s", "sincronizar ahora"),
                    ("c", "conflictos pendientes"),
                    ("k", "mostrar la clave (texto y QR)"),
                    ("x", "quitar el equipo seleccionado (cambia la clave)"),
                    ("r", "cambiar la clave sin quitar equipos"),
                    ("d", "desactivar la sincronización en este equipo"),
                    ("n", "configurar la carpeta (crear o unir)"),
                    ("q / esc", "volver"),
                ],
            ),
            Vista::Conflictos => (
                "AYUDA · CONFLICTOS",
                vec![
                    ("↑ ↓ / j k", "mover la selección"),
                    ("↵", "detalle de los campos que difieren"),
                    ("r", "recuperar mi versión (elemento o borrado aplazado)"),
                    ("a", "aceptar la del otro equipo (huella o borrado)"),
                    ("d", "descartar el conflicto"),
                    ("q / esc", "volver"),
                ],
            ),
            Vista::Servicios => (
                "AYUDA · SERVICIOS",
                vec![
                    ("↑ ↓ / j k", "mover la selección"),
                    ("⇥", "hosts ⇄ lista; en el detalle, de pestaña"),
                    ("1 2 3", "servicios, timers o contenedores"),
                    ("↵", "detalle (en «Toda la flota», ir al host)"),
                    ("l", "panel de logs en vivo"),
                    (
                        "A P R G H",
                        "arrancar, parar, reiniciar, recargar, arranque",
                    ),
                    ("A en un timer", "lanzar ahora el servicio que activa"),
                    ("S", "shell en el contenedor (pestaña en Sesión)"),
                    ("c", "comprobación propia del servicio o proyecto"),
                    ("!", "pedir la contraseña de sudo para este host"),
                    ("/", "filtrar por nombre en la sección visible"),
                    ("r", "refrescar el host; en «Toda la flota», sondear todos"),
                    ("esc", "cerrar el detalle, el filtro o volver"),
                    (
                        "logs: / n espacio fin t esc",
                        "filtrar, nivel, pausa, final, pestaña, cerrar",
                    ),
                ],
            ),
            Vista::Agentes => (
                "AYUDA · AGENTES",
                vec![
                    ("⇥", "siguiente bloque: peticiones, modos, conectados, actividad"),
                    ("↑ ↓ / j k", "mover la selección del bloque"),
                    ("↵", "revisar la petición; ver lo que vio el agente"),
                    ("m", "dar un modo: mirar, con aprobación o libre"),
                    (
                        "↵ en el modo libre",
                        "preparar la vía libre (PREPARADO); Ctrl+K la abre",
                    ),
                    ("r", "renovar el modo elegido (cuenta desde ahora)"),
                    (
                        "x",
                        "quitar el modo elegido (sin confirmar; no vuelve); sobre una \
                         vía libre, la termina: dice a qué hosts afecta y se cierra \
                         con su resumen",
                    ),
                    ("a", "aceptar un host suspendido de la vía libre (Ctrl+K)"),
                    ("s", "olvidar el sudo «hasta el fin» de la vía libre"),
                    ("c", "configurar un agente (crea la clave si no la hay)"),
                    ("R", "rehacer la clave de agentes (la anterior deja de valer)"),
                    ("X", "cortarlo todo ya: modos, pendientes y lo que corre"),
                    ("/", "filtrar el bloque"),
                    ("ctrl+k", "aprobar, solo dentro del diálogo de la petición"),
                    ("q / esc", "quitar el filtro o volver"),
                    (
                        "F11",
                        "esta vista (en una sesión: prefijo a; el panel del host de la \
                         pestaña: prefijo k; en Termux, Ctrl+P)",
                    ),
                ],
            ),
            Vista::Flota => (
                "AYUDA · FLOTA",
                vec![
                    ("↑ ↓ / j k", "mover la selección"),
                    ("↵", "conectar con el host"),
                    ("r", "sondear el host seleccionado"),
                    ("R", "sondear todos los visibles"),
                    ("e", "editar la ficha"),
                    ("N", "nueva sesión persistente en este host"),
                    ("/", "filtrar"),
                    ("a", "activar o pausar el auto-refresco"),
                    ("!", "snippets que apuntan al host"),
                    ("atajos", "[flota.atajos]: snippet sobre el host"),
                    ("F8", "Snippets"),
                    ("F11", "agentes de IA"),
                    ("⇥", "alternar lista y detalle (estrecho)"),
                ],
            ),
        }
    }
}
